//! 文件索引：内存表示（blob + offsets）、构建与对外查询入口。
//!
//! 子模块：
//! - `query`：匹配与打分（`filter` / `score`）
//! - `format`：紧凑二进制持久化（`save` / `try_load`）
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use jwalk::WalkDir;

use crate::config::Config;

mod format;
mod query;
mod walk;

pub(crate) const MAGIC: &[u8; 4] = b"FFND";
pub(crate) const VERSION: u32 = 3;

/// 目录修改时间：(秒, 纳秒)。
pub type Mtime = (i64, u32);

/// 每个搜索根的元信息，用于启动时判断缓存是否仍然有效。
#[derive(Debug, Clone)]
pub struct RootMeta {
    pub path: PathBuf,
    pub mtime: Option<Mtime>,
}

/// 目录元信息（用于增量对账：目录 mtime 变化才说明其直接子项发生增删/改名）。
#[derive(Debug, Clone)]
pub struct DirMeta {
    pub path: PathBuf,
    pub mtime: Option<Mtime>,
}

/// 文件索引：所有路径连续存放在 `blob` 中，`offsets[i]..offsets[i+1]` 为第 i 条。
/// 这样持久化/加载只需一次大分配，避免几十万条 String 的零碎堆分配。
pub struct Index {
    pub(crate) blob: String,
    pub(crate) blob_lower: String, // blob 的 ASCII 小写副本，供 SIMD 子串匹配
    pub(crate) offsets: Vec<u32>,  // 长度 = 条目数 + 1
    pub build_ms: u128,            // 扫描构建耗时；从缓存加载时为 0
    pub load_ms: u128,             // 从缓存加载耗时；新建索引时为 0
    pub from_cache: bool,          // 是否来自缓存（用于 UI 区分展示）
    pub roots: Vec<RootMeta>,
    pub(crate) dirs: Vec<DirMeta>, // 所有已扫描目录及其 mtime（增量对账用）
}

impl Index {
    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    /// 取第 i 条路径。`i` 必须小于 `len()`（由 `offsets` 长度保证）。
    pub fn path(&self, i: usize) -> &str {
        let s = self.offsets[i] as usize;
        let e = self.offsets[i + 1] as usize;
        &self.blob[s..e]
    }

    pub fn empty() -> Self {
        Self {
            blob: String::new(),
            blob_lower: String::new(),
            offsets: vec![0],
            build_ms: 0,
            load_ms: 0,
            from_cache: false,
            roots: Vec::new(),
            dirs: Vec::new(),
        }
    }

    pub fn build(config: &Config) -> Self {
        let scanned = AtomicU64::new(0);
        let cancel = AtomicBool::new(false);
        match Self::build_with(config, &scanned, &cancel) {
            Some(idx) => idx,
            None => {
                // build_with 仅在 cancel=true 时返回 None；此处 cancel 恒为 false，
                // 若真发生则返回空索引而不是 panic（不能因内部不变量让 GUI 崩溃）。
                debug_assert!(false, "build_with 在未取消时返回了 None");
                Self::empty()
            }
        }
    }

