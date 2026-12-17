use super::*;

use gpui::{ListAlignment, ListState, list};
use ui::VerticalScrollbar;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct RowsCacheKey {
    pub(super) version: u64,
    pub(super) today: NaiveDate,
    pub(super) strings_ptr: usize,
    pub(super) sort: SortBy,
    pub(super) group: GroupBy,
    pub(super) show_completed: bool,
    pub(super) show_subprojects_in_list: bool,
    pub(super) descending: bool,
    pub(super) closed_range: ClosedRange,
    pub(super) closed_lists: Option<Vec<Option<Id>>>,
    pub(super) collapsed_tasks_len: usize,
    pub(super) collapsed_sections_len: usize,
    pub(super) collapsed_days_len: usize,
    pub(super) completing_len: usize,
    pub(super) overdue_last: bool,
    pub(super) horizons_enabled: bool,
    pub(super) week_start: chrono::Weekday,
}

/// One visual segment in the single-line project header breadcrumb trail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum BreadcrumbSegment {
    Project(Id, String),
    Ellipsis { full_path: String },
}

/// Builds a compact single-line ancestor breadcrumb trail for `list_id`.
/// For depths `1..=4` every ancestor (including the immediate parent) is shown;
/// for deeper chains (`> 4` ancestors) middle ancestors collapse into `…` with a full-path tooltip:
/// `Root / … / Grandparent / Parent`.
pub(super) fn project_breadcrumb_segments(lists: &[List], list_id: Id) -> Vec<BreadcrumbSegment> {
    let tree = fern_core::ListTree::build(lists);
    let path = tree.breadcrumb_path(list_id);
    if path.is_empty() {
        return Vec::new();
    }
    if path.len() <= 4 {
        return path
            .into_iter()
            .map(|l| BreadcrumbSegment::Project(l.id, l.name.clone()))
            .collect();
    }
    let full_path = tree.path_label(list_id, " / ");
    let first = path[0];
    let grandparent = path[path.len() - 2];
    let parent = path[path.len() - 1];
    vec![
        BreadcrumbSegment::Project(first.id, first.name.clone()),
        BreadcrumbSegment::Ellipsis { full_path },
        BreadcrumbSegment::Project(grandparent.id, grandparent.name.clone()),
        BreadcrumbSegment::Project(parent.id, parent.name.clone()),
    ]
}

/// An entry of the task list: a row, or what the list shows around the rows.
#[derive(Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub(super) enum ListEntry {
    /// The field for a new section's name.
    NewSection,
    /// Today's habits.
    Habits,
    /// The countdowns shown in Today.
    Countdowns,
    Row(Row),
}

impl ListEntry {
    /// Counts, progress and task details can change without replacing the row.
    pub(super) fn same_item(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Row(Row::Task { task: a, .. }), Self::Row(Row::Task { task: b, .. })) => a.id == b.id,
            (Self::Row(Row::Section { section: a, .. }), Self::Row(Row::Section { section: b, .. })) => a == b,
            (Self::Row(Row::Subproject { list: a, .. }), Self::Row(Row::Subproject { list: b, .. })) => a.id == b.id,
            (Self::Row(Row::Day { label: a, drop: da, .. }), Self::Row(Row::Day { label: b, drop: db, .. })) => {
                a == b && da == db
            }
            _ => self == other,
        }
    }
}

/// Uniform horizontal indent for tasks/sections inside any inline subproject (SingularityApp style:
/// all nested subproject headers align on one left edge, while their contents sit cleanly under the title).
pub(super) const SUBPROJECT_CONTENT_INDENT: f32 = 12.0;

/// Inline subproject ownership & nesting metadata precomputed per `list_entries` row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EntryProjectCtx {
    pub(super) owner: Option<Id>,
    pub(super) subproject_depth: usize,
    pub(super) is_subproject_header: bool,
}

impl EntryProjectCtx {
    pub(super) fn indent_px(self) -> f32 {
        if self.subproject_depth > 0 && !self.is_subproject_header {
            SUBPROJECT_CONTENT_INDENT
        } else {
            0.0
        }
    }
}

fn compute_entry_project_ctx(entries: &[ListEntry]) -> Vec<EntryProjectCtx> {
    let mut ctx = Vec::with_capacity(entries.len());
    let mut cur_owner: Option<Id> = None;
    let mut cur_depth: usize = 0;
    for entry in entries {
        match entry {
            ListEntry::Row(Row::Subproject { list, depth, .. }) => {
                cur_owner = Some(list.id);
                cur_depth = *depth;
                ctx.push(EntryProjectCtx {
                    owner: Some(list.id),
                    subproject_depth: *depth,
                    is_subproject_header: true,
                });
            }
            ListEntry::Row(_) => {
                ctx.push(EntryProjectCtx {
                    owner: cur_owner,
                    subproject_depth: cur_depth,
                    is_subproject_header: false,
                });
            }
            _ => {
                ctx.push(EntryProjectCtx::default());
            }
        }
    }
    ctx
}

pub(super) use ui::motion::disclosure as chevron;

impl TodoView {
    pub(super) fn new_list_state() -> ListState {
        ListState::new(0, ListAlignment::Top, px(400.)).measure_all()
    }

    /// GPUI moves the viewport to the start of a replaced range if it contains the top
    /// visible row. Remeasure retained rows in place and splice just the gaps between them.
    pub(super) fn sync_list(&mut self, entries: Vec<ListEntry>, rows: Rc<Vec<Row>>) {
        let new_ctx = compute_entry_project_ctx(&entries);
        let old = &self.list_entries;
        let old_ctx = &self.list_entry_ctx;
        let splice = |ix: usize, remove: usize, insert: usize| {
            self.list_state.splice(ix..ix + remove, insert);
            if insert > 0 {
                self.list_state.remeasure_items(ix..ix + insert);
            }
        };
        let (mut old_ix, mut ix) = (0, 0);
        while let (Some(a), Some(b)) = (old.get(old_ix), entries.get(ix)) {
            if a.same_item(b) {
                if a != b || old_ctx.get(old_ix) != new_ctx.get(ix) {
                    self.list_state.remeasure_items(ix..ix + 1);
                }
                old_ix += 1;
                ix += 1;
                continue;
            }

            // A deletion (or its undo) leaves the shorter sequence in order. Only
            // search the excess rows in the longer sequence, consuming each gap once.
            let before = &old[old_ix..];
            let after = &entries[ix..];
            let deleting = before.len() > after.len();
            let (longer, next) = if deleting { (before, b) } else { (after, a) };
            let excess = before.len().abs_diff(after.len());
            let Some(gap) = (1..=excess).find(|&n| longer[n].same_item(next)) else {
                break;
            };
            if deleting {
                splice(ix, gap, 0);
                old_ix += gap;
            } else {
                splice(ix, 0, gap);
                ix += gap;
            }
        }

        // For mixed edits or reordering, keep the unchanged suffix as well.
        if old_ix < old.len() || ix < entries.len() {
            let suffix = old[old_ix..]
                .iter()
                .zip(&old_ctx[old_ix..])
                .rev()
                .zip(entries[ix..].iter().zip(&new_ctx[ix..]).rev())
                .take_while(|(a, b)| a == b)
                .count();
            splice(ix, old.len() - old_ix - suffix, entries.len() - ix - suffix);
        }
        // These widgets get their contents outside the task rows.
        for (ix, entry) in entries.iter().enumerate() {
            if matches!(entry, ListEntry::Habits | ListEntry::Countdowns) {
                self.list_state.remeasure_items(ix..ix + 1);
            }
        }
        self.list_rows = rows;
        self.list_entries = entries;
        self.list_entry_ctx = new_ctx;
    }

    pub(super) fn sync_list_entries(&mut self, strings: &Strings, cx: &App) -> bool {
        let rows = self.rows_rc(strings, cx);
        let rows_empty = rows.is_empty();
        let list_key = (
            self.rows_cache_key(strings, cx),
            self.new_section.is_some(),
            self.view == View::Next7Days,
            self.active_inline_project,
        );
        if self.synced_list_key.as_ref() == Some(&list_key) && !self.list_entries.is_empty() {
            for (ix, entry) in self.list_entries.iter().enumerate() {
                if matches!(entry, ListEntry::Habits | ListEntry::Countdowns) {
                    self.list_state.remeasure_items(ix..ix + 1);
                }
            }
        } else {
            let mut entries = Vec::with_capacity(rows.len() + 3);
            if self.new_section.is_some() {
                entries.push(ListEntry::NewSection);
            }
            // In Next 7 Days today's habits come first, as the original's.
            if self.view == View::Next7Days {
                entries.push(ListEntry::Habits);
            }
            entries.extend(rows.iter().cloned().map(ListEntry::Row));
            if self.view != View::Next7Days {
                entries.push(ListEntry::Habits);
            }
            entries.push(ListEntry::Countdowns);
            self.track_list_changes(&entries, cx);
            self.sync_list(entries, rows);
            self.synced_list_key = Some(list_key);
        }
        rows_empty
    }

