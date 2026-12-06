use std::sync::Arc;
use std::time::Duration;

use eframe::egui;

use crate::build::BuildState;
use crate::config::Config;
use crate::debounce::Debounce;
use crate::history;
use crate::index::Index;
use crate::platform::{open_parent, open_path};
use crate::session::{load_session, save_session, SessionData};
use crate::ui::icons;
use crate::ui::SettingsDraft;

#[derive(Clone, Copy)]
pub(crate) enum RowAction {
    Open,
    OpenParent,
    ToggleFavorite,
    RemoveRecent,
}

/// 一帧内解析出的按键动作。
#[derive(Default)]
struct KeyActions {
    move_step: i32,
    page_step: i32,
    goto_first: bool,
    goto_last: bool,
    open: bool,
    open_parent: bool,
    copy: bool,
    close: bool,
    toggle_fav: bool,
}

pub struct SearchApp {
    pub(crate) index: Arc<Index>,
    pub(crate) config: Config,
    pub(crate) query: String,
    last_query: String,
    pub(crate) filtered: Vec<usize>,
    last_filter_ms: f64,
    pub(crate) selected: Option<usize>,
    pub(crate) show_settings: bool,
    pub(crate) draft: SettingsDraft,
    first_frame: bool,
    scroll_to: Option<usize>,
    pub(crate) build: BuildState,
    pub(crate) last_session: (String, Option<String>),
    pub(crate) gear_tex: Option<egui::TextureHandle>,
    pub(crate) sys_icons: icons::IconCache,
    session_sync: Debounce,
    pub(crate) history: history::History,
    pub(crate) history_sel: Option<String>,
    history_sync: Debounce,
    filter_sync: Debounce,
}

impl SearchApp {
    pub fn new(cached: Option<Index>, config: Config, restore_session: bool) -> Self {
        let draft = SettingsDraft::from_config(&config);
        let had_cache = cached.is_some();
        // 缓存过期判定：文件修改时间距今超过 reconcile_minutes 分钟则后台对账重建
        let ttl = config.reconcile_minutes;
        let cache_stale = if had_cache && ttl > 0 {
            std::fs::metadata(Config::cache_path())
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map(|e| e.as_secs() >= ttl.saturating_mul(60))
                .unwrap_or(false)
        } else {
            false
        };
        // 首次启动不恢复上次关键词；仅接管/置前时恢复。
        let session = if restore_session {
            load_session()
        } else {
            SessionData::default()
        };
        let hist = history::load();
        let mut app = Self {
            index: Arc::new(cached.unwrap_or_else(Index::empty)),
            config,
            query: session.query.clone(),
            last_query: String::new(),
            filtered: Vec::new(),
            last_filter_ms: 0.0,
            selected: None,
            show_settings: false,
            draft,
            first_frame: true,
            scroll_to: None,
            build: BuildState::default(),
            last_session: (session.query.clone(), session.selected.clone()),
            gear_tex: None,
            sys_icons: icons::IconCache::default(),
            session_sync: Debounce::new(300),
            history: hist,
            history_sel: None,
            history_sync: Debounce::new(500),
            filter_sync: Debounce::new(90),
        };
        app.refilter();
        // 恢复上次的高亮定位（若该项仍在当前结果集中）
        if let Some(sel) = session.selected.as_deref() {
            if let Some(pos) = app.filtered.iter().position(|&i| app.index.path(i) == sel) {
                app.selected = Some(app.filtered[pos]);
                app.scroll_to = Some(pos);
            }
        }
        // 无缓存首建，或缓存过期：都后台重建（有缓存时窗口先显示旧结果）
        if !had_cache {
            app.start_build();
        } else if cache_stale {
            app.start_reconcile();
        }
        app
    }

    /// 设置查询并立即重新过滤（供历史视图点击“最近搜索”使用）。
    pub(crate) fn set_query(&mut self, q: String) {
        self.query = q;
        self.history_sel = None;
        self.filter_sync.clear();
        self.refilter();
    }

    fn refilter(&mut self) {
        // 从搜索退回空查询时，把上一次关键词记入「最近搜索」
        if self.query.trim().is_empty() && !self.last_query.trim().is_empty() {
            self.history.touch_search(&self.last_query);
            self.mark_history_dirty();
        }
        self.last_filter_ms = self
            .index
            .filter(&mut self.filtered, &self.query, &self.last_query);
        self.last_query = self.query.clone();
        let invalid = match self.selected {
            Some(s) => !self.filtered.contains(&s),
            None => true,
        };
        if invalid {
            self.selected = self.filtered.first().copied();
            self.scroll_to = None;
        }
    }

    /// 懒加载齿轮图标纹理（嵌入的标准齿轮 PNG，可按主题着色）。
    fn ensure_gear_texture(&mut self, ctx: &egui::Context) {
        if self.gear_tex.is_none() {
            self.gear_tex = icons::load_gear_texture(ctx);
        }
    }

