//! 界面图标绘制与贴图：放大镜、清除 ×、设置齿轮。
//! 全部用矢量或内嵌单色 PNG，不依赖字体字形。
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, TextureHandle};

/// 载入内嵌的标准齿轮图标（白色单色 + 平滑 alpha，按主题色着色）。
pub fn load_gear_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    match image::load_from_memory(include_bytes!("../../assets/settings.png")) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            Some(ctx.load_texture("ff_gear", color, egui::TextureOptions::LINEAR))
        }
        Err(e) => {
            crate::logging::warn(format!("加载设置图标失败: {e}"));
            None
        }
    }
}

/// 放大镜图标，尺寸按 `rect` 短边归一化（默认按 22px 设计）。
pub fn draw_magnifier(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let k = (rect.height().min(rect.width()) / 38.0).clamp(0.6, 2.0);
    let stroke = Stroke::new(1.6 * k, color);
    painter.circle_stroke(c + egui::vec2(-1.0, -1.0) * k, 5.5 * k, stroke);
    painter.line_segment(
        [c + egui::vec2(3.0, 3.0) * k, c + egui::vec2(8.5, 8.5) * k],
        stroke,
    );
}

/// 清除按钮的 × 图形。
pub fn draw_clear(painter: &Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.6, color);
    let d = 4.0;
    painter.line_segment([center + egui::vec2(-d, -d), center + egui::vec2(d, d)], s);
    painter.line_segment([center + egui::vec2(-d, d), center + egui::vec2(d, -d)], s);
}

/// 绘制设置齿轮：有纹理就贴图（20px），否则退化为圆环。
pub fn draw_gear(painter: &Painter, center: Pos2, tex: Option<&TextureHandle>, color: Color32) {
    if let Some(t) = tex {
        let rect = Rect::from_center_size(center, egui::vec2(20.0, 20.0));
        painter.image(
            t.id(),
            rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            color,
        );
    } else {
        painter.circle_stroke(center, 7.0, Stroke::new(1.5, color));
    }
}

/// 绘制「类型图标」：按扩展名配色的圆角块 + 扩展名前 3 位文字（对比色）。
pub(crate) fn draw_type_badge(painter: &egui::Painter, rect: egui::Rect, path: &str) {
    let color = crate::ui::text::ext_color(path);
    painter.rect_filled(rect, egui::CornerRadius::same(4), color);

    let label = ext_label(path);
    if label.is_empty() {
        return;
    }
    // 依据背景亮度选黑/白文字，保证可读
    let l = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    let text_color = if l > 150.0 {
        egui::Color32::from_rgb(20, 20, 20)
    } else {
        egui::Color32::WHITE
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(9.0),
        text_color,
    );
}

/// 取扩展名前 3 位（大写）；无扩展名返回空串。
fn ext_label(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            ext.chars().take(3).collect::<String>().to_ascii_uppercase()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::ext_label;

    #[test]
    fn ext_label_rules() {
        assert_eq!(ext_label("/a/b.Rs"), "RS");
        assert_eq!(ext_label("/a/b.tar.gz"), "GZ");
        assert_eq!(ext_label("/a/b"), "");
        assert_eq!(ext_label("/a/.bashrc"), "");
        assert_eq!(ext_label("/a/x.pdf"), "PDF");
    }
}

// ---------------- 系统图标（freedesktop 主题 PNG），按图标名缓存 ----------------

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

