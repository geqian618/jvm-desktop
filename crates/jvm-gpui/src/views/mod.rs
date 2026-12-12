//! 页面与窗口骨架：每个页面对应前端 `src/views/` 里的一个视图。

mod available;
mod installed;
mod logs;
mod projects;
mod root;
mod settings;

use gpui::Window;

pub use root::Root;

/// 内容区（`.content`）左右内边距。
pub(crate) const CONTENT_PADDING_X: f32 = 24.0;

/// 表格页首帧的可用宽度估算：ScrollArea 的排版结果要等一帧才可得，
/// 先用窗口宽度减内容区左右内边距，避免表格先按 0 / 最小宽度画一帧、
/// 下一帧再跳成真实宽度（切页时表现为表格抖动、列宽重排）。
pub(crate) fn available_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) - CONTENT_PADDING_X * 2.0
}
