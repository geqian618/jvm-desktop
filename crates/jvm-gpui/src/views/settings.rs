//! 设置页：对应前端 `views/SettingsView.vue`。
//!
//! 设置直接绑定界面状态：改动即时写入内存，落盘由 [`Store::update_config`] 防抖完成。

use std::time::Duration;

use gpui::{
    div, prelude::*, px, rgb, rgba, App, ClickEvent, Context, CursorStyle, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, Window,
};
use jvm_core::health::HealthIssue;
use jvm_core::store::{builtin_presets, RegistryPreset, Settings};

use crate::backend::{Backend, Level, PathDefaults};
use crate::i18n;
use crate::store::{is_newer, DialogKind, DialogOptions, Store, FOOJAY_URL};
use crate::theme::{self, TextExt};
use crate::ui::{
    ellipsis, h2, muted, page_head, spacer, Button, ButtonKind, Changed, ScrollArea, Select, Switch,
    TextInput, TitleExt,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 两个目录设置项：JDK 安装目录 / 下载路径。
#[derive(Clone, Copy)]
enum Dir {
    Install,
    Download,
}

impl Dir {
    const ALL: [Dir; 2] = [Dir::Install, Dir::Download];

    fn title(self) -> &'static str {
        match self {
            Dir::Install => "settings.installDir",
            Dir::Download => "settings.downloadDir",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Dir::Install => "settings.installDirHint",
            Dir::Download => "settings.downloadDirHint",
        }
    }

    fn get(self, config: &Settings) -> &str {
        match self {
            Dir::Install => &config.install_dir,
            Dir::Download => &config.download_dir,
        }
    }

    fn set(self, config: &mut Settings, value: String) {
        match self {
            Dir::Install => config.install_dir = value,
            Dir::Download => config.download_dir = value,
        }
    }

    /// 设置留空时后端实际生效的默认目录。
    fn default(self, defaults: &PathDefaults) -> &str {
        match self {
            Dir::Install => &defaults.install_dir,
            Dir::Download => &defaults.download_dir,
        }
    }
}

/// 检查更新的结果。
enum Update {
    Idle,
    Latest,
    Available(String, String),
    Failed,
}

impl Update {
    fn hint(&self, cx: &App) -> gpui::SharedString {
        match self {
            Update::Latest => i18n::t(cx, "settings.updateLatest"),
            Update::Available(tag, _) => i18n::tf(cx, "settings.updateAvailable", &[("v", tag)]),
            Update::Failed => i18n::t(cx, "settings.updateFailed"),
            Update::Idle => i18n::t(cx, "settings.checkUpdateHint"),
        }
    }
}

/// 数据源编辑器：新建，或编辑列表里的第几项。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Editor {
    New,
    At(usize),
}

fn language_options() -> Vec<(String, String)> {
    vec![
        ("zh-CN".to_string(), "中文".to_string()),
        ("en-US".to_string(), "English".to_string()),
    ]
}

/// 保存数据源编辑器（原版 `saveSourceEditor`）：`index` 为 `None` 时是新建。
/// 出错时返回提示文案的键；新建成功时返回写进日志的名称。
fn save_source(
    presets: &mut Vec<RegistryPreset>,
    registry: &mut String,
    index: Option<usize>,
    name: &str,
    url: &str,
) -> Result<Option<String>, &'static str> {
    let mut name = name.trim().to_string();
    let mut url = url.trim().trim_end_matches('/').to_string();
    if let Some(index) = index.filter(|_| name.is_empty() || url.is_empty()) {
        // 内置预设留空 → 按当前名称或地址认出出厂定义并回退；
        // 自定义预设与身份不明的内置预设仍提示必填
        fn strip(s: &str) -> &str {
            s.trim_end_matches('/')
        }
        if let Some(factory) = presets
            .get(index)
            .filter(|current| current.built_in)
            .and_then(|current| {
                builtin_presets().into_iter().find(|factory| {
                    factory.name.trim().to_lowercase()
                        == current.name.trim().to_lowercase()
                        || strip(&factory.url) == strip(&current.url)
                })
            })
        {
            if name.is_empty() {
                name = factory.name;
            }
            if url.is_empty() {
                url = factory.url;
            }
        }
    }
    if name.is_empty() || url.is_empty() {
        return Err("settings.sourceNeeded");
    }
    let lower = url.to_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err("settings.sourceUrlInvalid");
    }
    if presets
        .iter()
        .enumerate()
        .any(|(ix, preset)| Some(ix) != index && preset.url == url)
    {
        return Err("settings.sourceExists");
    }
    match index {
        None => {
            // 与 CLI `jvm config registry` 语义一致：默认只入列不启用
            presets.push(RegistryPreset {
                name: name.clone(),
                url,
                built_in: false,
            });
            Ok(Some(name))
        }
        Some(ix) => {
            let Some(preset) = presets.get_mut(ix) else {
                return Ok(None);
            };
            // 改的是当前使用的源：当前地址跟着改
            let selected = *registry == preset.url;
            preset.name = name;
            preset.url = url;
            if selected {
                registry.clone_from(&preset.url);
            }
            Ok(None)
        }
    }
}

