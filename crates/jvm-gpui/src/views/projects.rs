//! 项目关联页：对应前端 `views/ProjectsView.vue`。
//!
//! 列宽是浏览器的自动布局，规则见 [`auto_columns`]；这一页原版实测时没有数据，
//! 表格态的数值取自样式表（勾选列 36、操作列 150、行高 45）。

use std::collections::HashSet;
use std::path::Path;

use gpui::{
    div, prelude::*, px, rgb, App, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
};
use jvm_core::store::ProjectEntry;

use super::available_width;
use crate::backend::Level;
use crate::i18n;
use crate::store::{format_datetime, Store};
use crate::theme::{self, TextExt};
use crate::ui::{
    auto_columns, card, cell, header_row, h2, muted, page_head, spacer, sticky, th, Button, ButtonKind,
    Checkbox, Changed, ScrollArea, Select, TextInput, TitleExt, CELL_PAD, HEADER_H,
};

/// 行高：上下内边距 9 + 最高的控件（描边按钮 26）+ 1px 分隔线。
const ROW_HEIGHT: f32 = 45.0;
/// 操作列宽度（`th.w-actions { width: 150px }`）。
const ACTIONS_WIDTH: f32 = 150.0;
/// 容器放不下时操作列收到内容宽度（两个按钮 + 间距 + 内边距）。
const ACTIONS_MIN_WIDTH: f32 = 122.0;
/// 勾选列（`th.w-check { width: 36px }`）：装下内边距 12 + 复选框 13。
const CHECK_WIDTH: f32 = 37.0;

/// 筛选条件（原版 `filteredProjects`）：关键字匹配项目名或路径，绑定版本相等。
fn matches(project: &ProjectEntry, keyword: &str, filter: &str) -> bool {
    (filter.is_empty() || project.jdk == filter)
        && (keyword.is_empty()
            || project.name.to_lowercase().contains(keyword)
                || project.path.to_lowercase().contains(keyword))
}

/// 版本下拉的选项：值与显示文字都是 `vendor@version`。
fn id_options(ids: Vec<String>) -> Vec<(String, String)> {
    ids.into_iter().map(|id| (id.clone(), id)).collect()
}

/// 各列的最大内容宽度（自动布局的输入）：勾选 / 项目 / 绑定版本 / 路径 / 最近使用。
fn column_maxes(window: &Window, projects: &[ProjectEntry], headings: [&str; 4]) -> [f32; 5] {
    let raw = |text: &str, mono: bool, weight: FontWeight, size: f32| {
        f32::from(theme::text_width(window, text, mono, weight, size)) + CELL_PAD * 2.0
    };
    let mut maxes = [CHECK_WIDTH, 0.0, 0.0, 0.0, 0.0];
    for (col, heading) in headings.into_iter().enumerate() {
        maxes[col + 1] = raw(heading, false, FontWeight::MEDIUM, 12.0);
    }
    for project in projects {
        let values = [
            0.0,
            raw(&project.name, false, FontWeight::MEDIUM, 13.0),
            raw(&project.jdk, true, FontWeight::NORMAL, 12.0),
            // `.path { max-width: 320px }`
            raw(&project.path, true, FontWeight::NORMAL, 13.0).min(320.0),
            raw(
                &format_datetime(&project.last_used_at),
                false,
                FontWeight::NORMAL,
                13.0,
            ),
        ];
        for (col, value) in values.into_iter().enumerate() {
            maxes[col] = maxes[col].max(value);
        }
    }
    // `th.w-name { min-width: 120px }`
    maxes[1] = maxes[1].max(120.0);
    maxes
}

/// 空状态：虚线框、次要色、行高 1.8。
fn empty(text: impl Into<SharedString>) -> gpui::Div {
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
        .pl(px(30.0))
        .pr(px(30.0))
        .text(13.0)
        .line_height(px(23.4))
        .text_color(rgb(theme::TEXT2))
        .text_center()
        .child(text.into())
}

pub struct ProjectsView {
    store: Entity<Store>,
    /// 绑定行的路径输入框
    new_path: Entity<TextInput>,
    /// 绑定行的版本下拉（选项 = 已安装版本）
    new_id: Entity<Select>,
    /// 筛选：关键字 / 绑定版本
    keyword: Entity<TextInput>,
    filter_jdk: Entity<Select>,
    /// 勾选待批量解绑的项目路径
    selected: HashSet<String>,
    scroll: ScrollArea,
    _subscriptions: Vec<Subscription>,
}

