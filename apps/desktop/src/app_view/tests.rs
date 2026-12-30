use super::*;
use super::chrome::reorder_visible_rail_items;
use crate::actions::{CloseWindow, Quit};
use crate::sync_loop::format_sync_error;
use crate::reminders::{Notice, Target};
use desktop_common::plugin_bus::PluginNavAction;

mod focused;
mod session;
mod transfer;
mod windows;

fn builtins_of(items: &[RailItemId]) -> Vec<fern_core::RailSection> {
    items
        .iter()
        .filter_map(|item| match item {
            RailItemId::BuiltIn(section) => Some(*section),
            RailItemId::Plugin { .. } => None,
        })
        .collect()
}

#[gpui::test]
fn update_notification_opens_the_installed_notes_without_an_updater(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    ReleaseNotes::new(release_notes::CURRENT_VERSION, "https://example.com/fern", "- Cached release changes.")
        .cache_for_restart(&store)
        .unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));

    cx.simulate_resize(gpui::size(px(900.), px(400.)));
    let bell = cx.debug_bounds("notification-bell").unwrap();
    let notice = cx.debug_bounds("update-notice").unwrap();
    let button = cx.debug_bounds("updated-whats-new").unwrap();
    assert!(notice.left() >= bell.right());
    assert_eq!(notice.bottom(), bell.bottom());
    assert!(notice.top() >= cx.update(|window, cx| title_bar::height(window, cx)) && notice.bottom() <= px(400.));
    assert!(cx.update(|_, cx| WindowRegistry::settings(cx).is_none()));
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    let settings_window = cx.update(|_, cx| {
        assert!(app.read(cx).update_notice.is_none());
        WindowRegistry::settings(cx).unwrap()
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    assert!(settings_cx.debug_bounds("release-notes-page").is_some());
}

#[gpui::test]
fn settings_shortcut_opens_the_cloud_mcp_guide_without_enabling_sync(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), true, window, cx));
    cx.simulate_keystrokes("secondary-,");
    let handle = cx.update(|_, cx| WindowRegistry::settings(cx).unwrap());
    let mut settings = gpui::VisualTestContext::from_window(handle.into(), cx);
    let nav = settings.debug_bounds("settings-sync").unwrap();
    settings.simulate_click(nav.center(), gpui::Modifiers::default());
    assert!(settings.debug_bounds("cloud-mcp-scope").is_some());
    assert!(settings.debug_bounds("cloud-mcp-address").is_none());

    // Move past the existing account button, then exercise reverse tab order and activation.
    settings.simulate_keystrokes("tab tab enter");
    settings.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    assert!(settings.debug_bounds("cloud-mcp-steps").is_some());
    settings.simulate_keystrokes("tab shift-tab space");
    settings.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("space").unwrap(),
    });
    assert!(settings.debug_bounds("cloud-mcp-steps").is_none());
    settings.simulate_keystrokes("escape");
    cx.update(|_, cx| assert!(WindowRegistry::settings(cx).is_none()));
    assert!(store.cloud_meta().unwrap().is_none());
    assert_eq!(store.sync_mode().unwrap(), fern_core::sync::SyncMode::Off);
}

#[gpui::test]
fn escape_dismisses_focused_ui_and_keeps_the_main_view(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(!app.read(cx).todo.focus_handle(cx).is_focused(window)));

    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert!(WindowRegistry::settings(cx).is_none());
        assert_eq!(cx.windows().len(), 1);
    });
    cx.simulate_keystrokes("escape escape");
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::Tasks);
        assert!(WindowRegistry::settings(cx).is_none());
    });
}

#[gpui::test]
fn user_escape_minimize_respects_text_inputs_and_transient_ui(cx: &mut gpui::TestAppContext) {
    let user_keymap = r#"[{"context": "Workspace && !TextInput", "bindings": {"escape": "fern::MinimizeWindow"}}]"#;
    cx.update(|cx| {
        theme::init(cx);
        let errors = crate::keymap::load_with_user(&assets::Assets, Some(user_keymap), cx).unwrap();
        assert!(errors.is_empty(), "keymap errors: {errors:?}");
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));

    // 1. Focus is initially in quick-add TextInput: Esc blurs to task list without minimizing.
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        assert!(!app.read(cx).todo.focus_handle(cx).is_focused(window));
        assert_eq!(app.read(cx).minimized_count, 0);
    });

    // 2. When a transient overlay (notices popover) is open, Esc closes it instead of minimizing.
    cx.update(|_, cx| app.update(cx, |app, cx| app.set_notices_open(true, cx)));
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert!(!app.read(cx).notices_open);
        assert_eq!(app.read(cx).minimized_count, 0);
    });

    // 3. When no TextInput or transient UI is active, Esc triggers MinimizeWindow.
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert_eq!(app.read(cx).minimized_count, 1));
}

#[gpui::test]
fn switching_modules_finishes_the_calendar_draft_and_keeps_the_destination_focus(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut app = AppView::new(store.clone(), true, window, cx);
        app.select(Section::Calendar, window, cx);
        app
    });
    cx.simulate_resize(gpui::size(px(1200.), px(650.)));
    let modifiers = gpui::Modifiers::default();
    let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
    cx.simulate_click(add, modifiers);
    cx.simulate_input("Save before switching modules");
    let date = cx.debug_bounds("task-detail-due-date").unwrap().center();
    cx.simulate_click(date, modifiers);
    assert!(cx.debug_bounds("due-popup-ok").is_some());

    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Matrix, window, cx))));

    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    assert!(cx.debug_bounds("matrix-header-menu-trigger").is_some());
    cx.update(|window, cx| assert!(app.read(cx).matrix.focus_handle(cx).is_focused(window)));
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Save before switching modules");
}

#[gpui::test]
fn window_close_and_quit_finish_the_calendar_draft(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut app = AppView::new(store.clone(), true, window, cx);
        app.select(Section::Calendar, window, cx);
        app
    });
    cx.simulate_resize(gpui::size(px(1200.), px(650.)));

    for (index, (title, action)) in [
        ("Native close", None),
        ("Quit action", Some(Box::new(Quit) as Box<dyn gpui::Action>)),
        ("Close action", Some(Box::new(CloseWindow) as Box<dyn gpui::Action>)),
    ].into_iter().enumerate() {
        let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
        cx.simulate_click(add, gpui::Modifiers::default());
        cx.simulate_input(title);
        assert_eq!(store.tasks().unwrap().len(), index);

        if let Some(action) = action {
            cx.update(|window, cx| window.dispatch_action(action, cx));
        } else {
            assert!(cx.simulate_close());
        }

        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), index + 1);
        assert!(tasks.iter().any(|task| task.title == title));
    }
}

#[gpui::test]
fn tray_quit_finishes_the_calendar_draft(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut app = AppView::new(store.clone(), true, window, cx);
        app.select(Section::Calendar, window, cx);
        app
    });
    let (tx, rx) = futures::channel::mpsc::unbounded();
    cx.update(|_, cx| {
        crate::tray::connect(rx, store.clone(), cx);
    });
    cx.simulate_resize(gpui::size(px(1200.), px(650.)));

    let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
    cx.simulate_click(add, gpui::Modifiers::default());
    cx.simulate_input("Tray quit");
    assert!(store.tasks().unwrap().is_empty());

    tx.unbounded_send(crate::tray::TrayAction::Quit).unwrap();
    cx.run_until_parked();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Tray quit");
}

#[gpui::test]
fn settings_scroll_below_the_header_in_a_short_window(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, TouchPhase, point, size};

    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));
    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_resize(size(px(900.), px(400.)));
    settings_window.update(&mut settings_cx, |settings, _, cx| {
        settings.set_page(settings_window::Page::More, cx);
    }).unwrap();
    let header = settings_cx.debug_bounds("settings-header").unwrap();
    let page = settings_cx.debug_bounds("settings-page").unwrap();
    let language = settings_cx.debug_bounds("settings-language").unwrap();
    assert_eq!(header.top(), px(0.));
    assert_eq!(page.top(), header.bottom());
    assert!(page.bottom() <= px(400.));
    assert!(language.top() >= page.top());

    let position = page.center();
    let modifiers = Modifiers::default();
    settings_cx.simulate_mouse_move(position, None, modifiers);
    settings_cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-160.))),
        modifiers,
        touch_phase: TouchPhase::Moved,
    });
    assert!(settings_cx.debug_bounds("settings-language").unwrap().top() < language.top());
    assert_eq!(settings_cx.debug_bounds("settings-header"), Some(header));

    for page in [settings_window::Page::SmartList, settings_window::Page::More] {
        settings_window.update(&mut settings_cx, |settings, _, cx| settings.set_page(page, cx)).unwrap();
    }
    assert_eq!(settings_cx.debug_bounds("settings-language"), Some(language));
}

