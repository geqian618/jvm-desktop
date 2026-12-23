//! 中英文案：键名与取值照搬前端 `src/i18n/index.ts`（vue-i18n）。
//!
//! 语言存在全局 [`Locale`] 里，`zh-CN` 用中文，其余一律回落到英文
//! （对应 vue-i18n 的 `fallbackLocale: "en-US"`）。

use gpui::{App, Global, SharedString};

/// 当前界面语言是否为英文。
pub struct Locale(pub bool);

impl Global for Locale {}

/// (键, 中文, 英文)
const MESSAGES: &[(&str, &str, &str)] = &[
    // nav
    ("nav.all", "所有版本", "All versions"),
    ("nav.installed", "已安装", "Installed"),
    ("nav.projects", "项目关联", "Projects"),
    ("nav.settings", "设置", "Settings"),
    ("nav.logs", "日志", "Logs"),
    // logs
    ("logs.title", "日志", "Logs"),
    ("logs.clear", "清空", "Clear"),
    ("logs.copy", "复制", "Copy"),
    ("logs.copied", "已复制", "Copied"),
    ("logs.empty", "暂无日志", "No logs yet"),
    // installed
    ("installed.title", "已安装", "Installed"),
    ("installed.count", "共 {n} 个", "{n} in total"),
    ("installed.currentHome", "当前 JAVA_HOME", "Current JAVA_HOME"),
    ("installed.none", "未设置", "Not set"),
    (
        "installed.empty",
        "安装目录下暂无 JDK，去「所有版本」页安装一个吧",
        "No JDK found. Install one from the All versions tab.",
    ),
    ("installed.colName", "名称", "Name"),
    ("installed.colVersion", "版本", "Version"),
    ("installed.colVendor", "发行商", "Vendor"),
    ("installed.colStatus", "状态", "Status"),
    ("installed.colPath", "路径", "Path"),
    ("installed.colInstallDate", "安装日期", "Install Date"),
    ("installed.colAction", "操作", "Actions"),
    ("installed.use", "设为默认", "Set default"),
    ("installed.current", "当前", "Current"),
    ("installed.installed", "已安装", "Installed"),
    ("installed.open", "打开", "Open"),
    ("installed.unset", "取消默认", "Unset default"),
    (
        "installed.confirmUnset",
        "取消后「{name}」不再是全局默认：JAVA_HOME 与用户 PATH 将不再指向本工具管理的 JDK，终端里的 java 会回退到系统原有配置。确认取消？",
        "\"{name}\" will stop being the global default: JAVA_HOME and the user PATH will no longer point to a JDK managed by this tool, and java in terminals falls back to the system configuration. Unset?",
    ),
    ("installed.uninstall", "卸载", "Uninstall"),
    ("installed.uninstalling", "卸载中…", "Uninstalling…"),
    (
        "installed.confirmUninstall",
        "卸载时，该版本的安装目录也将一并删除。是否确认卸载？",
        "Uninstalling will also delete this version's installation directory. Continue?",
    ),
    (
        "installed.blockedDefault",
        "「{name}」是全局默认版本，请先将其他版本设为默认，再卸载它",
        "\"{name}\" is the global default version. Set another version as default before uninstalling it.",
    ),
    (
        "installed.blockedProjects",
        "「{name}」已被以下项目关联：{projects}，请先在「项目关联」页解除关联，再卸载",
        "\"{name}\" is linked to projects: {projects}. Unlink them on the Projects page first.",
    ),
    ("installed.unknown", "未知", "Unknown"),
    // available
    ("available.title", "可下载的 JDK", "Available JDKs"),
    ("available.vendor", "发行商", "Vendor"),
    ("available.featureVersion", "主版本", "Major version"),
    ("available.all", "全部", "All"),
    ("available.archive", "压缩格式", "Archive"),
    ("available.supportType", "支持类型", "Support"),
    ("available.maintainedOnly", "仅显示维护中的版本", "Maintained versions only"),
    ("available.refresh", "刷新", "Refresh"),
    ("available.count", "共 {n} 个包", "{n} packages"),
    ("available.colName", "名称", "Name"),
    ("available.colVersion", "JDK 版本", "JDK Version"),
    ("available.colDistVersion", "发行商版本", "Dist. Version"),
    ("available.colVendor", "发行商", "Vendor"),
    ("available.colType", "支持类型", "Support"),
    ("available.colSize", "大小", "Size"),
    ("available.colAction", "操作", "Actions"),
    ("available.install", "安装", "Install"),
    ("available.installed", "已安装", "Installed"),
    ("available.downloadOnly", "下载", "Download"),
    ("available.downloaded", "已下载", "Downloaded"),
    (
        "available.noData",
        "没有符合条件的记录，试试调整筛选或更换数据源",
        "No matching releases. Try different filters or another registry.",
    ),
    ("available.loadFailed", "加载失败：{msg}", "Load failed: {msg}"),
    ("available.downloading", "下载中", "Downloading"),
    ("available.preparing", "准备中…", "Preparing…"),
    ("available.extracting", "解压中", "Extracting"),
    ("available.done", "完成", "Done"),
    ("available.failed", "失败", "Failed"),
    ("available.cancelled", "已取消", "Cancelled"),
    (
        "available.licenseRequired",
        "该版本需到发行商官网接受许可协议后才能下载",
        "This version requires accepting a license on the vendor's website before download",
    ),
    ("available.lts", "LTS", "LTS"),
    // projects
    ("projects.title", "项目关联", "Projects"),
    ("projects.count", "共 {n} 个", "{n} bound"),
    ("projects.colName", "项目", "Project"),
    ("projects.colPath", "路径", "Path"),
    ("projects.colJdk", "绑定版本", "Bound JDK"),
    ("projects.colLastUsed", "最近使用", "Last used"),
    ("projects.colAction", "操作", "Actions"),
    ("projects.open", "打开", "Open"),
    ("projects.pick", "选择项目", "Choose project"),
    ("projects.pathPlaceholder", "项目目录路径", "Project directory"),
    ("projects.bind", "绑定", "Bind"),
    ("projects.unbind", "解绑", "Unbind"),
    (
        "projects.confirmUnbind",
        "解除该目录的版本关联？（不会删除目录里的 .jvmrc 文件）",
        "Unbind this directory? (The .jvmrc file inside is kept.)",
    ),
    (
        "projects.confirmUnbindDelete",
        "解除该目录的版本关联？（将同时删除目录里的 .jvmrc 文件）",
        "Unbind this directory? (The .jvmrc file inside will be deleted.)",
    ),
    ("projects.searchPlaceholder", "搜索项目名或路径", "Search name or path"),
    ("projects.allJdks", "全部版本", "All versions"),
    ("projects.unbindSelected", "解绑选中", "Unbind selected"),
    (
        "projects.confirmUnbindMany",
        "解除选中的 {n} 个项目关联？（不会删除目录里的 .jvmrc 文件）",
        "Unbind {n} selected projects? (The .jvmrc files inside are kept.)",
    ),
    (
        "projects.confirmUnbindManyDelete",
        "解除选中的 {n} 个项目关联？（将同时删除目录里的 .jvmrc 文件）",
        "Unbind {n} selected projects? (The .jvmrc files inside will be deleted.)",
    ),
    ("projects.noMatch", "没有符合筛选条件的项目", "No projects match the filters"),
    ("projects.needPath", "请先选择目录并选择 JDK 版本", "Pick a directory and choose a JDK first"),
    (
        "projects.empty",
        "还没有绑定任何项目：在上方选择项目目录、选择要用的 JDK 版本，点击「绑定」即可。",
        "No projects bound yet: pick a directory, choose a JDK above, then click Bind.",
    ),
    // settings
    ("settings.title", "设置", "Settings"),
    ("settings.general", "常规", "General"),
    ("settings.switchTitle", "启用说明", "Switching"),
    ("settings.language", "界面语言", "Language"),
    ("settings.languageHint", "应用界面显示语言，保存后立即生效", "Display language of the app, takes effect after saving"),
    ("settings.installDir", "JDK 安装目录", "JDK install directory"),
    (
        "settings.installDirHint",
        "应用管理的 JDK 都会安装到该目录下，通过「更改」选择位置",
        "All managed JDKs are installed under this directory; pick a location via Change",
    ),
    ("settings.downloadDir", "下载路径", "Download directory"),
    (
        "settings.downloadDirHint",
        "「下载」保存安装包压缩文件的位置，不解压安装，通过「更改」选择位置",
        "Where the Download-only button saves archives, without installing; pick a location via Change",
    ),
    ("settings.pathChangedTitle", "路径已更改", "Directory changed"),
    (
        "settings.pathChangedHint",
        "如需保留原目录中的数据，请手动将需要的文件拷贝到新目录：\n原目录：{from}\n新目录：{to}",
        "To keep data from the old directory, copy the files you need into the new one manually:\nOld: {from}\nNew: {to}",
    ),
    (
        "settings.pathChangedLog",
        "路径已更改为 {to}；如需迁移数据，请手动从原目录拷贝",
        "Directory changed to {to}; copy data from the old directory manually if needed",
    ),
    ("settings.autoClean", "安装后自动清除下载文件", "Delete downloads after install"),
    (
        "settings.autoCleanHint",
        "安装成功后自动删除下载目录里对应的压缩包，一键安装与先下载再安装均生效",
        "Remove the downloaded archive after a successful install — applies to direct install and download-then-install",
    ),
    ("settings.unbindDelete", "解绑时删除 .jvmrc", "Delete .jvmrc on unbind"),
    (
        "settings.unbindDeleteHint",
        "解除项目关联时同时删除项目目录里的 .jvmrc 文件；关闭则保留（该文件可能已提交到 Git 供团队共享）",
        "Also delete the .jvmrc inside the project directory when unbinding. When off, the file is kept (it may be committed to Git for the team)",
    ),
    ("settings.browse", "更改", "Change"),
    ("settings.openInExplorer", "打开", "Open"),
    ("settings.useDefault", "默认", "Default"),
    (
        "settings.healthTitle",
        "检测到 {n} 项数据目录问题（多为更换数据目录/移动路径后的悬空引用）",
        "{n} data-directory issue(s) detected — usually stale references left behind by moving the data directory",
    ),
    ("settings.healthFix", "一键修复", "Repair all"),
    ("settings.healthFixing", "修复中…", "Repairing…"),
    ("settings.healthFixed", "修复完成：", "Repaired: "),
    ("settings.healthManual", "需手动处理", "manual action required"),
    ("settings.healthFixFailTitle", "修复失败", "Repair failed"),
    ("settings.registry", "数据源", "Data source"),
    (
        "settings.registryHint",
        "兼容 Foojay Disco v3 接口的服务均可，可切换官方源或自建/镜像源",
        "Any Foojay Disco v3 compatible service works: official, mirror or self-hosted",
    ),
    ("settings.addSource", "添加数据源", "Add source"),
    ("settings.useSource", "使用此源", "Use this source"),
    ("settings.inUse", "使用中", "In use"),
    ("settings.customSource", "自定义源", "Custom"),
    ("settings.remove", "删除", "Remove"),
    ("settings.removeSource", "删除数据源", "Remove source"),
    ("settings.confirmRemoveSource", "确认删除该自定义数据源？", "Remove this custom source?"),
    ("settings.sourceName", "名称", "Name"),
    ("settings.sourceNamePh", "如：公司内网镜像", "e.g. Company mirror"),
    ("settings.sourceUrl", "接口地址", "API URL"),
    ("settings.sourceUrlPh", "https://…（Foojay Disco v3 兼容）", "https://… (Foojay Disco v3 compatible)"),
    ("settings.sourceSave", "保存", "Save"),
    (
        "settings.sourceAddedLog",
        "已添加数据源「{name}」，点击其左侧圆点设为当前源",
        "Source \"{name}\" added. Click the radio next to it to activate.",
    ),
    ("settings.sourceNeeded", "请填写名称和接口地址", "Name and API URL are required"),
    ("settings.sourceUrlInvalid", "接口地址需以 http:// 或 https:// 开头", "URL must start with http:// or https://"),
    ("settings.sourceExists", "该接口地址已存在", "This URL already exists"),
    ("settings.proxy", "HTTP 代理", "HTTP proxy"),
    ("settings.proxyHint", "如 http://127.0.0.1:7890，留空则直连", "e.g. http://127.0.0.1:7890, empty for direct connection"),
    ("settings.save", "保存设置", "Save settings"),
    ("settings.saved", "已保存", "Saved"),
    ("settings.autosaved", "更改已自动保存", "Changes saved automatically"),
    (
        "settings.switchHint",
        "设为默认 JDK 时会把 current 联接指向该版本、写入用户环境变量 JAVA_HOME 并把 .jvm/bin 加入用户 PATH；java 等命令的 shim 会按项目关联自动选择版本。已打开的终端需重新打开才能生效",
        "Setting a default JDK re-points the current junction, writes the user environment variable JAVA_HOME and adds .jvm/bin to the user Path; shims pick versions per project binding. Already opened terminals must be reopened.",
    ),
    (
        "settings.switchHintUnix",
        "设为默认 JDK 时会重建 current 符号链接并提示把 JAVA_HOME / PATH 写入 shell 配置文件，新开的终端生效",
        "Setting a default JDK re-creates the current symlink and hints adding JAVA_HOME / PATH to your shell profile. New terminals will pick it up.",
    ),
    ("settings.about", "关于", "About"),
    ("settings.version", "版本号", "Version"),
    ("settings.checkUpdate", "检查更新", "Check for updates"),
    ("settings.checking", "检查中…", "Checking…"),
    ("settings.checkUpdateHint", "从 GitHub Releases 获取最新版本", "Fetch the latest version from GitHub Releases"),
    ("settings.updateLatest", "已是最新版本", "You're on the latest version"),
    ("settings.updateAvailable", "发现新版本 {v}", "New version available: {v}"),
    ("settings.updateFailed", "检查失败，请检查网络连接", "Check failed. Please verify your network connection."),
    ("settings.goDownload", "前往下载", "Go to download"),
    // common
    ("common.loading", "加载中…", "Loading…"),
    ("common.error", "出错了", "Error"),
    ("common.confirm", "确认", "Confirm"),
    ("common.cancel", "取消", "Cancel"),
    ("common.refresh", "刷新", "Refresh"),
];

