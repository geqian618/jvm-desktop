//! 调试辅助：从 JSON 注入界面状态，用于和原版前端用同一份数据逐页对照。
//!
//! 仅 debug 构建编译。设置环境变量 `JVM_DESKTOP_FIXTURE=<json 路径>` 后启动生效；
//! 注入后「所有版本」页不再向数据源发请求（否则真实请求的结果会覆盖样例）。
//! JSON 字段与前端 store 的字段同名（camelCase）。

use std::collections::{HashMap, VecDeque};

use gpui::Context;
use jvm_core::model::{current_arch, current_os, version_feature, RemotePackage, Release};
use jvm_core::source::{DistributionInfo, MajorVersion};
use jvm_core::store::ProjectEntry;
use serde::Deserialize;

use crate::backend::{AppLog, Level, LocalJdk, Stage};
use crate::store::{InstallState, Store};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    local_jdks: Option<Vec<LocalJdkJson>>,
    projects: Option<Vec<ProjectEntry>>,
    installed_ids: Option<Vec<String>>,
    current_java_home: Option<String>,
    distributions: Option<Vec<DistributionJson>>,
    major_versions: Option<Vec<MajorJson>>,
    all_packages: Option<Vec<ReleaseInfo>>,
    downloaded_ids: Option<Vec<String>>,
    install_states: Option<HashMap<String, InstallStateJson>>,
    logs: Option<Vec<AppLogJson>>,
}

/// 发行商 / 大版本元信息。核心库的类型只支持序列化，这里按同样的字段反序列化。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DistributionJson {
    api_name: String,
    name: String,
    maintained: bool,
    #[serde(default)]
    versions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MajorJson {
    major_version: u32,
    term_of_support: String,
    maintained: bool,
    #[serde(default)]
    versions: Vec<String>,
}

/// 核心库的 `LocalJdk` 只在进程内传递，这里单独描述它的 JSON 形态。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalJdkJson {
    dir: String,
    name: String,
    java_version: Option<String>,
    vendor: Option<String>,
    id: Option<String>,
    installed_at: Option<String>,
    is_current: bool,
}

/// 与前端 `ReleaseInfo`（原 Tauri 的 `ReleaseDto`）同形。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseInfo {
    distribution: String,
    java_version: String,
    distribution_version: String,
    package_type: String,
    term_of_support: String,
    archive_type: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    directly_downloadable: bool,
    #[serde(default)]
    info_uri: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallStateJson {
    stage: String,
    percent: f64,
    #[serde(default)]
    message: String,
    #[serde(default)]
    speed: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppLogJson {
    ts: u64,
    level: String,
    message: String,
}

/// 启动时直接打开某个页签（`JVM_DESKTOP_TAB=0..4`），逐页截图对比用。
pub fn initial_tab() -> Option<usize> {
    std::env::var("JVM_DESKTOP_TAB").ok()?.parse().ok()
}

pub fn apply(store: &mut Store, cx: &mut Context<Store>) {
    let Ok(path) = std::env::var("JVM_DESKTOP_FIXTURE") else {
        return;
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) => {
            tracing::warn!(%path, error = %e, "读取界面样例数据失败");
            return;
        }
    };
    let fixture: Fixture = match serde_json::from_str(&text) {
        Ok(fixture) => fixture,
        Err(e) => {
            tracing::warn!(%path, error = %e, "界面样例数据格式错误");
            return;
        }
    };

    store.fixture = true;
    if let Some(jdks) = fixture.local_jdks {
        store.local_jdks = jdks
            .into_iter()
            .map(|j| LocalJdk {
                dir: j.dir,
                name: j.name,
                java_version: j.java_version,
                vendor: j.vendor,
                id: j.id,
                installed_at: j.installed_at,
                is_current: j.is_current,
            })
            .collect();
    }
    if let Some(projects) = fixture.projects {
        store.projects = projects;
    }
    if let Some(ids) = fixture.installed_ids {
        store.installed_ids = ids;
    }
    if let Some(home) = fixture.current_java_home {
        store.current_java_home = Some(home);
    }
    if let Some(distributions) = fixture.distributions {
        store.distributions = distributions
            .into_iter()
            .map(|d| DistributionInfo {
                api_name: d.api_name,
                name: d.name,
                maintained: d.maintained,
                versions: d.versions,
            })
            .collect();
    }
    if let Some(majors) = fixture.major_versions {
        store.major_versions = majors
            .into_iter()
            .map(|m| MajorVersion {
                major_version: m.major_version,
                term_of_support: m.term_of_support,
                maintained: m.maintained,
                versions: m.versions,
            })
            .collect();
    }
    if let Some(packages) = fixture.all_packages {
        let mut releases: Vec<Release> = packages.iter().filter_map(to_release).collect();
        // `directlyDownloadable` 由前端回传：列表里标了不可直下的包，去掉用于按 id 补全直链的 info_uri
        for (release, info) in releases.iter_mut().zip(&packages) {
            if !info.directly_downloadable {
                release.package.info_uri = None;
            }
        }
        store.all_packages = std::sync::Arc::new(releases);
    }
    if let Some(ids) = fixture.downloaded_ids {
        store.downloaded_ids = ids;
    }
    if let Some(states) = fixture.install_states {
        store.install_states = states
            .into_iter()
            .map(|(id, state)| {
                let stage = match state.stage.as_str() {
                    "prepare" => Stage::Prepare,
                    "download" => Stage::Download,
                    "extract" => Stage::Extract,
                    "done" => Stage::Done,
                    "error" => Stage::Error,
                    _ => Stage::Cancelled,
                };
                (
                    id,
                    InstallState {
                        stage,
                        percent: state.percent,
                        message: state.message,
                        speed: state.speed,
                    },
                )
            })
            .collect();
    }
    if let Some(logs) = fixture.logs {
        store.logs = logs
            .into_iter()
            .map(|l| AppLog {
                ts: l.ts,
                level: match l.level.as_str() {
                    "success" => Level::Success,
                    "warn" => Level::Warn,
                    "error" => Level::Error,
                    _ => Level::Info,
                },
                message: l.message,
            })
            .collect::<VecDeque<_>>();
    }
    // 样例里指定的发行商是初始选中项
    if store.filters.vendor.is_empty() {
        if let Some(first) = store.all_packages.first() {
            store.filters.vendor = first.vendor.clone();
        }
    }
    cx.notify();
}

/// 与原 `ReleaseDto::to_release` 相同：直链/校验和留空，由下载阶段按 `info_uri` 直查补全。
fn to_release(info: &ReleaseInfo) -> Option<Release> {
    let feature = version_feature(&info.java_version)?;
    Some(Release {
        vendor: info.distribution.clone(),
        version: info.java_version.clone(),
        feature,
        term: info.term_of_support.to_uppercase(),
        lts: info.term_of_support.eq_ignore_ascii_case("lts"),
        package: RemotePackage {
            os: current_os().to_string(),
            arch: current_arch().to_string(),
            archive_type: info.archive_type.clone(),
            size: (info.size > 0).then_some(info.size),
            filename: info.filename.clone(),
            distribution_version: info.distribution_version.clone(),
            image_type: info.package_type.clone(),
            direct_url: None,
            info_uri: info.info_uri.clone(),
            checksum_sha256: None,
            checksum_url: None,
        },
    })
}
