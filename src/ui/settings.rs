//! 设置窗口：配置草稿、分区表单、保存与重建判定。
//!
//! 各分区拆成独立小函数，主函数只负责打开/取消/保存/重建的编排。

use std::path::PathBuf;

use eframe::egui;

use crate::app::SearchApp;
use crate::config::Config;
use crate::ui::theme;

use super::{human_size, settings_section};

/// 设置表单的编辑草稿（文本缓冲区 + 布尔值），保存时转回 `Config`。
pub(crate) struct SettingsDraft {
    dirs_text: String,
    hidden: bool,
    skip_symlinks: bool,
    ignore_text: String,
    theme: String,
    reconcile_text: String,
    empty_view: String,
}

impl SettingsDraft {
    pub(crate) fn from_config(c: &Config) -> Self {
        Self {
            dirs_text: c
                .search_dirs
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            hidden: c.search_hidden,
            skip_symlinks: c.skip_symlinks,
            ignore_text: c.ignore_names.join("\n"),
            theme: c.theme.clone(),
            reconcile_text: c.reconcile_minutes.to_string(),
            empty_view: c.empty_view.clone(),
        }
    }

    fn to_config(&self) -> Config {
        let search_dirs: Vec<PathBuf> = self
            .dirs_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect();
        let ignore_names: Vec<String> = self
            .ignore_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        let reconcile_minutes = self.reconcile_text.trim().parse::<u64>().unwrap_or(10);
        Config {
            theme: self.theme.clone(),
            search_dirs,
            search_hidden: self.hidden,
            skip_symlinks: self.skip_symlinks,
            ignore_names,
            reconcile_minutes,
            empty_view: self.empty_view.clone(),
        }
    }
}

/// 设置窗口展示的索引进度/缓存状态快照。
struct StatusInfo {
    idx_len: usize,
    cache_path: String,
    cache_bytes: u64,
    building: bool,
    scanned: u64,
    build_ms: u128,
    load_ms: u128,
    from_cache: bool,
}

impl SearchApp {
    pub(crate) fn show_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = self.show_settings;
        let mut save = false;
        let mut cancel = false;
        let mut reindex = false;

        // 在借用 draft 前先取出状态（避免借用冲突）
        let cache_path = Config::cache_path();
        let status = StatusInfo {
            idx_len: self.index.len(),
            cache_path: cache_path.display().to_string(),
            cache_bytes: std::fs::metadata(&cache_path).map(|m| m.len()).unwrap_or(0),
            building: self.build.building(),
            scanned: self.build.scanned(),
            build_ms: self.index.build_ms,
            load_ms: self.index.load_ms,
            from_cache: self.index.from_cache,
        };

        let draft = &mut self.draft;
        egui::Window::new("设置")
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(600.0)
            .min_width(480.0)
            .show(ctx, |ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(8.0, 8.0);
                ui.style_mut().spacing.button_padding = egui::vec2(14.0, 7.0);

                egui::ScrollArea::vertical()
                    .max_height(460.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        scope_section(ui, draft);
                        ignore_section(ui, draft);
                        appearance_section(ui, draft);
                        index_section(ui, draft, &mut reindex);
                        status_section(ui, &status);
                        shortcuts_section(ui);
                    });

                footer(ui, &mut save, &mut cancel);
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(format!("配置文件：{}", Config::config_path().display()))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            });

        if reindex {
            self.start_build();
            self.show_settings = false;
            return;
        }

        if save {
            let new_config = self.draft.to_config();
            let need_reindex = new_config.search_dirs != self.config.search_dirs
                || new_config.search_hidden != self.config.search_hidden
                || new_config.skip_symlinks != self.config.skip_symlinks
                || new_config.ignore_names != self.config.ignore_names;
            let theme_changed = new_config.theme != self.config.theme;
            if let Err(e) = new_config.save() {
                crate::logging::error(format!("保存配置失败: {e}"));
            }
            self.config = new_config;
            if theme_changed {
                ctx.set_theme(self.config.theme_preference());
            }
            self.show_settings = false;
            if need_reindex {
                self.start_build();
            }
        } else if cancel || !open {
            self.show_settings = false;
        }
    }
}

fn scope_section(ui: &mut egui::Ui, draft: &mut SettingsDraft) {
    settings_section(ui, "搜索范围");
    ui.label(egui::RichText::new("搜索目录（每行一个）").strong());
    ui.add(
        egui::TextEdit::multiline(&mut draft.dirs_text)
            .desired_rows(4)
            .desired_width(f32::INFINITY)
            .hint_text("例如：\n/home/me/Documents\n/home/me/Projects")
            .code_editor(),
    );
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut draft.hidden, "搜索隐藏文件");
        ui.add_space(12.0);
        ui.checkbox(&mut draft.skip_symlinks, "跳过符号链接");
    });
}

