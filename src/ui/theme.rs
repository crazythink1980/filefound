//! UI 视觉常量与语义色：集中管理，避免散落的魔数与重复字面量。
use eframe::egui::Color32;

pub const ROW_HEIGHT: f32 = 34.0;
pub const HEADER_H: f32 = 38.0;
pub const GEAR_W: f32 = 34.0;

/// 主强调色（主按钮/链接）。
pub fn accent(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(90, 150, 245)
    } else {
        Color32::from_rgb(28, 96, 210)
    }
}

/// 命中高亮色（浅色主题用更深的橙，保证白底可读）。
pub fn highlight(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(255, 185, 40)
    } else {
        Color32::from_rgb(190, 110, 0)
    }
}

/// 错误/校验提示色。
pub fn danger(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(235, 100, 100)
    } else {
        Color32::from_rgb(190, 45, 45)
    }
}

/// 选中行左侧指示条。
pub fn selection_bar(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(120, 180, 255)
    } else {
        Color32::from_rgb(40, 110, 220)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_differ() {
        assert_ne!(accent(true), accent(false));
        assert_ne!(highlight(true), highlight(false));
        assert_ne!(danger(true), danger(false));
        assert_ne!(selection_bar(true), selection_bar(false));
    }
}
