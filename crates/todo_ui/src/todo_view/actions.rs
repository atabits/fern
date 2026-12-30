use super::*;

use crate::actions::{
    AddSubtask, ClearDate, DeleteTask, ExtendSelectionNext, ExtendSelectionPrevious, IndentProject,
    NewSubproject, OpenAsSticky, OutdentProject, PinTask, PriorityHigh, PriorityLow,
    PriorityMedium, PriorityNone, SelectNext, SelectPrevious, SetDate, SetNextWeek, SetToday,
    SetTomorrow, ToggleAllGroups, ToggleAllSubtasks, ToggleComplete, ViewKanban, ViewList,
    ViewTimeline,
};

impl TodoView {
    /// Task ids in the order they are shown, for keyboard navigation.
    pub(super) fn visible_task_ids(&self, strings: &Strings, cx: &App) -> Vec<Id> {
        if self.uses_timeline_layout() {
            return self.timeline_task_ids(strings, cx);
        }
        if self.uses_board_layout() && self.kanban.enabled && !self.timeline.enabled {
            let mut ids = Vec::new();
            let push_cards = |cards: &[BoardCard], ids: &mut Vec<Id>| {
                ids.extend(self.kanban_visible_rows(cards).into_iter().map(|r| r.task.id));
            };
            for col in self.board_columns(strings, cx).iter() {
                if !col.pinned_cards.is_empty() {
                    if !self.kanban.folded_sub.contains(&format!("{}:pinned", col.key)) {
                        push_cards(&col.pinned_cards, &mut ids);
                    }
                    if !col.open_cards.is_empty() && !self.kanban.folded_sub.contains(&format!("{}:unpinned", col.key)) {
                        push_cards(&col.open_cards, &mut ids);
                    }
                } else {
                    push_cards(&col.open_cards, &mut ids);
                }
                if !col.completed_cards.is_empty() && !self.kanban.folded_sub.contains(&format!("{}:completed", col.key)) {
                    push_cards(&col.completed_cards, &mut ids);
                }
            }
            return ids;
        }
        self.rows_rc(strings, cx)
            .iter()
            .filter_map(|row| match row {
                Row::Task { task, .. } => Some(task.id),
                Row::Section { .. } | Row::Subproject { .. } | Row::Day { .. } => None,
            })
            .collect()
    }