/// 设置页的输入框：可选等宽、只读。
fn new_input(
    placeholder: &str,
    mono: bool,
    readonly: bool,
    cx: &mut Context<TextInput>,
) -> TextInput {
    let mut input = TextInput::new(placeholder.to_string(), cx);
    input.mono(mono, cx);
    input.readonly(readonly, cx);
    input
}

/// `.card`：圆角 10、内边距 6/28/10。
fn settings_card() -> gpui::Div {
    div()
        .bg(rgb(theme::BG))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .rounded(px(10.0))
        .pt(px(6.0))
        .pr(px(28.0))
        .pb(px(10.0))
        .pl(px(28.0))
}

/// 卡片标题 `h3`：15px / 700，内边距 18/0/4。
fn h3(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text(15.0)
        .font_weight(FontWeight::BOLD)
        .pt(px(18.0))
        .pb(px(4.0))
        .child(text.into())
}

/// 设置行：左侧标题 + 描述，右侧控件；行间浅分隔线（最后一行没有）。
fn row(
    title: impl Into<gpui::SharedString>,
    desc: Option<gpui::SharedString>,
    control: impl IntoElement,
    last: bool,
) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(40.0))
        .gap_y(px(16.0))
        .pt(px(20.0))
        .pb(px(20.0))
        .when(!last, |el| {
            el.border_b_1().border_color(rgb(theme::BORDER))
        })
        .child(
            div()
                .flex_1()
                .min_w(px(260.0))
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text(13.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.into()),
                )
                .children(desc.map(|desc| {
                    div()
                        .text(12.0)
                        .line_height(px(20.4))
                        .text_color(rgb(theme::TEXT2))
                        .child(desc)
                })),
        )
        .child(div().flex_none().flex().flex_col().items_end().child(control))
}

/// 编辑面板的一行：右对齐的字段名 + 输入框。
fn field(label: gpui::SharedString, input: Entity<TextInput>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_none()
                .min_w(px(60.0))
                .text(12.5)
                .text_color(rgb(theme::TEXT2))
                .text_right()
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(input))
}

/// `.source-radio`：13px 圆点，选中 = 深色实底 + 内侧 3px 白环。
fn radio(id: gpui::ElementId, on: bool, title: gpui::SharedString) -> gpui::Stateful<gpui::Div> {
    let ring = div()
        .flex_none()
        .size(px(10.0))
        .rounded_full()
        .bg(rgb(theme::BG))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |el| {
            el.child(div().size(px(4.0)).rounded_full().bg(rgb(theme::BTN)))
        });
    div()
        .id(id)
        .flex_none()
        .size(px(13.0))
        .p(px(1.5))
        .rounded_full()
        .bg(rgb(theme::BG))
        .cursor(CursorStyle::PointingHand)
        .title(title)
        .child(
            div()
                .flex_none()
                .size(px(13.0))
                .p(px(1.5))
                .rounded_full()
                .bg(rgb(if on { theme::BTN } else { theme::THUMB }))
                .hover(|s| s.bg(rgb(theme::BTN)))
                .child(ring),
        )
}

/// `.pill-in-use`：「使用中」小标签。
fn pill(cx: &App) -> gpui::Div {
    div()
        .flex_none()
        .pt(px(3.0))
        .pb(px(3.0))
        .pl(px(8.0))
        .pr(px(8.0))
        .rounded_full()
        .text(10.0)
        .line_height(px(10.0))
        .text_color(rgb(theme::OK))
        .border_1()
        .border_color(rgba(0x1d9a6c59))
        .bg(rgba(0x1d9a6c14))
        .child(i18n::t(cx, "settings.inUse"))
}

