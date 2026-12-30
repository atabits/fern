use std::time::Duration;

use fern_core::View;
use gpui::{TestAppContext, size};

use super::*;
use crate::session_restore::{self, SavedWindow};
use crate::shutdown::ExitCoordinator;
use crate::window_registry::Workspace;

fn snapshot(dir: &std::path::Path, store: &Store, cx: &mut TestAppContext) -> Vec<SavedWindow> {
    cx.update(|cx| {
        SessionRestore::start(dir, cx);
        SessionRestore::stop(cx);
    });
    session_restore::load(dir, false, store)
}

fn close_all(cx: &mut TestAppContext) {
    for doc in cx.read(WindowRegistry::documents) {
        doc.update(cx, |v, window, cx| {
            assert!(v.prepare_close(window, cx));
            window.remove_window();
        })
        .unwrap();
    }
    cx.run_until_parked();
    assert!(cx.read(WindowRegistry::documents).is_empty());
}

fn tabs(window: Workspace, cx: &mut TestAppContext) -> todo_ui::WindowTabs {
    window.update(cx, |v, _, cx| v.todo.read(cx).window_tabs()).unwrap()
}

#[gpui::test]
fn session_restores_independent_workspaces_and_focused_targets_in_mru_order(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = workspace_setup(cx);
    let a = store.create_list("Working").unwrap().id;
    let b = store.create_list("Reading").unwrap().id;
    let task = store.add_task("Personal title").unwrap().id;
    let cursor = store.changes_since(0).unwrap().1;
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    first
        .update(cx, |v, window, cx| {
            v.show_view(View::List(a), window, cx);
            v.todo.update(cx, |todo, cx| todo.toggle_lists(cx));
        })
        .unwrap();
    let owner = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Task(task), cx).unwrap());
    let second = cx.update(|cx| WindowRouter::open(Some(View::List(b)), cx).unwrap());
    second.update(cx, |v, window, cx| assert!(v.select(Section::Calendar, window, cx))).unwrap();
    cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Today, cx).unwrap());
    owner.update(cx, |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    let before = cx.read(|cx| {
        WindowRegistry::by_recency(cx)
            .into_iter()
            .map(|handle| handle.read(cx).unwrap().session_document(cx))
            .collect::<Vec<_>>()
    });
    assert!(matches!(before[0], Document::Focused { target: FocusedTarget::Task(_), .. }));
    let session = snapshot(dir.path(), &store, cx);
    assert_eq!(session.len(), 4);
    assert!(session_restore::load(dir.path(), true, &store).is_empty());
    let json = std::fs::read_to_string(dir.path().join("window-session.json")).unwrap();
    assert!(!json.contains("Personal title") && !json.contains("Working"));
    close_all(cx);
    let restored = cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.run_until_parked();
    let workspaces = cx.read(|cx| {
        let docs = WindowRegistry::by_recency(cx);
        assert_eq!(docs.len(), 4);
        assert_eq!(docs.first(), Some(&restored));
        assert_eq!(WindowRegistry::entity(FocusedTarget::Task(task), cx), Some(restored));
        assert_eq!(cx.active_window(), Some(restored.into()));
        for (handle, original) in docs.iter().zip(&before) {
            let current = handle.read(cx).unwrap().session_document(cx);
            match (&current, original) {
                (
                    Document::Workspace { section, tabs, .. },
                    Document::Workspace { section: old, tabs: previous, .. },
                ) => {
                    assert_eq!(section, old);
                    assert_eq!(tabs.active, previous.active);
                    assert_eq!(tabs.open, previous.open);
                    assert_eq!(tabs.sidebar, previous.sidebar);
                }
                _ => assert_eq!(current, *original),
            }
        }
        WindowRegistry::workspaces(cx)
    });
    assert_eq!(workspaces.len(), 2);
    assert_eq!(tabs(workspaces[0], cx).open, [b]);
    assert_eq!(tabs(workspaces[1], cx).open, [a]);
    assert!(tabs(workspaces[0], cx).sidebar);
    assert!(!tabs(workspaces[1], cx).sidebar);
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn session_debounces_bounds_excludes_closed_windows_and_flushes_latest_on_quit(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let second = cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Calendar, cx).unwrap());
    cx.update(|cx| SessionRestore::start(dir.path(), cx));
    cx.run_until_parked();
    let file = dir.path().join("window-session.json");
    for width in [1010., 1120., 1250.] {
        cx.simulate_window_resize(first.into(), size(px(width), px(610.)));
        cx.run_until_parked();
        cx.background_executor.advance_clock(Duration::from_millis(150));
        cx.run_until_parked();
        assert!(!file.exists());
    }
    cx.background_executor.advance_clock(Duration::from_millis(410));
    cx.run_until_parked();
    let saved = session_restore::load(dir.path(), false, &store);
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().any(|entry| entry.bounds.bounds.size == size(px(1250.), px(610.))));
    cx.simulate_keystrokes(second.into(), "secondary-w");
    cx.run_until_parked();
    assert_eq!(session_restore::load(dir.path(), false, &store).len(), 1);
    cx.simulate_window_resize(first.into(), size(px(1140.), px(720.)));
    cx.update(|cx| assert!(ExitCoordinator::quit(cx)));
    cx.run_until_parked();
    let saved = session_restore::load(dir.path(), false, &store);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].bounds.bounds.size, size(px(1140.), px(720.)));
}

