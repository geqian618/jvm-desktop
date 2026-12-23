//! 滚动区域与细滚动条：对应前端的 `overflow: auto` + `::-webkit-scrollbar`
//! （4px 宽、圆角、浅灰滑块、无轨道底色，内容溢出时才占位）。

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    canvas, div, point, prelude::*, px, rgb, AnyElement, App, Bounds, DragMoveEvent, Element,
    ElementId, Empty, Entity, GlobalElementId, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, Pixels, Point, Render, ScrollEvent, ScrollHandle, StatefulInteractiveElement,
    Styled, Window,
};

use crate::theme;

/// 滚动容器每行的名义高度：gpui 每格滚轮滚 3 行，取 100/3 即每格 100px
/// （与 Chromium 一致）。平滑滚动的增量换算必须用同一个值。
const SCROLL_LINE_HEIGHT: f32 = 100.0 / 3.0;

/// 平滑滚动时长（毫秒）：短距离一格大约 90ms 滑到位，接近系统滚动的跟手程度。
const SCROLL_ANIM_MS: f32 = 90.0;

/// 排版之后才知道、下一帧才用得上的状态。
#[derive(Clone, Copy, PartialEq)]
struct LayoutState {
    /// (纵向, 横向) 滚动条是否占位
    scrollbars: (bool, bool),
    /// 可视区 (宽, 高)：表格的自动列宽按它计算
    viewport: (f32, f32),
}

/// 平滑滚动的运行状态：滚轮事件先被内置滚动瞬间应用，这里把它撤回，
/// 再逐帧逼近目标位置，避免整块内容一下跳 100px。
#[derive(Default)]
struct ScrollAnimation {
    /// 当前显示位置（正数，向下滚动变大）
    current: f32,
    /// 目标位置
    target: f32,
    /// 本段动画的起点（连续滚轮时以当前位置重新起算）
    start: f32,
    /// 本段动画已进行的毫秒数
    elapsed: f32,
    /// 是否已有动画循环在跑
    running: bool,
}

/// 页面里的一个滚动区域：滚动句柄、滚动条，以及上述状态的跨帧记忆。
#[derive(Clone)]
pub struct ScrollArea {
    handle: ScrollHandle,
    vbar: Entity<ScrollBar>,
    hbar: Entity<ScrollBar>,
    state: Rc<Cell<LayoutState>>,
    anim: Rc<RefCell<ScrollAnimation>>,
}

impl ScrollArea {
    pub fn new(cx: &mut App) -> Self {
        let handle = ScrollHandle::new();
        Self {
            vbar: cx.new(|_| ScrollBar {
                handle: handle.clone(),
                horizontal: false,
                on_scroll: None,
                grab_offset: None,
            }),
            hbar: cx.new(|_| ScrollBar {
                handle: handle.clone(),
                horizontal: true,
                on_scroll: None,
                grab_offset: None,
            }),
            handle,
            state: Rc::new(Cell::new(LayoutState {
                scrollbars: (false, false),
                viewport: (0.0, 0.0),
            })),
            anim: Rc::new(RefCell::new(ScrollAnimation::default())),
        }
    }

    /// 滚到底部。
    pub fn scroll_to_bottom(&self) {
        self.handle.scroll_to_bottom();
    }

    /// 可视区宽度；首帧还没有排版结果时用 `fallback`。
    /// 表格按可视区宽度分配列宽，首帧读到 0 会先按最小宽度画一帧、
    /// 下一帧再跳到真实宽度，切页时看起来就是表格抖动。
    pub fn viewport_width_or(&self, fallback: f32) -> f32 {
        let width = self.state.get().viewport.0;
        if width > 0.0 { width } else { fallback }
    }

    /// 当前纵向滚动位置（向下滚动时变大）。
    pub fn scroll_top(&self) -> f32 {
        -f32::from(self.handle.offset().y)
    }

    /// 可视区高度；首帧还没有排版结果时用 `fallback`。
    pub fn viewport_height_or(&self, fallback: f32) -> f32 {
        let height = self.state.get().viewport.1;
        if height > 0.0 { height } else { fallback }
    }

