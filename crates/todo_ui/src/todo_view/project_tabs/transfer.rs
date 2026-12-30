//! A move is staged while the source still owns every editor. The shell
//! confirms the destination loaded before allowing the source to detach.
use super::*;
use drafts::TabDraft;
use gpui::WindowId;

#[derive(Clone)]
pub struct MoveTab {
    pub view: View,
    pub destination: Option<WindowId>,
}

impl gpui::EventEmitter<MoveTab> for TodoView {}

/// An in-memory snapshot, with no window, editor or scroll handles.
pub struct TabTransfer {
    view: View,
    position: Option<Position>,
    draft: TabDraft,
    layout: Vec<(String, Option<String>)>,
}

impl TodoView {
    fn can_move_tab(&self, view: &View) -> bool {
        let route = Route::current(view);
        self.focused.is_none() && !self.draft_exit_open() && !self.quick_add.submitting_task
            && self.load_error.is_none() && self.loaded_view.as_ref() == Some(&self.view)
            && route != Route::Current && self.tab_routes().contains(&route)
            && !matches!(view, View::List(id) if self.is_list_archived(*id))
    }

    pub fn prepare_tab_move(&self, view: &View, cx: &App) -> Option<TabTransfer> {
        if !self.can_move_tab(view) {
            return None;
        }
        let position = if self.view == *view {
            Some(self.current_tab_position())
        } else {
            self.projects.positions.iter().find(|p| p.view == *view).cloned()
        };
        // A new workspace already inherits the saved layout. Carry over
        // per-window changes for this route only, including cleared keys.
        let mut layout = Vec::new();
        if let Some(settings) = &self.local_layout {
            let key = Self::key_for_view(view);
            let mut keys = Self::view_setting_keys(&key);
            keys.push(format!("timeline_scale:{key}"));
            keys.extend(["kanban:column_size", "kanban:column_color", "kanban:quick_add"].map(String::from));
            layout.extend(keys.into_iter().map(|key| {
                let value = settings.get(&key).cloned();
                (key, value)
            }));
        }
        Some(TabTransfer { view: view.clone(), position, draft: self.tab_draft(view, cx), layout })
    }

    pub fn can_receive_tab(&self, transfer: &TabTransfer, cx: &App) -> bool {
        self.focused.is_none() && !self.draft_exit_open() && !self.quick_add.submitting_task
            && (transfer.draft == TabDraft::default() || !self.has_tab_draft(&transfer.view, cx))
    }

    /// Navigate before detaching. A missing project, failed read or conflicting
    /// destination draft leaves the source intact.
    pub fn stage_tab_move(&mut self, transfer: &TabTransfer, new_window: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.can_receive_tab(transfer, cx) {
            return false;
        }
        if new_window && let Some(layout) = &mut self.local_layout {
            let layout = std::sync::Arc::make_mut(layout);
            for (key, value) in &transfer.layout {
                if let Some(value) = value {
                    layout.insert(key.clone(), value.clone());
                } else {
                    layout.remove(key);
                }
            }
        }
        self.close_project_menu(window, cx);
        if self.view == transfer.view {
            self.reload_inner(false, false, cx);
        } else if new_window {
            self.select_view(transfer.view.clone(), window, cx);
        } else {
            self.select_tab_destination(transfer.view.clone(), window, cx);
        }
        if self.view != transfer.view || self.loaded_view.as_ref() != Some(&transfer.view)
            || self.load_error.is_some() || self.is_current_view_archived_list()
        {
            return false;
        }
        if let View::List(id) = self.view && self.preferences.tab_bar != TabBarMode::Never {
            if let Err(err) = self.projects.saved.keep_local(&self.store, id) {
                desktop_common::logging::log_warn("project_tabs", format!("cannot open transferred project: {err:#}"));
                return false;
            }
            self.refresh_project_shortcuts(cx);
        }
        self.can_receive_tab(transfer, cx)
    }

