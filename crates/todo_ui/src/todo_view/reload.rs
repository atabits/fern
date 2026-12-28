//! Read and derive the next view at one SQLite revision. No live UI state
//! changes until the entire read succeeds.

use super::*;
use desktop_common::task_snapshot::TaskSnapshot;
use fern_core::calendar_options::CALENDAR_MODERN_SETTING;

#[derive(Clone, PartialEq)]
struct ReadOptions {
    layout: Option<layout_settings::WindowLayout>,
    view: View,
    today: NaiveDate,
    extra_ids: HashSet<Id>,
    suggestions: bool,
    editing_filter: bool,
    templates: bool,
}

struct Snapshot {
    view: View,
    today: NaiveDate,
    preferences: fern_core::Preferences,
    tasks: Vec<Task>,
    manual_task_ranks: HashMap<Id, usize>,
    extra: HashMap<Id, Task>,
    lists: Vec<List>,
    tags: Vec<Tag>,
    folders: Vec<ListFolder>,
    filters: Vec<(fern_core::SmartFilter, usize)>,
    counts: ViewCounts,
    all_sections: HashMap<Option<Id>, Vec<fern_core::ListSection>>,
    project_progress: HashMap<Id, fern_core::things::ProjectProgress>,
    subtask_progress: HashMap<Id, task_rows::SubtaskProgress>,
    settings: layout_settings::WindowLayout,
    modern: bool,
    busy_days: HashSet<NaiveDate>,
    has_today: bool,
    suggestions: Option<fern_core::suggest::Suggestions>,
    filter_tasks: Option<Vec<Task>>,
    templates: Option<Vec<fern_core::Template>>,
}

impl ReadOptions {
    fn load(self, store: &Store) -> anyhow::Result<Snapshot> {
        store.read_snapshot(|store| self.read(store))
    }

    fn read(self, store: &Store) -> anyhow::Result<Snapshot> {
        let TaskSnapshot { tasks, lists, tags } = TaskSnapshot::load(store)?;
        let preferences = store.preferences()?;
        let today = self.today;
        let tree = fern_core::ListTree::build(&lists);
        let filters: Vec<_> = store
            .filters()?
            .into_iter()
            .map(|filter| {
                let count = tasks
                    .iter()
                    .filter(|t| filter.matches_with_lists(t, today, preferences.week_start, Some(&tree)))
                    .count();
                (filter, count)
            })
            .collect();

        // A sync may have deleted the current list or filter. Load the settings
        // and rows for the fallback view at this same revision.
        let view = match self.view {
            View::List(id) if !tree.contains(id) => View::Inbox,
            View::Filter(id) if !filters.iter().any(|(f, _)| f.id == id) => View::Inbox,
            view => view,
        };
        let key = TodoView::key_for_view(&view);
        let settings = match self.layout {
            Some(layout) => layout,
            None => std::sync::Arc::new(Self::settings(store, &key)?),
        };
        let modern = store.setting(CALENDAR_MODERN_SETTING)?.as_deref() == Some("1");
        let show_completed = matches!(view, View::Today | View::Tomorrow | View::Next7Days)
            && TodoView::view_flag_from(&settings, "show_completed", &key, true);
        let suggestions = (self.suggestions && view == View::Today).then(|| {
            let hidden = tree.effectively_hidden_ids();
            let visible: Vec<_> = tasks
                .iter()
                .filter(|t| t.list_id.is_none_or(|id| !hidden.contains(&id)))
                .cloned()
                .collect();
            fern_core::suggest::suggestions(&visible, today)
        });
        // Keep only the handful of rows that may have left the current view
        // while their details, context menus or completion animations are open.
        let extra = if self.extra_ids.is_empty() {
            HashMap::new()
        } else {
            tasks
                .iter()
                .filter(|task| self.extra_ids.contains(&task.id))
                .map(|task| (task.id, task.clone()))
                .collect()
        };
        let busy_days = tasks
            .iter()
            .filter(|t| !t.is_closed() && !t.is_deleted())
            .filter_map(|t| t.due_date)
            .collect();
        let has_today = tasks.iter().any(|t| {
            !t.is_deleted()
                && t.completed_at
                    .and_then(|ts| Local.timestamp_millis_opt(ts).single())
                    .is_some_and(|at| at.date_naive() == today)
        });
        let counts = store.counts_from(&tasks, today)?;
        let filter_tasks = self.editing_filter.then(|| tasks.clone());
        // Use the full snapshot, before day, tag, and completion filters remove children.
        let mut subtask_progress = HashMap::<Id, task_rows::SubtaskProgress>::new();
        for child in &tasks {
            if let Some(parent) = child.parent_id.filter(|&id| id != child.id) {
                subtask_progress.entry(parent).or_default().record(child);
            }
        }
        subtask_progress.retain(|_, progress| progress.total > 0);
        let tasks = store.tasks_in_from_with_today_completed(tasks, &view, today, show_completed)?;
        // Keep the ordinary snapshot in its canonical order for all other layouts.
        // Reading ranks here lets the user switch layouts without another DB query.
        let manual_task_ranks = if matches!(view, View::List(_))
            && CompletedDisplay::from_settings(&settings, &key) == Some(CompletedDisplay::InPlace)
        {
            store.manual_task_ranks(&tasks)?
        } else {
            HashMap::new()
        };
        Ok(Snapshot {
            manual_task_ranks,
            view,
            today,
            preferences,
            tasks,
            extra,
            lists,
            tags,
            filters,
            counts,
            settings,
            modern,
            busy_days,
            has_today,
            suggestions,
            filter_tasks,
            folders: store.list_folders()?,
            all_sections: store.all_list_sections()?,
            project_progress: store.all_subtree_project_progress()?,
            subtask_progress,
            templates: self.templates.then(|| store.templates()).transpose()?,
        })
    }