    /// 虚拟化渲染范围：只保留可视区上下各 `overscan` 行。
    /// gpui 在每个滚轮事件后都会重绘所属视图，整表重排几百行会明显掉帧；
    /// 只渲染可见行后，每帧的重排量基本恒定。
    pub fn visible_rows(
        &self,
        count: usize,
        row_height: f32,
        overscan: usize,
        fallback_viewport: f32,
    ) -> std::ops::Range<usize> {
        if count == 0 {
            return 0..0;
        }
        let viewport = self.viewport_height_or(fallback_viewport).max(row_height);
        let top = self.scroll_top().max(0.0);
        let first = (top / row_height).floor() as usize;
        let last = ((top + viewport) / row_height).ceil() as usize;
        let start = first.saturating_sub(overscan).min(count);
        let end = (last + overscan).min(count);
        start.min(end)..end
    }

    /// 滚动句柄：吸顶表头要按它判断当前位置（见 [`sticky`]）。
    pub fn handle(&self) -> ScrollHandle {
        self.handle.clone()
    }

    /// 渲染滚动区域。`view` 是所属页面：溢出状态或可视区尺寸变化时需要它重绘一帧。
    /// `content_width` 给了就同时支持横向滚动（表格比可视区窄时传 `None`）。
    /// `cx` 放在最后：`content` 的构建闭包可能借用它，先构造内容再借用，避免冲突。
    pub fn render<V: 'static>(
        &self,
        id: impl Into<ElementId>,
        view: Entity<V>,
        content_width: Option<f32>,
        content: impl IntoElement,
        cx: &mut App,
    ) -> impl IntoElement {
        // 拖动滑块时由滚动条通知所属页面重绘：内容是按页面渲染时的滚动偏移绘制的
        let vbar_view = view.clone().downgrade();
        self.vbar.update(cx, |bar, _| {
            bar.on_scroll = Some(Rc::new(move |cx| {
                let _ = vbar_view.update(cx, |_, cx| cx.notify());
            }));
        });
        let hbar_view = view.clone().downgrade();
        self.hbar.update(cx, |bar, _| {
            bar.on_scroll = Some(Rc::new(move |cx| {
                let _ = hbar_view.update(cx, |_, cx| cx.notify());
            }));
        });
        let (v_shown, h_shown) = self.state.get().scrollbars;
        let scroll_view = view.clone().downgrade();
        let probe = (self.handle.clone(), self.state.clone(), view);
        // 宽度必须落在直接子元素上：滚动容器的内容尺寸只按直接子元素的排版尺寸计算，
        // 孙子元素溢出不会变成可滚动区域
        let content = div().line_height(theme::line_height(13.0)).child(content);
        let content = match content_width {
            Some(width) => content.w(px(width)),
            None => content,
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .h_full()
                    // shortcut: gpui 每格滚轮滚「3 行 × 当前行高」，把这里的行高设成
                    // 100/3 px 即为每格 100px，与 Chromium 一致；内容再包一层恢复默认行高
                    .line_height(px(SCROLL_LINE_HEIGHT))
                    .overflow_y_scroll()
                    .when(content_width.is_some(), |el| el.overflow_x_scroll())
                    .track_scroll(&self.handle)
                    // 平滑滚动：内置滚动已把这一格瞬间加进偏移，这里把它撤回，
                    // 再用逐帧动画逼近目标，避免内容一次跳 100px
                    .on_scroll({
                        let handle = self.handle.clone();
                        let anim = self.anim.clone();
                        move |event: &ScrollEvent, _window: &mut Window, cx: &mut App| {
                            let mut delta = event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT));
                            if delta.x != px(0.0) && delta.y != px(0.0) {
                                if delta.x.abs() > delta.y.abs() {
                                    delta.y = px(0.0);
                                } else {
                                    delta.x = px(0.0);
                                }
                            }
                            // 横向滚动（shift+滚轮）保持内置的直接滚动
                            if delta.y == px(0.0) {
                                return;
                            }
                            let max = f32::from(handle.max_offset().y).max(0.0);
                            // 内置滚动不夹紧偏移：到边界后继续滚，原始值会越界。
                            // 用「未夹紧的原值」推算事件前位置，才不会在边界处
                            // 把偏移反向拉回有效区，导致滚动条来回弹跳。
                            let raw = -f32::from(handle.offset().y);
                            let post = raw.clamp(0.0, max);
                            let mut state = anim.borrow_mut();
                            if state.running {
                                // 动画进行中：撤回内置滚动刚加上的这一格，继续追新目标
                                handle.set_offset(point(handle.offset().x, px(-state.current)));
                                state.start = state.current;
                                state.elapsed = 0.0;
                                state.target = post;
                                return;
                            }
                            let pre = (raw + f32::from(delta.y)).clamp(0.0, max);
                            if (post - pre).abs() < 0.5 {
                                // 已在顶部 / 底部：把可能越界的原始偏移规整回边界
                                handle.set_offset(point(handle.offset().x, px(-post)));
                                return;
                            }
                            state.current = pre;
                            state.start = pre;
                            state.elapsed = 0.0;
                            state.target = post;
                            state.running = true;
                            handle.set_offset(point(handle.offset().x, px(-pre)));
                            drop(state);
                            let handle = handle.clone();
                            let anim = anim.clone();
                            let _ = scroll_view.update(cx, |_, cx| {
                                cx.spawn(async move |this, cx| {
                                    loop {
                                        cx.background_executor()
                                            .timer(Duration::from_millis(16))
                                            .await;
                                        let (current, done) = {
                                            let mut state = anim.borrow_mut();
                                            // 拖动滚动条 / 键盘跳转改了偏移：立即让出控制权
                                            let actual = -f32::from(handle.offset().y);
                                            if (actual - state.current).abs() > 1.0 {
                                                state.running = false;
                                                break;
                                            }
                                            state.elapsed += 16.0;
                                            let progress =
                                                (state.elapsed / SCROLL_ANIM_MS).min(1.0);
                                            // ease-out：起步快、收尾稳
                                            let eased = 1.0 - (1.0 - progress).powi(3);
                                            state.current = state.start
                                                + (state.target - state.start) * eased;
                                            let done = progress >= 1.0;
                                            if done {
                                                state.current = state.target;
                                                state.running = false;
                                            }
                                            (state.current, done)
                                        };
                                        let alive = this
                                            .update(cx, |_, cx| {
                                                handle.set_offset(point(
                                                    handle.offset().x,
                                                    px(-current),
                                                ));
                                                cx.notify();
                                            })
                                            .is_ok();
                                        if done || !alive {
                                            break;
                                        }
                                    }
                                })
                                .detach();
                            });
                        }
                    })
                    .child(content),
            )
            // 滚动条覆盖在内容上（原版是 Chromium 的覆盖式滚动条）：不占内容宽度
            .when(v_shown, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .bottom_0()
                        .w(px(4.0))
                        .child(self.vbar.clone()),
                )
            })
            .when(h_shown, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(4.0))
                        .child(self.hbar.clone()),
                )
            })
            // 排版后才知道内容是否溢出、可视区多宽：与上一帧结论不同时让所属视图重绘一帧
            .child(canvas(
                move |_, _, _| (),
                move |_, _, _, cx: &mut App| {
                    let (handle, shown, view) = (&probe.0, &probe.1, probe.2.clone());
                    let bounds = handle.bounds();
                    let scrollbars = (
                        handle.max_offset().y > px(0.0),
                        handle.max_offset().x > px(0.0),
                    );
                    let now = LayoutState {
                        scrollbars,
                        viewport: (f32::from(bounds.size.width), f32::from(bounds.size.height)),
                    };
                    if now != shown.get() {
                        shown.set(now);
                        // 绘制中直接 notify 不一定会再排一帧，推迟到本轮 effect 之后再让页面重绘
                        cx.defer(move |cx| view.update(cx, |_, cx| cx.notify()));
                    }
                },
            ))
    }
}

