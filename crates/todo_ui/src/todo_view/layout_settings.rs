use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::resize::{self, DraggedEdge, Panel};

/// A local override only for manually ordered project lists. Existing clients
/// and other layouts continue to read the original show_completed boolean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CompletedDisplay {
    Hidden,
    Bottom,
    InPlace,
}

impl CompletedDisplay {
    pub(super) fn from_settings(settings: &HashMap<String, String>, key: &str) -> Option<Self> {
        match settings.get(&format!("project_completed:{key}"))?.as_str() {
            "hidden" => Some(Self::Hidden),
            "bottom" => Some(Self::Bottom),
            "in_place" => Some(Self::InPlace),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Bottom => "bottom",
            Self::InPlace => "in_place",
        }
    }
}

pub(super) const VIEW_SETTING_NAMES: [&str; 11] = [
    "show_details",
    "kanban",
    "timeline",
    "kanban_workflow",
    "show_completed",
    "project_completed",
    "descending",
    "kanban:hide_new_section",
    "kanban:folds",
    "group",
    "sort",
];

/// Additional windows inherit the saved layout once, including views they
/// have not visited yet. A background read keeps an immutable copy.
pub(super) type WindowLayout = Arc<HashMap<String, String>>;

impl TodoView {
    pub(super) fn initial_layout(store: &Store) -> WindowLayout {
        let mut prefixes = VIEW_SETTING_NAMES.map(|name| format!("{name}:")).to_vec();
        prefixes.push("timeline_scale:".to_owned());
        prefixes.push("kanban:section_color:".to_owned());
        let prefixes: Vec<_> = prefixes.iter().map(String::as_str).collect();
        let settings = store.settings_batch(&[
            "kanban:column_size", "kanban:column_color", "kanban:quick_add",
            "timeline_secondary_tz", "timeline_color_by", "timeline_show_weekends",
            "collapsed_folders", "collapsed_tags", "tags_collapsed",
        ], &prefixes).unwrap_or_else(|err| {
            desktop_common::logging::log_warn("todo", format!("cannot load window layout: {err:#}"));
            HashMap::new()
        });
        Arc::new(settings)
    }

    pub(super) fn set_layout_setting(&mut self, key: &str, value: &str) -> anyhow::Result<()> {
        if let Some(layout) = &mut self.local_layout {
            Arc::make_mut(layout).insert(key.to_owned(), value.to_owned());
            Ok(())
        } else {
            self.store.set_setting(key, value)
        }
    }

    pub(super) fn clear_layout_setting(&mut self, key: &str) -> anyhow::Result<()> {
        if let Some(layout) = &mut self.local_layout {
            Arc::make_mut(layout).remove(key);
            Ok(())
        } else {
            self.store.delete_setting(key)
        }
    }

    pub(super) fn view_setting_keys(view_key: &str) -> Vec<String> {
        VIEW_SETTING_NAMES.iter().map(|name| format!("{name}:{view_key}")).collect()
    }

    /// Reads a per-view boolean flag from an already-loaded settings snapshot.
    pub(super) fn view_flag_from(settings: &HashMap<String, String>, name: &str, view_key: &str, default: bool) -> bool {
        let key = format!("{name}:{view_key}");
        settings.get(&key).map_or(default, |v| v == "1")
    }

    /// Applies all per-view flags and sort/group settings from a batched settings snapshot.
    pub(super) fn reload_view_settings_from(&mut self, settings: &HashMap<String, String>) {
        let key = self.view_key();
        self.show_details = Self::view_flag_from(settings, "show_details", &key, false);
        self.kanban.enabled = Self::view_flag_from(settings, "kanban", &key, false);
        self.timeline.enabled = Self::view_flag_from(settings, "timeline", &key, false);
        self.kanban.workflow = Self::view_flag_from(settings, "kanban_workflow", &key, false);
        self.show_completed = Self::view_flag_from(settings, "show_completed", &key, true);
        self.project_completed = CompletedDisplay::from_settings(settings, &key);
        self.sort_descending = Self::view_flag_from(settings, "descending", &key, false);
        self.hide_new_section = Self::view_flag_from(settings, "kanban:hide_new_section", &key, false);

        let get = |what: &str| settings.get(&format!("{what}:{key}")).map(String::as_str).unwrap_or("");
        // A background snapshot taken before a click must not undo a newer local choice.
        if self.kanban.enabled && self.uses_board_layout() {
            if self.kanban.folds_view.as_ref() != Some(&key) {
                let (tasks, groups) = serde_json::from_str(get("kanban:folds")).unwrap_or_default();
                self.kanban.folded_tasks = tasks;
                self.kanban.folded_sub = groups;
                self.kanban.revealed.clear();
                self.kanban.folds_view = Some(key.clone());
            }
        } else {
            self.kanban.folds_view = None;
        }
        // A tag's view is grouped by list until chosen otherwise, as the original's.
        let group = match get("group") {
            g if g.is_empty() && matches!(self.view, View::Tag(_)) => GroupBy::List,
            // The original's board of a smart list has a column per list.
            g if g.is_empty() && self.kanban.enabled && self.view.shows_list_names() => GroupBy::List,
            g => GroupBy::from_key(g),
        };
        let group = if self.kanban.enabled && !self.timeline.enabled && group == GroupBy::None {
            if self.view.shows_list_names() { GroupBy::List } else { GroupBy::Custom }
        } else {
            group
        };
        self.sort_by = SortBy::from_key(get("sort"));
        self.group_by = group;
        self.invalidate_rows();
    }