    fn settings(store: &Store, view_key: &str) -> anyhow::Result<HashMap<String, String>> {
        let mut keys = TodoView::view_setting_keys(view_key);
        keys.push(format!("timeline_scale:{view_key}"));
        let mut refs: Vec<_> = keys.iter().map(String::as_str).collect();
        refs.extend_from_slice(&[
            "kanban:column_size",
            "kanban:column_color",
            "kanban:quick_add",
            "timeline_secondary_tz",
            "timeline_color_by",
            "timeline_show_weekends",
            "collapsed_folders",
            "collapsed_tags",
            "tags_collapsed",
        ]);
        store.settings_batch(&refs, &["kanban:section_color:"])
    }
}

impl TodoView {
    fn read_options(&self) -> ReadOptions {
        let mut extra_ids: HashSet<Id> = self.selected.into_iter().chain(self.card).collect();
        if let Some(FocusedTarget::Task(id)) = self.focused {
            extra_ids.insert(id);
        }
        if let Some((task, _, _)) = &self.overlays.context_menu {
            extra_ids.insert(task.id);
        }
        for (&id, pending) in &self.completing {
            extra_ids.insert(id);
            if let crate::undo::UndoAction::ReopenRepeat { copy, .. } = &pending.undo {
                extra_ids.insert(*copy);
            }
        }
        ReadOptions {
            layout: self.local_layout.clone(),
            view: self.view.clone(),
            today: Self::today(),
            extra_ids,
            suggestions: self.suggestions_open.is_some(),
            editing_filter: self.overlays.filter_edit.is_some(),
            templates: self.quick_add.templates_open,
        }
    }

    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.refresh.set_active_pending(active) {
            self.reload_inner(false, false, cx);
        } else {
            if !active {
                self.pending_reload = None;
            }
            self.sync_subview_active(cx);
        }
    }

    pub fn sync_external(&mut self, cx: &mut Context<Self>) {
        self.refresh.mark_dirty();
        if self.refresh.is_active() {
            self.reload_external(cx);
        }
    }

    pub fn reload_external(&mut self, cx: &mut Context<Self>) {
        let Some(path) = desktop_common::DbPath::get(cx) else {
            self.reload_inner(false, false, cx);
            return;
        };
        // Replacing the task cancels delivery of an earlier result. Local
        // writes and navigation cancel it too, before their synchronous reload.
        self.refresh.mark_dirty();
        let options = self.read_options();
        let requested = options.clone();
        let revision = crate::data_version::DataVersion::revision(cx);
        let read = desktop_common::DbRunner::read(path, cx, move |store| options.load(store));
        self.pending_reload = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                this.pending_reload = None;
                if this.view != requested.view || !this.refresh.is_active() {
                    return;
                }
                // A selection, card or filter can change without navigating.
                // Those inputs determine which extra rows the snapshot holds.
                if revision != crate::data_version::DataVersion::revision(cx)
                    || requested != this.read_options()
                {
                    this.reload_external(cx);
                    return;
                }
                this.finish_reload(result, false, cx);
            });
        }));
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.reload_inner(false, true, cx);
    }

    pub(super) fn reload_inner(&mut self, switched: bool, notify_notes: bool, cx: &mut Context<Self>) {
        self.pending_reload = None;
        if notify_notes {
            crate::data_version::data_changed_scoped(
                cx.entity_id(),
                crate::data_version::DataScope::TASKS | crate::data_version::DataScope::LISTS,
                cx,
            );
        }
        self.finish_reload(self.read_options().load(&self.store), switched, cx);
    }

    fn finish_reload(&mut self, result: anyhow::Result<Snapshot>, mut switched: bool, cx: &mut Context<Self>) {
        let snapshot = match result {
            Ok(snapshot) => snapshot,
            Err(err) => {
                self.load_error = Some(desktop_common::task_snapshot::report_error("todo", &err));
                self.refresh.mark_dirty();
                cx.notify();
                return;
            }
        };
        let retry = self.load_error.take().is_some();
        // A missing focused target must not silently become Inbox or a
        // neighbouring task. Keep the inputs alive for recovery or restore.
        self.target_unavailable = match self.focused {
            Some(FocusedTarget::Project(id)) => snapshot.view != View::List(id),
            Some(FocusedTarget::Task(id)) => snapshot.extra.get(&id).is_none_or(Task::is_deleted),
            _ => false,
        };
        if self.target_unavailable {
            self.refresh.mark_clean(cx);
            cx.notify();
            return;
        }
        if snapshot.view != self.view {
            // On a remote delete there was no local navigation to park the board.
            self.stash_project_drafts(cx);
            switched = true;
        }
        switched |= retry && self.loaded_view.as_ref() != Some(&snapshot.view);
        self.loaded_view = Some(snapshot.view.clone());
        self.view = snapshot.view;
        let prev_selected_in_view = !switched
            && self
                .selected
                .is_some_and(|id| self.tasks.iter().any(|t| t.id == id) || self.completing.contains_key(&id));
        let prev_card_in_view = !switched
            && self
                .card
                .is_some_and(|id| self.tasks.iter().any(|t| t.id == id) || self.completing.contains_key(&id));
        let prev_visible_ids = if prev_selected_in_view && self.uses_list_detail_panel() {
            self.visible_task_ids(i18n::t(cx), cx)
        } else {
            Vec::new()
        };
        let previous_mode = self.preferences.tab_bar;
        self.preferences = snapshot.preferences;
        self.sync_detail_inset(cx);
        if let Some((cached, _, _)) = &mut self.overlays.context_menu
            && let Some(task) = snapshot.extra.get(&cached.id)
        {
            cached.tags.clone_from(&task.tags);
        }
        let today = snapshot.today;
        self.lists = snapshot.lists;
        self.filters = snapshot.filters;
        self.refresh_list_colors();
        self.refresh_archived_list_ids();
        self.sync_tab_bar_mode(previous_mode, cx);
        self.refresh_project_shortcuts(cx);
        if switched {
            self.active_inline_project = None;
        } else if let Some(active_sub) = self.active_inline_project {
            let list_tree = fern_core::ListTree::build(&self.lists);
            let valid = self.preferences.show_subprojects_in_list
                && matches!(self.view, View::List(root_id)
                    if active_sub != root_id
                        && !list_tree.is_effectively_archived(root_id)
                        && list_tree.active_descendants(root_id).iter().any(|d| d.id == active_sub));
            if !valid {
                self.active_inline_project = None;
            }
        }
        self.sync_subview_active(cx);
        self.sync_input_placeholder(cx);
        self.completing.retain(|id, pending| {
            pending.view == self.view
                && !cx.reduce_motion()
                && snapshot.extra.get(id).is_some_and(|task| {
                    !task.is_deleted()
                        && !task.is_wont_do()
                        && task.list_id == pending.before.list_id
                        && match &pending.undo {
                            crate::undo::UndoAction::Reopen { .. } => task.is_completed(),
                            crate::undo::UndoAction::ReopenRepeat { copy, .. } => snapshot
                                .extra
                                .get(copy)
                                .is_some_and(|t| t.is_completed() && !t.is_deleted()),
                            _ => false,
                        }
                })
        });
        self.busy_days = snapshot.busy_days;
        let settings = snapshot.settings;
        let timeline_scale_key = format!("timeline_scale:{}", self.view_key());
        self.reload_view_settings_from(&settings);
        self.kanban.column_size = match settings.get("kanban:column_size").map(String::as_str) {
            Some("s") => 0,
            Some("l") => 2,
            _ => 1,
        };
        self.kanban.column_color = settings.get("kanban:column_color").is_some_and(|v| v == "1");
        self.kanban.quick_add = settings.get("kanban:quick_add").is_some_and(|v| v == "1");
        self.timeline.secondary_tz = settings
            .get("timeline_secondary_tz")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && crate::calendar::is_valid_timezone(s));
        self.timeline.color_by = settings
            .get("timeline_color_by")
            .and_then(|c| ColorBy::from_code(c))
            .unwrap_or(ColorBy::List);
        self.timeline.show_weekends = settings.get("timeline_show_weekends").map(String::as_str) != Some("0");
        self.timeline.modern = snapshot.modern;
        self.timeline.scale = settings
            .get(&timeline_scale_key)
            .and_then(|s| s.parse().ok())
            .filter(|s| *s < 3)
            .unwrap_or(0);
        self.all_sections = snapshot.all_sections;
        self.project_progress = snapshot.project_progress;
        self.sections = match self.section_owner() {
            Some(list) => self.all_sections.get(&list).cloned().unwrap_or_default(),
            None => Vec::new(),
        };
        self.kanban.section_colors = self
            .sections
            .iter()
            .filter_map(|s| {
                settings
                    .get(&format!("kanban:section_color:{}", s.id))
                    .filter(|c| !c.is_empty())
                    .map(|c| (s.id, c.clone()))
            })
            .collect();
        self.folders = snapshot.folders;
        self.collapsed_folders = settings
            .get("collapsed_folders")
            .map(String::as_str)
            .unwrap_or("")
            .split(',')
            .filter_map(|id| Id::parse_str(id).ok())
            .collect();
        self.collapsed_tags = settings
            .get("collapsed_tags")
            .map(String::as_str)
            .unwrap_or("")
            .lines()
            .map(str::to_owned)
            .collect();
        self.tags_collapsed = settings.get("tags_collapsed").is_some_and(|v| v == "1");
        if let Some(suggestions) = snapshot.suggestions {
            self.cached_suggestions = suggestions;
        }
        if let (Some(edit), Some(tasks)) = (&mut self.overlays.filter_edit, snapshot.filter_tasks) {
            edit.all_tasks = tasks;
        }
        if let Some(templates) = snapshot.templates {
            self.cached_templates = templates;
        }
        let completed = std::mem::take(&mut self.completion_changed);
        if !cx.reduce_motion() {
            use desktop_common::celebration::{Milestone, celebrate};
            if completed && self.counts.today > 0 && snapshot.counts.today == 0 {
                celebrate(Milestone::Today, cx);
            } else if completed && snapshot.has_today && self.completed_day != Some(today) {
                celebrate(Milestone::FirstTask, cx);
            }
            self.completed_day = snapshot.has_today.then_some(today);
        }
        self.counts = snapshot.counts;
        self.tasks = snapshot.tasks;
        self.manual_task_ranks = snapshot.manual_task_ranks;
        self.subtask_progress = snapshot.subtask_progress;
        self.tags = snapshot.tags;
        self.refresh_tag_colors();
        self.reload_today_habits(cx);
        self.reload_today_countdowns();
        self.panel_dnd.lists_index_dirty = true;
        self.invalidate_rows();
        let lists = self.active_lists();
        if let Some(FocusedTarget::Task(id)) = self.focused {
            // Even a retry of the initial read must load the requested task.
            // It can be a subtask or a closed task outside the All view.
            self.selected = Some(id);
            self.detail.update(cx, |detail, cx| {
                detail.set_lists(lists);
                detail.refresh(snapshot.extra.get(&id).cloned(), cx);
            });
        } else if switched {
            self.reset_view_transients(cx);
            self.list_state = Self::new_list_state();
            self.list_entries.clear();
            self.list_entry_ctx.clear();
            self.list_rows = Rc::new(Vec::new());
            self.synced_list_key = None;
            let selected = self.previous_project_selection().or_else(|| self.default_task_for_view(cx));
            self.selected = selected.as_ref().map(|t| t.id);
            self.detail.update(cx, |detail, cx| {
                detail.set_lists(lists);
                detail.show(selected, cx);
            });
        } else {
            self.multi_selected.retain(|id| self.tasks.iter().any(|t| t.id == *id));
            if self.multi_selected.len() <= 1 {
                self.multi_selected.clear();
                self.batch_menu = None;
            }
            // Keep completed tasks open after they leave a view like Today, as well as tasks
            // explicitly opened from outside the view (such as a subtask from the detail panel).
            // When an open task leaves the current view (e.g. rescheduled to another day or moved
            // to another list), advance selection to a visible neighbor or clear the detail panel.
            let task_by_id = |id| {
                self.tasks
                    .iter()
                    .find(|task| task.id == id)
                    .or_else(|| snapshot.extra.get(&id))
                    .cloned()
            };
            let prev_selected = self.selected;
            let keep_selected = prev_selected.and_then(task_by_id).filter(|task| {
                let in_view = self.tasks.iter().any(|t| t.id == task.id) || self.completing.contains_key(&task.id);
                task.is_deleted() == (self.view == View::Trash)
                    && (in_view
                        || !prev_selected_in_view
                        || (task.is_completed()
                            && !task.is_wont_do()
                            && !self.advance_on_filter_completion()
                            && !matches!(self.view, View::Completed)))
            });
            let selected = match keep_selected {
                Some(task) => Some(task),
                None => prev_selected
                    .and_then(|left_id| self.fallback_selection_after_leave(left_id, &prev_visible_ids, cx)),
            };
            self.selected = selected.as_ref().map(|t| t.id);
            if self.selected != prev_selected {
                self.selection_anchor = self.selected;
            }
            if let Some(card_id) = self.card {
                let card_in_view =
                    self.tasks.iter().any(|t| t.id == card_id) || self.completing.contains_key(&card_id);
                let card_task = task_by_id(card_id).filter(|task| {
                    task.is_deleted() == (self.view == View::Trash)
                        && (card_in_view
                            || !prev_card_in_view
                            || (task.is_completed()
                                && !task.is_wont_do()
                                && !matches!(self.view, View::Completed)))
                });
                if let Some(card_task) = card_task {
                    let card_lists = lists.clone();
                    self.card_detail.update(cx, |detail, cx| {
                        detail.set_lists(card_lists);
                        detail.refresh(Some(card_task), cx);
                    });
                } else {
                    self.close_card(cx);
                }
            }
            self.detail.update(cx, |detail, cx| {
                detail.set_lists(lists);
                detail.refresh(selected, cx);
            });
        }
        if self.is_multi_selecting() && self.uses_timeline_layout() {
            self.timeline_visibility_changed(cx);
        }
        self.sync_kanban_column_state(cx);
        if switched {
            self.restore_project_position();
        }
        self.sync_project_input(cx);
        self.refresh.mark_clean(cx);
        cx.notify();
    }
}
