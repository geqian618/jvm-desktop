//! core 调用层：把 jvm-core 的能力交给界面。
//!
//! 薄壳原则：这里只做缓存、任务编排与事件推送，业务全部在
//! `jvm_core::flow` / `scan` / `source` 中。
//!
//! `jvm-core` 的异步接口依赖 tokio 运行时，这里独占一个进程级运行时；界面侧
//! 只 await 本模块返回的 future。进度与日志事件经通道送到界面（见
//! [`crate::store::Store`]）。

use std::collections::{hash_map::Entry, HashMap};
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jvm_core::model::{archive_filename, Release};
use jvm_core::source::{from_settings, DistributionInfo, MajorVersion};
use jvm_core::store::{InstalledJdk, ProjectEntry, Settings};
use jvm_core::{flow, health, scan, store, Home};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// 元数据/包列表缓存 TTL。
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);

/// 更新信息取自 GitHub Releases。
const RELEASES_LATEST: &str = "https://api.github.com/repos/geqian618/jvm-desktop/releases/latest";

/// 当前平台。foojay v3 的操作系统取值域与后端 `current_os()`
/// （`std::env::consts::OS`）一致：windows / macos / linux。
#[derive(Clone, Copy)]
pub struct Platform {
    pub os: &'static str,
    pub arch: &'static str,
}

/// 本地 JDK 列表项。
#[derive(Clone)]
pub struct LocalJdk {
    pub dir: String,
    pub name: String,
    pub java_version: Option<String>,
    pub vendor: Option<String>,
    /// 索引记录 id（vendor@version）；目录未登记时为空
    pub id: Option<String>,
    /// 安装日期（本地时区 YYYY-MM-DD，来自索引；未登记时为空）
    pub installed_at: Option<String>,
    pub is_current: bool,
}

/// 设置留空时后端实际生效的默认目录。
pub struct PathDefaults {
    pub install_dir: String,
    pub download_dir: String,
}

/// 安装 / 下载任务的阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Prepare,
    Download,
    Extract,
    Done,
    Error,
    Cancelled,
}

/// 安装 / 下载进度事件。
#[derive(Clone)]
pub struct InstallProgress {
    pub task_id: String,
    pub stage: Stage,
    pub downloaded: u64,
    pub percent: f64,
    pub message: String,
}

/// 日志级别（日志页按级别着色）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Success,
    Warn,
    Error,
}

impl Level {
    /// 日志页上显示的级别标签。
    pub fn label(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Success => "SUCCESS",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

/// 一条运行日志。
#[derive(Clone)]
pub struct AppLog {
    /// 本地时间的 Unix 毫秒时间戳
    pub ts: u64,
    pub level: Level,
    pub message: String,
}

struct CachedMeta {
    distributions: Vec<DistributionInfo>,
    majors: Vec<MajorVersion>,
}

pub struct Backend {
    /// 包列表缓存：key = registry|distribution|os|arch|archive|proxy|api_key
    pkg_cache: Mutex<HashMap<String, (Instant, Arc<Vec<Release>>)>>,
    meta_cache: Mutex<HashMap<String, (Instant, CachedMeta)>>,
    /// 安装/下载任务取消开关：key = taskId（即 release id）
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// 界面最近一次读到的设置快照：save_config 据此判断期间是否有
    /// CLI 等外部写入（磁盘内容 ≠ 快照 → 字段级合并写回）
    last_settings: Mutex<Option<Settings>>,
    /// 进度 / 日志事件：core 所在线程推送，界面侧的前台任务消费
    progress_tx: UnboundedSender<InstallProgress>,
    log_tx: UnboundedSender<AppLog>,
}

fn estr(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn home() -> Result<Home, String> {
    let home = Home::configured();
    home.ensure_dirs().map_err(estr)?;
    Ok(home)
}

/// core 的异步接口所需的 tokio 运行时。进程级常驻：退出时不去等在途的
/// 阻塞任务（解压、删除），否则关窗口会被卡住。
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio 运行时初始化失败")
    })
}

