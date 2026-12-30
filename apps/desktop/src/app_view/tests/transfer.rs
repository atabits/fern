use super::*;
use super::windows::{click, context, visual};
use crate::window_registry::Workspace;
use fern_core::{Id, TabBarMode, View};
use gpui::{TestAppContext, VisualTestContext};

fn setup(cx: &mut TestAppContext) -> (Rc<Store>, Workspace, Id, Id) {
    let store = workspace_setup(cx);
    store.update_preferences(|prefs| prefs.tab_bar = TabBarMode::Always).unwrap();
    let project = store.create_list("Workshop").unwrap().id;
    let task = store.add_task("Agenda").unwrap().id;
    store.set_list(task, Some(project)).unwrap();
    let source = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    source.update(cx, |view, window, cx| {
        view.show_view(View::List(project), window, cx);
        view.todo.update(cx, |todo, cx| todo.select(task, cx));
    }).unwrap();
    (store, source, project, task)
}

fn draft(surface: &mut VisualTestContext, text: &str) {
    surface.simulate_keystrokes("secondary-n");
    surface.simulate_input(text);
    surface.run_until_parked();
}

fn assert_draft(handle: Workspace, expected: &str, cx: &mut TestAppContext) {
    handle.update(cx, |view, _, cx| {
        assert_eq!(view.todo.read(cx).unavailable_task_text(cx), expected);
    }).unwrap();
}

#[gpui::test]
fn recovery_copies_all_deleted_project_drafts_without_discarding_them(cx: &mut TestAppContext) {
    let (store, source, project, task) = setup(cx);
    let other = store.create_list("Other").unwrap().id;
    let mut surface = visual(source, cx);
    click(&mut surface, "task-detail-comments");
    surface.simulate_input("Parked comment");
    source.update(cx, |view, win, cx| view.show_view(View::List(other), win, cx)).unwrap();
    draft(&mut surface, "Unsent task");
    source.update(cx, |view, win, cx| view.show_view(View::Inbox, win, cx)).unwrap();
    store.delete_list(project).unwrap();
    store.delete_list(other).unwrap();
    cx.update(desktop_common::data_version::data_reloaded);
    surface.run_until_parked();
    let cursor = store.changes_since(0).unwrap().1;
    for _ in 0..2 {
        assert!(!cx.update(crate::shutdown::ExitCoordinator::quit));
        surface.run_until_parked();
        click(&mut surface, "draft-return");
        click(&mut surface, "draft-return");
        let copied = cx.read_from_clipboard().unwrap().text().unwrap();
        let mut lines: Vec<_> = copied.lines().collect();
        lines.sort_unstable();
        assert_eq!(lines, ["Parked comment", "Unsent task"]);
        assert!(surface.debug_bounds("draft-exit-body").is_none());
    }
    assert!(store.comments(task).unwrap().is_empty());
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn inactive_section_comment_stays_with_its_window_when_a_tab_moves(cx: &mut TestAppContext) {
    let (store, source, project, task) = setup(cx);
    let mut first = visual(source, cx);
    source.update(cx, |view, window, cx| {
        assert!(view.select(Section::Horizons, window, cx));
        view.horizons.update(cx, |horizons, cx| horizons.open_task(task, window, cx));
    }).unwrap();
    first.run_until_parked();
    click(&mut first, "task-detail-comments");
    first.simulate_input("From Horizons");
    source.update(cx, |view, window, cx| {
        assert!(view.select(Section::Tasks, window, cx));
    }).unwrap();
    first.run_until_parked();
    assert_draft(source, "From Horizons", cx);
    context(&mut first, format!("project-tab-{project}").leak());
    click(&mut first, "tab-move-new-window");
    let destination = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    assert_ne!(source, destination);
    assert_draft(destination, "", cx);
    assert!(!cx.update(crate::shutdown::ExitCoordinator::quit));
    first.run_until_parked();
    click(&mut first, "draft-return");
    first.simulate_keystrokes("enter");
    first.run_until_parked();
    assert_eq!(store.comments(task).unwrap()[0].text, "From Horizons");
    assert_draft(source, "", cx);
}

#[gpui::test]
fn unsent_comment_moves_once_and_blocks_close_quit_and_restart(cx: &mut TestAppContext) {
    let (store, source, project, task) = setup(cx);
    let mut first = visual(source, cx);
    click(&mut first, "task-detail-comments");
    first.simulate_input("Unsent comment");
    assert_draft(source, "Unsent comment", cx);
    context(&mut first, format!("project-tab-{project}").leak());
    click(&mut first, "tab-move-new-window");
    let destination = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    assert_ne!(source, destination);
    let mut moved = visual(destination, cx);
    assert_draft(source, "", cx);
    assert_draft(destination, "Unsent comment", cx);
    destination.update(cx, |view, win, cx| view.show_view(View::Today, win, cx)).unwrap();
    moved.simulate_keystrokes("secondary-w");
    moved.run_until_parked();
    assert!(moved.debug_bounds("draft-exit-body").is_some());
    moved.simulate_keystrokes("escape");
    cx.update(crate::shutdown::ExitCoordinator::restart);
    moved.run_until_parked();
    assert!(moved.debug_bounds("draft-exit-body").is_some());
    moved.simulate_keystrokes("escape");
    assert!(!cx.update(crate::shutdown::ExitCoordinator::quit));
    moved.run_until_parked();
    click(&mut moved, "draft-return");
    assert_draft(destination, "Unsent comment", cx);
    assert!(store.comments(task).unwrap().is_empty());
    moved.simulate_keystrokes("enter");
    moved.run_until_parked();
    let comments = store.comments(task).unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "Unsent comment");
    assert_draft(destination, "", cx);
}

