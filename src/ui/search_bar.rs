//! 顶部搜索/工具条（放大镜 + 搜索框 + 清除 × + 设置齿轮），同时充当窗口拖动区。
use eframe::egui;

use crate::app::SearchApp;
use crate::ui::icons;
use crate::ui::theme;
use crate::ui::SettingsDraft;

impl SearchApp {
    /// 绘制顶部搜索栏；返回关键词是否发生变化（变化则调用方需重新过滤）。
    pub(crate) fn ui_search_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        weak: egui::Color32,
    ) -> bool {
        let mut query_changed = false;

        egui::Panel::top("ff_top")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)))
            .show(ui, |ui| {
                let drag_rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), 44.0),
                );
                let drag = ui.interact(
                    drag_rect,
                    egui::Id::unique("ff_drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                ui.horizontal(|ui| {
                    // 放大镜
                    let (icon_rect, _) = ui.allocate_exact_size(
                        egui::vec2(22.0, theme::HEADER_H),
                        egui::Sense::hover(),
                    );
                    icons::draw_magnifier(ui.painter(), icon_rect, weak);

                    let gear_w = theme::GEAR_W;
                    let gap = 10.0;
                    let input_w = (ui.available_width() - gear_w - gap - 24.0).max(160.0);

                    let resp = ui.add_sized(
                        egui::vec2(input_w, 38.0),
                        egui::TextEdit::singleline(&mut self.query)
                            .id(egui::Id::unique("filefound_search_input"))
                            .hint_text("搜索文件…（支持 ext:rs、*.md）")
                            .font(egui::FontId::proportional(16.0)),
                    );
                    if resp.changed() {
                        query_changed = true;
                    }

                    // 清空：搜索框内右侧，有内容时显示（矢量 ×）
                    if !self.query.is_empty() {
                        let cc = egui::pos2(resp.rect.right() - 16.0, resp.rect.center().y);
                        let crect = egui::Rect::from_center_size(cc, egui::vec2(22.0, 22.0));
                        let cresp =
                            ui.interact(crect, egui::Id::unique("ff_clear"), egui::Sense::click());
                        if cresp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().circle_filled(
                                cc,
                                9.0,
                                ui.visuals().widgets.hovered.bg_fill,
                            );
                        }
                        let col = ui.visuals().weak_text_color();
                        icons::draw_clear(ui.painter(), cc, col);
                        if cresp.clicked() {
                            self.query.clear();
                            query_changed = true;
                        }
                    }

                    ui.add_space(gap);

                    // 设置（齿轮图标）
                    let (grect, gresp) =
                        ui.allocate_exact_size(egui::vec2(gear_w, 38.0), egui::Sense::click());
                    let gcenter = grect.center();
                    if gresp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(
                            grect,
                            egui::CornerRadius::same(8),
                            ui.visuals().widgets.hovered.bg_fill,
                        );
                    }
                    let gcol = if gresp.hovered() {
                        ui.visuals().text_color()
                    } else {
                        weak
                    };
                    icons::draw_gear(ui.painter(), gcenter, self.gear_tex.as_ref(), gcol);
                    if gresp.clicked() {
                        self.draft = SettingsDraft::from_config(&self.config);
                        self.show_settings = true;
                    }
                });
            });

        query_changed
    }
}
