//! 窗口根视图：标题栏（品牌、页签、窗口按钮）、内容区、弹窗与轻提示。
//! 对应前端的 `App.vue` 与 `components/AppDialog.vue`。

use std::time::Duration;

use gpui::{
    div, point, prelude::*, px, rgb, rgba, Animation, AnimationExt, AnyElement, AnyView, App,
    BoxShadow, ClickEvent, Context, CursorStyle, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, WindowBounds,
    WindowControlArea,
};

use crate::i18n;
use crate::store::{DialogKind, DialogOptions, Store};
use crate::theme::{self, TextExt};
use crate::ui::{spinner, Button, ButtonKind, FocusNext, FocusPrev};
use crate::views::{
    available::AvailableView, installed::InstalledView, logs::LogsView, projects::ProjectsView,
    settings::SettingsView,
};
use crate::window_state::WindowState;
use super::CONTENT_PADDING_X;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Available,
    Installed,
    Projects,
    Settings,
    Logs,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::Available,
        Tab::Installed,
        Tab::Projects,
        Tab::Settings,
        Tab::Logs,
    ];

    fn key(self) -> &'static str {
        match self {
            Tab::Available => "nav.all",
            Tab::Installed => "nav.installed",
            Tab::Projects => "nav.projects",
            Tab::Settings => "nav.settings",
            Tab::Logs => "nav.logs",
        }
    }
}

/// 轻提示的阶段：进入 → 停留 → 淡出。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastPhase {
    In,
    Out,
}

/// 应用图标（标题栏左上角的 logo）。
fn logo() -> std::sync::Arc<gpui::Image> {
    static LOGO: std::sync::OnceLock<std::sync::Arc<gpui::Image>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        std::sync::Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../resources/icon.png").to_vec(),
        ))
    })
    .clone()
}

/// 弹窗类型图标及其配色：(图标, 前景色, 背景色 = 12% 左右的同色浅底)。
fn dialog_icon(kind: DialogKind) -> (&'static [u8], u32, gpui::Rgba) {
    match kind {
        DialogKind::Warning => (theme::ALERT_WARNING, theme::WARN, rgba(0xe6a23c21)),
        DialogKind::Error => (theme::ALERT_ERROR, theme::DANGER, rgba(0xd948481a)),
        DialogKind::Info => (theme::ALERT_INFO, theme::ACCENT, rgba(0x2f6fed1a)),
    }
}

/// `.content`：`flex: 1; padding: 16px 24px 24px; overflow: hidden`。
fn content_area() -> gpui::Div {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .pt(px(16.0))
        .pr(px(CONTENT_PADDING_X))
        .pb(px(CONTENT_PADDING_X))
        .pl(px(CONTENT_PADDING_X))
}

/// 标题栏右侧的窗口按钮：42px 宽、通栏高。
///
/// 注册成系统标题栏按钮：悬浮提示与最大化按钮的贴靠布局都由系统绘制，
/// 和原生窗口保持一致；点击动作仍由应用处理（mousedown 阻止冒泡后，
/// 系统不会再执行默认的最小化 / 最大化 / 关闭）。
/// SVG 不继承文字颜色：图标自己带颜色，悬停换色靠所在分组。
fn win_btn(
    id: &'static str,
    icon: &'static [u8],
    close: bool,
    area: WindowControlArea,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .group(id)
        .w(px(42.0))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(area)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, _| match area {
            WindowControlArea::Min => window.minimize_window(),
            WindowControlArea::Max => toggle_zoom(window),
            WindowControlArea::Close => window.remove_window(),
            WindowControlArea::Drag => {}
        })
        .when(close, |el| el.hover(|s| s.bg(rgb(theme::DANGER))))
        .when(!close, |el| el.hover(|s| s.bg(rgb(theme::BG2))))
        .child(
            gpui::svg()
                .data(icon)
                .size(px(10.0))
                .flex_none()
                .text_color(rgb(theme::TEXT2))
                .group_hover(id, |s| {
                    s.text_color(rgb(if close { 0xffffff } else { theme::TEXT }))
                }),
        )
}