#[gpui::test]
fn settings_window_is_separate_single_instance_and_updates_workspace_live(app_cx: &mut gpui::TestAppContext) {
    app_cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = app_cx.add_window_view(|window, cx| AppView::new(store.clone(), true, window, cx));

    let first = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    cx.update(|_, cx| assert_eq!(cx.windows().len(), 2));
    assert!(cx.debug_bounds("settings-header").is_none(), "settings must not render inside the main window");

    // Opening settings again reuses the existing window instead of spawning a second one.
    let second = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    assert_eq!(first, second);
    cx.update(|_, cx| assert_eq!(cx.windows().len(), 2));

    // Changing a feature in the separate Settings window updates the main window live while
    // keeping Settings open.
    let mut settings_cx = gpui::VisualTestContext::from_window(first.into(), cx);
    first.update(&mut settings_cx, |settings, _, cx| {
        settings.set_page(settings_window::Page::Features, cx);
    }).unwrap();
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    let calendar_toggle = settings_cx.debug_bounds("settings-feature-0").unwrap();
    settings_cx.simulate_click(calendar_toggle.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert!(!app.read(cx).features.calendar);
        assert_eq!(app.read(cx).section, Section::Tasks);
        assert!(WindowRegistry::settings(cx).is_some());
        assert_eq!(cx.windows().len(), 2);
    });

    // Clicking Shortcuts in Settings switches to Page::Shortcuts inside the Settings window.
    let shortcuts_item = settings_cx.debug_bounds("settings-shortcuts").unwrap();
    settings_cx.simulate_click(shortcuts_item.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert!(WindowRegistry::settings(cx).is_some());
        assert_eq!(cx.windows().len(), 2);
        let page = first.read_with(cx, |settings, _| settings.current_page()).unwrap();
        assert_eq!(page, settings_window::Page::Shortcuts);
    });
    assert!(settings_cx.debug_bounds("settings-shortcuts-page").is_some());

    // Closing Settings via native close clears the singleton handle.
    assert!(settings_cx.simulate_close());
    // `simulate_close` only runs `on_window_should_close`; mirror the OS removing the window.
    first.update(&mut settings_cx, |_, window, _| window.remove_window()).unwrap();
    cx.update(|_, cx| {
        assert!(WindowRegistry::settings(cx).is_none());
        assert_eq!(cx.windows().len(), 1);
    });

    // ShowShortcuts opens Settings directly on Page::Shortcuts.
    let shortcuts_win = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Shortcuts, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    cx.update(|_, cx| {
        let page = shortcuts_win.read_with(cx, |settings, _| settings.current_page()).unwrap();
        assert_eq!(page, settings_window::Page::Shortcuts);
    });
    let mut reopened_cx = gpui::VisualTestContext::from_window(shortcuts_win.into(), cx);
    assert!(reopened_cx.simulate_close());
    shortcuts_win.update(&mut reopened_cx, |_, window, _| window.remove_window()).unwrap();
    cx.update(|_, cx| {
        assert!(WindowRegistry::settings(cx).is_none());
        assert_eq!(cx.windows().len(), 1);
    });

    // Settings belongs to the profile. Only application exit closes it.
    cx.update(|window, cx| app.update(cx, |app, cx| app.open_settings(None, window, cx)));
    cx.update(|_, cx| {
        assert!(WindowRegistry::settings(cx).is_some());
        assert_eq!(cx.windows().len(), 2);
    });
    let workspace = cx.window_handle().downcast::<AppView>().unwrap();
    assert!(cx.simulate_close());
    workspace.update(app_cx, |_, window, _| window.remove_window()).unwrap();
    app_cx.run_until_parked();
    app_cx.update(|cx| {
        assert!(WindowRegistry::mru(cx).is_none());
        assert_eq!(WindowRegistry::settings(cx).is_some(), cfg!(target_os = "macos"));
        assert_eq!(cx.windows().len(), usize::from(cfg!(target_os = "macos")));
    });
}

#[gpui::test]
fn title_bar_overlays_full_height_columns_above_header_controls(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Check merged title bar").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.update(|_, cx| {
        let todo = app.read(cx).todo.clone();
        todo.update(cx, |todo, cx| todo.select(task.id, cx));
    });

    let bar = cx.debug_bounds("title-bar").unwrap();
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    let lists = cx.debug_bounds("lists-column").unwrap();
    let sort = cx.debug_bounds("task-sort-menu-trigger").unwrap();
    let priority = cx.debug_bounds("task-detail-priority").unwrap();
    assert_eq!(bar.top(), px(0.));
    assert_eq!(bar.bottom(), cx.update(|window, cx| title_bar::height(window, cx)));
    assert_eq!(sidebar.top(), px(0.));
    assert_eq!(sidebar.bottom(), px(700.));
    assert_eq!(lists.top(), px(0.));
    assert_eq!(lists.bottom(), px(700.));
    assert!(sort.top() >= bar.bottom());
    assert!(priority.top() >= bar.bottom());

    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    let more = cx.debug_bounds("calendar-more-button").unwrap();
    assert!(more.top() >= bar.bottom());

    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Matrix, window, cx))));
    let matrix_more = cx.debug_bounds("matrix-header-menu-trigger").unwrap();
    assert!(matrix_more.top() >= bar.bottom());
}

#[gpui::test]
fn sidebar_rail_drag_reorders_navigation_icons(cx: &mut gpui::TestAppContext) {
    use fern_core::RailSection;
    use gpui::{Modifiers, MouseButton, point, size};

    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), true, window, cx));
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.run_until_parked();

    let modifiers = Modifiers::default();

    // Normal click switches sections.
    let habits = cx.debug_bounds("section-habits").unwrap();
    cx.simulate_click(habits.center(), modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Habits));

    // Drag Calendar up onto Tasks through multiple incremental steps: icons reorder LIVE while
    // dragging, never stick after the initial threshold step, and releasing even far outside
    // the narrow 50 px rail still commits without switching sections.
    let cal = cx.debug_bounds("section-calendar").unwrap();
    let tasks = cx.debug_bounds("section-tasks").unwrap();
    cx.simulate_mouse_move(cal.center(), None, modifiers);
    cx.simulate_mouse_down(cal.center(), MouseButton::Left, modifiers);
    for dy in [5., 12., 25.] {
        cx.simulate_mouse_move(
            point(cal.center().x, cal.center().y - px(dy)),
            Some(MouseButton::Left),
            modifiers,
        );
        cx.run_until_parked();
    }
    let lifted_over_tasks = point(tasks.center().x + px(120.), tasks.center().y);
    cx.simulate_mouse_move(lifted_over_tasks, Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("section-calendar").unwrap().top() < cx.debug_bounds("section-tasks").unwrap().top(),
        "neighbors slide live before MouseUp"
    );
    cx.simulate_mouse_up(lifted_over_tasks, MouseButton::Left, modifiers);
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::Habits, "dragging does not switch active section");
        let builtins = builtins_of(&app.read(cx).rail_items);
        assert_eq!(builtins[0], RailSection::Calendar);
        assert_eq!(builtins[1], RailSection::Tasks);
    });
    assert_eq!(store.preferences().unwrap().rail_order[0], RailSection::Calendar);

    // Escape cancels an in-progress drag and restores the previous order.
    let cal = cx.debug_bounds("section-calendar").unwrap();
    cx.simulate_mouse_move(cal.center(), None, modifiers);
    cx.simulate_mouse_down(cal.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(cal.center().x, cal.center().y + px(8.)), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.simulate_mouse_move(point(cal.center().x, cal.center().y + px(120.)), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| assert_ne!(builtins_of(&app.read(cx).rail_items)[0], RailSection::Calendar));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).dragging_rail.is_none());
        assert_eq!(builtins_of(&app.read(cx).rail_items)[0], RailSection::Calendar);
    });
}

