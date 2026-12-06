//! 收藏与「最近打开」持久化（`$XDG_STATE_HOME/filefound/history.toml`）。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Config;

pub const RECENT_MAX: usize = 60;
pub const SEARCH_MAX: usize = 20;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub favorites: Vec<String>,
    /// 最近打开，按时间倒序。
    #[serde(default)]
    pub recent: Vec<String>,
    /// 最近搜索关键词，按时间倒序。
    #[serde(default)]
    pub searches: Vec<String>,
}

fn history_path() -> PathBuf {
    Config::state_dir().join("history.toml")
}

pub fn load() -> History {
    load_from(&history_path())
}

impl History {
    #[allow(dead_code)] // 供内部/测试使用，保留公开语义
    pub fn is_favorite(&self, p: &str) -> bool {
        self.favorites.iter().any(|x| x == p)
    }

    /// 切换收藏；返回切换后是否为收藏。
    pub fn toggle_favorite(&mut self, p: &str) -> bool {
        if let Some(i) = self.favorites.iter().position(|x| x == p) {
            self.favorites.remove(i);
            false
        } else {
            self.favorites.insert(0, p.to_string());
            true
        }
    }

    /// 记录一次打开：去重移到最前，超过上限截断。
    pub fn touch_recent(&mut self, p: &str) {
        self.recent.retain(|x| x != p);
        self.recent.insert(0, p.to_string());
        if self.recent.len() > RECENT_MAX {
            self.recent.truncate(RECENT_MAX);
        }
    }

    pub fn remove_recent(&mut self, p: &str) {
        self.recent.retain(|x| x != p);
    }

    /// 记录一次搜索关键词：去重前置，超过上限截断。
    pub fn touch_search(&mut self, q: &str) {
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        self.searches.retain(|x| x != q);
        self.searches.insert(0, q.to_string());
        if self.searches.len() > SEARCH_MAX {
            self.searches.truncate(SEARCH_MAX);
        }
    }

    pub fn remove_search(&mut self, q: &str) {
        self.searches.retain(|x| x != q);
    }

    pub fn save(&self) {
        save_to(&history_path(), self);
    }
}

pub(crate) fn load_from(path: &Path) -> History {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_to(path: &Path, h: &History) {
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            crate::logging::warn_once(
                "history_dir",
                format!("创建状态目录失败 {}: {e}", parent.display()),
            );
            return;
        }
    }
    let Ok(s) = toml::to_string(h) else {
        return;
    };
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, s) {
        crate::logging::warn_once(
            "history_write",
            format!("写入历史失败 {}: {e}", tmp.display()),
        );
        return;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        crate::logging::warn_once(
            "history_commit",
            format!("提交历史失败 {}: {e}", path.display()),
        );
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorite_toggle_and_recent_order() {
        let mut h = History::default();
        assert!(!h.is_favorite("/a"));
        assert!(h.toggle_favorite("/a"));
        assert!(h.is_favorite("/a"));
        assert!(!h.toggle_favorite("/a"));
        assert!(!h.is_favorite("/a"));

        h.touch_recent("/x");
        h.touch_recent("/y");
        h.touch_recent("/x"); // 去重并移到最前
        assert_eq!(h.recent, vec!["/x".to_string(), "/y".to_string()]);

        h.remove_recent("/x");
        assert_eq!(h.recent, vec!["/y".to_string()]);

        h.touch_search("");
        h.touch_search("abc");
        h.touch_search("def");
        h.touch_search("abc");
        assert_eq!(h.searches, vec!["abc".to_string(), "def".to_string()]);
    }

    #[test]
    fn recent_cap() {
        let mut h = History::default();
        for i in 0..(RECENT_MAX + 10) {
            h.touch_recent(&format!("/f{i}"));
        }
        assert_eq!(h.recent.len(), RECENT_MAX);
        assert_eq!(h.recent[0], format!("/f{}", RECENT_MAX + 9));
    }

    #[test]
    fn history_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ff_hist_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.toml");

        let mut h = History::default();
        h.toggle_favorite("/keep/me.txt");
        h.touch_recent("/r/1");
        h.touch_recent("/r/2");
        save_to(&path, &h);

        let back = load_from(&path);
        assert_eq!(back.favorites, h.favorites);
        assert_eq!(back.recent, h.recent);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