    /// 会话落盘：仅在关键词/高亮变化后写；默认 300ms 去抖，失焦时立即写。
    fn persist_session_if_changed(&mut self, ctx: &egui::Context) {
        let sel = self.selected.map(|i| self.index.path(i).to_string());
        if self.last_session.0 != self.query || self.last_session.1 != sel {
            self.session_sync.mark();
        }
        if !self.session_sync.dirty {
            return;
        }
        let unfocused = matches!(ctx.input(|i| i.viewport().focused), Some(false));
        if self.session_sync.ready() || unfocused {
            self.flush_session(sel);
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn flush_session(&mut self, sel: Option<String>) {
        let data = SessionData {
            query: self.query.clone(),
            selected: sel.clone(),
        };
        save_session(&data);
        self.last_session = (self.query.clone(), sel);
        self.session_sync.clear();
    }

    /// 历史写盘去抖：标记脏后空闲/失焦时批量落盘一次。
    fn persist_history_if_due(&mut self, ctx: &egui::Context) {
        if !self.history_sync.dirty {
            return;
        }
        let unfocused = matches!(ctx.input(|i| i.viewport().focused), Some(false));
        if self.history_sync.ready() || unfocused {
            self.history.save();
            self.history_sync.clear();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(crate) fn mark_history_dirty(&mut self) {
        self.history_sync.mark();
    }

    pub(crate) fn filter_ms(&self) -> f64 {
        self.last_filter_ms
    }

    pub(crate) fn take_scroll_to(&mut self) -> Option<usize> {
        self.scroll_to.take()
    }

    /// 打开文件并记录到「最近打开」。
    pub(crate) fn open_file(&mut self, path: &str) {
        let _ = open_path(path);
        self.history.touch_recent(path);
        self.history.touch_search(&self.query);
        self.mark_history_dirty();
        self.history_sel = Some(path.to_string());
    }

    /// 切换收藏并落盘。
    pub(crate) fn toggle_favorite(&mut self, path: &str) {
        self.history.toggle_favorite(path);
        self.mark_history_dirty();
    }

    /// 空查询且配置为 history 时才进入「收藏/最近打开」视图；
    /// 配置为 all 时空查询照常列出全部文件。
    pub(crate) fn history_mode(&self) -> bool {
        self.query.trim().is_empty() && self.config.empty_view != "all"
    }

    /// 历史视图的行：收藏在前，其后是去重后的最近打开。
    pub(crate) fn history_rows(&self) -> (Vec<String>, Vec<String>) {
        let favs = self.history.favorites.clone();
        let recents: Vec<String> = self
            .history
            .recent
            .iter()
            .filter(|p| !favs.iter().any(|f| f == *p))
            .cloned()
            .collect();
        (favs, recents)
    }

    /// 启动后台重建（窗口先出、边搜边更新）。
    pub(crate) fn start_build(&mut self) {
        self.build.start(&self.config, Config::cache_path());
    }

    /// 启动后台增量对账（结构无变化则复用缓存，不重建）。
    fn start_reconcile(&mut self) {
        self.build
            .start_reconcile(&self.config, Config::cache_path(), Arc::clone(&self.index));
    }

    /// 处理键盘导航与动作：↑/↓/PgUp/PgDn/Home/End 移动，Enter 打开，Ctrl+Enter 打开目录，
    /// Ctrl+C 复制路径，Ctrl+D 收藏/取消收藏，Esc 关闭；设置窗口打开时仅 Esc 关闭设置。
    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.show_settings {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.show_settings = false;
            }
            return;
        }

        let a = read_keys(ctx);

        if self.history_mode() {
            self.handle_history_keys(ctx, &a);
            return;
        }

        let n = self.filtered.len();
        if n > 0 {
            let cur_pos = self
                .selected
                .and_then(|s| self.filtered.iter().position(|&x| x == s));
            let mut pos = cur_pos.unwrap_or(0) as i64;
            pos += a.move_step as i64;
            pos += a.page_step as i64 * 10;
            if a.goto_first {
                pos = 0;
            }
            if a.goto_last {
                pos = (n - 1) as i64;
            }
            let navigate = a.move_step != 0
                || a.page_step != 0
                || a.goto_first
                || a.goto_last
                || cur_pos.is_none();
            if navigate {
                let p = pos.clamp(0, (n - 1) as i64) as usize;
                let new_idx = self.filtered[p];
                if self.selected != Some(new_idx) {
                    self.selected = Some(new_idx);
                    self.scroll_to = Some(p);
                }
            }
        }

        let sel_path = self.selected.map(|i| self.index.path(i).to_string());
        if a.open {
            if let Some(p) = &sel_path {
                self.open_file(p);
            }
        }
        if a.open_parent {
            if let Some(p) = &sel_path {
                let _ = open_parent(p);
            }
        }
        if a.copy {
            if let Some(p) = &sel_path {
                ctx.copy_text(p.clone());
            }
        }
        if a.toggle_fav {
            if let Some(p) = &sel_path.clone() {
                self.toggle_favorite(p);
            }
        }
        if a.close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// 历史视图下的键盘处理：在「收藏 + 最近打开」里导航。
    fn handle_history_keys(&mut self, ctx: &egui::Context, a: &KeyActions) {
        let (favs, recents) = self.history_rows();
        let mut rows: Vec<String> = favs;
        rows.extend(recents);
        let n = rows.len();
        if n > 0 {
            let cur = self
                .history_sel
                .as_ref()
                .and_then(|p| rows.iter().position(|x| x == p));
            let mut pos = cur.unwrap_or(0) as i64;
            pos += a.move_step as i64;
            pos += a.page_step as i64 * 10;
            if a.goto_first {
                pos = 0;
            }
            if a.goto_last {
                pos = (n - 1) as i64;
            }
            let navigate = a.move_step != 0
                || a.page_step != 0
                || a.goto_first
                || a.goto_last
                || cur.is_none();
            if navigate {
                let p = pos.clamp(0, (n - 1) as i64) as usize;
                self.history_sel = Some(rows[p].clone());
            }
        }

        let sel = self.history_sel.clone();
        if a.open {
            if let Some(p) = &sel {
                self.open_file(p);
            }
        }
        if a.open_parent {
            if let Some(p) = &sel {
                let _ = open_parent(p);
            }
        }
        if a.copy {
            if let Some(p) = &sel {
                ctx.copy_text(p.clone());
            }
        }
        if a.toggle_fav {
            if let Some(p) = &sel.clone() {
                self.toggle_favorite(p);
            }
        }
        if a.close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// 从当前帧输入解析键盘动作。
fn read_keys(ctx: &egui::Context) -> KeyActions {
    let mut a = KeyActions::default();
    ctx.input(|i| {
        if i.key_pressed(egui::Key::ArrowDown) {
            a.move_step += 1;
        }
        if i.key_pressed(egui::Key::ArrowUp) {
            a.move_step -= 1;
        }
        if i.key_pressed(egui::Key::PageDown) {
            a.page_step += 1;
        }
        if i.key_pressed(egui::Key::PageUp) {
            a.page_step -= 1;
        }
        if i.key_pressed(egui::Key::Home) {
            a.goto_first = true;
        }
        if i.key_pressed(egui::Key::End) {
            a.goto_last = true;
        }
        if i.key_pressed(egui::Key::Escape) {
            a.close = true;
        }
        if i.key_pressed(egui::Key::Enter) {
            if i.modifiers.command || i.modifiers.ctrl {
                a.open_parent = true;
            } else {
                a.open = true;
            }
        }
        if i.modifiers.command && i.key_pressed(egui::Key::C) {
            a.copy = true;
        }
        if i.modifiers.command && i.key_pressed(egui::Key::D) {
            a.toggle_fav = true;
        }
    });
    a
}

impl eframe::App for SearchApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if self.first_frame {
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique("filefound_search_input")));
            self.first_frame = false;
        }

        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        ui.spacing_mut().button_padding = egui::vec2(12.0, 7.0);

        if let Some(idx) = self.build.poll(&ctx) {
            self.index = idx;
            self.refilter();
        }
        self.ensure_gear_texture(&ctx);

        self.handle_keys(&ctx);

        let home = std::env::var("HOME").unwrap_or_default();
        let weak = ui.visuals().weak_text_color();

        // 背景：普通矩形（取消透明圆角，避免滚动条破坏观感）
        let full = ui.max_rect();
        ui.painter()
            .rect_filled(full, egui::CornerRadius::same(0), ui.visuals().panel_fill);

        let query_changed = self.ui_search_bar(ui, &ctx, weak);
        if query_changed {
            // 从“空查询/历史视图”进入搜索时立即过滤（避免短暂列出全部文件）
            let leaving_history =
                self.last_query.trim().is_empty() && !self.query.trim().is_empty();
            if leaving_history {
                self.refilter();
                self.filter_sync.clear();
            } else {
                self.filter_sync.mark();
            }
        }
        // 输入去抖：文本立即更新，重过滤合并到停手 ~90ms 后，避免大索引/glob 时每次按键都全量扫描
        if self.filter_sync.ready() {
            self.refilter();
            self.filter_sync.clear();
        } else if self.filter_sync.dirty {
            ctx.request_repaint_after(Duration::from_millis(30));
        }

        self.ui_status_bar(ui, weak);

        if self.history_mode() {
            self.ui_history(ui, weak, &home);
        } else {
            self.ui_results(ui, weak, &home);
        }

        self.persist_session_if_changed(&ctx);
        self.persist_history_if_due(&ctx);
        self.show_settings_window(ui.ctx());
    }
}

impl Drop for SearchApp {
    fn drop(&mut self) {
        if self.session_sync.dirty {
            let sel = self.selected.map(|i| self.index.path(i).to_string());
            save_session(&SessionData {
                query: self.query.clone(),
                selected: sel,
            });
        }
        if self.history_sync.dirty {
            self.history.save();
        }
    }
}