/// 图标纹理缓存：key 为图标名（如 `text-x-generic`），None 表示已尝试但未找到。
#[derive(Default)]
pub(crate) struct IconCache {
    map: RefCell<HashMap<(&'static str, u32), Option<egui::TextureHandle>>>,
}

impl IconCache {
    /// 取某个文件对应的系统图标纹理；找不到返回 None（调用方回退类型徽标）。
    pub(crate) fn get(&self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        let name = icon_name_for(path)?;
        // 按物理像素缩放，1:1 贴图，避免运行时放大导致模糊
        let target = (18.0 * ctx.pixels_per_point()).round().max(16.0) as u32;
        let key = (name, target);
        if let Some(slot) = self.map.borrow().get(&key) {
            return slot.clone();
        }
        let loaded = load_theme_icon(ctx, name, target);
        self.map.borrow_mut().insert(key, loaded.clone());
        loaded
    }
}

/// 扩展名 → freedesktop 图标名（只覆盖常见类型；未覆盖返回 None）。
fn icon_name_for(path: &str) -> Option<&'static str> {
    let ext = path
        .rsplit('/')
        .next()
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    Some(match ext.as_str() {
        "rs" | "c" | "h" | "cpp" | "cc" | "py" | "js" | "ts" | "go" | "java" | "sh" | "bash"
        | "zsh" | "rb" | "lua" | "php" | "pl" | "swift" | "kt" => "text-x-script",
        "txt" | "md" | "rst" | "log" | "toml" | "yaml" | "yml" | "ini" | "conf" | "json"
        | "xml" | "csv" => "text-x-generic",
        "html" | "htm" => "text-html",
        "pdf" => "application-pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "ico" => {
            "image-x-generic"
        }
        "zip" | "tar" | "gz" | "xz" | "7z" | "rar" | "zst" | "bz2" => "package-x-generic",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => "audio-x-generic",
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" => "video-x-generic",
        "doc" | "docx" | "odt" | "rtf" => "x-office-document",
        "xls" | "xlsx" | "ods" => "x-office-spreadsheet",
        "ppt" | "pptx" | "odp" => "x-office-presentation",
        "ttf" | "otf" | "woff" | "woff2" => "font-x-generic",
        "so" | "o" | "a" | "bin" | "exe" => "application-x-executable",
        _ => return None,
    })
}

/// 在常见图标主题目录中查找 `<name>.png` 并加载为纹理。
fn load_theme_icon(ctx: &egui::Context, name: &str, target_px: u32) -> Option<egui::TextureHandle> {
    let file = find_icon_png(name)?;
    let bytes = std::fs::read(&file).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    // 用 Lanczos 在 CPU 端高质量缩放到目标物理尺寸，再 1:1 贴图（比 GPU 线性缩放清晰）
    let resized = if img.width() != target_px || img.height() != target_px {
        image::imageops::resize(
            &img,
            target_px,
            target_px,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    let (w, h) = resized.dimensions();
    let color =
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], resized.as_raw());
    Some(ctx.load_texture(
        format!("fficon:{name}:{target_px}"),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

fn find_icon_png(name: &str) -> Option<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        if !x.is_empty() {
            bases.push(PathBuf::from(x).join("icons"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        bases.push(PathBuf::from(home).join(".local/share/icons"));
    }
    bases.push(PathBuf::from("/usr/share/icons"));
    bases.push(PathBuf::from("/usr/local/share/icons"));

    // 常见主题优先；hicolor 兜底
    let themes = [
        "hicolor",
        "Adwaita",
        "Yaru",
        "breeze",
        "breeze-dark",
        "Papirus",
        "Papirus-Dark",
        "deepin",
        "bloom",
        "bloom-dark",
    ];
    // 优先较大的源图（缩放更清晰），最后才用极小图兜底
    let sizes = [
        "256x256", "128x128", "96x96", "64x64", "48x48", "32x32", "24x24", "22x22", "16x16",
    ];
    for base in &bases {
        for theme in themes {
            for size in sizes {
                let p = base
                    .join(theme)
                    .join(size)
                    .join("mimetypes")
                    .join(format!("{name}.png"));
                if p.is_file() {
                    return Some(p);
                }
            }
            // 少数主题把 png 直接放在 mimetypes 下
            let p = base
                .join(theme)
                .join("mimetypes")
                .join(format!("{name}.png"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod sys_tests {
    use super::icon_name_for;

    #[test]
    fn icon_name_mapping() {
        assert_eq!(icon_name_for("/a/b.rs"), Some("text-x-script"));
        assert_eq!(icon_name_for("/a/b.PDF"), Some("application-pdf"));
        assert_eq!(icon_name_for("/a/b.tar.gz"), Some("package-x-generic"));
        assert_eq!(icon_name_for("/a/b"), None);
        assert_eq!(icon_name_for("/a/.bashrc"), None);
    }
}