/// 最大化 / 还原切换：gpui 的 `zoom_window()` 在 Windows 上只做最大化，
/// 已最大化时再调用不会还原；这里对已最大化的情况直接走系统还原。
fn toggle_zoom(window: &mut Window) {
    if !window.is_maximized() {
        window.zoom_window();
        return;
    }
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        // gpui 的 Window 自带同名方法（返回 AnyWindowHandle），这里必须显式
        // 走 trait，才能拿到平台原生句柄
        let Ok(handle) = <Window as HasWindowHandle>::window_handle(window) else {
            return;
        };
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            unsafe {
                // 必须异步：同步 ShowWindow 会在当前事件处理过程中立刻投递
                // WM_SIZE，gpui 此时无法更新窗口尺寸，布局会继续按最大化时
                // 的宽度绘制，右侧的窗口按钮就被画到窗口外了
                windows_sys::Win32::UI::WindowsAndMessaging::ShowWindowAsync(
                    win32.hwnd.get() as *mut core::ffi::c_void,
                    windows_sys::Win32::UI::WindowsAndMessaging::SW_RESTORE,
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        // macOS / Linux 的 zoom 本身带切换语义
        window.zoom_window();
    }
}

/// 弹窗正文按原文换行渲染（对应 CSS 的 `white-space: pre-line`：保留换行、折叠行首尾空白）。
fn message_lines(message: &str) -> Vec<gpui::SharedString> {
    message
        .split('\n')
        .map(|line| line.trim().to_string().into())
        .collect()
}

pub struct Root {
    store: Entity<Store>,
    tab: Tab,
    /// 当前页签的页面。切换页签时销毁重建（同前端的 v-if），
    /// 页面的 onMounted 逻辑每次进入都会执行。
    page: Option<AnyView>,
    maximized: bool,
    focus: FocusHandle,
    /// 弹窗按钮的焦点：弹窗出现时焦点移到确认按钮，回车 / Esc 即可操作
    confirm_focus: FocusHandle,
    cancel_focus: FocusHandle,
    /// 「已保存」轻提示：正在展示的序号与阶段
    toast: Option<(u64, ToastPhase)>,
    seen_dialog: u64,
    /// 窗口上次的还原状态（大小 / 位置 / 最大化）：退出时直接落盘
    window_state: WindowBounds,
    /// 窗口状态落盘防抖任务：拖动 / 缩放期间合并成一次写盘
    save_task: Option<Task<()>>,
    save_scheduled: bool,
    _subscriptions: Vec<Subscription>,
}

impl Root {
    pub fn new(
        store: Entity<Store>,
        window_state: WindowBounds,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // macOS 的系统菜单栏（Windows / Linux 没有菜单栏，保持无菜单）
        #[cfg(target_os = "macos")]
        crate::menu::set_menus(cx);
        let subscriptions = vec![
            // 最大化状态决定中间那个窗口按钮画「最大化」还是「还原」；
            // 同时持久化窗口状态（同原版的 window-state 插件）
            cx.observe_window_bounds(window, |this, window, cx| {
                this.window_state = window.window_bounds();
                let maximized = window.is_maximized();
                if maximized != this.maximized {
                    this.maximized = maximized;
                    cx.notify();
                }
                this.schedule_window_state_save(cx);
            }),
            cx.observe_in(&store, window, |this, store, window, cx| {
                this.store_changed(&store, window, cx)
            }),
            // 退出前同步落盘一次，最后 300ms 内的调整不会丢
            cx.on_app_quit(|this, cx| {
                this.save_window_state();
                // 设置修改在 600ms 防抖窗口内关窗口：同步补写一次，避免丢失
                let (dirty, config, backend) = {
                    let store = this.store.read(cx);
                    (store.config_dirty, store.config.clone(), store.backend().clone())
                };
                if dirty {
                    if let Some(config) = config {
                        if let Err(e) = backend.save_config(config) {
                            tracing::warn!("退出前保存设置失败: {e}");
                        }
                    }
                }
                async {}
            }),
        ];
        // 样例注入只存在于 debug 构建；release 固定从「所有版本」打开
        #[cfg(debug_assertions)]
        let initial_tab = crate::fixture::initial_tab().unwrap_or(0);
        #[cfg(not(debug_assertions))]
        let initial_tab = 0;
        let mut this = Self {
            store,
            tab: Tab::ALL[initial_tab.min(Tab::ALL.len() - 1)],
            page: None,
            maximized: window.is_maximized(),
            focus,
            confirm_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            toast: None,
            seen_dialog: 0,
            window_state,
            save_task: None,
            save_scheduled: false,
            _subscriptions: subscriptions,
        };
        if this.store.read(cx).ready {
            this.mount(window, cx);
        }
        this
    }

    /// 窗口状态写入磁盘。gpui 给出的 `Maximized` 自带还原尺寸，退出再启动不会铺满屏幕。
    fn save_window_state(&self) {
        let (bounds, maximized) = match self.window_state {
            WindowBounds::Windowed(bounds) => (bounds, false),
            WindowBounds::Maximized(bounds) => (bounds, true),
            WindowBounds::Fullscreen(bounds) => (bounds, false),
        };
        WindowState {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
            maximized,
        }
        .save();
    }

    /// 窗口大小 / 位置变化后延迟落盘（变化事件很密，合并成一次写入）。
    fn schedule_window_state_save(&mut self, cx: &mut Context<Self>) {
        if self.save_scheduled {
            return;
        }
        self.save_scheduled = true;
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            this.update(cx, |this, _| {
                this.save_scheduled = false;
                this.save_window_state();
            })
            .ok();
        }));
    }

    fn mount(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        self.page = Some(match self.tab {
            Tab::Available => cx.new(|cx| AvailableView::new(store, window, cx)).into(),
            Tab::Installed => cx.new(|cx| InstalledView::new(store, window, cx)).into(),
            Tab::Projects => cx.new(|cx| ProjectsView::new(store, window, cx)).into(),
            Tab::Settings => cx.new(|cx| SettingsView::new(store, window, cx)).into(),
            Tab::Logs => cx.new(|cx| LogsView::new(store, window, cx)).into(),
        });
    }

    /// 切换页签：销毁旧页面、挂载新页面。
    fn switch(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.page = None;
        self.mount(window, cx);
        cx.notify();
    }

    /// 菜单「关于 JVM Desktop」：原版是系统 about 面板，这里用应用内弹窗展示名称与版本。
    pub fn show_about(&mut self, cx: &mut Context<Self>) {
        let message = format!("JVM Desktop {}", env!("CARGO_PKG_VERSION"));
        self.store.update(cx, |s, cx| {
            s.alert(DialogOptions::new("About JVM Desktop", message), cx)
        });
    }

    /// 界面状态变化后的联动：首帧就绪后挂载页面、弹窗出现时移焦点、弹出轻提示。
    fn store_changed(&mut self, store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) {
        let (ready, dialog_seq, toast_seq, has_dialog) = {
            let store = store.read(cx);
            (
                store.ready,
                store.dialog_seq,
                store.toast_seq,
                !store.dialogs.is_empty(),
            )
        };
        if ready && self.page.is_none() {
            self.mount(window, cx);
        }
        if dialog_seq != self.seen_dialog {
            self.seen_dialog = dialog_seq;
            if has_dialog {
                window.focus(&self.confirm_focus, cx);
            }
        }
        let showing = self.toast.map_or(0, |(seq, _)| seq);
        if toast_seq != showing {
            self.toast = Some((toast_seq, ToastPhase::In));
            cx.notify();
            // 2.5s 后开始淡出，再过 250ms 移除
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.set_toast_phase(toast_seq, Some(ToastPhase::Out), cx)
                });
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let _ = this.update(cx, |this, cx| this.set_toast_phase(toast_seq, None, cx));
            })
            .detach();
        }
    }

    fn set_toast_phase(&mut self, seq: u64, phase: Option<ToastPhase>, cx: &mut Context<Self>) {
        if self.toast.is_some_and(|(current, _)| current == seq) {
            self.toast = phase.map(|phase| (seq, phase));
            cx.notify();
        }
    }

    /// 弹窗打开时：Esc 取消、回车确认（焦点在「取消」上时回车即取消）。
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.read(cx).dialogs.is_empty() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                // 不让下层控件（如下拉框）再处理这次按键
                cx.stop_propagation();
                self.store.update(cx, |s, cx| s.settle_dialog(false, cx));
            }
            "enter" | "space" => {
                let cancel = self.cancel_focus.is_focused(window);
                self.store.update(cx, |s, cx| s.settle_dialog(!cancel, cx));
            }
            _ => {}
        }
    }

    fn titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let maximized = self.maximized;
        div()
            .h(px(38.0))
            .flex()
            .flex_none()
            .items_stretch()
            .gap(px(28.0))
            .pl(px(20.0))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                // 品牌：logo 上移 1px 做光学对齐（同前端的 translateY(-1px)）。
                // 整块标记为系统拖动区域：拖动、双击最大化 / 还原都交给系统处理
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(gpui::img(logo()).size(px(20.0)).mb(px(2.0)).flex_none())
                    .child(
                        div()
                            .text(13.0)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("JVM Desktop"),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(6.0))
                    .children(Tab::ALL.iter().map(|tab| self.tab_button(*tab, cx))),
            )
            .child(
                // 中间的空白区域同样是系统拖动区域（保留贴边吸附、双击最大化的原生行为）
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_stretch()
                    .child(win_btn("win-min", theme::WIN_MIN, false, WindowControlArea::Min))
                    .child(win_btn(
                        "win-max",
                        if maximized {
                            theme::WIN_RESTORE
                        } else {
                            theme::WIN_MAX
                        },
                        false,
                        WindowControlArea::Max,
                    ))
                    .child(win_btn(
                        "win-close",
                        theme::WIN_CLOSE,
                        true,
                        WindowControlArea::Close,
                    )),
            )
    }

    fn tab_button(&self, tab: Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.tab == tab;
        div()
            .id(tab.key())
            .h(px(38.0))
            .flex_none()
            .flex()
            .items_center()
            .px(px(6.0))
            .text(13.0)
            .whitespace_nowrap()
            // 底边线始终占 2px（未选中时透明），切换选中态时文字不跳动
            .border_b_2()
            .border_color(if active {
                rgb(theme::BTN)
            } else {
                gpui::rgba(0x00000000)
            })
            .text_color(rgb(if active { theme::TEXT } else { theme::TEXT2 }))
            .when(active, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
            .when(!active, |el| el.hover(|s| s.text_color(rgb(theme::TEXT))))
            .cursor(CursorStyle::PointingHand)
            // 键盘可达：Tab 聚焦，回车 / 空格切换页签（同原生按钮）
            .tab_index(0)
            .focus_visible(|style| style.shadow(theme::focus_ring()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.switch(tab, window, cx)
            }))
            .child(i18n::t(cx, tab.key()))
    }

    /// 遮罩 + 卡片。略高于正中（`padding-bottom: 12vh`），贴近 Windows 对话框的视觉位置。
    fn dialog_overlay(
        &self,
        opts: &DialogOptions,
        show_cancel: bool,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (icon, color, tint) = dialog_icon(opts.kind);
        let settle = |ok: bool| {
            let store = self.store.clone();
            move |event: &ClickEvent, _: &mut Window, cx: &mut App| {
                // 回车统一由窗口根视图处理；键盘合成的点击再结算一次会把下一个排队弹窗也关掉
                if matches!(event, ClickEvent::Keyboard(_)) {
                    return;
                }
                store.update(cx, |s, cx| s.settle_dialog(ok, cx))
            }
        };
        let confirm_label = opts
            .confirm_text
            .clone()
            .map(gpui::SharedString::from)
            .unwrap_or_else(|| i18n::t(cx, "common.confirm"));
        let cancel_label = opts
            .cancel_text
            .clone()
            .map(gpui::SharedString::from)
            .unwrap_or_else(|| i18n::t(cx, "common.cancel"));
        let confirm = Button::new("dialog-confirm", confirm_label)
            .font_size(12.5)
            .padding(5.0, 18.0)
            .focus_handle(self.confirm_focus.clone())
            .kind(if opts.danger {
                ButtonKind::DangerFill
            } else {
                ButtonKind::Primary
            })
            .on_click(settle(true));
        let card = div()
            .w(px(420.0))
            .bg(rgb(theme::BG))
            .border_1()
            .border_color(rgb(theme::BORDER_STRONG))
            .rounded(px(10.0))
            .shadow(vec![BoxShadow {
                color: rgba(0x1f23292e).into(),
                offset: point(px(0.0), px(16.0)),
                blur_radius: px(48.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .pt(px(18.0))
            .pr(px(20.0))
            .pb(px(16.0))
            .pl(px(20.0))
            // 点在卡片内不冒泡到遮罩（遮罩按下即关闭）
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_none()
                            .size(px(30.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(tint)
                            .child(gpui::svg().data(icon).size(px(17.0)).text_color(rgb(color))),
                    )
                    .child(
                        div()
                            .text(14.0)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(opts.title.clone()),
                    ),
            )
            // 与标题文字对齐（图标 30 + 间距 10）；换行按原文渲染，过长时内部滚动
            .child(
                div()
                    .id("dialog-message")
                    .mt(px(12.0))
                    .ml(px(40.0))
                    .text(12.5)
                    .line_height(px(22.5))
                    .max_h(px(height * 0.42))
                    .overflow_y_scroll()
                    .children(message_lines(&opts.message)),
            )
            .child(
                div()
                    .flex()
                    .items_stretch()
                    .justify_end()
                    .gap(px(8.0))
                    .mt(px(18.0))
                    .when(show_cancel, |el| {
                        el.child(
                            Button::new("dialog-cancel", cancel_label)
                                .font_size(12.5)
                                .padding(5.0, 16.0)
                                .focus_handle(self.cancel_focus.clone())
                                .on_click(settle(false)),
                        )
                    })
                    .child(confirm),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x1f232959))
            .flex()
            .items_center()
            .justify_center()
            .pb(px(height * 0.12))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.store.update(cx, |s, cx| s.settle_dialog(false, cx))
                }),
            )
            .child(card)
            .into_any_element()
    }

    /// 「已保存」轻提示：窗口顶部 16px 处居中，淡入时下滑 8px、淡出时上移 8px。
    fn toast_element(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (seq, phase) = self.toast?;
        let text = self.store.read(cx).toast.clone()?;
        let animation_id = (
            if phase == ToastPhase::In {
                "toast-in"
            } else {
                "toast-out"
            },
            seq,
        );
        let card = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .py(px(11.0))
            .px(px(15.0))
            .rounded(px(4.0))
            .bg(rgb(0xf0f9eb))
            .border_1()
            .border_color(rgb(0xe1f3d8))
            .text_color(rgb(0x67c23a))
            .text(14.0)
            .line_height(px(14.0))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(16.0))
                    .child(
                        gpui::svg()
                            .data(theme::TOAST_CIRCLE)
                            .absolute()
                            .size_full()
                            .text_color(rgb(0x67c23a)),
                    )
                    .child(
                        gpui::svg()
                            .data(theme::TOAST_CHECK)
                            .absolute()
                            .size_full()
                            .text_color(gpui::white()),
                    ),
            )
            .child(text);
        Some(
            div()
                .absolute()
                .top(px(16.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(card.with_animation(
                    animation_id,
                    Animation::new(Duration::from_millis(250)),
                    move |card, delta| {
                        let (offset, opacity) = match phase {
                            ToastPhase::In => (8.0 * (1.0 - delta), delta),
                            ToastPhase::Out => (-8.0 * delta, 1.0 - delta),
                        };
                        card.mt(px(offset)).opacity(opacity)
                    },
                ))
                .into_any_element(),
        )
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = self
            .store
            .read(cx)
            .dialogs
            .front()
            .map(|dialog| (dialog.opts.clone(), dialog.show_cancel));
        let height = f32::from(window.viewport_size().height);
        let overlay = dialog.map(|(opts, show_cancel)| {
            self.dialog_overlay(&opts, show_cancel, height, cx)
        });
        let toast = self.toast_element(cx);
        let content = match &self.page {
            Some(page) => content_area().child(page.clone()),
            // 界面状态就绪前的加载页
            None => content_area()
                .flex()
                .items_center()
                .justify_center()
                .child(spinner()),
        };
        div()
            .id("root")
            .key_context("Root")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG))
            .text_color(rgb(theme::TEXT))
            .font_family(theme::FONT_UI)
            .text(13.0)
            // Tab / Shift-Tab 在控件间移动焦点（同浏览器的原生行为）
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrev, window, cx| window.focus_prev(cx)))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.titlebar(cx))
            .child(content)
            .children(overlay)
            .children(toast)
    }
}