/// 滚动条：轨道透明，只画滑块；滑块可拖拽，点击轨道朝该方向翻一屏。
pub struct ScrollBar {
    handle: ScrollHandle,
    horizontal: bool,
    /// 拖动滑块时通知所属页面重绘（页面按渲染时的滚动偏移绘制内容）
    on_scroll: Option<Rc<dyn Fn(&mut App)>>,
    /// 按下点在滑块内的偏移：拖动时保持这个相对位置
    grab_offset: Option<Pixels>,
}

impl ScrollBar {
    /// 供自带滚动容器的组件（如下拉浮层）复用：轨道由调用方摆放。
    pub(crate) fn new(
        handle: ScrollHandle,
        horizontal: bool,
        on_scroll: Option<Rc<dyn Fn(&mut App)>>,
    ) -> Self {
        Self {
            handle,
            horizontal,
            on_scroll,
            grab_offset: None,
        }
    }

    /// (当前偏移, 最大偏移, 可视长度)：纵向或横向。
    fn metrics(&self) -> (Pixels, Pixels, Pixels) {
        let bounds = self.handle.bounds();
        if self.horizontal {
            (
                -self.handle.offset().x,
                self.handle.max_offset().x,
                bounds.size.width,
            )
        } else {
            (
                -self.handle.offset().y,
                self.handle.max_offset().y,
                bounds.size.height,
            )
        }
    }

