//! 设计变量与文字度量：与前端 `src/style.css` 的 CSS 变量一一对应。
//!
//! 行高来自 CSS `line-height: normal` 在 200% 缩放下的实测值（浏览器把字体的
//! 上沿、下沿各自取整到设备像素再相加），控件高度全部由它推出。

use gpui::{px, Font, FontFeatures, FontStyle, FontWeight, Pixels, TextRun, Window};

pub const BG: u32 = 0xffffff;
pub const BG2: u32 = 0xf7f8fa;
pub const BORDER: u32 = 0xebedf0;
pub const BORDER_STRONG: u32 = 0xe0e3e8;
pub const TEXT: u32 = 0x1f2329;
pub const TEXT2: u32 = 0x8f959e;
pub const BTN: u32 = 0x17191c;
pub const BTN_HOVER: u32 = 0x2a2e33;
pub const DANGER: u32 = 0xd94848;
pub const DANGER_HOVER: u32 = 0xc23c3c;
pub const OK: u32 = 0x1d9a6c;
pub const ACCENT: u32 = 0x2f6fed;
pub const WARN: u32 = 0xe6a23c;
/// 表格行之间的分隔线（比页面边框更浅）。
pub const ROW_BORDER: u32 = 0xf2f3f5;
/// 滚动条滑块、开关轨道、单选圆点的灰。
pub const THUMB: u32 = 0xc9cdd4;
pub const THUMB_HOVER: u32 = 0xb0b6bf;

pub const RADIUS: f32 = 6.0;

// 字体栈沿用前端的 CSS：`"Segoe UI", "PingFang SC", "Microsoft YaHei", "Helvetica Neue",
// Arial, sans-serif` 与 `Consolas, "Courier New", monospace`。gpui 只接受单一字族，
// 这里按平台取栈里第一个可用的字体（Linux 上 fontconfig 会把 Arial / Courier New
// 别名到 Liberation 系列）。
#[cfg(target_os = "windows")]
pub const FONT_UI: &str = "Segoe UI";
#[cfg(target_os = "macos")]
pub const FONT_UI: &str = "PingFang SC";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const FONT_UI: &str = "Arial";

#[cfg(target_os = "windows")]
pub const FONT_MONO: &str = "Consolas";
#[cfg(not(target_os = "windows"))]
pub const FONT_MONO: &str = "Courier New";

/// 键盘焦点环：系统强调色的 2px 外圈（对应原生控件的 `:focus-visible` 轮廓，不占布局）。
pub fn focus_ring() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color: gpui::rgba(0x2f6fed66).into(),
        offset: gpui::point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(2.0),
        inset: false,
    }]
}

/// 正文（Segoe UI）在 `line-height: normal` 下的行盒高度。
pub fn line_height(size: f32) -> Pixels {
    px(match size {
        10.0 => 13.5,
        11.0 => 15.0,
        12.0 => 16.0,
        12.5 => 16.5,
        13.0 => 17.5,
        13.5 => 18.0,
        14.0 => 18.5,
        15.0 => 20.0,
        16.0 => 21.5,
        17.0 => 23.0,
        // shortcut: 其余字号按 1.33 倍取整到半像素，其他缩放比例下最多差 0.5px
        other => (other * 1.33 * 2.0).round() / 2.0,
    })
}

/// 等宽（Consolas）在 `line-height: normal` 下的行盒高度。
pub fn mono_line_height(size: f32) -> Pixels {
    px(match size {
        11.0 => 13.0,
        12.0 => 14.0,
        12.5 => 14.5,
        13.0 => 15.5,
        other => (other * 1.19 * 2.0).round() / 2.0,
    })
}

/// 项目统一的文字样式：字号 + 对应的默认行高（等宽字体沿用 `.mono` 的 12px）。
pub trait TextExt: gpui::Styled + Sized {
    fn text(self, size: f32) -> Self {
        self.text_size(px(size)).line_height(line_height(size))
    }

    fn mono(self, size: f32) -> Self {
        self.font_family(FONT_MONO)
            .text_size(px(size))
            .line_height(mono_line_height(size))
    }
}

impl<T: gpui::Styled> TextExt for T {}

/// 单行文字的排版宽度（表格自动列宽需要，对应浏览器的 max-content）。
pub fn text_width(window: &Window, text: &str, mono: bool, weight: FontWeight, size: f32) -> Pixels {
    if text.is_empty() {
        return px(0.0);
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            family: if mono { FONT_MONO } else { FONT_UI }.into(),
            weight,
            style: FontStyle::Normal,
            features: FontFeatures::default(),
            fallbacks: None,
        },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text.into(), px(size), &[run], None).width
}

/// 内联 SVG 图标：`$body` 取自前端模板里的 path/rect/circle，颜色由 `text_color` 决定。
macro_rules! icon {
    ($view:literal, $body:expr) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 "##,
            $view,
            " ",
            $view,
            r##"">"##,
            $body,
            "</svg>"
        )
        .as_bytes()
    };
}

