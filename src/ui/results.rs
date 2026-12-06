//! 结果列表：虚拟化渲染（单行绘制复用 `ui::row`）。

use eframe::egui;

use crate::app::{RowAction, SearchApp};
use crate::platform::open_parent;
use crate::ui::theme;

use super::row::{self, RowSpec};

impl SearchApp {
    pub(crate) fn ui_results(&mut self, ui: &mut egui::Ui, weak: egui::Color32, home: &str) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)))
            .show(ui, |ui| {
                let row_height = theme::ROW_HEIGHT;

                if self.filtered.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.28);
                            ui.label(egui::RichText::new("FileFound").size(30.0).color(weak));
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(if self.build.building() {
                                    "正在建立索引…"
                                } else if self.query.is_empty() {
                                    "输入关键词，开始查找本地文件"
                                } else {
                                    "没有匹配结果，换个关键词试试"
                                })
                                .size(15.0)
                                .color(weak),
                            );
                        });
                    });
                } else {
                    let avail_h = ui.available_height();
                    let pending = self.take_scroll_to();
                    let selected = self.selected;
                    let favorites: std::collections::HashSet<String> =
                        self.history.favorites.iter().cloned().collect();
                    let index = &self.index;
                    let filtered = &self.filtered;
                    let sys_icons = &self.sys_icons;
                    let hl_terms: Vec<String> = self
                        .query
                        .split_whitespace()
                        .map(|s| s.to_ascii_lowercase())
                        .collect();
                    let mut row_action: Option<(RowAction, String)> = None;
                    let mut new_selected: Option<usize> = None;

                    let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
                    if let Some(p) = pending {
                        let target = (p as f32 * row_height - avail_h * 0.5).max(0.0);
                        sa = sa.vertical_scroll_offset(target);
                    }

                    sa.show_rows(ui, row_height, filtered.len(), |ui, range| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for row_i in range {
                            let idx = filtered[row_i];
                            let path = index.path(idx);
                            let icon = sys_icons.get(ui.ctx(), path);
                            let hit = row::draw(
                                ui,
                                &RowSpec {
                                    path,
                                    home,
                                    weak,
                                    row_height,
                                    selected: selected == Some(idx),
                                    favorite: favorites.contains(path),
                                    hl_terms: &hl_terms,
                                    icon,
                                    allow_remove_recent: false,
                                },
                            );
                            if hit.select {
                                new_selected = Some(idx);
                            }
                            if hit.open {
                                row_action = Some((RowAction::Open, path.to_string()));
                            }
                            if let Some(a) = hit.action {
                                row_action = Some(a);
                            }
                        }
                    });

                    if let Some(idx) = new_selected {
                        self.selected = Some(idx);
                    }
                    if let Some((action, path)) = row_action {
                        match action {
                            RowAction::Open => self.open_file(&path),
                            RowAction::OpenParent => {
                                let _ = open_parent(&path);
                            }
                            RowAction::ToggleFavorite => self.toggle_favorite(&path),
                            RowAction::RemoveRecent => {}
                        }
                    }
                }
            });
    }
}
