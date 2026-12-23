//! JVM Desktop 的 gpui 壳：原生桌面界面，业务全部复用 `jvm-core`。
//!
//! 界面与交互按原前端 1:1 还原：界面状态在 [`store`]，core 调用在
//! [`backend`]，通用控件在 [`ui`]，页面与窗口骨架在 [`views`]。

mod app;
mod backend;
#[cfg(debug_assertions)]
mod fixture;
mod i18n;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod menu;
mod store;
mod theme;
mod ui;
mod views;
mod window_state;

pub use app::run;

use jvm_core::{shim, switcher, Home};

/// shim 分发入口：本 exe 被复制为 `java`/`javac` 等名字运行时返回
/// Some(退出码)，main 应立即退出而不启动 GUI；正常 GUI 启动返回 None。
pub fn shim_entry() -> Option<i32> {
    let stem = std::env::current_exe()
        .ok()?
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    if !shim::is_shim_tool(&stem) {
        return None;
    }
    attach_parent_console();
    let home = Home::configured();
    Some(shim::run_shim(&home, &stem))
}

/// GUI 子系统进程（release 的 windows_subsystem）没有控制台：从终端启动
/// shim 时附加到父进程终端，`java -version` 的输出才能显示出来。
/// 附加失败静默忽略——管道/重定向环境下 std 句柄本就有效。
#[cfg(windows)]
fn attach_parent_console() {
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

/// 启动时把 bin/ 下的 shim 同步为当前二进制：应用更新或旧版写错 shim
/// （如曾把无分发逻辑的 GUI 程序复制为 java.exe）后，无需重新「启用」即自愈。
/// 失败仅告警，不阻塞 GUI 启动。
pub(crate) fn refresh_shims() {
    let home = Home::configured();
    if home.ensure_dirs().is_err() {
        return;
    }
    if let Err(e) = switcher::write_shims(&home) {
        tracing::warn!("同步命令 shim 失败: {e}");
    }
}
