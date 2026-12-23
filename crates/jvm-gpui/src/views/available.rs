//! 「所有版本」页：对应前端 `views/AvailableView.vue`。
//!
//! 全量数据一次拉取，切换发行商 / 压缩格式才重新请求；大版本、维护状态、支持类型
//! 筛选都在本地完成。表格是固定布局（列宽按百分比），表头吸顶。

use gpui::{
    div, prelude::*, px, rgb, rgba, App, ClickEvent, Context, CursorStyle, Entity,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use jvm_core::model::Release;

use super::available_width;
use crate::backend::Stage;
use crate::i18n;
use crate::store::{
    compact_speed, fixed, format_size, DialogKind, DialogOptions, InstallState, Store,
};
use crate::theme::{self, TextExt};
use crate::ui::{
    card, cell, ellipsis, header_row, h2, muted, page_head, progress_ring, spacer, spinner,
    sticky, th, Button, ButtonKind, Checkbox, ScrollArea, Select, TitleExt, HEADER_H,
};

/// 行高：上下内边距 9 + 操作列内容 28 + 1px 分隔线。
const ROW_HEIGHT: f32 = 47.0;
/// 表格最小宽度（`min-width: 1000px`），更窄时整表横向滚动。
const MIN_TABLE_WIDTH: f32 = 1000.0;
/// 各列宽度占比（`table-layout: fixed`）：名称 / 发行商 / 发行商版本 / JDK 版本 / 支持类型 / 大小 / 操作。
const COLUMN_RATIOS: [f32; 7] = [0.18, 0.15, 0.13, 0.13, 0.14, 0.14, 0.13];
/// `.actions > *`：操作列的每个直接子元素都是 28px 高、垂直居中，子元素间距 8。
const ACTION_HEIGHT: f32 = 28.0;

/// 筛选项：标签 + 下拉框，间距 8（`label`：12.5px 次要色）。
fn filter(label: SharedString, select: Entity<Select>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().text(12.5).text_color(rgb(theme::TEXT2)).child(label))
        .child(select)
}

/// `.state`：虚线框的加载 / 报错 / 无数据提示，占满剩余高度。
fn state_box() -> gpui::Div {
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .bg(rgb(theme::BG))
        .border_1()
        .border_dashed()
        .border_color(rgb(theme::BORDER))
        .rounded(px(theme::RADIUS))
        .text(13.0)
        .text_center()
}

fn support_options(cx: &App) -> Vec<(String, String)> {
    vec![
        (String::new(), i18n::t(cx, "available.all").to_string()),
        ("lts".to_string(), "LTS".to_string()),
        ("mts".to_string(), "MTS".to_string()),
        ("sts".to_string(), "STS".to_string()),
    ]
}

fn archive_options() -> Vec<(String, String)> {
    vec![("zip".to_string(), "zip".to_string()), ("tar.gz".to_string(), "tar.gz".to_string())]
}

/// 操作列里的按钮：`.actions > *` 让按钮盒子高 28，文字垂直居中，左右内边距 8。
fn action_button(
    id: &'static str,
    label: SharedString,
    kind: ButtonKind,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    // 描边款的边框占 1px，上下内边距各减 1
    let vertical = if kind == ButtonKind::Primary { 6.0 } else { 5.0 };
    Button::new(id, label)
        .kind(kind)
        .padding(vertical, 8.0)
        .disabled(disabled)
        .on_click(on_click)
}

/// 单元格里的等宽文字（超出省略）。
fn mono(text: impl Into<SharedString>) -> gpui::Div {
    div().mono(13.0).min_w_0().truncate().child(text.into())
}

/// `.pill.pill-ok`：LTS 标签。
fn pill(text: SharedString) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .pt(px(2.0))
        .pb(px(2.0))
        .pl(px(10.0))
        .pr(px(10.0))
        .rounded_full()
        .text(11.0)
        .text_color(rgb(theme::OK))
        .border_1()
        .border_color(rgba(0x1d9a6c59))
        .bg(rgba(0x1d9a6c0f))
        .child(text)
}

/// `.loading-row`：转圈 + 状态文字，高 28。
fn loading_row(text: SharedString) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(ACTION_HEIGHT))
        .child(spinner())
        .child(text)
}