    /// Remove just the local slot. A shared pin stays in every workspace,
    /// and a move does not add an entry to the closed-tabs undo stack.
    pub fn detach_tab(&mut self, transfer: &TabTransfer, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let view = &transfer.view;
        if !self.can_move_tab(view) || self.tab_draft(view, cx) != transfer.draft {
            return false;
        }
        let route = Route::current(view);
        let active = self.view == *view;
        if active {
            let routes = self.tab_routes();
            let Some(slot) = routes.iter().position(|r| *r == route) else { return false };
            let next = routes[slot + 1..].iter().chain(routes[..slot].iter().rev())
                .find_map(|r| r.view()).unwrap_or(if *view == View::Inbox { View::Today } else { View::Inbox });
            self.projects.opening_tab = true;
            self.select_view(next, window, cx);
            self.projects.opening_tab = false;
            if self.load_error.is_some() || self.view == *view {
                self.select_view(view.clone(), window, cx);
                return false;
            }
        }
        if let View::List(id) = view {
            if let Err(err) = self.projects.saved.detach(&self.store, *id) {
                desktop_common::logging::log_warn("project_tabs", format!("cannot detach project: {err:#}"));
                if active {
                    self.select_view(view.clone(), window, cx);
                }
                return false;
            }
        } else {
            if self.projects.section == Some(route) {
                self.projects.section = None;
            }
            self.projects.kept_sections.retain(|r| *r != route);
        }
        self.remove_parked_draft(view);
        self.projects.positions.retain(|p| p.view != *view);
        self.projects.reveal.set(None);
        self.refresh_project_shortcuts(cx);
        cx.notify();
        true
    }

    /// No more fallible navigation after detach. Recreate inputs on this
    /// window and apply the offsets to its own list and board controls.
    pub fn receive_tab(&mut self, transfer: TabTransfer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(position) = transfer.position {
            self.close_card(cx);
            if let Some(id) = position.card.or(position.selected)
                && self.tasks.iter().any(|task| task.id == id && !task.is_deleted())
            {
                self.select_in_current_layout(id, cx);
            }
            self.apply_tab_position(position);
            self.synced_list_key = None;
        }
        self.receive_tab_draft(transfer.draft, window, cx);
        self.projects.reveal.set(None);
        window.focus(&self.list_focus, cx);
        cx.notify();
    }

