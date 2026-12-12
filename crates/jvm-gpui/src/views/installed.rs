//! 已安装页：对应前端 `views/InstalledView.vue`。
//!
//! 表格是浏览器的自动布局：列宽按各列最大内容宽度等比分配，规则见 [`auto_columns`]。

use std::path::Path;

use gpui::{
    div, prelude::*, px, rgb, white, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window,
};

use super::available_width;
use crate::backend::LocalJdk;
use crate::i18n;
use crate::store::{display_name, Store};
use crate::theme::{self, TextExt};
use crate::ui::{
    auto_columns, cell, danger_spinner, h2, header_row, muted, page_head, spacer, sticky, th,
    Button, ButtonKind, ScrollArea, TitleExt, CELL_PAD, HEADER_H,
};

/// 行高：上下内边距 9 + 最高的控件（描边按钮 26）+ 1px 分隔线。
const ROW_HEIGHT: f32 = 45.0;
/// 操作列宽度（`th.w-actions { width: 210px }`）。
const ACTIONS_WIDTH: f32 = 210.0;
/// 容器放不下时操作列收到内容宽度（三个按钮 + 间距 + 内边距）。
const ACTIONS_MIN_WIDTH: f32 = 196.0;

pub struct InstalledView {
    store: Entity<Store>,
    scroll: ScrollArea,
    _subscription: Subscription,
}

/// 各列的最大内容宽度（自动布局的输入）：名称 / 发行商 / 版本 / 路径 / 安装日期 / 状态。
fn column_maxes(
    window: &Window,
    jdks: &[LocalJdk],
    headings: [&str; 6],
    unknown: &str,
    current: &str,
    installed: &str,
) -> [f32; 6] {
    let raw = |text: &str, mono: bool, weight: FontWeight, size: f32| {
        f32::from(theme::text_width(window, text, mono, weight, size))
    };
    let mut maxes = [0.0; 6];
    for (col, heading) in headings.into_iter().enumerate() {
        maxes[col] = raw(heading, false, FontWeight::MEDIUM, 12.0) + CELL_PAD * 2.0;
    }
    for jdk in jdks {
        let vendor = jdk.vendor.clone().unwrap_or_else(|| unknown.to_string());
        let version = jdk.java_version.clone().unwrap_or_else(|| unknown.to_string());
        let date = jdk.installed_at.clone().unwrap_or_else(|| "-".to_string());
        let pad = CELL_PAD * 2.0;
        // 状态徽章：内边距 24 + 图标 13 + 间距 4（「已安装」另有 2px 边框）+ 文字
        let badge = 41.0
            + if jdk.is_current { 0.0 } else { 2.0 }
            + raw(
                if jdk.is_current { current } else { installed },
                false,
                FontWeight::NORMAL,
                11.0,
            );
        let values = [
            // `th.w-name { min-width: 150px }` 在下面统一兜底
            raw(&display_name(jdk), false, FontWeight::MEDIUM, 13.0) + pad,
            raw(&vendor, false, FontWeight::NORMAL, 13.0) + pad,
            raw(&version, true, FontWeight::NORMAL, 12.0) + pad,
            // `.path { max-width: 300px }`
            (raw(&jdk.dir, true, FontWeight::NORMAL, 13.0) + pad).min(300.0),
            raw(&date, true, FontWeight::NORMAL, 13.0) + pad,
            badge,
        ];
        for (col, value) in values.into_iter().enumerate() {
            maxes[col] = maxes[col].max(value);
        }
    }
    maxes[0] = maxes[0].max(150.0);
    maxes
}

/// 状态徽章：当前 = 深色实底，已安装 = 浅色描边；图标颜色跟随文字色。
fn badge(current: bool, text: SharedString) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .pt(px(3.0))
        .pb(px(3.0))
        .pl(px(12.0))
        .pr(px(12.0))
        .rounded_full()
        .text(11.0)
        .whitespace_nowrap()
        .when(current, |el| el.bg(rgb(theme::BTN)).text_color(white()))
        .when(!current, |el| {
            el.bg(rgb(theme::BG2))
                .border_1()
                .border_color(rgb(theme::BORDER_STRONG))
                .text_color(rgb(theme::TEXT))
        })
        .child(
            gpui::svg()
                .data(theme::BADGE_CHECK)
                .size(px(13.0))
                .flex_none()
                // SVG 不继承文字颜色
                .text_color(rgb(if current { 0xffffff } else { theme::TEXT })),
        )
        .child(text)
}