/// 读取一条文案（按当前语言）。
pub fn t(cx: &App, key: &'static str) -> SharedString {
    message(cx, key).into()
}

/// 读取一条带参数的文案：`{name}` 占位符依次替换为 `params`。
pub fn tf(cx: &App, key: &'static str, params: &[(&str, &str)]) -> SharedString {
    let mut text = message(cx, key).to_string();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text.into()
}

fn message(cx: &App, key: &'static str) -> &'static str {
    let en = cx.try_global::<Locale>().is_some_and(|locale| locale.0);
    match MESSAGES.iter().find(|(k, _, _)| *k == key) {
        Some((_, zh, english)) if en => english,
        Some((_, zh, _)) => zh,
        None => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_unique() {
        let mut keys: Vec<_> = MESSAGES.iter().map(|(k, _, _)| *k).collect();
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), before, "文案键重复");
    }

    #[test]
    fn placeholders_match_between_languages() {
        fn placeholders(s: &str) -> Vec<String> {
            let mut out: Vec<String> = s
                .split(['{', '}'])
                .skip(1)
                .step_by(2)
                .map(|name| format!("{{{name}}}"))
                .collect();
            out.sort();
            out
        }
        for (key, zh, en) in MESSAGES {
            assert_eq!(placeholders(zh), placeholders(en), "{key} 中英文占位符不一致");
        }
    }
}