pub struct AvailableView {
    store: Entity<Store>,
    /// 支持类型筛选："" / lts / mts / sts（本地状态）
    support_type: String,
    vendor: Entity<Select>,
    feature_version: Entity<Select>,
    support: Entity<Select>,
    archive_type: Entity<Select>,
    scroll: ScrollArea,
    _subscriptions: Vec<Subscription>,
}

impl AvailableView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 进入页面时拉取包列表
        store.update(cx, |s, cx| {
            s.load_releases(cx).detach();
        });
        let vendor = cx.new(|cx| {
            Select::new(Vec::new(), "", cx).min_width(180.0).on_change({
                let store = store.clone();
                move |value, _, cx| store.update(cx, |s, cx| s.set_vendor(value, cx))
            })
        });
        let feature_version = cx.new(|cx| {
            Select::new(Vec::new(), "", cx).min_width(90.0).on_change({
                let store = store.clone();
                move |value, _, cx| {
                    store.update(cx, |s, cx| s.set_feature_version(value.parse().ok(), cx))
                }
            })
        });
        let view = cx.entity().downgrade();
        let support = cx.new(|cx| {
            Select::new(support_options(cx), "", cx).min_width(90.0).on_change(move |value, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.support_type = value;
                    cx.notify();
                });
            })
        });
        let archive_type = cx.new(|cx| {
            Select::new(archive_options(), "", cx).min_width(90.0).on_change({
                let store = store.clone();
                move |value, _, cx| store.update(cx, |s, cx| s.set_archive_type(value, cx))
            })
        });
        let subscriptions = vec![
            cx.observe_in(&store, window, |this, store, _, cx| {
                this.store_changed(&store, cx)
            }),
            // 语言切换后重建「支持类型」选项文案（其余文案在 render 里实时取）
            cx.observe_global::<i18n::Locale>(|this, cx| {
                let support = this.support_type.clone();
                this.support.update(cx, |select, cx| {
                    select.sync(support_options(cx), support, cx)
                });
                cx.notify();
            }),
        ];
        let mut this = Self {
            store,
            support_type: String::new(),
            vendor,
            feature_version,
            support,
            archive_type,
            scroll: ScrollArea::new(cx),
            _subscriptions: subscriptions,
        };
        this.store_changed(&this.store.clone(), cx);
        this
    }

    /// 发行商 / 大版本下拉跟随界面状态（大版本选项 = 当前有包的大版本，降序）。
    fn store_changed(&mut self, store: &Entity<Store>, cx: &mut Context<Self>) {
        let (distributions, features, vendor, feature, archive) = {
            let store = store.read(cx);
            let mut features = vec![(String::new(), i18n::t(cx, "available.all").to_string())];
            features.extend(store.feature_versions().into_iter().map(|major| {
                // 「21 · LTS」：只有大版本表里标了 LTS 的才带后缀
                let label = if store.is_lts_major(major) {
                    format!("{major} · {}", i18n::t(cx, "available.lts"))
                } else {
                    major.to_string()
                };
                (major.to_string(), label)
            }));
            (
                store
                    .distributions
                    .iter()
                    .map(|distribution| (distribution.api_name.clone(), distribution.name.clone()))
                    .collect::<Vec<_>>(),
                features,
                store.filters.vendor.clone(),
                store
                    .filters
                    .feature_version
                    .map(|major| major.to_string())
                    .unwrap_or_default(),
                store.filters.archive_type.clone(),
            )
        };
        self.vendor.update(cx, |select, cx| select.sync(distributions, vendor, cx));
        self.feature_version.update(cx, |select, cx| select.sync(features, feature, cx));
        self.archive_type.update(cx, |select, cx| select.sync(archive_options(), archive, cx));
        // 「全部 / LTS / MTS / STS」的「全部」跟随语言
        let support = self.support_type.clone();
        self.support.update(cx, |select, cx| select.sync(support_options(cx), support, cx));
        cx.notify();
    }

    /// 当前筛选下的包下标：store 已按版本降序排好，这里只叠加支持类型筛选。
    fn release_indices(&self, cx: &App) -> Vec<usize> {
        let support = self.support_type.as_str();
        let store = self.store.read(cx);
        let packages = &store.all_packages;
        store
            .release_order()
            .into_iter()
            .filter(|&i| support.is_empty() || packages[i].term.eq_ignore_ascii_case(support))
            .collect()
    }

    /// 空闲时的两个按钮：下载在前（已下载 / 不可直下则禁用），安装在后。
    fn idle_actions(
        &self,
        release: &Release,
        downloaded: bool,
        installed: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let directly = release.package.direct_url.is_some() || release.package.info_uri.is_some();
        // 需到发行商官网接受许可协议的包不能直下，按钮用悬浮提示说明原因
        let license = (!directly).then(|| i18n::t(cx, "available.licenseRequired"));
        let download = {
            let store = self.store.clone();
            let release = release.clone();
            action_button(
                "download",
                i18n::t(
                    cx,
                    if downloaded {
                        "available.downloaded"
                    } else {
                        "available.downloadOnly"
                    },
                ),
                ButtonKind::Ghost,
                downloaded || !directly,
                move |_, _, cx| {
                    let _ = store.update(cx, |s, cx| s.download_only(&release, cx));
                },
            )
        };
        let install = {
            let store = self.store.clone();
            let release = release.clone();
            action_button(
                "install",
                i18n::t(
                    cx,
                    if installed {
                        "available.installed"
                    } else {
                        "available.install"
                    },
                ),
                ButtonKind::Primary,
                installed || !directly,
                move |_, _, cx| {
                    let _ = store.update(cx, |s, cx| s.install(&release, cx));
                },
            )
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(ACTION_HEIGHT))
            .child(
                div()
                    .id("download-title")
                    .when(license.is_some(), |el| el.title(license.clone().unwrap()))
                    .child(download),
            )
            .child(
                div()
                    .id("install-title")
                    .when(license.is_some(), |el| el.title(license.clone().unwrap()))
                    .child(install),
            )
            .into_any_element()
    }

    /// 进行中 / 结束的任务在操作列里的展示。
    fn progress(&self, state: &InstallState, id: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        match state.stage {
            Stage::Download => {
                let store = self.store.clone();
                let id = id.to_string();
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .h(px(ACTION_HEIGHT))
                    .child(
                        // 环形进度 + 百分比（定宽吸收位数变化）+ 速度
                        div().flex().items_center().min_w_0()
                            .child(div().flex_none().mr(px(6.0)).child(progress_ring(state.percent)))
                            .child(div().flex_none().w(px(24.0)).mr(px(6.0)).text(11.0).child(format!("{}%", fixed(state.percent, 0))))
                            .child(div().min_w_0().truncate().text(11.0).text_color(rgb(theme::TEXT2)).child(compact_speed(state.speed))),
                    )
                    // 取消按钮弱化为纯图标：灰色 ×，悬停变红
                    .child(
                        div()
                            .id("cancel")
                            .flex_none()
                            .text(20.0)
                            .line_height(px(20.0))
                            .text_color(rgb(theme::TEXT2))
                            .cursor(CursorStyle::PointingHand)
                            .hover(|s| s.text_color(rgb(theme::DANGER)))
                            .title(i18n::t(cx, "common.cancel"))
                            .on_click(move |_, _, cx| store.update(cx, |s, cx| s.cancel_task(&id, cx)))
                            .child("×"),
                    )
                    .into_any_element()
            }
            Stage::Prepare => loading_row(i18n::t(cx, "available.preparing")).into_any_element(),
            Stage::Extract => loading_row(i18n::t(cx, "available.extracting")).into_any_element(),
            Stage::Done => div()
                .flex()
                .items_center()
                .h(px(ACTION_HEIGHT))
                .text_color(rgb(theme::OK))
                .child(format!("✓ {}", i18n::t(cx, "available.done")))
                .into_any_element(),
            Stage::Cancelled => div()
                .flex()
                .items_center()
                .h(px(ACTION_HEIGHT))
                .text(12.0)
                .text_color(rgb(theme::TEXT2))
                .child(i18n::t(cx, "available.cancelled"))
                .into_any_element(),
            Stage::Error => {
                // 点「失败」弹出完整错误：打包版没有控制台，这是唯一的错误出口
                let store = self.store.clone();
                let message = state.message.clone();
                let clicked = message.clone();
                div()
                    .id("failed")
                    .flex()
                    .items_center()
                    .h(px(ACTION_HEIGHT))
                    .text_color(rgb(theme::DANGER))
                    .cursor(CursorStyle::PointingHand)
                    .title(message.clone())
                    .on_click(move |_, _, cx| {
                        store.update(cx, |s, cx| {
                            s.alert(
                                DialogOptions::new(
                                    i18n::t(cx, "available.failed"),
                                    if clicked.is_empty() {
                                        "unknown error".to_string()
                                    } else {
                                        clicked.clone()
                                    },
                                )
                                .kind(DialogKind::Error),
                                cx,
                            );
                        })
                    })
                    .child(format!("{}: ", i18n::t(cx, "available.failed")))
                    .child(div().max_w(px(110.0)).truncate().text(11.0).child(message))
                    .into_any_element()
            }
        }
    }

    fn row(
        &self,
        ix: usize,
        last: bool,
        release: &Release,
        widths: &[f32],
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = release.id().to_string();
        let name = format!("{}@{}", release.vendor, release.version);
        let (lts, vendor_name, installed, downloaded, state) = {
            let store = self.store.read(cx);
            (
                store.is_lts_major(release.feature),
                store.vendor_name(&release.vendor).to_string(),
                // 标记已安装：按索引登记的 id（vendor@version）与包 id 匹配
                store
                    .local_jdks
                    .iter()
                    .any(|jdk| jdk.id.as_deref() == Some(id.as_str())),
                store.downloaded_ids.contains(&id),
                store.install_states.get(&id).cloned(),
            )
        };
        let dist_version = release.package.distribution_version.clone();
        let dist_version = if dist_version.is_empty() {
            "-".to_string()
        } else {
            dist_version
        };
        let support = if lts {
            pill("LTS".into())
        } else {
            let term = release.term.clone();
            div()
                .text(12.0)
                .text_color(rgb(theme::TEXT2))
                .child(if term.is_empty() { "-".to_string() } else { term })
        };
        let actions = match &state {
            Some(state) => self.progress(state, &id, cx),
            None => self.idle_actions(release, downloaded, installed, cx),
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
            // 单元格的 `.mono` / `.muted` 字号被 `.table td { font-size: 13px }` 覆盖
            .child(
                cell()
                    .w(px(widths[0]))
                    .id(("name", ix))
                    .title(id)
                    .child(mono(name)),
            )
            .child(
                cell()
                    .w(px(widths[1]))
                    .id(("vendor", ix))
                    .title(vendor_name.clone())
                    .child(ellipsis(vendor_name)),
            )
            .child(
                cell()
                    .w(px(widths[2]))
                    .text_color(rgb(theme::TEXT2))
                    .child(ellipsis(dist_version)),
            )
            .child(cell().w(px(widths[3])).child(mono(release.version.clone())))
            .child(cell().w(px(widths[4])).child(support))
            .child(
                cell()
                    .w(px(widths[5]))
                    .text_color(rgb(theme::TEXT2))
                    .child(format_size(release.package.size.unwrap_or(0))),
            )
            // 操作列内容右对齐：按钮贴住表格右边缘
            .child(
                cell()
                    .w(px(widths[6]))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_end()
                            .h(px(ACTION_HEIGHT))
                            .child(actions),
                    ),
            )
    }
}