#[gpui::test]
fn tab_transfer_to_new_workspace_moves_selection_and_draft_once(cx: &mut TestAppContext) {
    let (store, source, project, task) = setup(cx);
    let mut surface = visual(source, cx);
    draft(&mut surface, "Workshop draft");
    let tab: &'static str = format!("project-tab-{project}").leak();
    context(&mut surface, tab);
    assert!(surface.debug_bounds("tab-move-window").is_none());
    click(&mut surface, "tab-move-new-window");
    let destination = cx.read(|cx| {
        assert_eq!(WindowRegistry::workspaces(cx).len(), 2);
        WindowRegistry::mru(cx).unwrap()
    });
    assert_ne!(source, destination);
    let mut moved = visual(destination, cx);
    assert!(surface.debug_bounds(tab).is_none());
    assert!(moved.debug_bounds(tab).is_some());
    assert!(moved.debug_bounds("section-tasks").is_some());
    destination.update(cx, |view, window, cx| {
        assert_eq!(view.window_title(cx).as_ref(), "Workshop");
        assert_eq!(view.selected_window_target(window, cx), Some(FocusedTarget::Task(task)));
    }).unwrap();
    assert_draft(source, "", cx);
    assert_draft(destination, "Workshop draft", cx);
    assert_eq!(store.tasks().unwrap().len(), 1);
    moved.simulate_keystrokes("secondary-n enter");
    moved.run_until_parked();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().any(|t| t.title == "Workshop draft" && t.list_id == Some(project)));
    assert_draft(destination, "", cx);
}

#[gpui::test]
fn tab_tear_off_requires_a_drop_on_the_target_and_escape_cancels(cx: &mut TestAppContext) {
    let (_, source, project, _) = setup(cx);
    let mut surface = visual(source, cx);
    draft(&mut surface, "Move with tab");
    let tab: &'static str = format!("project-tab-{project}").leak();
    let mods = gpui::Modifiers::default();
    let button = gpui::MouseButton::Left;
    let begin = |surface: &mut VisualTestContext| {
        let from = surface.debug_bounds(tab).unwrap().center();
        surface.simulate_mouse_move(from, None, mods);
        surface.simulate_mouse_down(from, button, mods);
        surface.simulate_mouse_move(gpui::point(from.x, from.y + px(12.)), Some(button), mods);
        surface.run_until_parked();
        let target = surface.debug_bounds("tab-tear-off").unwrap().center();
        surface.simulate_mouse_move(target, Some(button), mods);
        surface.run_until_parked();
        target
    };
    let target = begin(&mut surface);
    surface.simulate_keystrokes("escape");
    surface.simulate_mouse_up(target, button, mods);
    surface.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::workspaces), [source]);
    assert_draft(source, "Move with tab", cx);
    let target = begin(&mut surface);
    surface.simulate_mouse_up(target, button, mods);
    surface.run_until_parked();
    let destination = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    assert_ne!(destination, source);
    assert!(surface.debug_bounds(tab).is_none());
    assert_draft(source, "", cx);
    assert_draft(destination, "Move with tab", cx);
}

#[gpui::test]
fn tab_transfer_submenu_excludes_focused_windows_and_preserves_other_tabs(cx: &mut TestAppContext) {
    let (_, source, project, _) = setup(cx);
    let mut first = visual(source, cx);
    draft(&mut first, "Parked draft");
    source.update(cx, |app, window, cx| app.show_view(View::Today, window, cx)).unwrap();
    draft(&mut first, "Keep in Today");
    let destination = cx.update(|cx| WindowRouter::open(Some(View::Inbox), cx).unwrap());
    let mut second = visual(destination, cx);
    draft(&mut second, "Keep in Inbox");
    let editor = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Today, cx).unwrap());
    source.update(cx, |_, window, _| window.activate_window()).unwrap();
    first.run_until_parked();
    let tab: &'static str = format!("project-tab-{project}").leak();
    context(&mut first, tab);
    click(&mut first, "tab-move-window");
    for excluded in [source, editor] {
        assert!(first.debug_bounds(format!("tab-window-{}", excluded.window_id().as_u64()).leak()).is_none());
    }
    click(&mut first, format!("tab-window-{}", destination.window_id().as_u64()).leak());
    assert_eq!(cx.read(|cx| cx.active_window()), Some(destination.into()));
    assert!(first.debug_bounds(tab).is_none());
    assert!(second.debug_bounds(tab).is_some());
    assert_draft(source, "Keep in Today", cx);
    assert_draft(destination, "Parked draft\nKeep in Inbox", cx);
    click(&mut second, "tab-inbox");
    assert_draft(destination, "Keep in Inbox\nParked draft", cx);
    click(&mut second, tab);
    assert_draft(destination, "Parked draft\nKeep in Inbox", cx);
}