#[gpui::test]
fn cancelling_completion_from_a_reminder_keeps_the_alert_and_original_task(cx: &mut gpui::TestAppContext) {
    use crate::reminders::{NoticeAction, Reply};
    use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
    use std::sync::Arc;

    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Keep the reminder").unwrap();
    let notice = Notice {
        target: Target::Task(task.id),
        title: task.title.clone(),
        at: chrono::Local::now().naive_local(),
        constant: false,
        has_goal: false,
    };
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.update(|window, cx| {
        PluginHooksGlobal::set_global(PluginHooksGlobal::new(
            Arc::new(|_| Ok(Decision::Allow)),
            Arc::new(|_| Ok(Decision::Cancel(String::new()))),
            Arc::new(|_| Ok(Decision::Allow)),
        ), cx);
        app.update(cx, |app, cx| {
            app.reminders.update(cx, |alerts, cx| alerts.push_active_alerts(vec![notice.clone()], cx));
            app.reminders.update(cx, |alerts, cx| alerts.add_notices(vec![notice.clone()], cx));
            app.answer_notice(&notice, Reply::Action(NoticeAction::Complete), window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).reminders.read(cx).has_active_alert(notice.target));
        assert!(app.read(cx).reminders.read(cx).notices.items.contains(&notice));
    });
    assert_eq!(store.task(task.id).unwrap(), Some(task));
}

#[gpui::test]
fn active_alert_banner_snoozes_and_completes_task(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let t1 = store.add_task("Call bank").unwrap();
    let t2 = store.add_task("Pay rent").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), true, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    let at = chrono::Local::now().naive_local();
    cx.update(|_, cx| {
        app.read(cx).reminders.clone().update(cx, |app, cx| {
            app.push_active_alerts(
                vec![Notice { target: Target::Task(t1.id), title: t1.title.clone(), at, constant: true, has_goal: false }],
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("active-reminder-alerts").is_some());

    // Click "Snooze 5m" on active alert card -> sets snoozed_until and removes card.
    let snooze_5m = cx.debug_bounds("alert-0-snooze-5m").unwrap().center();
    cx.simulate_click(snooze_5m, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.task(t1.id).unwrap().unwrap().snoozed_until.is_some());
    assert!(cx.debug_bounds("active-reminder-alerts").is_none());

    // Push second alert -> click "Done" -> marks task completed and removes card.
    cx.update(|_, cx| {
        app.read(cx).reminders.clone().update(cx, |app, cx| {
            app.push_active_alerts(
                vec![Notice { target: Target::Task(t2.id), title: t2.title.clone(), at, constant: false, has_goal: false }],
                cx,
            );
        });
    });
    cx.run_until_parked();
    let complete = cx.debug_bounds("alert-0-complete").unwrap().center();
    cx.simulate_click(complete, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.task(t2.id).unwrap().unwrap().is_completed());
    assert!(cx.debug_bounds("active-reminder-alerts").is_none());
}

#[gpui::test]
fn tray_focus_starts_pomo_and_stopwatch_without_switching_section(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    // Starting Pomo from tray starts a countdown timer while keeping the main section unchanged.
    cx.update(|_, cx| AppRuntime::start_focus_from_tray(false, cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = app.read(cx);
        assert_eq!(view.section, Section::Tasks);
        let now = chrono::Local::now().timestamp_millis();
        let (_, _, running, paused) = view.timer.read(cx).clock_state(now, i18n::t(cx));
        assert!(running);
        assert!(!paused);
    });

    // Starting Stopwatch switches the timer to stopwatch mode and runs it.
    cx.update(|_, cx| AppRuntime::start_focus_from_tray(true, cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = app.read(cx);
        assert_eq!(view.section, Section::Tasks);
        let now = chrono::Local::now().timestamp_millis();
        let (clock, _, running, paused) = view.timer.read(cx).clock_state(now, i18n::t(cx));
        assert!(running);
        assert!(!paused);
        assert!(clock.starts_with("00:"), "expected stopwatch starting at 00:.., got {clock}");
    });
}

#[test]
fn format_sync_error_localizes_protocol_and_e2ee_and_redacts_secrets() {
    let mismatch = anyhow::Error::new(fern_core::sync::IncompatibleProtocol {
        client: 2,
        server: 5,
        min_server: 3,
    });
    for locale in [i18n::Locale::En, i18n::Locale::Ru, i18n::Locale::ZhCn] {
        let strings = locale.strings();
        let locked = anyhow::Error::new(desktop_common::sync::CloudApiError::NotSignedIn)
            .context("background Cloud sync");
        assert_eq!(format_sync_error(&locked, strings), strings.cloud_reauth_hint);
        let msg = format_sync_error(&mismatch, strings);
        assert!(msg.contains("v2") && msg.contains("v5"), "{locale:?}: {msg}");
        assert!(!msg.contains("{client}") && !msg.contains("{server}"));

        let req = anyhow::Error::new(fern_core::e2ee::E2eeError::PassphraseRequired);
        assert_eq!(format_sync_error(&req, strings), strings.sync_e2ee_passphrase_required);

        let wrong = anyhow::Error::new(fern_core::e2ee::E2eeError::WrongPassphrase);
        assert_eq!(format_sync_error(&wrong, strings), strings.sync_e2ee_wrong_passphrase);
    }

    let leaky = anyhow::anyhow!(
        "POST https://private.example.org:8443/sync failed: Bearer tok_secret_99 passphrase=my-pass"
    );
    let redacted = format_sync_error(&leaky, &i18n::EN);
    assert!(redacted.contains("https://<redacted-host>"), "{redacted}");
    assert!(!redacted.contains("private.example.org"), "{redacted}");
    assert!(!redacted.contains("tok_secret_99"), "{redacted}");
    assert!(!redacted.contains("my-pass"), "{redacted}");
}

#[gpui::test]
fn complete_sync_updates_live_sync_status_global_with_localized_error(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));

    cx.update(|_, cx| {
        app.read(cx).sync.clone().update(cx, |app, cx| {
            app.complete_sync(
                Err(anyhow::Error::new(fern_core::e2ee::E2eeError::WrongPassphrase)),
                cx,
            );
        });
    });
    cx.update(|_, cx| {
        let live = &cx.global::<crate::LiveSyncStatus>().0;
        assert_eq!(
            live,
            &crate::sync::SyncStatus::Failed(i18n::EN.sync_e2ee_wrong_passphrase.to_owned())
        );
    });
}

#[gpui::test]
fn legacy_things_preferences_fall_back_cleanly_to_tasks_section(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        let _ = crate::keymap::load_default(&assets::Assets, cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Route test task").unwrap();
    store
        .update_preferences(|p| {
            p.features.tasks = false;
            p.features.things = true;
        })
        .unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            assert_eq!(app.section, Section::Tasks);
            app.apply_settings_changes(window, cx);
            assert_eq!(app.section, Section::Tasks);
            app.open_task(task.id, window, cx);
            assert_eq!(app.section, Section::Tasks);
            app.show_view(fern_core::View::Today, window, cx);
            assert_eq!(app.section, Section::Tasks);
            app.quick_add(window, cx);
            assert_eq!(app.section, Section::Tasks);
        });
    });
}

#[gpui::test]
fn plugin_bus_nav_actions_and_rail_reordering_work_with_plugins(cx: &mut gpui::TestAppContext) {
    use desktop_common::plugin_bus::PluginSidebarViewSpec;

    cx.update(|cx| {
        theme::init(cx);
        let _ = crate::keymap::load_default(&assets::Assets, cx);
        PluginBus::update(cx, |bus| {
            bus.sidebar_views.push(PluginSidebarViewSpec {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
                title: "Demo Panel".into(),
                icon_svg: None,
            });
        });
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Bus task").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    // Rail visible items includes active plugin view and supports reordering it.
    cx.update(|_, cx| {
        let views = cx.global::<PluginBus>().sidebar_views.clone();
        let items = app.read(cx).rail_items.clone();
        let visible = sidebar::visible_rail_items(&items, app.read(cx).features, &views);
        let plugin_item = RailItemId::Plugin {
            plugin_id: "demo".into(),
            view_id: "panel".into(),
        };
        assert!(visible.contains(&plugin_item));
        let last = visible.len() - 1;
        let reordered = reorder_visible_rail_items(&items, &visible, last, 0);
        assert_eq!(reordered[0], plugin_item);
    });

    // PluginBus OpenPluginView and OpenTask drain and dispatch cleanly.
    cx.update(|_, cx| {
        PluginBus::update(cx, |bus| {
            bus.push_nav(PluginNavAction::OpenPluginView {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
            });
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            app.read(cx).section,
            Section::Plugin {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
            }
        );
        assert!(app.read(cx).plugin_views.contains_key(&("demo".into(), "panel".into())));
        PluginBus::update(cx, |bus| {
            bus.push_nav(PluginNavAction::OpenTask(task.id));
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Tasks));
}

#[gpui::test]
fn settings_window_reopen_while_closing_spawns_fresh_window_and_ignores_stale_dismiss(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));

    let first = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });

    // Start closing the first Settings window (`closing = true`, deferred `remove_window()`),
    // then immediately reopen before deferred removal executes.
    let second = cx.update(|window, cx| {
        first
            .update(cx, |settings, settings_win, cx| {
                settings.close(settings_win, cx);
            })
            .unwrap();
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Plugins, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    assert_ne!(first, second, "must not reuse a closing SettingsWindow handle");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(WindowRegistry::settings(cx), Some(second));
        assert_eq!(
            second.read_with(cx, |s, _| s.current_page()).unwrap(),
            settings_window::Page::Plugins
        );
    });
}

#[gpui::test]
fn open_plugin_view_validates_target_and_escape_dismisses_plugin_modal_first(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        let _ = crate::keymap::load_default(&assets::Assets, cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));

    // Unknown plugin view target must be ignored (not switched to).
    cx.update(|_, cx| {
        PluginBus::update(cx, |bus| {
            bus.push_nav(PluginNavAction::OpenPluginView {
                plugin_id: "nonexistent".into(),
                view_id: "ghost".into(),
            });
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::Tasks);
        assert!(app.read(cx).plugin_views.is_empty());
    });

    // Open a plugin modal while notices popover is also open -> Escape closes modal first.
    cx.update(|_, cx| {
        use desktop_common::plugin_bus::{PluginModalKind, PluginModalSpec};
        app.update(cx, |app, cx| app.set_notices_open(true, cx));
        PluginBus::update(cx, |bus| {
            bus.open_modal(PluginModalSpec {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
                title: "Confirm".into(),
                kind: PluginModalKind::Confirm {
                    body: "Proceed?".into(),
                    request_id: 7,
                },
            });
        });
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(cx.global::<PluginBus>().modals.is_empty());
        assert!(app.read(cx).notices_open, "notices must remain open after Escape closes modal");
    });
}

#[gpui::test]
fn life_clock_title_bar_appearance_tracks_palette_section_and_statistics(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });

    // Entering Life Clock in default Classic B&W mode sets Light caption appearance.
    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::LifeClock, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::LifeClock);
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    // Opening Statistics over Life Clock resets caption appearance; closing restores it.
    cx.update(|window, cx| app.update(cx, |app, cx| app.open_statistics(window, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).statistics_open);
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(!app.read(cx).statistics_open);
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    // Switching to FernTheme clears the light override; switching back to Classic restores it.
    cx.update(|_, cx| {
        let lc = app.read(cx).life_clock.clone();
        lc.update(cx, |view, cx| view.dev_set_palette(LifeClockPaletteMode::FernTheme, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
    cx.update(|_, cx| {
        let lc = app.read(cx).life_clock.clone();
        lc.update(cx, |view, cx| view.dev_set_palette(LifeClockPaletteMode::Classic, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    // Leaving Life Clock clears the override.
    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::Tasks, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
}

#[gpui::test]
fn life_clock_sidebar_toggle_and_escape_restore(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::LifeClock, window, cx)));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar").is_some());
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));

    // ToggleSidebar action hides the left rail on Life Clock.
    cx.update(|window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_none());

    // Escape restores the hidden rail via DismissTransient.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_some());

    // Clicking the in-view sidebar toggle emits LifeClockEvent::ToggleSidebar.
    let toggle = cx.debug_bounds("life-clock-sidebar-toggle").unwrap();
    cx.simulate_click(toggle.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_none());

    // With popover open and rail hidden, first Escape closes popover and second restores rail.
    cx.update(|_, cx| {
        let lc = app.read(cx).life_clock.clone();
        lc.update(cx, |view, cx| view.dev_open_popover(true, cx));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).life_clock_rail_hidden));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_some());

    // Leaving Life Clock while rail is hidden resets rail visibility cleanly.
    cx.update(|window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar").is_none());
    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::Tasks, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_some());
}

#[gpui::test]
fn disabling_life_clock_feature_falls_back_to_task_section(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("section-life-clock").is_some());
    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::LifeClock, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::LifeClock);
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Features, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_resize(gpui::size(px(900.), px(780.)));
    settings_cx.run_until_parked();

    let life_clock_toggle = settings_cx.debug_bounds("settings-feature-5").unwrap();
    settings_cx.simulate_click(life_clock_toggle.center(), gpui::Modifiers::default());
    settings_cx.run_until_parked();
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert!(!app.read(cx).features.life_clock);
        assert_eq!(app.read(cx).section, Section::Tasks);
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
    assert!(cx.debug_bounds("section-life-clock").is_none());
}

