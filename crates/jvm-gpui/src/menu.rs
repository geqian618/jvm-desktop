//! macOS 原生菜单：对应旧版 Tauri 在 macOS 上自动挂载的默认菜单。
//!
//! 菜单文案与旧版一致使用英文（系统菜单栏本来就不跟随应用内语言），
//! 子菜单 "Window" 的名字不能改——gpui 的 macOS 后端按这个名字把它
//! 注册成系统窗口菜单。Windows / Linux 没有系统菜单栏，不调用这里的初始化。

use gpui::{
    actions, App, Context, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, Window,
};

use crate::ui::{Copy, Cut, Paste, SelectAll};
use crate::views::Root;

actions!(
    app_menu,
    [
        About,
        Hide,
        HideOthers,
        Quit,
        CloseWindow,
        Minimize,
        Maximize,
        ToggleFullScreen,
        Undo,
        Redo
    ]
);

/// 启动时调用一次：注册菜单动作与快捷键（⌘Q / ⌘W / ⌘M / ⌃⌘F 等）。
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("shift-cmd-z", Redo, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &About, cx| with_root(cx, |root, cx| root.show_about(cx)));
    cx.on_action(|_: &CloseWindow, cx| {
        with_window(cx, |window| window.remove_window())
    });
    cx.on_action(|_: &Minimize, cx| {
        with_window(cx, |window| window.minimize_window())
    });
    cx.on_action(|_: &Maximize, cx| {
        with_window(cx, |window| window.zoom_window())
    });
    cx.on_action(|_: &ToggleFullScreen, cx| {
        with_window(cx, |window| window.toggle_fullscreen())
    });
}

/// 挂上系统菜单栏。窗口创建后调用（菜单项的快捷键提示来自已有的按键绑定）。
pub fn set_menus(cx: &mut App) {
    cx.set_menus(menus());
}

/// 应用 / 文件 / 编辑 / 显示 / 窗口 / 帮助。
fn menus() -> Vec<Menu> {
    vec![
        Menu::new("JVM Desktop").items([
            MenuItem::action("About JVM Desktop", About),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide JVM Desktop", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::separator(),
            MenuItem::action("Quit JVM Desktop", Quit),
        ]),
        Menu::new("File").items([MenuItem::action("Close Window", CloseWindow)]),
        // 撤销 / 重做沿用系统 Edit 菜单的位置，但输入框尚未实现撤销历史，
        // 没有对应处理器时由系统自动置灰。
        Menu::new("Edit").items([
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([MenuItem::action("Enter Full Screen", ToggleFullScreen)]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Maximize", Maximize),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Help"),
    ]
}

/// 对当前窗口执行动作（没有窗口时静默忽略）。
fn with_window(cx: &mut App, f: impl FnOnce(&mut Window)) {
    if let Some(handle) = cx.active_window() {
        let _ = handle.update(cx, |_, window, _| f(window));
    }
}

/// 对窗口根视图执行动作。
fn with_root(cx: &mut App, f: impl FnOnce(&mut Root, &mut Context<Root>)) {
    let Some(handle) = cx
        .active_window()
        .and_then(|handle| handle.downcast::<Root>())
    else {
        return;
    };
    let _ = handle.update(cx, |root, _, cx| f(root, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_names(menu: &Menu) -> Vec<&str> {
        menu.items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.as_ref()),
                MenuItem::Submenu(menu) => Some(menu.name.as_ref()),
                MenuItem::SystemMenu(os_menu) => Some(os_menu.name.as_ref()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn menu_matches_the_old_tauri_default() {
        let menus = menus();
        let names: Vec<&str> = menus.iter().map(|menu| menu.name.as_ref()).collect();
        assert_eq!(
            names,
            ["JVM Desktop", "File", "Edit", "View", "Window", "Help"]
        );
        // macOS 后端按 "Window" 这个名字注册系统窗口菜单，不能翻译
        assert_eq!(names[4], "Window");
        assert_eq!(item_names(&menus[1]), ["Close Window"]);
        assert_eq!(
            item_names(&menus[2]),
            ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"]
        );
        assert_eq!(
            item_names(&menus[0]),
            [
                "About JVM Desktop",
                "Services",
                "Hide JVM Desktop",
                "Hide Others",
                "Quit JVM Desktop"
            ]
        );
    }
}
