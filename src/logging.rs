//! 极简日志：stderr + `$XDG_STATE_HOME/filefound/filefound.log`。
//!
//! GUI 程序没有终端，`eprintln!` 用户看不到；关键失败同时落盘，便于排查。
//! 不引入第三方依赖。

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// 单个日志文件上限（超过则轮转出一份 .1 备份）。
const MAX_LOG_BYTES: u64 = 1 << 20; // 1 MiB

static LOG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static WARNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

/// 初始化日志路径（在 `main` 最早期调用一次）。
pub fn init() {
    let dir = crate::config::Config::state_dir();
    let path = if std::fs::create_dir_all(&dir).is_ok() {
        let p = dir.join("filefound.log");
        rotate_if_large(&p, MAX_LOG_BYTES);
        Some(p)
    } else {
        None
    };
    let _ = LOG_PATH.set(path);
}

/// 超过 `max` 字节则把当前日志改名为 `.1`（覆盖旧备份），否则保持追加。
fn rotate_if_large(path: &Path, max: u64) {
    if let Ok(md) = std::fs::metadata(path) {
        if md.len() > max {
            let _ = std::fs::rename(path, path.with_extension("log.1"));
        }
    }
}

fn write(level: &str, msg: &str) {
    eprintln!("[{level}] {msg}");
    if let Some(Some(path)) = LOG_PATH.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "[{level}] {msg}");
        }
    }
}

pub fn warn(msg: impl AsRef<str>) {
    write("WARN", msg.as_ref());
}

pub fn error(msg: impl AsRef<str>) {
    write("ERROR", msg.as_ref());
}

/// 同一个 `key` 只记录第一次，避免高频路径（如每帧/每键）刷屏。
pub fn warn_once(key: &'static str, msg: impl AsRef<str>) {
    let seen = WARNED.get_or_init(|| Mutex::new(HashSet::new()));
    let first = seen.lock().map(|mut s| s.insert(key)).unwrap_or(true);
    if first {
        warn(msg);
    }
}

#[cfg(test)]
mod tests {
    use super::rotate_if_large;

    #[test]
    fn rotates_when_oversized() {
        let dir = std::env::temp_dir().join(format!("ff_log_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("filefound.log");
        std::fs::write(&p, vec![b'x'; 100]).unwrap();

        rotate_if_large(&p, 50);
        assert!(!p.exists(), "超过阈值应被改名");
        assert!(dir.join("filefound.log.1").exists(), "应生成 .1 备份");

        // 未超阈值不动
        std::fs::write(&p, b"small").unwrap();
        rotate_if_large(&p, 50);
        assert!(p.exists(), "未超阈值应保留");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
