//! 表格辅助：表头 / 单元格的基础样式，以及浏览器「自动表格布局」的列宽规则。
//!
//! 行高、列宽这些数值都取自原版前端的实测几何（见各页面）。

use gpui::{div, prelude::*, px, rgb, SharedString, Styled};

use crate::theme::{self, TextExt};

/// 单元格左右内边距：`padding: 9px 12px`。
pub const CELL_PAD: f32 = 12.0;

/// 表头行高：12px 行盒 16 + 上下内边距 18 + 底边线 1。
pub const HEADER_H: f32 = 35.0;

/// 表头行：`border-bottom: 1px solid var(--border)`，子元素用 [`th`]。
/// 白底是为了吸顶时盖住从下面滚过的行。
pub fn header_row() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .bg(rgb(theme::BG))
        .border_b_1()
        .border_color(rgb(theme::BORDER))
}

/// `th`：12px / 500 次要色文字，内边距 `9px 12px`，不换行。宽度由调用方设置。
pub fn th(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .pt(px(9.0))
        .pb(px(9.0))
        .pl(px(CELL_PAD))
        .pr(px(CELL_PAD))
        .text(12.0)
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(theme::TEXT2))
        .whitespace_nowrap()
        .child(text.into())
}

/// `td` 容器：左右内边距 12，内容垂直居中。宽度由调用方设置。
pub fn cell() -> gpui::Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .pl(px(CELL_PAD))
        .pr(px(CELL_PAD))
        .text(13.0)
}

/// 浏览器自动表格布局的放大系数（实测规则）：容器放得下时，自适应列按各自的最大内容
/// 宽度等比放大、把剩余宽度填满；放不下时保持最大内容宽度（系数 1），整表横向滚动。
pub fn auto_columns(available: f32, auto_max: &[f32], fixed_total: f32) -> f32 {
    let auto_total: f32 = auto_max.iter().sum();
    if auto_total <= 0.0 {
        return 1.0;
    }
    ((available - fixed_total) / auto_total).max(1.0)
}

/// 单元格里的单行文字（超出省略）。
pub fn ellipsis(text: impl Into<SharedString>) -> gpui::Div {
    div().min_w_0().truncate().child(text.into())
}
