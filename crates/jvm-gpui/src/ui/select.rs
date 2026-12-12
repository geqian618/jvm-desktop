//! 下拉选择框：外观对应前端的 `<select>`（自绘箭头、紧凑高度）。
//!
//! 展开后的选项列表是自绘浮层——原版是系统绘制的原生弹出列表，没有样式可抄，
//! 这里按「白底、描边、悬停浅灰、当前项浅灰底」的常规观感实现。

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    deferred, div, prelude::*, px, rgb, App, ClickEvent, Context, CursorStyle, ElementId,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::scroll::ScrollBar;
use crate::theme::{self, TextExt};

/// 单个选项行高（含行内上下的留白）。
const OPTION_HEIGHT: f32 = 22.0;
/// 展开列表的最大高度，超出时出现滚动条。
const MAX_LIST_HEIGHT: f32 = 300.0;

/// 每个 Select 实例的唯一编号：元素 id 用它区分，避免同页多个下拉框
/// 共用同一份元素状态（悬停、点击态）。
static NEXT_UID: AtomicU64 = AtomicU64::new(0);

pub struct Select {
    uid: u64,
    focus_handle: FocusHandle,
    open: bool,
    /// 键盘高亮项（展开时方向键移动，回车选中）
    highlight: Option<usize>,
    /// 选项浮层的滚动句柄：内容超出可视区时滚动
    scroll: ScrollHandle,
    /// 浮层右侧的细滚动条
    vbar: gpui::Entity<ScrollBar>,
    /// 在浮层外按下的时刻：同一次点击（按下 → 抬起）不再把浮层重新打开
    outside_pressed_at: Option<Instant>,
    /// (选项值, 显示文字)
    options: Vec<(String, SharedString)>,
    selected: String,
    /// `min-width`：内容更宽时按内容撑开（同原生 select）
    min_width: f32,
    /// 固定宽度（`.ctl.w-jdk { width: 180px }` 这类）：内容超出时省略
    fixed_width: Option<f32>,
    on_change: Option<Box<dyn Fn(String, &mut Window, &mut App) + 'static>>,
}

impl Select {
    pub fn new(
        options: Vec<(String, String)>,
        selected: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let scroll = ScrollHandle::new();
        // 拖动滚动条时通知本组件重绘（内容由本组件按滚动偏移绘制）
        let view = cx.entity().downgrade();
        let vbar = cx.new(|_| {
            ScrollBar::new(
                scroll.clone(),
                false,
                Some(Rc::new(move |cx| {
                    let _ = view.update(cx, |_, cx| cx.notify());
                })),
            )
        });
        Self {
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            // 原生 select 是 Tab 停靠点
            focus_handle: cx.focus_handle().tab_stop(true),
            open: false,
            highlight: None,
            scroll,
            vbar,
            outside_pressed_at: None,
            options: options.into_iter().map(|(v, l)| (v, l.into())).collect(),
            selected: selected.into(),
            min_width: 0.0,
            fixed_width: None,
            on_change: None,
        }
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.fixed_width = Some(width);
        self
    }

