//! UI 层：状态栏、搜索栏、结果列表、设置窗口，以及主题/图标/文本辅助。
//!
//! 各 `ui_*` 方法以 `impl SearchApp` 形式分布在本模块的子文件中，
//! `app.rs` 只负责状态与编排。
pub(crate) mod icons;
pub(crate) mod text;
pub(crate) mod theme;

mod history_view;
mod results;
mod row;
mod search_bar;
mod settings;
mod status;

pub(crate) use settings::SettingsDraft;
pub(crate) use text::{abbreviate, highlight_job, human_size, rel_time, settings_section};
