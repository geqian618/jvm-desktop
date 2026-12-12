//! 日志页：对应前端 `views/LogView.vue`。

use std::time::Duration;

use gpui::{
    div, prelude::*, px, rgb, ClipboardItem, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Subscription, Window,
};

use crate::backend::{AppLog, Level};
use crate::i18n;
use crate::store::{format_log_time, Store};
use crate::theme::{self, TextExt};
use crate::ui::{h2, page_head, spacer, Button, ScrollArea};

pub struct LogsView {
    store: Entity<Store>,
    scroll: ScrollArea,
    /// 点「复制」后 2 秒内按钮文字变成「已复制」
    copied: bool,
    /// 上次看到的日志条数：有新日志时自动滚到底部
    seen_logs: usize,
    _subscription: Subscription,
}

impl LogsView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let seen_logs = store.read(cx).logs.len();
        let subscription = cx.observe_in(&store, window, |this, store, window, cx| {
            let len = store.read(cx).logs.len();
            if len != this.seen_logs {
                this.seen_logs = len;
                // 新日志到达时自动滚到底部（等这一帧排版完成）
                let scroll = this.scroll.clone();
                window.on_next_frame(move |_, _| scroll.scroll_to_bottom());
            }
            cx.notify();
        });
        Self {
            store,
            scroll: ScrollArea::new(cx),
            copied: false,
            seen_logs,
            _subscription: subscription,
        }
    }

    fn copy(&mut self, _event: &gpui::ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.store.read(cx).logs_text();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(2))
                .await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn clear(&mut self, _event: &gpui::ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| s.clear_logs(cx));
        self.seen_logs = 0;
    }

    /// 一行日志：时间、级别、内容。
    fn line(&self, log: &AppLog) -> gpui::Div {
        let level_color = match log.level {
            Level::Info => theme::TEXT2,
            Level::Success => theme::OK,
            Level::Warn => 0xb8860b,
            Level::Error => theme::DANGER,
        };
        div()
            .flex()
            .child(
                div()
                    .flex_none()
                    .mr(px(8.0))
                    .text_color(rgb(theme::TEXT2))
                    .child(format_log_time(log.ts)),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(52.0))
                    .mr(px(8.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(level_color))
                    .child(log.level.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(log.level == Level::Error, |el| el.text_color(rgb(theme::DANGER)))
                    .child(log.message.clone()),
            )
    }
}

impl Render for LogsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let logs: Vec<AppLog> = self.store.read(cx).logs.iter().cloned().collect();
        let inner = if logs.is_empty() {
            div()
                .py(px(40.0))
                .text_color(rgb(theme::TEXT2))
                .child(i18n::t(cx, "logs.empty"))
        } else {
            div().children(logs.iter().map(|log| self.line(log)))
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                page_head(12.0, 14.0)
                    .child(h2(16.0, i18n::t(cx, "logs.title")))
                    .child(spacer())
                    .child(
                        Button::new(
                            "copy",
                            i18n::t(
                                cx,
                                if self.copied {
                                    "logs.copied"
                                } else {
                                    "logs.copy"
                                },
                            ),
                        )
                        .small()
                        .on_click(cx.listener(Self::copy)),
                    )
                    .child(
                        Button::new("clear", i18n::t(cx, "logs.clear"))
                            .small()
                            .on_click(cx.listener(Self::clear)),
                    ),
            )
            // 日志区：等宽字体、行高 1.9；内边距放在滚动内容里，滚动条贴右边线
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(theme::BG2))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .rounded(px(theme::RADIUS))
                    .child(self.scroll.render(
                        "logs",
                        cx.entity(),
                        None,
                        div()
                            .mono(12.0)
                            .line_height(px(22.8))
                            .pt(px(10.0))
                            .pb(px(10.0))
                            .pl(px(12.0))
                            .pr(px(12.0))
                            .child(inner),
                        cx,
                    )),
            )
    }
}
