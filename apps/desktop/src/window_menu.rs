//! Only document windows are switchable. Menu actions hold ids, never
//! references to a window that might be closed while the menu is open.

use crate::actions::{CloseWindow, NewWindow, OpenInNewWindow, OpenSettings, Quit};
use crate::window_registry::{WindowRegistry, Workspace};
use crate::{i18n, tray};
use desktop_common::window_requests::{WindowChoice, WindowMenu};
use gpui::{App, Menu, MenuItem, WindowId};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = fern, no_json)]
pub(crate) struct ActivateWindow(pub WindowId);

gpui::actions!(fern, [BringAllToFront]);

pub(crate) fn init(cx: &mut App) {
    cx.set_global(WindowMenu::default());
    cx.on_action(|action: &ActivateWindow, cx| activate(action.0, cx));
    cx.on_action(|_: &BringAllToFront, cx| bring_all(cx));
    cx.observe_global::<WindowRegistry>(|cx| cx.defer(refresh)).detach();
    cx.observe_global::<i18n::CurrentLocale>(|cx| cx.defer(|cx| rebuild(true, cx))).detach();
    install(cx);
}

pub(crate) fn refresh(cx: &mut App) {
    rebuild(false, cx);
}

fn rebuild(locale_changed: bool, cx: &mut App) {
    let mut windows = WindowRegistry::by_recency(cx);
    // Keep item positions stable while focus changes. Numbering also
    // distinguishes two windows showing the same project.
    windows.sort_by_key(|w| w.window_id().as_u64());
    let name = i18n::t(cx).window_menu;
    let items: Vec<_> = windows
        .into_iter()
        .enumerate()
        .filter_map(|(index, handle)| {
            let id = handle.window_id();
            let title = handle.read(cx).ok()?.window_title(cx);
            Some(WindowChoice {
                id,
                label: format!("{name} {} · {title}", index + 1),
                workspace: WindowRegistry::target(id, cx).is_none(),
            })
        })
        .collect();
    let active = cx.active_window().map(|w| w.window_id()).filter(|id| items.iter().any(|item| item.id == *id));
    // Wayland only accepts activation requests with a compositor-granted
    // token. One user action cannot raise an arbitrary stack of surfaces.
    let bring_all = items.len() > 1 && cx.compositor_name() != "Wayland";
    let menu = WindowMenu { items, active, bring_all };
    let previous = cx.global::<WindowMenu>();
    if !locale_changed && *previous == menu {
        return;
    }
    #[cfg(all(target_os = "macos", not(test)))]
    let updated = !locale_changed && macos::update_items(name, previous, &menu);
    cx.set_global(menu);
    #[cfg(all(target_os = "macos", not(test)))]
    if updated {
        return;
    }
    install(cx);
}

fn install(cx: &App) {
    let strings = i18n::t(cx);
    let menu = cx.global::<WindowMenu>();
    let mut items = vec![
        MenuItem::action(strings.new_window, NewWindow),
        MenuItem::action(strings.open_in_new_window, OpenInNewWindow),
        MenuItem::action(strings.close_window, CloseWindow),
    ];
    if menu.bring_all {
        items.extend([MenuItem::separator(), MenuItem::action(strings.bring_all_to_front, BringAllToFront)]);
    }
    if !menu.items.is_empty() {
        items.push(MenuItem::separator());
        items.extend(menu.items.iter().map(|item| {
            MenuItem::action(item.label.clone(), ActivateWindow(item.id)).checked(menu.active == Some(item.id))
        }));
    }
    cx.set_menus([
        Menu::new("Fern").items([
            MenuItem::action(strings.settings, OpenSettings),
            MenuItem::separator(),
            MenuItem::action(strings.tray_quit, Quit),
        ]),
        Menu::new(strings.window_menu).items(items),
    ]);
    #[cfg(all(target_os = "macos", not(test)))]
    macos::use_document_list();
}

#[cfg(all(target_os = "macos", not(test)))]
mod macos {
    use super::WindowMenu;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSControlStateValueOff, NSControlStateValueOn};
    use objc2_foundation::NSString;

    pub(super) fn use_document_list() {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        // GPUI assigns the AppKit windows-menu role only for the literal
        // English title "Window". Keep the native submenu in the menu bar,
        // with Fern's document list in every locale, including English.
        if app.windowsMenu().is_some() {
            for window in app.windows().iter() {
                app.removeWindowsItem(&window);
            }
            app.setWindowsMenu(None);
        }
    }

    pub(super) fn update_items(name: &str, previous: &WindowMenu, next: &WindowMenu) -> bool {
        // GPUI retains native action tags for the life of the process.
        // Reuse them for title changes and activation of an existing window.
        if previous.bring_all != next.bring_all
            || !previous.items.iter().map(|w| w.id).eq(next.items.iter().map(|w| w.id))
        {
            return false;
        }
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let Some(menu) = NSApplication::sharedApplication(mtm)
            .mainMenu()
            .and_then(|bar| bar.itemWithTitle(&NSString::from_str(name)))
            .and_then(|item| item.submenu())
        else {
            return false;
        };
        for (old, new) in previous.items.iter().zip(&next.items) {
            let checked = next.active == Some(new.id);
            if old.label == new.label && checked == (previous.active == Some(old.id)) {
                continue;
            }
            let Some(item) = menu.itemWithTitle(&NSString::from_str(&old.label)) else { return false };
            item.setTitle(&NSString::from_str(&new.label));
            item.setState(if checked { NSControlStateValueOn } else { NSControlStateValueOff });
        }
        true
    }
}

fn raise(handle: Workspace, cx: &mut App) {
    let _ = handle.update(cx, |_, window, _| {
        tray::restore_window(window);
        window.activate_window();
    });
}

pub(crate) fn activate(id: WindowId, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(handle) = WindowRegistry::document(id, cx) {
            raise(handle, cx);
        }
    });
}

pub(crate) fn bring_all(cx: &mut App) {
    cx.defer(|cx| {
        if cx.global::<WindowMenu>().bring_all {
            let handles = WindowRegistry::by_recency(cx);
            for handle in handles.iter().rev().copied() {
                raise(handle, cx);
            }
            #[cfg(target_os = "linux")]
            if cx.compositor_name() == "X11"
                && let Some(front) = handles.first()
            {
                // Re-mapping a minimized peer can focus it asynchronously,
                // after the window manager processed our first activation.
                let _ = front.update(cx, |_, window, _| {
                    window.on_next_frame(|window, _| window.activate_window());
                    window.refresh();
                });
            }
        }
    });
}
