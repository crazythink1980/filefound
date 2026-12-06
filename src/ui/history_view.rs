//! 空查询视图：最近搜索 + 收藏 + 最近打开（行绘制复用 `ui::row`）。

use eframe::egui;

use crate::app::{RowAction, SearchApp};
use crate::platform::open_parent;
use crate::ui::theme;

use super::row::{self, RowSpec};

impl SearchApp {
    /// 空查询时展示「最近搜索 / 收藏 / 最近打开」；全空时展示欢迎语。
    pub(crate) fn ui_history(&mut self, ui: &mut egui::Ui, weak: egui::Color32, home: &str) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)))
            .show(ui, |ui| {
                let (favs, recents) = self.history_rows();
                let searches = self.history.searches.clone();
                if favs.is_empty() && recents.is_empty() && searches.is_empty() {
                    welcome(ui, weak, self.build.building());
                    return;
                }

                let row_h = theme::ROW_HEIGHT;
                let sys_icons = &self.sys_icons;
                let sel = self.history_sel.clone();
                let mut new_sel: Option<String> = None;
                let mut open: Option<String> = None;
                let mut open_par: Option<String> = None;
                let mut toggle: Option<String> = None;
                let mut remove: Option<String> = None;
                let mut run_query: Option<String> = None;
                let mut remove_search: Option<String> = None;

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;

                        if !searches.is_empty() {
                            let (rq, rs) = search_chips(ui, &searches, weak);
                            if rq.is_some() {
                                run_query = rq;
                            }
                            if rs.is_some() {
                                remove_search = rs;
                            }
                        }

                        if !favs.is_empty() {
                            section_header(ui, "收藏", weak);
                            for p in &favs {
                                let icon = sys_icons.get(ui.ctx(), p);
                                file_row(
                                    ui,
                                    p,
                                    home,
                                    weak,
                                    row_h,
                                    icon,
                                    sel.as_deref() == Some(p.as_str()),
                                    true,
                                    &mut new_sel,
                                    &mut open,
                                    &mut open_par,
                                    &mut toggle,
                                    &mut remove,
                                );
                            }
                        }
                        if !recents.is_empty() {
                            ui.add_space(6.0);
                            section_header(ui, "最近打开", weak);
                            for p in &recents {
                                let icon = sys_icons.get(ui.ctx(), p);
                                file_row(
                                    ui,
                                    p,
                                    home,
                                    weak,
                                    row_h,
                                    icon,
                                    sel.as_deref() == Some(p.as_str()),
                                    false,
                                    &mut new_sel,
                                    &mut open,
                                    &mut open_par,
                                    &mut toggle,
                                    &mut remove,
                                );
                            }
                        }
                        ui.add_space(8.0);
                    });

                if let Some(q) = run_query {
                    self.set_query(q);
                }
                if let Some(q) = remove_search {
                    self.history.remove_search(&q);
                    self.mark_history_dirty();
                }
                if let Some(p) = new_sel {
                    self.history_sel = Some(p);
                }
                if let Some(p) = open {
                    self.open_file(&p);
                }
                if let Some(p) = open_par {
                    let _ = open_parent(&p);
                }
                if let Some(p) = toggle {
                    self.toggle_favorite(&p);
                }
                if let Some(p) = remove {
                    self.history.remove_recent(&p);
                    self.mark_history_dirty();
                    if self.history_sel.as_deref() == Some(p.as_str()) {
                        self.history_sel = None;
                    }
                }
            });
    }
}

fn welcome(ui: &mut egui::Ui, weak: egui::Color32, building: bool) {
    ui.centered_and_justified(|ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.28);
            ui.label(egui::RichText::new("FileFound").size(30.0).color(weak));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(if building {
                    "正在建立索引…"
                } else {
                    "输入关键词查找；Ctrl+D 收藏选中项"
                })
                .size(15.0)
                .color(weak),
            );
        });
    });
}

/// 「最近搜索」按钮组；返回 (要重跑的查询, 要移除的查询)。
fn search_chips(
    ui: &mut egui::Ui,
    searches: &[String],
    weak: egui::Color32,
) -> (Option<String>, Option<String>) {
    let mut run_query = None;
    let mut remove_search = None;
    section_header(ui, "最近搜索", weak);
    ui.horizontal_wrapped(|ui| {
        for q in searches {
            let resp = ui.add(egui::Button::new(q).min_size(egui::vec2(0.0, 26.0)));
            if resp.clicked() {
                run_query = Some(q.clone());
            }
            let qc = q.clone();
            resp.context_menu(|ui| {
                if ui.button("从最近搜索移除").clicked() {
                    remove_search = Some(qc.clone());
                    ui.close();
                }
            });
        }
    });
    ui.add_space(6.0);
    (run_query, remove_search)
}

fn section_header(ui: &mut egui::Ui, title: &str, weak: egui::Color32) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).small().color(weak));
    ui.add_space(2.0);
}

#[allow(clippy::too_many_arguments)]
fn file_row(
    ui: &mut egui::Ui,
    path: &str,
    home: &str,
    weak: egui::Color32,
    row_h: f32,
    icon: Option<egui::TextureHandle>,
    is_selected: bool,
    is_fav: bool,
    new_sel: &mut Option<String>,
    open: &mut Option<String>,
    open_par: &mut Option<String>,
    toggle: &mut Option<String>,
    remove: &mut Option<String>,
) {
    let hit = row::draw(
        ui,
        &RowSpec {
            path,
            home,
            weak,
            row_height: row_h,
            selected: is_selected,
            favorite: is_fav,
            hl_terms: &[],
            icon,
            allow_remove_recent: true,
        },
    );
    if hit.select {
        *new_sel = Some(path.to_string());
    }
    if hit.open {
        *open = Some(path.to_string());
    }
    if let Some((a, p)) = hit.action {
        match a {
            RowAction::Open => *open = Some(p),
            RowAction::OpenParent => *open_par = Some(p),
            RowAction::ToggleFavorite => *toggle = Some(p),
            RowAction::RemoveRecent => *remove = Some(p),
        }
    }
}
