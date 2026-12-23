//! 复选框与开关。
//!
//! 复选框在原版里是浏览器原生控件（Windows 主题绘制），这里按它的实际像素重画：
//! 13×13、圆角 2px；未选中白底 + `#767676` 边框，选中为系统强调色实底 + 白色对勾。
//! 开关是前端自绘的 `.switch`。

use gpui::{div, prelude::*, point, px, rgb, rgba, white, App, BoxShadow, ClickEvent, CursorStyle,
    ElementId, IntoElement, ParentElement, Stateful, StatefulInteractiveElement, Styled, Window};

use crate::theme;

/// 系统强调色：Windows 取注册表里的强调色（Chromium 的原生控件同样读这里），其余平台用默认蓝。
#[cfg(windows)]
pub fn accent() -> u32 {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    // 注册表存成 0xAABBGGRR
    let read = || -> Option<u32> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Microsoft\\Windows\\DWM").ok()?;
        let abgr: u32 = key.get_value("AccentColor").ok()?;
        Some(((abgr & 0xff) << 16) | (abgr & 0xff00) | ((abgr >> 16) & 0xff))
    };
    read().unwrap_or(0x0078d4)
}

#[cfg(not(windows))]
pub fn accent() -> u32 {
    0x0078d4
}

const CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 13 13"><path d="M3.2 6.8l2.2 2.2 4.4-4.8" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

pub struct Checkbox {
    id: ElementId,
    checked: bool,
    on_toggle: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            on_toggle: None,
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }
}

impl IntoElement for Checkbox {
    type Element = Stateful<gpui::Div>;

    fn into_element(self) -> Self::Element {
        let element = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(13.0))
            .rounded(px(2.0))
            .when(self.checked, |el| {
                el.bg(rgb(accent())).child(
                    gpui::svg()
                        .data(CHECK)
                        .size(px(13.0))
                        .text_color(white()),
                )
            })
            .when(!self.checked, |el| {
                el.bg(white())
                    .border_1()
                    .border_color(rgb(0x767676))
                    .hover(|s| s.border_color(rgb(0x5d5d5d)))
            })
            // 键盘可达：Tab 聚焦、空格 / 回车切换（同原生复选框）
            .tab_index(0)
            .focus_visible(|style| style.shadow(theme::focus_ring()))
            .cursor(CursorStyle::PointingHand);
        match self.on_toggle {
            Some(on_toggle) => element.on_click(move |event, window, cx| on_toggle(event, window, cx)),
            None => element,
        }
    }
}

/// `.switch`：38×20 的轨道 + 16px 白色圆钮，选中时轨道变深色、圆钮右移 18px。
pub struct Switch {
    id: ElementId,
    checked: bool,
    on_toggle: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            on_toggle: None,
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }
}

impl IntoElement for Switch {
    type Element = Stateful<gpui::Div>;

    fn into_element(self) -> Self::Element {
        let knob_shadow = vec![BoxShadow {
            color: rgba(0x00000033).into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        }];
        let element = div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(38.0))
            .h(px(20.0))
            .rounded_full()
            .bg(rgb(if self.checked { theme::BTN } else { theme::THUMB }))
            .cursor(CursorStyle::PointingHand)
            // 键盘可达：Tab 聚焦、空格 / 回车切换
            .tab_index(0)
            .focus_visible(|style| style.shadow(theme::focus_ring()))
            .child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(px(if self.checked { 20.0 } else { 2.0 }))
                    .size(px(16.0))
                    .rounded_full()
                    .bg(white())
                    .shadow(knob_shadow),
            );
        match self.on_toggle {
            Some(on_toggle) => element.on_click(move |event, window, cx| on_toggle(event, window, cx)),
            None => element,
        }
    }
}
