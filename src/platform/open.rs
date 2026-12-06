//! 用默认程序打开文件、在文件管理器中定位、路径转 file URI。
//! Linux-only；移植时在此提供 `#[cfg]` 分支实现。
use std::path::Path;

/// 用默认程序打开路径。`xdg-open` 会立即返回，因此在后台线程等待退出码：
/// 失败时打印一行日志（GUI 无终端，用户看不到静默失败），并回收子进程避免僵尸。
pub fn open_path(path: &str) -> std::io::Result<()> {
    spawn_and_reap("xdg-open", path)
}

pub fn open_parent(path: &str) -> std::io::Result<()> {
    let uri = path_to_file_uri(path);
    if try_show_items(&uri) {
        return Ok(());
    }
    let parent = Path::new(path).parent().unwrap_or(Path::new(path));
    spawn_and_reap("xdg-open", &parent.to_string_lossy())
}

fn spawn_and_reap(program: &str, arg: &str) -> std::io::Result<()> {
    let child = std::process::Command::new(program).arg(arg).spawn()?;
    let program = program.to_string();
    let arg_owned = arg.to_string();
    std::thread::spawn(move || {
        let mut child = child;
        match child.wait() {
            Ok(st) if !st.success() => {
                crate::logging::warn(format!("{program} 失败（{st}）：{arg_owned}"));
            }
            Ok(_) => {}
            Err(e) => crate::logging::warn(format!("等待 {program} 退出失败：{e}")),
        }
    });
    Ok(())
}

fn try_show_items(file_uri: &str) -> bool {
    let uris_arg = format!("['{}']", file_uri);
    match std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
            "--method",
            "org.freedesktop.FileManager1.ShowItems",
            &uris_arg,
            "",
        ])
        .output()
    {
        Ok(o) if o.status.success() => true,
        Ok(_) => false,
        Err(_) => false,
    }
}

/// 路径转 `file://` URI。逐字节百分号编码（UTF-8 多字节会被正确编码）。
/// 注意：`'` 与 `\` 也必须编码 —— 该 URI 会被放进 GVariant 单引号字面量里传给 gdbus，
/// 未转义会破坏 GVariant 解析（实测 `it's.txt` 会失败）。
fn path_to_file_uri(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut uri = String::with_capacity(path.len() + 8);
    uri.push_str("file://");
    for &b in path.as_bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'/'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'!'
            | b'$'
            | b'&'
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b':'
            | b'@' => uri.push(b as char),
            _ => {
                uri.push('%');
                uri.push(HEX[(b >> 4) as usize] as char);
                uri.push(HEX[(b & 0x0f) as usize] as char);
            }
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::path_to_file_uri;

    #[test]
    fn uri_percent_encoding() {
        // 普通路径保持原样
        assert_eq!(path_to_file_uri("/tmp/a-b_c.d"), "file:///tmp/a-b_c.d");
        // 单引号必须编码（否则 GVariant 字面量解析失败）
        assert_eq!(path_to_file_uri("/tmp/a'b"), "file:///tmp/a%27b");
        // 反斜杠必须编码
        assert_eq!(path_to_file_uri("/tmp/a\\b"), "file:///tmp/a%5Cb");
        // 空格与井号
        assert_eq!(path_to_file_uri("/tmp/a b#c"), "file:///tmp/a%20b%23c");
        // UTF-8 多字节逐字节编码
        assert_eq!(
            path_to_file_uri("/tmp/中文"),
            "file:///tmp/%E4%B8%AD%E6%96%87"
        );
    }
}
