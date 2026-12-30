use super::*;
use crate::window_registry::Workspace;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};

pub(super) fn visual(window: Workspace, cx: &mut TestAppContext) -> VisualTestContext {
    let surface = VisualTestContext::from_window(window.into(), cx);
    surface.simulate_resize(size(px(1350.), px(950.)));
    surface.run_until_parked();
    surface
}

pub(super) fn click(surface: &mut VisualTestContext, selector: &'static str) {
    let at = surface.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center();
    surface.simulate_click(at, Modifiers::default());
    surface.run_until_parked();
}

pub(super) fn context(surface: &mut VisualTestContext, selector: &'static str) {
    let at = surface.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center();
    surface.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    surface.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    surface.run_until_parked();
}

#[gpui::test]
fn window_menu_marks_the_active_document_and_routes_by_live_id(cx: &mut TestAppContext) {
    use crate::window_menu::{ActivateWindow, BringAllToFront};
    use desktop_common::window_requests::{WindowMenu, other_workspaces};

    let store = workspace_setup(cx);
    let task = store.add_task("Final review").unwrap().id;
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let second = cx.update(|cx| WindowRouter::open(Some(fern_core::View::Tomorrow), cx).unwrap());
    let target = FocusedTarget::Task(task);
    let focused = cx.update(|cx| WindowRouter::open_focused(target, cx).unwrap());
    cx.run_until_parked();

    let action = cx.read(|cx| {
        let menu = cx.global::<WindowMenu>();
        assert_eq!(menu.items.len(), 3);
        assert_eq!(menu.active, Some(focused.window_id()));
        assert_eq!(menu.items[2].label, "Window 3 · Final review");
        assert_eq!(other_workspaces(first.window_id(), cx), [menu.items[1].clone()]);

        let window = cx.get_menus().unwrap().into_iter().find(|menu| menu.name == "Window").unwrap();
        let mut entries = Vec::new();
        let mut bring = false;
        for item in window.items {
            if let gpui::OwnedMenuItem::Action { name, action, checked, .. } = item {
                bring |= action.as_any().is::<BringAllToFront>();
                if let Some(id) = action.as_any().downcast_ref::<ActivateWindow>() {
                    entries.push((name, checked, id.clone()));
                }
            }
        }
        assert!(bring);
        assert_eq!(entries.len(), 3);
        assert!(!entries[0].1 && !entries[1].1 && entries[2].1);
        assert_eq!(entries[2].0, menu.items[2].label);
        entries.remove(1).2
    });

    cx.update(|cx| cx.dispatch_action(&action));
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(cx.active_window(), Some(second.into()));
        assert_eq!(cx.global::<WindowMenu>().active, Some(second.window_id()));
    });
    cx.update(|cx| cx.dispatch_action(&BringAllToFront));
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| cx.active_window()), Some(second.into()));

    first.update(cx, |_, window, _| window.activate_window()).unwrap();
    second.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    cx.update(|cx| cx.dispatch_action(&action));
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(cx.active_window(), Some(first.into()));
        assert_eq!(cx.global::<WindowMenu>().items.len(), 2);
        assert!(other_workspaces(first.window_id(), cx).is_empty());
    });
}

