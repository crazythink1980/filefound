//! 后台索引构建状态机：启动工作线程、传递进度、轮询结果。
//!
//! 把 `scanned / cancel / rx` 这些必须同步的状态收敛在此（`building` 由 `rx.is_some()` 派生），
//! 避免散落在 `SearchApp` 里造成隐式不变量。
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use eframe::egui;

use crate::config::Config;
use crate::index::Index;

enum BuildMsg {
    Done(Arc<Index>),
    Cancelled,
}

pub struct BuildState {
    scanned: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<BuildMsg>>,
}

impl Default for BuildState {
    fn default() -> Self {
        Self {
            scanned: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            rx: None,
        }
    }
}

impl BuildState {
    /// 是否正在构建（与 `rx.is_some()` 等价，避免冗余布尔状态）。
    pub fn building(&self) -> bool {
        self.rx.is_some()
    }

    pub fn scanned(&self) -> u64 {
        self.scanned.load(Ordering::Relaxed)
    }

    /// 取消旧任务并启动后台构建（完成后由 `poll` 返回新快照）。
    pub fn start(&mut self, config: &Config, cache: PathBuf) {
        self.cancel.store(true, Ordering::Relaxed);

        let scanned = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<BuildMsg>();

        let cfg = config.clone();
        let scanned_w = Arc::clone(&scanned);
        let cancel_w = Arc::clone(&cancel);

        std::thread::spawn(
            move || match Index::build_with(&cfg, &scanned_w, &cancel_w) {
                Some(idx) => {
                    // 已被新构建取消：不再落盘，避免用旧配置覆盖新缓存
                    if cancel_w.load(Ordering::Relaxed) {
                        let _ = tx.send(BuildMsg::Cancelled);
                        return;
                    }
                    if let Some(parent) = cache.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Err(e) = idx.save_cancellable(&cache, Some(&cancel_w)) {
                        crate::logging::error(format!("保存索引失败: {e}"));
                    }
                    let _ = tx.send(BuildMsg::Done(Arc::new(idx)));
                }
                None => {
                    let _ = tx.send(BuildMsg::Cancelled);
                }
            },
        );

        self.scanned = scanned;
        self.cancel = cancel;
        self.rx = Some(rx);
    }

    /// 启动“增量对账”：先比较目录结构，无变化直接复用旧索引（不重建、不落盘）；
    /// 有变化才全量重建并落盘。
    pub fn start_reconcile(&mut self, config: &Config, cache: PathBuf, prev: Arc<Index>) {
        self.cancel.store(true, Ordering::Relaxed);

        let scanned = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<BuildMsg>();

        let cfg = config.clone();
        let scanned_w = Arc::clone(&scanned);
        let cancel_w = Arc::clone(&cancel);

        std::thread::spawn(move || {
            if !prev.has_structural_changes(&cfg) {
                // 结构未变：直接复用旧快照
                let _ = tx.send(BuildMsg::Done(prev));
                return;
            }
            match Index::build_with(&cfg, &scanned_w, &cancel_w) {
                Some(idx) => {
                    if cancel_w.load(Ordering::Relaxed) {
                        let _ = tx.send(BuildMsg::Cancelled);
                        return;
                    }
                    if let Some(parent) = cache.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Err(e) = idx.save_cancellable(&cache, Some(&cancel_w)) {
                        crate::logging::error(format!("保存索引失败: {e}"));
                    }
                    let _ = tx.send(BuildMsg::Done(Arc::new(idx)));
                }
                None => {
                    let _ = tx.send(BuildMsg::Cancelled);
                }
            }
        });

        self.scanned = scanned;
        self.cancel = cancel;
        self.rx = Some(rx);
    }

    /// 轮询构建结果：完成返回 `Some(新快照)`，取消/失败返回 `None` 并结束构建态。
    /// 仍在构建时请求定时重绘以刷新进度。
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Arc<Index>> {
        let finished = self.rx.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(BuildMsg::Done(idx)) => Some(Some(idx)),
            Ok(BuildMsg::Cancelled) => Some(None),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        });

        match finished {
            Some(done) => {
                self.rx = None;
                done
            }
            None => {
                if self.rx.is_some() {
                    ctx.request_repaint_after(Duration::from_millis(120));
                }
                None
            }
        }
    }
}
