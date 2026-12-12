//! 窗口位置 / 尺寸持久化：对应原版 `tauri-plugin-window-state` 的行为。
//!
//! 状态存在数据目录的 `window.json`，启动时还原窗口大小、位置与最大化；
//! 最大化时同时记下最近一次普通状态的尺寸，还原后不会铺满整个屏幕。

use std::path::PathBuf;

use gpui::{point, px, size, App, Bounds, Pixels, WindowBounds};
use jvm_core::Home;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowState {
    fn path() -> PathBuf {
        Home::configured().root().join("window.json")
    }

    /// 启动时读取；文件缺失、损坏或尺寸异常时返回 `None`，回落到默认居中窗口。
    pub fn load() -> Option<Self> {
        let data = std::fs::read(Self::path()).ok()?;
        let state: Self = serde_json::from_slice(&data).ok()?;
        (state.x.is_finite()
            && state.y.is_finite()
            && state.width >= 900.0
            && state.height >= 620.0)
            .then_some(state)
    }

    /// 落盘（先写临时文件再换名，避免写到一半中断留下坏文件）。
    pub fn save(self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(data) = serde_json::to_vec_pretty(&self) else {
            return;
        };
        let temp = path.with_extension("json.tmp");
        if std::fs::write(&temp, data).is_ok() {
            let _ = std::fs::rename(temp, path);
        }
    }

    pub fn bounds(self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        )
    }

    /// 还原窗口：窗口中心不在任何显示器内（换过显示器）时保持尺寸居中。
    pub fn restore(self, cx: &App) -> WindowBounds {
        let mut bounds = self.bounds();
        let displays = cx.displays();
        // 取不到显示器列表时信任已保存的位置
        let visible = displays.is_empty()
            || displays
                .iter()
                .any(|display| display.bounds().contains(&bounds.center()));
        if !visible {
            bounds = Bounds::centered(None, bounds.size, cx);
        }
        if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }
    }
}