    /// 可取消、带计数的构建。返回 None 表示被取消。
    pub fn build_with(config: &Config, scanned: &AtomicU64, cancel: &AtomicBool) -> Option<Self> {
        let t0 = Instant::now();
        let mut blob = String::new();
        let mut offsets: Vec<u32> = vec![0];
        let mut roots = Vec::with_capacity(config.search_dirs.len());
        let mut dirs: Vec<DirMeta> = Vec::new();
        let mut skipped: u64 = 0;

        let ignore_names = Arc::new(config.ignore_names.clone());

        for root in &config.search_dirs {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let mtime = std::fs::metadata(root).ok().and_then(|m| file_mtime(&m));
            roots.push(RootMeta {
                path: root.clone(),
                mtime,
            });

            let ignore_names = Arc::clone(&ignore_names);
            let search_hidden = config.search_hidden;
            let walker = WalkDir::new(root)
                .skip_hidden(!config.search_hidden)
                .follow_links(!config.skip_symlinks)
                .max_depth(walk::MAX_DEPTH)
                .process_read_dir(move |_depth, _path, _state, children| {
                    children.retain(|child| {
                        child
                            .as_ref()
                            .map(|e| {
                                if e.file_type().is_dir() {
                                    let name = e.file_name().to_string_lossy();
                                    !walk::dir_ignored(&name, search_hidden, &ignore_names)
                                } else {
                                    true
                                }
                            })
                            .unwrap_or(true)
                    });
                });

            for entry in walker.into_iter().filter_map(|r| match r {
                Ok(e) => Some(e),
                Err(err) if err.loop_ancestor().is_some() => {
                    crate::logging::warn_once(
                        "symlink_loop",
                        format!("符号链接循环，跳过: {:?}", err.path()),
                    );
                    None
                }
                Err(_) => None,
            }) {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                if entry.file_type().is_dir() {
                    let mt = entry.metadata().ok().and_then(|m| file_mtime(&m));
                    dirs.push(DirMeta {
                        path: entry.path(),
                        mtime: mt,
                    });
                    continue;
                }
                if entry.file_type().is_file() {
                    let path_buf = entry.path();
                    // 非 UTF-8 路径无法用 &str 表示；跳过而非 lossy 改写（否则会得到打不开的假路径）
                    let Some(p) = path_buf.to_str() else {
                        skipped += 1;
                        continue;
                    };
                    blob.push_str(p);
                    offsets.push(blob.len() as u32);
                    scanned.fetch_add(1, Ordering::Relaxed);
                }
            }
        }

        if skipped > 0 {
            crate::logging::warn_once(
                "non_utf8",
                format!("跳过 {skipped} 个非 UTF-8 文件名（无法表示，无法打开）"),
            );
        }

        let blob_lower = blob.to_ascii_lowercase();
        Some(Self {
            blob,
            blob_lower,
            offsets,
            build_ms: t0.elapsed().as_millis(),
            load_ms: 0,
            from_cache: false,
            roots,
            dirs,
        })
    }
}

impl Index {
    /// 与当前磁盘状态做“结构对账”：目录集合或任一目录 mtime 变化即认为需要重建。
    /// 只需遍历目录（目录 mtime 反映其直接子项的增删/改名），比全量构建便宜。
    pub fn has_structural_changes(&self, config: &Config) -> bool {
        let now = walk::collect_dir_mtimes(config);
        if now.len() != self.dirs.len() {
            return true;
        }
        let mut prev: std::collections::HashMap<&std::path::Path, &Option<Mtime>> =
            std::collections::HashMap::with_capacity(self.dirs.len());
        for d in &self.dirs {
            prev.insert(d.path.as_path(), &d.mtime);
        }
        for d in &now {
            match prev.get(d.path.as_path()) {
                Some(mt) if **mt == d.mtime => {}
                _ => return true,
            }
        }
        false
    }
}

pub(crate) fn file_mtime(md: &std::fs::Metadata) -> Option<Mtime> {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| (d.as_secs() as i64, d.subsec_nanos()))
}