#[gpui::test]
fn horizons_section_in_rail_and_disabling_feature_falls_back_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(760.)));
    cx.run_until_parked();

    // Horizons has its own left-rail icon and renders full-width without the Tasks lists column.
    let horizons_icon = cx
        .debug_bounds("section-horizons")
        .expect("Horizons rail icon must appear when features.horizons is enabled");
    cx.update(|_, cx| assert!(desktop_common::ActivePreferences::get(cx).horizons_enabled));

    cx.simulate_click(horizons_icon.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::Horizons);
    });
    assert!(cx.debug_bounds("lists-column").is_none());
    assert!(cx.debug_bounds("horizons-view").is_some());
    assert!(cx.debug_bounds("horizons-top-strip").is_some());

    // Turning off Settings -> Features -> Horizons syncs calendar::horizons_enabled() == false,
    // hides the left-rail icon, and falls back to Section::Tasks cleanly.
    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Features, window, cx);
            WindowRegistry::settings(cx).unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_resize(gpui::size(px(900.), px(880.)));
    settings_cx.run_until_parked();

    let horizons_toggle = settings_cx.debug_bounds("settings-feature-6").unwrap();
    settings_cx.simulate_click(horizons_toggle.center(), gpui::Modifiers::default());
    settings_cx.run_until_parked();
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert!(!app.read(cx).features.horizons);
        assert!(!desktop_common::ActivePreferences::get(cx).horizons_enabled);
        assert_eq!(app.read(cx).section, Section::Tasks);
    });
    assert!(cx.debug_bounds("section-horizons").is_none());
    assert!(cx.debug_bounds("horizons-view").is_none());

    // Re-enabling Features -> Horizons restores the rail icon and calendar::horizons_enabled() == true.
    let horizons_toggle = settings_cx.debug_bounds("settings-feature-6").unwrap();
    settings_cx.simulate_click(horizons_toggle.center(), gpui::Modifiers::default());
    settings_cx.run_until_parked();
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).features.horizons);
        assert!(desktop_common::ActivePreferences::get(cx).horizons_enabled);
    });
    assert!(cx.debug_bounds("section-horizons").is_some());
}

#[gpui::test]
fn go_to_horizons_and_summary_actions_respect_horizons_flag(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(760.)));
    cx.run_until_parked();

    // GoToHorizons switches from Calendar into Section::Horizons when enabled.
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    cx.update(|window, cx| window.dispatch_action(Box::new(GoToHorizons), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Horizons));
    assert!(cx.debug_bounds("horizons-view").is_some());

    // GoToSummary switches from Calendar into Tasks + View::Summary.
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    cx.update(|window, cx| window.dispatch_action(Box::new(GoToSummary), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Tasks));
    assert!(cx.debug_bounds("horizons-view").is_none());
    assert!(cx.debug_bounds("quick-add-input").is_none());

    // When Horizons is disabled, GoToHorizons is a no-op and stays on Calendar.
    cx.update(|_, cx| {
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = false);
    });
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    cx.update(|window, cx| window.dispatch_action(Box::new(GoToHorizons), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Calendar));
    assert!(cx.debug_bounds("horizons-view").is_none());
}

mod ux_perf_tests {
    use super::*;

    #[gpui::test]
    fn bell_clear_dismisses_active_alerts_and_renders_alerts_top_right(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            theme::init(cx);
            let _ = crate::keymap::load_default(&assets::Assets, cx);
        });
        let store = Rc::new(Store::open_in_memory().unwrap());
        let task = store.add_task("Pay taxes").unwrap();
        let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
        cx.simulate_resize(gpui::size(px(1200.), px(700.)));
        cx.run_until_parked();

        let at = chrono::Local::now().naive_local();
        let notice = Notice {
            target: Target::Task(task.id),
            title: task.title.clone(),
            at,
            constant: true,
            has_goal: false,
        };
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.reminders.update(cx, |alerts, cx| alerts.add_notices(vec![notice.clone()], cx));
                app.reminders.update(cx, |alerts, cx| alerts.push_active_alerts(vec![notice], cx));
                app.set_notices_open(true, cx);
            });
        });
        cx.run_until_parked();

        let alerts_bounds = cx.debug_bounds("active-reminder-alerts").unwrap();
        assert!(
            alerts_bounds.top() >= cx.update(|window, cx| title_bar::height(window, cx)),
            "alerts banner must anchor below the title bar, got top={:?}",
            alerts_bounds.top()
        );
        assert!(
            alerts_bounds.bottom() < px(350.),
            "alerts banner must stay top-right rather than covering bottom-right footers, got bottom={:?}",
            alerts_bounds.bottom()
        );
        let notice_row_bounds = cx.debug_bounds("notice-0").unwrap();
        assert!(
            notice_row_bounds.size.height > px(44.),
            "bell row with wrapped action buttons should size dynamically without fixed clipping: {:?}",
            notice_row_bounds.size.height
        );

        let clear_bounds = cx.debug_bounds("notices-clear-all").unwrap();
        cx.simulate_click(clear_bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();

        cx.update(|_, cx| {
            let view = app.read(cx).reminders.read(cx);
            assert!(view.notices.items.is_empty());
            assert_eq!(view.notices.unread, 0);
            assert!(!view.has_active_alert(Target::Task(task.id)));
        });
        assert!(cx.debug_bounds("active-reminder-alerts").is_none());
    }

    #[gpui::test]
    fn unconfigured_sync_skips_background_polling_and_leaves_status_off_with_db_path(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = std::env::temp_dir().join(format!("fern-sync-idle-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("tasks.db");
        let store = Rc::new(Store::open(&db_path).unwrap());
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(crate::DbPath(db_path.clone()));
        });
        let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
        cx.run_until_parked();

        cx.update(|_, cx| {
            let view = app.read(cx).sync.read(cx);
            assert!(!view.has_sync_config);
            assert!(!view.polling());
            assert_eq!(view.sync, crate::sync::SyncStatus::Off);
        });

        // Manual sync_now when unconfigured must stay Off without starting background work.
        cx.update(|_, cx| AppRuntime::sync_now(cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(app.read(cx).sync.read(cx).sync, crate::sync::SyncStatus::Off);
        });

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn sync_exchange_performs_paginated_pull_and_outbound_push() {
    let store = Store::open_in_memory().unwrap();
    store.add_task("Local task").unwrap();

    let mut seen_requests: Vec<serde_json::Value> = Vec::new();
    let mut call_ix = 0usize;
    let outcome = desktop_sync::exchange::run_sync_exchange(
        &store,
        desktop_sync::exchange::SyncPeer::Cloud,
        None,
        |body| {
            seen_requests.push(body.clone());
            call_ix += 1;
            if call_ix == 1 {
                Ok(serde_json::json!({
                    "protocol": fern_core::sync::SYNC_PROTOCOL_VERSION,
                    "position": 1,
                    "has_more": true,
                    "changes": []
                }))
            } else {
                Ok(serde_json::json!({
                    "protocol": fern_core::sync::SYNC_PROTOCOL_VERSION,
                    "position": call_ix as i64,
                    "has_more": false,
                    "changes": []
                }))
            }
        },
        |_| true,
    )
    .unwrap()
    .expect("sync valid");
    let _ = outcome;

    assert_eq!(seen_requests.len(), 2);
    assert!(seen_requests.iter().all(|body| body.get("limit").is_none()));
    assert!(
        !seen_requests[0]["changes"].as_array().unwrap().is_empty(),
        "first request must push local task changes"
    );
    assert_eq!(seen_requests[1]["since"].as_i64(), Some(1));
    assert!(seen_requests[1]["changes"].as_array().unwrap().is_empty());
}

#[gpui::test]
fn toggle_fullscreen_updates_window_state_without_overwriting_saved_bounds(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));
    cx.run_until_parked();

    let saved_before = cx.update(|window, cx| {
        assert!(!window.is_fullscreen());
        app.read(cx).last_window_state.clone()
    });

    // Dispatching ToggleFullscreen enters fullscreen and skips clobbering saved windowed bounds.
    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.toggle_fullscreen(&crate::actions::ToggleFullscreen, window, cx);
        });
        assert!(window.is_fullscreen());
        app.update(cx, |view, cx| {
            view.schedule_save_window_state(window, cx);
        });
        assert_eq!(app.read(cx).last_window_state, saved_before);
    });

    // Toggling again exits fullscreen cleanly.
    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.toggle_fullscreen(&crate::actions::ToggleFullscreen, window, cx);
        });
        assert!(!window.is_fullscreen());
    });
}