    /// 当前选中的选项值（没有选中任何项时为空串）。
    pub fn value(&self) -> String {
        self.selected.clone()
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(String, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    /// 用界面的最新状态刷新选项与当前选中项（关闭状态下的展示随数据变化）。
    pub fn sync(
        &mut self,
        options: Vec<(String, String)>,
        selected: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.options = options.into_iter().map(|(v, l)| (v, l.into())).collect();
        self.selected = selected.into();
        // 展开时用户用方向键移出的高亮不因数据刷新而跳回选中项
        if self.highlight.is_none_or(|ix| ix >= self.options.len()) {
            self.highlight = self.selected_index();
        }
        // 选项变少后旧的滚动偏移可能越界，夹回合法范围
        let content = self.options.len() as f32 * OPTION_HEIGHT;
        let max_offset = (content - content.min(MAX_LIST_HEIGHT)).max(0.0);
        if -f32::from(self.scroll.offset().y) > max_offset {
            self.scroll
                .set_offset(gpui::point(px(0.0), px(-max_offset)));
        }
        cx.notify();
    }

    fn selected_index(&self) -> Option<usize> {
        self
            .options
            .iter()
            .position(|(value, _)| *value == self.selected)
    }

    /// 把第 `index` 个选项滚进可视区（展开定位、键盘高亮跟随用）。
    /// 行高固定，直接按偏移计算——`ScrollHandle::scroll_to_item` 只认滚动容器的
    /// 直接子元素，改由行高计算更可控。
    fn scroll_to_option(&self, index: usize) {
        let content = self.options.len() as f32 * OPTION_HEIGHT;
        let viewport = content.min(MAX_LIST_HEIGHT);
        let max_offset = (content - viewport).max(0.0);
        let item_top = index as f32 * OPTION_HEIGHT;
        let item_bottom = item_top + OPTION_HEIGHT;
        let current = -f32::from(self.scroll.offset().y);
        let target = if item_top < current {
            item_top
        } else if item_bottom > current + viewport {
            item_bottom - viewport
        } else {
            current
        }
        .clamp(0.0, max_offset);
        // set_offset 不会通知视图重绘，调用方随后会 cx.notify()
        self.scroll.set_offset(gpui::point(px(0.0), px(-target)));
    }

    /// 展开选项列表，高亮当前选中项并滚到可见位置。
    fn expand(&mut self, cx: &mut Context<Self>) {
        // 没有选项时不弹空浮层（同原生 select 在空列表上的表现）
        if self.options.is_empty() {
            return;
        }
        self.open = true;
        self.outside_pressed_at = None;
        self.highlight = self.selected_index().or_else(|| (!self.options.is_empty()).then_some(0));
        if let Some(index) = self.highlight {
            self.scroll_to_option(index);
        }
        cx.notify();
    }

    fn choose(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        let changed = value != self.selected;
        self.selected = value.clone();
        // 选中项没变不发变更事件（同原生 select 的 change 语义）
        if changed {
            if let Some(on_change) = self.on_change.take() {
                on_change(value, window, cx);
                self.on_change = Some(on_change);
            }
        }
        cx.notify();
    }

    /// 展开的选项列表：最多 300px 高，超出时显示细滚动条。
    fn popup(&self, width: gpui::Pixels, cx: &mut Context<Self>) -> gpui::AnyElement {
        // 行高固定，直接算出列表高度与是否溢出
        let content_height = self.options.len() as f32 * OPTION_HEIGHT;
        let list_height = content_height.min(MAX_LIST_HEIGHT);
        let overflows = content_height > MAX_LIST_HEIGHT;
        let list = div()
            .id(ElementId::NamedInteger("options".into(), self.uid))
            .h(px(list_height))
            .overflow_x_hidden()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(self.options.iter().enumerate().map(|(ix, (value, label))| {
                let value = value.clone();
                let highlighted = self.highlight == Some(ix);
                div()
                    .id(ElementId::NamedInteger("option".into(), ix as u64))
                    .flex()
                    .items_center()
                    .px(px(10.0))
                    .h(px(OPTION_HEIGHT))
                    .text(12.5)
                    .whitespace_nowrap()
                    .cursor(CursorStyle::PointingHand)
                    .when(value == self.selected, |el| el.bg(rgb(theme::BG2)))
                    .when(highlighted && value != self.selected, |el| {
                        el.bg(rgb(0xeef0f3))
                    })
                    // 悬停高亮只维护这一个 highlight：滚动导致光标下的行
                    // 变化时 on_hover 也会触发（on_mouse_move 不会），既不会
                    // 残留多行灰底，也不会在移出浮层后还留着高亮。
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            if this.highlight != Some(ix) {
                                this.highlight = Some(ix);
                                cx.notify();
                            }
                        } else if this.highlight == Some(ix) {
                            this.highlight = None;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.choose(value.clone(), window, cx);
                        // 点击会冒泡到下拉框本身（再次切换展开），这里截住
                        cx.stop_propagation();
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
            }));
        div()
            .relative()
            .w(width)
            // 浮层盖住的页面不再接收滚轮 / 点击：否则浮层里的列表和背后的
            // 表格会同时滚动
            .occlude()
            // 圆角与滚动条都裁在浮层内，任何情况下都不会画到组件外面
            .overflow_hidden()
            .bg(rgb(theme::BG))
            .border_1()
            .border_color(rgb(theme::BORDER_STRONG))
            .rounded(px(6.0))
            .shadow_md()
            .py(px(2.0))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.open = false;
                // 浮层外按下即收起；同一次点击落到下拉框本身时不要再展开
                this.outside_pressed_at = Some(Instant::now());
                cx.notify();
            }))
            .child(list)
            // 滚动条贴在浮层右内侧，高度与列表一致
            .when(overflows, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .right_0()
                        .h(px(list_height))
                        .w(px(4.0))
                        // 滚动条自己的点击/拖动不再落到下面的选项行上；
                        // 滚轮仍可穿透给列表
                        .block_mouse_except_scroll()
                        .child(self.vbar.clone()),
                )
            })
            .into_any_element()
    }
}