#[gpui::test]
fn tab_transfer_failed_creation_never_detaches_the_source(cx: &mut TestAppContext) {
    let (store, source, project, task) = setup(cx);
    let mut first = visual(source, cx);
    draft(&mut first, "Keep on failure");
    let mut attempted = false;
    cx.update(|cx| {
        let request = todo_ui::MoveTab { view: View::List(project), destination: None };
        WindowRouter::move_tab_with(source, request, |cx| {
            attempted = true;
            assert_eq!(source.read(cx).unwrap().window_title(cx).as_ref(), "Workshop");
            None
        }, cx);
    });
    first.run_until_parked();
    assert!(attempted);
    assert_eq!(cx.read(WindowRegistry::workspaces), [source]);
    assert!(first.debug_bounds("tab-move-failed").is_some());
    assert!(first.debug_bounds(format!("project-tab-{project}").leak()).is_some());
    assert_draft(source, "Keep on failure", cx);
    source.update(cx, |view, window, cx| {
        assert_eq!(view.selected_window_target(window, cx), Some(FocusedTarget::Task(task)));
    }).unwrap();
    first.simulate_keystrokes("enter");
    first.run_until_parked();
    assert!(store.tasks().unwrap().iter().any(|t| t.title == "Keep on failure" && t.list_id == Some(project)));
}

#[gpui::test]
fn tab_transfer_keeps_the_source_when_the_new_window_cannot_load_the_project(cx: &mut TestAppContext) {
    let (store, source, project, _) = setup(cx);
    let mut first = visual(source, cx);
    draft(&mut first, "Check the plans");
    let mut created = None;
    cx.update(|cx| {
        let request = todo_ui::MoveTab { view: View::List(project), destination: None };
        WindowRouter::move_tab_with(source, request, |cx| {
            // A peer removes the project between capture and the first read.
            store.delete_list(project).unwrap();
            created = WindowRouter::open(None, cx);
            created
        }, cx);
    });
    first.run_until_parked();
    assert!(cx.read(|cx| created.unwrap().read(cx).is_err()));
    assert_eq!(cx.read(WindowRegistry::workspaces), [source]);
    assert_draft(source, "Check the plans", cx);
    assert!(first.debug_bounds("tab-move-failed").is_some());
    assert!(first.debug_bounds(format!("project-tab-{project}").leak()).is_some());
}

#[gpui::test]
fn tab_transfer_submenu_cannot_redirect_enter_after_its_destination_closes(cx: &mut TestAppContext) {
    let (_, source, project, _) = setup(cx);
    let mut first = visual(source, cx);
    draft(&mut first, "Hold this");
    let destination = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    source.update(cx, |_, window, _| window.activate_window()).unwrap();
    let tab = format!("project-tab-{project}").leak();
    context(&mut first, tab);
    first.simulate_keystrokes("up right");
    first.run_until_parked();
    assert!(first.debug_bounds(format!("tab-window-{}", destination.window_id().as_u64()).leak()).is_some());
    destination.update(cx, |_, window, _| window.remove_window()).unwrap();
    first.run_until_parked();
    first.simulate_keystrokes("enter");
    first.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::workspaces), [source]);
    assert!(first.debug_bounds(tab).is_some());
    assert_draft(source, "Hold this", cx);
}

#[gpui::test]
fn tab_transfer_rejects_a_peer_draft_and_a_closed_destination(cx: &mut TestAppContext) {
    let (store, source, project, _) = setup(cx);
    let mut first = visual(source, cx);
    draft(&mut first, "From source");
    let destination = cx.update(|cx| WindowRouter::open(Some(View::List(project)), cx).unwrap());
    let mut second = visual(destination, cx);
    draft(&mut second, "From destination");
    let request = todo_ui::MoveTab { view: View::List(project), destination: Some(destination.window_id()) };
    cx.update(|cx| WindowRouter::request_tab_move(source, request.clone(), cx));
    cx.run_until_parked();
    assert_draft(source, "From source", cx);
    assert_draft(destination, "From destination", cx);
    assert!(first.debug_bounds("tab-move-failed").is_some());
    second.simulate_keystrokes("enter");
    second.run_until_parked();
    destination.update(cx, |app, window, cx| {
        assert!(app.prepare_close(window, cx));
        window.remove_window();
    }).unwrap();
    cx.run_until_parked();
    cx.update(|cx| WindowRouter::request_tab_move(source, request, cx));
    cx.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::workspaces), [source]);
    assert_draft(source, "From source", cx);
    assert!(first.debug_bounds(format!("project-tab-{project}").leak()).is_some());
    assert_eq!(store.tasks().unwrap().len(), 2);
}
