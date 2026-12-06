//! 目录遍历与过滤策略（构建与增量对账共用，避免两套规则漂移）。

use std::path::Path;

use crate::config::Config;

use super::{file_mtime, DirMeta, Mtime};

/// 最大递归深度（构建与对账一致）。
pub(crate) const MAX_DEPTH: usize = 30;

/// 目录是否应被忽略（隐藏目录 + ignore_names 精确匹配）。
pub(crate) fn dir_ignored(name: &str, search_hidden: bool, ignore_names: &[String]) -> bool {
    (!search_hidden && name.starts_with('.')) || ignore_names.iter().any(|n| n == name)
}

/// 递归收集所有目录及其 mtime（用于增量对账）。
pub(crate) fn collect_dir_mtimes(config: &Config) -> Vec<DirMeta> {
    let mut out = Vec::new();
    for root in &config.search_dirs {
        walk(root, config, 0, &mut out);
    }
    out
}

fn walk(dir: &Path, config: &Config, depth: usize, out: &mut Vec<DirMeta>) {
    if depth > MAX_DEPTH {
        return;
    }
    let mtime: Option<Mtime> = std::fs::metadata(dir).ok().and_then(|m| file_mtime(&m));
    out.push(DirMeta {
        path: dir.to_path_buf(),
        mtime,
    });
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let name = ent.file_name();
        let name = name.to_string_lossy();
        let Ok(ft) = ent.file_type() else {
            continue;
        };
        let is_dir = if ft.is_symlink() {
            if config.skip_symlinks {
                continue;
            }
            std::fs::metadata(ent.path())
                .map(|m| m.is_dir())
                .unwrap_or(false)
        } else {
            ft.is_dir()
        };
        if !is_dir {
            continue;
        }
        if dir_ignored(&name, config.search_hidden, &config.ignore_names) {
            continue;
        }
        walk(&ent.path(), config, depth + 1, out);
    }
}
