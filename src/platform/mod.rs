//! 平台相关能力（Linux）：桌面交互与单实例。
//!
//! - `open`：打开文件 / 定位到文件管理器 / file URI
//! - `instance`：单实例 socket 与接管握手
mod instance;
mod open;

pub(crate) use instance::{acquire_single_instance, sock_path, Acquire, IpcMsg};
pub use open::{open_parent, open_path};