#[gpui::test]
fn session_does_not_write_or_discard_a_pending_draft_during_cancelled_quit(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let mut surface = windows::visual(first, cx);
    surface.simulate_keystrokes("secondary-n");
    surface.simulate_input("Private unsent content");
    cx.update(|cx| {
        SessionRestore::start(dir.path(), cx);
        assert!(!ExitCoordinator::quit(cx));
    });
    cx.run_until_parked();
    surface.simulate_keystrokes("escape");
    surface.run_until_parked();
    cx.background_executor.advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    let json = std::fs::read_to_string(dir.path().join("window-session.json")).unwrap();
    assert!(!json.contains("Private unsent content"));
    first
        .update(cx, |view, _, cx| {
            assert_eq!(view.todo.read(cx).unavailable_task_text(cx), "Private unsent content");
            assert!(cx.has_global::<SessionRestore>());
        })
        .unwrap();
    assert!(store.tasks().unwrap().is_empty());
}

#[gpui::test]
fn session_skips_missing_and_trashed_entities_and_only_opens_a_workspace_for_a_link(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = workspace_setup(cx);
    let task = store.add_task("Discarded").unwrap().id;
    let project = store.create_list("Deleted").unwrap().id;
    let linked = store.add_task("Destination").unwrap().id;
    cx.update(|cx| {
        AppRuntime::install(store.clone(), store.preferences().unwrap(), cx);
        for target in [FocusedTarget::Task(task), FocusedTarget::Project(project), FocusedTarget::Focus] {
            WindowRouter::open_focused(target, cx).unwrap();
        }
    });
    assert_eq!(snapshot(dir.path(), &store, cx).len(), 3);
    close_all(cx);
    store.delete_task(task).unwrap();
    store.delete_list(project).unwrap();
    let session = session_restore::load(dir.path(), false, &store);
    assert_eq!(session.len(), 1);
    store.purge_task(task).unwrap();
    assert_eq!(session_restore::load(dir.path(), false, &store).len(), 1);
    let front = cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::documents), [front]);
    assert!(cx.read(WindowRegistry::mru).is_none());
    close_all(cx);
    let linked_window =
        cx.update(|cx| WindowRouter::launch(false, Some(DeepLink::Task(linked)), &session, cx).unwrap());
    cx.run_until_parked();
    linked_window
        .update(cx, |view, window, cx| {
            assert_eq!(WindowRegistry::documents(cx).len(), 2);
            assert_eq!(WindowRegistry::workspaces(cx), [linked_window]);
            assert_eq!(view.selected_window_target(window, cx), Some(FocusedTarget::Task(linked)));
        })
        .unwrap();
}

#[gpui::test]
fn invalid_session_uses_normal_single_window_launch_and_preserves_legacy_tabs(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let id = store.create_list("Existing").unwrap().id;
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    first.update(cx, |view, window, cx| view.show_view(View::List(id), window, cx)).unwrap();
    close_all(cx);
    for raw in [r#"{"version":1,"windows":["#, r#"{"version":888,"windows":[]}"#, r#"{"version":1,"windows":[{}]}"#] {
        std::fs::write(dir.path().join("window-session.json"), raw).unwrap();
        let session = session_restore::load(dir.path(), false, &store);
        assert!(session.is_empty());
        let window = cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
        assert_eq!(cx.read(WindowRegistry::documents), [window]);
        assert_eq!(tabs(window, cx).active, format!("list:{id}"));
        close_all(cx);
    }
}