    pub fn print_list(&mut self, cx: &mut Context<Self>) {
        self.overlays.header_menu_open = false;
        let strings = i18n::t(cx);
        let title = self.view_title(strings, cx);
        let today = Self::today();
        let hour12 = crate::calendar::hour12(cx);
        let html = if let View::List(root_id) = self.view {
            let notes = self
                .lists
                .iter()
                .find(|l| l.id == root_id)
                .map(|l| l.notes.as_str())
                .unwrap_or("");
            let direct_tasks: Vec<Task> = self
                .tasks
                .iter()
                .filter(|t| t.list_id == Some(root_id))
                .cloned()
                .collect();
            let subprojects: Vec<(String, String, Vec<Task>)> =
                if self.preferences.show_subprojects_in_list {
                    let tree = fern_core::ListTree::build(&self.lists);
                    tree.flatten_descendants_with_depth(root_id, |_| true, true)
                        .into_iter()
                        .map(|(sub, _)| {
                            let sub_tasks: Vec<Task> = self
                                .tasks
                                .iter()
                                .filter(|t| t.list_id == Some(sub.id))
                                .cloned()
                                .collect();
                            (sub.name.clone(), sub.notes.clone(), sub_tasks)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
            crate::print::project_html(&title, notes, &direct_tasks, &subprojects, today, strings, hour12)
        } else {
            crate::print::list_html(&title, &self.tasks, today, strings, hour12)
        };
        let task = crate::print::open_async("list", html, cx);
        cx.spawn(async move |this, cx| {
            if let Err(err) = task.await {
                this.update(cx, |this, cx| {
                    this.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    pub fn print_selected_detail(&mut self, cx: &mut Context<Self>) {
        if self.card.is_some() {
            self.card_detail.update(cx, |detail, cx| detail.print_current(cx));
        } else {
            self.detail.update(cx, |detail, cx| detail.print_current(cx));
        }
    }

    pub(super) fn active_task_id(&self) -> Option<Id> {
        self.selected.or(self.card)
    }

    pub(super) fn select_in_current_layout(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.kanban.enabled && !self.timeline.enabled && self.selected.is_none() {
            self.open_card(id, cx);
        } else {
            self.select(id, cx);
        }
    }

    pub(super) fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let ids = self.visible_task_ids(i18n::t(cx), cx);
        if ids.is_empty() {
            return;
        }
        self.multi_selected.clear();
        self.batch_menu = None;
        let next = match self.active_task_id().and_then(|id| ids.iter().position(|i| *i == id)) {
            Some(index) => (index as isize + step).clamp(0, ids.len() as isize - 1) as usize,
            None if step > 0 => 0,
            None => ids.len() - 1,
        };
        let id = ids[next];
        self.selection_anchor = Some(id);
        self.select_in_current_layout(id, cx);
        self.reveal_keyboard_selection(id, cx);
    }

    pub(super) fn reveal_keyboard_selection(&self, id: Id, cx: &App) {
        if self.uses_timeline_layout() {
            self.reveal_timeline_bar(id, cx);
        } else if let Some(ix) = self.list_entries.iter().position(|e| matches!(e, ListEntry::Row(Row::Task { task, .. }) if task.id == id)) {
            self.list_state.scroll_to_reveal_item(ix);
        }
    }

    /// Whether any text input in this view (inline task/section edit, Kanban column add/quick-add,
    /// quick-add bar, search bar, timeline timezone search, or details/card inputs) is active.
    pub(super) fn is_editing_text(&self, window: &Window, cx: &App) -> bool {
        if self.title_edit.is_some()
            || self.section_rename.is_some()
            || self.new_section.is_some()
        {
            return true;
        }
        if self
            .kanban
            .column_add
            .as_ref()
            .is_some_and(|(_, _, input)| input.focus_handle(cx).is_focused(window))
        {
            return true;
        }
        if self
            .kanban
            .quick_adds
            .values()
            .any(|(_, input)| input.focus_handle(cx).is_focused(window))
        {
            return true;
        }
        if self.quick_add.input.focus_handle(cx).is_focused(window)
            || self.overlays.tag_menu.focused(window, cx)
            || self.project_input_focused(window, cx)
            || self.search_input.focus_handle(cx).is_focused(window)
            || self.timeline.tz_input.focus_handle(cx).is_focused(window)
        {
            return true;
        }
        self.card_detail.read(cx).has_focused_input(window, cx)
            || self.detail.read(cx).has_focused_input(window, cx)
    }

    /// Whether keyboard shortcuts bound to `TaskList` must be suppressed because the user is typing
    /// in a text field or interacting inside the Kanban card details popover.
    pub(super) fn blocks_task_list_shortcuts(&self, window: &Window, cx: &App) -> bool {
        self.is_editing_text(window, cx) || self.card_focus.contains_focused(window, cx)
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        self.move_selection(1, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        self.move_selection(-1, cx);
    }

    fn toggle_selected(&mut self, _: &ToggleComplete, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) || self.view == View::Trash {
            return;
        }
        if self.is_multi_selecting() {
            let ids = self.selected_task_ids();
            let all_completed = !ids.is_empty()
                && ids
                    .iter()
                    .filter_map(|id| self.tasks.iter().find(|t| t.id == *id))
                    .all(Task::is_completed);
            self.set_batch_completed(!all_completed, cx);
            return;
        }
        if let Some(id) = self.active_task_id() {
            if self.is_task_id_read_only(id) {
                return;
            }
            if self.completing.contains_key(&id) {
                self.toggle(id, false, cx);
            } else if let Some(task) = self.tasks.iter().find(|task| task.id == id) {
                self.toggle(id, !task.is_completed(), cx);
            }
        }
    }

    /// Applies a change to the selected task, for the task edit shortcuts.
    fn edit_selected(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&Store, &Task) -> anyhow::Result<()>) {
        if self.title_edit.is_some() || self.view == View::Trash {
            return;
        }
        let Some(task) = self.active_task_id().and_then(|id| self.tasks.iter().find(|t| t.id == id)).cloned() else { return };
        if self.is_task_read_only(&task) {
            return;
        }
        let result = change(&self.store, &task);
        self.check(result);
        self.reload(cx);
        if self.tasks.iter().any(|t| t.id == task.id) {
            self.select_in_current_layout(task.id, cx);
        }
    }

    fn pin_selected(&mut self, _: &PinTask, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) || self.view == View::Trash {
            return;
        }
        if self.is_multi_selecting() {
            let ids = self.selected_task_ids();
            let all_pinned = !ids.is_empty()
                && ids
                    .iter()
                    .filter_map(|id| self.tasks.iter().find(|t| t.id == *id))
                    .all(|t| t.pinned_at.is_some());
            self.run_batch(false, cx, move |store, ids| store.batch_set_pinned(ids, !all_pinned));
            return;
        }
        self.edit_selected(cx, |store, task| store.set_pinned(task.id, task.pinned_at.is_none()));
    }

    fn date_selected(&mut self, _: &SetDate, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) || self.view == View::Trash {
            return;
        }
        if let Some(id) = self.active_task_id()
            && self.is_task_id_read_only(id)
        {
            return;
        }
        if self.selected.is_some() {
            self.detail.update(cx, |detail, cx| detail.open_due(cx));
        } else if self.card.is_some() {
            self.card_detail.update(cx, |detail, cx| detail.open_due(cx));
        }
    }

    fn set_selected_due(&mut self, days: Option<i64>, cx: &mut Context<Self>) {
        if self.title_edit.is_some() || self.view == View::Trash {
            return;
        }
        let today = Self::today();
        let date = days.map(|d| today + Duration::days(d));
        if self.is_multi_selecting() {
            self.run_batch(false, cx, move |store, ids| match date {
                Some(d) => store.batch_move_dates(ids, d),
                None => store.batch_set_due(ids, None, None),
            });
            return;
        }
        self.edit_selected(cx, move |store, task| match date {
            Some(d) => store.move_dates(task.id, d),
            None => store.set_due(task.id, None, None),
        });
    }

    fn set_selected_priority(&mut self, priority: Priority, cx: &mut Context<Self>) {
        if self.title_edit.is_some() || self.view == View::Trash {
            return;
        }
        if self.is_multi_selecting() {
            self.run_batch(false, cx, move |store, ids| store.batch_set_priority(ids, priority));
            return;
        }
        self.edit_selected(cx, move |store, task| store.set_priority(task.id, priority));
    }

    fn delete_selected(&mut self, _: &DeleteTask, window: &mut Window, cx: &mut Context<Self>) {
        // As in the original: Trash and read-only (archived-list) tasks cannot be deleted with
        // the keyboard shortcut; Trash requires explicit "Delete forever" with confirmation.
        if self.blocks_task_list_shortcuts(window, cx) || self.view == View::Trash {
            return;
        }
        if self.is_multi_selecting() {
            self.run_batch(true, cx, |store, ids| store.batch_delete(ids));
            return;
        }
        let Some(id) = self.active_task_id() else { return };
        if self.is_task_id_read_only(id) {
            return;
        }
        // Keep a selection so repeated presses keep working down the list.
        let ids = self.visible_task_ids(i18n::t(cx), cx);
        let neighbor = ids
            .iter()
            .position(|i| *i == id)
            .and_then(|index| ids.get(index + 1).or_else(|| index.checked_sub(1).and_then(|i| ids.get(i))))
            .copied();
        self.delete(id, cx);
        if let Some(neighbor) = neighbor {
            self.select_in_current_layout(neighbor, cx);
        }
    }

    pub(super) fn reset_view_transients(&mut self, cx: &mut Context<Self>) {
        self.projects.reset();
        self.multi_selected.clear();
        self.selection_anchor = None;
        self.batch_menu = None;
        self.overlays.header_menu_open = false;
        self.list_activity = None;
        self.close_card(cx);
        self.overlays.context_menu = None;
        self.overlays.context_side = None;
        self.overlays.closed_menu = None;
        self.overlays.sort_menu = None;
        self.overlays.sort_menu_return_focus = None;
        self.timeline.scale_menu_open = false;
        self.timeline.tz_menu = false;
        self.timeline.arrange_open = false;
        self.timeline.folded.clear();
        self.timeline.scroll = gpui::ScrollHandle::new();
        self.suggestions_open = None;
        self.overlays.section_menu = None;
        self.overlays.postpone_menu = false;
        self.kanban.column_menu = None;
        self.kanban.column_add = None;
        self.kanban.folds_view = None;
        self.new_section = None;
        self.new_section_index = None;
        self.section_rename = None;
        self.finish_title_edit(true, cx);
        self.active_inline_project = None;
        self.kanban.pan = None;
        self.clear_kanban_quick_adds();
        self.kanban.col_scrolls.clear();
        self.clear_task_drag_state();
        self.completing.clear();
        self.invalidate_rows();
    }

    pub fn select_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_viewport(window, cx);
        let switching = self.view != view;
        self.set_view(view, cx);
        if switching {
            match self.view {
                View::Summary => window.focus(&self.summary.focus_handle(cx), cx),
                _ => window.focus(&self.list_focus, cx),
            }
        }
    }

    pub fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.focused.is_some() && self.view != view {
            if let Some(target) = FocusedTarget::for_view(&view) {
                target.open(cx);
            }
            // A dialog may have created or duplicated the destination.
            // Refresh this project's subprojects without changing its route.
            self.reload_inner(false, false, cx);
            return;
        }
        self.overlays.header_menu_open = false;
        self.list_activity = None;
        if self.view != view {
            let single = self.single_page_source(&view, cx);
            self.finish_title_edit(true, cx);
            self.remember_project_position(cx);
            self.reset_view_transients(cx);
            self.view = view;
            self.reload_inner(true, false, cx);
            self.note_project_visit(cx);
            self.finish_single_page(single, cx);
        } else if self.refresh.is_dirty() {
            self.reload_inner(true, false, cx);
        }
    }

    /// Switches to `View::All` and selects `id` directly without loading the first row's details twice.
    pub fn open_task_in_all(&mut self, id: Id, cx: &mut Context<Self>) {
        self.overlays.header_menu_open = false;
        self.list_activity = None;
        if self.view != View::All {
            let single = self.single_page_source(&View::All, cx);
            self.finish_title_edit(true, cx);
            self.remember_project_position(cx);
            self.reset_view_transients(cx);
            self.view = View::All;
            self.list_state = Self::new_list_state();
            self.list_entries.clear();
            self.selected = Some(id);
            self.reload_inner(false, false, cx);
            self.finish_single_page(single, cx);
        } else if self.refresh.is_dirty() {
            self.selected = Some(id);
            self.reload_inner(false, false, cx);
        } else {
            self.select(id, cx);
        }
    }

    pub(super) fn update_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        if !matches!(self.view, View::Search(_)) {
            self.set_view(View::Search(query), cx);
            return;
        }
        if self.view == View::Search(query.clone()) {
            return;
        }
        self.finish_title_edit(true, cx);
        self.view = View::Search(query);
        if let Some(tasks) = self.check(self.store.tasks_in(&self.view, Self::today())) {
            self.tasks = tasks;
        }
        self.list_state = Self::new_list_state();
        self.list_entries.clear();
        self.invalidate_rows();
        self.sync_layout_selection(cx);
        cx.notify();
    }

    /// Switches the list to search results and focuses the search field.
    #[cfg(debug_assertions)]
    pub fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().to_owned();
        self.set_view(View::Search(query), cx);
        window.focus(&self.search_input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Shows the full results for `query` in the list (the popover's "View more").
    pub fn show_search_results(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_input.update(cx, |input, cx| input.set_text(query.clone(), cx));
        self.set_view(View::Search(query), cx);
    }

    /// Leaves search results for the Inbox.
    pub fn stop_search(&mut self, cx: &mut Context<Self>) {
        if matches!(self.view, View::Search(_)) {
            self.set_view(View::Inbox, cx);
        }
    }

    pub(super) fn bind_task_list_actions<E: InteractiveElement>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.key_context("TaskList")
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_all_visible))
            .on_action(cx.listener(|this, _: &ExtendSelectionNext, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.extend_selection(1, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExtendSelectionPrevious, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.extend_selection(-1, cx);
                }
            }))
            .on_action(cx.listener(Self::toggle_selected))
            .on_action(cx.listener(Self::toggle_in_progress_selected))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(Self::pin_selected))
            .on_action(cx.listener(Self::date_selected))
            .on_action(cx.listener(|this, _: &ClearDate, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_due(None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SetToday, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_due(Some(0), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SetTomorrow, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_due(Some(1), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SetNextWeek, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_due(Some(7), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PriorityNone, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_priority(Priority::None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PriorityLow, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_priority(Priority::Low, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PriorityMedium, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_priority(Priority::Medium, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PriorityHigh, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_selected_priority(Priority::High, cx);
                }
            }))
            .on_action(cx.listener(Self::toggle_all_groups))
            .on_action(cx.listener(Self::toggle_all_subtasks))
            .on_action(cx.listener(Self::add_subtask_selected))
            .on_action(cx.listener(Self::open_selected_as_sticky))
            .on_action(cx.listener(Self::indent_active_project))
            .on_action(cx.listener(Self::outdent_active_project))
            .on_action(cx.listener(Self::new_subproject_action))
            .on_action(cx.listener(|this, _: &ViewList, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.set_layout(false, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ViewKanban, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) && this.supports_board_layouts() {
                    this.set_layout(true, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ViewTimeline, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) && this.supports_board_layouts() {
                    this.set_layout(false, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::actions::Undo, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.apply_undo(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::actions::Redo, window, cx| {
                if !this.blocks_task_list_shortcuts(window, cx) {
                    this.apply_redo(cx);
                }
            }))
    }

    pub(super) fn target_project_id(&self) -> Option<Id> {
        self.active_inline_project.or(match self.view {
            View::List(id) => Some(id),
            _ => None,
        })
    }

    pub(super) fn indent_project(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.is_list_archived(id) {
            return;
        }
        let before_lists = self.store.lists().unwrap_or_else(|_| self.lists.clone());
        let before_slot = crate::undo::ProjectSlot::of(&before_lists, id);
        let result = self.store.indent_list(id);
        if let Some(Some(new_parent)) = self.check(result) {
            if self.collapsed_folders.remove(&new_parent) {
                self.persist_collapsed_sidebar_sets();
            }
            let after_slot = self
                .store
                .lists()
                .ok()
                .and_then(|ls| crate::undo::ProjectSlot::of(&ls, id))
                .unwrap_or(crate::undo::ProjectSlot {
                    parent: Some(new_parent),
                    after_sibling: None,
                    before_sibling: None,
                });
            if let Some(before) = before_slot {
                let label = i18n::t(cx).project_moved.to_owned();
                self.offer_undo(
                    crate::undo::UndoAction::RestoreProjectParent {
                        id,
                        before,
                        after: after_slot,
                    },
                    label,
                    cx,
                );
            }
            self.reload(cx);
        }
    }

    pub(super) fn outdent_project(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.is_list_archived(id) {
            return;
        }
        let before_lists = self.store.lists().unwrap_or_else(|_| self.lists.clone());
        let before_slot = crate::undo::ProjectSlot::of(&before_lists, id);
        let result = self.store.outdent_list(id);
        if let Some(true) = self.check(result) {
            let after_slot = self
                .store
                .lists()
                .ok()
                .and_then(|ls| crate::undo::ProjectSlot::of(&ls, id));
            if let (Some(before), Some(after)) = (before_slot, after_slot) {
                let label = i18n::t(cx).project_moved.to_owned();
                self.offer_undo(
                    crate::undo::UndoAction::RestoreProjectParent {
                        id,
                        before,
                        after,
                    },
                    label,
                    cx,
                );
            }
            self.reload(cx);
        }
    }

    fn indent_active_project(&mut self, _: &IndentProject, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        if let Some(id) = self.target_project_id() {
            self.indent_project(id, cx);
        }
    }

    fn outdent_active_project(&mut self, _: &OutdentProject, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        if let Some(id) = self.target_project_id() {
            self.outdent_project(id, cx);
        }
    }

    fn new_subproject_action(&mut self, _: &NewSubproject, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        let parent = self.target_project_id().filter(|id| !self.is_list_archived(*id));
        self.open_list_dialog(None, parent, window, cx);
    }

    /// Only changes to visible rows should move the selection. In particular, keep a subtask
    /// opened directly from the detail panel even if it wasn't in this list to begin with.
    pub(super) fn update_group_visibility(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        let before = (self.uses_list_detail_panel() && !self.is_multi_selecting())
            .then(|| self.visible_task_ids(i18n::t(cx), cx));
        change(self);
        self.invalidate_rows();
        cx.notify();

        let Some(before) = before else { return };
        let after = self.visible_task_ids(i18n::t(cx), cx);
        let next = match self.selected {
            Some(id) if before.contains(&id) && !after.contains(&id) => {
                Self::visible_neighbor(id, &before, &after)
            }
            None if after.len() > before.len() => {
                // Pick the first task revealed by this header, even when other groups are open.
                let previous: HashSet<_> = before.into_iter().collect();
                after.into_iter().find(|id| !previous.contains(id))
            }
            _ => return,
        };
        if let Some(id) = next {
            self.select(id, cx);
        } else {
            self.selected = None;
            self.selection_anchor = None;
            self.detail.update(cx, |detail, cx| detail.show(None, cx));
        }
    }

    pub(super) fn task_is_folded(&self, id: Id) -> bool {
        if self.uses_board_layout() && self.kanban.enabled {
            self.kanban.folded_tasks.contains(&id) && !self.kanban.revealed.contains(&id)
        } else {
            self.collapsed_tasks.contains(&id)
        }
    }

    fn set_tasks_folded(&mut self, ids: impl IntoIterator<Item = Id>, folded: bool) {
        let board = self.uses_board_layout() && self.kanban.enabled;
        let set = if board { &mut self.kanban.folded_tasks } else { &mut self.collapsed_tasks };
        for id in ids {
            if board {
                self.kanban.revealed.remove(&id);
            }
            if folded {
                set.insert(id);
            } else {
                set.remove(&id);
            }
        }
        if board {
            self.persist_board_folds();
        }
    }

    pub(super) fn toggle_task_collapsed(&mut self, id: Id, cx: &mut Context<Self>) {
        self.update_group_visibility(cx, |this| {
            let collapse = !this.task_is_folded(id);
            this.set_tasks_folded([id], collapse);
        });
    }

    pub(super) fn toggle_group(&mut self, key: task_rows::CollapseKey, cx: &mut Context<Self>) {
        self.update_group_visibility(cx, |this| {
            if !this.collapsed_days.remove(&key) {
                this.collapsed_days.insert(key);
            }
        });
    }

    pub(super) fn toggle_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.update_group_visibility(cx, |this| {
            if !this.collapsed_sections.remove(&section) {
                this.collapsed_sections.insert(section);
            }
        });
    }

    pub fn toggle_lists(&mut self, cx: &mut Context<Self>) {
        if self.focused.is_some() {
            return;
        }
        self.show_lists = !self.show_lists;
        cx.notify();
    }

    pub fn select(&mut self, id: Id, cx: &mut Context<Self>) {
        self.multi_selected.clear();
        self.batch_menu = None;
        self.selection_anchor = Some(id);
        if self.selected == Some(id) {
            return;
        }
        self.selected = Some(id);
        // The task may be outside the current view, for example a subtask opened from the panel.
        let task = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .or_else(|| self.store.task(id).ok().flatten());
        self.detail.update(cx, |detail, cx| detail.show(task, cx));
        cx.notify();
    }

    fn finish_complete_task(&mut self, task: &Task, cx: &mut Context<Self>) {
        let result = crate::undo::complete(&self.store, task);
        if let Some(action) = self.check(result) {
            let label = i18n::t(cx).undo_completed.replace("{title}", &task.title);
            self.offer_undo(action, label, cx);
            crate::completion_mark::record(task.id, cx);
            desktop_common::sound::play_complete(cx);
        }
    }

    /// Keep a drop (including reparenting), checkbox or batch as one decision.
    /// No transaction is held across a plugin callback.
    pub(super) fn with_completion_approval(
        &mut self,
        ids: &[Id],
        completing: bool,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(hooks) = desktop_common::plugin_bus::PluginHooksGlobal::global(cx)
            .filter(|hooks| completing && hooks.is_active())
        else {
            apply(self, cx);
            return;
        };
        let mut tasks = Vec::new();
        for &id in ids {
            if self.pending_complete.contains(&id) || self.completing.contains_key(&id) {
                return;
            }
            let Some(Some(task)) = self.check(self.store.task(id)) else {
                cx.notify();
                return;
            };
            if !task.is_closed() && !task.is_deleted() {
                tasks.push(task);
            }
        }
        if tasks.is_empty() {
            apply(self, cx);
            return;
        }
        self.pending_complete.extend(tasks.iter().map(|t| t.id));
        let weak = cx.weak_entity();
        hooks.approve_current(self.store.clone(), tasks, cx, move |allowed, snapshots, cx| {
            let _ = weak.update(cx, |this, cx| {
                for task in snapshots {
                    this.pending_complete.remove(&task.id);
                }
                if allowed {
                    apply(this, cx);
                } else {
                    cx.notify();
                }
            });
        });
    }

    pub(super) fn toggle(&mut self, id: Id, completed: bool, cx: &mut Context<Self>) {
        if self.is_task_id_read_only(id) {
            return;
        }
        if let Some(pending) = self.completing.get(&id) {
            // A second click cancels this completion, including a repeating occurrence.
            // Repeated complete commands must not advance the recurrence again.
            if completed { return; }
            let action = pending.undo.clone();
            let result = action.apply_with_feedback(&self.store, self.window_handle.window_id(), cx);
            let applied = self.check(result);
            if applied.is_some() {
                self.completing.remove(&id);
                desktop_common::celebration::cancel_task(cx);
                if self.undo.as_ref().is_some_and(|(undo, _, _)| *undo == action) {
                    self.undo = None;
                }
            }
            self.reload_inner(false, applied == Some(true), cx);
            return;
        }
        // Unchecking a "Won't Do" task reopens it, as in the original.
        let Some(Some(task)) = self.check(self.store.task(id)) else { return };
        if completed && !task.is_wont_do() {
            if task.is_completed() || task.is_deleted() { return; }
            self.with_completion_approval(&[id], true, cx, move |this, cx| {
                this.finish_complete_task(&task, cx);
                this.reload(cx);
            });
            return;
        }
        let result = if task.is_wont_do() {
            self.store.set_wont_do(id, false)
        } else {
            self.store.set_completed(id, completed)
        };
        self.check(result);
        self.reload(cx);
    }

    pub(super) fn hold_completion(
        &mut self, id: Id, index: usize, before: Task, action: crate::undo::UndoAction, cx: &mut Context<Self>,
    ) {
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::completion_mark::SETTLE_DURATION).await;
            this.update(cx, |this, cx| {
                let prev_visible = if this.selected == Some(id) && this.uses_list_detail_panel() {
                    this.visible_task_ids(i18n::t(cx), cx)
                } else {
                    Vec::new()
                };
                let removed = this.completing.remove(&id).is_some();
                this.invalidate_rows();
                if removed
                    && this.selected == Some(id)
                    && !this.tasks.iter().any(|t| t.id == id)
                    && (this.advance_on_filter_completion()
                        || this.store.task(id).ok().flatten().is_none_or(|t| !t.is_completed()))
                {
                    let next = this.fallback_selection_after_leave(id, &prev_visible, cx);
                    this.selected = next.as_ref().map(|t| t.id);
                    this.selection_anchor = this.selected;
                    this.detail.update(cx, |detail, cx| detail.refresh(next, cx));
                }
                cx.notify();
            }).ok();
        });
        self.completing.insert(id, CompletingTask {
            before, index, view: self.view.clone(), undo: action, _timer: timer,
        });
        self.invalidate_rows();
    }

    /// Shows the "Undo" toast for a few seconds.
    pub(super) fn offer_undo(&mut self, action: crate::undo::UndoAction, label: String, cx: &mut Context<Self>) {
        let completed = match &action {
            crate::undo::UndoAction::Reopen { id, .. } | crate::undo::UndoAction::ReopenRepeat { id, .. } => Some(*id),
            _ => None,
        };
        self.completion_changed |= completed.is_some();
        if !cx.reduce_motion()
            && let Some(id) = completed
            && let Some((index, before)) = self.tasks_for_rows().into_iter().enumerate()
                .find(|(_, task)| task.id == id && !task.is_closed())
        {
            self.hold_completion(id, index, before, action.clone(), cx);
        }
        let expected = action.clone();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
            this.update(cx, |this, cx| {
                if this.undo.as_ref().is_some_and(|(a, _, _)| *a == expected) {
                    this.undo = None;
                    cx.notify();
                }
            })
            .ok();
        });
        self.redo = None;
        self.undo = Some((action, label, timer));
        cx.notify();
    }

    pub(super) fn apply_undo(&mut self, cx: &mut Context<Self>) {
        if let Some((action, label, _)) = self.undo.take() {
            let result = action.apply_with_feedback(&self.store, self.window_handle.window_id(), cx);
            let applied = self.check(result) == Some(true);
            self.completing.retain(|_, pending| pending.undo != action);
            if applied {
                if matches!(action, crate::undo::UndoAction::Reopen { .. } | crate::undo::UndoAction::ReopenRepeat { .. }) {
                    desktop_common::celebration::cancel_task(cx);
                }
                self.redo = Some((action, label));
            }
            self.reload_inner(false, applied, cx);
        }
    }

    pub(super) fn apply_redo(&mut self, cx: &mut Context<Self>) {
        if let Some((action, label)) = self.redo.take() {
            let result = action.redo(&self.store);
            if let Some(Some(new_undo)) = self.check(result) {
                self.offer_undo(new_undo, label, cx);
            }
            self.reload(cx);
        }
    }

    /// Moves a task to the trash, or asks for confirmation to delete it forever when already there.
    /// Read-only archived-list tasks cannot be deleted.
    pub(super) fn delete(&mut self, id: Id, cx: &mut Context<Self>) {
        let in_trash = self.view == View::Trash
            || self.tasks.iter().find(|t| t.id == id).is_some_and(Task::is_deleted);
        if in_trash {
            self.request_purge_task(id, cx);
            return;
        }
        if self.is_task_id_read_only(id) {
            return;
        }
        let title = self.tasks.iter().find(|t| t.id == id).map(|t| t.title.clone()).unwrap_or_default();
        let result = self.store.delete_task(id);
        if self.check(result).is_some() {
            let label = i18n::t(cx).undo_deleted.replace("{title}", &title);
            self.offer_undo(crate::undo::UndoAction::Restore(id), label, cx);
        }
        self.reload(cx);
    }

    /// Completes a task dropped onto a Completed target via `desktop_common::task_ops::toggle_task_completion`
    /// so repeating tasks advance cleanly, completion sound plays after DB success, and Undo is offered.
    /// Returns `Ok(true)` when a repeating task advanced to its next occurrence (and stayed open).
    pub(super) fn complete_task_from_drop(&mut self, task: &Task, cx: &mut Context<Self>) -> anyhow::Result<bool> {
        if task.is_completed() {
            return Ok(false);
        }
        let undo = desktop_common::task_ops::toggle_task_completion(
            &self.store,
            task,
            true,
            cx.entity_id(),
            cx,
        )?;
        let advanced_repeat = matches!(undo, Some(crate::undo::UndoAction::ReopenRepeat { .. }));
        if let Some(action) = undo {
            let label = i18n::t(cx).undo_completed.replace("{title}", &task.title);
            self.offer_undo(action, label, cx);
            crate::completion_mark::record(task.id, cx);
        }
        Ok(advanced_repeat)
    }

    /// A task dropped on an entry of the lists column takes that entry's meaning: a list moves it,
    /// a tag tags it, Today/Tomorrow set its date, Completed completes it, Trash deletes it.
    pub(super) fn drop_on_view(&mut self, view: View, id: Id, cx: &mut Context<Self>) {
        self.clear_task_drag_state();
        self.with_completion_approval(&[id], view == View::Completed, cx, move |this, cx| {
            this.finish_drop_on_view(view, id, cx);
        });
    }

    fn finish_drop_on_view(&mut self, view: View, id: Id, cx: &mut Context<Self>) {
        if self.is_task_id_read_only(id) {
            return;
        }
        if matches!(view, View::List(list_id) if self.is_list_archived(list_id)) {
            return;
        }
        let today = Self::today();
        let Some(existing) = self.store.task(id).ok().flatten() else {
            self.reload(cx);
            return;
        };
        let result = match &view {
            View::Inbox => self.store.set_list(id, None),
            View::List(list) => self.store.set_list(id, Some(*list)),
            View::Tag(tag) => {
                if !existing.tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                    let mut tags = existing.tags;
                    tags.push(tag.clone());
                    self.store.set_tags(id, &tags)
                } else {
                    Ok(())
                }
            }
            View::Today | View::Next7Days => self.store.move_dates(id, today),
            View::Tomorrow => self.store.move_dates(id, today + Duration::days(1)),
            View::Completed => self.complete_task_from_drop(&existing, cx).map(|_| ()),
            View::WontDo => self.store.set_wont_do(id, true),
            View::Trash => self.store.delete_task(id),
            View::Day(day) => self.store.move_dates(id, *day),
            View::All | View::Search(_) | View::Filter(_) | View::Summary => Ok(()),
        };
        if self.check(result).is_some() {
            lists_panel::highlight_destination(view, cx);
        }
        self.reload(cx);
    }

    /// Drops a dragged task right before `target`, inheriting `target`'s parent (used by dev-state `move=A>B`).
    #[cfg(debug_assertions)]
    pub(super) fn drop_task(&mut self, dragged: Id, target: Id, cx: &mut Context<Self>) {
        let parent = self.store.task(target).ok().flatten().and_then(|t| t.parent_id);
        let result = self.store.move_task_in_tree(dragged, parent, Some((target, false)));
        self.check(result);
        self.reload(cx);
    }

    /// Parents in the current view that have at least one visible subtask.
    pub(super) fn parent_task_ids(&self, strings: &Strings, cx: &App) -> Vec<Id> {
        self.rows_with(strings, &HashSet::new(), &HashSet::new(), cx)
            .into_iter()
            .filter_map(|row| match row {
                Row::Task { task, has_children: true, .. } => Some(task.id),
                _ => None,
            })
            .collect()
    }

    pub(super) fn toggle_all_subtasks_now(&mut self, cx: &mut Context<Self>) {
        let parents = self.parent_task_ids(i18n::t(cx), cx);
        if parents.is_empty() {
            return;
        }
        let any_expanded = parents.iter().any(|id| !self.task_is_folded(*id));
        self.update_group_visibility(cx, |this| this.set_tasks_folded(parents, any_expanded));
    }

    pub(super) fn supports_board_layouts(&self) -> bool {
        !matches!(self.view, View::Trash | View::Completed | View::WontDo | View::Search(_))
    }

    fn toggle_all_groups(&mut self, _: &ToggleAllGroups, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        let strings = i18n::t(cx);
        let rows = self.rows_with(strings, &self.collapsed_tasks, &HashSet::new(), cx);
        let mut sections: Vec<Section> = Vec::new();
        let mut groups: Vec<task_rows::CollapseKey> = Vec::new();
        let mut current_subproject: Option<Id> = None;
        for row in rows {
            match row {
                Row::Section { section, .. } => {
                    if !sections.contains(&section) {
                        sections.push(section);
                    }
                }
                Row::Subproject { list, .. } => {
                    current_subproject = Some(list.id);
                    let key = task_rows::CollapseKey::Subproject(list.id);
                    if !groups.contains(&key) {
                        groups.push(key);
                    }
                }
                Row::Day { label, drop, .. } => {
                    let key = task_rows::day_collapse_key_in(current_subproject, &label, drop.as_ref());
                    if !groups.contains(&key) {
                        groups.push(key);
                    }
                }
                Row::Task { .. } => {}
            }
        }
        if sections.is_empty() && groups.is_empty() {
            return;
        }
        let any_expanded = sections.iter().any(|s| !self.collapsed_sections.contains(s))
            || groups.iter().any(|g| !self.collapsed_days.contains(g));
        self.update_group_visibility(cx, |this| {
            if any_expanded {
                this.collapsed_sections.extend(sections);
                this.collapsed_days.extend(groups);
            } else {
                for s in sections {
                    this.collapsed_sections.remove(&s);
                }
                for g in groups {
                    this.collapsed_days.remove(&g);
                }
            }
        });
    }

    fn open_selected_as_sticky(&mut self, _: &OpenAsSticky, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) || matches!(self.view, View::Trash) {
            return;
        }
        if let Some(id) = self.selected {
            if self.is_task_id_read_only(id) {
                return;
            }
            desktop_common::open_sticky_note(self.store.clone(), id, cx);
        }
    }

    fn toggle_all_subtasks(&mut self, _: &ToggleAllSubtasks, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) {
            return;
        }
        self.toggle_all_subtasks_now(cx);
    }

    fn add_subtask_selected(&mut self, _: &AddSubtask, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocks_task_list_shortcuts(window, cx) || self.view == View::Trash {
            return;
        }
        if let Some(id) = self.selected {
            if self.is_task_id_read_only(id) {
                return;
            }
            self.start_detail(id, "subtask", window, cx);
        }
    }

    /// The details' own picker for a task, for the right-click menu and the calendar's.
    pub fn start_detail(&mut self, id: Id, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.kanban.enabled && !self.timeline.enabled && self.selected.is_none() {
            self.open_card(id, cx);
            self.card_detail.update(cx, |detail, cx| detail.start(what, window, cx));
        } else {
            self.select(id, cx);
            self.detail.update(cx, |detail, cx| detail.start(what, window, cx));
        }
    }
}
