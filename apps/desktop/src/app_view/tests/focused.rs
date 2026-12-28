use super::*;
use super::windows::{click, context, visual};
use crate::window_registry::Workspace;
use gpui::{TestAppContext, size};

fn focused(target: FocusedTarget, cx: &mut TestAppContext) -> Workspace {
    cx.read(|cx| WindowRegistry::entity(target, cx).unwrap_or_else(|| panic!("missing {target:?}")))
}

#[gpui::test]
fn focused_note_reuses_editor_on_expand_and_preserves_text_across_a_peer_commit(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let id = store.add_task("Note").unwrap().id;
    store.set_kind(id, fern_core::Kind::Note).unwrap();
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = visual(workspace, cx);
    workspace.update(cx, |view, window, cx| view.open_task(id, window, cx)).unwrap();
    first.simulate_keystrokes("secondary-shift-o");
    first.run_until_parked();
    let target = FocusedTarget::Task(id);
    let handle = focused(target, cx);
    let mut editor = visual(handle, cx);
    editor.simulate_resize(size(px(424.), px(682.)));
    assert!(editor.debug_bounds("focused-header").is_some());
    assert!(editor.debug_bounds("task-detail-title").is_some());
    assert!(editor.debug_bounds("task-notes-editor").is_some());
    assert!(editor.debug_bounds("section-tasks").is_none());
    assert!(editor.debug_bounds("todo-task-header").is_none());
    assert!(editor.debug_bounds("lists-item-view-Inbox").is_none());
    editor.simulate_input("Local **Markdown**");
    store.set_title(id, "Updated elsewhere").unwrap();
    cx.update(desktop_common::data_version::data_reloaded);
    cx.run_until_parked();
    handle.update(cx, |view, _, cx| assert_eq!(view.window_title(cx).as_ref(), "Updated elsewhere")).unwrap();
    workspace.update(cx, |_, window, _| window.activate_window()).unwrap();
    first.simulate_keystrokes("secondary-shift-o");
    cx.run_until_parked();
    assert_eq!(focused(target, cx), handle);
    cx.read(|cx| {
        assert_eq!(WindowRegistry::workspaces(cx), [workspace]);
        assert_eq!(WindowRegistry::documents(cx).len(), 2);
        assert_eq!(cx.active_window(), Some(handle.into()));
    });
    let todo = handle.update(cx, |view, _, _| view.todo.entity_id()).unwrap();
    click(&mut editor, "focused-expand");
    // A tiling compositor can leave the expanded window at its old size.
    editor.simulate_resize(size(px(572.), px(702.)));
    editor.run_until_parked();
    assert!(editor.debug_bounds("task-detail-title").is_some());
    let row = editor.debug_bounds(format!("task-row-{id}").leak()).unwrap();
    assert!(row.size.width > px(240.));
    editor.simulate_resize(size(px(1280.), px(760.)));
    assert!(editor.debug_bounds("focused-header").is_none());
    assert!(editor.debug_bounds("section-tasks").is_some());
    assert!(editor.debug_bounds("task-detail-title").is_some());
    handle.update(cx, |view, window, cx| {
        assert_eq!(WindowRegistry::mru(cx), Some(handle));
        assert!(WindowRegistry::entity(target, cx).is_none());
        assert_eq!(view.todo.entity_id(), todo);
        assert_eq!(view.selected_window_target(window, cx), Some(target));
        assert!(view.prepare_close(window, cx));
    }).unwrap();
    let saved = store.task(id).unwrap().unwrap();
    assert_eq!(saved.notes, "Local **Markdown**");
    assert_eq!(saved.title, "Updated elsewhere");
}

#[gpui::test]
fn focused_note_blocks_close_when_the_workspace_just_saved_conflicting_text(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let id = store.add_task("Meeting notes").unwrap().id;
    store.set_kind(id, fern_core::Kind::Note).unwrap();
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = visual(workspace, cx);
    workspace.update(cx, |view, window, cx| view.open_task(id, window, cx)).unwrap();
    let handle = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Task(id), cx).unwrap());
    let mut editor = visual(handle, cx);
    editor.simulate_input("Editor version");
    click(&mut first, "task-notes-editor");
    first.simulate_input("Workspace version");
    first.simulate_keystrokes("secondary-w");
    first.run_until_parked();
    assert_eq!(store.task(id).unwrap().unwrap().notes, "Workspace version");
    assert!(!editor.simulate_close());
    editor.run_until_parked();
    assert!(editor.debug_bounds("text-conflict-actions").is_some());
    assert_eq!(cx.read(WindowRegistry::documents), [handle]);
    editor.simulate_keystrokes("enter");
    assert!(cx.read_from_clipboard().unwrap().text().unwrap().contains("Editor version"));
    assert_eq!(store.task(id).unwrap().unwrap().notes, "Workspace version");
    editor.simulate_keystrokes("tab enter");
    editor.run_until_parked();
    assert_eq!(store.task(id).unwrap().unwrap().notes, "Editor version");
    assert!(editor.simulate_close());
}