    /// 滑块起点与长度（相对轨道）。
    fn thumb(&self) -> (Pixels, Pixels) {
        let (offset, max, viewport) = self.metrics();
        let content = viewport + max;
        let length = if content > px(0.0) {
            (viewport * (f32::from(viewport) / f32::from(content))).min(viewport)
        } else {
            viewport
        };
        // 偏移越界（滚轮惯性 / 程序设置）时滑块也不能画出轨道
        let travel = viewport - length;
        let start = if max > px(0.0) {
            (offset / max * travel).clamp(px(0.0), travel)
        } else {
            px(0.0)
        };
        (start, length)
    }

    fn move_to(&mut self, offset: Pixels, cx: &mut Context<Self>) {
        let (_, max, _) = self.metrics();
        let offset = offset.clamp(px(0.0), max);
        let mut next: Point<Pixels> = self.handle.offset();
        if self.horizontal {
            next.x = -offset;
        } else {
            next.y = -offset;
        }
        self.handle.set_offset(next);
        // set_offset 不会通知滚动内容所属的页面；由这里补发，内容才会跟着移动
        if let Some(on_scroll) = &self.on_scroll {
            on_scroll(cx);
        }
        cx.notify();
    }

    /// 点在轨道上：朝点击方向翻一屏（点在滑块上由拖拽处理）。
    fn track_click(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (offset, _, viewport) = self.metrics();
        let (start, length) = self.thumb();
        let bounds = self.handle.bounds();
        let position = if self.horizontal {
            event.position.x - bounds.left()
        } else {
            event.position.y - bounds.top()
        };
        if position >= start && position <= start + length {
            // 记住指针在滑块内的位置，拖动时保持这个相对位置
            self.grab_offset = Some(position - start);
            return;
        }
        self.grab_offset = None;
        self.move_to(
            offset + if position < start { viewport } else { -viewport },
            cx,
        );
    }

    fn drag_move(
        &mut self,
        event: &DragMoveEvent<()>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (_, max, viewport) = self.metrics();
        let (_, length) = self.thumb();
        let travel = viewport - length;
        if travel <= px(0.0) {
            return;
        }
        let position = if self.horizontal {
            event.event.position.x - event.bounds.left()
        } else {
            event.event.position.y - event.bounds.top()
        };
        let grab = self.grab_offset.unwrap_or(px(0.0));
        let ratio = ((position - grab) / travel).clamp(0.0, 1.0);
        self.move_to(max * ratio, cx);
    }
}

impl Render for ScrollBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (_, max, _) = self.metrics();
        let (start, length) = self.thumb();
        let (track, thumb) = if self.horizontal {
            (
                div().h(px(4.0)).w_full(),
                div().h(px(4.0)).w(length).left(start),
            )
        } else {
            (
                div().w(px(4.0)).h_full(),
                div().w(px(4.0)).h(length).top(start),
            )
        };
        track
            .relative()
            .flex_none()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::track_click))
            .on_drag_move(cx.listener(Self::drag_move))
            // 内容没有溢出时没有滑块
            .when(max > px(0.0), |el| {
                el.child(
                    thumb
                        .id("thumb")
                        .absolute()
                        .rounded(px(2.0))
                        .bg(rgb(theme::THUMB))
                        .hover(|s| s.bg(rgb(theme::THUMB_HOVER)))
                        .on_drag((), |_, _, _, cx| cx.new(|_| Empty)),
                )
            })
    }
}

/// 吸顶元素（对应 CSS 的 `position: sticky; top: 0`）：放进带 [`ScrollHandle`] 的滚动容器里，
/// 滚过容器顶部后钉在那里；排版上仍占原来的位置。
pub fn sticky(handle: ScrollHandle, child: impl IntoElement) -> Sticky {
    Sticky {
        handle,
        child: child.into_any_element(),
    }
}

pub struct Sticky {
    handle: ScrollHandle,
    child: AnyElement,
}

impl Element for Sticky {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // bounds 已含滚动偏移：被滚过容器顶部多少，就往下挪回多少
        let top = bounds.top().max(self.handle.bounds().top());
        let offset = window.element_offset() + point(px(0.0), top - bounds.top());
        self.child.prepaint_at(offset, window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
