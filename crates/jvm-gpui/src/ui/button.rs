//! 按钮：对应 `button` / `.btn-primary` / `.btn-ghost` / `.btn-danger` / `.btn-sm`。

use gpui::{
    div, prelude::*, px, rgb, white, App, ClickEvent, CursorStyle, ElementId, FocusHandle,
    InteractiveElement, IntoElement, ParentElement, Stateful, StatefulInteractiveElement, Styled,
    Window,
};

use crate::theme::{self, TextExt};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// 黑色实底
    Primary,
    /// 透明底 + 描边
    Ghost,
    /// 透明底 + 描边，红字，悬停变红底白字
    Danger,
    /// 红色实底（弹窗里破坏性操作的确认按钮）
    DangerFill,
}

pub struct Button {
    id: ElementId,
    label: gpui::SharedString,
    kind: ButtonKind,
    /// (上下, 左右) 内边距；默认 `5px 14px`，`.btn-sm` 为 `4px 10px`
    padding: (f32, f32),
    /// 固定高度（与同行输入框对齐时用）；`None` 时由内边距与文字行高决定
    height: Option<f32>,
    font_size: f32,
    disabled: bool,
    focus_handle: Option<FocusHandle>,
    /// 文字前面的元素（「卸载中…」的转圈）
    leading: Option<gpui::AnyElement>,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: ButtonKind::Ghost,
            padding: (5.0, 14.0),
            height: None,
            font_size: 12.0,
            disabled: false,
            focus_handle: None,
            leading: None,
            on_click: None,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// `.btn-sm`：`padding: 4px 10px`。
    pub fn small(mut self) -> Self {
        self.padding = (4.0, 10.0);
        self
    }

    pub fn padding(mut self, vertical: f32, horizontal: f32) -> Self {
        self.padding = (vertical, horizontal);
        self
    }

    /// 固定高度：与同行输入框（行高 + 上下内边距 + 边框）等高时用。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus_handle = Some(handle);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }
}

impl IntoElement for Button {
    type Element = Stateful<gpui::Div>;

    fn into_element(self) -> Self::Element {
        let (pad_y, pad_x) = self.padding;
        let mut base = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .pt(px(pad_y))
            .pb(px(pad_y))
            .pl(px(pad_x))
            .pr(px(pad_x))
            .rounded(px(theme::RADIUS))
            .text(self.font_size)
            .whitespace_nowrap();
        if let Some(height) = self.height {
            base = base.h(px(height));
        }
        let hoverable = !self.disabled;
        let element = match self.kind {
            ButtonKind::Primary => base
                .bg(rgb(theme::BTN))
                .text_color(white())
                .when(hoverable, |el| el.hover(|s| s.bg(rgb(theme::BTN_HOVER)))),
            ButtonKind::Ghost => base
                .text_color(rgb(theme::TEXT))
                .border_1()
                .border_color(rgb(theme::BORDER_STRONG))
                .when(hoverable, |el| el.hover(|s| s.bg(rgb(theme::BG2)))),
            ButtonKind::Danger => base
                .text_color(rgb(theme::DANGER))
                .border_1()
                .border_color(rgb(theme::BORDER_STRONG))
                .when(hoverable, |el| {
                    el.hover(|s| {
                        s.bg(rgb(theme::DANGER))
                            .text_color(white())
                            .border_color(rgb(theme::DANGER))
                    })
                }),
            ButtonKind::DangerFill => base
                .bg(rgb(theme::DANGER))
                .text_color(white())
                .when(hoverable, |el| el.hover(|s| s.bg(rgb(theme::DANGER_HOVER)))),
        };
        let disabled = self.disabled;
        let element = if disabled {
            element.opacity(0.45).cursor(CursorStyle::OperationNotAllowed)
        } else {
            element.cursor(CursorStyle::PointingHand)
        };
        // 键盘可达：Tab 聚焦、回车 / 空格触发点击（禁用态同原生按钮不进 Tab 序）
        let element = match self.focus_handle {
            Some(handle) => element.track_focus(&handle),
            None if disabled => element,
            None => element.tab_index(0),
        };
        let element = if disabled {
            element
        } else {
            element.focus_visible(|style| style.shadow(theme::focus_ring()))
        };
        // 禁用态不挂点击处理：只改透明度的话，视觉上禁用但事件仍会触发
        match self.on_click {
            Some(on_click) if !disabled => {
                element.on_click(move |event, window, cx| on_click(event, window, cx))
            }
            _ => element,
        }
        .children(self.leading)
        .child(self.label)
    }
}