    pub(super) fn render_entry(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        // Each entry spans the list's width, as in the column the list replaced.
        let entry_bounds = self.list_entry_bounds.clone();
        let ctx = self.list_entry_ctx.get(ix).copied().unwrap_or_default();
        let indent_px = ctx.indent_px();
        let gap = self.drag_gap(ix, cx);
        let row = div()
            .relative()
            .w_full()
            .px(px(LIST_COLUMN_INSET))
            .child(
                gpui::canvas(move |area, _, _| {
                    entry_bounds.borrow_mut().insert(ix, area);
                }, |_, _, _, _| {})
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .when(indent_px > 0., |el| el.pl(px(indent_px)))
                    .child(ui::motion::nudge(("drop-space", ix), self.render_entry_content(ix, ctx, cx), 0., gap)),
            );
        self.animate_entry(ix, row, cx)
    }

    pub(super) fn render_entry_content(&mut self, ix: usize, ctx: EntryProjectCtx, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let empty = || div().into_any_element();
        match self.list_entries.get(ix).cloned() {
            Some(ListEntry::NewSection) => match self.new_section.clone() {
                Some(input) => h_flex()
                    .h(px(32.))
                    .mx(px(GUTTER))
                    .px_2()
                    .rounded(px(6.))
                    .bg(cx.theme().colors().surface_background)
                    .child(input)
                    .into_any_element(),
                None => empty(),
            },
            Some(ListEntry::Habits) => self.render_habits(strings, cx).unwrap_or_else(empty),
            Some(ListEntry::Countdowns) => self.render_countdowns(strings, cx).unwrap_or_else(empty),
            Some(ListEntry::Row(Row::Section { section, count, collapsed })) => {
                self.render_section(section, count, collapsed, strings, cx)
            }
            Some(ListEntry::Row(Row::Subproject { list, depth, progress, task_count, .. })) => {
                self.render_inline_subproject(list, depth, progress, task_count, strings, cx)
            }
            // As the original's, a group folds by its header, the arrow in the gutter.
            Some(ListEntry::Row(Row::Day { label, count, drop })) => {
                let key = task_rows::day_collapse_key_in(ctx.owner, &label, drop.as_ref());
                let collapsed = self.collapsed_days.contains(&key);
                let accent = cx.theme().colors().accent;
                let drop_on_header = drop.clone();
                let header_id: SharedString = match &drop {
                    Some(DropTarget::Section { list, section: Some(id) }) => {
                        format!("day-sec-{list:?}-{id}").into()
                    }
                    Some(DropTarget::Section { list, section: None }) => {
                        format!("day-unsec-{list:?}-{ix}").into()
                    }
                    _ => format!("day-{:?}-{ix}-{label}", ctx.owner).into(),
                };
                h_flex()
                    .id(header_id)
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when_some(drop_on_header, |el, target| {
                        el.drag_over::<DraggedTask>(move |style, _, _, _| style.bg(accent.opacity(0.10)))
                            .on_drop(cx.listener(move |this, dragged: &DraggedTask, _, cx| {
                                cx.stop_propagation();
                                this.panel_dnd.task_drop = None;
                                this.panel_dnd.task_drag_origin = None;
                                this.drop_on_column(dragged.id, target.clone(), cx);
                            }))
                    })
                    .child(
                        div()
                            .w(px(GUTTER))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(chevron(collapsed)),
                    )
                    .child(div().flex_1().min_w_0().child(self.render_group_header(ix, label, count, drop.as_ref(), 36., cx)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.section_rename.is_none() {
                            this.toggle_group(key.clone(), cx);
                        }
                    }))
                    .into_any_element()
            }
            Some(ListEntry::Row(Row::Task { task, depth, has_children, collapsed })) => {
                let tag_colors = Rc::clone(&self.tag_colors);
                self.render_task(&task, depth, ctx.indent_px(), has_children, collapsed, &tag_colors, Self::today(), strings, cx)
            }
            None => empty(),
        }
    }

    pub(super) fn render_inline_subproject(
        &self,
        list: List,
        depth: usize,
        progress: fern_core::things::ProjectProgress,
        task_count: usize,
        strings: &'static Strings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let sub_id = list.id;
        let key = task_rows::CollapseKey::Subproject(sub_id);
        let collapsed = self.collapsed_days.contains(&key);
        let selected = self.active_inline_project == Some(sub_id);
        let read_only = self.is_list_archived(sub_id);
        let accent = theme.colors().accent;
        let ring_color = lists_panel::parse_color(list.color.as_deref()).unwrap_or(accent);
        let group = SharedString::from(format!("inline-subproject-{sub_id}"));
        let parent_hint = (depth > 1).then(|| {
            list.parent_id
                .and_then(|pid| self.lists.iter().find(|l| l.id == pid))
                .map(|p| p.name.clone())
        }).flatten();
        let notes_preview = (!collapsed && !list.notes.trim().is_empty())
            .then(|| list.notes.trim().to_owned());

        v_flex()
            .id(SharedString::from(format!("subproject-row-{sub_id}")))
            .debug_selector(move || format!("subproject-row-{sub_id}"))
            .group(group.clone())
            .mt(px(12.))
            .pl(px(GUTTER - 2.))
            .pr(px(8.))
            .py(px(6.))
            .gap(px(2.))
            .rounded(px(6.))
            .border_l_2()
            .border_color(if selected { accent } else { gpui::transparent_black() })
            .when(selected, |el| el.bg(accent.opacity(0.10)))
            .when(!selected, |el| el.hover(|s| s.bg(theme.colors().ghost_element_hover)))
            .cursor_pointer()
            .when(!read_only, |el| {
                el.drag_over::<DraggedTask>(move |style, _, _, _| style.bg(accent.opacity(0.14)))
                    .on_drop(cx.listener(move |this, dragged: &DraggedTask, _, cx| {
                        cx.stop_propagation();
                        this.panel_dnd.task_drop = None;
                        this.panel_dnd.task_drag_origin = None;
                        this.drop_on_column(dragged.id, DropTarget::List(Some(sub_id)), cx);
                    }))
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if cx.has_active_drag() {
                    return;
                }
                window.focus(&this.list_focus, cx);
                if event.click_count() >= 2 {
                    this.set_view(View::List(sub_id), cx);
                } else if !read_only {
                    this.active_inline_project = if this.active_inline_project == Some(sub_id) {
                        None
                    } else {
                        Some(sub_id)
                    };
                    this.sync_input_placeholder(cx);
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.overlays.list_menu = Some((ListMenuTarget::List(sub_id), event.position));
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        ui::ProjectRing::new(ring_color)
                            .progress(progress.completed, progress.total)
                            .icon(list.icon.clone())
                            .completed(list.completed_at.is_some())
                            .size(px(17.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme.colors().text)
                                            .child(list.name),
                                    )
                                    .when_some(parent_hint, |el, hint| {
                                        el.child(
                                            Label::new(format!("· {hint}"))
                                                .size(LabelSize::XSmall)
                                                .color(Color::Muted)
                                                .truncate(),
                                        )
                                    }),
                            ),
                    )
                    .when(collapsed && task_count > 0, |el| {
                        el.child(
                            ui::motion::Counter::new("subproject-count", task_count)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("subproject-more-{sub_id}")))
                            .opacity(if crate::touch::active() { 1. } else { 0. })
                            .group_hover(group, |s| s.opacity(1.))
                            .child(
                                IconButton::new(SharedString::from(format!("subproject-more-btn-{sub_id}")), IconName::Ellipsis)
                                    .size(px(22.))
                                    .icon_size(IconSize::XSmall)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text(strings.more)),
                            )
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.overlays.list_menu = Some((ListMenuTarget::List(sub_id), event.position));
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("subproject-toggle-{sub_id}")))
                            .debug_selector(move || format!("subproject-toggle-{sub_id}"))
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .hover(|s| s.bg(theme.colors().element_hover))
                            .child(chevron(collapsed).color(Color::Muted))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_group(key.clone(), cx);
                            })),
                    ),
            )
            .when_some(notes_preview, |el, notes| {
                el.child(
                    div()
                        .pl(px(25.))
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.colors().text_muted)
                        .child(notes),
                )
            })
            .into_any_element()
    }

    pub(super) fn invalidate_rows(&mut self) {
        self.rows_version = self.rows_version.wrapping_add(1);
        self.cached_rows.borrow_mut().take();
        self.kanban.cache.borrow_mut().take();
        self.timeline.cache.borrow_mut().take();
        self.synced_list_key = None;
    }

    pub(super) fn ensure_lists_index(&mut self) {
        if self.show_lists && (self.panel_dnd.lists_index_dirty || self.panel_dnd.panel_drag.is_some()) {
            self.panel_dnd.lists_index =
                lists_panel::ListsPanelIndex::build(&self.lists, &self.folders, &self.tags);
            self.panel_dnd.lists_index_dirty = false;
        }
    }

    pub(super) fn rows_cache_key(&self, strings: &Strings, cx: &App) -> RowsCacheKey {
        RowsCacheKey {
            version: self.rows_version,
            today: Self::today(),
            strings_ptr: strings as *const Strings as usize,
            sort: self.sort_by,
            group: self.group_by,
            show_completed: self.show_completed,
            show_subprojects_in_list: self.preferences.show_subprojects_in_list,
            descending: self.sort_descending,
            closed_range: self.closed_range,
            closed_lists: self.closed_lists.clone(),
            collapsed_tasks_len: self.collapsed_tasks.len(),
            collapsed_sections_len: self.collapsed_sections.len(),
            collapsed_days_len: self.collapsed_days.len(),
            completing_len: self.completing.len(),
            overdue_last: self.preferences.task_defaults.overdue_last,
            horizons_enabled: crate::calendar::horizons_enabled(cx),
            week_start: crate::calendar::week_start(cx),
        }
    }

    pub(super) fn rows_rc(&self, strings: &Strings, cx: &App) -> Rc<Vec<Row>> {
        let key = self.rows_cache_key(strings, cx);
        if let Some((cached_key, rows)) = self.cached_rows.borrow().as_ref()
            && *cached_key == key
        {
            return Rc::clone(rows);
        }
        let built = Rc::new(task_rows::fold_groups(
            self.rows_with(strings, &self.collapsed_tasks, &self.collapsed_sections, cx),
            &self.collapsed_days,
        ));
        *self.cached_rows.borrow_mut() = Some((key, Rc::clone(&built)));
        built
    }

    pub(super) fn rows(&self, strings: &Strings, cx: &App) -> Vec<Row> {
        (*self.rows_rc(strings, cx)).clone()
    }

    pub(super) fn tasks_for_rows(&self) -> Vec<Task> {
        let mut tasks = self.tasks.clone();
        let mut pending: Vec<_> = self.completing.values().collect();
        pending.sort_by_key(|pending| pending.index);
        for pending in pending {
            if let crate::undo::UndoAction::ReopenRepeat { copy, .. } = &pending.undo {
                tasks.retain(|task| task.id != *copy);
            }
            if let Some(task) = tasks.iter_mut().find(|task| task.id == pending.before.id) {
                *task = pending.before.clone();
            } else {
                tasks.insert(pending.index.min(tasks.len()), pending.before.clone());
            }
        }
        tasks
    }

    /// Rows with the given collapsed tasks and groups; the kanban board shows everything.
    pub(super) fn rows_with(
        &self,
        strings: &Strings,
        collapsed_tasks: &HashSet<Id>,
        collapsed_sections: &HashSet<Section>,
        cx: &App,
    ) -> Vec<Row> {
        let tasks = self.tasks_for_rows();
        let closed = |closed_at: fn(&Task) -> Option<i64>| {
            let today = Self::today();
            let tasks: Vec<Task> = tasks
                .iter()
                .filter(|t| {
                    let day = closed_at(t).and_then(task_rows::local_day).unwrap_or(today);
                    self.closed_range.contains(day, today, crate::calendar::week_start(cx))
                        && self.closed_lists.as_ref().is_none_or(|lists| lists.contains(&t.list_id))
                })
                .cloned()
                .collect();
            task_rows::rows_by_day(&tasks, closed_at, today, strings)
        };
        match self.view {
            View::Completed => closed(|t| t.completed_at),
            View::WontDo => closed(|t| t.wont_do_at),
            View::Trash | View::Search(_) => task_rows::build_rows(
                &tasks,
                collapsed_tasks,
                collapsed_sections,
                self.view != View::Trash,
            ),
            _ => {
                let (sort, group) = self.sort_settings();
                let mut tasks = tasks;
                if !self.view_flag("show_completed", true) {
                    tasks.retain(|t| !t.is_completed());
                }
                task_rows::order_tasks(&mut tasks, sort, self.view_flag("descending", false));
                task_rows::pinned_first(&mut tasks);
                match group {
                    // As the original's Next 7 Days: a group for each day.
                    GroupBy::Custom if self.view == View::Next7Days => {
                        task_rows::next_days_rows(&tasks, Self::today(), strings, cx)
                    }
                    GroupBy::Custom if matches!(self.view, View::List(_)) => {
                        let View::List(root_id) = self.view else {
                            unreachable!("matched View::List above")
                        };
                        task_rows::project_rows(
                            root_id,
                            &tasks,
                            &self.lists,
                            &self.all_sections,
                            &self.project_progress,
                            self.preferences.show_subprojects_in_list,
                            collapsed_tasks,
                            collapsed_sections,
                            &HashSet::new(),
                            strings,
                        )
                    }
                    GroupBy::Custom if !self.sections.is_empty() => {
                        task_rows::section_rows_in(
                            self.section_owner().flatten(),
                            &tasks,
                            &self.sections,
                            collapsed_tasks,
                            strings,
                        )
                    }
                    GroupBy::Custom => {
                        task_rows::build_rows(&tasks, collapsed_tasks, collapsed_sections, true)
                    }
                    group => {
                        let tree = fern_core::ListTree::build(&self.lists);
                        let lists: Vec<(Id, String)> = self
                            .lists
                            .iter()
                            .map(|l| (l.id, tree.path_label(l.id, " / ")))
                            .collect();
                        task_rows::grouped_rows_in(&tasks, group, Self::today(), self.preferences.task_defaults.overdue_last, &lists, strings, cx)
                    }
                }
            }
        }
    }

    pub(super) fn clear_task_drag_state(&mut self) -> bool {
        self.panel_dnd.task_drop.take().is_some()
            | self.panel_dnd.task_drag_origin.take().is_some()
            | self.kanban.hover_col.take().is_some()
    }

    pub(super) fn cancel_task_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let had_state = self.clear_task_drag_state();
        if had_state || cx.has_active_drag() {
            cx.stop_active_drag(window);
            cx.notify();
            return true;
        }
        false
    }

    /// Keep hit testing on the original slots when making space for a drop.
    fn drag_gap(&self, ix: usize, cx: &App) -> f32 {
        if !cx.has_active_drag() { return 0.; }
        let Some(plan) = self.panel_dnd.task_drop.as_ref() else { return 0.; };
        let is_target = |index: usize| matches!(self.list_entries.get(index),
            Some(ListEntry::Row(Row::Task { task, .. })) if task.id == plan.target_id);
        if is_target(ix) {
            if plan.after { -3. } else { 3. }
        } else if plan.after && ix > 0 && is_target(ix - 1) {
            3.
        } else if !plan.after && is_target(ix + 1) {
            -3.
        } else { 0. }
    }

    pub(super) fn render_drop_indicator(
        plan: &task_rows::TaskDropPlan,
        gutter: f32,
        accent: Hsla,
        dot_bg: Hsla,
    ) -> AnyElement {
        let left = px(plan.target_level.min(task_rows::MAX_VISUAL_TASK_INDENT) as f32 * INDENT + gutter);
        let nested = plan.new_parent.is_some();
        div()
            .absolute()
            .left(left)
            .right_0()
            .when(!plan.after, |s| s.top(px(-4.)))
            .when(plan.after, |s| s.bottom(px(-4.)))
            .when(nested, |el| el.child(
                div().absolute().left(px(-12.)).top(px(-7.)).w(px(10.)).h(px(9.))
                    .border_l_2().border_b_2().rounded_bl(px(5.)).border_color(accent),
            ))
            .h(px(2.))
            .bg(accent)
            .child(
                div()
                    .absolute()
                    .left(px(-3.))
                    .top(px(-2.))
                    .size(px(6.))
                    .rounded_full()
                    .border_2()
                    .border_color(accent)
                    .bg(dot_bg),
            )
            .into_any_element()
    }

    /// Whether the active list view renders subtasks nested under their parents.
    pub(super) fn allows_tree_nesting(&self) -> bool {
        !matches!(self.view, View::Completed | View::WontDo | View::Trash | View::Next7Days)
            && self.sort_settings().1 == GroupBy::Custom
    }

    pub(super) fn move_task_drag(&mut self, event: &gpui::DragMoveEvent<DraggedTask>, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == View::Trash || self.is_current_view_archived_list() || self.kanban.enabled || self.timeline.enabled {
            return;
        }
        let pos = event.event.position;
        if !event.bounds.contains(&pos) {
            if self.panel_dnd.task_drop.take().is_some() {
                cx.notify();
            }
            return;
        }
        let dragged_id = event.drag(cx).id;
        let start_x = match self.panel_dnd.task_drag_origin {
            Some((id, x)) if id == dragged_id => x,
            _ => {
                self.panel_dnd.task_drag_origin = Some((dragged_id, pos.x));
                pos.x
            }
        };
        let allow_nesting = self.allows_tree_nesting();
        let bounds_map = self.list_entry_bounds.borrow();

        let mut hit: Option<(usize, gpui::Bounds<Pixels>)> = None;
        let mut bottommost_row_y: Option<Pixels> = None;
        for (&ix, &bounds) in bounds_map.iter() {
            if !matches!(self.list_entries.get(ix), Some(ListEntry::Row(_))) {
                continue;
            }
            bottommost_row_y = Some(bottommost_row_y.map_or(bounds.bottom(), |b| b.max(bounds.bottom())));
            if pos.y >= bounds.top() && pos.y <= bounds.bottom() {
                hit = Some((ix, bounds));
            }
        }
        drop(bounds_map);

        let plan = if let Some((ix, bounds)) = hit {
            match self.list_entries.get(ix) {
                Some(ListEntry::Row(Row::Task { task, .. })) => {
                    let mid_y = bounds.top() + bounds.size.height / 2.;
                    let after = pos.y >= mid_y;
                    let dx = f32::from(pos.x - start_x);
                    let row_indent = self.list_entry_ctx.get(ix).map_or(0.0, |c| c.indent_px());
                    // Subtract `render_entry`'s horizontal inset and any subproject indent so `rel_x = 0` is the task row's left edge.
                    let rel_x = f32::from(pos.x - bounds.left()) - LIST_COLUMN_INSET - row_indent;
                    task_rows::plan_task_drop(
                        &self.list_rows,
                        dragged_id,
                        task.id,
                        after,
                        dx,
                        rel_x,
                        INDENT,
                        GUTTER,
                        allow_nesting,
                    )
                }
                _ => None,
            }
        } else if bottommost_row_y.is_some_and(|bottom| pos.y > bottom) {
            task_rows::plan_task_drop_at_end(&self.list_rows, dragged_id)
        } else {
            None
        };

        if self.panel_dnd.task_drop != plan {
            self.panel_dnd.task_drop = plan;
            cx.notify();
        }
    }

    pub(super) fn drop_task_in_list(&mut self, dragged: &DraggedTask, _: &mut Window, cx: &mut Context<Self>) {
        let plan = self.panel_dnd.task_drop.take();
        self.panel_dnd.task_drag_origin = None;
        if let Some(plan) = plan {
            cx.stop_propagation();
            self.apply_task_drop(dragged.id, plan, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn apply_task_drop(&mut self, dragged: Id, plan: task_rows::TaskDropPlan, cx: &mut Context<Self>) {
        let completing = plan.group_drop == Some(DropTarget::Complete);
        self.with_completion_approval(&[dragged], completing, cx, move |this, cx| {
            this.finish_task_drop(dragged, plan, cx);
        });
    }

    fn finish_task_drop(&mut self, dragged: Id, plan: task_rows::TaskDropPlan, cx: &mut Context<Self>) {
        if self.is_current_view_archived_list() || self.is_task_id_read_only(dragged) {
            return;
        }
        let result = (|| -> anyhow::Result<()> {
            let Some(dragged_task) = self.store.task(dragged)? else { return Ok(()) };
            let mut advanced_repeat = false;
            let group_sets_list = matches!(
                plan.group_drop,
                Some(DropTarget::Section { .. } | DropTarget::List(_))
            );
            let target_task = if plan.group_drop.is_none()
                || (matches!(self.view, View::List(_)) && !group_sets_list)
            {
                self.store.task(plan.target_id)?
            } else {
                None
            };
            let preserve_completed = plan.new_parent.is_some();
            if let Some(group_drop) = plan.group_drop {
                match group_drop {
                    DropTarget::Section { list, section } => {
                        if dragged_task.is_completed() && !preserve_completed {
                            self.store.set_completed(dragged, false)?;
                        }
                        if dragged_task.list_id != list {
                            self.store.set_list(dragged, list)?;
                        }
                        if dragged_task.section_id != section {
                            self.store.set_section(dragged, section)?;
                        }
                    }
                    DropTarget::Todo => {
                        if dragged_task.is_completed() && !preserve_completed {
                            self.store.set_completed(dragged, false)?;
                        }
                        if !preserve_completed && dragged_task.is_in_progress() {
                            self.store.set_in_progress(dragged, false)?;
                        }
                    }
                    DropTarget::InProgress => {
                        if dragged_task.is_completed() && !preserve_completed {
                            self.store.set_completed(dragged, false)?;
                        }
                        if !preserve_completed && !dragged_task.is_in_progress() {
                            self.store.set_in_progress(dragged, true)?;
                        }
                    }
                    DropTarget::Complete => {
                        advanced_repeat = self.complete_task_from_drop(&dragged_task, cx)?;
                    }
                    DropTarget::Kind(kind) => {
                        if dragged_task.is_completed() && !preserve_completed {
                            self.store.set_completed(dragged, false)?;
                        }
                        if dragged_task.kind != kind {
                            self.store.set_kind(dragged, kind)?;
                        }
                    }
                    other => {
                        if dragged_task.is_completed() && !preserve_completed {
                            self.store.set_completed(dragged, false)?;
                        }
                        self.apply_column_value(dragged, other)?;
                    }
                }
            } else if let Some(target_task) = &target_task
                && dragged_task.is_completed()
                && !preserve_completed
                && !target_task.is_completed()
            {
                self.store.set_completed(dragged, false)?;
            }
            if matches!(self.view, View::List(_))
                && !group_sets_list
                && let Some(target_task) = &target_task
                && dragged_task.list_id != target_task.list_id
            {
                self.store.set_list(dragged, target_task.list_id)?;
            }
            if !advanced_repeat {
                self.store.move_task_in_tree(dragged, plan.new_parent, plan.order_target)?;
            }
            Ok(())
        })();
        if self.check(result).is_some()
            && let Some(parent_id) = plan.expand_parent
        {
            self.collapsed_tasks.remove(&parent_id);
        }
        self.reload(cx);
    }

    pub(super) fn start_title_edit(&mut self, id: Id, click: Option<gpui::Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_title_edit(true, cx);
        let Some(task) = self.tasks.iter().find(|task| task.id == id && !self.is_task_read_only(task)) else { return };
        let title = task.title.clone();
        if !self.uses_board_layout() {
            self.select(id, cx);
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(Mode::SingleLine, "", cx).with_title_links();
            input.set_text(title, cx);
            if let Some(position) = click {
                input.place_cursor_at(position, cx);
            }
            input
        });
        cx.subscribe_in(&input, window, |this, _, _: &Submitted, window, cx| {
            this.finish_title_edit(true, cx);
            window.focus(&this.list_focus, cx);
        }).detach();
        cx.subscribe_in(&input, window, |this, _, _: &Cancelled, window, cx| {
            this.finish_title_edit(false, cx);
            window.focus(&this.list_focus, cx);
        }).detach();
        let focus = input.focus_handle(cx);
        let blur = cx.on_blur(&focus, window, |this, _, cx| this.finish_title_edit(true, cx));
        if click.is_some() {
            input.update(cx, |input, cx| input.open_touch_keyboard(window, cx));
        }
        self.title_edit = Some((id, input, blur));
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn finish_title_edit(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some((id, input, _blur)) = self.title_edit.take() else { return };
        let title = input.read(cx).text().trim();
        if save && !title.is_empty() && self.tasks.iter().any(|task| task.id == id && task.title != title) {
            let result = self.store.set_title(id, title);
            if self.check(result).is_some() {
                self.reload(cx);
            }
        }
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_task(
        &self,
        task: &Task,
        depth: usize,
        project_indent: f32,
        has_children: bool,
        collapsed: bool,
        tag_colors: &HashMap<String, Hsla>,
        today: NaiveDate,
        strings: &Strings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let id = task.id;
        let title_input = self.title_edit.as_ref().filter(|(editing, _, _)| *editing == id).map(|(_, input, _)| input.clone());
        let done = task.is_completed() || self.completing.contains_key(&id);
        let completion = done.then(|| crate::completion_mark::settling(id, cx)).flatten().map(|start| {
            let time = cx.background_executor().now().saturating_duration_since(start).as_secs_f32();
            (ui::motion::ease((time - 0.06) / 0.12), ui::motion::ease((time - 0.12) / 0.14))
        });
        let details = self.show_details && !task.notes.trim().is_empty();
        let wont_do = task.is_wont_do();
        let read_only = self.is_task_read_only(task);
        let closed_view = matches!(self.view, View::Completed | View::WontDo);
        let selected = self.is_task_selected(id);
        let group = format!("task-{id}");

        let marker = if task.kind == Kind::Note {
            Icon::new(IconName::FileText).into_any_element()
        } else {
            Checkbox::new("marker")
                .toggle_state(done)
                .animate_completion(crate::completion_mark::started(id, cx))
                .in_progress(task.is_in_progress())
                .dismissed(wont_do)
                .lines(task.checklist.is_some())
                .tint(task_rows::priority_color(task.priority, &theme))
                .when(!read_only, |cb| {
                    cb.on_click(cx.listener(move |this, _, _, cx| {
                        if cx.has_active_drag() {
                            return;
                        }
                        cx.stop_propagation();
                        this.toggle(id, !done && !wont_do, cx);
                    }))
                })
                .into_any_element()
        };
        // A finger gets a wider target around the box, which does the same.
        let marker = if crate::touch::active() && task.kind != Kind::Note && !read_only {
            div()
                .id("marker-target")
                .p(px(8.))
                .m(px(-8.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if cx.has_active_drag() {
                        return;
                    }
                    cx.stop_propagation();
                    this.toggle(id, !done && !wont_do, cx);
                }))
                .child(marker)
                .into_any_element()
        } else {
            marker
        };

        let deadline_badge = task_rows::deadline_badge_with(
            task,
            today,
            self.preferences.countdown_dates,
            closed_view || done || wont_do,
            strings,
        );
        let merge_same_day = task.due_date.is_some()
            && task.due_date == task.deadline
            && task.end_date.is_none_or(|e| Some(e) == task.due_date)
            && task.due_time.is_none()
            && !closed_view;
        let due = (!merge_same_day)
            .then(|| {
                if matches!(self.view, View::Completed | View::WontDo) {
                    task.due_date.map(|date| {
                        let label = match task.end_date.filter(|&e| e > date) {
                            Some(end) => crate::due_picker::range_label(date, task.due_time, end, task.end_time, strings, cx),
                            None => task_rows::closed_due_label(date, today, strings),
                        };
                        (label, false)
                    })
                } else {
                    task_rows::task_row_due_label(task, today, strings, self.preferences.countdown_dates, cx)
                }
            })
            .flatten();
        let due_tone = task_rows::overdue_due_tone(task, today);
        let badge_group = if closed_view
            || done
            || wont_do
            || matches!(self.view, View::Trash | View::Search(_))
        {
            GroupBy::None
        } else if self.view == View::Next7Days && self.group_by == GroupBy::Custom {
            GroupBy::Date
        } else {
            self.group_by
        };
        let horizon_badge = task_rows::horizon_badge_for_group(task, badge_group, today, strings, cx);

        let draggable = self.view != View::Trash && !read_only && title_input.is_none();
        let dragged = DraggedTask { id, title: task.title.clone().into() };
        let accent = theme.colors().accent;
        let dragging_active = cx.has_active_drag();
        let is_being_dragged = dragging_active && self.panel_dnd.task_drag_origin.is_some_and(|(d, _)| d == id);
        let drop_indicator = dragging_active
            .then(|| self.panel_dnd.task_drop.as_ref().filter(|plan| plan.target_id == id).cloned())
            .flatten();

        // The separator starts at the checkbox; the gutter to its left holds the chevron.
        div()
            .id(ElementId::Uuid(id))
            .debug_selector(move || format!("task-row-{id}"))
            .group(group.clone())
            .relative()
            .when(draggable, |el| {
                let view = cx.entity().downgrade();
                el.on_drag(dragged, move |dragged, cursor_offset, window, cx| {
                    let dragged_id = dragged.id;
                    let fallback_x = window.mouse_position().x;
                    view.update(cx, |this, cx| {
                        let start_x = this
                            .list_entries
                            .iter()
                            .position(|e| matches!(e, ListEntry::Row(Row::Task { task, .. }) if task.id == dragged_id))
                            .and_then(|ix| this.list_entry_bounds.borrow().get(&ix).copied())
                            .map_or(fallback_x, |area| area.left() + px(LIST_COLUMN_INSET + project_indent) + cursor_offset.x);
                        this.panel_dnd.task_drag_origin = Some((dragged_id, start_x));
                        this.panel_dnd.task_drop = None;
                        cx.notify();
                    })
                    .ok();
                    cx.new(|_| dragged.preview(cursor_offset))
                })
            })
            .when_some(completion, |el, (_, mute)| el.opacity(1. - 0.50 * mute))
            .when(is_being_dragged, |el| el.opacity(0.38).border_1().border_color(accent))
            .when(drop_indicator.as_ref().is_some_and(|p| p.new_parent == Some(id)), |el| el.bg(accent.opacity(0.12)))
            .when_some(drop_indicator, |el, plan| {
                el.child(Self::render_drop_indicator(&plan, GUTTER, accent, theme.colors().background))
            })
            .h(px(if details { ROW_HEIGHT + 14. } else { ROW_HEIGHT }))
            .flex()
            .pl(px(depth.min(task_rows::MAX_VISUAL_TASK_INDENT) as f32 * INDENT))
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |el| el.bg(theme.colors().ghost_element_selected))
            .when(!selected, |el| el.child(ui::motion::Hover(theme.colors().ghost_element_hover)))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if cx.has_active_drag()
                    || this.title_edit.as_ref().is_some_and(|(editing, _, _)| *editing == id)
                {
                    return;
                }
                this.handle_row_click(id, event.modifiers(), window, cx);
            }))
            // The original's right-click menu, at the pointer; the task is selected too.
            // Archived-list tasks have no context menu; Trash has Restore / Delete Forever.
            .when(!read_only || task.is_deleted(), |el| {
                el.on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.open_context_menu(id, event.position, true, window, cx);
                }))
            })
            .child(
                div()
                    .id("toggle-children")
                    .w(px(GUTTER))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(has_children, |el| {
                        el.child(chevron(collapsed)).on_click(cx.listener(move |this, _, _, cx| {
                            if cx.has_active_drag() {
                                return;
                            }
                            cx.stop_propagation();
                            this.toggle_task_collapsed(id, cx);
                        }))
                    }),
            )
            .child(
                h_flex()
                    .when(cfg!(test), |el| el.debug_selector(move || format!("task-row-content-{id}")))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(ROW_ICON_GAP))
                    // Reserve the menu button's width and gap even when it is hidden.
                    .pr(px(36.))
                    .border_b_1()
                    .border_color(theme.colors().border_variant)
                    .child(
                        div()
                            .flex_none()
                            .when(cfg!(test), |el| el.debug_selector(move || format!("task-marker-{id}")))
                            .child(marker),
                    )
                    .when(depth > task_rows::MAX_VISUAL_TASK_INDENT, |el| {
                        el.child(
                            Label::new(format!("·{depth}"))
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                    })
                    .when(task.pinned_at.is_some() && !closed_view, |el| {
                        el.child(ui::motion::Pin { size: IconSize::XSmall, color: Color::Accent })
                    })
                    .child(
                        v_flex()
                            .id("task-title-field")
                            .flex_1()
                            .min_w(px(108.))
                            .h_full()
                            .justify_center()
                            .debug_selector(|| format!("task-title-field-{id}"))
                            .when(!read_only && title_input.is_none(), |el| {
                                el.cursor(gpui::CursorStyle::IBeam).on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        if cx.has_active_drag() {
                                            return;
                                        }
                                        cx.stop_propagation();
                                        if event.modifiers().shift || event.modifiers().secondary() {
                                            this.handle_row_click(id, event.modifiers(), window, cx);
                                            return;
                                        }
                                        this.start_title_edit(id, Some(event.position()), window, cx);
                                    },
                                ))
                            })
                            .child(if let Some(input) = title_input {
                                input.into_any_element()
                            } else {
                                div()
                                    .id("task-title")
                                    .max_w_full()
                                    .min_w_0()
                                    .self_start()
                                    .relative()
                                    .when(done || wont_do, |el| el.text_color(theme.colors().text_muted))
                                    .child(if !fern_core::title_links::links(&task.title).is_empty() {
                                        let view = cx.entity().downgrade();
                                        desktop_common::title_links::render(
                                            format!("list-title-links-{id}").into(),
                                            &task.title,
                                            read_only,
                                            false,
                                            Rc::new(move |original, updated, cx| {
                                                view.update(cx, |this, cx| {
                                                    if this.tasks.iter().any(|task| task.id == id
                                                        && task.title == original && !this.is_task_read_only(task)) {
                                                        let result = this.store.set_title(id, &updated);
                                                        if this.check(result).is_some() {
                                                            this.reload(cx);
                                                        }
                                                    }
                                                }).ok();
                                            }),
                                        ).into_any_element()
                                    } else {
                                        Label::new(if task.title.is_empty() {
                                        SharedString::new_static(strings.untitled)
                                    } else {
                                        task.title.clone().into()
                                    })
                                    .color(if let Some((_, mute)) = completion {
                                        Color::from(ui::motion::tint(theme.colors().text, theme.colors().text_muted, mute))
                                    } else if done || wont_do || task.title.is_empty() { Color::Muted } else { Color::Default })
                                    .truncate().into_any_element()
                                    })
                                    .when_some(completion, |el, (line, _)| el.child(ui::motion::strike(line, theme.colors().text_muted)))
                                    .debug_selector(|| format!("task-title-{id}"))
                                    .into_any_element()
                            })
                            // "Show Details": the first line of the notes under the title.
                            .when_some(details.then(|| task.notes.lines().find(|l| !l.trim().is_empty())).flatten(), |el, line| {
                                el.child(Label::new(line.trim().to_owned()).size(LabelSize::XSmall).color(Color::Muted).truncate())
                            }),
                    )
                    // A closed task's tags are muted with it, as the original's.
                    .when(!task.tags.is_empty(), |el| {
                        el.child(
                            h_flex()
                                .min_w_0()
                                .flex_shrink(1.)
                                .max_w(px(160.))
                                .overflow_hidden()
                                .gap_1()
                                .children(task.tags.iter().map(|tag| {
                                    let color = tag_colors.get(tag).copied().unwrap_or(theme.colors().text_muted);
                                    div()
                                        .flex_none()
                                        .when(closed_view, |el| el.opacity(0.45))
                                        .child(Chip::new(tag.clone(), color))
                                })),
                        )
                    })
                    // As the original's, a view across lists names each task's list after its tags.
                    .when(self.view.shows_list_names(), |el| {
                        let list = task
                            .list_id
                            .and_then(|id| self.lists.iter().find(|l| l.id == id))
                            .map_or(SharedString::new_static(strings.inbox), |l| l.name.clone().into());
                        el.child(
                            div()
                                .min_w_0()
                                .flex_shrink(1.)
                                .max_w(px(120.))
                                .child(Label::new(list).size(LabelSize::Small).color(Color::Muted).truncate()),
                        )
                    })
                    .when_some(task.location.as_deref().filter(|s| !s.trim().is_empty()), |el, loc| {
                        el.child(
                            h_flex()
                                .flex_none()
                                .max_w(px(120.))
                                .gap_1()
                                .child(Icon::new(IconName::MapPin).size(IconSize::XSmall).color(Color::Muted))
                                .child(Label::new(loc.trim().to_owned()).size(LabelSize::XSmall).color(Color::Muted).truncate()),
                        )
                    })
                    .when_some(task.checklist, |el, (done_items, total)| {
                        el.child(
                            h_flex()
                                .flex_none()
                                .gap_1()
                                .child(Icon::new(IconName::ListChecks).size(IconSize::XSmall))
                                .child(
                                    Label::new(format!("{done_items}/{total}"))
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .when_some(due, |el, (label, overdue)| {
                        el.when(!task.reminders.is_empty() && !closed_view, |el| {
                            el.child(
                                Icon::new(IconName::AlarmClock)
                                    .size(IconSize::XSmall)
                                    .color(if task.constant_reminder { Color::Accent } else { Color::Muted }),
                            )
                        })
                        .when(task.repeat.is_some(), |el| {
                            el.child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Accent))
                        })
                        .when(!closed_view, |el| {
                            el.when_some(
                                crate::due_picker::short_timezone_label(task.timezone.as_deref(), task.is_floating, strings),
                                |el, tz| {
                                    el.child(
                                        div()
                                            .min_w_0()
                                            .flex_shrink(1.)
                                            .max_w(px(104.))
                                            .child(Label::new(tz).size(LabelSize::XSmall).color(Color::Muted).truncate()),
                                    )
                                },
                            )
                        })
                        .child({
                            let due_label = Label::new(label)
                                .size(LabelSize::Small)
                                .color(if closed_view {
                                    Color::Muted
                                } else if overdue && !done {
                                    match due_tone {
                                        task_rows::DeadlineTone::Warning => Color::Warning,
                                        _ => Color::Error,
                                    }
                                } else {
                                    Color::Accent
                                })
                                .truncate();
                            if closed_view {
                                div().min_w_0().flex_shrink(1.).max_w(px(170.)).child(due_label).into_any_element()
                            } else {
                                let due_tip = match (self.preferences.countdown_dates, task.due_date) {
                                    (true, Some(d)) => format!("{} · {}", crate::calendar::format_date(d, strings, cx), strings.show_countdown_mode),
                                    _ => strings.show_countdown_mode.to_owned(),
                                };
                                div()
                                    .id(SharedString::from(format!("due-toggle-{id}")))
                                    .min_w_0()
                                    .flex_shrink(1.)
                                    .max_w(px(170.))
                                    .px_1()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.colors().element_hover))
                                    .tooltip(Tooltip::text(due_tip))
                                    .child(due_label)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.save_preferences(|p| p.countdown_dates = !p.countdown_dates, cx);
                                    }))
                                    .into_any_element()
                            }
                        })
                    })
                    .when_some(horizon_badge, |el, (badge, past)| {
                        let (fg, bg, border) =
                            task_rows::horizon_badge_style(past, done || wont_do || closed_view, &theme);
                        el.when(task.repeat.is_some(), |el| {
                            el.child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Muted))
                        })
                        .child(
                            div()
                                .flex_none()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(bg)
                                .border_1()
                                .border_color(border)
                                .child(Label::new(badge).size(LabelSize::XSmall).color(Color::Custom(fg))),
                        )
                    })
                    .when_some(deadline_badge, |el, (label, tone, warning)| {
                        let color = match tone {
                            task_rows::DeadlineTone::Error => Color::Error,
                            task_rows::DeadlineTone::Warning => Color::Warning,
                            task_rows::DeadlineTone::Muted => Color::Muted,
                        };
                        let dl_tip = match (warning, task.deadline) {
                            (Some(warn), Some(dl)) => {
                                format!("{}: {} · {warn}", strings.deadline, crate::calendar::format_date(dl, strings, cx))
                            }
                            (Some(warn), None) => warn.to_owned(),
                            (None, Some(dl)) => {
                                format!("{}: {}", strings.deadline, crate::calendar::format_date(dl, strings, cx))
                            }
                            (None, None) => strings.deadline.to_owned(),
                        };
                        el.when(merge_same_day && !task.reminders.is_empty() && !closed_view, |el| {
                            el.child(
                                Icon::new(IconName::AlarmClock)
                                    .size(IconSize::XSmall)
                                    .color(if task.constant_reminder { Color::Accent } else { Color::Muted }),
                            )
                        })
                        .when(merge_same_day && task.repeat.is_some(), |el| {
                            el.child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Accent))
                        })
                        .when(merge_same_day && !closed_view, |el| {
                            el.when_some(
                                crate::due_picker::short_timezone_label(task.timezone.as_deref(), task.is_floating, strings),
                                |el, tz| el.child(Label::new(tz).size(LabelSize::XSmall).color(Color::Muted)),
                            )
                        })
                        .child(
                            h_flex()
                                .id(SharedString::from(format!("deadline-badge-{id}")))
                                .flex_none()
                                .gap_0p5()
                                .px_1()
                                .rounded(px(4.))
                                .items_center()
                                .tooltip(Tooltip::text(dl_tip))
                                .when(!closed_view && !read_only, |el| {
                                    el.cursor_pointer()
                                        .hover(|s| s.bg(theme.colors().element_hover))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.start_detail(id, "deadline", window, cx);
                                        }))
                                })
                                .child(Icon::new(IconName::Target).size(IconSize::XSmall).color(color))
                                .child(Label::new(label).size(LabelSize::Small).color(color)),
                        )
                    })
                    // As the original's, a note with text shows a small page at the row's end.
                    .when(task.kind == fern_core::Kind::Note && !task.notes.trim().is_empty(), |el| {
                        el.child(Icon::new(IconName::FileText).size(IconSize::XSmall).color(Color::Muted))
                    })
                    // And a task with subtasks a small tree + progress count, open or folded.
                    .when(has_children, |el| {
                        let (done_subs, total_subs) = self.subtask_progress.get(&id).copied().unwrap_or((0, 0));
                        el.child(
                            h_flex()
                                .gap_0p5()
                                .child(Icon::new(IconName::ListTree).size(IconSize::XSmall).color(Color::Muted))
                                .when(total_subs > 0, |row| {
                                    row.child(
                                        ui::motion::Counter::new("subtask-progress", format!("{done_subs}/{total_subs}"))
                                            .size(LabelSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                }),
                        )
                    })
                    .when(self.view == View::Trash, |el| {
                        el.child(
                            h_flex()
                                .id(SharedString::from(format!("trash-actions-{id}")))
                                .flex_none()
                                .gap_1()
                                .opacity(if crate::touch::active() { 1. } else { 0. })
                                .group_hover(group.clone(), |s| s.opacity(1.))
                                .child(
                                    IconButton::new(SharedString::from(format!("restore-button-{id}")), IconName::RotateCcw)
                                        .size(px(20.))
                                        .icon_size(IconSize::Small)
                                        .icon_color(Color::Muted)
                                        .hover_icon_color(Color::Icon)
                                        .tooltip(Tooltip::text(strings.restore))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.restore(id, cx);
                                        })),
                                )
                                .child(
                                    IconButton::new(SharedString::from(format!("purge-button-{id}")), IconName::Trash)
                                        .size(px(20.))
                                        .icon_size(IconSize::Small)
                                        .icon_color(Color::Muted)
                                        .hover_icon_color(theme.status().error)
                                        .tooltip(Tooltip::text(strings.delete_forever))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.request_purge_task(id, cx);
                                        })),
                                ),
                        )
                    }),
            )
            // Keep the menu button inside the row, including in Trash and while editing,
            // but omit it for read-only archived-list tasks (matching the original).
            .when(!read_only || task.is_deleted(), |el| {
                let more_group = SharedString::from(format!("row-more-{id}"));
                el.child(
                    div()
                        .id("row-more")
                        .group(more_group.clone())
                        .absolute()
                        .right(px(6.))
                        .top_0()
                        .w(px(20.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(0.)
                        .group_hover(group.clone(), |s| s.opacity(1.))
                        .child(
                            Icon::new(IconName::Ellipsis)
                                .size(IconSize::XSmall)
                                .color(Color::Muted)
                                .group_hover_color(more_group, Color::Icon),
                        )
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(id, event.position, true, window, cx);
                        })),
                )
            })
            // And the drag handle left of a hovered row, as the original's.
            .when(draggable, |el| {
                let drag_group = SharedString::from(format!("row-drag-{id}"));
                el.child(
                    div()
                        .group(drag_group.clone())
                        .absolute()
                        .left(px(-13.))
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .opacity(0.)
                        .group_hover(group, |s| s.opacity(1.))
                        .child(
                            Icon::new(IconName::Menu)
                                .size(IconSize::XSmall)
                                .color(Color::Muted)
                                .group_hover_color(drag_group, Color::Icon),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_list_pane(
        &self,
        board: Option<AnyElement>,
        kanban_view: bool,
        kanban_only: bool,
        closed_header: bool,
        add_focused: bool,
        input_focus: FocusHandle,
        rows_empty: bool,
        strings: &'static Strings,
        theme: &theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let focused = ui::motion::value("quick-add-focused", f32::from(add_focused), ui::motion::FAST, window, cx);
        let detailed = ui::motion::value("quick-add-style", f32::from(self.preferences.detailed_input), ui::motion::NORMAL, window, cx);
        v_flex()
            .when(cfg!(test), |el| el.debug_selector(|| "todo-list-pane".to_owned()))
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .mt(crate::title_bar::header_inset(window, cx))
                    .min_h(px(60.))
                    // The title sits 4 px above the row's middle, as the original's.
                    .py(px(6.))
                    .flex_none()
                    .gap_2()
                    .px(px(HEADER_INSET))
                    .child(
                        div()
                            .flex_none()
                            .when(cfg!(test), |el| el.debug_selector(|| "todo-header-toggle-sidebar".to_owned()))
                            .child(
                                IconButton::new("toggle-sidebar", IconName::PanelLeft)
                                    .tooltip(Tooltip::text(strings.toggle_sidebar))
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_lists(cx))),
                            ),
                    )
                    .child(if matches!(self.view, View::Search(_)) {
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::NORMAL)
                                    .child(Icon::new(IconName::Search).size(IconSize::Large))
                                    .child(self.search_input.clone()),
                            )
                            .into_any_element()
                    } else if let View::List(list_id) = self.view {
                        let segments = project_breadcrumb_segments(&self.lists, list_id);
                        let list = self.lists.iter().find(|l| l.id == list_id);
                        let progress = self
                            .project_progress
                            .get(&list_id)
                            .copied()
                            .unwrap_or(fern_core::things::ProjectProgress {
                                list_id,
                                completed: 0,
                                total: 0,
                            });
                        let ring_color = list
                            .and_then(|l| lists_panel::parse_color(l.color.as_deref()))
                            .unwrap_or(theme.colors().accent);
                        let icon = list.and_then(|l| l.icon.clone());
                        let completed = list.is_some_and(|l| l.completed_at.is_some());
                        let deadline = list.and_then(|l| l.deadline);
                        let today = Self::today();
                        desktop_common::window_chrome::macos_window_drag_area(
                            v_flex()
                                .id("todo-header-drag")
                                .flex_1()
                                .min_w_0()
                                .justify_center()
                                .gap(px(2.))
                                .when(!segments.is_empty(), |el| {
                                    let count = segments.len();
                                    el.child(
                                        h_flex()
                                            .id("project-breadcrumbs")
                                            .debug_selector(|| "project-breadcrumbs".to_owned())
                                            .w_full()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .gap_1()
                                            .items_center()
                                            .children(segments.into_iter().enumerate().map(|(i, seg)| {
                                                let is_ellipsis = matches!(seg, BreadcrumbSegment::Ellipsis { .. });
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .when(is_ellipsis, |row| row.flex_none())
                                                    .when(!is_ellipsis, |row| row.min_w_0().flex_shrink(1.))
                                                    .child(match seg {
                                                        BreadcrumbSegment::Project(anc_id, anc_name) => div()
                                                            .id(SharedString::from(format!("breadcrumb-{anc_id}")))
                                                            .debug_selector(move || format!("breadcrumb-{anc_id}"))
                                                            .min_w_0()
                                                            .max_w(px(160.))
                                                            .overflow_hidden()
                                                            .cursor_pointer()
                                                            .rounded(px(4.))
                                                            .px(px(3.))
                                                            .hover(|s| s.bg(theme.colors().ghost_element_hover))
                                                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.set_view(View::List(anc_id), cx);
                                                            }))
                                                            .child(
                                                                Label::new(anc_name)
                                                                    .size(LabelSize::XSmall)
                                                                    .color(Color::Muted)
                                                                    .truncate(),
                                                            )
                                                            .into_any_element(),
                                                        BreadcrumbSegment::Ellipsis { full_path } => div()
                                                            .id("breadcrumb-ellipsis")
                                                            .debug_selector(|| "breadcrumb-ellipsis".to_owned())
                                                            .flex_none()
                                                            .rounded(px(4.))
                                                            .px(px(3.))
                                                            .tooltip(Tooltip::text(full_path))
                                                            .child(
                                                                Label::new("…")
                                                                    .size(LabelSize::XSmall)
                                                                    .color(Color::Muted),
                                                            )
                                                            .into_any_element(),
                                                    })
                                                    .when(i + 1 < count, |row| {
                                                        row.child(
                                                            div().flex_none().child(
                                                                Label::new("/")
                                                                    .size(LabelSize::XSmall)
                                                                    .color(Color::Placeholder),
                                                            ),
                                                        )
                                                    })
                                            })),
                                    )
                                })
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            ui::ProjectRing::new(ring_color)
                                                .progress(progress.completed, progress.total)
                                                .icon(icon)
                                                .completed(completed)
                                                .size(px(20.)),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(20.))
                                                .font_weight(FontWeight::BOLD)
                                                .child(self.view_title(strings, cx)),
                                        )
                                        .when_some(deadline, |row, dl| {
                                            let (dl_label, overdue) = task_rows::due_label(dl, None, today, strings, cx);
                                            let tone = if overdue && !completed {
                                                Color::Error
                                            } else {
                                                Color::Muted
                                            };
                                            row.child(
                                                h_flex()
                                                    .flex_none()
                                                    .gap_1()
                                                    .px_1p5()
                                                    .py(px(1.))
                                                    .rounded(px(4.))
                                                    .bg(theme.colors().surface_background)
                                                    .child(Icon::new(IconName::Target).size(IconSize::XSmall).color(tone))
                                                    .child(Label::new(dl_label).size(LabelSize::XSmall).color(tone)),
                                            )
                                        }),
                                ),
                        )
                        .into_any_element()
                    } else {
                        desktop_common::window_chrome::macos_window_drag_area(
                            div()
                                .id("todo-header-drag")
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .items_center()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .truncate()
                                        .child(self.view_title(strings, cx)),
                                ),
                        )
                        .into_any_element()
                    })
                    .when(self.view == View::Trash, |el| {
                        el.child(
                            div().debug_selector(|| "empty-trash-button".to_owned()).child(
                                IconButton::new("empty-trash-button", IconName::BrushCleaning)
                                    .tooltip(Tooltip::text(strings.empty_trash))
                                    .on_click(cx.listener(|this, _, _, cx| this.request_empty_trash(cx))),
                            ),
                        )
                    })
                    // The original's light bulb in Today: Suggested Tasks.
                    .when(self.view == View::Today, |el| {
                        el.child(
                            IconButton::new("suggestions", IconName::Lightbulb)
                                .toggle_state(self.suggestions_open.is_some())
                                .tooltip(Tooltip::text(strings.suggested_tasks))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.suggestions_open.is_some() {
                                        this.suggestions_open = None;
                                    } else {
                                        this.refresh_suggestions();
                                        this.suggestions_open = Some(false);
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    // The Completed and Won't Do views have only Print, as the original's.
                    .when(closed_header, |el| el.child(IconButton::new("print-closed", IconName::Printer).tooltip(Tooltip::text(strings.print)).on_click(cx.listener(|this, _, _, cx| this.print_list(cx)))))
                    .when(kanban_only, |el| {
                        let workflow_on = self.kanban.workflow;
                        el.child(
                            h_flex()
                                .id("kanban-workflow-toggle")
                                .h(px(26.))
                                .px_2()
                                .gap_1()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .when(workflow_on, |el| el.bg(theme.colors().element_selected))
                                .hover(|s| s.bg(theme.colors().ghost_element_hover))
                                .child(
                                    Icon::new(IconName::Kanban)
                                        .size(IconSize::XSmall)
                                        .color(if workflow_on { Color::Accent } else { Color::Muted }),
                                )
                                .child(
                                    Label::new(strings.kanban_workflow)
                                        .size(LabelSize::Small)
                                        .color(if workflow_on { Color::Accent } else { Color::Muted }),
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_kanban_workflow(cx))),
                        )
                    })
                    .when(self.view != View::Trash && !closed_header, |el| {
                        el.child(
                            div()
                                .relative()
                                .debug_selector(|| "task-sort-menu-trigger".to_owned())
                                .child(
                                    IconButton::new("sort", IconName::ArrowDownUp)
                                        .when(self.overlays.sort_menu.is_none(), |b| {
                                            b.tip(strings.group_and_sort, ui::TipSide::Below)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| this.open_sort_menu(window, cx))),
                                )
                                .when_some(self.overlays.sort_menu, |el, expanded| {
                                    el.child(PopoverAttachment::new(Placement::BelowRight, self.render_sort_menu(expanded, strings, cx)))
                                }),
                        )
                    })
                    .when(self.view != View::Trash && !closed_header, |el| el.child(
                        div()
                            .relative()
                            .when(cfg!(test), |el| el.debug_selector(|| "todo-header-more".to_owned()))
                            .child(
                                IconButton::new("more", IconName::Ellipsis)
                                    .when(!self.overlays.header_menu_open, |b| {
                                        b.tip(strings.more, ui::TipSide::Below)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.overlays.header_menu_open = true;
                                        cx.notify();
                                    })),
                            )
                            .when(self.overlays.header_menu_open, |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::BelowRight,
                                    self.render_header_menu(strings, cx),
                                ))
                            }),
                    )),
            )
            .when(matches!(self.view, View::Completed | View::WontDo), |el| {
                el.child(self.render_closed_filters(strings, cx))
            })
            .when(!self.is_read_only_view() && !kanban_view && self.preferences.detailed_input, |el| el.child(self.render_detailed_add(strings, detailed, cx)))
            .when(!self.is_read_only_view() && !kanban_view && !self.preferences.detailed_input, |el| el.child(
                // Lined up with the task rows on both edges (`LIST_COLUMN_INSET`) and on the
                // leading icon / text axes (`GUTTER` = 1 px border + `GUTTER - 1` left padding).
                h_flex()
                    .when(cfg!(test), |el| el.debug_selector(|| "quick-add-box".to_owned()))
                    .mx(px(LIST_COLUMN_INSET))
                    .mb_2()
                    .h(px(38. + 30. * detailed))
                    .flex_none()
                    .gap(px(ROW_ICON_GAP))
                    .pl(px(GUTTER - 1.))
                    .pr_3()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.colors().accent.opacity(focused))
                    .bg(theme.colors().surface_background)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.focus(&input_focus, cx);
                    })
                    .child(
                        div()
                            .flex_none()
                            .when(cfg!(test), |el| el.debug_selector(|| "quick-add-plus".to_owned()))
                            .child(Icon::new(IconName::Plus).rotate(-0.16 * (1. - focused))),
                    )
                    .child(div().flex_1().min_w_0().debug_selector(|| "quick-add-input".to_owned()).child(self.quick_add.input.clone()))
                    .children(self.shown_add_due().map(|(date, time)| {
                        let (label, _) = task_rows::due_label(date, time, Self::today(), strings, cx);
                        // A picked duration shows its span, as the original's "Today, 22:00 - 23:00".
                        let label = match self.quick_add.draft.end.filter(|_| self.quick_add.due.is_none()) {
                            Some((end, end_time)) => crate::due_picker::range_label(date, time, end, end_time, strings, cx),
                            None => label,
                        };
                        let has_repeat = self.quick_add.repeat || self.quick_add.draft.repeat.is_some();
                        let badge = h_flex()
                            .flex_none()
                            .gap_1()
                            .child(Icon::new(IconName::CalendarDays).size(IconSize::Small).color(Color::Accent))
                            .when(has_repeat, |el| {
                                el.child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Accent))
                            })
                            .child(Label::new(label).size(LabelSize::Small).color(Color::Accent));
                        ui::motion::appear("inline-date", badge, -4., 0.)
                    }))
                    .when(self.shown_add_due().is_none(), |el| {
                        el.when_some(self.shown_add_horizon(cx), |el, h| {
                            el.child(
                                div()
                                    .flex_none()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(theme.colors().accent.opacity(0.12))
                                    .child(
                                        Label::new(crate::calendar::format_horizon_badge(h, strings))
                                            .size(LabelSize::XSmall)
                                            .color(Color::Accent),
                                    ),
                            )
                        })
                    })
                    .when(self.shown_add_due().is_none() && (self.quick_add.repeat || self.quick_add.draft.repeat.is_some()), |el| {
                        el.child(Icon::new(IconName::Repeat).size(IconSize::Small).color(Color::Accent))
                    })
                    .when_some(self.shown_add_deadline(), |el, dl| {
                        let today = Self::today();
                        let (label, overdue) = task_rows::due_label(dl, None, today, strings, cx);
                        let conflict = self.shown_add_due().is_some_and(|(d, _)| d > dl)
                            || self.shown_add_horizon(cx).is_some_and(|h| h.conflicts_with_deadline(dl));
                        let color = if overdue {
                            Color::Error
                        } else if conflict {
                            Color::Warning
                        } else {
                            Color::Muted
                        };
                        el.child(
                            h_flex()
                                .flex_none()
                                .gap_1()
                                .child(Icon::new(IconName::Target).size(IconSize::XSmall).color(color))
                                .child(Label::new(label).size(LabelSize::Small).color(color)),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                h_flex().child(self.add_date_button(Placement::BelowCenter, strings, cx)).child(
                                // The original's "▾": priority, list, template and note for the
                                // next task; its flag takes the chosen priority's color.
                                IconButton::new("add-options", IconName::ChevronDown)
                                    .size(px(24.))
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text(strings.more))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.quick_add.menu_open = !this.quick_add.menu_open;
                                        this.quick_add.side = None;
                                        cx.notify();
                                    })),
                            ))
                            .map(|el| self.add_field_popovers(el, strings, cx)),
                    ),
            ))
            .children(board)
            .when(!kanban_view, |el| el.child(
                self.bind_task_list_actions(
                    div().id("tasks").track_focus(&self.list_focus),
                    cx,
                )
                    .on_drag_move(cx.listener(Self::move_task_drag))
                    .on_drop(cx.listener(Self::drop_task_in_list))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child({
                        let bounds = self.list_entry_bounds.clone();
                        gpui::canvas(move |_, _, _| bounds.borrow_mut().clear(), |_, _, _, _| {})
                            .absolute()
                            .size_0()
                    })
                    .when(rows_empty, |el| {
                        el.child(
                            div()
                                .w_full()
                                .pt(px(80.))
                                .flex_none()
                                .child(self.render_empty_state(strings, theme, px(12.))),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .id(("list-viewport", self.list_motion.scope))
                            .child(
                                list(self.list_state.clone(), cx.processor(|this, ix, _, cx| this.render_entry(ix, cx)))
                                    .size_full()
                                    .pb_4(),
                            )
                            .children(self.departing_rows(cx))
                            .child(div().absolute().inset_0().on_scroll_wheel(cx.listener(Self::scroll_task_list)))
                            .child(VerticalScrollbar::for_list("task-list-scroll", self.list_state.clone())),
                    ),
            ))
            .when_some(self.error.clone().or_else(|| self.quick_add.attachment_error.clone()), |el, error| {
                el.child(
                    div()
                        .px(px(LIST_COLUMN_INSET))
                        .py_2()
                        .border_t_1()
                        .border_color(theme.colors().border)
                        .child(ui::motion::alert("task-error", Label::new(error).color(Color::Error))),
                )
            })
    }
}
