//! 应用入口：日志、shim 自愈、断点清理，然后打开主窗口。

use std::sync::Arc;

use gpui::{
    px, size, App, AppContext, QuitMode, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
};
use gpui_platform::application;
use jvm_core::Home;

use crate::i18n;
use crate::store::Store;
use crate::views::Root;

/// 依赖库里走 `log` 的告警（gpui 的 SVG 解析失败等只走 `log`）转进 tracing，才能落进 jvm.log。
struct LogBridge;

impl log::Log for LogBridge {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            tracing::event!(tracing::Level::WARN, "[{}] {}", record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

static LOG_BRIDGE: LogBridge = LogBridge;

pub fn run() {
    let _ = log::set_logger(&LOG_BRIDGE);
    log::set_max_level(log::LevelFilter::Warn);

    // 文件日志（~/.jvm/logs/jvm.log）先行：shim 同步、下载校验和缺失等
    // tracing 告警都能落盘可查；guard 泄漏给进程生命周期。
    let log_home = Home::configured();
    if let Some(guard) = jvm_core::logging::init(&log_home) {
        std::mem::forget(guard);
    }

    crate::refresh_shims();

    // 清理上次会话遗留的过期下载断点（取消/失败保留的 .part），
    // 启动时不可能有进行中的下载，按 TTL 回收安全。
    let cleanup_home = Home::configured();
    jvm_core::downloader::clean_stale_parts(
        &cleanup_home.downloads(),
        jvm_core::downloader::STALE_PART_TTL,
    );

    let (backend, progress_rx, log_rx) = crate::backend::Backend::new();

    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let store = cx.new(|cx| Store::new(Arc::clone(&backend), progress_rx, log_rx, cx));
            // 设置读到之前的默认语言（同 vue-i18n 的默认 locale）
            cx.set_global(i18n::Locale(false));
            cx.bind_keys(crate::ui::key_bindings());
            // macOS 系统菜单栏与 ⌘Q 等菜单快捷键
            #[cfg(target_os = "macos")]
            crate::menu::init(cx);

            // 还原上次的窗口大小 / 位置 / 最大化状态（同原版的 window-state 插件）
            let window_bounds = match crate::window_state::WindowState::load() {
                Some(state) => state.restore(cx),
                None => WindowBounds::centered(None, size(px(1120.0), px(760.0)), cx),
            };
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(window_bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("JVM Desktop".into()),
                        // 自定义标题栏：客户区铺满整个窗口，标题栏由界面自己画
                        appears_transparent: true,
                        traffic_light_position: None,
                    }),
                    window_min_size: Some(size(px(900.0), px(620.0))),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| Root::new(store, window_bounds, window, cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
