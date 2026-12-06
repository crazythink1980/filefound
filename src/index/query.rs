//! 查询：SIMD 子串匹配、`ext:` / glob 过滤、命中打分与结果排序。
//!
//! 支持的查询语法（空格分隔，AND 语义）：
//! - 普通词：路径子串匹配（大小写不敏感）
//! - `ext:rs` / `ext:rs,md` / `ext:.rs`：按扩展名过滤
//! - 含 `*` 或 `?` 的词：glob 匹配（`*` 任意串、`?` 单字符）；含 `/` 时匹配整个路径，否则只匹配文件名

use std::time::Instant;

use memchr::memmem;
use rayon::prelude::*;

use super::Index;

/// 解析后的查询。
struct Query {
    plain: Vec<String>,  // 普通词（小写）
    exts: Vec<String>,   // 扩展名（小写、无前导点）
    globs: Vec<Vec<u8>>, // glob 模式（小写字节）
    structured: bool,    // 是否含 ext:/glob
}

fn parse_query(q: &str) -> Query {
    let mut plain = Vec::new();
    let mut exts = Vec::new();
    let mut globs = Vec::new();
    let mut structured = false;
    for raw in q.split_whitespace() {
        let tok = raw.to_ascii_lowercase();
        if let Some(rest) = tok.strip_prefix("ext:") {
            structured = true;
            for e in rest.split(',') {
                let e = e.trim_start_matches('.');
                if !e.is_empty() {
                    exts.push(e.to_string());
                }
            }
        } else if tok.contains('*') || tok.contains('?') {
            structured = true;
            globs.push(tok.into_bytes());
        } else {
            plain.push(tok);
        }
    }
    Query {
        plain,
        exts,
        globs,
        structured,
    }
}

/// 是否含结构化字符（用于判断能否安全地 refine）。
fn has_special(q: &str) -> bool {
    q.bytes().any(|b| b == b':' || b == b'*' || b == b'?')
}

/// 经典 glob：`*` 匹配任意串，`?` 匹配任意单字符（输入均已小写）。
fn glob_match(p: &[u8], t: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_t = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

impl Index {
    pub fn path_lower(&self, i: usize) -> &str {
        let s = self.offsets[i] as usize;
        let e = self.offsets[i + 1] as usize;
        &self.blob_lower[s..e]
    }

    /// 文件名（小写）。
    fn base_lower(&self, i: usize) -> &str {
        let lower = self.path_lower(i);
        let start = lower.rfind('/').map(|p| p + 1).unwrap_or(0);
        &lower[start..]
    }

    /// 扩展名（小写、无点）；无扩展名返回空串。
    fn ext_of(&self, i: usize) -> &str {
        let base = self.base_lower(i);
        match base.rfind('.') {
            Some(d) if d > 0 => &base[d + 1..],
            _ => "",
        }
    }

    /// 匹配：全部普通词都命中 + 扩展名命中 + 全部 glob 命中。
    fn match_all(
        &self,
        i: usize,
        finders: &[memmem::Finder<'_>],
        exts: &[String],
        globs: &[Vec<u8>],
    ) -> bool {
        let hay = self.path_lower(i).as_bytes();
        if !finders.iter().all(|f| f.find(hay).is_some()) {
            return false;
        }
        if !exts.is_empty() {
            let e = self.ext_of(i);
            if !exts.iter().any(|x| x == e) {
                return false;
            }
        }
        if !globs.is_empty() {
            let base = self.base_lower(i).as_bytes();
            for g in globs {
                let target: &[u8] = if g.contains(&b'/') { hay } else { base };
                if !glob_match(g, target) {
                    return false;
                }
            }
        }
        true
    }

    /// 命中打分：文件名命中 / 前缀 / 精确 + 路径越短越高（只基于普通词）。
    fn score(&self, i: usize, plain: &[String], finders: &[memmem::Finder<'_>]) -> u32 {
        let lower = self.path_lower(i);
        let base = self.base_lower(i);

        let mut s: u32 = 0;
        if finders.iter().all(|f| f.find(base.as_bytes()).is_some()) {
            s += 100;
        }
        if let Some(first) = plain.first() {
            if base.starts_with(first.as_str()) {
                s += 80;
            }
            if base == first.as_str() {
                s += 120;
            }
        }
        let plen = self.path(i).len() as u32;
        s += 40u32.saturating_sub(plen / 8);
        let depth = lower.bytes().filter(|&b| b == b'/').count() as u32;
        s = s.saturating_sub(depth.min(20));
        s
    }

    /// 更新 filtered（命中少时按得分降序，命中过多时保持扫描序以保速度）；返回耗时（毫秒）。
    pub fn filter(&self, filtered: &mut Vec<usize>, query: &str, last_query: &str) -> f64 {
        let t0 = Instant::now();
        let q = parse_query(query);

        if q.plain.is_empty() && q.exts.is_empty() && q.globs.is_empty() {
            filtered.clear();
            filtered.extend(0..self.len());
            return t0.elapsed().as_secs_f64() * 1000.0;
        }

        // 更具区分度的词项（较长）先判，失败更快
        let mut order: Vec<&str> = q.plain.iter().map(|s| s.as_str()).collect();
        order.sort_by_key(|t| std::cmp::Reverse(t.len()));
        let finders: Vec<memmem::Finder> = order
            .iter()
            .map(|t| memmem::Finder::new(t.as_bytes()))
            .collect();

        // 结构化查询（ext:/glob）语义非“逐字追加”，禁用 refine，保证正确。
        let can_refine = !q.structured
            && !has_special(last_query)
            && !last_query.is_empty()
            && query.starts_with(last_query)
            && query.len() > last_query.len();

        const SCORE_LIMIT: usize = 5000;

        let matches: Vec<usize> = if can_refine {
            filtered
                .iter()
                .copied()
                .filter(|&i| self.match_all(i, &finders, &q.exts, &q.globs))
                .collect()
        } else {
            (0..self.len())
                .into_par_iter()
                .filter(|&i| self.match_all(i, &finders, &q.exts, &q.globs))
                .collect()
        };

        if matches.len() > SCORE_LIMIT {
            *filtered = matches;
        } else {
            let mut scored: Vec<(u32, usize)> = matches
                .into_par_iter()
                .map(|i| (self.score(i, &q.plain, &finders), i))
                .collect();
            scored.sort_unstable_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| self.path(a.1).len().cmp(&self.path(b.1).len()))
                    .then_with(|| a.1.cmp(&b.1))
            });
            *filtered = scored.into_iter().map(|(_, i)| i).collect();
        }

        t0.elapsed().as_secs_f64() * 1000.0
    }
}