#[gpui::test]
fn account_switcher_and_keyboard_search_activate_workspace_and_focused_windows(cx: &mut TestAppContext) {
    use desktop_common::window_requests::WindowMenu;

    let store = workspace_setup(cx);
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut workspace = visual(first, cx);
    let second = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Today, cx).unwrap());
    let mut editor = visual(second, cx);
    first.update(cx, |view, window, cx| {
        window.activate_window();
        view.set_account_menu(true, cx);
    }).unwrap();
    workspace.run_until_parked();
    click(&mut workspace, "account-windows");
    click(&mut workspace, "window-choice-1");
    assert_eq!(cx.read(|cx| cx.active_window()), Some(second.into()));

    editor.simulate_keystrokes("secondary-k");
    editor.simulate_input("Window 1");
    editor.simulate_keystrokes("enter");
    editor.run_until_parked();
    cx.read(|cx| {
        assert_eq!(cx.active_window(), Some(first.into()));
        assert_eq!(cx.global::<WindowMenu>().items.len(), 2);
        assert!(second.read(cx).unwrap().focused.is_some());
    });
    first.update(cx, |view, _, cx| view.set_account_menu(true, cx)).unwrap();
    workspace.run_until_parked();
    click(&mut workspace, "account-windows");
    workspace.simulate_keystrokes("down enter");
    workspace.run_until_parked();
    assert_eq!(cx.read(|cx| cx.active_window()), Some(second.into()));
    first.update(cx, |view, window, cx| view.show_view(fern_core::View::Tomorrow, window, cx)).unwrap();
    workspace.run_until_parked();
    assert_eq!(cx.read(|cx| cx.global::<WindowMenu>().items[0].label.clone()), "Window 1 · Tomorrow");
    cx.update(|cx| cx.set_global(i18n::CurrentLocale(i18n::Locale::De)));
    cx.run_until_parked();
    cx.read(|cx| {
        assert!(cx.global::<WindowMenu>().items[0].label.starts_with("Fenster 1"));
        assert!(cx.get_menus().unwrap().iter().any(|menu| menu.name == "Fenster"));
    });
}

#[gpui::test]
fn plugin_navigation_obeys_each_origin_and_discards_replies_to_closed_windows(cx: &mut TestAppContext) {
    use desktop_common::plugin_bus::PluginSidebarViewSpec;

    let store = workspace_setup(cx);
    let first_task = store.add_task("First destination").unwrap().id;
    let other_task = store.add_task("Second destination").unwrap().id;
    let first = cx.add_window(|window, cx| AppView::new(store, false, window, cx));
    let second = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    second.update(cx, |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    let plugin = Section::Plugin { plugin_id: "shelf".into(), view_id: "list".into() };
    cx.update(|cx| PluginBus::update(cx, |bus| {
        bus.sidebar_views.push(PluginSidebarViewSpec {
            plugin_id: "shelf".into(),
            view_id: "list".into(),
            title: "Reading shelf".into(),
            icon_svg: None,
        });
        for handle in [first, second] {
            bus.push_nav_for(Some(handle.window_id()), PluginNavAction::OpenPluginView {
                plugin_id: "shelf".into(),
                view_id: "list".into(),
            });
        }
    }));
    cx.run_until_parked();
    let panel = |handle: Workspace, cx: &mut TestAppContext| {
        handle.update(cx, |app, _, cx| {
            assert_eq!(app.section, plugin);
            assert_eq!(app.window_title(cx).as_ref(), "Reading shelf");
            app.plugin_views[&("shelf".into(), "list".into())].entity_id()
        }).unwrap()
    };
    let a = panel(first, cx);
    let b = panel(second, cx);
    assert_ne!(a, b);
    cx.update(|cx| PluginBus::update(cx, |bus| {
        bus.push_nav_for(Some(first.window_id()), PluginNavAction::OpenTask(first_task));
    }));
    cx.run_until_parked();
    first.update(cx, |app, window, cx| {
        assert_eq!(app.selected_window_target(window, cx), Some(FocusedTarget::Task(first_task)));
        assert!(app.plugin_views.is_empty());
        assert!(app.prepare_close(window, cx));
        window.remove_window();
    }).unwrap();
    cx.run_until_parked();
    cx.update(|cx| PluginBus::update(cx, |bus| {
        bus.push_nav_for(Some(first.window_id()), PluginNavAction::OpenTask(first_task));
    }));
    cx.run_until_parked();
    assert_eq!(panel(second, cx), b);
    cx.update(|cx| PluginBus::update(cx, |bus| {
        bus.push_nav_for(Some(second.window_id()), PluginNavAction::OpenTask(other_task));
    }));
    cx.run_until_parked();
    second.update(cx, |app, window, cx| {
        assert_eq!(app.selected_window_target(window, cx), Some(FocusedTarget::Task(other_task)));
        assert!(!cx.global::<PluginBus>().has_navigation());
    }).unwrap();
}
