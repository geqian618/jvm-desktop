//! 加载动画：`.spin` 转圈与下载行里的环形进度。

use std::f64::consts::PI;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, rgb, svg, Animation, AnimationExt, Radians, Styled, Transformation,
};

use crate::theme;

/// 一个旋转的加载圆环：`size` 为外径，`track` / `arc` 是底环与旋转弧的配色。
fn spin(size: f32, track: u32, arc: u32, ring_track: &[u8], ring_arc: &[u8]) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(
            svg()
                .data(ring_track)
                .absolute()
                .size_full()
                .text_color(rgb(track)),
        )
        .child(
            // 0.8s 匀速转一圈；−135° 让四分之一弧居中在顶部
            svg()
                .data(ring_arc)
                .absolute()
                .size_full()
                .text_color(rgb(arc))
                .with_animation(
                    "spinner",
                    Animation::new(Duration::from_millis(800)).repeat(),
                    |svg, delta| {
                        svg.with_transformation(Transformation::rotate(Radians(
                            delta * 2.0 * std::f32::consts::PI - 2.356_194_5,
                        )))
                    },
                ),
        )
}

/// `.spin`：13px 圆环，浅灰底 + 深色四分之一弧。
pub fn spinner() -> gpui::Div {
    spin(13.0, theme::BORDER, theme::BTN, theme::SPIN_TRACK_13, theme::SPIN_ARC_13)
}

/// 「卸载中」按钮里的 11px 红色圆环。
pub fn danger_spinner() -> gpui::Div {
    spin(11.0, 0x59d94848, theme::DANGER, theme::SPIN_TRACK_11, theme::SPIN_ARC_11)
}

/// 下载行的环形进度（半径 8 的周长固定，dashoffset 控制已填充比例）。
pub fn progress_ring(percent: f64) -> gpui::Div {
    let ring_len = 2.0 * PI * 8.0;
    let offset = ring_len * (1.0 - percent.clamp(0.0, 100.0) / 100.0);
    let fill = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><circle cx="10" cy="10" r="8" fill="none" stroke="#000" stroke-width="3" stroke-linecap="round" stroke-dasharray="{ring_len}" stroke-dashoffset="{offset}" transform="rotate(-90 10 10)"/></svg>"##
    );
    div()
        .relative()
        .flex_none()
        .size(px(13.0))
        .child(
            svg()
                .data(theme::RING_TRACK)
                .absolute()
                .size_full()
                .text_color(rgb(theme::BORDER)),
        )
        .child(
            svg()
                .data(fill.as_bytes())
                .absolute()
                .size_full()
                .text_color(rgb(theme::BTN)),
        )
}
