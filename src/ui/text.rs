//! 文本与展示辅助：命中高亮排版、路径缩写、扩展名配色、设置小节标题。
//! 与 `SearchApp` 状态无关，便于单独测试与复用。
use eframe::egui;
use memchr::memmem;

/// 设置窗口的分区标题。
pub(crate) fn settings_section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title).strong().size(14.0));
    ui.add_space(2.0);
}

/// 构造带命中高亮的单行文本布局：命中片段用 hl 颜色，文件名用 name 颜色，目录用 dir 颜色。
pub(crate) fn highlight_job(
    text: &str,
    terms: &[String],
    name_start: usize,
    dir_color: egui::Color32,
    name_color: egui::Color32,
    hl_color: egui::Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;

    let lower = text.to_ascii_lowercase();
    let lb = lower.as_bytes();
    let mut marks = vec![false; text.len()];
    for t in terms {
        if t.is_empty() {
            continue;
        }
        let tb = t.as_bytes();
        if tb.len() > lb.len() {
            continue;
        }
        let mut start = 0usize;
        while let Some(pos) = memmem::find(&lb[start..], tb) {
            let abs = start + pos;
            for m in marks.iter_mut().take(abs + tb.len()).skip(abs) {
                *m = true;
            }
            start = abs + tb.len();
        }
    }

    let dir_fmt = egui::TextFormat {
        font_id: egui::FontId::proportional(14.0),
        color: dir_color,
        ..Default::default()
    };
    let name_fmt = egui::TextFormat {
        font_id: egui::FontId::proportional(14.0),
        color: name_color,
        ..Default::default()
    };
    let hl_fmt = egui::TextFormat {
        font_id: egui::FontId::proportional(14.0),
        color: hl_color,
        ..Default::default()
    };

    if text.is_empty() {
        return job;
    }

    let class = |i: usize| -> u8 {
        if marks[i] {
            2
        } else if i >= name_start {
            1
        } else {
            0
        }
    };

    let mut seg_start = 0usize;
    let mut cur = class(0);
    for i in 1..=text.len() {
        let c = if i < text.len() { class(i) } else { 255 };
        if c != cur {
            let fmt = match cur {
                2 => hl_fmt.clone(),
                1 => name_fmt.clone(),
                _ => dir_fmt.clone(),
            };
            job.append(&text[seg_start..i], 0.0, fmt);
            seg_start = i;
            cur = c;
        }
    }
    job
}

/// 把 `$HOME` 前缀缩成 `~`，便于阅读。
pub(crate) fn abbreviate(path: &str, home: &str) -> String {
    if !home.is_empty() {
        if path == home {
            return "~".to_string();
        }
        if let Some(rest) = path.strip_prefix(home) {
            if rest.starts_with('/') {
                return format!("~{rest}");
            }
        }
    }
    path.to_string()
}

/// 按扩展名给一个低饱和度图标色。
pub(crate) fn ext_color(path: &str) -> egui::Color32 {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => egui::Color32::from_rgb(222, 143, 90),
        "toml" | "yaml" | "yml" | "json" | "ini" | "conf" => egui::Color32::from_rgb(150, 180, 120),
        "md" | "txt" | "rst" => egui::Color32::from_rgb(120, 160, 210),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" => {
            egui::Color32::from_rgb(210, 120, 160)
        }
        "pdf" => egui::Color32::from_rgb(220, 90, 90),
        "zip" | "tar" | "gz" | "xz" | "7z" | "rar" => egui::Color32::from_rgb(190, 160, 90),
        "sh" | "bash" | "zsh" | "py" | "js" | "ts" | "go" | "c" | "cpp" | "h" | "java" => {
            egui::Color32::from_rgb(110, 190, 170)
        }
        _ => egui::Color32::from_rgb(140, 145, 155),
    }
}

#[cfg(test)]
mod tests {
    use super::{abbreviate, ext_color};
    use eframe::egui::Color32;

    #[test]
    fn abbreviate_home_prefix() {
        assert_eq!(abbreviate("/home/u/x.txt", "/home/u"), "~/x.txt");
        assert_eq!(abbreviate("/home/u", "/home/u"), "~");
        // 仅前缀相同但不是目录边界：不改写
        assert_eq!(abbreviate("/home/user/x", "/home/u"), "/home/user/x");
        // 空 HOME
        assert_eq!(abbreviate("/a/b", ""), "/a/b");
    }

    #[test]
    fn ext_color_known_types() {
        assert_eq!(ext_color("/a/b.rs"), Color32::from_rgb(222, 143, 90));
        assert_eq!(ext_color("/a/b.pdf"), Color32::from_rgb(220, 90, 90));
        // 无扩展名走默认色
        assert_eq!(ext_color("/a/b"), Color32::from_rgb(140, 145, 155));
        // 大小写无关
        assert_eq!(ext_color("/a/B.RS"), Color32::from_rgb(222, 143, 90));
    }
}

/// 人类可读文件大小。
pub(crate) fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.1} GB", b / GB)
    }
}

/// 相对修改时间（无第三方依赖）。
pub(crate) fn rel_time(mtime: Option<std::time::SystemTime>) -> String {
    let Some(t) = mtime else {
        return String::new();
    };
    let Ok(d) = std::time::SystemTime::now().duration_since(t) else {
        return String::new();
    };
    let s = d.as_secs();
    if s < 60 {
        "刚刚".to_string()
    } else if s < 3600 {
        format!("{} 分钟前", s / 60)
    } else if s < 86_400 {
        format!("{} 小时前", s / 3600)
    } else if s < 86_400 * 30 {
        format!("{} 天前", s / 86_400)
    } else if s < 86_400 * 365 {
        format!("{} 个月前", s / (86_400 * 30))
    } else {
        format!("{} 年前", s / (86_400 * 365))
    }
}

#[cfg(test)]
mod meta_tests {
    use super::{human_size, rel_time};
    use std::time::{Duration, SystemTime};

    #[test]
    fn human_size_units() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1024 * 1024), "1.0 MB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn rel_time_buckets() {
        let now = SystemTime::now();
        assert_eq!(rel_time(Some(now - Duration::from_secs(5))), "刚刚");
        assert_eq!(rel_time(Some(now - Duration::from_secs(120))), "2 分钟前");
        assert_eq!(rel_time(Some(now - Duration::from_secs(7200))), "2 小时前");
        assert_eq!(
            rel_time(Some(now - Duration::from_secs(86_400 * 2))),
            "2 天前"
        );
        assert_eq!(rel_time(None), "");
    }
}