#[gpui::test]
fn restored_tab_order_and_selection_are_independent_of_the_legacy_slot(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    store.update_preferences(|prefs| prefs.tab_bar = fern_core::TabBarMode::Always).unwrap();
    let a = store.create_list("A").unwrap().id;
    let b = store.create_list("B").unwrap().id;
    let c = store.create_list("C").unwrap().id;
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let second = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    for (window, projects) in [(first, [a, b, a]), (second, [b, c, b])] {
        window
            .update(cx, |view, window, cx| {
                for project in projects {
                    view.show_view(View::List(project), window, cx);
                }
            })
            .unwrap();
    }
    let session = snapshot(dir.path(), &store, cx);
    close_all(cx);
    // Change the legacy single-window fallback before reopening both documents.
    let legacy = cx.update(|cx| WindowRouter::launch(false, None, &[], cx).unwrap());
    legacy.update(cx, |v, window, cx| v.show_view(View::List(c), window, cx)).unwrap();
    close_all(cx);
    cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.run_until_parked();
    let restored = cx.read(WindowRegistry::workspaces);
    assert_eq!(restored.len(), 2);
    for (window, projects) in [(restored[0], [b, c]), (restored[1], [a, b])] {
        let current = tabs(window, cx);
        assert_eq!(current.open, projects);
        assert_eq!(current.active, format!("list:{}", projects[0]));
    }
    restored[1].update(cx, |v, window, cx| v.show_view(View::List(c), window, cx)).unwrap();
    assert_eq!(tabs(restored[1], cx).open, [a, b, c]);
    assert_eq!(tabs(restored[0], cx).open, [b, c]);
}

#[gpui::test]
fn hidden_tab_bar_restores_live_projects_and_falls_back_for_missing_ones(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    store.update_preferences(|prefs| prefs.tab_bar = fern_core::TabBarMode::Never).unwrap();
    let keep = store.create_list("Keep").unwrap().id;
    let remove = store.create_list("Remove").unwrap().id;
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    first.update(cx, |view, window, cx| view.show_view(View::List(keep), window, cx)).unwrap();
    let second = cx.update(|cx| WindowRouter::open(Some(View::List(remove)), cx).unwrap());
    assert!(tabs(first, cx).open.is_empty());
    assert!(tabs(second, cx).open.is_empty());
    let session = snapshot(dir.path(), &store, cx);
    close_all(cx);
    store.delete_list(remove).unwrap();
    cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.run_until_parked();
    let restored = cx.read(WindowRegistry::workspaces);
    assert_eq!(restored.len(), 2);
    assert_eq!(tabs(restored[0], cx).active, "inbox");
    assert_eq!(tabs(restored[1], cx).active, format!("list:{keep}"));
    assert!(tabs(restored[1], cx).open.is_empty());
}

#[gpui::test]
fn plugin_sessions_use_live_contributions_and_new_views_per_window(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    let second = cx.update(|cx| WindowRouter::open(None, cx).unwrap());
    cx.update(|cx| {
        PluginBus::update(cx, |bus| {
            bus.sidebar_views.push(desktop_common::plugin_bus::PluginSidebarViewSpec {
                plugin_id: "shelf".into(),
                view_id: "list".into(),
                title: "Reading shelf".into(),
                icon_svg: None,
            });
        });
    });
    let panel = Section::Plugin { plugin_id: "shelf".into(), view_id: "list".into() };
    for handle in [first, second] {
        handle.update(cx, |v, window, cx| assert!(v.select(panel.clone(), window, cx))).unwrap();
    }
    let session = snapshot(dir.path(), &store, cx);
    close_all(cx);
    cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.run_until_parked();
    cx.read(|cx| {
        let handles = WindowRegistry::workspaces(cx);
        let view = |handle: Workspace| {
            let app = handle.read(cx).unwrap();
            assert_eq!(app.section, panel);
            app.plugin_views[&("shelf".into(), "list".into())].entity_id()
        };
        assert_eq!(handles.len(), 2);
        assert_ne!(view(handles[0]), view(handles[1]));
    });
    close_all(cx);
    cx.update(|cx| {
        PluginBus::update(cx, |bus| bus.sidebar_views.clear());
        WindowRouter::launch(false, None, &session, cx).unwrap();
    });
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(WindowRegistry::workspaces(cx).len(), 2);
        for handle in WindowRegistry::workspaces(cx) {
            let app = handle.read(cx).unwrap();
            assert_eq!(app.section, Section::Tasks);
            assert!(app.plugin_views.is_empty());
        }
    });
}