#[gpui::test]
fn focused_project_registers_separately_and_pin_is_local_and_capability_gated(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let id = store.create_list("Project").unwrap().id;
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = visual(workspace, cx);
    context(&mut first, format!("lists-item-list-{id}").leak());
    click(&mut first, "list-menu-focused-window");
    let target = FocusedTarget::Project(id);
    let handle = focused(target, cx);
    let mut project = visual(handle, cx);
    assert!(project.debug_bounds("todo-header-toggle-sidebar").is_none());
    assert!(project.debug_bounds("project-tabs-add").is_none());
    assert!(project.debug_bounds("task-single-title").is_some());
    assert!(project.debug_bounds("focused-pin").is_none());
    assert!(cx.update(WindowRouter::toggle_focused_pin));
    handle.update(cx, |view, _, cx| {
        assert!(!view.always_on_top);
        // The test platform has no native handle. Exercise both presentations.
        view.focused.as_mut().unwrap().supports_topmost = true;
        cx.notify();
    }).unwrap();
    project.run_until_parked();
    click(&mut project, "focused-pin");
    handle.update(cx, |view, _, _| assert!(view.always_on_top)).unwrap();
    workspace.update(cx, |view, window, cx| {
        assert!(!view.always_on_top);
        view.show_view(fern_core::View::List(id), window, cx);
    }).unwrap();
    first.simulate_keystrokes("secondary-shift-o");
    cx.run_until_parked();
    assert_eq!(focused(target, cx), handle);
    assert_eq!(cx.read(|cx| WindowRegistry::documents(cx).len()), 2);
    assert!(cx.update(WindowRouter::toggle_focused_pin));
    handle.update(cx, |view, _, _| assert!(!view.always_on_top)).unwrap();
    click(&mut project, "focused-pin");
    click(&mut project, "focused-expand");
    assert!(!cx.update(WindowRouter::toggle_focused_pin));
    handle.update(cx, |view, _, cx| {
        assert!(!view.always_on_top);
        assert_eq!(view.window_title(cx).as_ref(), "Project");
        assert_eq!(WindowRegistry::workspaces(cx), [handle, workspace]);
    }).unwrap();
}

#[gpui::test]
fn focused_menu_search_and_rail_actions_keep_the_origin_unchanged(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let id = store.add_task("Read the agenda").unwrap().id;
    let note = store.add_task("Meeting notes").unwrap().id;
    store.set_kind(note, fern_core::Kind::Note).unwrap();
    store.set_setting("calendar_sidebar", "1").unwrap();
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = visual(workspace, cx);
    context(&mut first, format!("task-row-{note}").leak());
    click(&mut first, "task-menu-new-window");
    let note_window = focused(FocusedTarget::Task(note), cx);
    workspace.update(cx, |app, window, cx| app.open_task(id, window, cx)).unwrap();
    first.run_until_parked();
    click(&mut first, "task-detail-more");
    click(&mut first, "task-menu-more-new-window");
    let task_window = focused(FocusedTarget::Task(id), cx);
    assert_ne!(task_window, note_window);

    for (query, keys, target) in [
        ("Open in New Window", "enter", FocusedTarget::Task(id)),
        ("Meeting notes", "secondary-shift-o", FocusedTarget::Task(note)),
        ("Today", "enter", FocusedTarget::Today),
    ] {
        first.simulate_keystrokes("secondary-k");
        first.simulate_input(query);
        first.simulate_keystrokes(keys);
        first.run_until_parked();
        let handle = focused(target, cx);
        assert_eq!(cx.read(|cx| cx.active_window()), Some(handle.into()));
        workspace.update(cx, |app, _, _| assert!(app.search.is_none())).unwrap();
    }
    for (selector, target, section) in [
        ("section-calendar", FocusedTarget::Calendar, Section::Calendar),
        ("section-pomodoro", FocusedTarget::Focus, Section::Pomodoro),
    ] {
        context(&mut first, selector);
        click(&mut first, "rail-window-menu");
        let handle = focused(target, cx);
        let mut surface = visual(handle, cx);
        assert!(surface.debug_bounds("section-tasks").is_none());
        assert!(surface.debug_bounds("focused-header").is_some());
        if target == FocusedTarget::Calendar {
            assert!(surface.debug_bounds("calendar-toolbar").is_some());
            assert!(surface.debug_bounds("calendar-sidebar").is_none());
        }
        let timer = handle.update(cx, |view, _, cx| {
            assert_eq!(view.section, section);
            assert_eq!(view.timer, cx.global::<AppRuntime>().focus);
            view.timer.entity_id()
        }).unwrap();
        click(&mut surface, "focused-expand");
        handle.update(cx, |view, _, cx| {
            assert!(WindowRegistry::entity(target, cx).is_none());
            assert_eq!(view.section, section);
            assert_eq!(view.timer.entity_id(), timer);
        }).unwrap();
        assert!(surface.debug_bounds("section-tasks").is_some());
        if target == FocusedTarget::Calendar {
            assert!(surface.debug_bounds("calendar-sidebar").is_some());
        }
    }
    workspace.update(cx, |view, _, cx| {
        assert_eq!(view.section, Section::Tasks);
        assert_eq!(WindowRegistry::documents(cx).len(), 6);
        assert_eq!(WindowRegistry::workspaces(cx).len(), 3);
    }).unwrap();
}