    pub fn tab_move_failed(&mut self, cx: &mut Context<Self>) {
        self.tab_notice(Notice::TransferFailed, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point, size};

    #[test]
    fn tab_transfer_is_independent_of_the_rendering_thread() {
        fn assert_plain<T: Send + Sync + 'static>() {}
        assert_plain::<TabTransfer>();
    }

    fn setup(cx: &mut TestAppContext) -> (Rc<Store>, Id) {
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let store = Rc::new(Store::open_in_memory().unwrap());
        let project = store.create_list("Studio").unwrap().id;
        (store, project)
    }

    #[gpui::test]
    fn tab_transfer_parks_scroll_metadata_and_selection_without_sharing_editors(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let ids: Vec<_> = (0..48).map(|i| {
            let task = store.add_task(&format!("Sketch {i}")).unwrap().id;
            store.set_list(task, Some(project)).unwrap();
            task
        }).collect();
        let cursor = store.changes_since(0).unwrap().1;
        let source = cx.add_window(|win, cx| TodoView::new(store.clone(), win, cx));
        let peer = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        for handle in [source, peer] {
            cx.simulate_window_resize(handle.into(), size(px(1340.), px(640.)));
        }
        let route = View::List(project);
        source.update(cx, |v, win, cx| v.select_tab_destination(route.clone(), win, cx)).unwrap();
        cx.run_until_parked();
        let draft = AddDraft {
            tags: vec!["Planning".into()],
            files: vec!["floor plan.pdf".into()],
            date: Some(TodoView::today()),
            priority: Some(Priority::High),
            note: true,
            ..Default::default()
        };
        let (transfer, original) = source.update(cx, |v, win, cx| {
            v.select(ids[14], cx);
            v.list_state.scroll_to(gpui::ListOffset { item_ix: 11, offset_in_item: px(7.) });
            v.quick_add.input.update(cx, |input, cx| input.set_text("Parked idea", cx));
            v.quick_add.draft = draft.clone();
            v.select_tab_destination(View::Today, win, cx);
            (v.prepare_tab_move(&route, cx).unwrap(), v.quick_add.input.entity_id())
        }).unwrap();
        peer.update(cx, |v, win, cx| assert!(v.stage_tab_move(&transfer, true, win, cx))).unwrap();
        source.update(cx, |v, win, cx| {
            assert!(v.projects.tabs.contains(&project));
            assert!(v.has_tab_draft(&route, cx));
            assert!(v.detach_tab(&transfer, win, cx));
            assert_eq!(v.view, View::Today);
            assert!(!v.projects.tabs.contains(&project));
            assert!(!v.has_tab_draft(&route, cx));
        }).unwrap();
        peer.update(cx, |v, win, cx| v.receive_tab(transfer, win, cx)).unwrap();
        cx.run_until_parked();
        peer.update(cx, |v, _, cx| {
            assert_eq!(v.selected, Some(ids[14]));
            assert_ne!(v.quick_add.input.entity_id(), original);
            assert_eq!(v.quick_add.input.read(cx).text(), "Parked idea");
            assert_eq!(v.quick_add.draft, draft);
            let top = v.list_state.logical_scroll_top();
            assert_eq!((top.item_ix, top.offset_in_item), (11, px(7.)));
            let saved = ProjectTabs::load(&store).unwrap();
            assert_eq!(saved.visible(&v.lists, &v.archived_list_ids).1, [project]);
            assert!(saved.strip(&v.lists, &v.archived_list_ids).0.is_empty());
        }).unwrap();
        assert!(store.changes_since(cursor).unwrap().0.is_empty());
    }

    #[gpui::test]
    fn tab_transfer_rebuilds_temporary_and_permanent_board_inputs_and_keeps_pins(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let section = store.add_list_section(Some(project), "Doing").unwrap();
        let key = format!("sec:{}", section.id);
        let route = View::List(project);
        ProjectTabs::load(&store).unwrap().toggle_pin(&store, project).unwrap();
        for permanent in [false, true] {
            let source = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
            let peer = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
            let (transfer, original) = source.update(cx, |v, win, cx| {
                v.select_view(route.clone(), win, cx);
                v.set_layout(true, false, cx);
                if v.kanban.quick_add != permanent {
                    v.toggle_kanban_quick_add(cx);
                }
                let input = if permanent {
                    v.kanban.quick_adds[&key].1.clone()
                } else {
                    let columns = v.board_columns(i18n::t(cx), cx);
                    let target = columns.iter().find(|c| c.key == key).unwrap().drop.clone().unwrap();
                    v.start_column_add(key.clone(), target, win, cx);
                    v.kanban.column_add.as_ref().unwrap().2.clone()
                };
                input.update(cx, |input, cx| input.set_text("Blueprint", cx));
                v.kanban.scroll.set_offset(point(px(-150.), px(0.)));
                v.kanban.col_scrolls[&key].set_offset(point(px(0.), px(-42.)));
                let transfer = v.prepare_tab_move(&route, cx).unwrap();
                assert!(v.has_tab_draft(&route, cx));
                (transfer, input.entity_id())
            }).unwrap();
            peer.update(cx, |v, win, cx| {
                assert!(v.stage_tab_move(&transfer, true, win, cx));
                assert!(source.update(cx, |v, win, cx| v.detach_tab(&transfer, win, cx)).unwrap());
                v.receive_tab(transfer, win, cx);
                assert!(v.kanban.enabled);
                assert_eq!(v.kanban.quick_add, permanent);
                assert_eq!(v.kanban.scroll.offset().x, px(-150.));
                assert_eq!(v.kanban.col_scrolls[&key].offset().y, px(-42.));
                let input = if permanent { &v.kanban.quick_adds[&key].1 } else { &v.kanban.column_add.as_ref().unwrap().2 };
                assert_ne!(input.entity_id(), original);
                assert_eq!(input.read(cx).text(), "Blueprint");
                assert_eq!(v.projects.pins, [project]);
            }).unwrap();
            source.update(cx, |v, _, cx| {
                assert_eq!(v.projects.pins, [project]);
                assert_ne!(v.view, route);
                assert!(!v.has_tab_draft(&route, cx));
            }).unwrap();
            assert!(store.tasks().unwrap().is_empty());
        }
    }

    #[gpui::test]
    fn archived_workflow_keeps_both_kinds_of_board_draft_across_navigation(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let route = View::List(project);
        let key = "workflow:todo";
        for permanent in [false, true] {
            let source = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
            source.update(cx, |v, win, cx| {
                v.select_view(route.clone(), win, cx);
                v.set_layout(true, false, cx);
                v.toggle_kanban_workflow(cx);
                let input = if permanent {
                    v.toggle_kanban_quick_add(cx);
                    &v.kanban.quick_adds[key].1
                } else {
                    v.start_column_add(key.into(), DropTarget::Todo, win, cx);
                    &v.kanban.column_add.as_ref().unwrap().2
                };
                input.update(cx, |field, cx| field.set_text("Unsent in workflow", cx));
                let before = v.draft_snapshot(cx);
                store.set_list_archived(project, true).unwrap();
                v.reload_external(cx);
                assert!(v.is_current_view_archived_list());
                v.select_view(View::Inbox, win, cx);
                assert!(v.draft_snapshot(cx) == before);
                assert!(v.begin_draft_exit(cx));
                assert!(!v.resume_task_draft(win, cx));
                assert_eq!(v.unavailable_task_text(cx), "Unsent in workflow");
                v.cancel_draft_exit();
                store.set_list_archived(project, false).unwrap();
                v.reload_external(cx);
                assert!(v.resume_task_draft(win, cx));
                assert_eq!(v.view, route);
                let restored = if permanent {
                    &v.kanban.quick_adds[key].1
                } else {
                    &v.kanban.column_add.as_ref().unwrap().2
                };
                assert_eq!(restored.read(cx).text(), "Unsent in workflow");
                assert!(restored.focus_handle(cx).is_focused(win));
                assert!(store.tasks().unwrap().is_empty());
            }).unwrap();
        }
    }

    fn date_board_before_rollover(cx: &mut TestAppContext, today: chrono::NaiveDate) -> (Rc<Store>, gpui::WindowHandle<TodoView>) {
        let (store, project) = setup(cx);
        let task = store.add_task("On the board").unwrap().id;
        store.set_list(task, Some(project)).unwrap();
        store.set_due(task, Some(today), None).unwrap();
        let source = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        source.update(cx, |v, win, cx| {
            v.select_view(View::List(project), win, cx);
            v.set_layout(true, false, cx);
            v.set_sort(None, Some(GroupBy::Date), win, cx);
            v.toggle_kanban_quick_add(cx);
            // Simulate the input that was live just before midnight.
            let (target, input) = v.kanban.quick_adds.get_mut("date:today").unwrap();
            *target = DropTarget::Due(Some(today.pred_opt().unwrap()));
            input.update(cx, |field, cx| field.set_text("Yesterday", cx));
        }).unwrap();
        (store, source)
    }

    #[gpui::test]
    fn live_date_rollover_replaces_the_editor_and_ignores_its_late_submit(cx: &mut TestAppContext) {
        let today = TodoView::today();
        let (store, source) = date_board_before_rollover(cx, today);
        let key = "date:today";
        let old = source.update(cx, |v, _, cx| {
            let old = v.kanban.quick_adds[key].1.clone();
            v.reload_external(cx);
            let (target, current) = &v.kanban.quick_adds[key];
            assert_ne!(current, &old);
            assert_eq!(target, &DropTarget::Due(Some(today)));
            assert!(current.read(cx).text().is_empty());
            old
        }).unwrap();
        old.update(cx, |_, cx| cx.emit(Submitted("Yesterday".into())));
        cx.run_until_parked();
        source.update(cx, |v, _, cx| {
            assert_eq!(v.unavailable_task_text(cx), "Yesterday");
            assert_eq!(store.tasks().unwrap().len(), 1);
        }).unwrap();
    }

    #[gpui::test]
    fn permanent_date_drafts_survive_rollover_navigation_and_tear_off(cx: &mut TestAppContext) {
        let today = TodoView::today();
        let (store, source) = date_board_before_rollover(cx, today);
        let peer = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let key = "date:today";
        let transfer = source.update(cx, |v, win, cx| {
            let route = v.view.clone();
            let before = v.draft_snapshot(cx);
            v.select_view(View::Inbox, win, cx);
            v.select_view(route.clone(), win, cx);
            let (target, input) = &v.kanban.quick_adds[key];
            assert_eq!(target, &DropTarget::Due(Some(today)));
            assert!(input.read(cx).text().is_empty());
            assert!(v.draft_snapshot(cx) == before);
            v.select_view(View::Inbox, win, cx);
            assert!(v.draft_snapshot(cx) == before);
            v.select_view(route.clone(), win, cx);
            v.kanban.quick_adds[key].1.update(cx, |field, cx| field.set_text("Today", cx));
            v.prepare_tab_move(&route, cx).unwrap()
        }).unwrap();
        peer.update(cx, |v, win, cx| {
            assert!(v.stage_tab_move(&transfer, true, win, cx));
            assert!(source.update(cx, |v, win, cx| v.detach_tab(&transfer, win, cx)).unwrap());
            v.receive_tab(transfer, win, cx);
            let (target, input) = &v.kanban.quick_adds[key];
            assert_eq!(target, &DropTarget::Due(Some(today)));
            assert_eq!(input.read(cx).text(), "Today");
            input.update(cx, |field, cx| field.set_text("", cx));
            assert!(v.begin_draft_exit(cx));
            assert!(!v.resume_task_draft(win, cx));
            assert_eq!(v.unavailable_task_text(cx), "Yesterday");
            assert_eq!(store.tasks().unwrap().len(), 1);
        }).unwrap();
        source.update(cx, |v, _, cx| assert!(!v.begin_draft_exit(cx))).unwrap();
    }

    #[gpui::test]
    fn tab_transfer_keeps_removed_column_and_live_column_drafts(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let removed = store.add_list_section(Some(project), "Removed").unwrap().id;
        let live = store.add_list_section(Some(project), "Live").unwrap().id;
        let source = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let peer = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let route = View::List(project);
        let transfer = source.update(cx, |v, win, cx| {
            v.select_view(route.clone(), win, cx);
            v.set_layout(true, false, cx);
            for (section, text) in [(removed, "Parked"), (live, "Current")] {
                let target = DropTarget::Section { list: Some(project), section: Some(section) };
                v.start_column_add(format!("sec:{section}"), target, win, cx);
                let input = &v.kanban.column_add.as_ref().unwrap().2;
                input.update(cx, |input, cx| input.set_text(text, cx));
                if section == removed {
                    store.delete_list_section(section).unwrap();
                    v.reload(cx);
                    assert!(v.kanban.column_add.is_none());
                    assert_eq!(v.unavailable_task_text(cx), "Parked");
                }
            }
            v.prepare_tab_move(&route, cx).unwrap()
        }).unwrap();
        peer.update(cx, |v, win, cx| {
            assert!(v.stage_tab_move(&transfer, true, win, cx));
            assert!(source.update(cx, |v, win, cx| v.detach_tab(&transfer, win, cx)).unwrap());
            v.receive_tab(transfer, win, cx);
            let (key, _, input) = v.kanban.column_add.as_ref().unwrap();
            assert_eq!(key, &format!("sec:{live}"));
            assert_eq!(input.read(cx).text(), "Current");
            let snapshot = v.draft_snapshot(cx);
            input.update(cx, |input, cx| input.set_text("", cx));
            assert!(snapshot != v.draft_snapshot(cx));
            assert!(v.begin_draft_exit(cx));
            assert!(!v.resume_task_draft(win, cx));
            assert_eq!(v.unavailable_task_text(cx), "Parked");
            assert!(store.tasks().unwrap().is_empty());
        }).unwrap();
        source.update(cx, |v, _, cx| assert!(!v.begin_draft_exit(cx))).unwrap();
    }

    #[gpui::test]
    fn parked_column_events_cannot_submit_or_dismiss_the_current_draft(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let [a, b] = ["A", "B"].map(|name| store.add_list_section(Some(project), name).unwrap().id);
        let view = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let first = view.update(cx, |v, win, cx| {
            v.select_view(View::List(project), win, cx);
            v.set_layout(true, false, cx);
            let [first, _] = [a, b].map(|section| {
                let target = DropTarget::Section { list: Some(project), section: Some(section) };
                v.start_column_add(format!("sec:{section}"), target, win, cx);
                let input = v.kanban.column_add.as_ref().unwrap().2.clone();
                input.update(cx, |input, cx| input.set_text("Draft", cx));
                input
            });
            first.update(cx, |_, cx| {
                cx.emit(Submitted("Draft".into()));
                cx.emit(Cancelled);
            });
            first
        }).unwrap();
        cx.run_until_parked();
        view.update(cx, |v, win, cx| {
            assert!(store.tasks().unwrap().is_empty());
            let (key, _, current) = v.kanban.column_add.as_ref().unwrap();
            assert_eq!(key, &format!("sec:{b}"));
            current.update(cx, |input, cx| input.set_text("", cx));
            assert!(v.resume_task_draft(win, cx));
            assert_eq!(v.kanban.column_add.as_ref().unwrap().2, first);
            assert!(first.focus_handle(cx).is_focused(win));
        }).unwrap();
    }

    #[gpui::test]
    fn tab_transfer_can_resume_a_column_draft_in_a_workspace_with_another_layout(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let source = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let peer = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let route = View::List(project);
        let transfer = source.update(cx, |v, win, cx| {
            v.select_view(route.clone(), win, cx);
            v.set_layout(true, false, cx);
            v.toggle_kanban_quick_add(cx);
            let (_, input) = v.kanban.quick_adds.values().next().unwrap();
            input.update(cx, |field, cx| field.set_text("From a board", cx));
            v.prepare_tab_move(&route, cx).unwrap()
        }).unwrap();
        peer.update(cx, |v, win, cx| {
            assert!(v.stage_tab_move(&transfer, false, win, cx));
            assert!(source.update(cx, |v, win, cx| v.detach_tab(&transfer, win, cx)).unwrap());
            v.receive_tab(transfer, win, cx);
            assert!(!v.uses_board_layout());
            assert!(v.begin_draft_exit(cx));
            assert!(v.resume_task_draft(win, cx));
            assert!(v.kanban.quick_add);
            assert!(v.kanban.quick_adds.values().any(|(_, input)| input.read(cx).text() == "From a board"));
            assert!(store.tasks().unwrap().is_empty());
        }).unwrap();
    }

    #[gpui::test]
    fn tab_transfer_preserves_the_visible_dates_of_a_parked_timeline(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let source = cx.add_window(|win, cx| TodoView::for_workspace(store.clone(), win, false, cx));
        let peer = cx.add_window(|win, cx| TodoView::for_workspace(store, win, false, cx));
        let start = TodoView::today() + chrono::Duration::days(14);
        let transfer = source.update(cx, |v, win, cx| {
            let route = View::List(project);
            v.select_tab_destination(route.clone(), win, cx);
            v.set_layout(false, true, cx);
            v.timeline.from = start;
            v.timeline.scroll.set_offset(point(px(0.), px(-63.)));
            v.select_tab_destination(View::Inbox, win, cx);
            v.prepare_tab_move(&route, cx).unwrap()
        }).unwrap();
        peer.update(cx, |v, win, cx| {
            assert!(v.stage_tab_move(&transfer, true, win, cx));
            assert!(source.update(cx, |v, win, cx| v.detach_tab(&transfer, win, cx)).unwrap());
            v.receive_tab(transfer, win, cx);
            assert!(v.uses_timeline_layout());
            assert_eq!(v.timeline.from, start);
            assert_eq!(v.timeline.scroll.offset().y, px(-63.));
        }).unwrap();
    }

    #[gpui::test]
    fn tab_transfer_aborts_if_the_source_draft_changes_during_staging(cx: &mut TestAppContext) {
        let (store, project) = setup(cx);
        let source = cx.add_window(|win, cx| TodoView::new(store, win, cx));
        source.update(cx, |v, window, cx| {
            let view = View::List(project);
            v.select_view(view.clone(), window, cx);
            let transfer = v.prepare_tab_move(&view, cx).unwrap();
            v.quick_add.input.update(cx, |input, cx| input.set_text("Newer draft", cx));
            assert!(!v.detach_tab(&transfer, window, cx));
            assert_eq!(v.view, view);
            assert!(v.projects.tabs.contains(&project));
            assert_eq!(v.unavailable_task_text(cx), "Newer draft");
        }).unwrap();
    }
}