impl Render for AvailableView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (loading, error, registry_error, maintained_only) = {
            let store = self.store.read(cx);
            (
                store.registry_loading || store.releases_loading,
                store.releases_error.clone(),
                store.registry_error.clone(),
                store.filters.maintained_only,
            )
        };
        let order = self.release_indices(cx);
        let count = order.len();
        let count_text = count.to_string();

        let banner = (!registry_error.is_empty()).then(|| {
            // 数据源报错横幅：浅红底、红字
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .bg(rgba(0xd9484812))
                .border_1()
                .border_color(rgba(0xd948484d))
                .rounded(px(theme::RADIUS))
                .pt(px(10.0))
                .pb(px(10.0))
                .pl(px(16.0))
                .pr(px(16.0))
                .mb(px(14.0))
                .text(12.0)
                .text_color(rgb(theme::DANGER))
                .child(div().flex_1().min_w_0().child(i18n::tf(
                    cx,
                    "available.loadFailed",
                    &[("msg", &registry_error)],
                )))
                .child(div().flex_none().child(
                    Button::new("registry-refresh", i18n::t(cx, "common.refresh"))
                        .small()
                        .padding(4.0, 12.0)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store.update(cx, |s, cx| {
                                s.load_registry_meta(cx).detach();
                            })
                        })),
                ))
        });

        let body = if loading {
            state_box()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::TEXT2))
                .child(spinner())
                .child(div().ml(px(8.0)).child(i18n::t(cx, "common.loading")))
                .into_any_element()
        } else if !error.is_empty() {
            state_box()
                .flex_col()
                .pt(px(30.0))
                .pb(px(30.0))
                .pl(px(40.0))
                .pr(px(40.0))
                .text_color(rgb(theme::DANGER))
                .child(i18n::tf(cx, "available.loadFailed", &[("msg", &error)]))
                .into_any_element()
        } else if count == 0 {
            state_box()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::TEXT2))
                .child(i18n::t(cx, "available.noData"))
                .into_any_element()
        } else {
            // 固定布局：列宽 = 表格宽度 × 占比；表格不窄于 1000
            let table_width = self
                .scroll
                .viewport_width_or(available_width(window))
                .max(MIN_TABLE_WIDTH);
            let widths: Vec<f32> = COLUMN_RATIOS
                .iter()
                .map(|ratio| table_width * ratio)
                .collect();
            let headings = [
                i18n::t(cx, "available.colName"),
                i18n::t(cx, "available.colVendor"),
                i18n::t(cx, "available.colDistVersion"),
                i18n::t(cx, "available.colVersion"),
                i18n::t(cx, "available.colType"),
                i18n::t(cx, "available.colSize"),
            ];
            let mut header = header_row();
            for (text, width) in headings.into_iter().zip(&widths) {
                header = header.child(th(text).w(px(*width)));
            }
            let header = header.child(th(i18n::t(cx, "available.colAction")).w(px(widths[6])));
            // 只渲染可视区附近的行：gpui 每个滚轮事件后都会重绘本视图，
            // 整表几百行重排会明显掉帧；用上下占位块保持滚动高度不变。
            let visible = self.scroll.visible_rows(
                count,
                ROW_HEIGHT,
                4,
                f32::from(window.viewport_size().height),
            );
            let packages = {
                let store = self.store.read(cx);
                std::sync::Arc::clone(&store.all_packages)
            };
            let rows: Vec<_> = order
                .iter()
                .enumerate()
                .skip(visible.start)
                .take(visible.end - visible.start)
                .map(|(row_ix, &pkg_ix)| {
                    self.row(row_ix, row_ix + 1 == count, &packages[pkg_ix], &widths, cx)
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.scroll.render(
                    "available",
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
                                .children(rows)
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
                page_head(16.0, 16.0)
                    .child(h2(17.0, i18n::t(cx, "nav.all")))
                    .child(muted(i18n::tf(cx, "available.count", &[("n", &count_text)])))
                    .child(spacer())
                    .child(
                        Button::new("refresh", i18n::t(cx, "available.refresh"))
                            .small()
                            .padding(4.0, 12.0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.update(cx, |s, cx| {
                                    s.load_releases(cx).detach();
                                })
                            })),
                    ),
            )
            .children(banner)
            // 筛选卡：`padding: 12px 16px; gap: 16px; flex-wrap: wrap`
            .child(
                card()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(16.0))
                    .pt(px(12.0))
                    .pb(px(12.0))
                    .pl(px(16.0))
                    .pr(px(16.0))
                    .mb(px(16.0))
                    .child(filter(i18n::t(cx, "available.vendor"), self.vendor.clone()))
                    .child(filter(i18n::t(cx, "available.featureVersion"), self.feature_version.clone()))
                    .child(filter(i18n::t(cx, "available.supportType"), self.support.clone()))
                    .child(filter(i18n::t(cx, "available.archive"), self.archive_type.clone()))
                    // `.checkbox`：原生复选框 + 文字，间距 6
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text(12.5)
                            .text_color(rgb(theme::TEXT2))
                            .child(
                                Checkbox::new("maintained-only", maintained_only).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        let on = !this.store.read(cx).filters.maintained_only;
                                        this.store.update(cx, |s, cx| s.set_maintained_only(on, cx));
                                    }),
                                ),
                            )
                            .child(i18n::t(cx, "available.maintainedOnly")),
                    ),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_ratios_fill_the_table() {
        let total: f32 = COLUMN_RATIOS.iter().sum();
        assert!((total - 1.0).abs() < 1e-6, "列宽占比之和应为 1：{total}");
        assert_eq!(COLUMN_RATIOS.len(), 7);
    }
}
