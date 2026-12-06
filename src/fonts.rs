use std::path::{Path, PathBuf};

use eframe::egui;

/// 按优先级探测中文字体；全部不存在时用 fc-match 兜底
const CANDIDATES: &[&str] = &[
    "/usr/share/fonts/opentype/source-han-cjk/SourceHanSansSC-Regular.otf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.otf.ttc",
    "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    "/usr/share/fonts/windows/msyh.ttf",
    "/usr/share/fonts/windows/simhei.ttf",
];

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    match find_cjk_font() {
        Some(path) => match std::fs::read(&path) {
            Ok(bytes) => {
                eprintln!("加载中文字体: {}", path.display());
                fonts
                    .font_data
                    .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
                // 插到两个家族首位：中日韩字形优先由该字体提供（其 Latin 字形也会被优先使用，
                // 这是有意的：保证中英混排风格一致）
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    fonts
                        .families
                        .entry(family)
                        .or_default()
                        .insert(0, "cjk".to_owned());
                }
            }
            Err(e) => crate::logging::warn(format!("读取字体失败 {}: {e}", path.display())),
        },
        None => crate::logging::warn("未找到中文字体，中文可能显示为方块"),
    }

    ctx.set_fonts(fonts);
}

fn find_cjk_font() -> Option<PathBuf> {
    for p in CANDIDATES {
        if Path::new(p).exists() {
            return Some(PathBuf::from(p));
        }
    }

    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "sans-serif:lang=zh:weight=regular"])
        .output()
        .ok()?;
    let p = String::from_utf8_lossy(&out.stdout).to_string();
    if Path::new(&p).exists() {
        Some(PathBuf::from(p))
    } else {
        None
    }
}
