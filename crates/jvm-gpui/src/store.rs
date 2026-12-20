//! 界面状态（移植自前端 `src/stores/app.ts` 与 `src/stores/dialog.ts`）：
//! 设置、筛选、各类列表、安装进度、日志与弹窗队列都收在这一个实体里，
//! 页面通过 observe 它来刷新。

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext, AsyncApp, Context, PathPromptOptions, Task, WeakEntity};
use jvm_core::model::{version_feature, Release};
use jvm_core::source::{DistributionInfo, MajorVersion};
use jvm_core::store::{ProjectEntry, RegistryPreset, Settings};
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};

use crate::backend::{AppLog, Backend, InstallProgress, Level, LocalJdk, Stage};
use crate::i18n;

/// 「所有版本」页的筛选条件（大版本 / 维护状态筛选在本地完成）。
#[derive(Clone)]
pub struct Filters {
    pub vendor: String,
    pub feature_version: Option<u32>,
    pub archive_type: String,
    pub maintained_only: bool,
}

/// 一个进行中的安装 / 下载任务在列表里的展示状态。
#[derive(Clone)]
pub struct InstallState {
    pub stage: Stage,
    pub percent: f64,
    pub message: String,
    /// 实时下载速度（B/s）：按进度事件差分 + 滑动窗口估算，仅 download 阶段有值
    pub speed: f64,
}

/// 每个下载任务的速度估算状态：样本窗口 + 每秒才刷新一次的显示值
#[derive(Default)]
struct SpeedTracker {
    samples: VecDeque<(u64, u64)>,
    display: f64,
    last_calc: u64,
}

impl SpeedTracker {
    /// 记录一次进度样本，返回显示速度（每秒最多重算一次）。
    /// 0 字节样本不计入：阶段切换会先发一条空进度，续传的首个真实进度
    /// 直接跳到断点位置，差额会被误算成瞬时下载量。
    fn sample(&mut self, now: u64, downloaded: u64) -> f64 {
        if downloaded == 0 {
            return self.display;
        }
        self.samples.push_back((now, downloaded));
        while self.samples.len() > 2 && now - self.samples[0].0 > 5000 {
            self.samples.pop_front();
        }
        if now - self.last_calc >= 1000 {
            self.last_calc = now;
            let (first_ts, first_downloaded) = self.samples[0];
            if now > first_ts && downloaded >= first_downloaded {
                self.display = ((downloaded - first_downloaded) as f64 * 1000.0)
                    / (now - first_ts) as f64;
            }
        }
        self.display
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    Info,
    Warning,
    Error,
}

#[derive(Clone)]
pub struct DialogOptions {
    pub title: String,
    pub message: String,
    pub kind: DialogKind,
    /// 确认按钮文案，默认「确认」
    pub confirm_text: Option<String>,
    /// 取消按钮文案，默认「取消」
    pub cancel_text: Option<String>,
    /// 破坏性操作（卸载/解除关联等）：确认按钮显示为红色
    pub danger: bool,
}

impl DialogOptions {
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            kind: DialogKind::Info,
            confirm_text: None,
            cancel_text: None,
            danger: false,
        }
    }

    pub fn kind(mut self, kind: DialogKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn confirm_text(mut self, text: impl Into<String>) -> Self {
        self.confirm_text = Some(text.into());
        self
    }
}

pub struct PendingDialog {
    pub opts: DialogOptions,
    /// alert 只有确认按钮，confirm 才显示取消
    pub show_cancel: bool,
    resolve: Option<oneshot::Sender<bool>>,
}

pub struct Store {
    backend: Arc<Backend>,
    /// init 是否完成：完成前内容区只显示加载动画
    pub ready: bool,
    pub config: Option<Settings>,
    /// 最近一次设置成功落盘的时间戳（设置页显示“已自动保存”提示用）
    pub config_saved_at: u64,
    /// 是否有尚未落盘的界面设置修改（退出时会同步补写，避免防抖窗口内丢设置）
    pub(crate) config_dirty: bool,
    pub platform: Option<crate::backend::Platform>,
    pub local_jdks: Vec<LocalJdk>,
    pub projects: Vec<ProjectEntry>,
    pub installed_ids: Vec<String>,
    pub current_java_home: Option<String>,
    pub distributions: Vec<DistributionInfo>,
    pub major_versions: Vec<MajorVersion>,
    pub all_packages: Arc<Vec<Release>>,
    /// 启动或切换数据源后正在拉取发行商/大版本元数据；与 releases_loading
    /// 一起决定「所有版本」页是否显示加载动画
    pub registry_loading: bool,
    pub releases_loading: bool,
    pub releases_error: String,
    pub registry_error: String,
    pub filters: Filters,
    /// 进行中的安装/下载任务状态：key = release id
    pub install_states: HashMap<String, InstallState>,
    /// 正在卸载的 JDK 目录：卸载按钮转圈用（跨界面保持，避免切走再回来状态丢失）
    pub uninstalling_dir: Option<String>,
    /// 下载目录里已有归档的包 id：下载按钮置灰为「已下载」，安装可直接复用
    pub downloaded_ids: Vec<String>,
    pub logs: VecDeque<AppLog>,
    /// 应用内弹窗队列：多个弹窗按打开顺序排队展示
    pub dialogs: VecDeque<PendingDialog>,
    /// 弹窗打开计数：窗口根视图据此发现新弹窗并把焦点移到确认按钮
    pub dialog_seq: u64,
    /// 「已保存」轻提示：文案与弹出序号（提示本体由窗口根视图绘制）
    pub toast: Option<String>,
    pub toast_seq: u64,
    /// 设置落盘的 600ms 防抖计时器；重置即取消上一次
    persist_task: Option<Task<()>>,
    speed_trackers: HashMap<String, SpeedTracker>,
    /// debug 构建注入了样例数据（见 `fixture`）：不再向数据源 / 下载目录同步，避免覆盖样例
    pub(crate) fixture: bool,
}