#[gpui::test]
fn search_task_timeout_keeps_the_original_query_for_retry(cx: &mut gpui::TestAppContext) {
    use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
    use std::sync::Arc;

    cx.update(|cx| {
        theme::init(cx);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        PluginHooksGlobal::set_global(PluginHooksGlobal::new(
            Arc::new(|draft| {
                assert_eq!(draft["title"], "Transformed");
                Err(std::sync::mpsc::RecvTimeoutError::Timeout.into())
            }),
            Arc::new(|_| Ok(Decision::Allow)),
            Arc::new(|_| Ok(Decision::Modify("Transformed".into()))),
        ), cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.update(|window, cx| app.update(cx, |view, cx| view.open_search(window, cx)));
    cx.simulate_input("Original query");
    // Reopen Search before the background hook replies.
    cx.update(|window, cx| window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx));
    cx.update(|window, cx| app.update(cx, |view, cx| view.open_search(window, cx)));
    cx.simulate_input("Newer query");
    assert!(store.tasks().unwrap().is_empty());
    cx.update(|_, cx| PluginHooksGlobal::clear_global(cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(store.tasks().unwrap()[0].title, "Newer query");

    // Merely opening the recovered query and dismissing it isn't a retry.
    cx.update(|window, cx| app.update(cx, |view, cx| view.open_search(window, cx)));
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert!(app.read(cx).search.is_none()));
    cx.update(|window, cx| app.update(cx, |view, cx| view.open_search(window, cx)));
    cx.simulate_keystrokes("enter");
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks.iter().filter(|task| task.title == "Original query").count(), 1);
    cx.update(|_, cx| assert!(app.read(cx).search.is_none()));
}

fn timeout_first_task_creation(cx: &mut App) {
    use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let first = AtomicBool::new(true);
    PluginHooksGlobal::set_global(PluginHooksGlobal::new(
        Arc::new(move |_| {
            if first.swap(false, Ordering::Relaxed) {
                return Err(std::sync::mpsc::RecvTimeoutError::Timeout.into());
            }
            Ok(Decision::Allow)
        }),
        Arc::new(|_| Ok(Decision::Allow)),
        Arc::new(|_| Ok(Decision::Allow)),
    ), cx);
}

fn review_unsent_task(cx: &mut gpui::VisualTestContext, editor: &'static str) {
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.simulate_keystrokes("secondary-q");
    windows::click(cx, "draft-return");
    assert!(cx.debug_bounds(editor).is_some());

    // The recovered editor must still be protected while it is visible.
    cx.update(|_, cx| cx.defer(crate::shutdown::ExitCoordinator::restart));
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_some());
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    assert!(cx.debug_bounds(editor).is_some());
}

#[gpui::test]
fn failed_search_task_protects_close_quit_and_restart(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    cx.update(timeout_first_task_creation);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.update(|window, cx| app.update(cx, |view, cx| view.open_search(window, cx)));
    cx.simulate_input("Recovered query");
    cx.simulate_keystrokes("enter");
    review_unsent_task(cx, "search-modal-card");
    assert!(store.tasks().unwrap().is_empty());

    // Close during the retry, with another Search already open. Returning
    // after the save must leave the new query alone.
    cx.update(|window, cx| window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx));
    cx.update(|window, cx| app.update(cx, |view, cx| {
        view.open_search(window, cx);
        view.search.as_ref().unwrap().update(cx, |search, cx| search.set_query("Another query", cx));
    }));
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("search-modal-card").is_some());
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Recovered query");
    cx.simulate_keystrokes("enter");
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().any(|task| task.title == "Another query"));
    assert!(cx.simulate_close());
}

#[gpui::test]
fn parked_matrix_task_protects_close_quit_and_restart(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    cx.update(timeout_first_task_creation);
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut view = AppView::new(store.clone(), false, window, cx);
        view.select(Section::Matrix, window, cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1100.), px(720.)));
    windows::click(cx, "matrix-add-0");
    cx.simulate_input("Parked task");
    cx.simulate_keystrokes("enter");
    windows::click(cx, "matrix-add-1");
    assert!(cx.debug_bounds("matrix-add-input-1").is_some());
    cx.update(|window, cx| app.update(cx, |view, cx| {
        view.select(Section::Tasks, window, cx);
    }));
    review_unsent_task(cx, "matrix-add-input-0");
    assert!(store.tasks().unwrap().is_empty());
    cx.simulate_keystrokes("enter");
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Parked task");
    assert_eq!(tasks[0].priority, fern_core::Priority::High);
    assert!(cx.simulate_close());
}

#[gpui::test]
fn quit_rechecks_matrix_edits_while_another_window_reviews_search(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    cx.update(timeout_first_task_creation);
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = windows::visual(a, cx);
    first.simulate_keystrokes("secondary-f");
    first.simulate_input("Unsent search task");
    first.simulate_keystrokes("enter");

    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    b.update(cx, |view, window, cx| view.select(Section::Matrix, window, cx)).unwrap();
    let mut second = windows::visual(b, cx);
    windows::click(&mut second, "matrix-add-2");
    second.simulate_input("Matrix draft");
    second.simulate_keystrokes("escape secondary-q");
    windows::click(&mut second, "draft-leave");
    assert!(first.debug_bounds("draft-exit-body").is_some());
    windows::click(&mut second, "matrix-add-2");
    second.simulate_input(" amended");
    second.simulate_keystrokes("escape");
    windows::click(&mut first, "draft-leave");
    assert!(second.debug_bounds("draft-exit-body").is_some());
    assert!(!cx.read(|cx| cx.has_global::<crate::shutdown::AppShutdown>()));
    second.simulate_keystrokes("tab enter");
    assert!(cx.read(|cx| cx.has_global::<crate::shutdown::AppShutdown>()));
    assert!(store.tasks().unwrap().is_empty());
}

#[gpui::test]
fn search_modal_backdrop_blocks_background_clicks_and_dismisses_on_outside_click(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task_a = store.add_task("Alpha task").unwrap();
    let task_b = store.add_task("Beta task").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    // Wide enough that the centered 560px search card (left=420px) stays well to the right of
    // task B's checkbox on all platforms, including macOS's wider 66px rail.
    cx.simulate_resize(gpui::size(px(1400.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.show_view(fern_core::View::All, window, cx);
            view.todo.update(cx, |todo, cx| todo.select(task_a.id, cx));
        });
    });
    cx.run_until_parked();

    let row_b_sel: &'static str = format!("task-row-{}", task_b.id).leak();
    let row_b_bounds = cx.debug_bounds(row_b_sel).expect("task B row visible before search");
    let row_b_checkbox = gpui::point(row_b_bounds.left() + px(28.), row_b_bounds.center().y);

    // Open SearchModal.
    cx.update(|window, cx| {
        app.update(cx, |view, cx| view.search(&crate::actions::Search, window, cx));
    });
    cx.run_until_parked();

    let backdrop = cx
        .debug_bounds("search-modal-backdrop")
        .expect("search modal must render a fullscreen backdrop");
    let card = cx
        .debug_bounds("search-modal-card")
        .expect("search modal card must render");
    assert!(
        backdrop.size.width >= px(1300.) && backdrop.size.height >= px(650.),
        "search backdrop must cover the full window: {backdrop:?}"
    );
    assert!(
        backdrop.contains(&row_b_checkbox) && !card.contains(&row_b_checkbox),
        "test point on task B checkbox must lie on the backdrop outside the card: backdrop={backdrop:?}, card={card:?}, pt={row_b_checkbox:?}"
    );

    // Clicking inside the SearchModal card keeps it open.
    let inside_card = gpui::point(card.left() + px(8.), card.bottom() - px(8.));
    cx.simulate_click(inside_card, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).search.is_some(), "clicking inside search card must keep search open");
    });

    // Clicking on the backdrop over task B dismisses search WITHOUT clicking/completing task B behind it.
    cx.simulate_click(row_b_checkbox, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = app.read(cx);
        assert!(view.search.is_none(), "clicking outside search card must dismiss search");
        assert_eq!(view.section, Section::Tasks);
    });
    assert!(
        !store.task(task_b.id).unwrap().unwrap().is_completed(),
        "backdrop must block background task clicks while search is open"
    );
}

