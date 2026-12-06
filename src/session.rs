use std::path::{Path, PathBuf};

use crate::config::Config;

/// 跨进程（接管启动）保留的会话：关键词与高亮定位。
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SessionData {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub selected: Option<String>,
}

fn session_path() -> PathBuf {
    Config::state_dir().join("session.toml")
}

pub fn load_session() -> SessionData {
    load_from(&session_path())
}

pub fn save_session(d: &SessionData) {
    save_to(&session_path(), d);
}

pub(crate) fn load_from(path: &Path) -> SessionData {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_to(path: &Path, d: &SessionData) {
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            crate::logging::warn_once(
                "session_dir",
                format!("创建状态目录失败 {}: {e}", parent.display()),
            );
            return;
        }
    }
    let Ok(s) = toml::to_string(d) else {
        return;
    };
    // tmp 名带 pid，避免多实例互相覆盖
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, s) {
        crate::logging::warn_once(
            "session_write",
            format!("写入会话失败 {}: {e}", tmp.display()),
        );
        return;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        crate::logging::warn_once(
            "session_commit",
            format!("提交会话失败 {}: {e}", path.display()),
        );
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_roundtrip_and_missing() {
        let dir = std::env::temp_dir().join(format!("ff_sess_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.toml");
        let d = SessionData {
            query: "abc".into(),
            selected: Some("/x/y".into()),
        };
        save_to(&path, &d);
        let back = load_from(&path);
        assert_eq!(back.query, "abc");
        assert_eq!(back.selected.as_deref(), Some("/x/y"));

        // 文件不存在 -> 默认值
        let none = load_from(&dir.join("nope.toml"));
        assert!(none.query.is_empty() && none.selected.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