/// 与后端 jvm-core/src/source/mod.rs 的官方源一致；删除当前使用的自定义源时回落到此地址
pub const FOOJAY_URL: &str = jvm_core::source::FOOJAY_BASE;

pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 已登记的 JDK 显示规范 id（vendor@version，即 .jvmrc 内容），未登记的目录显示名称。
pub fn display_name(jdk: &LocalJdk) -> String {
    jdk.id.clone().unwrap_or_else(|| jdk.name.clone())
}

impl Store {
    pub fn new(
        backend: Arc<Backend>,
        progress_rx: UnboundedReceiver<InstallProgress>,
        log_rx: UnboundedReceiver<AppLog>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut store = Self {
            backend,
            ready: false,
            config: None,
            config_saved_at: 0,
            config_dirty: false,
            platform: None,
            local_jdks: Vec::new(),
            projects: Vec::new(),
            installed_ids: Vec::new(),
            current_java_home: None,
            distributions: Vec::new(),
            major_versions: Vec::new(),
            all_packages: Arc::new(Vec::new()),
            registry_loading: false,
            releases_loading: false,
            releases_error: String::new(),
            registry_error: String::new(),
            filters: Filters {
                vendor: String::new(),
                feature_version: None,
                archive_type: String::new(),
                maintained_only: false,
            },
            install_states: HashMap::new(),
            uninstalling_dir: None,
            downloaded_ids: Vec::new(),
            logs: VecDeque::new(),
            dialogs: VecDeque::new(),
            dialog_seq: 0,
            toast: None,
            toast_seq: 0,
            persist_task: None,
            speed_trackers: HashMap::new(),
            fixture: false,
        };
        #[cfg(debug_assertions)]
        crate::fixture::apply(&mut store, cx);
        store.start(progress_rx, log_rx, cx);
        store
    }

    pub fn backend(&self) -> &Arc<Backend> {
        &self.backend
    }