pub struct SettingsView {
    store: Entity<Store>,
    /// 设置留空时后端实际生效的默认目录（占位展示 + 「默认」按钮的来源，不写回配置）
    defaults: Option<PathDefaults>,
    health: Vec<HealthIssue>,
    repairing: bool,
    update: Update,
    checking: bool,
    editor: Option<Editor>,
    source_error: gpui::SharedString,
    language: Entity<Select>,
    install_dir: Entity<TextInput>,
    download_dir: Entity<TextInput>,
    proxy: Entity<TextInput>,
    source_name: Entity<TextInput>,
    source_url: Entity<TextInput>,
    /// 「更改已自动保存」提示：最近一次看到的落盘时间、提示是否在显示
    seen_saved_at: u64,
    auto_saved: bool,
    scroll: ScrollArea,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // CLI 与 GUI 共写 setting.json：进入设置页先重读一次磁盘
        store.update(cx, |s, cx| s.reload_config(cx));
        let language = cx.new(|cx| {
            Select::new(language_options(), "", cx).width(160.0).on_change({
                let store = store.clone();
                move |value, _, cx| {
                    store.update(cx, |s, cx| s.update_config(cx, |cfg| cfg.language = value))
                }
            })
        });
        let install_dir = cx.new(|cx| new_input("", true, true, cx));
        let download_dir = cx.new(|cx| new_input("", true, true, cx));
        let proxy = cx.new(|cx| new_input("http://127.0.0.1:7890", true, false, cx));
        let source_name = cx.new(|cx| {
            new_input(&i18n::t(cx, "settings.sourceNamePh"), false, false, cx)
        });
        let source_url = cx.new(|cx| {
            new_input(&i18n::t(cx, "settings.sourceUrlPh"), true, false, cx)
        });
        let subscriptions = vec![
            cx.observe_in(&store, window, |this, store, window, cx| {
                this.store_changed(&store, window, cx)
            }),
            // 语言切换后刷新数据源编辑器的占位文案
            cx.observe_global::<i18n::Locale>(|this, cx| {
                this.source_name.update(cx, |input, cx| {
                    input.placeholder(i18n::t(cx, "settings.sourceNamePh"), cx)
                });
                this.source_url.update(cx, |input, cx| {
                    input.placeholder(i18n::t(cx, "settings.sourceUrlPh"), cx)
                });
                cx.notify();
            }),
            cx.subscribe_in(&proxy, window, |this, _, _: &Changed, _, cx| {
                let text = this.proxy.read(cx).text().to_string();
                this.store.update(cx, |s, cx| s.update_config(cx, |cfg| cfg.proxy = text));
            }),
        ];
        // 历史保存时间不算本次进入页面的新提示
        let seen_saved_at = store.read(cx).config_saved_at;
        let mut this = Self {
            store,
            defaults: None,
            health: Vec::new(),
            repairing: false,
            update: Update::Idle,
            checking: false,
            editor: None,
            source_error: "".into(),
            language,
            install_dir,
            download_dir,
            proxy,
            source_name,
            source_url,
            seen_saved_at,
            auto_saved: false,
            scroll: ScrollArea::new(cx),
            _subscriptions: subscriptions,
        };
        this.defaults = Some(Backend::default_paths());
        this.store_changed(&this.store.clone(), window, cx);
        this.run_health_check(cx);
        this
    }

    /// 输入框 / 下拉跟随界面状态；落盘后弹「更改已自动保存」2 秒。
    fn store_changed(
        &mut self,
        store: &Entity<Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config = store.read(cx).config.clone();
        let (install, download, proxy, language) = config.as_ref().map_or_else(
            || (String::new(), String::new(), String::new(), String::new()),
            |config| {
                (
                    config.install_dir.clone(),
                    config.download_dir.clone(),
                    config.proxy.clone(),
                    config.language.clone(),
                )
            },
        );
        self.install_dir.update(cx, |input, cx| input.sync_text(install, window, cx));
        self.download_dir.update(cx, |input, cx| input.sync_text(download, window, cx));
        self.proxy.update(cx, |input, cx| input.sync_text(proxy, window, cx));
        self.language.update(cx, |select, cx| {
            if select.value() != language {
                select.sync(language_options(), language, cx);
            }
        });
        if let Some(defaults) = &self.defaults {
            let (install, download) = (
                Dir::Install.default(defaults).to_string(),
                Dir::Download.default(defaults).to_string(),
            );
            self.install_dir.update(cx, |input, cx| input.placeholder(install, cx));
            self.download_dir.update(cx, |input, cx| input.placeholder(download, cx));
        }

        let saved_at = store.read(cx).config_saved_at;
        if saved_at != 0 && saved_at != self.seen_saved_at {
            self.seen_saved_at = saved_at;
            self.auto_saved = true;
            // 落盘时间再变就由新的计时器接管
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(2))
                    .await;
                this.update(cx, |this, cx| {
                    if this.seen_saved_at == saved_at {
                        this.auto_saved = false;
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    // ---------- 数据目录体检 ----------

    fn run_health_check(&mut self, cx: &mut Context<Self>) {
        let backend = self.store.read(cx).backend().clone();
        cx.spawn(async move |this, cx| {
            // 检测失败不打扰用户
            let issues = backend.health_check().await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.health = issues;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 一键修复后：重新体检；修复可能清空了失效的目录覆盖，重拉设置同步输入框；
    /// current / 环境变量重建后本地列表与 JAVA_HOME 展示也要刷新。
    fn run_health_repair(&mut self, cx: &mut Context<Self>) {
        self.repairing = true;
        let backend = self.store.read(cx).backend().clone();
        cx.spawn(async move |this, cx| {
            let result = backend.health_repair().await;
            let repaired = result.is_ok();
            this.update(cx, |this, cx| {
                this.repairing = false;
                match result {
                    Ok(_) => this.store.update(cx, |s, cx| {
                        s.reload_config(cx);
                        s.refresh_local(cx).detach();
                    }),
                    Err(e) => this.store.update(cx, |s, cx| {
                        s.alert(
                            DialogOptions::new(i18n::t(cx, "settings.healthFixFailTitle"), e),
                            cx,
                        );
                    }),
                }
                cx.notify();
            })
            .ok();
            if repaired {
                this.update(cx, |this, cx| this.run_health_check(cx)).ok();
            }
        })
        .detach();
    }

    // ---------- 目录 ----------

    fn apply_default(&mut self, dir: Dir, _: &mut Window, cx: &mut Context<Self>) {
        let Some(defaults) = &self.defaults else {
            return;
        };
        let target = dir.default(defaults).to_string();
        self.change_path(dir, target, cx);
    }

    fn browse(&mut self, dir: Dir, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.store.update(cx, |s, cx| s.pick_folder(cx));
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = task.await else {
                return;
            };
            this.update_in(cx, |this, _, cx| this.change_path(dir, path, cx))
                .ok();
        })
        .detach();
    }

    /// 路径输入框只读，变更只经「浏览…」或「默认」到达这里。不做自动迁移——
    /// 万一选错目录会把整个目录的数据一起搬过去；改为提醒用户手动拷贝。
    fn change_path(&mut self, dir: Dir, raw_target: String, cx: &mut Context<Self>) {
        let target = raw_target.trim().to_string();
        let from = self
            .store
            .read(cx)
            .config
            .as_ref()
            .map_or(String::new(), |config| dir.get(config).trim().to_string());
        if target.is_empty() || target == from {
            return;
        }
        self.store.update(cx, |s, cx| {
            s.update_config(cx, |config| dir.set(config, target.clone()));
            if !from.is_empty() {
                s.alert(
                    DialogOptions::new(
                        i18n::t(cx, "settings.pathChangedTitle"),
                        i18n::tf(
                            cx,
                            "settings.pathChangedHint",
                            &[("from", &from), ("to", &target)],
                        ),
                    ),
                    cx,
                );
                s.log(
                    cx,
                    Level::Info,
                    i18n::tf(cx, "settings.pathChangedLog", &[("to", &target)]),
                );
            }
        });
    }

    // ---------- 检查更新 ----------

    fn check_update(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.update = Update::Idle;
        let backend = self.store.read(cx).backend().clone();
        let config = self.store.read(cx).config.clone().unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let result = backend.latest_release(&config).await;
            this.update(cx, |this, cx| {
                this.checking = false;
                this.update = match result {
                    Ok((tag, url)) if !tag.is_empty() && is_newer(&tag, VERSION) => {
                        Update::Available(tag, url)
                    }
                    Ok(_) => Update::Latest,
                    Err(_) => Update::Failed,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------- 自定义数据源 ----------

    /// 打开编辑器并把输入框填成给定内容。
    fn open_editor(
        &mut self,
        editor: Editor,
        name: impl Into<gpui::SharedString>,
        url: impl Into<gpui::SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor = Some(editor);
        self.source_error = "".into();
        self.source_name.update(cx, |input, cx| input.set_text(name, window, cx));
        self.source_url.update(cx, |input, cx| input.set_text(url, window, cx));
        cx.notify();
    }

    /// 点击数据源条目：展开编辑配置，再次点击收起。
    fn toggle_source(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor == Some(Editor::At(ix)) {
            self.editor = None;
            self.source_error = "".into();
            cx.notify();
            return;
        }
        let Some(preset) = self
            .store
            .read(cx)
            .config
            .as_ref()
            .and_then(|config| config.registry_presets.get(ix))
            .cloned()
        else {
            return;
        };
        self.open_editor(Editor::At(ix), preset.name, preset.url, window, cx);
    }

    fn cancel_editor(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.source_error = "".into();
        cx.notify();
    }

    /// 先在设置副本上校验，通过后只把数据源相关的两个字段写回。
    fn save_source(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor else {
            return;
        };
        let Some(config) = self.store.read(cx).config.clone() else {
            return;
        };
        let index = match editor {
            Editor::New => None,
            Editor::At(ix) => Some(ix),
        };
        let name = self.source_name.read(cx).text().to_string();
        let url = self.source_url.read(cx).text().to_string();
        let mut next = config.clone();
        let result = save_source(
            &mut next.registry_presets,
            &mut next.registry,
            index,
            &name,
            &url,
        );
        let added = match result {
            Err(key) => {
                self.source_error = i18n::t(cx, key);
                cx.notify();
                return;
            }
            Ok(added) => added,
        };
        let is_new = added.is_some();
        self.source_error = "".into();
        self.store.update(cx, |s, cx| {
            s.update_config(cx, |config| {
                config.registry_presets.clone_from(&next.registry_presets);
                config.registry.clone_from(&next.registry);
            });
            if let Some(name) = added {
                s.log(
                    cx,
                    Level::Info,
                    i18n::tf(cx, "settings.sourceAddedLog", &[("name", &name)]),
                );
            }
            // 不收起编辑器，由轻提示告知结果；自动落盘由 store 的防抖完成
            s.show_toast(i18n::t(cx, "settings.saved"), cx);
        });
        if is_new {
            // 编辑器保持展开并绑定到新建条目：再次保存不会触发地址重复校验
            self.editor = Some(Editor::At(next.registry_presets.len() - 1));
        }
        cx.notify();
    }

    fn remove_source(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        let opts = DialogOptions::new(
            i18n::t(cx, "settings.removeSource"),
            i18n::t(cx, "settings.confirmRemoveSource"),
        )
        .kind(DialogKind::Warning)
        .danger()
        .confirm_text(i18n::t(cx, "settings.removeSource"));
        let answer = self.store.update(cx, |s, cx| s.confirm(opts, cx));
        cx.spawn(async move |this, cx| {
            if !answer.await.unwrap_or(false) {
                return;
            }
            this.update(cx, |this, cx| {
                this.store.update(cx, |s, cx| {
                    s.update_config(cx, |config| {
                        // 删的是当前使用的源：回落到官方源
                        if let Some(preset) = config.registry_presets.get(ix).cloned() {
                            config.registry_presets.remove(ix);
                            if config.registry == preset.url {
                                config.registry = FOOJAY_URL.to_string();
                            }
                        }
                    });
                });
                if this.editor == Some(Editor::At(ix)) {
                    this.editor = None;
                    this.source_error = "".into();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------- 各区块 ----------

    fn dir_control(&self, dir: Dir, cx: &mut Context<Self>) -> gpui::Div {
        let input = match dir {
            Dir::Install => self.install_dir.clone(),
            Dir::Download => self.download_dir.clone(),
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().w(px(400.0)).child(input))
            .child(
                Button::new(
                    ("dir-default", dir as usize),
                    i18n::t(cx, "settings.useDefault"),
                )
                .small()
                .disabled(self.defaults.is_none())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.apply_default(dir, window, cx)
                })),
            )
            .child(
                Button::new(("dir-browse", dir as usize), i18n::t(cx, "settings.browse"))
                    .small()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.browse(dir, window, cx)
                    })),
            )
    }

    fn general_card(&self, config: &Settings, cx: &mut Context<Self>) -> gpui::Div {
        settings_card()
            .child(h3(i18n::t(cx, "settings.general")))
            .child(row(
                i18n::t(cx, "settings.language"),
                Some(i18n::t(cx, "settings.languageHint")),
                self.language.clone(),
                false,
            ))
            .children(Dir::ALL.into_iter().map(|dir| {
                row(
                    i18n::t(cx, dir.title()),
                    Some(i18n::t(cx, dir.hint())),
                    self.dir_control(dir, cx),
                    false,
                )
            }))
            .child(row(
                i18n::t(cx, "settings.autoClean"),
                Some(i18n::t(cx, "settings.autoCleanHint")),
                Switch::new("auto-clean", config.auto_clean_download).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.store.update(cx, |s, cx| {
                            s.update_config(cx, |cfg| {
                                cfg.auto_clean_download = !cfg.auto_clean_download
                            })
                        })
                    },
                )),
                false,
            ))
            .child(row(
                i18n::t(cx, "settings.unbindDelete"),
                Some(i18n::t(cx, "settings.unbindDeleteHint")),
                Switch::new("unbind-delete", config.unbind_deletes_jvmrc).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |s, cx| {
                            s.update_config(cx, |cfg| {
                                cfg.unbind_deletes_jvmrc = !cfg.unbind_deletes_jvmrc
                            })
                        })
                    }),
                ),
                false,
            ))
            .child(row(
                i18n::t(cx, "settings.registry"),
                Some(i18n::t(cx, "settings.registryHint")),
                self.source_list(config, cx),
                false,
            ))
            .child(row(
                i18n::t(cx, "settings.proxy"),
                Some(i18n::t(cx, "settings.proxyHint")),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().w(px(400.0)).child(self.proxy.clone()))
                    .child(
                        Button::new("proxy-default", i18n::t(cx, "settings.useDefault"))
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.update(cx, |s, cx| {
                                    s.update_config(cx, |cfg| cfg.proxy.clear())
                                })
                            })),
                    ),
                true,
            ))
    }

    /// 数据源列表：点条目展开配置，左侧圆点选择使用哪个源。
    fn source_list(&self, config: &Settings, cx: &mut Context<Self>) -> gpui::Div {
        let mut list = div()
            .flex()
            .flex_col()
            .w(px(400.0))
            .bg(rgb(theme::BG))
            .border_1()
            .border_color(rgb(theme::BORDER_STRONG))
            .rounded(px(8.0))
            .overflow_hidden();
        let count = config.registry_presets.len();
        for (ix, preset) in config.registry_presets.iter().enumerate() {
            list = list.child(self.source_item(ix, preset, &config.registry, ix > 0, cx));
        }
        if self.editor == Some(Editor::New) {
            list = list.child(self.source_editor(None, count > 0, cx));
        }
        list.child(
            div()
                .id("source-add")
                .w_full()
                .pt(px(8.0))
                .pb(px(8.0))
                .text(12.0)
                .text_color(rgb(theme::TEXT2))
                .text_center()
                .cursor(CursorStyle::PointingHand)
                .hover(|s| s.bg(rgb(theme::BG2)).text_color(rgb(theme::TEXT)))
                // `.source-list > * + *` 之间的分隔线
                .when(count > 0, |el| {
                    el.border_t_1().border_color(rgb(theme::BORDER))
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_editor(Editor::New, "", "", window, cx)
                }))
                .child(format!("+ {}", i18n::t(cx, "settings.addSource"))),
        )
    }

    /// 一个数据源条目：圆点、名称、「使用中」、地址、展开箭头；展开时下面跟编辑面板。
    fn source_item(
        &self,
        ix: usize,
        preset: &RegistryPreset,
        registry: &str,
        bordered: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let active = registry == preset.url;
        let open = self.editor == Some(Editor::At(ix));
        let use_url = preset.url.clone();
        let store = self.store.clone();
        div()
            .flex()
            .flex_col()
            .when(bordered, |el| {
                el.border_t_1().border_color(rgb(theme::BORDER))
            })
            .child(
                div()
                    .id(("source-head", ix))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .pt(px(9.0))
                    .pb(px(9.0))
                    .pl(px(12.0))
                    .pr(px(12.0))
                    .text(12.5)
                    .text_color(rgb(theme::TEXT))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|s| s.bg(rgb(theme::BG2)))
                    .when(active, |el| el.bg(rgb(theme::BG2)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.toggle_source(ix, window, cx)
                    }))
                    .child(
                        radio(("source-radio", ix).into(), active, i18n::t(cx, "settings.useSource"))
                            .on_click(move |_, _, cx| {
                                // 圆点只负责选源，不触发条目的展开 / 收起
                                cx.stop_propagation();
                                store.update(cx, |s, cx| {
                                    s.update_config(cx, |config| config.registry = use_url.clone())
                                });
                            }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .child(preset.name.clone()),
                    )
                    .when(active, |el| el.child(pill(cx)))
                    // 地址靠右、超出省略
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .mono(11.5)
                            .text_color(rgb(theme::TEXT2))
                            .child(ellipsis(preset.url.clone())),
                    )
                    .child(
                        gpui::svg()
                            .data(if open {
                                theme::CARET_DOWN
                            } else {
                                theme::CARET_RIGHT
                            })
                            .flex_none()
                            // 外接框 9.9，和 7px 的布局盒对齐后右侧留 2px
                            .mr(px(0.5))
                            .w(px(10.0))
                            .h(px(10.0))
                            .text_color(rgb(theme::TEXT2)),
                    ),
            )
            .when(open, |el| {
                el.child(self.source_editor(Some((ix, preset.built_in)), true, cx))
            })
    }

    /// 展开的配置面板：名称、地址、按钮各占一行。`index` 为 `None` 时是「添加数据源」表单。
    fn source_editor(
        &self,
        index: Option<(usize, bool)>,
        bordered: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut actions = div().flex().items_center().gap(px(8.0));
        // 内置源不可删除
        if let Some((ix, false)) = index {
            actions = actions.child(
                Button::new(("source-remove", ix), i18n::t(cx, "settings.remove"))
                    .small()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_source(ix, window, cx)
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pt(px(12.0))
            .pr(px(14.0))
            .pb(px(14.0))
            .pl(px(14.0))
            .bg(rgb(theme::BG2))
            .when(bordered, |el| {
                el.border_t_1().border_color(rgb(theme::BORDER))
            })
            .child(field(i18n::t(cx, "settings.sourceName"), self.source_name.clone()))
            .child(field(i18n::t(cx, "settings.sourceUrl"), self.source_url.clone()))
            .when(!self.source_error.is_empty(), |el| {
                el.child(
                    div()
                        .text(12.0)
                        .text_color(rgb(theme::DANGER))
                        .child(self.source_error.clone()),
                )
            })
            .child(
                actions
                    .child(spacer())
                    .child(
                        Button::new("source-save", i18n::t(cx, "settings.sourceSave"))
                            .kind(ButtonKind::Primary)
                            .small()
                            .on_click(cx.listener(Self::save_source)),
                    )
                    .child(
                        Button::new("source-cancel", i18n::t(cx, "common.cancel"))
                            .small()
                            .on_click(cx.listener(Self::cancel_editor)),
                    ),
            )
    }

    /// 体检横幅：发现问题置顶展示，警告色调，可一键修复。
    fn health_banner(&self, cx: &mut Context<Self>) -> gpui::Div {
        let fixable = self.health.iter().any(|issue| issue.fixable);
        let count = self.health.len().to_string();
        let fixing = self.repairing;
        settings_card()
            .border_color(rgba(0xd69e2e80))
            .bg(rgba(0xd69e2e0f))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .pt(px(14.0))
                    .child(
                        div()
                            .flex_1()
                            .text(13.5)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(i18n::tf(cx, "settings.healthTitle", &[("n", &count)])),
                    )
                    .when(fixable, |el| {
                        el.child(
                            Button::new(
                                "health-fix",
                                i18n::t(
                                    cx,
                                    if fixing {
                                        "settings.healthFixing"
                                    } else {
                                        "settings.healthFix"
                                    },
                                ),
                            )
                            .kind(ButtonKind::Primary)
                            .small()
                            .disabled(fixing)
                            .on_click(cx.listener(|this, _, _, cx| this.run_health_repair(cx))),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .mt(px(10.0))
                    .children(self.health.iter().map(|issue| {
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.0))
                            .pt(px(5.0))
                            .pb(px(5.0))
                            .text(12.5)
                            .line_height(px(21.25))
                            .text_color(rgb(theme::TEXT2))
                            .child(div().flex_1().min_w_0().child(issue.message.clone()))
                            .when(!issue.fixable, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .text(11.0)
                                        .text_color(rgb(theme::DANGER))
                                        .child(i18n::t(cx, "settings.healthManual")),
                                )
                            })
                    })),
            )
    }

    fn about_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let download = match &self.update {
            Update::Available(_, url) => Some(url.clone()),
            _ => None,
        };
        let mut control = div().flex().items_center().gap(px(8.0)).child(
            Button::new(
                "check-update",
                i18n::t(
                    cx,
                    if self.checking {
                        "settings.checking"
                    } else {
                        "settings.checkUpdate"
                    },
                ),
            )
            .kind(ButtonKind::Primary)
            .small()
            .disabled(self.checking)
            .on_click(cx.listener(Self::check_update)),
        );
        if let Some(url) = download {
            control = control.child(
                Button::new("go-download", i18n::t(cx, "settings.goDownload"))
                    .small()
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        settings_card()
            .child(h3(i18n::t(cx, "settings.about")))
            .child(row(
                i18n::t(cx, "settings.version"),
                None,
                div()
                    .mono(13.0)
                    .text_color(rgb(theme::TEXT2))
                    .whitespace_nowrap()
                    .child(VERSION),
                false,
            ))
            .child(row(
                i18n::t(cx, "settings.checkUpdate"),
                Some(self.update.hint(cx)),
                control,
                true,
            ))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let config = self.store.read(cx).config.clone();
        let windows = self
            .store
            .read(cx)
            .platform
            .is_some_and(|platform| platform.os == "windows");
        let mut head = page_head(12.0, 16.0)
            .child(h2(17.0, i18n::t(cx, "settings.title")))
            .child(spacer());
        if self.auto_saved {
            head = head.child(muted(i18n::t(cx, "settings.autosaved")));
        }
        let body = div().flex().flex_col().gap(px(16.0));
        let body = match &config {
            None => body,
            Some(config) => body
                .when(!self.health.is_empty(), |el| {
                    el.child(self.health_banner(cx))
                })
                .child(self.general_card(config, cx))
                .child(
                    settings_card()
                        .child(h3(i18n::t(cx, "settings.switchTitle")))
                        .child(
                            div()
                                .text(12.0)
                                .line_height(px(21.6))
                                .text_color(rgb(theme::TEXT2))
                                .pt(px(8.0))
                                .pb(px(14.0))
                                .child(i18n::t(
                                    cx,
                                    if windows {
                                        "settings.switchHint"
                                    } else {
                                        "settings.switchHintUnix"
                                    },
                                )),
                        ),
                )
                .child(self.about_card(cx)),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(head)
            // 卡片在独立区域内滚动，页头保持固定
            .child(self.scroll.render("settings", cx.entity(), None, body, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_editor_validates_like_the_vue_form() {
        let mut presets = builtin_presets().to_vec();
        let mut registry = presets[0].url.clone();
        let adoptium = format!("{}/", presets[1].url);
        assert_eq!(
            save_source(&mut presets, &mut registry, None, "镜像", &adoptium),
            Err("settings.sourceExists")
        );
        assert_eq!(
            save_source(&mut presets, &mut registry, None, "镜像", "ftp://x"),
            Err("settings.sourceUrlInvalid")
        );
        assert_eq!(
            save_source(&mut presets, &mut registry, None, "", ""),
            Err("settings.sourceNeeded")
        );
        // 新建：只入列不启用，地址去掉末尾的斜杠
        assert_eq!(
            save_source(&mut presets, &mut registry, None, " 镜像 ", "https://m.example/api/"),
            Ok(Some("镜像".into()))
        );
        assert_eq!(presets.len(), 3);
        assert_eq!(presets[2].url, "https://m.example/api");
        assert_eq!(registry, builtin_presets()[0].url);
        // 修改当前使用中的源：当前地址跟着改
        save_source(
            &mut presets,
            &mut registry,
            Some(0),
            "官方",
            "https://mirror.example/disco/v3.0",
        )
        .unwrap();
        assert_eq!(registry, "https://mirror.example/disco/v3.0");
        // 内置预设清空字段：按出厂定义回退（名称与地址都还是出厂值时）
        let factory = builtin_presets()[1].clone();
        assert_eq!(save_source(&mut presets, &mut registry, Some(1), "", ""), Ok(None));
        assert_eq!(presets[1].name, factory.name);
        assert_eq!(presets[1].url, factory.url);
        // 已被改名的内置预设认不出出厂定义，清空后仍提示必填（与原版一致）
        assert_eq!(
            save_source(&mut presets, &mut registry, Some(0), "", ""),
            Err("settings.sourceNeeded")
        );
    }
}