impl Backend {
    /// 创建后端，同时返回进度与日志事件的接收端。
    pub fn new() -> (Arc<Self>, UnboundedReceiver<InstallProgress>, UnboundedReceiver<AppLog>) {
        let (progress_tx, progress_rx) = tokio::sync::mpsc::unbounded_channel();
        let (log_tx, log_rx) = tokio::sync::mpsc::unbounded_channel();
        (
            Arc::new(Self {
                pkg_cache: Mutex::new(HashMap::new()),
                meta_cache: Mutex::new(HashMap::new()),
                cancels: Mutex::new(HashMap::new()),
                last_settings: Mutex::new(None),
                progress_tx,
                log_tx,
            }),
            progress_rx,
            log_rx,
        )
    }

    /// 追加一条日志到界面日志页。
    pub fn log(&self, level: Level, message: impl Into<String>) {
        let _ = self.log_tx.send(AppLog {
            ts: now_millis(),
            level,
            message: message.into(),
        });
    }

    /// 异步型 core 调用放到 tokio 运行时上执行。
    async fn on_rt<T: Send + 'static>(
        &self,
        fut: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Result<T, String> {
        match runtime().spawn(fut).await {
            Ok(result) => result,
            Err(e) => Err(estr(e)),
        }
    }

    /// 阻塞型 IO（目录遍历、java -version、递归删除）放运行时的阻塞线程池，
    /// 不占界面线程也不占 async worker。
    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        match runtime().spawn_blocking(f).await {
            Ok(result) => result,
            Err(e) => Err(estr(e)),
        }
    }

    // ---------- 配置 ----------

    pub fn get_config(&self) -> Result<Settings, String> {
        let home = home()?;
        let settings = store::load_settings(&home).map_err(estr)?;
        // 记录本次读取的快照：save_config 据此检测期间是否有外部（CLI）写入
        *self.last_settings.lock().unwrap() = Some(settings.clone());
        Ok(settings)
    }

    pub fn save_config(&self, config: Settings) -> Result<(), String> {
        let home = home()?;
        let last = self.last_settings.lock().unwrap().clone();
        // 读盘 → 合并 → 写盘在跨进程锁内完成：磁盘内容与界面上次读取的
        // 快照不一致说明期间有 CLI 等外部写入，数据源字段以磁盘为准，其余
        // 字段以界面为准；无并发写入时整体采用界面对象。
        let (_, (merged, external_write)) = store::update_settings(&home, |disk| {
            let external_write = last.as_ref() != Some(&*disk);
            let merged = store::merge_settings(config, disk, external_write);
            *disk = merged.clone();
            Ok((merged, external_write))
        })
        .map_err(estr)?;
        *self.last_settings.lock().unwrap() = Some(merged.clone());
        // 关键变更记入文件日志便于排查（不记录 API Key 等敏感字段）。
        tracing::info!(
            registry = %merged.registry,
            install_dir = %merged.install_dir,
            download_dir = %merged.download_dir,
            proxy_set = !merged.proxy.trim().is_empty(),
            external_write,
            "设置已保存"
        );
        self.log(Level::Success, "设置已保存");
        Ok(())
    }

    pub fn platform(&self) -> Platform {
        Platform {
            os: jvm_core::model::current_os(),
            arch: jvm_core::model::current_arch(),
        }
    }

    /// 设置里留空时实际生效的默认目录（基于 detect，不套用设置覆盖）。
    pub fn default_paths() -> PathDefaults {
        let home = Home::detect();
        PathDefaults {
            install_dir: home.versions().to_string_lossy().into_owned(),
            download_dir: home.downloads().to_string_lossy().into_owned(),
        }
    }

    // ---------- 数据目录体检 ----------

    /// 体检：检测换根/搬移数据目录后的悬空引用（current、default、目录
    /// 覆盖、JAVA_HOME、PATH），供设置页横幅展示。
    pub async fn health_check(&self) -> Result<Vec<health::HealthIssue>, String> {
        let home = home()?;
        self.blocking(move || Ok(health::check(&home))).await
    }

    /// 一键修复：清失效的目录覆盖 + 按默认版本完整重切（自愈 current、
    /// 重写 JAVA_HOME/PATH、刷新 shim）。返回执行的动作说明。
    pub async fn health_repair(&self) -> Result<Vec<String>, String> {
        let home = home()?;
        let actions = self
            .blocking(move || {
                let mut env = jvm_core::env::platform_writer(&home.logs());
                health::repair(&home, env.as_mut()).map_err(estr)
            })
            .await?;
        for action in &actions {
            self.log(Level::Success, action.clone());
        }
        Ok(actions)
    }

    // ---------- 数据源 ----------

    pub async fn distributions(&self) -> Result<Vec<DistributionInfo>, String> {
        let home = home()?;
        let settings = store::load_settings(&home).map_err(estr)?;
        // key 与 all_releases 保持同一策略：registry/proxy/api_key 任一
        // 变更都视为新缓存（proxy/api_key 参与客户端构建，改了不能沿用旧缓存）。
        let key = format!(
            "dist|{}|{}|{}",
            settings.registry, settings.proxy, settings.source_api_key
        );
        if let Some((at, meta)) = self.meta_cache.lock().unwrap().get(&key) {
            if at.elapsed() < CACHE_TTL {
                return Ok(meta.distributions.clone());
            }
        }
        let list = self
            .on_rt(async move {
                from_settings(&settings)
                    .map_err(estr)?
                    .distributions()
                    .await
                    .map_err(estr)
            })
            .await?;
        // 必须 insert 新条目（并重置时间戳）：只 get_mut 更新已存在条目时，
        // 首次调用后缓存里永远没有这个 key，缓存形同虚设。
        {
            let mut cache = self.meta_cache.lock().unwrap();
            cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
            cache.insert(
                key,
                (
                    Instant::now(),
                    CachedMeta {
                        distributions: list.clone(),
                        majors: Vec::new(),
                    },
                ),
            );
        }
        Ok(list)
    }

    pub async fn major_versions(&self) -> Result<Vec<MajorVersion>, String> {
        let home = home()?;
        let settings = store::load_settings(&home).map_err(estr)?;
        // key 策略与 distributions 一致（registry/proxy/api_key）。
        let key = format!(
            "majors|{}|{}|{}",
            settings.registry, settings.proxy, settings.source_api_key
        );
        if let Some((at, meta)) = self.meta_cache.lock().unwrap().get(&key) {
            if at.elapsed() < CACHE_TTL {
                return Ok(meta.majors.clone());
            }
        }
        let list = self
            .on_rt(async move {
                from_settings(&settings)
                    .map_err(estr)?
                    .major_versions()
                    .await
                    .map_err(estr)
            })
            .await?;
        // 同 distributions：insert 新条目并重置时间戳。
        {
            let mut cache = self.meta_cache.lock().unwrap();
            cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
            cache.insert(
                key,
                (
                    Instant::now(),
                    CachedMeta {
                        distributions: Vec::new(),
                        majors: list.clone(),
                    },
                ),
            );
        }
        Ok(list)
    }

    /// 当前平台下有 GA JDK 包的发行商 api_name 列表（发行商下拉框过滤用）。
    /// 返回空列表表示该源无法判定，界面保留全部发行商。
    pub async fn available_vendors(&self, os: &str, arch: &str) -> Result<Vec<String>, String> {
        let home = home()?;
        let settings = store::load_settings(&home).map_err(estr)?;
        let (os_owned, arch_owned) = (os.to_string(), arch.to_string());
        let vendors = self
            .on_rt(async move {
                from_settings(&settings)
                    .map_err(estr)?
                    .platform_vendors(&os_owned, &arch_owned)
                    .await
                    .map_err(estr)
            })
            .await?;
        tracing::info!(
            os = %os,
            arch = %arch,
            n = vendors.len(),
            has_bisheng = vendors.iter().any(|v| v == "bisheng"),
            "平台可用发行商探测完成"
        );
        Ok(vendors)
    }

    /// 一次拉取该发行商在当前平台/归档格式下的全部 GA 包（不带 version 参数）。
    pub async fn all_releases(
        &self,
        distribution: String,
        os: String,
        arch: String,
        archive: String,
    ) -> Result<Arc<Vec<Release>>, String> {
        let home = home()?;
        let settings = store::load_settings(&home).map_err(estr)?;
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            settings.registry,
            distribution,
            os,
            arch,
            archive,
            settings.proxy,
            settings.source_api_key
        );
        if let Some((at, list)) = self.pkg_cache.lock().unwrap().get(&key) {
            if at.elapsed() < CACHE_TTL {
                return Ok(Arc::clone(list));
            }
        }
        let start = Instant::now();
        // 日志里还要用这几个值，闭包里用副本
        let (distribution_copy, os_copy, arch_copy, archive_copy) =
            (distribution.clone(), os.clone(), arch.clone(), archive.clone());
        let list = self
            .on_rt(async move {
                from_settings(&settings)
                    .map_err(estr)?
                    .all_packages(&distribution_copy, &os_copy, &arch_copy, &archive_copy)
                    .await
                    .map_err(estr)
            })
            .await?;
        tracing::info!(
            vendor = %distribution,
            n = list.len(),
            elapsed = ?start.elapsed(),
            "已加载发行版包列表"
        );
        let list = Arc::new(list);
        {
            let mut cache = self.pkg_cache.lock().unwrap();
            cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
            cache.insert(key, (Instant::now(), Arc::clone(&list)));
        }
        self.log(
            Level::Info,
            format!(
                "已加载 {distribution} 的 {} 个包（{os}/{arch}/{archive}）",
                list.len()
            ),
        );
        Ok(list)
    }

    // ---------- 本地 JDK ----------

    /// 扫描 + 索引匹配（同步重 IO：目录遍历与可能的 java -version 子进程）。
    fn build_local_jdks(home: &Home) -> Result<Vec<LocalJdk>, String> {
        let found = scan::scan_local(home);
        let index = store::load_index(home).unwrap_or_default();

        let current_key = store::read_default(home).ok().flatten().and_then(|id| {
            index
                .get(&id.to_string())
                .map(|rec| store::path_key(&store::resolve_dir(home, &rec.dir)))
        });

        // 规范化路径 → 索引记录（id 供界面判断项目关联占用，日期供列表展示）
        let index_by_path: HashMap<String, (String, Option<String>)> = index
            .installed
            .iter()
            .map(|rec| {
                let key = store::path_key(&store::resolve_dir(home, &rec.dir));
                (key, (rec.id.clone(), rec.installed_date()))
            })
            .collect();

        Ok(found
            .into_iter()
            .map(|j| {
                let key = store::path_key(Path::new(&j.dir));
                let rec = index_by_path.get(&key);
                LocalJdk {
                    is_current: current_key.as_deref() == Some(key.as_str()),
                    id: rec.map(|(id, _)| id.clone()),
                    installed_at: rec.and_then(|(_, date)| date.clone()),
                    dir: j.dir,
                    name: j.name,
                    java_version: j.java_version,
                    vendor: j.vendor,
                }
            })
            .collect())
    }

    pub async fn local_jdks(&self) -> Result<Vec<LocalJdk>, String> {
        let home = home()?;
        self.blocking(move || Self::build_local_jdks(&home)).await
    }

    pub fn current_java_home(&self) -> Result<Option<String>, String> {
        let home = home()?;
        if store::read_default(&home).map_err(estr)?.is_some() {
            return Ok(Some(home.current().to_string_lossy().into_owned()));
        }
        Ok(std::env::var("JAVA_HOME").ok())
    }

    /// 启用某个已安装（索引已登记）的 JDK 目录。
    pub async fn use_jdk(&self, dir: String) -> Result<String, String> {
        let home = home()?;
        // junction 重建 + shim 复制 + 注册表写入均为阻塞 IO：放阻塞线程池
        let id = self
            .blocking(move || flow::use_dir(&home, Path::new(&dir)).map_err(estr))
            .await?;
        self.log(Level::Success, format!("已设为默认 JDK: {id}"));
        Ok(id.to_string())
    }

    /// 取消默认版本：default/current/shim/环境变量全部还原，此后终端 java
    /// 回退到系统配置；所有版本因此都可卸载。
    pub async fn unset_default(&self) -> Result<(), String> {
        let home = home()?;
        // 链接/shim 删除与注册表写入均为阻塞 IO：放阻塞线程池
        let unset = self
            .blocking(move || flow::unset_default(&home).map_err(estr))
            .await?;
        if unset {
            self.log(
                Level::Info,
                "已取消默认版本：JAVA_HOME/用户 PATH 不再指向本工具管理的 JDK",
            );
        }
        Ok(())
    }

    /// 卸载；返回被卸载的索引记录。
    pub async fn uninstall_jdk(&self, dir: String) -> Result<InstalledJdk, String> {
        let home = home()?;
        // 递归删除目录是数百 MB 级阻塞 IO：放阻塞线程池
        let rec = self
            .blocking(move || -> Result<InstalledJdk, String> {
                let index = store::load_index(&home).map_err(estr)?;
                let key = store::path_key(Path::new(&dir));
                let rec = index
                    .installed
                    .iter()
                    .find(|r| store::path_key(&store::resolve_dir(&home, &r.dir)) == key)
                    .cloned()
                    .ok_or_else(|| format!("未在管理列表中找到 {dir}"))?;
                flow::uninstall(&home, &rec.jdk_id()).map_err(estr)?;
                Ok(rec)
            })
            .await?;
        self.log(Level::Success, format!("已卸载 JDK: {}", rec.id));
        Ok(rec)
    }

    // ---------- 安装 / 仅下载 ----------

    fn progress_emitter(&self, task_id: String) -> Arc<jvm_core::downloader::ProgressFn> {
        // 进度事件节流：100ms 一条，避免高频事件打爆界面重绘。
        let last = Arc::new(Mutex::new(Instant::now() - Duration::from_millis(1000)));
        let tx = self.progress_tx.clone();
        Arc::new(move |done: u64, total: u64| {
            let mut last = last.lock().unwrap();
            if last.elapsed() < Duration::from_millis(100) && done < total {
                return;
            }
            *last = Instant::now();
            let percent = if total > 0 {
                done as f64 / total as f64 * 100.0
            } else {
                0.0
            };
            let _ = tx.send(InstallProgress {
                task_id: task_id.clone(),
                stage: Stage::Download,
                downloaded: done,
                percent,
                message: String::new(),
            });
        })
    }

    fn emit_stage(&self, task_id: &str, stage: Stage, message: &str) {
        let _ = self.progress_tx.send(InstallProgress {
            task_id: task_id.to_string(),
            stage,
            downloaded: 0,
            percent: 0.0,
            message: message.to_string(),
        });
    }

    /// 登记新任务的取消 token；同 task_id 已有任务在途时返回 false（拒绝
    /// 重复发起）。下载与安装是两个入口且共用 release.id 作为任务号，不加
    /// 防护会出现并发写同一 .part 文件、cancels 表项互相覆盖的问题。
    fn register_task(&self, task_id: &str, token: Arc<AtomicBool>) -> bool {
        match self.cancels.lock().unwrap().entry(task_id.to_string()) {
            Entry::Occupied(_) => false,
            Entry::Vacant(v) => {
                v.insert(token);
                true
            }
        }
    }

    async fn run_install_or_download(
        self: Arc<Self>,
        task_id: String,
        release: Release,
        dir_name: Option<String>,
        token: Arc<AtomicBool>,
    ) {
        let id = release.id().to_string();
        let verb = if dir_name.is_some() {
            "安装"
        } else {
            "下载"
        };
        self.log(Level::Info, format!("开始{verb}: {id}"));

        let result: jvm_core::Result<()> = async {
            let home = Home::configured();
            home.ensure_dirs()?;
            let settings = store::load_settings(&home)?;

            // 先报「准备中」：解析下载直链需要一次网络请求，复用已下载压缩包时
            // 不会再进入 download 阶段，避免界面闪现下载进度
            self.emit_stage(&task_id, Stage::Prepare, "");
            let plan = flow::plan_download_for_release(&settings, &release).await?;
            let archive_path = home
                .downloads()
                .join(archive_filename(&release.id(), &plan.archive_type));
            if !archive_path.exists() {
                // 续传时按断点进度起报：进度条直接停在中断时的位置，
                // 速度估算以断点为基线，只计本次网络新增字节
                let (done, total) =
                    jvm_core::downloader::part_progress(&archive_path).unwrap_or((0, 0));
                let _ = self.progress_tx.send(InstallProgress {
                    task_id: task_id.clone(),
                    stage: Stage::Download,
                    downloaded: done,
                    percent: if total > 0 {
                        done as f64 / total as f64 * 100.0
                    } else {
                        0.0
                    },
                    message: String::new(),
                });
            } else {
                self.log(
                    Level::Info,
                    format!("复用已下载的压缩包: {}", archive_path.display()),
                );
            }
            self.log(
                Level::Info,
                format!(
                    "下载 {id}: {}（{}）",
                    plan.url,
                    if plan.expected_sha256.is_some() {
                        "SHA-256 校验可用"
                    } else {
                        "无校验和，跳过完整性校验"
                    }
                ),
            );
            let progress = self.progress_emitter(task_id.clone());
            let archive = flow::download_with_plan(
                &home,
                &settings,
                &release,
                plan,
                Some(progress),
                Some(Arc::clone(&token)),
            )
            .await?;

            if let Some(dir_name) = dir_name {
                if token.load(Ordering::Relaxed) {
                    return Err(jvm_core::Error::Cancelled);
                }
                self.emit_stage(&task_id, Stage::Extract, "");
                // 解压是数百 MB 级阻塞 IO（含 java -version 验证，最长 30s）：
                // 放阻塞线程池，避免长时间占死 async worker。
                let archived = archive.clone();
                runtime()
                    .spawn_blocking(move || {
                        flow::install_downloaded(&home, &release, &archived, Some(&dir_name))
                    })
                    .await
                    .map_err(|e| jvm_core::Error::msg(format!("解压任务失败: {e}")))??;
                // 设置开启时清理下载压缩包（一键安装与先下载再安装都走这里）
                if settings.auto_clean_download && archive.exists() {
                    match std::fs::remove_file(&archive) {
                        Ok(()) => self.log(
                            Level::Info,
                            format!("已清除下载文件: {}", archive.display()),
                        ),
                        Err(e) => self.log(
                            Level::Warn,
                            format!("清除下载文件失败 {}: {e}", archive.display()),
                        ),
                    }
                }
            }
            Ok(())
        }
        .await;

        // 仅当登记的仍是本次任务的 token 时才移除：防止误删后启动任务的
        // 保护标记（任务结束后才允许同 id 重新发起）。
        self.cancels
            .lock()
            .unwrap()
            .retain(|k, v| !(k == &task_id && Arc::ptr_eq(v, &token)));
        match result {
            Ok(()) => {
                self.log(Level::Success, format!("{verb}完成: {id}"));
                self.emit_stage(&task_id, Stage::Done, "");
            }
            Err(jvm_core::Error::Cancelled) => {
                self.log(Level::Warn, format!("{verb}已取消: {id}"));
                self.emit_stage(&task_id, Stage::Cancelled, "已取消");
            }
            Err(e) => {
                self.log(Level::Error, format!("{verb}失败: {id} — {e}"));
                self.emit_stage(&task_id, Stage::Error, &e.to_string());
            }
        }
    }

    /// 发起安装；立即返回任务号，进度经事件推送。
    pub fn install_jdk(self: &Arc<Self>, release: Release, dir_name: String) -> Result<String, String> {
        let task_id = release.id().to_string();
        let token = Arc::new(AtomicBool::new(false));
        if !self.register_task(&task_id, Arc::clone(&token)) {
            return Err(format!("任务已在进行中: {task_id}"));
        }
        let this = Arc::clone(self);
        let spawned = task_id.clone();
        runtime().spawn(async move {
            this.run_install_or_download(spawned, release, Some(dir_name), token)
                .await;
        });
        Ok(task_id)
    }

    /// 仅下载压缩包到下载目录，不解压不安装。
    pub fn download_jdk(self: &Arc<Self>, release: Release) -> Result<String, String> {
        let task_id = release.id().to_string();
        let token = Arc::new(AtomicBool::new(false));
        if !self.register_task(&task_id, Arc::clone(&token)) {
            return Err(format!("任务已在进行中: {task_id}"));
        }
        let this = Arc::clone(self);
        let spawned = task_id.clone();
        runtime().spawn(async move {
            this.run_install_or_download(spawned, release, None, token)
                .await;
        });
        Ok(task_id)
    }

    /// 已下载到下载目录的包 id 列表：下载目录里已有对应归档（下载与安装
    /// 共用同一落盘文件名）即视为已下载，「安装」点击时后端会校验复用该文件，
    /// 不再重复下载。
    pub fn downloaded_ids(&self, releases: &[Release]) -> Vec<String> {
        let Ok(downloads) = home().map(|h| h.downloads()) else {
            return Vec::new();
        };
        releases
            .iter()
            .filter(|r| {
                jvm_core::model::JdkId::parse(&r.id().to_string())
                    .map(|id| downloads.join(archive_filename(&id, &r.package.archive_type)).is_file())
                    .unwrap_or(false)
            })
            .map(|r| r.id().to_string())
            .collect()
    }

    /// 取消下载/安装任务。
    pub fn cancel_task(&self, task_id: &str) {
        if let Some(token) = self.cancels.lock().unwrap().get(task_id) {
            token.store(true, Ordering::Relaxed);
        }
    }

    // ---------- 项目绑定 ----------

    pub fn projects(&self) -> Result<Vec<ProjectEntry>, String> {
        let home = home()?;
        Ok(store::load_projects(&home).map_err(estr)?.projects)
    }

    /// 已登记（索引里）的 JDK id（vendor@version），供项目绑定的版本下拉用。
    pub fn installed_ids(&self) -> Result<Vec<String>, String> {
        let home = home()?;
        Ok(store::load_index(&home)
            .map_err(estr)?
            .installed
            .iter()
            .map(|rec| rec.id.clone())
            .collect())
    }

    pub async fn bind_project(&self, path: String, id: String) -> Result<bool, String> {
        let home = home()?;
        self.blocking(move || {
            let dir = Path::new(&path);
            if !dir.is_dir() {
                return Err(format!("目录不存在: {path}"));
            }
            let index = store::load_index(&home).map_err(estr)?;
            let rec = index
                .get(&id)
                .cloned()
                .ok_or_else(|| format!("未安装的版本 {id}"))?;
            flow::bind_project(&home, dir, &rec.jdk_id()).map_err(estr)
        })
        .await
    }

    pub async fn unbind_project(&self, path: String) -> Result<bool, String> {
        let home = home()?;
        self.blocking(move || {
            let removed =
                flow::unbind_project(&home, Path::new(&path)).map_err(estr)?;
            // 设置开启时顺带删除项目目录里的 .jvmrc。best-effort：文件不存在或
            // 被占用都不让解绑整体失败，记日志即可（界面弹窗按设置项提示结果语义）
            if store::load_settings(&home)
                .map_err(estr)?
                .unbind_deletes_jvmrc
            {
                let jvmrc = Path::new(&path).join(".jvmrc");
                match std::fs::remove_file(&jvmrc) {
                    Ok(()) => tracing::info!(file = %jvmrc.display(), "已删除 .jvmrc"),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => tracing::warn!(file = %jvmrc.display(), error = %e, "删除 .jvmrc 失败"),
                }
            }
            Ok(removed)
        })
        .await
    }

    // ---------- 检查更新 ----------

    /// GitHub Releases 的最新版本：`(tag_name, html_url)`。
    pub async fn latest_release(&self, settings: &Settings) -> Result<(String, String), String> {
        let settings = settings.clone();
        self.on_rt(async move {
            let client = jvm_core::net::build_client(&settings).map_err(estr)?;
            let response = jvm_core::net::api_send(
                client
                    .get(RELEASES_LATEST)
                    .header("Accept", "application/vnd.github+json"),
            )
            .await
            .map_err(estr)?;
            let status = response.status().as_u16();
            let body = jvm_core::net::api_body(response.text()).await.map_err(estr)?;
            if !(200..300).contains(&status) {
                return Err(format!("HTTP {status}"));
            }
            let release: serde_json::Value = serde_json::from_str(&body).map_err(estr)?;
            let field = |name: &str| {
                release[name]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            };
            Ok((field("tag_name"), field("html_url")))
        })
        .await
    }
}