impl ProjectsView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 进入页面时刷新项目列表
        store.update(cx, |s, cx| {
            s.refresh_projects(cx).detach();
        });
        let new_path = cx.new(|cx| {
            let mut input = TextInput::new(i18n::t(cx, "projects.pathPlaceholder"), cx);
            input.mono(true, cx);
            input
        });
        let new_id = cx.new(|cx| Select::new(Vec::new(), "", cx).width(180.0));
        let keyword = cx.new(|cx| TextInput::new(i18n::t(cx, "projects.searchPlaceholder"), cx));
        let filter_jdk = cx.new(|cx| Select::new(Vec::new(), "", cx).width(260.0));
        let subscriptions = vec![
            cx.observe_in(&store, window, |this, store, _, cx| {
                this.store_changed(&store, cx)
            }),
            // 语言切换后刷新输入框占位文案（文本内容本身与语言无关）
            cx.observe_global::<i18n::Locale>(|this, cx| {
                this.new_path.update(cx, |input, cx| {
                    input.placeholder(i18n::t(cx, "projects.pathPlaceholder"), cx)
                });
                this.keyword.update(cx, |input, cx| {
                    input.placeholder(i18n::t(cx, "projects.searchPlaceholder"), cx)
                });
                cx.notify();
            }),
            cx.subscribe_in(&keyword, window, |_, _, _: &Changed, _, cx| cx.notify()),
        ];
        let mut this = Self {
            store,
            new_path,
            new_id,
            keyword,
            filter_jdk,
            selected: HashSet::new(),
            scroll: ScrollArea::new(cx),
            _subscriptions: subscriptions,
        };
        this.store_changed(&this.store.clone(), cx);
        this
    }

    /// 版本下拉回到第一个已安装版本（绑定成功后，同前端把选中值置空再由 watch 归位）。
    fn reset_new_id(&mut self, cx: &mut Context<Self>) {
        let ids = self.store.read(cx).installed_ids.clone();
        let first = ids.first().cloned().unwrap_or_default();
        self.new_id.update(cx, |select, cx| select.sync(id_options(ids), first, cx));
    }

    /// 已安装版本 / 项目列表变化：版本下拉的当前值不在列表里（被卸载、列表清空）时归位到第一个；
    /// 筛选下拉的选项 = 「全部版本」+ 各项目绑定过的版本（去重排序），选中值保持。
    fn store_changed(&mut self, store: &Entity<Store>, cx: &mut Context<Self>) {
        let (ids, projects): (Vec<String>, Vec<ProjectEntry>) = {
            let store = store.read(cx);
            (store.installed_ids.clone(), store.projects.clone())
        };
        let current = self.new_id.read(cx).value();
        let selected = if current.is_empty() || !ids.contains(&current) {
            ids.first().cloned().unwrap_or_default()
        } else {
            current
        };
        self.new_id.update(cx, |select, cx| select.sync(id_options(ids), selected, cx));

        let mut jdks: Vec<String> = projects.iter().map(|p| p.jdk.clone()).collect();
        jdks.sort();
        jdks.dedup();
        let mut options = vec![(String::new(), i18n::t(cx, "projects.allJdks").to_string())];
        options.extend(id_options(jdks));
        let current = self.filter_jdk.read(cx).value();
        self.filter_jdk.update(cx, |select, cx| select.sync(options, current, cx));
        cx.notify();
    }

    /// 当前筛选下的项目。
    fn filtered(&self, cx: &App, projects: &[ProjectEntry]) -> Vec<ProjectEntry> {
        let keyword = self.keyword.read(cx).text().trim().to_lowercase();
        let filter = self.filter_jdk.read(cx).value();
        projects
            .iter()
            .filter(|p| matches(p, &keyword, &filter))
            .cloned()
            .collect()
    }

    /// 「选择项目」：系统目录选择框，选中的路径写进输入框（统一成正斜杠）。
    fn pick(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.store.update(cx, |s, cx| s.pick_folder(cx));
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = task.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let text = path.replace('\\', "/");
                this.new_path.update(cx, |input, cx| input.set_text(text, window, cx));
            })
            .ok();
        })
        .detach();
    }

    /// 「绑定」：空路径或空版本时写一条警告日志；成功后清空路径、版本回到第一个。
    fn bind(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.new_path.read(cx).text().to_string();
        let id = self.new_id.read(cx).value();
        if path.is_empty() || id.is_empty() {
            self.store.update(cx, |s, cx| s.log(cx, Level::Warn, i18n::t(cx, "projects.needPath")));
            return;
        }
        let store = self.store.clone();
        let task = self.store.update(cx, |s, cx| s.bind_project(path, id, cx));
        cx.spawn_in(window, async move |this, cx| {
            let bound = match task.await {
                Ok(_) => true,
                Err(e) => {
                    store.update(cx, |s, cx| s.log(cx, Level::Error, format!("绑定失败: {e}")));
                    false
                }
            };
            if !bound {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                this.new_path.update(cx, |input, cx| input.set_text("", window, cx));
                this.reset_new_id(cx);
            })
            .ok();
        })
        .detach();
    }

    /// 表头的全选框：当前筛选下的项目都已选中 → 清空，否则全部选中。
    fn toggle_all(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let projects = self.store.read(cx).projects.clone();
        let filtered = self.filtered(cx, &projects);
        let all = !filtered.is_empty() && filtered.iter().all(|p| self.selected.contains(&p.path));
        if all {
            self.selected.clear();
        } else {
            self.selected.extend(filtered.into_iter().map(|p| p.path));
        }
        cx.notify();
    }

    /// 「解绑选中」：确认并解绑完成后清空勾选。
    fn unbind_selected(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.selected.iter().cloned().collect();
        if paths.is_empty() {
            return;
        }
        let task = self.store.update(cx, |s, cx| s.request_unbind_selected(paths, cx));
        cx.spawn(async move |this, cx| {
            if task.await {
                this.update(cx, |this, cx| {
                    this.selected.clear();
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        ix: usize,
        last: bool,
        project: &ProjectEntry,
        widths: &[f32],
        actions_width: f32,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let open_button = Button::new("open", i18n::t(cx, "projects.open")).small().on_click({
            let dir = project.path.clone();
            move |_, _, cx| cx.open_with_system(Path::new(&dir))
        });
        let unbind_button = {
            let store = self.store.clone();
            let dir = project.path.clone();
            Button::new("unbind", i18n::t(cx, "projects.unbind"))
                .kind(ButtonKind::Danger)
                .small()
                .on_click(move |_, _, cx| store.update(cx, |s, cx| s.request_unbind(dir.clone(), cx)))
        };
        let path = project.path.clone();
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
                    .justify_center()
                    .child(
                        Checkbox::new(("check", ix), checked).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                if !this.selected.remove(&path) {
                                    this.selected.insert(path.clone());
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                cell()
                    .w(px(widths[1]))
                    .child(div().text(13.0).font_weight(FontWeight::MEDIUM).child(project.name.clone())),
            )
            .child(
                cell()
                    .w(px(widths[2]))
                    .child(div().mono(12.0).child(project.jdk.clone())),
            )
            .child(
                cell()
                    .id(("path", ix))
                    .w(px(widths[3]))
                    .title(project.path.clone())
                    .child(
                        div()
                            .mono(13.0)
                            .text_color(rgb(theme::TEXT2))
                            .truncate()
                            .child(project.path.clone()),
                    ),
            )
            // `td.muted` 的 12px 被 `.table td { font-size: 13px }` 覆盖
            .child(
                cell()
                    .w(px(widths[4]))
                    .child(
                        div()
                            .text(13.0)
                            .text_color(rgb(theme::TEXT2))
                            .whitespace_nowrap()
                            .child(format_datetime(&project.last_used_at)),
                    ),
            )
            .child(
                cell()
                    .w(px(actions_width))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(open_button)
                            .child(unbind_button),
                    ),
            )
    }
}

impl Render for ProjectsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let projects = self.store.read(cx).projects.clone();
        let filtered = self.filtered(cx, &projects);
        let count = filtered.len();
        let all_selected = count > 0 && filtered.iter().all(|p| self.selected.contains(&p.path));

        let name = i18n::t(cx, "projects.colName").to_string();
        let jdk = i18n::t(cx, "projects.colJdk").to_string();
        let path = i18n::t(cx, "projects.colPath").to_string();
        let last_used = i18n::t(cx, "projects.colLastUsed").to_string();
        let maxes = column_maxes(
            window,
            &filtered,
            [&name, &jdk, &path, &last_used],
        );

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
            i18n::t(cx, "projects.colName"),
            i18n::t(cx, "projects.colJdk"),
            i18n::t(cx, "projects.colPath"),
            i18n::t(cx, "projects.colLastUsed"),
        ];
        let mut header = header_row().child(
            th("")
                .id("check-all-title")
                .w(px(widths[0]))
                .justify_center()
                .title(i18n::t(cx, "projects.unbindSelected"))
                .child(
                    Checkbox::new("check-all", all_selected)
                        .on_click(cx.listener(Self::toggle_all)),
                ),
        );
        for (text, width) in heading_cells.into_iter().zip(&widths[1..]) {
            header = header.child(th(text).w(px(*width)));
        }
        let header = header.child(th(i18n::t(cx, "projects.colAction")).w(px(actions_width)));

        let body = if projects.is_empty() {
            empty(i18n::t(cx, "projects.empty")).into_any_element()
        } else {
            let table = if filtered.is_empty() {
                empty(i18n::t(cx, "projects.noMatch")).into_any_element()
            } else {
                // 只渲染可视区附近的行：gpui 每个滚轮事件后都会重绘本视图，
                // 整表重排会掉帧；用上下占位块保持滚动高度不变。
                let visible = self.scroll.visible_rows(
                    count,
                    ROW_HEIGHT,
                    4,
                    f32::from(window.viewport_size().height),
                );
                let rows: Vec<_> = filtered
                    .iter()
                    .enumerate()
                    .skip(visible.start)
                    .take(visible.end - visible.start)
                    .map(|(ix, project)| {
                        self.row(
                            ix,
                            ix + 1 == count,
                            project,
                            &widths,
                            actions_width,
                            self.selected.contains(&project.path),
                            cx,
                        )
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(self.scroll.render(
                        "projects",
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
                                    .child(
                                        div().h(px((count - visible.end) as f32 * ROW_HEIGHT)),
                                    ),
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
            let selected_count = self.selected.len();
            let count_text = count.to_string();
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                // 筛选栏：`padding: 10px 16px; gap: 10px; flex-wrap: wrap`
                .child(
                    card()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.0))
                        .pt(px(10.0))
                        .pb(px(10.0))
                        .pl(px(16.0))
                        .pr(px(16.0))
                        .mb(px(14.0))
                        .child(div().w(px(240.0)).child(self.keyword.clone()))
                        .child(self.filter_jdk.clone())
                        .child(muted(i18n::tf(cx, "projects.count", &[("n", &count_text)])))
                        .child(spacer())
                        .when(selected_count > 0, |el| {
                            el.child(
                                Button::new(
                                    "unbind-selected",
                                    format!(
                                        "{} ({})",
                                        i18n::t(cx, "projects.unbindSelected"),
                                        selected_count
                                    ),
                                )
                                .kind(ButtonKind::Danger)
                                .small()
                                .on_click(cx.listener(Self::unbind_selected)),
                            )
                        }),
                )
                .child(table)
                .into_any_element()
        };

        let total = projects.len().to_string();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                page_head(12.0, 14.0)
                    .child(h2(16.0, i18n::t(cx, "projects.title")))
                    .child(muted(i18n::tf(cx, "projects.count", &[("n", &total)])))
                    .child(spacer())
                    .child(
                        Button::new("refresh", i18n::t(cx, "common.refresh")).small().on_click(
                            cx.listener(|this, _, _, cx| {
                                this.store.update(cx, |s, cx| {
                                    s.refresh_projects(cx).detach();
                                })
                            }),
                        ),
                    ),
            )
            // 绑定卡片：`padding: 16px; gap: 8px`
            .child(
                card()
                    .p(px(16.0))
                    .mb(px(14.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Button::new("pick", i18n::t(cx, "projects.pick"))
                                    .small()
                                    // 与右侧输入框等高：行高 + 上下内边距 6×2 + 边框 1×2
                                    .height(f32::from(window.line_height()) + 14.0)
                                    .on_click(cx.listener(Self::pick)),
                            )
                            // `.grow { flex: 1; min-width: 200px }`
                            .child(div().flex_1().min_w(px(200.0)).child(self.new_path.clone()))
                            .child(self.new_id.clone())
                            .child(
                                Button::new("bind", i18n::t(cx, "projects.bind"))
                                    .kind(ButtonKind::Primary)
                                    .small()
                                    .on_click(cx.listener(Self::bind)),
                            ),
                    ),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtering_matches_name_or_path_and_bound_version() {
        let project = |name: &str, jdk: &str| ProjectEntry {
            path: format!("E:/work/{name}"),
            name: name.into(),
            jdk: jdk.into(),
            added_at: String::new(),
            last_used_at: String::new(),
        };
        assert!(matches(&project("Api", "a@21"), "", ""));
        assert!(matches(&project("Api", "a@21"), "api", ""));
        assert!(matches(&project("Api", "a@21"), "e:/work", ""));
        assert!(!matches(&project("Api", "a@21"), "web", ""));
        assert!(!matches(&project("Api", "a@21"), "", "b@17"));
        assert!(!matches(&project("Api", "a@21"), "b", "a@21"));
    }
}