/// 标题栏窗口按钮（10×10）：最小化 / 最大化 / 还原 / 关闭。
pub const WIN_MIN: &[u8] = icon!("10", r##"<path d="M1 5h8" fill="none" stroke="#000" stroke-width="1"/>"##);
pub const WIN_MAX: &[u8] = icon!("10", r##"<rect x="1.5" y="1.5" width="7" height="7" fill="none" stroke="#000"/>"##);
pub const WIN_RESTORE: &[u8] = icon!(
    "10",
    r##"<rect x="1.5" y="3.5" width="5" height="5" fill="none" stroke="#000"/><path d="M3.5 3.5V1.5h5v5h-2" fill="none" stroke="#000"/>"##
);

pub const WIN_CLOSE: &[u8] = icon!(
    "10",
    r##"<path d="M1.5 1.5l7 7M8.5 1.5l-7 7" fill="none" stroke="#000"/>"##
);

/// 「已安装 / 当前」状态徽章里的对勾圆圈（16×16 视图）。
pub const BADGE_CHECK: &[u8] = icon!(
    "16",
    r##"<circle cx="8" cy="8" r="6.6" fill="none" stroke="#000" stroke-width="1.4"/><path d="M5.1 8.3l2 2 3.8-4.4" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>"##
);

/// 弹窗类型图标（16×16 视图）：警告 / 错误 / 提示。
pub const ALERT_WARNING: &[u8] = icon!(
    "16",
    r##"<path d="M8 2.6 14.3 13.2H1.7L8 2.6Z" fill="none" stroke="#000" stroke-width="1.4" stroke-linejoin="round"/><path d="M8 6.4v3.1" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round"/><circle cx="8" cy="11.3" r="0.9" fill="#000"/>"##
);
pub const ALERT_ERROR: &[u8] = icon!(
    "16",
    r##"<circle cx="8" cy="8" r="6.4" fill="none" stroke="#000" stroke-width="1.4"/><path d="M5.9 5.9l4.2 4.2M10.1 5.9 5.9 10.1" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round"/>"##
);
pub const ALERT_INFO: &[u8] = icon!(
    "16",
    r##"<circle cx="8" cy="8" r="6.4" fill="none" stroke="#000" stroke-width="1.4"/><circle cx="8" cy="5.2" r="0.9" fill="#000"/><path d="M8 7.4v3.4" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round"/>"##
);

/// 「已保存」轻提示的对勾图标（24×24 视图）：实心圆 + 白色对勾，两色分别绘制。
pub const TOAST_CIRCLE: &[u8] = icon!("24", r##"<circle cx="12" cy="12" r="10" fill="#000"/>"##);
pub const TOAST_CHECK: &[u8] = icon!(
    "24",
    r##"<path d="M7.5 12.5l3 3 6-6.5" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"##
);

/// 加载圆环（`.spin`）：完整圆环做底 + 四分之一圆弧旋转。SVG 圆弧从 3 点钟方向
/// 顺时针起画，四分之一段占 0°–90°，旋转 −135° 后居中在顶部（对应 CSS 的 border-top）。
/// `.spin` 13px 的底环与旋转弧。
pub const SPIN_TRACK_13: &[u8] = icon!(
    "13",
    r##"<circle cx="6.5" cy="6.5" r="5.5" fill="none" stroke="#000" stroke-width="2"/>"##
);
pub const SPIN_ARC_13: &[u8] = icon!(
    "13",
    r##"<circle cx="6.5" cy="6.5" r="5.5" fill="none" stroke="#000" stroke-width="2" stroke-dasharray="8.6394 34.5575"/>"##
);

/// 「卸载中」按钮里的 11px 圆环。
pub const SPIN_TRACK_11: &[u8] = icon!(
    "11",
    r##"<circle cx="5.5" cy="5.5" r="4.5" fill="none" stroke="#000" stroke-width="2"/>"##
);
pub const SPIN_ARC_11: &[u8] = icon!(
    "11",
    r##"<circle cx="5.5" cy="5.5" r="4.5" fill="none" stroke="#000" stroke-width="2" stroke-dasharray="7.0686 28.2743"/>"##
);

/// 下拉框自绘箭头（视图 10×6）：`M1 1l4 4 4-4`，1.5px 圆头线。
/// 不能用 `icon!` 宏——它生成的是正方形 viewBox，10×6 的图标会被等比缩小
/// 并在 10×6 的显示框里垂直偏上。
pub const SELECT_ARROW: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 6"><path d="M1 1l4 4 4-4" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

/// 数据源条目的展开箭头：CSS 里是 7px 方块转 ±45° 后的两条边，外接框 9.9×9.9。
/// 收起（转 −45°）指右，展开（转 45°）指下。
pub const CARET_RIGHT: &[u8] = icon!("10", r##"<path d="M5 0.5L9.5 5 5 9.5" fill="none" stroke="#000" stroke-width="1.5"/>"##);
pub const CARET_DOWN: &[u8] = icon!("10", r##"<path d="M0.5 3.5L5 8 9.5 3.5" fill="none" stroke="#000" stroke-width="1.5"/>"##);

/// 下载行环形进度的底环（视图 20，半径 8，线宽 3）。
pub const RING_TRACK: &[u8] = icon!(
    "20",
    r##"<circle cx="10" cy="10" r="8" fill="none" stroke="#000" stroke-width="3"/>"##
);
