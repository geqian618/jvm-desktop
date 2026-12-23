//! 通用控件：对应前端 `src/style.css` 与各页面共用的界面元素。

mod button;
mod controls;
mod feedback;
mod input;
mod scroll;
mod select;
mod table;

use gpui::{
    div, prelude::*, px, rgb, IntoElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Window,
};

use crate::theme::{self, TextExt};

pub use button::{Button, ButtonKind};
pub use controls::{Checkbox, Switch};
pub use feedback::{danger_spinner, progress_ring, spinner};
pub use input::{key_bindings, Changed, FocusNext, FocusPrev, TextInput};
// 编辑菜单复用输入框的剪贴板动作（菜单项与 ⌘C/⌘V 走同一套处理）
pub(crate) use input::{Copy, Cut, Paste, SelectAll};
pub use scroll::{sticky, ScrollArea};
pub use select::Select;
pub use table::{auto_columns, cell, ellipsis, header_row, th, CELL_PAD, HEADER_H};

/// 页面标题 `h2`（字号由各页面决定：所有版本 / 设置 17px，其余 16px）。
pub fn h2(size: f32, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text(size)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(theme::TEXT))
        .child(text.into())
}

/// `.muted`：12px 次要文字。
pub fn muted(text: impl Into<SharedString>) -> gpui::Div {
    div().text(12.0).text_color(rgb(theme::TEXT2)).child(text.into())
}

/// 页面顶部一行：`gap: 12px; margin-bottom: 14px`（所有版本页为 16px）。
pub fn page_head(gap: f32, margin_bottom: f32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(gap))
        .mb(px(margin_bottom))
}

/// `.spacer`：占满剩余宽度。
pub fn spacer() -> gpui::Div {
    div().flex_1()
}

/// 带边框的卡片容器（筛选栏、绑定卡片等）：`border: 1px solid; border-radius: 6px`。
pub fn card() -> gpui::Div {
    div()
        .bg(rgb(theme::BG))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .rounded(px(theme::RADIUS))
}

/// 悬浮提示：系统工具提示的观感（原生 `title` 属性由 Windows 绘制）。
struct Tooltip {
    text: SharedString,
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .py(px(2.0))
            .px(px(6.0))
            .bg(rgb(0xffffe1))
            .border_1()
            .border_color(rgb(0x767676))
            .rounded(px(2.0))
            .text(12.0)
            .text_color(rgb(0x000000))
            .child(self.text.clone())
    }
}

/// 给元素加上等价于 HTML `title` 属性的悬浮提示。
pub trait TitleExt: StatefulInteractiveElement + Sized {
    fn title(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        self.tooltip(move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into())
    }
}

impl<T: StatefulInteractiveElement> TitleExt for T {}