    /// 启动流程：先挂上日志/进度事件消费，再读设置、拉本地列表与数据源。
    fn start(
        &mut self,
        progress_rx: UnboundedReceiver<InstallProgress>,
        log_rx: UnboundedReceiver<AppLog>,
        cx: &mut Context<Self>,
    ) {
        // core 所在线程经通道推送事件，这里在前台持续消费并写入状态
        cx.spawn(async move |this, cx| {
            let mut log_rx = log_rx;
            while let Some(log) = log_rx.recv().await {
                // 统一走 Store::log：共享 1000 条上限，错误级日志也会落文件
                this.update(cx, |s, cx| s.log(cx, log.level, log.message)).ok();
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut progress_rx = progress_rx;
            while let Some(progress) = progress_rx.recv().await {
                this.update(cx, |s, cx| s.apply_progress(progress, cx)).ok();
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            // 设置读取失败（如开发模式下数据目录尚未就绪）：稍候重试一次
            let mut error = String::new();
            for attempt in 0..2 {
                match this.update(cx, |s, cx| s.init(cx)) {
                    Ok(Ok(())) => {
                        error.clear();
                        break;
                    }
                    Ok(Err(e)) => error = e,
                    Err(e) => error = e.to_string(),
                }
                if attempt == 0 {
                    cx.background_executor()
                        .timer(Duration::from_millis(1500))
                        .await;
                }
            }
            this.update(cx, |s, cx| {
                if !error.is_empty() {
                    let message =
                        format!("初始化失败: {error}（点击各页面的「刷新」可重试）");
                    s.log(cx, Level::Error, message);
                }
                s.ready = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn init(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.config = Some(self.backend.get_config()?);
        self.sync_language(cx);
        self.normalize_config(cx);
        self.platform = Some(self.backend.platform());
        self.filters.archive_type = self.default_archive_type().to_string();
        self.log(cx, Level::Info, "应用启动");
        self.refresh_local(cx).detach();
        // 失败不阻塞本地列表（内部已捕获）
        if !self.fixture {
            self.load_registry_meta(cx).detach();
        }
        Ok(())
    }

    /// 语言字段变更立即切换界面语言（其余设置由后端每次操作时从磁盘读取）。
    fn sync_language(&mut self, cx: &mut Context<Self>) {
        let en = self
            .config
            .as_ref()
            .is_some_and(|c| c.language != "zh-CN");
        let changed = cx.try_global::<i18n::Locale>().is_none_or(|l| l.0 != en);
        cx.set_global(i18n::Locale(en));
        if changed {
            cx.refresh_windows();
        }
    }

    /// 追加一条日志（上限 1000 条，超出丢弃最早的）。
    pub fn log(&mut self, cx: &mut Context<Self>, level: Level, message: impl Into<String>) {
        let message = message.into();
        if level == Level::Error {
            // error 级转发进后端日志文件，便于排查
            tracing::error!("[gui] {message}");
        }
        self.logs.push_back(AppLog {
            ts: now_millis(),
            level,
            message,
        });
        if self.logs.len() > 1000 {
            let excess = self.logs.len() - 1000;
            self.logs.drain(..excess);
        }
        cx.notify();
    }

    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        self.logs.clear();
        cx.notify();
    }

    /// 「复制」按钮写入剪贴板的全文：`[MM-DD HH:mm:ss] [级别] 内容`。
    pub fn logs_text(&self) -> String {
        self.logs
            .iter()
            .map(|l| {
                format!(
                    "[{}] [{}] {}",
                    format_log_time(l.ts),
                    l.level.label(),
                    l.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 弹出「已保存」轻提示。
    pub fn show_toast(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        self.toast_seq += 1;
        cx.notify();
    }

    // ---------- 弹窗（前端的 Promise 队列 → 一次性通道） ----------

    /// 提示框：只有确认按钮。
    pub fn alert(
        &mut self,
        opts: DialogOptions,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<bool> {
        self.open_dialog(opts, false, cx)
    }

    /// 确认框：确认 + 取消，返回是否点了确认。
    pub fn confirm(
        &mut self,
        opts: DialogOptions,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<bool> {
        self.open_dialog(opts, true, cx)
    }

    fn open_dialog(
        &mut self,
        opts: DialogOptions,
        show_cancel: bool,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<bool> {
        let (resolve, receiver) = oneshot::channel();
        self.dialog_seq += 1;
        self.dialogs.push_back(PendingDialog {
            opts,
            show_cancel,
            resolve: Some(resolve),
        });
        cx.notify();
        receiver
    }

    /// 关闭当前弹窗并回传结果（由窗口根视图调用）。
    pub fn settle_dialog(&mut self, ok: bool, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialogs.pop_front() {
            if let Some(resolve) = dialog.resolve {
                let _ = resolve.send(ok);
            }
        }
        cx.notify();
    }

    // ---------- 派生数据（对应前端 store 的 getters） ----------

    /// foojay v3 的操作系统取值域与后端 `current_os()` 一致；macOS 无需按架构区分。
    pub fn foojay_os(&self) -> &'static str {
        self.platform.map(|p| p.os).unwrap_or("windows")
    }

    pub fn foojay_arch(&self) -> &'static str {
        match self.platform.map(|p| p.arch) {
            Some("aarch64") => "aarch64",
            _ => "x64",
        }
    }

    pub fn default_archive_type(&self) -> &'static str {
        if self.foojay_os() == "windows" {
            "zip"
        } else {
            "tar.gz"
        }
    }

    /// 仅显示当前发行版+平台下确实有包的大版本（0 数据的选项不显示），降序。
    pub fn feature_versions(&self) -> Vec<u32> {
        let available: HashSet<u32> = self
            .all_packages
            .iter()
            .filter_map(|r| version_feature(&r.version))
            .collect();
        let mut out: Vec<u32> = self
            .major_versions
            .iter()
            .filter(|m| {
                (!self.filters.maintained_only || m.maintained)
                    && available.contains(&m.major_version)
            })
            .map(|m| m.major_version)
            .collect();
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }

    /// 当前筛选下的包在 `all_packages` 中的下标（按版本降序）；只筛/排下标，
    /// 不克隆 Release——视图每次滚轮重绘都会调用。
    pub fn release_order(&self) -> Vec<usize> {
        let maintained_majors = self.filters.maintained_only.then(|| {
            self.major_versions
                .iter()
                .filter(|m| m.maintained)
                .map(|m| m.major_version)
                .collect::<HashSet<u32>>()
        });
        let mut out: Vec<usize> = self
            .all_packages
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let major = version_feature(&r.version);
                if self
                    .filters
                    .feature_version
                    .is_some_and(|fv| major != Some(fv))
                {
                    return false;
                }
                if maintained_majors
                    .as_ref()
                    .is_some_and(|majors| !major.is_some_and(|m| majors.contains(&m)))
                {
                    return false;
                }
                true
            })
            .map(|(i, _)| i)
            .collect();
        out.sort_unstable_by(|&a, &b| {
            compare_versions(&self.all_packages[b].version, &self.all_packages[a].version)
        });
        out
    }

    pub fn is_lts_major(&self, major: u32) -> bool {
        self.major_versions
            .iter()
            .find(|m| m.major_version == major)
            .is_some_and(|m| m.term_of_support.eq_ignore_ascii_case("LTS"))
    }

    /// api_name → 发行商显示名（下拉数据里带友好名称），缺失时原样。
    pub fn vendor_name<'a>(&'a self, api_name: &'a str) -> &'a str {
        self.distributions
            .iter()
            .find(|d| d.api_name == api_name)
            .map_or(api_name, |d| d.name.as_str())
    }

    // ---------- 筛选 ----------

    /// 切换维护筛选后，若当前大版本不在列表中则重置到最新可用版本。
    pub fn set_maintained_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.filters.maintained_only = on;
        if self
            .filters
            .feature_version
            .is_some_and(|fv| !self.feature_versions().contains(&fv))
        {
            self.filters.feature_version = self.feature_versions().first().copied();
        }
        cx.notify();
    }

    pub fn set_feature_version(&mut self, version: Option<u32>, cx: &mut Context<Self>) {
        self.filters.feature_version = version;
        cx.notify();
    }

    /// 切换发行商 / 压缩格式后重新拉取包列表（其余筛选在本地完成）。
    pub fn set_vendor(&mut self, vendor: String, cx: &mut Context<Self>) {
        if self.filters.vendor == vendor {
            return;
        }
        self.filters.vendor = vendor;
        self.load_releases(cx).detach();
    }

    pub fn set_archive_type(&mut self, archive: String, cx: &mut Context<Self>) {
        if self.filters.archive_type == archive {
            return;
        }
        self.filters.archive_type = archive;
        self.load_releases(cx).detach();
    }

    // ---------- 数据加载 ----------

    /// 一次拉取该发行商在当前平台下的全部 GA 包，筛选全在本地完成。
    pub fn load_releases(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.fixture {
            return Task::ready(());
        }
        if self.filters.vendor.is_empty() {
            self.all_packages = Arc::new(Vec::new());
            cx.notify();
            return Task::ready(());
        }
        self.releases_loading = true;
        cx.notify();
        let backend = self.backend.clone();
        let (vendor, archive) = (self.filters.vendor.clone(), self.filters.archive_type.clone());
        let (os, arch) = (self.foojay_os(), self.foojay_arch());
        cx.spawn(async move |this, cx| {
            let result = backend
                .all_releases(vendor, os.to_string(), arch.to_string(), archive)
                .await;
            this.update(cx, |s, cx| {
                s.releases_loading = false;
                match result {
                    Ok(list) => {
                        s.all_packages = list;
                        s.releases_error.clear();
                        // 切换发行版/格式后，所选大版本在新数据中已无对应包时重置为「全部」
                        if s
                            .filters
                            .feature_version
                            .is_some_and(|fv| !s.feature_versions().contains(&fv))
                        {
                            s.filters.feature_version = None;
                        }
                    }
                    Err(e) => {
                        s.releases_error = e.clone();
                        s.log(cx, Level::Error, format!("加载版本列表失败: {e}"));
                    }
                }
                cx.notify();
            })
            .ok();
            this.update(cx, |s, cx| s.refresh_downloaded(cx).detach())
                .ok();
        })
    }

    /// 同步「已下载」包列表（下载目录里已有归档即算，重启后仍然生效）。
    pub fn refresh_downloaded(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.fixture {
            return Task::ready(());
        }
        let backend = self.backend.clone();
        let releases = Arc::clone(&self.all_packages);
        cx.spawn(async move |this, cx| {
            // 非关键展示状态，失败时保持现状
            let ids = cx
                .background_spawn(async move { backend.downloaded_ids(&releases) })
                .await;
            this.update(cx, |s, cx| {
                s.downloaded_ids = ids;
                cx.notify();
            })
            .ok();
        })
    }

    pub fn refresh_local(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.fixture {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| refresh_local(&this, cx).await)
    }

    pub fn refresh_projects(&mut self, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        if self.fixture {
            return Task::ready(Ok(()));
        }
        cx.spawn(async move |this, cx| {
            let result = load_projects(&this, cx).await;
            this.update(cx, |s, cx| {
                match &result {
                    Ok((projects, ids)) => {
                        s.projects = projects.clone();
                        s.installed_ids = ids.clone();
                    }
                    Err(e) => s.log(cx, Level::Error, format!("项目关联列表加载失败: {e}")),
                }
                cx.notify();
            })
            .map_err(|e| e.to_string())?;
            result.map(|_| ())
        })
    }

    /// 数据源元信息：发行商 / 大版本，并按当前平台过滤掉没有包的发行商。
    pub fn load_registry_meta(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.registry_error.clear();
        self.registry_loading = true;
        cx.notify();
        let backend = self.backend.clone();
        let (os, arch) = (self.foojay_os(), self.foojay_arch());
        cx.spawn(async move |this, cx| {
            let result = match backend.distributions().await {
                Ok(distributions) => match backend.major_versions().await {
                    Ok(major_versions) => Ok((distributions, major_versions)),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };
            match result {
                Ok((distributions, major_versions)) => {
                    this.update(cx, |s, _| {
                        s.distributions = distributions;
                        s.major_versions = major_versions;
                    })
                    .ok();
                    // 过滤当前平台下没有任何 GA JDK 包的发行商（如 bisheng 只发 Linux 包，
                    // 切过去必然空数据）。探测失败或结果为空（镜像源不支持该查询、
                    // adoptium 等单发行商源）时保留全部，宁可多显示也不误删。
                    match backend.available_vendors(os, arch).await {
                        Ok(vendors) => {
                            this.update(cx, |s, _| {
                                let filtered: Vec<DistributionInfo> = s
                                    .distributions
                                    .iter()
                                    .filter(|d| vendors.contains(&d.api_name))
                                    .cloned()
                                    .collect();
                                if !filtered.is_empty() {
                                    s.distributions = filtered;
                                }
                            })
                            .ok();
                        }
                        Err(e) => {
                            // error 级会转发进后端日志文件，便于排查探测在真机上的实际表现
                            this.update(cx, |s, cx| {
                                s.log(
                                    cx,
                                    Level::Error,
                                    format!("平台可用发行商探测失败，保留全部: {e}"),
                                );
                            })
                            .ok();
                        }
                    }
                    this.update(cx, |s, cx| {
                        s.registry_loading = false;
                        let vendors = s.distributions.len();
                        let majors = s.major_versions.len();
                        s.log(
                            cx,
                            Level::Info,
                            format!("数据源加载完成：{vendors} 个发行商 / {majors} 个大版本"),
                        );
                        // 默认选中：列表第一个发行商；大版本默认「全部」
                        if s.filters.vendor.is_empty() {
                            if let Some(first) = s.distributions.first() {
                                s.filters.vendor = first.api_name.clone();
                                // 页面在元数据回来前就已挂载（首次加载时 vendor 为空），
                                // 这里补一次包列表加载，等价于前端对 vendor 的 watch
                                s.load_releases(cx).detach();
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                }
                Err(e) => {
                    this.update(cx, |s, cx| {
                        s.registry_loading = false;
                        s.registry_error = e.clone();
                        s.log(cx, Level::Error, format!("加载数据源元数据失败: {e}"));
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
    }

    /// 从磁盘重拉设置（体检修复清空失效目录覆盖后同步输入框）。
    pub fn reload_config(&mut self, cx: &mut Context<Self>) {
        // 引用替换与 normalize_config 的变更不算用户编辑，不触发自动落盘
        match self.backend.get_config() {
            Ok(config) => {
                self.config = Some(config);
                self.config_dirty = false;
                // CLI 也可能改语言：重读后立即生效（同原版 vue-i18n 的 locale 同步）
                self.sync_language(cx);
                self.normalize_config(cx);
            }
            Err(e) => self.log(cx, Level::Error, format!("读取设置失败: {e}")),
        }
        cx.notify();
    }

    /// 兼容旧配置：registry 存了不在预设列表中的地址时补进列表，保证当前使用的源可见可编辑。
    fn normalize_config(&mut self, cx: &App) {
        let Some(cfg) = self.config.as_mut() else {
            return;
        };
        let cur = cfg.registry.trim().trim_end_matches('/').to_string();
        if !cur.is_empty()
            && !cfg
                .registry_presets
                .iter()
                .any(|p| p.url.trim_end_matches('/') == cur)
        {
            cfg.registry_presets.push(RegistryPreset {
                name: i18n::t(cx, "settings.customSource").to_string(),
                url: cur,
                built_in: false,
            });
        }
    }

    /// 修改设置：先写内存 store（页面切换不丢），再按原版 watcher 的语义处理副作用——
    /// 语言变更立即生效；数据源变更立即落盘并重载元数据；其余变更 600ms 防抖落盘。
    pub fn update_config(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        let Some(old) = self.config.clone() else {
            return;
        };
        let mut config = old.clone();
        change(&mut config);
        let language_changed = config.language != old.language;
        let registry_changed = config.registry != old.registry;
        self.config = Some(config);
        self.config_dirty = true;
        if language_changed {
            self.sync_language(cx);
        }
        self.persist_task.take();
        if registry_changed {
            // 数据源切换：发行版/大版本/包列表是启动时按旧源加载的，不重拉的话
            // 「所有版本」页永远显示旧源数据。立即落盘（跳过 600ms 防抖，后端
            // 每次操作都从磁盘读设置，不落盘就会按旧源拉取），再清空旧数据重载。
            let persist = self.persist_config(cx);
            self.persist_task = Some(cx.spawn(async move |this, cx| {
                let _ = persist.await;
                this.update(cx, |s, cx| {
                    s.distributions.clear();
                    s.major_versions.clear();
                    s.all_packages = Arc::new(Vec::new());
                    s.filters.vendor.clear();
                    s.filters.feature_version = None;
                    s.load_registry_meta(cx).detach();
                })
                .ok();
            }));
        } else {
            self.persist_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                this.update(cx, |s, cx| s.persist_config(cx).detach())
                    .ok();
            }));
        }
        cx.notify();
    }

    /// 设置落盘（由 update_config 防抖触发；内存 store 已先行生效）。
    fn persist_config(&mut self, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let Some(config) = self.config.clone() else {
            return Task::ready(Ok(()));
        };
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let saved = config.clone();
            let result = cx
                .background_spawn(async move { backend.save_config(config) })
                .await;
            this.update(cx, |s, cx| match &result {
                Ok(()) => {
                    // 保存期间又有改动时保持脏标记，退出补写才能追上最新值
                    s.config_dirty = s.config.as_ref() != Some(&saved);
                    s.config_saved_at = now_millis();
                    s.log(cx, Level::Success, "设置已自动保存");
                }
                Err(e) => s.log(cx, Level::Error, format!("保存设置失败: {e}")),
            })
            .ok();
            result
        })
    }

    // ---------- 安装 / 下载 ----------

    /// 安装目录名与下载文件名统一用 vendor@version（与列表名称列一致）。
    pub fn install(&mut self, release: &Release, cx: &mut Context<Self>) -> Result<(), String> {
        let dir_name = format!("{}@{}", release.vendor, release.version);
        if let Err(e) = self
            .backend
            .install_jdk(release.clone(), dir_name)
        {
            // 后端拒绝（如"任务已在进行中"）没有进度事件，必须在日志页可见
            self.log(cx, Level::Error, format!("发起安装失败: {e}"));
            return Err(e);
        }
        Ok(())
    }

    /// 仅下载压缩包到下载目录，不解压不安装。
    pub fn download_only(&mut self, release: &Release, cx: &mut Context<Self>) -> Result<(), String> {
        if let Err(e) = self.backend.download_jdk(release.clone()) {
            self.log(cx, Level::Error, format!("发起下载失败: {e}"));
            return Err(e);
        }
        Ok(())
    }

    /// 取消下载/安装任务。
    pub fn cancel_task(&mut self, task_id: &str, cx: &mut Context<Self>) {
        self.log(cx, Level::Warn, "已发送取消请求");
        self.backend.cancel_task(task_id);
    }

    /// 进度事件 → 列表里的任务状态（对应前端 `install-progress` 监听）。
    fn apply_progress(&mut self, progress: InstallProgress, cx: &mut Context<Self>) {
        let task_id = progress.task_id.clone();
        if progress.stage == Stage::Download {
            // 速度估算：进度事件 10 条/秒，若每条都重算显示值，数字一秒会跳
            // 好几次。样本按事件收集（保准确），但显示值每 1s 才按最近 5s
            // 的滑动窗口重算一次——数字 1 秒最多变一次，数值是真实平均速率。
            // 重连空档期没有事件，恢复后首个样本按真实时间差计入，不含水分。
            let speed = self
                .speed_trackers
                .entry(task_id.clone())
                .or_default()
                .sample(now_millis(), progress.downloaded);
            self.install_states.insert(
                task_id,
                InstallState {
                    stage: progress.stage,
                    percent: progress.percent,
                    message: progress.message,
                    speed,
                },
            );
        } else {
            self.speed_trackers.remove(&task_id);
            let expired = match progress.stage {
                // 失败提示展示几秒后自动清除，避免永远停在"失败"
                Stage::Done | Stage::Error => Some(4000),
                Stage::Cancelled => Some(1500),
                _ => None,
            };
            self.install_states.insert(
                task_id.clone(),
                InstallState {
                    stage: progress.stage,
                    percent: progress.percent,
                    message: progress.message,
                    speed: 0.0,
                },
            );
            if progress.stage == Stage::Done {
                self.refresh_local(cx).detach();
                self.refresh_downloaded(cx).detach();
            }
            if let Some(millis) = expired {
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(millis))
                        .await;
                    this.update(cx, |s, cx| {
                        s.install_states.remove(&task_id);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }
        cx.notify();
    }

    // ---------- 带确认的操作流程（对应各页面里的处理函数） ----------

    /// 「卸载」：预检占用 → 确认 → 卸载（前端 InstalledView.removeJdk）。
    pub fn request_uninstall(&mut self, jdk: LocalJdk, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // 预检占用：默认版本或被项目关联时直接弹窗说明原因，不发卸载请求
            refresh_projects(&this, cx).await;
            let projects = this
                .read_with(cx, |s, _| s.projects.clone())
                .unwrap_or_default();
            let name = display_name(&jdk);
            let bound: Vec<&str> = projects
                .iter()
                .filter(|p| jdk.id.as_deref() == Some(p.jdk.as_str()))
                .map(|p| p.name.as_str())
                .collect();
            let title = text(cx, "installed.uninstall", &[]);
            if jdk.is_current || !bound.is_empty() {
                let mut reasons = Vec::new();
                if jdk.is_current {
                    reasons.push(
                        text(cx, "installed.blockedDefault", &[("name", &name)]),
                    );
                }
                if !bound.is_empty() {
                    reasons.push(
                        text(
                            cx,
                            "installed.blockedProjects",
                            &[("name", &name), ("projects", &bound.join("、"))],
                        ),
                    );
                }
                ask(&this, cx, DialogOptions::new(title, reasons.join("\n")).kind(DialogKind::Warning), false).await;
                return;
            }
            let confirm = text(cx, "installed.confirmUninstall", &[]);
            let ok = ask(
                &this,
                cx,
                DialogOptions::new(title.clone(), confirm)
                    .kind(DialogKind::Warning)
                    .danger()
                    .confirm_text(title.clone()),
                true,
            )
            .await;
            if !ok {
                return;
            }
            // 删除失败（文件被占用等）弹窗可见，不再只写日志
            if let Err(e) = uninstall_jdk(&this, cx, jdk.dir).await {
                ask(&this, cx, DialogOptions::new(title, e).kind(DialogKind::Error), false).await;
            }
        })
        .detach();
    }

    /// 「取消默认」：确认 → 还原默认版本（前端 InstalledView.unsetDefault）。
    pub fn request_unset_default(&mut self, jdk: LocalJdk, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let title = text(cx, "installed.unset", &[]);
            let message = text(cx, "installed.confirmUnset", &[("name", &display_name(&jdk))]);
            let ok = ask(
                &this,
                cx,
                DialogOptions::new(title.clone(), message)
                    .kind(DialogKind::Warning)
                    .danger()
                    .confirm_text(title.clone()),
                true,
            )
            .await;
            if !ok {
                return;
            }
            if let Err(e) = unset_default(&this, cx).await {
                ask(&this, cx, DialogOptions::new(title, e).kind(DialogKind::Error), false).await;
            }
        })
        .detach();
    }

    /// 「解绑」：确认 → 解除绑定（前端 ProjectsView.remove）。
    pub fn request_unbind(&mut self, path: String, cx: &mut Context<Self>) {
        let key = if self
            .config
            .as_ref()
            .is_some_and(|c| c.unbind_deletes_jvmrc)
        {
            "projects.confirmUnbindDelete"
        } else {
            "projects.confirmUnbind"
        };
        let opts = DialogOptions::new(
            i18n::t(cx, "projects.unbind"),
            i18n::t(cx, key),
        )
        .kind(DialogKind::Warning)
        .danger()
        .confirm_text(i18n::t(cx, "projects.unbind"));
        cx.spawn(async move |this, cx| {
            let ok = ask(&this, cx, opts, true).await;
            // 单个失败已由 unbind_project 写入日志
            if ok {
                let _ = unbind_project(&this, cx, path).await;
            }
        })
        .detach();
    }

    /// 「解绑选中」：确认 → 逐个解除；完成后返回 true（前端 ProjectsView.removeSelected）。
    pub fn request_unbind_selected(
        &mut self,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let key = if self
            .config
            .as_ref()
            .is_some_and(|c| c.unbind_deletes_jvmrc)
        {
            "projects.confirmUnbindManyDelete"
        } else {
            "projects.confirmUnbindMany"
        };
        let count = paths.len().to_string();
        let opts = DialogOptions::new(
            i18n::t(cx, "projects.unbindSelected"),
            i18n::tf(cx, key, &[("n", &count)]),
        )
        .kind(DialogKind::Warning)
        .danger()
        .confirm_text(i18n::t(cx, "projects.unbindSelected"));
        cx.spawn(async move |this, cx| {
            if !ask(&this, cx, opts, true).await {
                return false;
            }
            for path in paths {
                // 单个失败继续其余（unbind_project 已把错误写入日志）
                let _ = unbind_project(&this, cx, path).await;
            }
            true
        })
    }

    /// 启用某个 JDK 目录；完成后刷新本地列表。
    pub fn use_jdk(&mut self, dir: String, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        cx.spawn(async move |this, cx| use_jdk(&this, cx, dir).await)
    }

    /// 绑定项目；完成后刷新项目列表。
    pub fn bind_project(
        &mut self,
        path: String,
        id: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool, String>> {
        cx.spawn(async move |this, cx| bind_project(&this, cx, path, id).await)
    }

    // ---------- 其他 ----------

    /// 系统目录选择框（对应 Tauri 的 `pick_folder` 命令）。
    pub fn pick_folder(&mut self, cx: &mut Context<Self>) -> Task<Option<String>> {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |_, _| {
            match receiver.await {
                Ok(Ok(Some(paths))) => paths.first().map(|p| p.to_string_lossy().into_owned()),
                _ => None,
            }
        })
    }
}

// ---------- 后台任务里的共享步骤 ----------

async fn backend_of(this: &WeakEntity<Store>, cx: &mut AsyncApp) -> Result<Arc<Backend>, String> {
    this.read_with(cx, |s, _| s.backend.clone())
        .map_err(|e| e.to_string())
}

/// 异步上下文里读文案：`i18n` 的接口只认 `App`。
fn text(cx: &mut AsyncApp, key: &'static str, params: &[(&str, &str)]) -> String {
    cx.update(|cx| i18n::tf(cx, key, params).to_string())
}

/// 后台任务里的弹窗；实体已释放时视为「取消」。
async fn ask(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    opts: DialogOptions,
    show_cancel: bool,
) -> bool {
    match this.update(cx, |s, cx| s.open_dialog(opts, show_cancel, cx)) {
        Ok(receiver) => receiver.await.unwrap_or(false),
        Err(_) => false,
    }
}

pub async fn refresh_local(this: &WeakEntity<Store>, cx: &mut AsyncApp) {
    let result = match backend_of(this, cx).await {
        Ok(backend) => match backend.local_jdks().await {
            Ok(jdks) => backend.current_java_home().map(|home| (jdks, home)),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    };
    this.update(cx, |s, cx| {
        match result {
            Ok((jdks, home)) => {
                s.local_jdks = jdks;
                s.current_java_home = home;
                let found = s.local_jdks.len();
                s.log(
                    cx,
                    Level::Info,
                    format!("本地 JDK 列表加载完成，发现 {found} 个 JDK"),
                );
            }
            Err(e) => s.log(cx, Level::Error, format!("本地 JDK 列表加载失败: {e}")),
        }
        cx.notify();
    })
    .ok();
}

async fn load_projects(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
) -> Result<(Vec<ProjectEntry>, Vec<String>), String> {
    let backend = backend_of(this, cx).await?;
    let projects = backend.projects()?;
    let ids = backend.installed_ids()?;
    Ok((projects, ids))
}

async fn refresh_projects(this: &WeakEntity<Store>, cx: &mut AsyncApp) {
    let result = load_projects(this, cx).await;
    this.update(cx, |s, cx| {
        match result {
            Ok((projects, ids)) => {
                s.projects = projects;
                s.installed_ids = ids;
            }
            Err(e) => s.log(cx, Level::Error, format!("项目关联列表加载失败: {e}")),
        }
        cx.notify();
    })
    .ok();
}

pub async fn use_jdk(this: &WeakEntity<Store>, cx: &mut AsyncApp, dir: String) -> Result<(), String> {
    let backend = backend_of(this, cx).await?;
    let result = backend.use_jdk(dir.clone()).await;
    this.update(cx, |s, cx| match &result {
        Ok(_) => s.log(cx, Level::Success, format!("已设为默认 JDK: {dir}")),
        Err(e) => s.log(cx, Level::Error, format!("设为默认失败: {e}")),
    })
    .map_err(|e| e.to_string())?;
    if result.is_ok() {
        refresh_local(this, cx).await;
    }
    result.map(|_| ())
}

pub async fn unset_default(this: &WeakEntity<Store>, cx: &mut AsyncApp) -> Result<(), String> {
    let backend = backend_of(this, cx).await?;
    let result = backend.unset_default().await;
    this.update(cx, |s, cx| match &result {
        Ok(()) => s.log(cx, Level::Success, "已取消默认版本，java 回退到系统配置"),
        Err(e) => s.log(cx, Level::Error, format!("取消默认失败: {e}")),
    })
    .map_err(|e| e.to_string())?;
    if result.is_ok() {
        refresh_local(this, cx).await;
    }
    result
}

async fn uninstall_jdk(this: &WeakEntity<Store>, cx: &mut AsyncApp, dir: String) -> Result<(), String> {
    let backend = backend_of(this, cx).await?;
    this.update(cx, |s, cx| {
        s.uninstalling_dir = Some(dir.clone());
        cx.notify();
    })
    .map_err(|e| e.to_string())?;
    let result = backend.uninstall_jdk(dir.clone()).await;
    this.update(cx, |s, cx| {
        match &result {
            Ok(_) => s.log(cx, Level::Success, format!("已卸载 JDK: {dir}")),
            Err(e) => s.log(cx, Level::Error, format!("卸载 JDK 失败: {e}")),
        }
        s.uninstalling_dir = None;
        cx.notify();
    })
    .map_err(|e| e.to_string())?;
    refresh_local(this, cx).await;
    result.map(|_| ())
}

pub async fn bind_project(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    path: String,
    id: String,
) -> Result<bool, String> {
    let backend = backend_of(this, cx).await?;
    let result = backend.bind_project(path.clone(), id.clone()).await;
    if result.is_ok() {
        this.update(cx, |s, cx| {
            s.log(cx, Level::Success, format!("已绑定项目 {path} → {id}"));
            cx.notify();
        })
        .map_err(|e| e.to_string())?;
        refresh_projects(this, cx).await;
    }
    result
}

async fn unbind_project(this: &WeakEntity<Store>, cx: &mut AsyncApp, path: String) -> Result<(), String> {
    let backend = backend_of(this, cx).await?;
    let result = backend.unbind_project(path.clone()).await.map(|_| ());
    this.update(cx, |s, cx| match &result {
        Ok(()) => s.log(cx, Level::Success, format!("已解除绑定: {path}")),
        Err(e) => s.log(cx, Level::Error, format!("解除绑定失败: {e}")),
    })
    .map_err(|e| e.to_string())?;
    refresh_projects(this, cx).await;
    result
}

// ---------- 纯函数（对应前端 store 里的工具函数） ----------

/// 版本比较：按 `.` `+` `_` `-` 拆段逐段比数值（非数字视为 0），全部相等再比字符串。
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let mut pa = a.split(['.', '+', '_', '-']).map(leading_number);
    let mut pb = b.split(['.', '+', '_', '-']).map(leading_number);
    loop {
        match (pa.next(), pb.next()) {
            (None, None) => return a.cmp(b),
            (x, y) => {
                let d = x.unwrap_or(0) - y.unwrap_or(0);
                if d != 0 {
                    return d.cmp(&0);
                }
            }
        }
    }
}

/// `parseInt(x, 10) || 0`：取前导数字，没有或溢出则为 0。
fn leading_number(s: &str) -> i64 {
    s.bytes()
        .take_while(u8::is_ascii_digit)
        .try_fold(0i64, |n, b| n.checked_mul(10)?.checked_add(i64::from(b - b'0')))
        .unwrap_or(0)
}

/// JS 的 `toFixed`：非负数四舍五入（恰好一半时取较大值）。
pub(crate) fn fixed(value: f64, digits: usize) -> String {
    let factor = 10f64.powi(digits as i32);
    let scaled = (value * factor + 0.5).floor();
    // 精度取 `digits`，数值还原成原量级再格式化（1951 / 10 → "195.1"）
    format!("{:.digits$}", scaled / factor, digits = digits)
}

/// 字节数 → `370.8 MB` 这样的可读大小；0 显示为 `-`。
pub fn format_size(bytes: u64) -> String {
    if bytes == 0 {
        return "-".to_string();
    }
    let kb = bytes as f64 / 1024.0;
    if bytes < 1024 * 1024 {
        format!("{} KB", fixed(kb, 0))
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{} MB", fixed(kb / 1024.0, 1))
    } else {
        format!("{} GB", fixed(kb / 1024.0 / 1024.0, 2))
    }
}

/// 列内速度用最紧凑形式（如 12.3M/s），列宽有限；没有速度时为空。
pub fn compact_speed(speed: f64) -> String {
    if speed <= 0.0 {
        return String::new();
    }
    let text = format_size(speed as u64).replace(' ', "");
    let text = text.strip_suffix("B").unwrap_or(&text);
    format!("{text}/s")
}

/// 日志时间：本地时区 `MM-DD HH:mm:ss`。
pub fn format_log_time(ts: u64) -> String {
    chrono::TimeZone::timestamp_millis_opt(&chrono::Local, ts as i64)
        .single()
        .map(|t| t.format("%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// RFC3339 时间转本地时区 `YYYY-MM-DD HH:mm:ss`（项目列表「最近使用」列）。
/// 解析失败时退回原来的字符串截取，兼容旧数据或测试桩。
pub fn format_datetime(iso: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(iso) {
        Ok(t) => t
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string(),
        Err(_) => iso.replace('T', " ").chars().take(19).collect(),
    }
}

/// 按数字段比较版本，忽略前导 v 与非数字后缀。
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parts = |s: &str| {
        s.trim_start_matches(['v', 'V'])
            .split('.')
            .map(leading_number)
            .collect::<Vec<i64>>()
    };
    let (a, b) = (parts(candidate), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_sort_like_the_frontend() {
        let mut versions = ["17.0.12+7", "21.0.5+11", "17.0.20.1+1", "8.0.1+3", "25-ea+9", "17.0.12+8"];
        versions.sort_by(|a, b| compare_versions(b, a));
        assert_eq!(versions, ["25-ea+9", "21.0.5+11", "17.0.20.1+1", "17.0.12+8", "17.0.12+7", "8.0.1+3"]);
        // 超出 i64 的数字按 0 处理，不 panic 也不溢出
        assert_eq!(compare_versions("9223372036854775807", "1"), std::cmp::Ordering::Greater);
        assert_eq!(compare_versions("9223372036854775808", "1"), std::cmp::Ordering::Less);
        assert_eq!(compare_versions("99999999999999999999", "1"), std::cmp::Ordering::Less);
    }

    #[test]
    fn speed_ignores_resume_offset_as_traffic() {
        let mut t = SpeedTracker::default();
        // 阶段切换的空进度、续传首个跳到断点位置的进度都不产生速度
        assert_eq!(t.sample(1_000, 0), 0.0);
        assert_eq!(t.sample(2_000, 500_000_000), 0.0);
        // 只按本次真实接收的增量计速
        let speed = t.sample(3_000, 501_000_000);
        assert!((speed - 1_000_000.0).abs() < 1.0, "实际速度 {speed}");
        // 断点样本滑出窗口后仍然只按网络增量计速
        let speed = t.sample(9_000, 507_000_000);
        assert!((speed - 1_000_000.0).abs() < 1.0, "实际速度 {speed}");
    }

    #[test]
    fn sizes_round_half_up_like_js() {
        assert_eq!(format_size(0), "-");
        assert_eq!(format_size(512), "1 KB");
        assert_eq!(format_size(190_817_615), "182.0 MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.00 GB");
        assert_eq!(compact_speed(12_900_000.0), "12.3M/s");
        assert_eq!(compact_speed(0.0), "");
    }

    #[test]
    fn update_check_ignores_leading_v_and_non_numeric_suffix() {
        assert!(is_newer("v0.1.2", "0.1.1"));
        assert!(is_newer("0.2", "0.1.9"));
        assert!(!is_newer("v0.1.1", "0.1.1"));
        assert!(!is_newer("0.1.1-beta", "0.1.1"));
    }

    #[test]
    fn datetime_columns_convert_to_local_time() {
        let local = chrono::Local::now();
        let text = local.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
        assert_eq!(
            format_datetime(&text),
            local.format("%Y-%m-%d %H:%M:%S").to_string()
        );
        // 解析失败退回原截取逻辑
        assert_eq!(format_datetime("not-a-date"), "not-a-date");
    }
}