#[gpui::test]
fn launch_link_replaces_statistics_in_the_mru_workspace_without_opening_a_duplicate(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let task = store.add_task("Linked item").unwrap().id;
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    first.update(cx, |v, window, cx| v.show_view(View::Tomorrow, window, cx)).unwrap();
    let second = cx.update(|cx| WindowRouter::open(Some(View::Today), cx).unwrap());
    second.update(cx, |v, window, cx| v.open_statistics(window, cx)).unwrap();
    cx.update(|cx| WindowRouter::open_focused(FocusedTarget::Calendar, cx).unwrap());
    let session = snapshot(dir.path(), &store, cx);
    close_all(cx);
    let front = cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(WindowRegistry::entity(FocusedTarget::Calendar, cx), Some(front));
        assert!(WindowRegistry::mru(cx).unwrap().read(cx).unwrap().statistics_open);
    });
    close_all(cx);
    let linked = cx.update(|cx| WindowRouter::launch(false, Some(DeepLink::Task(task)), &session, cx).unwrap());
    cx.run_until_parked();
    linked
        .update(cx, |v, window, cx| {
            assert_eq!(WindowRegistry::by_recency(cx).len(), 3);
            assert_eq!(WindowRegistry::mru(cx), Some(linked));
            assert!(!v.statistics_open);
            assert_eq!(v.selected_window_target(window, cx), Some(FocusedTarget::Task(task)));
        })
        .unwrap();
    let other = cx.read(|cx| WindowRegistry::workspaces(cx)[1]);
    assert_eq!(tabs(other, cx).active, "tomorrow");
    close_all(cx);
    let onboarding = cx.update(|cx| WindowRouter::launch(true, None, &session, cx).unwrap());
    assert_eq!(cx.read(WindowRegistry::documents), [onboarding]);
    assert_eq!(cx.read(WindowRegistry::mru), Some(onboarding));
}

#[gpui::test]
fn focused_only_restore_keeps_reload_silent_and_routes_tray_and_ipc_to_a_workspace(cx: &mut TestAppContext) {
    use crate::single_instance::IpcCommand;
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let task = store.add_task("Linked from IPC").unwrap().id;
    cx.update(|cx| {
        AppRuntime::install(store.clone(), store.preferences().unwrap(), cx);
        WindowRouter::open_focused(FocusedTarget::Today, cx).unwrap();
    });
    let session = snapshot(dir.path(), &store, cx);
    close_all(cx);
    let editor = cx.update(|cx| WindowRouter::launch(false, None, &session, cx).unwrap());
    cx.update(|cx| crate::handle_ipc_command(IpcCommand::Reload, cx));
    cx.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::documents), [editor]);
    let (tx, rx) = futures::channel::mpsc::unbounded();
    cx.update(|cx| crate::tray::connect(rx, store.clone(), cx));
    tx.unbounded_send(crate::tray::TrayAction::Activate).unwrap();
    cx.run_until_parked();
    let workspace = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    cx.update(|cx| crate::handle_ipc_command(IpcCommand::Activate, cx));
    cx.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::workspaces), [workspace]);
    cx.simulate_keystrokes(workspace.into(), "secondary-w");
    cx.run_until_parked();
    assert_eq!(cx.read(WindowRegistry::documents), [editor]);
    cx.update(|cx| crate::handle_ipc_command(IpcCommand::DeepLink(fern_core::link::task_link(task)), cx));
    cx.run_until_parked();
    let destination = cx.read(|cx| WindowRegistry::mru(cx).unwrap());
    destination
        .update(cx, |v, window, cx| {
            assert_eq!(WindowRegistry::entity(FocusedTarget::Today, cx), Some(editor));
            assert_eq!(WindowRegistry::workspaces(cx), [destination]);
            assert_eq!(v.selected_window_target(window, cx), Some(FocusedTarget::Task(task)));
        })
        .unwrap();
}

#[gpui::test]
fn closing_last_document_preserves_saved_session(cx: &mut TestAppContext) {
    let store = workspace_setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let first = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.update(|cx| SessionRestore::start(dir.path(), cx));
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(Duration::from_millis(410));
    cx.run_until_parked();
    let before = session_restore::load(dir.path(), false, &store);
    assert_eq!(before.len(), 1);
    // Close before the next debounced write. Restore the final route and geometry.
    let expected = first
        .update(cx, |v, window, cx| {
            assert!(v.select(Section::Calendar, window, cx));
            v.session_document(cx)
        })
        .unwrap();
    assert_ne!(expected, before[0].document);
    cx.simulate_window_resize(first.into(), size(px(1170.), px(680.)));
    close_all(cx);
    cx.update(|cx| {
        SessionRestore::stop(cx);
    });
    let saved = session_restore::load(dir.path(), false, &store);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].document, expected);
    assert_eq!(saved[0].bounds.bounds.size, size(px(1170.), px(680.)));
}