#[gpui::test]
fn focused_matrix_menu_and_shortcut_open_the_same_selected_task(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let id = store.add_task("Quadrant task").unwrap().id;
    store.set_priority(id, fern_core::Priority::High).unwrap();
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut surface = visual(workspace, cx);
    workspace.update(cx, |app, window, cx| {
        assert!(app.select(Section::Matrix, window, cx));
    }).unwrap();
    surface.run_until_parked();
    context(&mut surface, format!("matrix-task-{id}").leak());
    click(&mut surface, "matrix-task-new-window");
    let editor = focused(FocusedTarget::Task(id), cx);
    workspace.update(cx, |view, window, _| {
        assert_eq!(view.section, Section::Matrix);
        window.activate_window();
    }).unwrap();
    surface.simulate_keystrokes("secondary-shift-o");
    surface.run_until_parked();
    assert_eq!(cx.read(|cx| cx.active_window()), Some(editor.into()));
    assert_eq!(cx.read(WindowRegistry::documents), [workspace, editor]);
}

#[gpui::test]
fn focused_task_tracks_trash_restore_and_closes_after_the_last_workspace(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let task = store.add_task("First").unwrap().id;
    store.add_task("Another task").unwrap();
    cx.update(|cx| cx.global_mut::<crate::tray::TrayPrefs>().minimize_to_tray = false);
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let handle = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Task(task), cx).unwrap());
    let mut editor = visual(handle, cx);
    store.delete_task(task).unwrap();
    cx.update(desktop_common::data_version::data_reloaded);
    editor.run_until_parked();
    assert!(editor.debug_bounds("focused-unavailable").is_some());
    assert!(editor.debug_bounds("task-detail-title").is_none());
    store.restore_task(task).unwrap();
    cx.update(desktop_common::data_version::data_reloaded);
    editor.run_until_parked();
    assert!(editor.debug_bounds("task-detail-title").is_some());
    cx.simulate_keystrokes(workspace.into(), "secondary-w");
    cx.run_until_parked();
    cx.read(|cx| {
        assert!(WindowRegistry::mru(cx).is_none());
        assert_eq!(WindowRegistry::documents(cx), [handle]);
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
    });
    handle.update(cx, |app, _, cx| {
        app.reminders.update(cx, |reminders, cx| {
            reminders.push_active_alerts(vec![Notice {
                target: Target::Task(task),
                title: "First".into(),
                at: chrono::Local::now().naive_local(),
                constant: true,
                has_goal: false,
            }], cx);
        });
    }).unwrap();
    editor.run_until_parked();
    let alert = editor.debug_bounds("active-reminder-alerts").unwrap();
    assert!(alert.top() > editor.debug_bounds("focused-header").unwrap().bottom());
    cx.simulate_keystrokes(handle.into(), "secondary-w");
    cx.run_until_parked();
    cx.read(|cx| {
        assert!(WindowRegistry::documents(cx).is_empty());
        assert_eq!(cx.has_global::<crate::shutdown::AppShutdown>(), !cfg!(target_os = "macos"));
    });
}

#[gpui::test]
fn focused_drafts_guard_close_and_quit_even_if_the_project_disappears(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let project = store.create_list("A project").unwrap().id;
    let workspace = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut first = visual(workspace, cx);
    first.simulate_keystrokes("secondary-n");
    first.simulate_input("Inbox draft");
    let handle = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Project(project), cx).unwrap());
    let mut surface = visual(handle, cx);
    surface.simulate_keystrokes("secondary-n");
    surface.simulate_input("Keep this draft");
    surface.simulate_keystrokes("secondary-w");
    surface.run_until_parked();
    assert!(surface.debug_bounds("draft-exit-body").is_some());
    surface.simulate_keystrokes("escape");
    store.delete_list(project).unwrap();
    cx.update(desktop_common::data_version::data_reloaded);
    surface.run_until_parked();
    assert!(surface.debug_bounds("focused-unavailable").is_some());
    cx.simulate_keystrokes(workspace.into(), "secondary-q");
    surface.run_until_parked();
    assert!(first.debug_bounds("draft-exit-body").is_some());
    assert!(surface.debug_bounds("draft-exit-body").is_none());
    click(&mut first, "draft-leave");
    assert!(surface.debug_bounds("draft-exit-body").is_some());
    click(&mut surface, "draft-return");
    workspace.update(cx, |view, _, cx| {
        assert!(!cx.has_global::<crate::shutdown::ExitCoordinator>());
        assert_eq!(view.todo.read(cx).unavailable_task_text(cx), "Inbox draft");
    }).unwrap();
    handle.update(cx, |view, _, cx| {
        assert!(view.draft_exit.is_some());
        assert_eq!(view.todo.read(cx).unavailable_task_text(cx), "Keep this draft");
        assert!(!cx.has_global::<crate::shutdown::AppShutdown>());
    }).unwrap();
    assert!(store.tasks().unwrap().is_empty());
}
