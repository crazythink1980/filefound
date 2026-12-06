use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_theme")]
    pub theme: String,

    #[serde(default)]
    pub search_dirs: Vec<PathBuf>,

    #[serde(default)]
    pub search_hidden: bool,

    #[serde(default = "default_skip_symlinks")]
    pub skip_symlinks: bool,

    #[serde(default = "default_ignore_names")]
    pub ignore_names: Vec<String>,

    /// 缓存超过该分钟数则启动时后台重建（0 = 不自动刷新）
    #[serde(default = "default_reconcile_minutes")]
    pub reconcile_minutes: u64,

    /// 空查询时展示什么："history"（收藏+最近打开）或 "all"（全部文件）
    #[serde(default = "default_empty_view")]
    pub empty_view: String,
}

fn default_empty_view() -> String {
    "history".to_string()
}

fn default_reconcile_minutes() -> u64 {
    10
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_skip_symlinks() -> bool {
    true
}

fn default_ignore_names() -> Vec<String> {
    [
        "node_modules",
        ".git",
        "target",
        "vendor",
        ".cache",
        ".cargo",
        "__pycache__",
        ".venv",
        "venv",
        ".idea",
        ".vscode",
        "dist",
        "build",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        Self {
            theme: default_theme(),
            search_dirs: vec![PathBuf::from(home)],
            search_hidden: false,
            skip_symlinks: default_skip_symlinks(),
            ignore_names: default_ignore_names(),
            reconcile_minutes: default_reconcile_minutes(),
            empty_view: default_empty_view(),
        }
    }
}

impl Config {
    pub fn config_path() -> PathBuf {
        let base = std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
                PathBuf::from(home).join(".config")
            });
        base.join("filefound").join("config.toml")
    }

    /// 持久化索引缓存路径：$XDG_CACHE_HOME/filefound/index.bin
    pub fn cache_path() -> PathBuf {
        let base = std::env::var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
                PathBuf::from(home).join(".cache")
            });
        base.join("filefound").join("index.bin")
    }

    /// 状态目录（会话、日志）：$XDG_STATE_HOME/filefound，回退 ~/.local/state/filefound。
    /// 放在 state 而非 cache：缓存目录会被系统清理工具删除。
    pub fn state_dir() -> PathBuf {
        let base = std::env::var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
                PathBuf::from(home).join(".local").join("state")
            });
        base.join("filefound")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                crate::logging::warn(format!("配置解析失败 {}: {e}，使用默认值", path.display()));
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let cfg = Self::default();
                if let Err(e) = cfg.save() {
                    crate::logging::warn(format!("写入默认配置失败 {}: {e}", path.display()));
                }
                cfg
            }
            Err(e) => {
                // 权限/是目录等错误：不要试图覆盖写入，仅用内存默认值并提示
                crate::logging::warn(format!(
                    "读取配置失败 {}: {e}，本次使用默认值",
                    path.display()
                ));
                Self::default()
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let s = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, s)
    }

    pub fn theme_preference(&self) -> eframe::egui::ThemePreference {
        match self.theme.to_lowercase().as_str() {
            "light" => eframe::egui::ThemePreference::Light,
            _ => eframe::egui::ThemePreference::Dark,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_toml_roundtrip() {
        let c = Config {
            theme: "light".into(),
            search_dirs: vec![PathBuf::from("/tmp/example")],
            search_hidden: true,
            reconcile_minutes: 7,
            ..Default::default()
        };
        let text = toml::to_string(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(c, back);
    }
}