impl InstalledView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 进入页面时刷新本地列表
        store.update(cx, |s, cx| {
            s.refresh_local(cx).detach();
        });
        let subscription = cx.observe_in(&store, window, |_, _, _, cx| cx.notify());
        Self {
            store,
            scroll: ScrollArea::new(cx),
            _subscription: subscription,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        ix: usize,
        last: bool,
        jdk: &LocalJdk,
        widths: &[f32],
        actions_width: f32,
        uninstalling_dir: Option<&str>,
        unknown: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = |key: &'static str| i18n::t(cx, key);
        let vendor = jdk.vendor.clone().unwrap_or_else(|| unknown.to_string());
        let version = jdk.java_version.clone().unwrap_or_else(|| unknown.to_string());
        let date = jdk.installed_at.clone().unwrap_or_else(|| "-".to_string());
        let this_uninstalling = uninstalling_dir == Some(jdk.dir.as_str());
        let any_uninstalling = uninstalling_dir.is_some();

        // 设为默认
        let dir = jdk.dir.clone();
        let use_button = {
            let store = self.store.clone();
            Button::new("use", label("installed.use"))
                .kind(ButtonKind::Primary)
                .small()
                .on_click(move |_, _, cx| {
                    store.update(cx, |s, cx| {
                        s.use_jdk(dir.clone(), cx).detach();
                    })
                })
        };
        // 取消默认
        let unset_button = {
            let store = self.store.clone();
            let jdk = jdk.clone();
            Button::new("unset", label("installed.unset"))
                .small()
                .on_click(move |_, _, cx| {
                    store.update(cx, |s, cx| s.request_unset_default(jdk.clone(), cx))
                })
        };
        // 打开目录
        let open_button = {
            let dir = jdk.dir.clone();
            Button::new("open", label("installed.open"))
                .small()
                .on_click(move |_, _, cx| cx.open_with_system(Path::new(&dir)))
        };
        // 卸载：有卸载任务在途时全部禁用，本行的那个转圈
        let uninstall_button = {
            let store = self.store.clone();
            let jdk = jdk.clone();
            let button = Button::new(
                "uninstall",
                label(if this_uninstalling {
                    "installed.uninstalling"
                } else {
                    "installed.uninstall"
                }),
            )
            .kind(ButtonKind::Danger)
            .small()
            .disabled(any_uninstalling)
            .on_click(move |_, _, cx| store.update(cx, |s, cx| s.request_uninstall(jdk.clone(), cx)));
            if this_uninstalling {
                button.leading(danger_spinner().mr(px(2.0)))
            } else {
                button
            }
        };

        div()
            .id(("row", ix))
            .flex()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .hover(|s| s.bg(rgb(theme::BG2)))
            .when(!last, |el| {
                el.border_b_1().border_color(rgb(theme::ROW_BORDER))
            })
            .child(
                cell()
                    .w(px(widths[0]))
                    .child(div().text(13.0).font_weight(FontWeight::MEDIUM).child(display_name(jdk))),
            )
            // 单元格自身的 `.muted` / `.mono` 字号被 `.table td { font-size: 13px }` 覆盖
            .child(cell().w(px(widths[1])).text_color(rgb(theme::TEXT2)).child(vendor))
            .child(cell().w(px(widths[2])).child(div().mono(12.0).child(version)))
            .child(
                cell()
                    .id(("path", ix))
                    .w(px(widths[3]))
                    .title(jdk.dir.clone())
                    .child(div().mono(13.0).text_color(rgb(theme::TEXT2)).truncate().child(jdk.dir.clone())),
            )
            .child(
                cell()
                    .w(px(widths[4]))
                    .child(div().mono(13.0).text_color(rgb(theme::TEXT2)).whitespace_nowrap().child(date)),
            )
            .child(
                cell().w(px(widths[5])).child(badge(
                    jdk.is_current,
                    label(if jdk.is_current {
                        "installed.current"
                    } else {
                        "installed.installed"
                    }),
                )),
            )
            .child(
                cell()
                    .w(px(actions_width))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(if jdk.is_current { unset_button } else { use_button })
                            .child(open_button)
                            .child(uninstall_button),
                    ),
            )
    }
}

