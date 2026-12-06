mod app;
mod bench;
mod build;
mod config;
mod debounce;
mod fonts;
mod history;
mod index;
mod logging;
mod platform;
mod session;
mod ui;

use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc;
use std::time::Duration;

use config::Config;
use eframe::egui;
use platform::{acquire_single_instance, sock_path, Acquire, IpcMsg};

fn main() -> eframe::Result<()> {
    logging::init();
    install_panic_hook();

    if std::env::args().any(|a| a == "--bench-query") {
        bench::run_bench(&Config::load());
        return Ok(());
    }

    let wayland = is_wayland();
    let sock = sock_path();

    let (ipc_tx, ipc_rx) = mpsc::channel::<IpcMsg>();
    // 只有“接管已有实例”（Wayland 下快捷键置前）才恢复上次关键词；首次启动保持空白。
    let restore_session;
    let owned_sock = match acquire_single_instance(sock.as_deref()) {
        Acquire::Owner(listener, path, takeover) => {
            restore_session = takeover;
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    // 只接受合法请求行：裸连接（探活/其它程序）必须忽略，否则会误关窗口
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    let mut req = String::new();
                    match BufReader::new(&stream).read_line(&mut req) {
                        Ok(n) if n > 0 && req.trim() == "show" => {}
                        _ => continue,
                    }
                    // 语义由“旧实例”按自己的平台决定：Wayland 让位，X11 仅置前
                    let (msg, ack) = if wayland {
                        (IpcMsg::Quit, "takeover\n")
                    } else {
                        (IpcMsg::Raise, "raised\n")
                    };
                    let _ = stream.write_all(ack.as_bytes());
                    let _ = stream.flush();
                    if ipc_tx.send(msg).is_err() {
                        break;
                    }
                }
            });
            Some(path)
        }
        Acquire::Running => return Ok(()),
        Acquire::Unavailable => {
            logging::warn("单实例机制不可用，继续启动（可能出现多个窗口）");
            restore_session = false;
            None
        }
    };

    let config = Config::load();
    let cache = Config::cache_path();
    let cached = index::Index::try_load(&cache, &config);

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([920.0, 640.0])
        .with_min_inner_size([600.0, 420.0])
        .with_decorations(false)
        .with_title("FileFound");
    // 设置窗口图标：任务栏/Alt-Tab 显示正确的应用图标，也便于 DE 把窗口与 .desktop 关联
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    let result = eframe::run_native(
        "filefound",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(config.theme_preference());
            fonts::install(&cc.egui_ctx);

            // 监听另一个进程的请求
            {
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || {
                    while let Ok(msg) = ipc_rx.recv() {
                        match msg {
                            IpcMsg::Quit => {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                ctx.request_repaint();
                            }
                            IpcMsg::Raise => {
                                ctx.request_repaint();
                                // 不主动请求激活：RequestUserAttention / 裸 Focus 都可能被 WM 拒绝
                                // 并置上 urgency（DDE 会转成 _NET_WM_STATE_DEMANDS_ATTENTION，任务栏持续闪）。
                                // 只用 wmctrl / xdotool 做真正的激活。
                                let wm_ok = std::process::Command::new("wmctrl")
                                    .args(["-a", "FileFound"])
                                    .output()
                                    .map(|o| o.status.success())
                                    .unwrap_or(false);
                                if !wm_ok {
                                    let xdo_ok = std::process::Command::new("xdotool")
                                        .args(["search", "--name", "FileFound", "windowactivate"])
                                        .output()
                                        .map(|o| o.status.success())
                                        .unwrap_or(false);
                                    if !xdo_ok {
                                        // 最后兜底：Focus 单独使用是安全的（不会置 urgency）；
                                        // 只是可能被焦点窃取防护拒绝，成功与否取决于 WM。
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                                        logging::warn(
                                            "置前失败：未找到 wmctrl / xdotool，请安装其一（如 `sudo apt install wmctrl`）",
                                        );
                                    }
                                }
                            }
                        }
                    }
                });
            }

            Ok(Box::new(app::SearchApp::new(
                cached,
                config,
                restore_session,
            )))
        }),
    );

    // 确定性清理：进程退出前删除自己持有的 socket（未 join 的线程不会执行 Drop）
    if let Some(p) = owned_sock {
        let _ = std::fs::remove_file(p);
    }
    result
}

fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var("WAYLAND_DISPLAY").is_ok()
}

/// release 使用 `panic = "abort"`，默认没有 backtrace。挂一个 hook 把 panic 位置写进状态目录，
/// 便于用户反馈问题时定位（hook 在 abort 前仍会执行）。
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        let dir = Config::state_dir();
        let _ = std::fs::create_dir_all(&dir);
        let line = format!("{info}\n");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("panic.log"))
        {
            let _ = f.write_all(line.as_bytes());
        }
    }));
}

/// 从内嵌 PNG 构造窗口图标（供 X11 `_NET_WM_ICON` / Wayland 使用）。
fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/filefound.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}