    /// Loads all per-view flags and sort/group settings from SQLite in a single batched query so
    /// `render()`, `rows()`, `board_columns()`, and `move_task_drag()` perform zero DB queries.
    pub(super) fn reload_view_settings(&mut self) {
        if let Some(settings) = self.local_layout.clone() {
            self.reload_view_settings_from(&settings);
        } else {
            let keys = Self::view_setting_keys(&self.view_key());
            let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            let result = self.store.settings_batch(&key_refs, &[]);
            if let Some(settings) = self.check(result) {
                self.reload_view_settings_from(&settings);
            }
        }
    }

    /// Cached per-list switch of the header's "…" menu ("Show Completed", "Show Details", etc.).
    /// Pure memory read — zero SQLite queries.
    pub(super) fn view_flag(&self, name: &str, default: bool) -> bool {
        match name {
            "show_details" => self.show_details,
            "kanban" => self.kanban.enabled,
            "timeline" => self.timeline.enabled,
            "kanban_workflow" => self.kanban.workflow,
            "show_completed" => self.completed_display() != CompletedDisplay::Hidden,
            "descending" => self.sort_descending,
            "kanban:hide_new_section" => self.hide_new_section,
            _ => default,
        }
    }

    pub(super) fn supports_completed_placement(&self) -> bool {
        matches!(self.view, View::List(_))
            && !self.uses_board_layout()
            && self.sort_settings() == (SortBy::Custom, GroupBy::Custom)
    }

    pub(super) fn completed_display(&self) -> CompletedDisplay {
        if self.supports_completed_placement()
            && let Some(mode) = self.project_completed
        {
            return mode;
        }
        if self.show_completed { CompletedDisplay::Bottom } else { CompletedDisplay::Hidden }
    }

    pub(super) fn set_completed_display(&mut self, mode: CompletedDisplay, cx: &mut Context<Self>) {
        self.overlays.header_menu_open = false;
        if !self.supports_completed_placement() || mode == self.completed_display() {
            cx.notify();
            return;
        }
        let key = format!("project_completed:{}", self.view_key());
        let result = (|| -> anyhow::Result<_> {
            let ranks = if mode == CompletedDisplay::InPlace {
                self.store.manual_task_ranks(&self.tasks)?
            } else {
                HashMap::new()
            };
            self.set_layout_setting(&key, mode.key())?;
            Ok(ranks)
        })();
        let Some(ranks) = self.check(result) else {
            cx.notify();
            return;
        };
        self.update_group_visibility(cx, |this| {
            this.project_completed = Some(mode);
            this.manual_task_ranks = ranks;
            if mode == CompletedDisplay::Bottom {
                this.collapsed_sections.remove(&Section::Completed);
            }
        });
        if self.is_multi_selecting() {
            // Preserve selections that remain visible. A hidden task must not
            // silently remain a target of the next batch action.
            let visible = self.visible_task_ids(i18n::t(cx), cx);
            let keep: Vec<_> = visible.iter().copied().filter(|id| self.multi_selected.contains(id)).collect();
            if keep.len() != self.multi_selected.len() {
                self.batch_menu = None;
                self.multi_selected.clear();
                self.selected = None;
                self.selection_anchor = keep.first().copied();
                match keep.as_slice() {
                    [] => self.detail.update(cx, |detail, cx| detail.show(None, cx)),
                    [only] => self.select(*only, cx),
                    _ => {
                        self.selected = self.selection_anchor;
                        self.multi_selected.extend(keep);
                    }
                }
            }
        }
        // Do not let a snapshot taken before this choice restore an older mode.
        if self.pending_reload.is_some() {
            self.reload_inner(false, false, cx);
        }
    }

    pub(super) fn toggle_view_flag(&mut self, name: &str, default: bool, cx: &mut Context<Self>) {
        let key = format!("{name}:{}", self.view_key());
        let value = !self.view_flag(name, default);
        let result = self.set_layout_setting(&key, if value { "1" } else { "0" });
        self.check(result);
        self.reload_view_settings();
        self.overlays.header_menu_open = false;
        if name == "show_completed" && matches!(self.view, View::Today | View::Tomorrow | View::Next7Days) {
            if value {
                self.collapsed_sections.remove(&Section::Completed);
            }
            self.reload_inner(false, false, cx);
        } else {
            self.sync_kanban_column_state(cx);
            cx.notify();
        }
        if name == "show_completed" && self.uses_timeline_layout() {
            self.timeline_visibility_changed(cx);
        }
    }

