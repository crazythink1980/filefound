//! 底部状态栏：文件数 · 匹配数 · 耗时 · 索引状态 + 快捷键提示。
use eframe::egui;

use crate::app::SearchApp;

impl SearchApp {
    pub(crate) fn ui_status_bar(&mut self, ui: &mut egui::Ui, weak: egui::Color32) {
        egui::Panel::bottom("ff_status")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 8)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} 个文件", self.index.len()))
                            .small()
                            .color(weak),
                    );
                    ui.label(egui::RichText::new("·").color(weak));
                    if self.history_mode() {
                        let (favs, recents) = self.history_rows();
                        ui.label(
                            egui::RichText::new(format!(
                                "收藏 {} · 最近 {}",
                                favs.len(),
                                recents.len()
                            ))
                            .small()
                            .color(weak),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(format!("匹配 {}", self.filtered.len()))
                                .small()
                                .color(weak),
                        );
                        ui.label(egui::RichText::new("·").color(weak));
                        ui.label(
                            egui::RichText::new(format!("{:.1} ms", self.filter_ms()))
                                .small()
                                .color(weak),
                        );
                    }
                    ui.label(egui::RichText::new("·").color(weak));
                    ui.label(
                        egui::RichText::new(if self.build.building() {
                            format!("索引中… {} 个文件", self.build.scanned())
                        } else if self.index.from_cache {
                            format!("缓存 {} ms", self.index.load_ms)
                        } else {
                            format!("索引 {} ms", self.index.build_ms)
                        })
                        .small()
                        .color(weak),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(
                                "上下键 选择 · Enter 打开 · Ctrl+Enter 目录 · Esc 退出",
                            )
                            .small()
                            .color(weak),
                        );
                    });
                });
            });
    }
}