impl Render for Select {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 焦点离开（Tab 到别的控件）时收起浮层，不留在窗口上
        if self.open && !self.focus_handle.is_focused(window) {
            self.open = false;
        }
        let label = self
            .options
            .iter()
            .find(|(value, _)| *value == self.selected)
            .map(|(_, label)| label.clone())
            .unwrap_or_default();
        let widest = self
            .options
            .iter()
            .map(|(_, label)| {
                theme::text_width(
                    window,
                    label,
                    false,
                    gpui::FontWeight::NORMAL,
                    12.5,
                )
            })
            .max()
            .unwrap_or(px(0.0));
        // 没指定固定宽度时：左 10 + 右 26 的内边距 + 2px 边框，且不小于 min-width
        let width = match self.fixed_width {
            Some(width) => px(width),
            None => (widest + px(38.0)).max(px(self.min_width)),
        };
        div()
            .id(ElementId::NamedInteger("select".into(), self.uid))
            .key_context("Select")
            .relative()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .h(px(26.5))
            .w(width)
            .pl(px(10.0))
            .pr(px(26.0))
            .bg(rgb(theme::BG))
            .border_1()
            .border_color(rgb(theme::BORDER_STRONG))
            .rounded(px(theme::RADIUS))
            .text(12.5)
            .text_color(rgb(theme::TEXT))
            .cursor(CursorStyle::PointingHand)
            .focus_visible(|style| style.shadow(theme::focus_ring()))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if !this.open {
                    this.expand(cx);
                } else if matches!(event, ClickEvent::Keyboard(_)) {
                    // 键盘回车 / 空格：选中高亮项
                    match this.highlight.and_then(|ix| this.options.get(ix)).cloned() {
                        Some((value, _)) => this.choose(value, window, cx),
                        None => {
                            this.open = false;
                            cx.notify();
                        }
                    }
                } else {
                    // 浮层外按下已把它收起时（同一次点击落在下拉框上）保持收起；
                    // 否则鼠标再次点击下拉框也收起（同原生 select）
                    let just_closed = this
                        .outside_pressed_at
                        .take()
                        .is_some_and(|at| at.elapsed() < Duration::from_millis(300));
                    if !just_closed {
                        this.open = false;
                    }
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if !this.open {
                    // 未展开时方向键直接切换选中项（同原生 select 的行为）
                    if matches!(key, "up" | "down" | "home" | "end") && !this.options.is_empty() {
                        let len = this.options.len();
                        let current = this.selected_index().unwrap_or(0);
                        let next = match key {
                            "up" => (current + len - 1) % len,
                            "home" => 0,
                            "end" => len - 1,
                            _ => (current + 1) % len,
                        };
                        let value = this.options[next].0.clone();
                        this.choose(value, window, cx);
                        cx.stop_propagation();
                    }
                    return;
                }
                match key {
                    "escape" => {
                        this.open = false;
                        cx.notify();
                        cx.stop_propagation();
                    }
                    "up" | "down" | "home" | "end" => {
                        let len = this.options.len();
                        if len == 0 {
                            return;
                        }
                        let current = this.highlight.unwrap_or_else(|| this.selected_index().unwrap_or(0));
                        let next = match key {
                            "up" => (current + len - 1) % len,
                            "home" => 0,
                            "end" => len - 1,
                            _ => (current + 1) % len,
                        };
                        this.highlight = Some(next);
                        this.scroll_to_option(next);
                        cx.notify();
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(
                // 箭头：`background-position: right 8px center`
                gpui::svg()
                    .data(theme::SELECT_ARROW)
                    .absolute()
                    .right(px(8.0))
                    .w(px(10.0))
                    .h(px(6.0))
                    .text_color(rgb(theme::TEXT2)),
            )
            .when(self.open, |el| {
                el.child(
                    // 浮层贴在下拉框正下方：下拉框是 `relative`，绝对定位以它的
                    // 内边距盒为原点，`top: 24.5` 即边框盒的 25.5px（压住底边框 1px）。
                    // 不能用 `anchored()` 的就地模式——那个原点受 `items_center`
                    // 对齐影响，浮层会跑到控件上方去。
                    deferred(
                        div()
                            .absolute()
                            .top(px(24.5))
                            .left(px(-1.0))
                            .child(self.popup(width, cx)),
                    ),
                )
            })
    }
}