    /// The header menu's View: list, kanban or timeline, one at a time.
    pub(super) fn set_layout(&mut self, kanban: bool, timeline: bool, cx: &mut Context<Self>) {
        let was_board = self.uses_board_layout();
        if self.kanban.enabled && !kanban {
            self.stash_project_drafts(cx);
        }
        if self.timeline.enabled != timeline {
            self.clear_multi_selection(cx);
        }
        self.completing.clear();
        self.close_card(cx);
        let key = self.view_key();
        for (name, on) in [("kanban", kanban), ("timeline", timeline)] {
            let result = self.set_layout_setting(&format!("{name}:{key}"), if on { "1" } else { "0" });
            self.check(result);
        }
        self.reload_view_settings();
        self.timeline.from = Self::today();
        self.overlays.header_menu_open = false;
        self.sync_kanban_column_state(cx);
        if was_board != self.uses_board_layout() {
            self.sync_layout_selection(cx);
        }
        cx.notify();
    }

    pub(super) fn sort_settings(&self) -> (SortBy, GroupBy) {
        (self.sort_by, self.group_by)
    }

    pub(super) fn set_sort(&mut self, sort: Option<SortBy>, group: Option<GroupBy>, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.view_key();
        let result = sort
            .map(|s| self.set_layout_setting(&format!("sort:{key}"), s.key()))
            .into_iter()
            .chain(group.map(|g| self.set_layout_setting(&format!("group:{key}"), g.key())))
            .collect::<anyhow::Result<Vec<()>>>();
        self.check(result);
        self.reload_view_settings();
        self.sync_kanban_column_state(cx);
        if group.is_some() && self.uses_timeline_layout() {
            self.timeline_visibility_changed(cx);
        }
        self.close_sort_menu(window, cx);
    }

    /// Follows a dragged panel edge. `event.bounds` is this view's.
    pub(super) fn resize_panel(&mut self, event: &gpui::DragMoveEvent<DraggedEdge>, _: &mut Window, cx: &mut Context<Self>) {
        let panel = event.drag(cx).0;
        let bounds = event.bounds;
        let x = event.event.position.x;
        let prev = (self.resizing, self.show_lists, self.lists_width, self.detail_width);
        self.resizing = Some(panel);
        match panel {
            Panel::Lists => {
                let width = f32::from(x - bounds.left());
                // Dragged almost shut, the column hides; dragged back out, it shows again.
                self.show_lists = width >= lists_panel::COLLAPSE_BELOW;
                if self.show_lists {
                    self.lists_width = width.clamp(lists_panel::MIN_WIDTH, lists_panel::MAX_WIDTH);
                }
            }
            Panel::Detail => {
                let width = f32::from(bounds.right() - x);
                self.detail_width = width.clamp(DETAIL_MIN_WIDTH, self.max_detail_width(f32::from(bounds.size.width)).max(DETAIL_MIN_WIDTH));
            }
        }
        let widths_changed = (self.show_lists, self.lists_width, self.detail_width) != (prev.1, prev.2, prev.3);
        if widths_changed {
            self.schedule_save_widths(cx);
        }
        if widths_changed || self.resizing != prev.0 {
            cx.notify();
        }
    }

    /// The widest the details may be in a view `view_width` wide, leaving the task list its room.
    pub(super) fn max_detail_width(&self, view_width: f32) -> f32 {
        let lists = if self.show_lists { self.lists_width } else { 0. };
        view_width - lists - LIST_MIN_WIDTH
    }

    /// A double click on an edge: the panel's default width.
    fn reset_panel_width(&mut self, panel: Panel, cx: &mut Context<Self>) {
        match panel {
            Panel::Lists => self.lists_width = lists_panel::WIDTH,
            Panel::Detail => self.detail_width = DETAIL_WIDTH,
        }
        self.schedule_save_widths(cx);
        cx.notify();
    }

    fn schedule_save_widths(&mut self, cx: &mut Context<Self>) {
        self.save_widths = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            this.update(cx, |this, _| {
                for (key, width) in [("lists_width", this.lists_width), ("detail_width", this.detail_width)] {
                    if let Err(err) = this.set_layout_setting(key, &width.round().to_string()) {
                        desktop_common::logging::log_error(
                            "todo_ui",
                            format!("failed to save the panel width: {err:#}"),
                        );
                    }
                }
            })
            .ok();
        }));
    }

    /// An edge's handle; `panel` takes its width from where the edge is dropped.
    pub(super) fn resize_handle(&self, panel: Panel, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let dragged = self.resizing == Some(panel) && cx.has_active_drag();
        resize::handle(
            panel,
            dragged,
            move |_, cx| {
                this.update(cx, |this, cx| this.reset_panel_width(panel, cx)).ok();
            },
            cx,
        )
    }
}