#[gpui::test]
fn active_alert_blocks_click_through_while_leaving_rest_of_window_interactive(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Background task").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    let notice = Notice {
        target: Target::Task(task.id),
        title: task.title.clone(),
        at: chrono::Local::now().naive_local(),
        constant: false,
        has_goal: false,
    };
    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.show_view(fern_core::View::All, window, cx);
            view.reminders.update(cx, |alerts, cx| alerts.push_active_alerts(vec![notice], cx));
        });
    });
    cx.run_until_parked();

    let alert = cx.debug_bounds("alert-0").expect("active alert card rendered");
    let row_sel: &'static str = format!("task-row-{}", task.id).leak();
    let row_bounds = cx.debug_bounds(row_sel).expect("background task row rendered");
    assert!(
        !alert.contains(&row_bounds.center()),
        "alert banner must stay compact top-right without blocking the task list"
    );

    // Clicking padding inside the alert card does not leak through or dismiss the alert.
    let inside_alert = gpui::point(alert.right() - px(6.), alert.bottom() - px(6.));
    cx.simulate_click(inside_alert, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).reminders.read(cx).has_active_alert(Target::Task(task.id)));
    });
    assert!(!store.task(task.id).unwrap().unwrap().is_completed());

    // Clicking outside the alert banner (on the task row's checkbox) still works (non-blocking).
    let row_checkbox = gpui::point(row_bounds.left() + px(28.), row_bounds.center().y);
    cx.simulate_click(row_checkbox, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(
        store.task(task.id).unwrap().unwrap().is_completed(),
        "reminder alerts must remain non-blocking for the rest of the window"
    );
}

#[gpui::test]
fn project_tabs_native_close_and_quit_return_to_inactive_draft_without_submitting(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let source = store.create_list("Source").unwrap().id;
    let other = store.create_list("Other").unwrap().id;
    let cursor = store.changes_since(0).unwrap().1;
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut v = AppView::new(store.clone(), false, window, cx);
        v.show_view(fern_core::View::List(source), window, cx);
        v.todo.update(cx, |todo, cx| todo.focus_new_task(window, cx));
        v
    });
    cx.simulate_resize(gpui::size(px(960.), px(640.)));
    cx.simulate_input("Local draft");
    cx.run_until_parked();
    cx.update(|window, cx| app.update(cx, |app, cx| app.show_view(fern_core::View::List(other), window, cx)));
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.update(|window, cx| window.dispatch_action(Box::new(Quit), cx));
    cx.run_until_parked();
    let back = cx.debug_bounds("draft-return").unwrap().center();
    cx.simulate_click(back, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.update(|window, cx| app.update(cx, |app, cx| {
        assert!(app.todo.focus_handle(cx).is_focused(window));
        assert!(!app.prepare_exit(ExitIntent::Restart, window, cx));
    }));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    assert!(store.tasks().unwrap().is_empty());
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Local draft");
    assert_eq!(tasks[0].list_id, Some(source));
    cx.update(|win, cx| app.update(cx, |v, cx| assert!(v.prepare_exit(ExitIntent::Restart, win, cx))));
}

#[gpui::test]
fn project_tabs_exit_prompt_click_never_commits_a_temporary_column(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let board = store.create_list("Board").unwrap().id;
    store.set_setting(&format!("kanban:list:{board}"), "1").unwrap();
    store.set_setting(&format!("kanban_workflow:list:{board}"), "1").unwrap();
    store.set_setting("kanban:quick_add", "0").unwrap();
    let (app, cx) = cx.add_window_view(|win, cx| {
        let mut v = AppView::new(store.clone(), false, win, cx);
        v.show_view(fern_core::View::List(board), win, cx);
        v.todo.update(cx, |todo, cx| todo.focus_new_task(win, cx));
        v
    });
    cx.simulate_resize(gpui::size(px(1100.), px(720.)));
    cx.run_until_parked();
    cx.simulate_input("Only after submit");
    cx.run_until_parked();
    cx.simulate_click(gpui::point(px(210.), px(4.)), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.tasks().unwrap().is_empty(), "window controls cannot submit a task");
    let (tx, rx) = futures::channel::mpsc::unbounded();
    cx.update(|_, cx| crate::tray::connect(rx, store.clone(), cx));
    tx.unbounded_send(crate::tray::TrayAction::Quit).unwrap();
    cx.run_until_parked();
    let back = cx.debug_bounds("draft-return").unwrap().center();
    cx.simulate_click(back, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.tasks().unwrap().is_empty());
    cx.update(|window, cx| app.update(cx, |v, cx| {
        assert!(!v.prepare_exit(ExitIntent::Close, window, cx));
        assert!(!v.prepare_exit(ExitIntent::Quit, window, cx));
    }));
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.tasks().unwrap().is_empty());
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.tasks().unwrap()[0].title, "Only after submit");
}

fn workspace_setup(cx: &mut gpui::TestAppContext) -> Rc<Store> {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
        cx.set_global(crate::tray::TrayPrefs {
            minimize_to_tray: true,
            ..crate::tray::TrayPrefs::load(&store)
        });
    });
    store
}

#[gpui::test]
fn two_workspaces_observe_commits_and_the_original_can_close_during_focus(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    // An invalid URL exercises the polling lifecycle without contacting a server.
    store.set_sync_config(&fern_core::sync::SyncConfig {
        server: "://".to_owned(),
        token: "test".to_owned(),
        passphrase: String::new(),
    }).unwrap();
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let services = a.update(cx, |view, _, cx| {
        view.timer.update(cx, |timer, cx| timer.start_mode(true, cx));
        (view.sync.entity_id(), view.reminders.entity_id(), view.timer.entity_id())
    }).unwrap();
    cx.simulate_keystrokes(a.into(), "secondary-shift-n");
    cx.run_until_parked();
    let b = cx.read(|cx| {
        let handles = WindowRegistry::workspaces(cx);
        assert_eq!(handles.len(), 2);
        assert_eq!(handles[1], a);
        handles[0]
    });
    let mut peer = gpui::VisualTestContext::from_window(b.into(), cx);
    peer.simulate_resize(gpui::size(px(1200.), px(770.)));
    let a_views = a.update(cx, |view, _, cx| {
        assert!(view.add_quick_task_with("Changed in the first window", None, None, None, cx));
        (view.todo.entity_id(), view.focus.entity_id(), view.calendar.entity_id())
    }).unwrap();
    cx.run_until_parked();
    let id = store.tasks().unwrap()[0].id;
    let selector = format!("task-row-{id}").leak();
    assert!(peer.debug_bounds(selector).is_some());
    b.update(cx, |view, _, cx| {
        assert_ne!(view.todo.entity_id(), a_views.0);
        assert_ne!(view.focus.entity_id(), a_views.1);
        assert_ne!(view.calendar.entity_id(), a_views.2);
        assert!(Rc::ptr_eq(&store, &view.store));
        assert_eq!(services, (view.sync.entity_id(), view.reminders.entity_id(), view.timer.entity_id()));
        assert!(view.timer.read(cx).running_clock().is_some());
    }).unwrap();

    // The active workspace follows real GPUI activation notifications.
    a.update(cx, |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(WindowRegistry::workspaces(cx), [a, b]));
    cx.simulate_keystrokes(a.into(), "secondary-w");
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(WindowRegistry::workspaces(cx), [b]);
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
        let runtime = cx.global::<AppRuntime>();
        assert_eq!(services, (runtime.sync.entity_id(), runtime.reminders.entity_id(), runtime.focus.entity_id()));
        assert!(runtime.sync.read(cx).polling());
        assert!(runtime.reminders.read(cx).polling());
        assert!(runtime.focus.read(cx).running_clock().is_some());
    });
    assert!(peer.debug_bounds(selector).is_some());
    b.update(cx, |view, _, cx| {
        assert!(view.add_quick_task_with("After closing the first window", None, None, None, cx));
    }).unwrap();
    assert_eq!(store.tasks().unwrap().len(), 2);
}

#[gpui::test]
fn closing_the_last_workspace_with_tray_keeps_services_and_ipc_can_reopen(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let timer = a.update(cx, |view, _, _| view.timer.entity_id()).unwrap();
    a.update(cx, |view, window, cx| {
        assert!(view.prepare_close(window, cx));
        window.remove_window();
    }).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(WindowRegistry::workspaces(cx).is_empty());
        assert!(cx.global::<AppRuntime>().reminders.read(cx).polling());
        crate::handle_ipc_command(crate::single_instance::IpcCommand::Reload, cx);
        assert!(WindowRegistry::mru(cx).is_none());
        crate::handle_ipc_command(crate::single_instance::IpcCommand::Activate, cx);
    });
    cx.run_until_parked();
    let b = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    assert_ne!(a, b);
    b.update(cx, |view, _, _| assert_eq!(view.timer.entity_id(), timer)).unwrap();
    cx.update(|cx| crate::handle_ipc_command(crate::single_instance::IpcCommand::Activate, cx));
    cx.read(|cx| assert_eq!(WindowRegistry::workspaces(cx), [b]));
}