impl Render for InstalledView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (jdks, java_home, uninstalling_dir) = {
            let store = self.store.read(cx);
            (
                store.local_jdks.clone(),
                store.current_java_home.clone(),
                store.uninstalling_dir.clone(),
            )
        };
        let unknown = i18n::t(cx, "installed.unknown").to_string();
        let current = i18n::t(cx, "installed.current").to_string();
        let installed = i18n::t(cx, "installed.installed").to_string();
        let headings = [
            i18n::t(cx, "installed.colName").to_string(),
            i18n::t(cx, "installed.colVendor").to_string(),
            i18n::t(cx, "installed.colVersion").to_string(),
            i18n::t(cx, "installed.colPath").to_string(),
            i18n::t(cx, "installed.colInstallDate").to_string(),
            i18n::t(cx, "installed.colStatus").to_string(),
        ];
        let headings = [
            headings[0].as_str(),
            headings[1].as_str(),
            headings[2].as_str(),
            headings[3].as_str(),
            headings[4].as_str(),
            headings[5].as_str(),
        ];
        let maxes = column_maxes(window, &jdks, headings, &unknown, &current, &installed);

        // 列宽：放得下时等比放大填满；放不下时保持最大内容宽度、整表横向滚动
        let available = self.scroll.viewport_width_or(available_width(window));
        let scale = auto_columns(available, &maxes, ACTIONS_WIDTH);
        let (widths, actions_width, table_width) = if scale > 1.0 {
            let widths: Vec<f32> = maxes.iter().map(|w| w * scale).collect();
            (widths, ACTIONS_WIDTH, available)
        } else {
            (
                maxes.to_vec(),
                ACTIONS_MIN_WIDTH,
                maxes.iter().sum::<f32>() + ACTIONS_MIN_WIDTH,
            )
        };

        let heading_cells = [
            i18n::t(cx, "installed.colName"),
            i18n::t(cx, "installed.colVendor"),
            i18n::t(cx, "installed.colVersion"),
            i18n::t(cx, "installed.colPath"),
            i18n::t(cx, "installed.colInstallDate"),
            i18n::t(cx, "installed.colStatus"),
        ];
        let mut header = header_row();
        for (text, width) in heading_cells.into_iter().zip(&widths) {
            header = header.child(th(text).w(px(*width)));
        }
        let header = header.child(th(i18n::t(cx, "installed.colAction")).w(px(actions_width)));

        let count = jdks.len();
        // 只渲染可视区附近的行：gpui 每个滚轮事件后都会重绘本视图，
        // 整表重排会掉帧；用上下占位块保持滚动高度不变。
        let visible = self.scroll.visible_rows(
            count,
            ROW_HEIGHT,
            4,
            f32::from(window.viewport_size().height),
        );
        let body = if jdks.is_empty() {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .border_1()
                .border_dashed()
                .border_color(rgb(theme::BORDER_STRONG))
                .rounded(px(theme::RADIUS))
                .text_color(rgb(theme::TEXT2))
                .text_center()
                .child(i18n::t(cx, "installed.empty"))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.scroll.render(
                    "installed",
                    cx.entity(),
                    Some(table_width),
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .w(px(table_width))
                        // 吸顶表头排在行之后：gpui 按树的顺序绘制，后画的才盖得住滚过的行
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .pt(px(HEADER_H))
                                .child(div().h(px(visible.start as f32 * ROW_HEIGHT)))
                                .children(
                                    jdks.iter()
                                        .enumerate()
                                        .skip(visible.start)
                                        .take(visible.end - visible.start)
                                        .map(|(ix, jdk)| {
                                            self.row(
                                                ix,
                                                ix + 1 == count,
                                                jdk,
                                                &widths,
                                                actions_width,
                                                uninstalling_dir.as_deref(),
                                                &unknown,
                                                cx,
                                            )
                                        }),
                                )
                                .child(div().h(px((count - visible.end) as f32 * ROW_HEIGHT))),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .child(sticky(self.scroll.handle(), header)),
                        ),
                    cx,
                ))
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                page_head(12.0, 14.0)
                    .child(h2(16.0, i18n::t(cx, "installed.title")))
                    .child(muted(i18n::tf(cx, "installed.count", &[("n", &count.to_string())])))
                    .child(spacer())
                    // 当前 JAVA_HOME：标签 + 等宽路径（超长省略）
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .max_w(px(420.0))
                            .child(muted(format!("{}:", i18n::t(cx, "installed.currentHome"))))
                            .child(
                                div()
                                    .mono(12.0)
                                    .min_w_0()
                                    .truncate()
                                    .child(java_home.unwrap_or_else(|| {
                                        i18n::t(cx, "installed.none").to_string()
                                    })),
                            ),
                    )
                    .child(
                        Button::new("refresh", i18n::t(cx, "common.refresh"))
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.update(cx, |s, cx| s.refresh_local(cx).detach());
                            })),
                    ),
            )
            .child(body)
    }
}