/// 缓存里的搜索根与当前配置是否一致、且 mtime 未变。
fn roots_match(stored: &[RootMeta], config: &Config) -> bool {
    if stored.len() != config.search_dirs.len() {
        return false;
    }
    for (s, d) in stored.iter().zip(config.search_dirs.iter()) {
        if &s.path != d {
            return false;
        }
        // 搜索根已不存在时不能算“匹配”（否则会一直复用包含已删除目录的旧缓存）
        let Ok(md) = std::fs::metadata(d) else {
            return false;
        };
        if file_mtime(&md) != s.mtime {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn test_config(root: &Path) -> Config {
        Config {
            theme: "dark".into(),
            search_dirs: vec![root.to_path_buf()],
            search_hidden: false,
            skip_symlinks: true,
            ignore_names: vec![],
            reconcile_minutes: 0,
            empty_view: "history".into(),
        }
    }

    fn fresh_base(tag: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("filefound_test_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn build_save_load_roundtrip() {
        let base = fresh_base("roundtrip");
        let root = base.join("root");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.txt"), b"x").unwrap();
        fs::write(root.join("sub/b.txt"), b"y").unwrap();

        let config = test_config(&root);
        let idx = Index::build(&config);
        assert_eq!(idx.len(), 2);

        let cache = base.join("index.bin"); // 放在搜索根之外，避免影响根 mtime
        idx.save(&cache).unwrap();

        let loaded = Index::try_load(&cache, &config).expect("cache should load");
        assert_eq!(loaded.len(), 2);

        let mut a: Vec<String> = (0..loaded.len())
            .map(|i| loaded.path(i).to_string())
            .collect();
        let mut b: Vec<String> = (0..idx.len()).map(|i| idx.path(i).to_string()).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn mtime_change_invalidates_cache() {
        let base = fresh_base("invalidate");
        let root = base.join("root");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.txt"), b"x").unwrap();

        let config = test_config(&root);
        let idx = Index::build(&config);
        let cache = base.join("index.bin");
        idx.save(&cache).unwrap();
        assert!(Index::try_load(&cache, &config).is_some());

        // 修改搜索根内容 -> 目录 mtime 变化 -> 缓存应失效（触发重建）
        std::thread::sleep(std::time::Duration::from_millis(50));
        fs::write(root.join("b.txt"), b"y").unwrap();
        assert!(Index::try_load(&cache, &config).is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn filter_matches_ranks_and_refines() {
        let base = fresh_base("filter");
        let root = base.join("root");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("Apple.txt"), b"x").unwrap();
        fs::write(root.join("sub/apple.md"), b"y").unwrap();
        fs::write(root.join("banana.txt"), b"z").unwrap();

        let config = test_config(&root);
        let idx = Index::build(&config);
        let mut out: Vec<usize> = Vec::new();

        // 大小写不敏感
        idx.filter(&mut out, "APPLE", "");
        assert_eq!(out.len(), 2, "大小写不敏感应命中 2 个");
        assert!(idx.path(out[0]).ends_with("Apple.txt"), "更短路径应排第一");

        // 多词 AND
        idx.filter(&mut out, "apple txt", "");
        assert_eq!(out.len(), 1);
        assert!(idx.path(out[0]).ends_with("Apple.txt"));

        // refine：前缀扩展后仍在旧集合内收敛
        idx.filter(&mut out, "app", "");
        let n_full = out.len();
        idx.filter(&mut out, "appl", "app");
        assert_eq!(out.len(), 2);
        assert!(n_full >= out.len());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn cancel_stops_build() {
        let base = fresh_base("cancel");
        let root = base.join("root");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.txt"), b"x").unwrap();
        let config = test_config(&root);

        let scanned = std::sync::atomic::AtomicU64::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(true);
        assert!(Index::build_with(&config, &scanned, &cancel).is_none());

        let _ = fs::remove_dir_all(&base);
    }

    /// 真实环境基准：扫描 $HOME，打印 build/save/load 耗时（默认忽略，手动运行）
    #[test]
    #[ignore]
    fn bench_home() {
        let mut config = Config::default();
        config.ignore_names.push(".cargo-home".into());
        config.ignore_names.push(".target-check".into());

        let t = std::time::Instant::now();
        let idx = Index::build(&config);
        println!(
            "build: {} ms, files: {}",
            t.elapsed().as_millis(),
            idx.len()
        );

        let cache = std::env::temp_dir().join("filefound_bench.bin");
        let t = std::time::Instant::now();
        idx.save(&cache).unwrap();
        println!("save:  {} ms", t.elapsed().as_millis());

        let t = std::time::Instant::now();
        let loaded = Index::try_load(&cache, &config);
        println!(
            "load:  {} ms, valid: {}",
            t.elapsed().as_millis(),
            loaded.is_some()
        );
        if let Some(l) = loaded {
            println!("loaded files: {}", l.len());
        }
        let _ = fs::remove_file(&cache);
    }

    /// 缓存被破坏（offsets 乱改/文件截断）时，try_load 必须安全返回 None，绝不 panic。
    #[test]
    fn corrupt_cache_never_panics() {
        let base = fresh_base("corrupt");
        let root = base.join("root");
        fs::create_dir_all(&root).unwrap();
        for i in 0..8 {
            fs::write(root.join(format!("f{i}.txt")), b"x").unwrap();
        }
        let config = test_config(&root);
        let idx = Index::build(&config);
        assert_eq!(idx.len(), 8);

        let cache = base.join("index.bin");
        idx.save(&cache).unwrap();
        let good = fs::read(&cache).unwrap();
        let count = idx.len();
        let off_region_start = good.len() - (count + 1) * 4;

        // 1) 把中间某个 offset 改成越界值
        let mut bad = good.clone();
        let mid = off_region_start + 2 * 4;
        bad[mid..mid + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        fs::write(&cache, &bad).unwrap();
        assert!(
            Index::try_load(&cache, &config).is_none(),
            "越界 offset 必须被拒绝"
        );

        // 2) 把中间 offset 改成乱序（前大后小）
        let mut bad = good.clone();
        bad[mid..mid + 4].copy_from_slice(&1u32.to_le_bytes());
        fs::write(&cache, &bad).unwrap();
        assert!(
            Index::try_load(&cache, &config).is_none(),
            "非单调 offset 必须被拒绝"
        );

        // 3) 文件被截断
        fs::write(&cache, &good[..good.len() / 2]).unwrap();
        assert!(
            Index::try_load(&cache, &config).is_none(),
            "截断文件必须被拒绝"
        );

        // 4) 头部谎报巨大 blob 长度也不能导致巨额分配/panic
        let mut bad = good.clone();
        let blob_len_pos = off_region_start - idx.blob.len() - 8;
        bad[blob_len_pos..blob_len_pos + 8].copy_from_slice(&(1u64 << 40).to_le_bytes());
        fs::write(&cache, &bad).unwrap();
        assert!(
            Index::try_load(&cache, &config).is_none(),
            "谎报长度必须被拒绝"
        );

        // 原文件仍然可用
        fs::write(&cache, &good).unwrap();
        assert!(Index::try_load(&cache, &config).is_some());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn filter_ext_and_glob() {
        let base = fresh_base("extglob");
        let root = base.join("root");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("apple.txt"), b"x").unwrap();
        fs::write(root.join("apple.rs"), b"x").unwrap();
        fs::write(root.join("banana.md"), b"x").unwrap();
        fs::write(root.join("sub/Apple.RS"), b"x").unwrap();

        let config = test_config(&root);
        let idx = Index::build(&config);
        let mut out: Vec<usize> = Vec::new();

        // ext: 大小写不敏感
        idx.filter(&mut out, "ext:rs", "");
        assert_eq!(out.len(), 2);
        assert!(out
            .iter()
            .all(|&i| idx.path(i).to_ascii_lowercase().ends_with(".rs")));

        // 多扩展名（容忍前导点）
        idx.filter(&mut out, "ext:.md,rs", "");
        assert_eq!(out.len(), 3);

        // glob 只匹配文件名
        idx.filter(&mut out, "*.txt", "");
        assert_eq!(out.len(), 1);
        assert!(idx.path(out[0]).ends_with("apple.txt"));

        // 前缀 glob
        idx.filter(&mut out, "app*", "");
        assert_eq!(out.len(), 3);

        // 普通词 + ext 组合
        idx.filter(&mut out, "apple ext:rs", "");
        assert_eq!(out.len(), 2);

        // 含 '/' 的 glob 匹配整路径
        idx.filter(&mut out, "*/sub/*", "");
        assert_eq!(out.len(), 1);
        assert!(idx.path(out[0]).ends_with("Apple.RS"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn reconcile_detects_structural_changes() {
        let base = fresh_base("reconcile");
        let root = base.join("root");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.txt"), b"x").unwrap();
        fs::write(root.join("sub/b.txt"), b"y").unwrap();

        let config = test_config(&root);
        let idx = Index::build(&config);
        assert!(!idx.has_structural_changes(&config), "刚构建应无变化");

        // 新增文件 -> 结构变化
        fs::write(root.join("c.txt"), b"z").unwrap();
        assert!(idx.has_structural_changes(&config), "新增文件应被检测到");

        // 重新构建后，仅修改文件内容 -> 不算结构变化（索引只存路径）
        let idx2 = Index::build(&config);
        fs::write(root.join("a.txt"), b"changed content much longer").unwrap();
        assert!(
            !idx2.has_structural_changes(&config),
            "内容变化不影响路径索引"
        );

        // 新增子目录 -> 结构变化
        fs::create_dir_all(root.join("newdir")).unwrap();
        assert!(idx2.has_structural_changes(&config), "新增目录应被检测到");

        let _ = fs::remove_dir_all(&base);
    }
}