#[gpui::test]
fn workspace_registry_keeps_focus_order_and_applies_last_window_policy(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    cx.update(|cx| cx.global_mut::<crate::tray::TrayPrefs>().minimize_to_tray = false);
    let a = cx.add_window(|window, cx| AppView::new(store, false, window, cx));
    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let c = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(WindowRegistry::workspaces(cx), [c, b, a]));
    for handle in [a, b, a] {
        handle.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
    }
    cx.read(|cx| assert_eq!(WindowRegistry::workspaces(cx), [a, b, c]));
    for (handle, remaining) in [(b, vec![a, c]), (a, vec![c]), (c, vec![])] {
        handle.update(cx, |view, window, cx| {
            assert!(view.prepare_close(window, cx));
            window.remove_window();
        }).unwrap();
        cx.run_until_parked();
        cx.read(|cx| {
            assert_eq!(WindowRegistry::workspaces(cx), remaining);
            let quit = remaining.is_empty() && !cfg!(target_os = "macos");
            assert_eq!(cx.has_global::<crate::shutdown::AppShutdown>(), quit);
            assert_eq!(cx.global::<AppRuntime>().reminders.read(cx).polling(), !quit);
        });
    }
    #[cfg(target_os = "macos")]
    cx.update(|cx| {
        WindowRouter::activate(cx);
        assert_eq!(WindowRegistry::workspaces(cx).len(), 1);
    });
}

#[gpui::test]
fn workspace_search_and_context_menus_open_independent_destinations(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let project = store.create_list("Project in another window").unwrap().id;
    let task = store.add_task("Only in this project").unwrap().id;
    store.set_list(task, Some(project)).unwrap();
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = gpui::VisualTestContext::from_window(a.into(), cx);
    first.simulate_resize(gpui::size(px(1400.), px(820.)));
    first.run_until_parked();
    let open_context = |first: &mut gpui::VisualTestContext, selector: &'static str| {
        let at = first.debug_bounds(selector).unwrap().center();
        first.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::default());
        first.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::default());
        first.run_until_parked();
        let open = first.debug_bounds("list-menu-new-window").unwrap().center();
        first.simulate_click(open, gpui::Modifiers::default());
        first.run_until_parked();
    };
    open_context(&mut first, format!("lists-item-list-{project}").leak());
    let b = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    assert_ne!(a, b);
    let mut second = gpui::VisualTestContext::from_window(b.into(), cx);
    second.simulate_resize(gpui::size(px(1400.), px(820.)));
    let selector = format!("task-row-{task}").leak();
    assert!(second.debug_bounds(selector).is_some());
    assert!(first.debug_bounds(selector).is_none());
    open_context(&mut second, "lists-item-view-Inbox");
    let c = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    assert_ne!(b, c);
    let mut third = gpui::VisualTestContext::from_window(c.into(), cx);
    third.simulate_resize(gpui::size(px(1400.), px(820.)));
    assert!(third.debug_bounds(selector).is_none());
    third.simulate_keystrokes("secondary-k");
    third.simulate_input("New Window");
    third.simulate_keystrokes("enter");
    third.run_until_parked();
    cx.read(|cx| assert_eq!(WindowRegistry::workspaces(cx).len(), 4));
    assert_eq!(store.tasks().unwrap().len(), 1);
}

#[gpui::test]
fn native_quit_waits_for_drafts_before_permitting_termination(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let doc = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut surface = windows::visual(doc, cx);
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    cx.update(|cx| crate::tray::connect(receiver, store.clone(), cx));
    surface.simulate_keystrokes("secondary-n");
    surface.simulate_input("Still editing");
    assert!(!crate::tray::native_quit_allowed(Some(&sender)));
    surface.run_until_parked();
    assert!(surface.debug_bounds("draft-exit-body").is_some());
    surface.simulate_keystrokes("escape");
    doc.update(cx, |view, _, cx| {
        assert_eq!(view.todo.read(cx).unavailable_task_text(cx), "Still editing");
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
    }).unwrap();
    assert!(!crate::tray::native_quit_allowed(Some(&sender)));
    surface.run_until_parked();
    windows::click(&mut surface, "draft-leave");
    assert!(cx.read(|cx| cx.has_global::<crate::shutdown::AppShutdown>()));
    assert!(crate::tray::native_quit_allowed(None));
    assert!(store.tasks().unwrap().is_empty());
}

#[gpui::test]
fn workspace_quit_rechecks_each_approval_and_cancel_preserves_every_draft(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let mut first = gpui::VisualTestContext::from_window(a.into(), cx);
    let mut second = gpui::VisualTestContext::from_window(b.into(), cx);
    first.simulate_keystrokes("secondary-n");
    first.simulate_input("First draft");
    second.simulate_keystrokes("secondary-n");
    second.simulate_input("Second draft");
    second.simulate_keystrokes("secondary-q");
    second.run_until_parked();
    assert!(second.debug_bounds("draft-exit-body").is_some());
    assert!(first.debug_bounds("draft-exit-body").is_none());
    second.simulate_keystrokes("tab enter");
    second.run_until_parked();
    assert!(first.debug_bounds("draft-exit-body").is_some());
    assert!(second.debug_bounds("draft-exit-body").is_none());
    // The earlier approval applied only to the unchanged draft.
    second.simulate_keystrokes("secondary-n");
    second.simulate_input(" amended");
    b.update(cx, |app, _, cx| {
        assert_eq!(app.todo.read(cx).unavailable_task_text(cx), "Second draft amended");
        assert!(!crate::shutdown::ExitCoordinator::approved(b.window_id(), ExitIntent::Quit, &app.draft_snapshot(cx), cx));
    }).unwrap();
    first.simulate_keystrokes("tab enter");
    first.run_until_parked();
    assert!(second.debug_bounds("draft-exit-body").is_some());
    second.simulate_keystrokes("escape");
    second.run_until_parked();
    assert!(store.tasks().unwrap().is_empty());
    cx.read(|cx| {
        assert!(!cx.has_global::<crate::shutdown::ExitCoordinator>());
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
        assert!(cx.global::<AppRuntime>().reminders.read(cx).polling());
    });
    for (window, expected) in [(a, "First draft"), (b, "Second draft amended")] {
        window.update(cx, |view, _, cx| {
            assert_eq!(view.todo.read(cx).unavailable_task_text(cx), expected);
        }).unwrap();
    }
}

#[gpui::test]
fn workspace_close_flushes_only_its_row_title_and_preserves_settings(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let a_task = store.add_task("First task").unwrap().id;
    let b_task = store.add_task("Second task").unwrap().id;
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    a.update(cx, |app, window, cx| app.open_settings(None, window, cx)).unwrap();
    cx.run_until_parked();
    let settings = cx.read(|cx| WindowRegistry::settings(cx).unwrap());
    for (window, task, draft) in [(a, a_task, "First change"), (b, b_task, "Second change")] {
        let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(px(1250.), px(760.)));
        let title = visual.debug_bounds(format!("task-title-field-{task}").leak()).unwrap();
        visual.simulate_click(title.center(), gpui::Modifiers::default());
        visual.simulate_keystrokes("secondary-a");
        visual.simulate_input(draft);
    }
    a.update(cx, |app, window, cx| {
        assert!(app.prepare_close(window, cx));
        window.remove_window();
    }).unwrap();
    cx.run_until_parked();
    assert_eq!(store.task(a_task).unwrap().unwrap().title, "First change");
    assert_eq!(store.task(b_task).unwrap().unwrap().title, "Second task");
    b.update(cx, |app, window, cx| {
        assert_eq!(WindowRegistry::settings(cx), Some(settings));
        app.open_settings(None, window, cx);
        assert_eq!(WindowRegistry::settings(cx), Some(settings));
        assert!(app.prepare_close(window, cx));
    }).unwrap();
    assert_eq!(store.task(b_task).unwrap().unwrap().title, "Second change");
}

#[gpui::test]
fn workspace_hidden_when_cli_changes_data_catches_up_on_show_and_routes_deep_links(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let mut peer = gpui::VisualTestContext::from_window(b.into(), cx);
    peer.simulate_resize(gpui::size(px(1200.), px(760.)));
    peer.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    let task = store.add_task("While hidden").unwrap().id;
    cx.update(|cx| crate::handle_ipc_command(crate::single_instance::IpcCommand::Reload, cx));
    cx.run_until_parked();
    b.update(cx, |view, _, _| assert!(!view.visible)).unwrap();
    peer.simulate_visibility_change(gpui::WindowVisibility::Visible);
    peer.run_until_parked();
    assert!(peer.debug_bounds(format!("task-row-{task}").leak()).is_some());
    for handle in [a, b] {
        handle.update(cx, |view, window, cx| {
            assert!(view.select(Section::Calendar, window, cx));
        }).unwrap();
    }
    cx.update(|cx| crate::handle_ipc_command(
        crate::single_instance::IpcCommand::DeepLink(fern_core::link::task_link(task)), cx,
    ));
    cx.run_until_parked();
    a.update(cx, |view, _, _| assert_eq!(view.section, Section::Calendar)).unwrap();
    b.update(cx, |view, _, _| assert_eq!(view.section, Section::Tasks)).unwrap();
    cx.read(|cx| assert_eq!(WindowRegistry::workspaces(cx), [b, a]));
}