fn ignore_section(ui: &mut egui::Ui, draft: &mut SettingsDraft) {
    settings_section(ui, "忽略规则");
    ui.label(egui::RichText::new("忽略的目录/文件名（每行一个，精确匹配）").strong());
    ui.add(
        egui::TextEdit::multiline(&mut draft.ignore_text)
            .desired_rows(5)
            .desired_width(f32::INFINITY)
            .hint_text("例如：node_modules\n.git\ntarget")
            .code_editor(),
    );
}

fn appearance_section(ui: &mut egui::Ui, draft: &mut SettingsDraft) {
    settings_section(ui, "外观");
    ui.horizontal(|ui| {
        ui.label("主题");
        egui::ComboBox::from_id_salt("theme_combo")
            .width(140.0)
            .selected_text(match draft.theme.as_str() {
                "light" => "浅色",
                _ => "深色",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.theme, "dark".into(), "深色");
                ui.selectable_value(&mut draft.theme, "light".into(), "浅色");
            });
    });
    ui.horizontal(|ui| {
        ui.label("空搜索时");
        egui::ComboBox::from_id_salt("empty_view_combo")
            .width(180.0)
            .selected_text(match draft.empty_view.as_str() {
                "all" => "显示全部文件",
                _ => "最近打开 + 收藏",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.empty_view, "history".into(), "最近打开 + 收藏");
                ui.selectable_value(&mut draft.empty_view, "all".into(), "显示全部文件");
            });
    });
}

fn index_section(ui: &mut egui::Ui, draft: &mut SettingsDraft, reindex: &mut bool) {
    settings_section(ui, "索引");
    ui.horizontal(|ui| {
        ui.label("缓存自动刷新间隔");
        ui.add(egui::TextEdit::singleline(&mut draft.reconcile_text).desired_width(56.0));
        ui.label("分钟");
        ui.label(
            egui::RichText::new("（0 = 不自动刷新）")
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
    if draft.reconcile_text.trim().parse::<u64>().is_err() {
        ui.label(
            egui::RichText::new("请输入非负整数")
                .small()
                .color(theme::danger(ui.visuals().dark_mode)),
        );
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui
            .add(egui::Button::new("立即重建索引").min_size(egui::vec2(110.0, 28.0)))
            .clicked()
        {
            *reindex = true;
        }
        ui.label(
            egui::RichText::new("（后台进行，窗口不阻塞）")
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
}

fn status_section(ui: &mut egui::Ui, s: &StatusInfo) {
    settings_section(ui, "状态");
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("索引 {} 个文件", s.idx_len));
        ui.label(egui::RichText::new("·").color(ui.visuals().weak_text_color()));
        if s.building {
            ui.label(format!("索引中… {} 个文件", s.scanned));
        } else if s.from_cache {
            ui.label(format!("缓存加载 {} ms", s.load_ms));
        } else {
            ui.label(format!("构建 {} ms", s.build_ms));
        }
    });
    ui.label(
        egui::RichText::new(format!(
            "缓存文件：{}（{}）",
            s.cache_path,
            human_size(s.cache_bytes)
        ))
        .small()
        .color(ui.visuals().weak_text_color()),
    );
}

fn shortcuts_section(ui: &mut egui::Ui) {
    settings_section(ui, "快捷键");
    for (key, desc) in [
        ("↑ / ↓", "选择（PageUp/PageDown、Home/End 亦可）"),
        ("Enter", "打开文件"),
        ("Ctrl+Enter", "打开所在文件夹"),
        ("Ctrl+C", "复制路径"),
        ("Ctrl+D", "收藏 / 取消收藏"),
        ("Esc", "关闭窗口"),
    ] {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(key)
                    .monospace()
                    .strong()
                    .color(ui.visuals().text_color()),
            );
            ui.label(
                egui::RichText::new(desc)
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        });
    }
}

fn footer(ui: &mut egui::Ui, save: &mut bool, cancel: &mut bool) {
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("修改搜索目录/隐藏/符号链接/忽略项后会自动重建索引")
                .small()
                .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(egui::RichText::new("保存").color(egui::Color32::WHITE))
                        .fill(theme::accent(ui.visuals().dark_mode))
                        .min_size(egui::vec2(84.0, 30.0)),
                )
                .clicked()
            {
                *save = true;
            }
            if ui
                .add(egui::Button::new("取消").min_size(egui::vec2(72.0, 30.0)))
                .clicked()
            {
                *cancel = true;
            }
        });
    });
}
