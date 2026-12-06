//! 结果/历史视图共享的单行渲染（图标徽标、命中高亮、大小/时间、收藏★、右键菜单）。
//!
//! 供 `ui::results`（虚拟化列表）与 `ui::history_view`（收藏/最近）复用，避免两套绘制漂移。

use eframe::egui;

use crate::app::RowAction;
use crate::ui::theme;

use super::{abbreviate, highlight_job, human_size, rel_time};

pub(crate) struct RowSpec<'a> {
    pub path: &'a str,
    pub home: &'a str,
    pub weak: egui::Color32,
    pub row_height: f32,
    pub selected: bool,
    pub favorite: bool,
    /// 命中高亮词（空则不高亮，用于历史视图）。
    pub hl_terms: &'a [String],
    /// 系统图标纹理（None 则用类型徽标回退）。
    pub icon: Option<egui::TextureHandle>,
    /// 是否在右键菜单提供“从最近打开移除”。
    pub allow_remove_recent: bool,
}

#[derive(Default)]
pub(crate) struct RowHit {
    pub select: bool,
    pub open: bool,
    pub action: Option<(RowAction, String)>,
}

pub(crate) fn draw(ui: &mut egui::Ui, s: &RowSpec<'_>) -> RowHit {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), s.row_height),
        egui::Sense::click(),
    );
    let inner = egui::Rect::from_min_max(
        rect.min + egui::vec2(10.0, 2.0),
        rect.max - egui::vec2(10.0, 2.0),
    );

    if s.selected {
        ui.painter().rect_filled(
            inner,
            egui::CornerRadius::same(8),
            ui.visuals().selection.bg_fill,
        );
        let bar = egui::Rect::from_min_size(
            egui::pos2(inner.left() + 2.0, inner.top() + 7.0),
            egui::vec2(3.0, inner.height() - 14.0),
        );
        ui.painter().rect_filled(
            bar,
            egui::CornerRadius::same(2),
            theme::selection_bar(ui.visuals().dark_mode),
        );
    } else if response.hovered() {
        ui.painter().rect_filled(
            inner,
            egui::CornerRadius::same(8),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }

    // 图标按物理像素对齐，纹理按同尺寸加载 → 1:1 贴图，减少模糊
    let ppp = ui.ctx().pixels_per_point();
    let target_px = (18.0 * ppp).round().max(16.0);
    let logical = target_px / ppp;
    let cx = inner.left() + 15.0;
    let cy = inner.center().y;
    let icon = egui::Rect::from_min_size(
        egui::pos2(
            ((cx - logical / 2.0) * ppp).round() / ppp,
            ((cy - logical / 2.0) * ppp).round() / ppp,
        ),
        egui::vec2(logical, logical),
    );
    match &s.icon {
        Some(tex) => {
            ui.painter().image(
                tex.id(),
                icon,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        None => crate::ui::icons::draw_type_badge(ui.painter(), icon, s.path),
    }

    let name_color = if s.selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    let dir_color = if s.selected {
        ui.visuals().selection.stroke.color.linear_multiply(0.85)
    } else {
        s.weak
    };

    // 右侧元信息先算宽度，给左侧“文件名 + 目录”预留空间
    let (size_b, mtime) = std::fs::metadata(s.path)
        .map(|m| (m.len(), m.modified().ok()))
        .unwrap_or((0, None));
    let right_text = format!("{} · {}", human_size(size_b), rel_time(mtime));
    let right_galley =
        ui.painter()
            .layout_no_wrap(right_text, egui::FontId::proportional(11.0), s.weak);
    let right_pos = egui::pos2(
        inner.right() - 6.0 - right_galley.size().x,
        inner.center().y - right_galley.size().y * 0.5,
    );
    let mut name_right = right_pos.x - 10.0;
    if s.favorite {
        ui.painter().text(
            egui::pos2(name_right, inner.center().y),
            egui::Align2::RIGHT_CENTER,
            "★",
            egui::FontId::proportional(12.0),
            theme::accent(ui.visuals().dark_mode),
        );
        name_right -= 16.0;
    }

    // 左侧：文件名始终可见；目录过长从左侧省略为 “…/尾段/”；文件名自身过长则中间省略保留扩展名
    let text_start = icon.right() + 8.0;
    let avail = (name_right - text_start).max(24.0);
    let disp = abbreviate(s.path, s.home);
    let name_start = disp.rfind('/').map(|p| p + 1).unwrap_or(0);
    let fitted = fit_path(ui, &disp, name_start, avail);
    let fitted_name_start = fitted.rfind('/').map(|p| p + 1).unwrap_or(0);
    let job = highlight_job(
        &fitted,
        s.hl_terms,
        fitted_name_start,
        dir_color,
        name_color,
        theme::highlight(ui.visuals().dark_mode),
    );
    let galley = ui.painter().layout_job(job);
    let text_pos = egui::pos2(text_start, inner.center().y - galley.size().y * 0.5);
    let name_clip = egui::Rect::from_min_max(
        inner.min,
        egui::pos2(name_right.max(text_start), inner.max.y),
    );
    ui.painter()
        .with_clip_rect(name_clip)
        .galley(text_pos, galley, name_color);
    ui.painter()
        .with_clip_rect(inner)
        .galley(right_pos, right_galley, s.weak);

    let mut hit = RowHit {
        select: response.clicked() || response.secondary_clicked(),
        open: response.double_clicked(),
        action: None,
    };

    let path = s.path.to_string();
    response.context_menu(|ui| {
        ui.style_mut().spacing.button_padding = egui::vec2(12.0, 8.0);
        ui.style_mut().spacing.item_spacing.y = 6.0;
        if ui.button("打开文件").clicked() {
            hit.action = Some((RowAction::Open, path.clone()));
            ui.close();
        }
        if ui.button("打开所在文件夹").clicked() {
            hit.action = Some((RowAction::OpenParent, path.clone()));
            ui.close();
        }
        if ui.button("复制路径").clicked() {
            ui.ctx().copy_text(path.clone());
            ui.close();
        }
        if ui
            .button(if s.favorite { "取消收藏" } else { "收藏" })
            .clicked()
        {
            hit.action = Some((RowAction::ToggleFavorite, path.clone()));
            ui.close();
        }
        if s.allow_remove_recent && ui.button("从最近打开移除").clicked() {
            hit.action = Some((RowAction::RemoveRecent, path.clone()));
            ui.close();
        }
    });
    response.on_hover_text(s.path);
    hit
}

/// 文本宽度（用与 highlight_job 一致的字号测量）。
fn text_w(ui: &egui::Ui, s: &str, font: &egui::FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE)
        .size()
        .x
}

/// 让“文件名”始终可见：文件名过长时中间省略保留扩展名；目录过长时从左侧省略为 “…/尾段/”。
fn fit_path(ui: &egui::Ui, disp: &str, name_start: usize, avail: f32) -> String {
    let font = egui::FontId::proportional(14.0);
    if text_w(ui, disp, &font) <= avail {
        return disp.to_string();
    }
    let split = name_start.min(disp.len());
    let (dir, name) = disp.split_at(split);
    let name_fit = elide_middle(ui, name, avail, &font);
    let sep = "…/";
    let dir_trim = dir.trim_end_matches('/');
    if dir_trim.is_empty() {
        return name_fit;
    }
    let remain = avail - text_w(ui, &name_fit, &font) - text_w(ui, sep, &font);
    if remain <= 0.0 {
        return name_fit;
    }
    let chars: Vec<char> = dir_trim.chars().collect();
    let build = |n: usize| -> String {
        let suffix: String = chars[chars.len() - n..].iter().collect();
        format!("{sep}{suffix}/{name_fit}")
    };
    // 二分找最长可用目录尾段（宽度随 n 单调递增）
    let (mut lo, mut hi, mut best) = (1usize, chars.len(), 0usize);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        if text_w(ui, &build(mid), &font) <= avail {
            best = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    if best == 0 {
        name_fit
    } else {
        build(best)
    }
}

/// 中间省略：保留前缀 + “…” + 扩展名/尾部。
fn elide_middle(ui: &egui::Ui, s: &str, max: f32, font: &egui::FontId) -> String {
    if text_w(ui, s, font) <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let ext_len = s
        .rfind('.')
        .map(|d| s[d..].chars().count())
        .unwrap_or(0)
        .min(chars.len());
    let max_keep = chars.len() - ext_len;
    let build = |keep: usize| -> String {
        let mut out: String = chars[..keep].iter().collect();
        out.push('…');
        out.extend(chars[chars.len() - ext_len..].iter());
        out
    };
    let (mut lo, mut hi, mut best) = (0usize, max_keep, None::<usize>);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        if text_w(ui, &build(mid), font) <= max {
            best = Some(mid);
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    match best {
        Some(k) => build(k),
        None => "…".to_string(),
    }
}