#[gpui::test]
fn workspace_close_blocks_for_conflicting_row_edits_and_keeps_the_draft(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let task = store.add_task("Original").unwrap().id;
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let mut first = gpui::VisualTestContext::from_window(a.into(), cx);
    let mut second = gpui::VisualTestContext::from_window(b.into(), cx);
    let selector = &*format!("task-title-field-{task}").leak();
    for (visual, draft) in [(&mut first, "First edit"), (&mut second, "My edit")] {
        visual.simulate_resize(gpui::size(px(1250.), px(760.)));
        let title = visual.debug_bounds(selector).unwrap();
        visual.simulate_click(title.center(), gpui::Modifiers::default());
        visual.simulate_keystrokes("secondary-a");
        visual.simulate_input(draft);
    }
    first.simulate_keystrokes("enter");
    first.run_until_parked();
    assert_eq!(store.task(task).unwrap().unwrap().title, "First edit");
    assert!(!second.simulate_close());
    second.run_until_parked();
    assert!(second.debug_bounds("text-conflict-actions").is_some());
    assert!(first.debug_bounds("text-conflict-actions").is_none());
    second.simulate_keystrokes("enter");
    assert!(cx.read_from_clipboard().unwrap().text().unwrap().contains("My edit"));
    assert_eq!(store.task(task).unwrap().unwrap().title, "First edit");
    store.set_title(task, "Third edit").unwrap();
    cx.update(|cx| crate::handle_ipc_command(crate::single_instance::IpcCommand::Reload, cx));
    second.simulate_keystrokes("tab enter");
    second.run_until_parked();
    assert!(second.debug_bounds("text-conflict-actions").is_some());
    assert_eq!(store.task(task).unwrap().unwrap().title, "Third edit");
    second.simulate_keystrokes("tab enter");
    second.run_until_parked();
    assert!(second.debug_bounds("text-conflict-actions").is_none());
    assert_eq!(store.task(task).unwrap().unwrap().title, "My edit");
    assert!(second.simulate_close());
}

#[gpui::test]
fn workspace_quit_waits_for_both_drafts_before_stopping_services(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let a = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let b = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let mut first = gpui::VisualTestContext::from_window(a.into(), cx);
    let mut second = gpui::VisualTestContext::from_window(b.into(), cx);
    for visual in [&mut first, &mut second] {
        visual.simulate_keystrokes("secondary-n");
        visual.simulate_input("Unsent");
    }
    cx.update(|cx| {
        let focus = cx.global::<AppRuntime>().focus.clone();
        focus.update(cx, |timer, cx| timer.start_mode(true, cx));
    });
    second.simulate_keystrokes("secondary-q");
    second.run_until_parked();
    second.simulate_keystrokes("tab enter");
    second.run_until_parked();
    assert!(first.debug_bounds("draft-exit-body").is_some());
    cx.read(|cx| {
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
        let runtime = cx.global::<AppRuntime>();
        assert!(runtime.reminders.read(cx).polling());
        assert!(runtime.focus.read(cx).running_clock().is_some());
    });
    first.simulate_keystrokes("tab enter");
    first.run_until_parked();
    cx.read(|cx| {
        assert!(cx.has_global::<crate::shutdown::AppShutdown>());
        assert!(!cx.has_global::<crate::shutdown::ExitCoordinator>());
        let runtime = cx.global::<AppRuntime>();
        assert!(!runtime.reminders.read(cx).polling());
        assert!(runtime.focus.read(cx).running_clock().is_none());
    });
    assert!(store.tasks().unwrap().is_empty());
}

#[gpui::test]
fn quick_add_survives_blur_and_stops_quit_and_restart_until_submitted(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    for (text, count) in [("One", 1), ("Two\nThree", 3)] {
        cx.update(crate::quick_add_window::open);
        let launcher = cx.read(|cx| WindowRegistry::quick_add(cx).unwrap());
        let mut capture = gpui::VisualTestContext::from_window(launcher.into(), cx);
        if text.contains('\n') {
            cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into())));
            capture.simulate_keystrokes("secondary-v");
        } else {
            capture.simulate_input(text);
        }
        workspace.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        assert_eq!(cx.read(WindowRegistry::quick_add), Some(launcher));
        assert!(!cx.update(crate::shutdown::ExitCoordinator::quit));
        assert_eq!(cx.read(|cx| cx.active_window()), Some(launcher.into()));
        workspace.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.update(crate::shutdown::ExitCoordinator::restart);
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| cx.active_window()), Some(launcher.into()));
        assert!(!cx.read(|cx| cx.has_global::<crate::shutdown::AppShutdown>()));
        capture.simulate_keystrokes("enter");
        capture.run_until_parked();
        assert_eq!(store.tasks().unwrap().len(), count);
        assert!(cx.read(WindowRegistry::quick_add).is_none());
    }
    cx.update(crate::quick_add_window::open);
    workspace.update(cx, |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    assert!(cx.read(WindowRegistry::quick_add).is_none());
}

#[gpui::test]
fn workspace_quick_add_reuses_the_launcher_and_routes_after_its_origin_closes(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let survivor = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let origin = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let launcher = cx.update(|cx| {
        crate::quick_add_window::open(cx);
        let first = WindowRegistry::quick_add(cx).unwrap();
        crate::quick_add_window::open(cx);
        assert_eq!(WindowRegistry::quick_add(cx), Some(first));
        first
    });
    let mut capture = gpui::VisualTestContext::from_window(launcher.into(), cx);
    capture.simulate_input("From the launcher");
    origin.update(cx, |app, window, cx| {
        assert!(app.prepare_close(window, cx));
        window.remove_window();
    }).unwrap();
    capture.run_until_parked();
    cx.read(|cx| assert_eq!(WindowRegistry::mru(cx), Some(survivor)));
    capture.simulate_keystrokes("enter");
    capture.run_until_parked();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "From the launcher");
    cx.read(|cx| {
        assert!(WindowRegistry::quick_add(cx).is_none());
        assert_eq!(WindowRegistry::workspaces(cx), [survivor]);
    });
}

#[gpui::test]
fn workspace_plugin_manager_lives_until_global_shutdown(cx: &mut gpui::TestAppContext) {
    use plugin_ui::{PluginHost, PluginHostConfig};

    let store = workspace_setup(cx);
    let root = std::env::temp_dir().join(format!("fern-plugins-{}", uuid::Uuid::now_v7()));
    let manager = cx.update(|cx| {
        PluginHost::init(PluginHostConfig {
            plugins_dir: root.join("plugins"),
            registry_cache_dir: root.join("cache"),
            db_path: None,
            secrets_vault_path: root.join("test.vault"),
            secrets_key_path: root.join("test.key"),
            safe_mode: false,
            locale: "en".to_owned(),
            theme_appearance: "light".to_owned(),
            hot_reload: false,
        }, cx).unwrap();
        PluginHost::global(cx).unwrap().manager().unwrap().clone()
    });
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let second = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    for workspace in [first, second] {
        workspace.update(cx, |app, window, cx| {
            assert!(app.prepare_close(window, cx));
            window.remove_window();
        }).unwrap();
        cx.run_until_parked();
        assert!(manager.plugins().is_ok());
        cx.read(|cx| assert!(PluginHost::global(cx).unwrap().manager().is_some()));
    }
    cx.update(|cx| {
        assert!(crate::shutdown::ExitCoordinator::quit(cx));
        assert!(PluginHost::global(cx).unwrap().manager().is_none());
    });
}

#[gpui::test]
fn workspace_failed_restart_preserves_editors_and_services(cx: &mut gpui::TestAppContext) {
    let store = workspace_setup(cx);
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let second = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    let mut editor = gpui::VisualTestContext::from_window(first.into(), cx);
    editor.simulate_keystrokes("secondary-n");
    editor.simulate_input("Still here");
    cx.update(|cx| {
        let timer = cx.global::<AppRuntime>().focus.clone();
        timer.update(cx, |timer, cx| timer.start_mode(true, cx));
        let result = crate::shutdown::ExitCoordinator::launch_update(cx, || anyhow::bail!("launch failed"));
        assert!(result.is_err());
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
        assert_eq!(WindowRegistry::workspaces(cx), [second, first]);
        let runtime = cx.global::<AppRuntime>();
        assert!(runtime.reminders.read(cx).polling());
        assert!(runtime.focus.read(cx).running_clock().is_some());
    });
    first.update(cx, |app, _, cx| {
        assert_eq!(app.todo.read(cx).unavailable_task_text(cx), "Still here");
    }).unwrap();
    second.update(cx, |app, _, cx| {
        assert!(app.add_quick_task_with("After failed update", None, None, None, cx));
    }).unwrap();
    assert_eq!(store.tasks().unwrap()[0].title, "After failed update");
}
