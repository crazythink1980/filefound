//! 单实例：Unix domain socket + 接管握手。
//!
//! 语义：新进程连上旧实例并发送 `show`，由**旧实例**按自己的平台决定回应
//! `takeover`（Wayland：我退出，你接管）或 `raised`（X11：我已置前）。
//! 只有明确收到 `takeover` 才等待接管；其它情况一律保守处理，避免两个实例或零窗口。
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 来自另一个进程的 IPC 请求
pub(crate) enum IpcMsg {
    Raise, // X11：把已有窗口置前
    Quit,  // Wayland：旧实例退出，让新实例接管（新窗口由用户动作触发 → 会被聚焦）
}

/// 单实例 socket 路径。
///
/// 只使用私有目录（`XDG_RUNTIME_DIR` 或 `~/.cache/filefound`，均为 0700），
/// 避免落到 `/tmp` 被其他用户预占。
pub(crate) fn sock_path() -> Option<PathBuf> {
    let dir = match std::env::var("XDG_RUNTIME_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d),
        _ => {
            let home = std::env::var("HOME").ok()?;
            let d = PathBuf::from(home).join(".cache").join("filefound");
            std::fs::create_dir_all(&d).ok()?;
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
            d
        }
    };
    if !dir.is_dir() {
        return None;
    }
    Some(dir.join("filefound.sock"))
}

/// 与已存在实例的探测结果。
pub(crate) enum Probe {
    /// 对方会退出，本进程接管
    Takeover,
    /// 对方仅置前（X11），本进程退出
    Raised,
    /// socket 文件存在但没人监听（残留），可清理
    Stale,
    /// 对方活着但未按协议回应：保守视为“已有实例”
    Alive,
    /// 探测本身出错（权限等）：单实例机制不可用，应照常启动
    Error(String),
}

/// 探测已有实例。只发送 `show`，并只认白名单回复。
pub(crate) fn probe(path: &Path) -> Probe {
    let mut stream = match UnixStream::connect(path) {
        Ok(s) => s,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
            ) =>
        {
            return Probe::Stale
        }
        // 权限/路径不可用等：不能据此判断“已有实例”，否则会静默不启动
        Err(e) => return Probe::Error(e.to_string()),
    };
    if stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .is_err()
    {
        return Probe::Alive;
    }
    if stream.write_all(b"show\n").is_err() || stream.flush().is_err() {
        return Probe::Alive;
    }
    let Ok(clone) = stream.try_clone() else {
        return Probe::Alive;
    };
    let mut reply = String::new();
    match BufReader::new(clone).read_line(&mut reply) {
        Ok(n) if n > 0 => match reply.trim() {
            "takeover" => Probe::Takeover,
            "raised" => Probe::Raised,
            _ => Probe::Alive,
        },
        _ => Probe::Alive,
    }
}

/// 单实例获取结果。三态区分“已有实例”与“单实例不可用”，避免静默不启动。
pub(crate) enum Acquire {
    /// 本进程成为唯一实例；附 socket 路径（退出清理）与是否为“接管已有实例”
    Owner(UnixListener, PathBuf, bool),
    /// 已有实例处理了请求，本进程应退出
    Running,
    /// 单实例机制不可用（无私有目录/权限等）：照常启动，只是不保证唯一
    Unavailable,
}

/// 等待旧实例退出并接管 socket；超时则降级为“多实例”而不是直接退出
/// （对随用随关的定位，多一个窗口好过没有窗口）。
fn wait_and_take(path: &Path) -> Acquire {
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(50));
        match UnixStream::connect(path) {
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                let _ = std::fs::remove_file(path);
                if let Ok(l) = UnixListener::bind(path) {
                    return Acquire::Owner(l, path.to_path_buf(), true);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Ok(l) = UnixListener::bind(path) {
                    return Acquire::Owner(l, path.to_path_buf(), true);
                }
            }
            // 对方还活着或其它错误：继续等，绝不删活实例的 socket
            _ => {}
        }
    }
    crate::logging::warn("等待旧实例退出超时，降级为多实例启动");
    Acquire::Unavailable
}

pub(crate) fn acquire_single_instance(path: Option<&Path>) -> Acquire {
    let Some(path) = path else {
        return Acquire::Unavailable;
    };

    if let Ok(listener) = UnixListener::bind(path) {
        return Acquire::Owner(listener, path.to_path_buf(), false);
    }

    match probe(path) {
        Probe::Takeover => wait_and_take(path),
        Probe::Raised | Probe::Alive => Acquire::Running,
        Probe::Error(e) => {
            crate::logging::warn(format!("单实例探测失败（{e}），继续启动"));
            Acquire::Unavailable
        }
        Probe::Stale => {
            let _ = std::fs::remove_file(path);
            match UnixListener::bind(path) {
                Ok(l) => Acquire::Owner(l, path.to_path_buf(), false),
                Err(e) => {
                    crate::logging::warn(format!("清理残留 socket 失败 {e}"));
                    Acquire::Unavailable
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_sock(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ff_{tag}_{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    /// 起一个只回固定应答的假实例
    fn fake_instance(path: &Path, reply: &'static str) -> std::thread::JoinHandle<()> {
        let listener = UnixListener::bind(path).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let mut req = String::new();
                // 只对合法请求应答：裸连接/其它程序必须被忽略
                if let Ok(n) = BufReader::new(&stream).read_line(&mut req) {
                    if n > 0 && req.trim() == "show" {
                        let _ = stream.write_all(reply.as_bytes());
                        let _ = stream.flush();
                    }
                }
            }
        })
    }

    #[test]
    fn probe_stale_when_nobody_listens() {
        let p = tmp_sock("stale");
        assert!(matches!(probe(&p), Probe::Stale));
    }

    #[test]
    fn probe_recognizes_takeover_and_raised() {
        let p1 = tmp_sock("takeover");
        let _h1 = fake_instance(&p1, "takeover\n");
        assert!(matches!(probe(&p1), Probe::Takeover));

        let p2 = tmp_sock("raised");
        let _h2 = fake_instance(&p2, "raised\n");
        assert!(matches!(probe(&p2), Probe::Raised));
    }

    #[test]
    fn probe_alive_when_instance_silent() {
        // 实例活着但不按协议应答（例如旧版本）：保守视为“已有实例”，不要抢
        let p = tmp_sock("silent");
        let _h = fake_instance(&p, "");
        assert!(matches!(probe(&p), Probe::Alive));
    }

    #[test]
    fn acquire_owner_when_free_running_when_raised() {
        // 无人监听：应成为 Owner
        let p = tmp_sock("acq_free");
        match acquire_single_instance(Some(&p)) {
            Acquire::Owner(_listener, path, takeover) => {
                assert_eq!(path, p);
                assert!(!takeover, "空闲启动不应当是接管");
            }
            _ => panic!("空闲 socket 应返回 Owner"),
        }
        let _ = std::fs::remove_file(&p);

        // 已有实例回应 raised（X11 语义）：应返回 Running，本进程退出
        let p2 = tmp_sock("acq_raised");
        let _h = fake_instance(&p2, "raised\n");
        assert!(matches!(
            acquire_single_instance(Some(&p2)),
            Acquire::Running
        ));
        let _ = std::fs::remove_file(&p2);
    }
}
