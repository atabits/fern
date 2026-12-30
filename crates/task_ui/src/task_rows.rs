//! Turns a task list into rows: groups, the subtask tree and due-date labels.
//! Kept free of GPUI so it can be unit-tested.

use std::collections::{HashMap, HashSet};

use fern_core::{Id, Kind, List, ListSection, ListTree, Priority, Task};
use fern_core::things::ProjectProgress;
use gpui::Hsla;
use theme::Theme;
use chrono::{Datelike, NaiveDate, NaiveTime};

use crate::i18n::Strings;

/// Maximum visual indent level for deeply nested subtasks so titles stay legible.
pub const MAX_VISUAL_TASK_INDENT: usize = 6;

/// Count each immediate step once. A nested step belongs to its own parent,
/// and hiding completed rows must not change the progress of a task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubtaskProgress {
    pub done: usize,
    pub total: usize,
}

impl SubtaskProgress {
    pub fn record(&mut self, child: &Task) {
        if !child.is_deleted() && !child.is_wont_do() {
            self.total += 1;
            self.done += usize::from(child.is_completed());
        }
    }
}

/// Collision-free key for folding list groups, project sections, and inline subprojects.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CollapseKey {
    Label(String),
    Section { list: Option<Id>, section: Option<Id> },
    Subproject(Id),
    /// Per-subproject group header (e.g. `Completed` or `Notes` inside a specific inline subproject).
    SubprojectGroup { list: Id, label: String },
}

/// Derives the stable [`CollapseKey`] for a `Row::Day` header (optionally scoped to an inline subproject).
pub fn day_collapse_key_in(owner: Option<Id>, label: &str, drop: Option<&DropTarget>) -> CollapseKey {
    match drop {
        Some(DropTarget::Section { list, section }) => CollapseKey::Section {
            list: *list,
            section: *section,
        },
        Some(DropTarget::List(Some(id))) => CollapseKey::Subproject(*id),
        _ => match owner {
            Some(list) => CollapseKey::SubprojectGroup { list, label: label.to_owned() },
            None => CollapseKey::Label(label.to_owned()),
        },
    }
}

/// Derives the stable [`CollapseKey`] for a `Row::Day` header.
pub fn day_collapse_key(label: &str, drop: Option<&DropTarget>) -> CollapseKey {
    day_collapse_key_in(None, label, drop)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Tasks,
    Notes,
    Completed,
}

impl Section {
    pub fn title(self, strings: &Strings) -> &'static str {
        match self {
            Section::Tasks => strings.group_tasks,
            Section::Notes => strings.group_notes,
            Section::Completed => strings.group_completed,
        }
    }

    fn of(task: &Task) -> Self {
        if task.is_completed() {
            Section::Completed
        } else {
            Self::for_kind(task)
        }
    }

    fn for_kind(task: &Task) -> Self {
        if task.kind == Kind::Note {
            Section::Notes
        } else {
            Section::Tasks
        }
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Section { section: Section, count: usize, collapsed: bool },
    /// Inline subproject header inside a parent project's list view (SingularityApp model).
    Subproject {
        list: List,
        /// Relative nesting depth beneath the opened root project (`1` = direct child).
        depth: usize,
        progress: ProjectProgress,
        task_count: usize,
        collapsed: bool,
    },
    /// A group header with a label: a day in the Completed and Won't Do views ("Sunday,
    /// September 27"), a date, tag or priority group, or a list section. `drop` says what moving
    /// a task into the group does, if anything.
    Day { label: String, count: usize, drop: Option<DropTarget> },
    Task { task: Task, depth: usize, has_children: bool, collapsed: bool },
}

/// Walks up `tasks[start_idx]`'s `parent_id` chain within `tasks` (cycle-safe) and returns
/// the index of its nearest open (`!is_completed()`) ancestor, if any.
fn nearest_open_ancestor(tasks: &[Task], by_id: &HashMap<Id, usize>, start_idx: usize) -> Option<usize> {
    let mut cur = tasks[start_idx].parent_id;
    let mut seen = HashSet::from([tasks[start_idx].id]);
    while let Some(pid) = cur {
        if !seen.insert(pid) {
            break;
        }
        let &parent_idx = by_id.get(&pid)?;
        let parent = &tasks[parent_idx];
        if !parent.is_completed() {
            return Some(parent_idx);
        }
        cur = parent.parent_id;
    }
    None
}

/// Splits `tasks` into `(open_tasks, open_notes, completed)` while keeping completed subtasks
/// nested under any open ancestor present in `tasks` (including mixed `open -> closed -> open`
/// synced subtrees). Completed tasks with no open ancestor go into `completed`.
fn partition_by_section(tasks: &[Task], in_place: bool) -> (Vec<Task>, Vec<Task>, Vec<Task>) {
    let by_id: HashMap<Id, usize> = tasks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let mut open_tasks = Vec::new();
    let mut open_notes = Vec::new();
    let mut done = Vec::new();
    for (idx, task) in tasks.iter().enumerate() {
        let section = if in_place {
            Section::for_kind(task)
        } else if !task.is_completed() {
            Section::of(task)
        } else if let Some(anc_idx) = nearest_open_ancestor(tasks, &by_id, idx) {
            Section::of(&tasks[anc_idx])
        } else {
            Section::Completed
        };
        match section {
            Section::Tasks => open_tasks.push(task.clone()),
            Section::Notes => open_notes.push(task.clone()),
            Section::Completed => done.push(task.clone()),
        }
    }
    (open_tasks, open_notes, done)
}

/// Rows for the list. Group headers appear only when `grouped` is set and more than one group is
/// non-empty; ungrouped lists (the trash) keep their order and only nest subtasks.
/// Completed subtasks stay nested under their open ancestor when that ancestor is in `tasks`;
/// open group counts reflect only open tasks so headers match sidebar badges.
pub fn build_rows(
    tasks: &[Task],
    collapsed_tasks: &HashSet<Id>,
    collapsed_sections: &HashSet<Section>,
    grouped: bool,
) -> Vec<Row> {
    build_rows_with_placement(tasks, collapsed_tasks, collapsed_sections, grouped, false)
}

fn build_rows_with_placement(
    tasks: &[Task],
    collapsed_tasks: &HashSet<Id>,
    collapsed_sections: &HashSet<Section>,
    grouped: bool,
    in_place: bool,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let push_tree_rows = |slice: &[Task], collapsed_tasks: &HashSet<Id>, rows: &mut Vec<Row>| {
        let tree = fern_core::TaskTree::build(slice);
        for (task, depth) in tree.flatten_with_depth(|id| !collapsed_tasks.contains(&id)) {
            rows.push(Row::Task {
                task: task.clone(),
                depth,
                has_children: tree.has_children(task.id),
                collapsed: collapsed_tasks.contains(&task.id),
            });
        }
    };
    if !grouped {
        push_tree_rows(tasks, collapsed_tasks, &mut rows);
        return rows;
    }

    let (open_tasks, open_notes, done) = partition_by_section(tasks, in_place);
    let groups: Vec<(Section, Vec<Task>)> = [
        (Section::Tasks, open_tasks),
        (Section::Notes, open_notes),
        (Section::Completed, done),
    ]
    .into_iter()
    .filter(|(_, tasks)| !tasks.is_empty())
    .collect();
    let with_headers = groups.len() > 1;

    for (section, group_tasks) in groups {
        let collapsed = with_headers && collapsed_sections.contains(&section);
        if with_headers {
            let count = if section == Section::Completed {
                group_tasks.len()
            } else {
                group_tasks.iter().filter(|t| !t.is_completed()).count()
            };
            rows.push(Row::Section { section, count, collapsed });
        }
        if collapsed {
            continue;
        }
        push_tree_rows(&group_tasks, collapsed_tasks, &mut rows);
    }
    rows
}

/// What dropping a task onto a group (a kanban column) changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DropTarget {
    /// A list section (and its owning list, `None` for Inbox), or unsectioned (`section: None`).
    Section { list: Option<Id>, section: Option<Id> },
    Kind(Kind),
    /// Moves a task back to open/to-do status (clears completed and in-progress).
    Todo,
    /// Marks a task explicitly In Progress.
    InProgress,
    Complete,
    /// A due date, or none.
    Due(Option<NaiveDate>),
    /// A hard deadline, or none.
    Deadline(Option<NaiveDate>),
    Priority(Priority),
    /// A tag in place of the first one, or no tags.
    Tag(Option<String>),
    /// A list, `None` being the Inbox.
    List(Option<fern_core::Id>),
}

/// The header sort menu's "Sort by".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    /// The manual order.
    #[default]
    Custom,
    Date,
    Deadline,
    Created,
    Modified,
    Title,
    Tag,
    Priority,
}

/// The header sort menu's "Group by".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupBy {
    /// Tasks / Notes / Completed.
    #[default]
    Custom,
    Date,
    Deadline,
    Created,
    Tag,
    Priority,
    None,
    /// By list, the Inbox first, as the original groups its smart lists.
    List,
}

impl SortBy {
    pub const ALL: [Self; 8] = [
        Self::Custom,
        Self::Date,
        Self::Deadline,
        Self::Created,
        Self::Modified,
        Self::Title,
        Self::Tag,
        Self::Priority,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Date => "date",
            Self::Deadline => "deadline",
            Self::Created => "created",
            Self::Modified => "modified",
            Self::Title => "title",
            Self::Tag => "tag",
            Self::Priority => "priority",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.key() == key).unwrap_or_default()
    }

    pub fn label(self, strings: &Strings) -> &'static str {
        match self {
            Self::Custom => strings.sort_options[0],
            Self::Date => strings.sort_options[1],
            Self::Deadline => strings.deadline,
            Self::Created => strings.sort_options[2],
            Self::Modified => strings.sort_options[3],
            Self::Title => strings.sort_options[4],
            Self::Tag => strings.sort_options[5],
            Self::Priority => strings.sort_options[6],
        }
    }
}

impl GroupBy {
    pub const ALL: [Self; 8] = [
        Self::Custom,
        Self::List,
        Self::Date,
        Self::Deadline,
        Self::Created,
        Self::Tag,
        Self::Priority,
        Self::None,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Date => "date",
            Self::Deadline => "deadline",
            Self::Created => "created",
            Self::Tag => "tag",
            Self::Priority => "priority",
            Self::None => "none",
            Self::List => "list",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.key() == key).unwrap_or_default()
    }

    pub fn label(self, strings: &Strings) -> &'static str {
        match self {
            Self::Custom => strings.group_options[0],
            Self::Date => strings.group_options[1],
            Self::Deadline => strings.deadline,
            Self::Created => strings.group_options[2],
            Self::Tag => strings.group_options[3],
            Self::Priority => strings.group_options[4],
            Self::None => strings.group_options[5],
            Self::List => strings.group_options[6],
        }
    }
}

/// Moves pinned tasks to the top, the most recently pinned first; the rest keep their order.
pub fn pinned_first(tasks: &mut [Task]) {
    tasks.sort_by_key(|t| t.pinned_at.map_or(1, |_| 0));
    let pinned = tasks.iter().take_while(|t| t.pinned_at.is_some()).count();
    tasks[..pinned].sort_by_key(|t| std::cmp::Reverse(t.pinned_at));
}

/// Sorts tasks in place; the sort is stable, so ties keep the manual order.
pub fn sort_tasks(tasks: &mut [Task], sort: SortBy) {
    let tag = |t: &Task| t.tags.first().map(|t| t.to_lowercase());
    match sort {
        SortBy::Custom => {}
        // Dated tasks first, earliest first; all-day before timed on the same day.
        SortBy::Date => tasks.sort_by_key(|t| (t.due_date.is_none(), t.due_date, t.due_time.is_some(), t.due_time)),
        // Earliest/overdue deadlines first, tasks without a deadline last.
        SortBy::Deadline => tasks.sort_by_key(|t| (t.deadline.is_none(), t.deadline, t.due_date.is_none(), t.due_date)),
        SortBy::Created => tasks.sort_by_key(|t| std::cmp::Reverse(t.created_at)),
        // Most recently edited first; a task never edited counts from when it was added.
        SortBy::Modified => tasks.sort_by_key(|t| std::cmp::Reverse(t.modified_at.unwrap_or(t.created_at))),
        SortBy::Title => tasks.sort_by_key(|t| t.title.to_lowercase()),
        SortBy::Tag => tasks.sort_by_key(|t| (tag(t).is_none(), tag(t))),
        SortBy::Priority => tasks.sort_by_key(|t| std::cmp::Reverse(t.priority as u8)),
    }
}

/// Sorts tasks with the list's Order, as the original's sort menu: Descending turns the chosen
/// sort around (Custom keeps the manual order).
pub fn order_tasks(tasks: &mut [Task], sort: SortBy, descending: bool) {
    sort_tasks(tasks, sort);
    if descending && sort != SortBy::Custom {
        tasks.reverse();
    }
}

/// Rows grouped by date, creation day, tag or priority (or not at all), with completed tasks in
/// a last group. Groups follow a fixed order: by date, overdue first (or, with `overdue_last` —
/// Settings → "Overdue Section shows at" — after the undated ones) and undated last.
pub fn grouped_rows(
    tasks: &[Task],
    group: GroupBy,
    today: NaiveDate,
    overdue_last: bool,
    strings: &Strings,
    cx: &gpui::App,
) -> Vec<Row> {
    grouped_rows_in(tasks, group, today, overdue_last, &[], strings, cx)
}

/// Pure variant of [`grouped_rows`] for headless/unit-test callers.
pub fn grouped_rows_with(
    tasks: &[Task],
    group: GroupBy,
    today: NaiveDate,
    overdue_last: bool,
    horizons_enabled: bool,
    strings: &Strings,
) -> Vec<Row> {
    grouped_rows_in_with(tasks, group, today, overdue_last, horizons_enabled, &[], strings)
}

/// `grouped_rows` knowing the lists, for Group by List: their names, in their order.
pub fn grouped_rows_in(
    tasks: &[Task],
    group: GroupBy,
    today: NaiveDate,
    overdue_last: bool,
    lists: &[(fern_core::Id, String)],
    strings: &Strings,
    cx: &gpui::App,
) -> Vec<Row> {
    grouped_rows_in_with(
        tasks,
        group,
        today,
        overdue_last,
        desktop_common::calendar::horizons_enabled(cx),
        lists,
        strings,
    )
}

/// Pure variant of [`grouped_rows_in`] for headless/unit-test callers.
pub fn grouped_rows_in_with(
    tasks: &[Task],
    group: GroupBy,
    today: NaiveDate,
    overdue_last: bool,
    horizons_enabled: bool,
    lists: &[(fern_core::Id, String)],
    strings: &Strings,
) -> Vec<Row> {
    let (open, done): (Vec<&Task>, Vec<&Task>) = tasks.iter().partition(|t| !t.is_completed());
    // Each group's order, label and what dropping a task into it does.
    let key = |task: &Task| -> (i64, String) {
        match group {
            GroupBy::Date => match task.effective_date_on(today) {
                Some(d) if d < today => (if overdue_last { 12 } else { 0 }, strings.group_overdue.to_owned()),
                Some(d) if d == today => (1, strings.today.to_owned()),
                Some(d) if d == today + chrono::Duration::days(1) => (2, strings.tomorrow.to_owned()),
                Some(d) if d <= today + chrono::Duration::days(7) => (3, strings.next_7_days.to_owned()),
                Some(_) => (4, strings.group_later.to_owned()),
                None => match task.deadline {
                    Some(dl) if dl < today => (if overdue_last { 12 } else { 0 }, strings.group_overdue.to_owned()),
                    Some(dl) if dl == today => (1, strings.today.to_owned()),
                    Some(dl) if task.horizon.filter(|_| horizons_enabled).is_none() && dl == today + chrono::Duration::days(1) => (2, strings.tomorrow.to_owned()),
                    Some(dl) if task.horizon.filter(|_| horizons_enabled).is_none() && dl <= today + chrono::Duration::days(7) => (3, strings.next_7_days.to_owned()),
                    Some(_) if task.horizon.filter(|_| horizons_enabled).is_none() => (4, strings.group_later.to_owned()),
                    _ => match task.horizon.filter(|_| horizons_enabled) {
                        Some(h @ fern_core::Horizon::Week { .. }) if h <= fern_core::Horizon::current_week(today) => {
                            let badge = desktop_common::calendar::format_horizon_badge(
                                fern_core::Horizon::current_week(today),
                                strings,
                            );
                            (5, format!("{} · {badge}", strings.horizon_this_week))
                        }
                        Some(h @ fern_core::Horizon::Month { .. }) if h <= fern_core::Horizon::current_month(today) => {
                            (6, strings.horizon_this_month.to_owned())
                        }
                        Some(h @ fern_core::Horizon::Quarter { .. }) if h <= fern_core::Horizon::current_quarter(today) => {
                            (7, strings.horizon_this_quarter.to_owned())
                        }
                        Some(h @ fern_core::Horizon::Year(_)) if h <= fern_core::Horizon::current_year(today) => {
                            (8, strings.horizon_this_year.to_owned())
                        }
                        Some(fern_core::Horizon::Life) => (10, strings.horizons_life.to_owned()),
                        Some(_) => (9, strings.horizon_future.to_owned()),
                        None => (11, strings.group_no_date.to_owned()),
                    },
                },
            },
            GroupBy::Deadline => match task.deadline {
                Some(d) if d < today => (if overdue_last { 12 } else { 0 }, strings.group_overdue.to_owned()),
                Some(d) if d == today => (1, strings.today.to_owned()),
                Some(d) if d == today + chrono::Duration::days(1) => (2, strings.tomorrow.to_owned()),
                Some(d) if d <= today + chrono::Duration::days(7) => (3, strings.next_7_days.to_owned()),
                Some(_) => (4, strings.group_later.to_owned()),
                None => (11, strings.deadline_no_deadline.to_owned()),
            },
            GroupBy::Created => {
                let day = local_day(task.created_at).unwrap_or(today);
                (-(day - NaiveDate::MIN).num_days(), day_header(day, today, strings))
            }
            GroupBy::Tag => match task.tags.first() {
                Some(tag) => (0, tag.clone()),
                None => (1, strings.group_no_tags.to_owned()),
            },
            GroupBy::Priority => {
                let order = 5 - task.priority as i64;
                let label = priority_label(task.priority, strings);
                (order, label.to_owned())
            }
            GroupBy::List => match task.list_id.and_then(|id| lists.iter().position(|(l, _)| *l == id)) {
                Some(i) => (i as i64 + 1, lists[i].1.clone()),
                None => (0, strings.inbox.to_owned()),
            },
            GroupBy::Custom | GroupBy::None => (0, String::new()),
        }
    };
    let task_row = |task: &Task| Row::Task { task: task.clone(), depth: 0, has_children: false, collapsed: false };
    if group == GroupBy::None {
        return open.into_iter().chain(done).map(task_row).collect();
    }
    let drop_for = |task: &Task, order: i64, label: &str| -> Option<DropTarget> {
        match group {
            GroupBy::Date => match order {
                1 => Some(DropTarget::Due(Some(today))),
                2 => Some(DropTarget::Due(Some(today + chrono::Duration::days(1)))),
                11 => Some(DropTarget::Due(None)),
                _ => None,
            },
            GroupBy::Deadline => match order {
                1 => Some(DropTarget::Deadline(Some(today))),
                2 => Some(DropTarget::Deadline(Some(today + chrono::Duration::days(1)))),
                11 => Some(DropTarget::Deadline(None)),
                _ => None,
            },
            GroupBy::Priority => Some(DropTarget::Priority(task.priority)),
            GroupBy::Tag => Some(DropTarget::Tag(task.tags.first().map(|_| label.to_owned()))),
            GroupBy::List => Some(DropTarget::List(task.list_id)),
            _ => None,
        }
    };
    let mut groups: Vec<((i64, String), Vec<&Task>)> = Vec::new();
    for task in open {
        let k = key(task);
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, items)) => items.push(task),
            None => groups.push((k, vec![task])),
        }
    }
    // Tag groups are alphabetical, the rest by their fixed order.
    groups.sort_by(|((a, la), _), ((b, lb), _)| a.cmp(b).then_with(|| la.to_lowercase().cmp(&lb.to_lowercase())));
    let completed_at = groups.len();
    if !done.is_empty() {
        groups.push(((i64::MAX, strings.group_completed.to_owned()), done));
    }
    let mut rows = Vec::new();
    for (i, ((order, label), items)) in groups.into_iter().enumerate() {
        let drop = if i == completed_at { Some(DropTarget::Complete) } else { drop_for(items[0], order, &label) };
        rows.push(Row::Day { label, count: items.len(), drop });
        rows.extend(items.into_iter().map(task_row));
    }
    rows
}

/// Rows of a list with sections: tasks without a section first, then each section (even an
/// empty one, so it shows as a kanban column), then completed tasks. Subtasks stay nested.
pub fn section_rows(tasks: &[Task], sections: &[ListSection], collapsed_tasks: &HashSet<Id>, strings: &Strings) -> Vec<Row> {
    let owner = sections.first().and_then(|s| s.list_id);
    section_rows_in(owner, tasks, sections, collapsed_tasks, strings)
}

/// Like [`section_rows`], explicitly tagging every section [`DropTarget::Section`] with `owner`
/// so cross-project drag-and-drop moves tasks to `owner` before assigning `section`.
pub fn section_rows_in(
    owner: Option<Id>,
    tasks: &[Task],
    sections: &[ListSection],
    collapsed_tasks: &HashSet<Id>,
    strings: &Strings,
) -> Vec<Row> {
    section_rows_with_placement(owner, tasks, sections, collapsed_tasks, strings, false)
}

fn section_rows_with_placement(
    owner: Option<Id>,
    tasks: &[Task],
    sections: &[ListSection],
    collapsed_tasks: &HashSet<Id>,
    strings: &Strings,
    in_place: bool,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let group = |label: String, drop: DropTarget, tasks: Vec<Task>, always: bool, rows: &mut Vec<Row>| {
        let count = if drop == DropTarget::Complete {
            tasks.len()
        } else {
            tasks.iter().filter(|t| !t.is_completed()).count()
        };
        let drop = Some(drop);
        if tasks.is_empty() && !always {
            return;
        }
        rows.push(Row::Day { label, count, drop });
        rows.extend(build_rows(&tasks, collapsed_tasks, &HashSet::new(), false));
    };
    let known: HashSet<Id> = sections.iter().map(|s| s.id).collect();
    let mut unsectioned: Vec<Task> = Vec::new();
    let mut by_section: HashMap<Id, Vec<Task>> = HashMap::with_capacity(sections.len());
    let mut done: Vec<Task> = Vec::new();
    let mut push = |task: &Task, section: Option<Id>| {
        if let Some(id) = section.filter(|s| known.contains(s)) {
            by_section.entry(id).or_default().push(task.clone());
        } else {
            unsectioned.push(task.clone());
        }
    };
    if in_place {
        // A sync can deliver a parent's section before its children's rows.
        // Keep the complete visible subtree together, without correcting data
        // on disk or detaching descendants of a completed parent.
        let tree = fern_core::TaskTree::build(tasks);
        let mut section = None;
        for (task, depth) in tree.flatten_with_depth(|_| true) {
            if depth == 0 {
                section = task.section_id;
            }
            push(task, section);
        }
    } else {
        let by_id: HashMap<Id, usize> = tasks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        for (idx, task) in tasks.iter().enumerate() {
            if !task.is_completed() {
                push(task, task.section_id);
            } else if let Some(parent) = nearest_open_ancestor(tasks, &by_id, idx) {
                push(task, tasks[parent].section_id);
            } else {
                done.push(task.clone());
            }
        }
    }
    group(
        strings.not_sectioned.to_owned(),
        DropTarget::Section { list: owner, section: None },
        unsectioned,
        false,
        &mut rows,
    );
    for section in sections {
        let tasks = by_section.remove(&section.id).unwrap_or_default();
        group(
            section.name.clone(),
            DropTarget::Section { list: owner, section: Some(section.id) },
            tasks,
            true,
            &mut rows,
        );
    }
    group(strings.group_completed.to_owned(), DropTarget::Complete, done, false, &mut rows);
    rows
}

/// Rows for an opened project (`View::List(root_id)`): direct tasks/sections of `root_id` first,
/// followed by inline active subprojects (with their own sections and tasks) when
/// `show_subprojects` is enabled.
#[allow(clippy::too_many_arguments)]
pub fn project_rows(
    root_id: Id,
    tasks: &[Task],
    lists: &[List],
    all_sections: &HashMap<Option<Id>, Vec<ListSection>>,
    progress_by_list: &HashMap<Id, ProjectProgress>,
    show_subprojects: bool,
    in_place: bool,
    collapsed_tasks: &HashSet<Id>,
    collapsed_sections: &HashSet<Section>,
    collapsed_groups: &HashSet<CollapseKey>,
    strings: &Strings,
) -> Vec<Row> {
    let mut tasks_by_list: HashMap<Option<Id>, Vec<Task>> = HashMap::new();
    for task in tasks {
        tasks_by_list.entry(task.list_id).or_default().push(task.clone());
    }

    let mut rows = Vec::new();
    let root_tasks = tasks_by_list.remove(&Some(root_id)).unwrap_or_default();
    let root_sections = all_sections.get(&Some(root_id)).map(Vec::as_slice).unwrap_or(&[]);
    if !root_sections.is_empty() {
        rows.extend(section_rows_with_placement(
            Some(root_id), &root_tasks, root_sections, collapsed_tasks, strings, in_place,
        ));
    } else {
        rows.extend(build_rows_with_placement(&root_tasks, collapsed_tasks, collapsed_sections, true, in_place));
    }

    if show_subprojects {
        let tree = ListTree::build(lists);
        for (sub, depth) in tree.flatten_descendants_with_depth(
            root_id,
            |id| !collapsed_groups.contains(&CollapseKey::Subproject(id)),
            true,
        ) {
            let sub_tasks = tasks_by_list.remove(&Some(sub.id)).unwrap_or_default();
            let collapsed = collapsed_groups.contains(&CollapseKey::Subproject(sub.id));
            let progress = progress_by_list.get(&sub.id).copied().unwrap_or(ProjectProgress {
                list_id: sub.id,
                completed: 0,
                total: 0,
            });
            rows.push(Row::Subproject {
                list: sub.clone(),
                depth,
                progress,
                task_count: sub_tasks.iter().filter(|t| !t.is_completed()).count(),
                collapsed,
            });
            if collapsed {
                continue;
            }
            let sub_sections = all_sections.get(&Some(sub.id)).map(Vec::as_slice).unwrap_or(&[]);
            if !sub_sections.is_empty() {
                rows.extend(section_rows_with_placement(
                    Some(sub.id), &sub_tasks, sub_sections, collapsed_tasks, strings, in_place,
                ));
            } else {
                // Inside an inline subproject without custom sections, render open tasks directly
                // under the subproject header (SingularityApp style — no redundant "Tasks" sub-header).
                let (open_tasks, open_notes, done) = partition_by_section(&sub_tasks, in_place);
                if !open_tasks.is_empty() {
                    rows.extend(build_rows(&open_tasks, collapsed_tasks, &HashSet::new(), false));
                }
                if !open_notes.is_empty() {
                    if !open_tasks.is_empty() || !done.is_empty() {
                        rows.push(Row::Day {
                            label: strings.group_notes.to_owned(),
                            count: open_notes.iter().filter(|t| !t.is_completed()).count(),
                            drop: Some(DropTarget::Kind(Kind::Note)),
                        });
                    }
                    rows.extend(build_rows(&open_notes, collapsed_tasks, &HashSet::new(), false));
                }
                if !done.is_empty() {
                    rows.push(Row::Day {
                        label: strings.group_completed.to_owned(),
                        count: done.len(),
                        drop: Some(DropTarget::Complete),
                    });
                    rows.extend(build_rows(&done, collapsed_tasks, &HashSet::new(), false));
                }
            }
        }
    }

    rows
}

/// A kanban column: its title and cards, each a top-level task with its subtasks.
pub type KanbanColumn = (String, Option<DropTarget>, Vec<(Task, Vec<Task>)>);

/// Splits list rows into kanban columns, one per group header; rows before any header form an
/// untitled column. Subtasks go into their top-level task's card.
pub fn kanban_columns(rows: Vec<Row>, strings: &Strings) -> Vec<KanbanColumn> {
    let mut columns: Vec<KanbanColumn> = Vec::new();
    for row in rows {
        match row {
            Row::Section { section, .. } => {
                let drop = match section {
                    Section::Tasks => DropTarget::Kind(Kind::Task),
                    Section::Notes => DropTarget::Kind(Kind::Note),
                    Section::Completed => DropTarget::Complete,
                };
                columns.push((section.title(strings).to_owned(), Some(drop), Vec::new()))
            }
            Row::Subproject { list, .. } => {
                columns.push((list.name, Some(DropTarget::List(Some(list.id))), Vec::new()))
            }
            Row::Day { label, drop, .. } => columns.push((label, drop, Vec::new())),
            Row::Task { task, depth, .. } => {
                if columns.is_empty() {
                    columns.push((String::new(), None, Vec::new()));
                }
                let cards = &mut columns.last_mut().expect("a column was just ensured").2;
                match cards.last_mut() {
                    Some((_, subtasks)) if depth > 0 => subtasks.push(task),
                    _ => cards.push((task, Vec::new())),
                }
            }
        }
    }
    columns
}

/// Byte ranges of case-insensitive occurrences of `query` in `text`, for highlighting.
/// Compares character by character, so non-ASCII text (Cyrillic, accents) works.
pub fn match_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let query: Vec<char> = query.trim().chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Vec::new();
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let lower: Vec<char> = chars.iter().map(|(_, c)| c.to_lowercase().next().unwrap_or(*c)).collect();
    let mut ranges = Vec::new();
    let mut i = 0;
    while i + query.len() <= lower.len() {
        if lower[i..i + query.len()] == query[..] {
            let start = chars[i].0;
            let end = chars.get(i + query.len()).map_or(text.len(), |(index, _)| *index);
            ranges.push(start..end);
            i += query.len();
        } else {
            i += 1;
        }
    }
    ranges
}

/// A short excerpt of `text` around the first match of `query`, with "…" where it was cut.
pub fn snippet(text: &str, query: &str, context: usize) -> Option<String> {
    let range = match_ranges(text, query).into_iter().next()?;
    let before: Vec<char> = text[..range.start].chars().collect();
    let after: Vec<char> = text[range.end..].chars().collect();
    let start = before.len().saturating_sub(context);
    let end = after.len().min(context);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&before[start..]);
    out.push_str(&text[range]);
    out.extend(&after[..end]);
    if end < after.len() {
        out.push('…');
    }
    Some(out.replace('\n', " "))
}

/// The "All Dates" filter of the Completed and Won't Do views. Weeks start on Monday.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClosedRange {
    #[default]
    All,
    ThisWeek,
    LastWeek,
    ThisMonth,
    /// "Other Date": both days included.
    Custom(NaiveDate, NaiveDate),
}

impl ClosedRange {
    /// The preset ranges of the menu; "Other Date" comes after them.
    pub const PRESETS: [Self; 4] = [Self::All, Self::ThisWeek, Self::LastWeek, Self::ThisMonth];

    /// A custom range in either order.
    pub fn custom(a: NaiveDate, b: NaiveDate) -> Self {
        Self::Custom(a.min(b), a.max(b))
    }

    pub fn label(self, strings: &Strings) -> String {
        match self {
            Self::All => strings.all_dates.to_owned(),
            Self::ThisWeek => strings.this_week.to_owned(),
            Self::LastWeek => strings.last_week.to_owned(),
            Self::ThisMonth => strings.this_month.to_owned(),
            Self::Custom(start, end) => format!("{} - {}", short_date(start, strings), short_date(end, strings)),
        }
    }

    pub fn contains(self, day: NaiveDate, today: NaiveDate, week_start: chrono::Weekday) -> bool {
        let monday = crate::calendar::week_from(today, week_start)[0];
        match self {
            Self::All => true,
            Self::ThisWeek => day >= monday && day < monday + chrono::Duration::weeks(1),
            Self::LastWeek => day >= monday - chrono::Duration::weeks(1) && day < monday,
            Self::ThisMonth => day.year() == today.year() && day.month() == today.month(),
            Self::Custom(start, end) => day >= start && day <= end,
        }
    }
}

/// "Oct 18" / "18 окт".
pub use crate::calendar::{day_header, local_day, short_date};

/// Rows for closed tasks grouped by the day they were closed (newest first), as in the original's
/// Completed and Won't Do views. `closed_at` picks the timestamp (completion or "Won't Do").
pub fn rows_by_day(
    tasks: &[Task],
    closed_at: impl Fn(&Task) -> Option<i64>,
    today: NaiveDate,
    strings: &Strings,
) -> Vec<Row> {
    let mut groups: Vec<(NaiveDate, Vec<&Task>)> = Vec::new();
    let mut sorted: Vec<&Task> = tasks.iter().collect();
    sorted.sort_by_key(|t| std::cmp::Reverse(closed_at(t).unwrap_or(0)));
    for task in sorted {
        let day = closed_at(task).and_then(local_day).unwrap_or(today);
        match groups.last_mut() {
            Some((last, items)) if *last == day => items.push(task),
            _ => groups.push((day, vec![task])),
        }
    }
    let mut rows = Vec::new();
    for (day, items) in groups {
        // As the original: "Sunday, Today" and "Saturday, Yesterday" for the last two days.
        let label = match (today - day).num_days() {
            0 => relative_day(day, strings.today, strings),
            1 => relative_day(day, strings.yesterday, strings),
            _ => closed_day(day, today, strings),
        };
        rows.push(Row::Day { label, count: items.len(), drop: None });
        rows.extend(items.into_iter().map(|task| Row::Task {
            task: task.clone(),
            depth: 0,
            has_children: false,
            collapsed: false,
        }));
    }
    rows
}

/// Leaves out the tasks of day/section/subproject groups whose keys are in `collapsed`.
pub fn fold_groups(rows: Vec<Row>, collapsed: &HashSet<CollapseKey>) -> Vec<Row> {
    if collapsed.is_empty() {
        return rows;
    }
    let mut folded_group = false;
    let mut folded_subproject_depth: Option<usize> = None;
    let mut current_subproject: Option<Id> = None;
    rows.into_iter()
        .filter(|row| match row {
            Row::Subproject { list, depth, .. } => {
                if let Some(d) = folded_subproject_depth {
                    if *depth > d {
                        return false;
                    }
                    folded_subproject_depth = None;
                }
                current_subproject = Some(list.id);
                folded_group = false;
                if collapsed.contains(&CollapseKey::Subproject(list.id)) {
                    folded_subproject_depth = Some(*depth);
                }
                true
            }
            Row::Day { label, drop, .. } => {
                if folded_subproject_depth.is_some() {
                    return false;
                }
                let key = day_collapse_key_in(current_subproject, label, drop.as_ref());
                folded_group = collapsed.contains(&key);
                true
            }
            Row::Section { .. } => {
                if folded_subproject_depth.is_some() {
                    return false;
                }
                folded_group = false;
                true
            }
            Row::Task { .. } => folded_subproject_depth.is_none() && !folded_group,
        })
        .collect()
}

/// Legacy label-based folding helper (kept for existing unit tests).
pub fn fold_days(rows: Vec<Row>, collapsed: &HashSet<String>) -> Vec<Row> {
    if collapsed.is_empty() {
        return rows;
    }
    let keys: HashSet<CollapseKey> = collapsed.iter().cloned().map(CollapseKey::Label).collect();
    fold_groups(rows, &keys)
}

pub use desktop_common::calendar::format_day;

/// A closed task's day group, as the original: "Sunday, September 27" / "17 окт Сб".
pub fn closed_day(day: NaiveDate, today: NaiveDate, strings: &Strings) -> String {
    format_day(strings.closed_day[usize::from(day.year() != today.year())], day, strings)
}

/// A day named after today, with its weekday: "Sunday, Today" / "Пн, Сегодня".
pub fn relative_day(day: NaiveDate, name: &str, strings: &Strings) -> String {
    format_day(strings.relative_day, day, strings).replace("{rel}", name)
}

/// "Sunday, September 27", with the year when it is not the current one.
/// A day's header in Next 7 Days, as the original's: "Sunday, Today", "Monday, Tomorrow",
/// "Wednesday, October 21", and "Next Saturday, October 24" for a day in the next week.
pub fn next_days_header(day: NaiveDate, today: NaiveDate, week_start: chrono::Weekday, strings: &Strings) -> String {
    let offset = (day - today).num_days();
    if offset == 0 || offset == 1 {
        return relative_day(day, if offset == 0 { strings.today } else { strings.tomorrow }, strings);
    }
    let week = |d: NaiveDate| (d - chrono::Duration::days(((7 + d.weekday().num_days_from_monday() - week_start.num_days_from_monday()) % 7) as i64)).num_days_from_ce();
    let label = day_header(day, today, strings);
    if week(day) != week(today) { strings.next_weekday.replace("{day}", &label) } else { label }
}

/// Next 7 Days' rows, as the original groups them: the overdue tasks, then a group for each day
/// with tasks, its header from `next_days_header`; completed tasks last.
pub fn next_days_rows(tasks: &[Task], today: NaiveDate, strings: &Strings, cx: &gpui::App) -> Vec<Row> {
    next_days_rows_with(
        tasks,
        today,
        crate::calendar::week_start(cx),
        desktop_common::calendar::horizons_enabled(cx),
        strings,
    )
}

/// Pure variant of [`next_days_rows`] for headless/unit-test callers.
pub fn next_days_rows_with(
    tasks: &[Task],
    today: NaiveDate,
    week_start: chrono::Weekday,
    horizons_enabled: bool,
    strings: &Strings,
) -> Vec<Row> {
    let (open, done): (Vec<&Task>, Vec<&Task>) = tasks.iter().partition(|t| !t.is_completed());
    let task_row = |task: &Task| Row::Task { task: task.clone(), depth: 0, has_children: false, collapsed: false };
    let mut rows = Vec::new();
    let window_end = today + chrono::Duration::days(7);
    let bucket_day = |t: &Task| -> Option<NaiveDate> {
        match (t.effective_date_on(today), t.deadline) {
            (Some(due), _) if due < window_end => Some(due),
            (_, Some(dl)) if dl < window_end => Some(dl),
            _ => None,
        }
    };
    let overdue: Vec<&&Task> = open.iter().filter(|t| bucket_day(t).is_some_and(|d| d < today)).collect();
    if !overdue.is_empty() {
        rows.push(Row::Day { label: strings.group_overdue.to_owned(), count: overdue.len(), drop: None });
        rows.extend(overdue.into_iter().map(|t| task_row(t)));
    }
    for offset in 0..7 {
        let day = today + chrono::Duration::days(offset);
        let on_day: Vec<&&Task> = open.iter().filter(|t| bucket_day(t) == Some(day)).collect();
        if on_day.is_empty() {
            continue;
        }
        rows.push(Row::Day { label: next_days_header(day, today, week_start, strings), count: on_day.len(), drop: Some(DropTarget::Due(Some(day))) });
        rows.extend(on_day.into_iter().map(|t| task_row(t)));
    }
    if horizons_enabled {
        let cur_week = fern_core::Horizon::current_week(today);
        let week_goals: Vec<&&Task> = open
            .iter()
            .filter(|t| {
                bucket_day(t).is_none()
                    && matches!(t.horizon, Some(h @ fern_core::Horizon::Week { .. }) if h <= cur_week)
            })
            .collect();
        if !week_goals.is_empty() {
            let badge = desktop_common::calendar::format_horizon_badge(cur_week, strings);
            rows.push(Row::Day {
                label: format!("{} · {badge}", strings.horizon_this_week),
                count: week_goals.len(),
                drop: None,
            });
            rows.extend(week_goals.into_iter().map(|t| task_row(t)));
        }
    }
    if !done.is_empty() {
        rows.push(Row::Section { section: Section::Completed, count: done.len(), collapsed: false });
        rows.extend(done.into_iter().map(task_row));
    }
    rows
}

/// Fill for Calendar day bars and Timeline. Each view supplies its own Color By tint.
pub fn task_bar_fill(tint: Hsla, closed: bool, modern: bool) -> Hsla {
    tint.opacity(match (closed, modern) {
        (true, _) => 0.12,
        (false, true) => 0.16,
        (false, false) => 0.28,
    })
}

/// Compact row previews should not expose an image's storage key.
pub fn first_note_line(notes: &str) -> Option<&str> {
    let mut alt = None;
    for line in notes.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some((label, _)) = fern_core::markdown::image(line) {
            if !label.is_empty() && alt.is_none() {
                alt = Some(label);
            }
        } else {
            return Some(line);
        }
    }
    alt
}

/// Keep the four choices distinguishable even with a monochrome or custom theme.
pub fn priority_icon(priority: Priority) -> icons::IconName {
    use icons::IconName;
    match priority {
        Priority::High => IconName::PriorityHigh,
        Priority::Medium => IconName::PriorityMedium,
        Priority::Low => IconName::PriorityLow,
        Priority::None => IconName::PriorityNone,
    }
}

/// Keep a recognizable entry point when no priority has been assigned.
pub fn priority_button_icon(priority: Priority) -> icons::IconName {
    if priority == Priority::None { icons::IconName::Flag } else { priority_icon(priority) }
}

pub fn priority_label(priority: Priority, strings: &Strings) -> &'static str {
    match priority {
        Priority::High => strings.priority_high,
        Priority::Medium => strings.priority_medium,
        Priority::Low => strings.priority_low,
        Priority::None => strings.priority_none,
    }
}

/// The checkbox and icon tint for a priority; `None` for no priority.
pub fn priority_color(priority: Priority, theme: &Theme) -> Option<Hsla> {
    match priority {
        Priority::High => Some(theme.status().error),
        Priority::Medium => Some(theme.status().warning),
        Priority::Low => Some(theme.status().info),
        Priority::None => None,
    }
}

/// The due-date label for a row and whether it is overdue:
/// "Today", "Tomorrow", "Sat", "Nov 13", "Nov 13 2027" (or the localized equivalents).
pub fn due_label(
    date: NaiveDate,
    time: Option<NaiveTime>,
    today: NaiveDate,
    strings: &Strings,
    cx: &gpui::App,
) -> (String, bool) {
    due_label_with(date, time, today, strings, crate::calendar::hour12(cx))
}

/// Pure variant of [`due_label`] for headless/print callers.
pub fn due_label_with(
    date: NaiveDate,
    time: Option<NaiveTime>,
    today: NaiveDate,
    strings: &Strings,
    hour12: bool,
) -> (String, bool) {
    let days = (date - today).num_days();
    let mut label = match days {
        0 => strings.today.to_owned(),
        1 => strings.tomorrow.to_owned(),
        -1 => strings.yesterday.to_owned(),
        2..=6 => strings.weekdays_short[date.weekday().num_days_from_monday() as usize].to_owned(),
        _ => format_day(strings.short_date[usize::from(date.year() != today.year())], date, strings),
    };
    if let Some(time) = time {
        label.push_str(&format!(" {}", crate::calendar::format_time_with(time, hour12, strings)));
    }
    (label, days < 0)
}

/// The date in the calendar's task card, as the original's: the weekday and the date,
/// "Sat, Oct 24" ("Sat, Oct 24, 2027" in another year), with the time when there is one.
pub fn card_due_label(
    date: NaiveDate,
    time: Option<NaiveTime>,
    today: NaiveDate,
    strings: &Strings,
    cx: &gpui::App,
) -> String {
    card_due_label_with(date, time, today, strings, crate::calendar::hour12(cx))
}

/// Pure variant of [`card_due_label`] for headless/unit-test callers.
pub fn card_due_label_with(
    date: NaiveDate,
    time: Option<NaiveTime>,
    today: NaiveDate,
    strings: &Strings,
    hour12: bool,
) -> String {
    let weekday = strings.weekdays_short[date.weekday().num_days_from_monday() as usize];
    let mut label = format!("{weekday}, {}", closed_due_label(date, today, strings));
    if let Some(time) = time {
        label.push_str(&format!(" {}", crate::calendar::format_time_with(time, hour12, strings)));
    }
    label
}

/// The details' date as the original's: a date two days off or more says how many are left,
/// "Nov 13, 26d left", or how long it is overdue, "Oct 21, 5d overdue".
pub fn detail_due_label(label: String, date: NaiveDate, today: NaiveDate, strings: &Strings) -> String {
    detail_due_label_for_range(label, date, None, today, strings)
}

/// Range-aware variant of [`detail_due_label`]:
/// - When `today` is before `start`: appends `", Nd left"` when 2+ days remain until `start`.
/// - When `today` falls inside `[start, end]`: returns `label` unchanged (active, not overdue).
/// - When `today` is past `end`: appends `", Nd overdue"` when 2+ days past `end` (or 1+ days past
///   `end` for multi-day ranges whose base label does not already say "Yesterday").
pub fn detail_due_label_for_range(
    label: String,
    start: NaiveDate,
    end: Option<NaiveDate>,
    today: NaiveDate,
    strings: &Strings,
) -> String {
    let end = end.unwrap_or(start).max(start);
    if today > end {
        let overdue_days = (today - end).num_days();
        if overdue_days >= 2 || (end > start && overdue_days >= 1) {
            return format!(
                "{label}, {}",
                strings.days_overdue.replace("{n}", &overdue_days.to_string())
            );
        }
        return label;
    }
    if today < start {
        let days_left = (start - today).num_days();
        if days_left >= 2 {
            return format!(
                "{label}, {}",
                strings.days_left.replace("{n}", &days_left.to_string())
            );
        }
    }
    label
}

/// A closed task's date, as the original's Completed and Won't Do show it: the date itself,
/// "Oct 15" ("Oct 15, 2025" in another year), never "Today" or "Tomorrow".
pub fn closed_due_label(date: NaiveDate, today: NaiveDate, strings: &Strings) -> String {
    format_day(strings.closed_date[usize::from(date.year() != today.year())], date, strings)
}

/// A task row's date with the View Options' "Show Date by": Task Time is `due_label`; Countdown
/// says how far away the date is ("in 3 days", "2 days ago"), today, tomorrow and yesterday
/// keeping their names.
pub fn row_due_label(
    date: NaiveDate,
    time: Option<NaiveTime>,
    today: NaiveDate,
    strings: &Strings,
    countdown: bool,
    cx: &gpui::App,
) -> (String, bool) {
    row_due_label_with(date, time, today, strings, countdown, crate::calendar::hour12(cx))
}

/// Pure variant of [`row_due_label`] for headless/unit-test callers.
pub fn row_due_label_with(
    date: NaiveDate,
    time: Option<NaiveTime>,
    today: NaiveDate,
    strings: &Strings,
    countdown: bool,
    hour12: bool,
) -> (String, bool) {
    let days = (date - today).num_days();
    if !countdown || (-1..=1).contains(&days) {
        return due_label_with(date, time, today, strings, hour12);
    }
    let text = if days > 0 { strings.in_days.replace("{n}", &days.to_string()) } else { strings.days_ago.replace("{n}", &(-days).to_string()) };
    (text, days < 0)
}

/// A task row's due-date badge label and whether it is overdue, accounting for multi-day
/// durations (`due_date..=end_date`).
pub fn task_row_due_label(
    task: &Task,
    today: NaiveDate,
    strings: &Strings,
    countdown: bool,
    cx: &gpui::App,
) -> Option<(String, bool)> {
    task_row_due_label_with(task, today, strings, countdown, crate::calendar::hour12(cx))
}

/// Pure variant of [`task_row_due_label`] for headless/unit-test callers.
pub fn task_row_due_label_with(
    task: &Task,
    today: NaiveDate,
    strings: &Strings,
    countdown: bool,
    hour12: bool,
) -> Option<(String, bool)> {
    let start = task.due_date?;
    if let Some(end) = task.end_date.filter(|&e| e > start) {
        let label = crate::due_picker::range_label_with(
            start,
            task.due_time,
            end,
            task.end_time,
            strings,
            hour12,
        );
        return Some((label, end < today));
    }
    Some(row_due_label_with(start, task.due_time, today, strings, countdown, hour12))
}

/// Semantic urgency tone for Do Date carryover and Deadline badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadlineTone {
    Muted,
    Warning,
    Error,
}

/// Visual tone for an overdue Do Date: calm amber (`Warning`) when the task has a hard deadline
/// still ahead (`deadline >= today`), or red (`Error`) when there is no deadline or it also passed.
pub fn overdue_due_tone(task: &Task, today: NaiveDate) -> DeadlineTone {
    if task.is_closed() || !task.effective_end_date().is_some_and(|d| d < today) {
        return DeadlineTone::Muted;
    }
    if task.deadline.is_some_and(|dl| dl >= today) {
        DeadlineTone::Warning
    } else {
        DeadlineTone::Error
    }
}

/// Pure deadline badge formatter for task rows, kanban cards, horizons cards, and search results.
/// Returns `(label, tone, optional_conflict_warning)`.
pub fn deadline_badge_with(
    task: &Task,
    today: NaiveDate,
    countdown: bool,
    closed_view: bool,
    strings: &Strings,
) -> Option<(String, DeadlineTone, Option<&'static str>)> {
    let dl = task.deadline?;
    if closed_view || task.is_closed() {
        return Some((closed_due_label(dl, today, strings), DeadlineTone::Muted, None));
    }
    let (label, overdue) = row_due_label_with(dl, None, today, strings, countdown, false);
    let schedule_conflict = task.is_scheduled_after_deadline();
    let horizon_conflict = task.due_date.is_none()
        && task.horizon.is_some_and(|h| h.conflicts_with_deadline(dl));
    let warning = if schedule_conflict {
        Some(strings.deadline_after_warning)
    } else if horizon_conflict {
        Some(strings.deadline_horizon_conflict)
    } else {
        None
    };
    let tone = if overdue {
        DeadlineTone::Error
    } else if warning.is_some() || dl == today {
        DeadlineTone::Warning
    } else {
        DeadlineTone::Muted
    };
    Some((label, tone, warning))
}

/// Rich deadline label for `TaskDetail` header showing the buffer/runway between plan and deadline
/// (e.g. `"Dec 18 · 4d buffer"`, `"Dec 18 · on deadline day"`, `"Dec 18 · 2d past deadline"`).
pub fn detail_deadline_label(
    task: &Task,
    deadline: NaiveDate,
    today: NaiveDate,
    done: bool,
    strings: &Strings,
) -> String {
    if done || task.is_closed() {
        return closed_due_label(deadline, today, strings);
    }
    let (base, _) = due_label_with(deadline, None, today, strings, false);
    let days_from_today = (deadline - today).num_days();
    if days_from_today < -1 {
        return format!(
            "{base} · {}",
            strings.deadline_overdue_days.replace("{n}", &(-days_from_today).to_string())
        );
    }
    if let Some(buffer) = task.deadline_buffer_days() {
        if buffer > 0 {
            return format!(
                "{base} · {}",
                strings.deadline_buffer_days.replace("{n}", &buffer.to_string())
            );
        }
        if buffer == 0 {
            return format!("{base} · {}", strings.deadline_on_day);
        }
        return format!(
            "{base} · {}",
            strings.deadline_past_planned.replace("{n}", &(-buffer).to_string())
        );
    }
    if days_from_today > 1 {
        return format!(
            "{base} · {}",
            strings.deadline_left_days.replace("{n}", &days_from_today.to_string())
        );
    }
    base
}

/// Returns the subtle horizon badge label when a task has no exact due date and belongs
/// to a time horizon bucket, so horizon tasks stay clearly labeled across classic task views.
pub fn horizon_badge_label(task: &Task, strings: &Strings) -> Option<String> {
    if task.due_date.is_some() {
        return None;
    }
    task.horizon.map(|horizon| desktop_common::calendar::format_horizon_badge(horizon, strings))
}

/// Returns `(label, is_past)` when a task has no exact due date and belongs to a time horizon
/// bucket, mirroring [`due_label`] so views can gently highlight past-period carryover tasks.
pub fn horizon_badge(task: &Task, today: NaiveDate, strings: &Strings) -> Option<(String, bool)> {
    if task.due_date.is_some() {
        return None;
    }
    task.horizon.map(|horizon| {
        (
            desktop_common::calendar::format_horizon_badge(horizon, strings),
            horizon.is_past_relative_to(today),
        )
    })
}

/// Returns `(label, is_past)` for a task row rendered under `group`.
/// In [`GroupBy::Date`], past-period horizons (`h.is_past_relative_to(today)`) are always kept
/// visible even though they roll into the current period bucket (e.g. an October task grouped
/// under "This month" still displays `Oct`), while redundant current-period badges can be omitted.
pub fn horizon_badge_for_group(
    task: &Task,
    group: GroupBy,
    today: NaiveDate,
    strings: &Strings,
    cx: &gpui::App,
) -> Option<(String, bool)> {
    horizon_badge_for_group_with(
        task,
        group,
        today,
        desktop_common::calendar::horizons_enabled(cx),
        strings,
    )
}

/// Pure variant of [`horizon_badge_for_group`] for headless/unit-test callers.
pub fn horizon_badge_for_group_with(
    task: &Task,
    group: GroupBy,
    today: NaiveDate,
    horizons_enabled: bool,
    strings: &Strings,
) -> Option<(String, bool)> {
    if task.due_date.is_some() {
        return None;
    }
    let horizon = task.horizon?;
    let is_past = horizon.is_past_relative_to(today);
    if group == GroupBy::Date && horizons_enabled && !is_past {
        let redundant_with_bucket = match horizon {
            fern_core::Horizon::Week { .. } => horizon == fern_core::Horizon::current_week(today),
            fern_core::Horizon::Month { .. } => horizon == fern_core::Horizon::current_month(today),
            fern_core::Horizon::Quarter { .. } => horizon == fern_core::Horizon::current_quarter(today),
            fern_core::Horizon::Year(_) => horizon == fern_core::Horizon::current_year(today),
            fern_core::Horizon::Life => true,
            fern_core::Horizon::Decade(_) => false,
        };
        if redundant_with_bucket {
            return None;
        }
    }
    Some((
        desktop_common::calendar::format_horizon_badge(horizon, strings),
        is_past,
    ))
}

/// Foreground text/icon color, fill background, and subtle border color for a horizon badge.
/// Open tasks with a past horizon receive a warm warning tint calmer than hard due-date overdue red.
pub fn horizon_badge_style(past: bool, closed: bool, theme: &Theme) -> (Hsla, Hsla, Hsla) {
    if past && !closed {
        let warning = theme.status().warning;
        (warning, warning.opacity(0.12), warning.opacity(0.32))
    } else {
        let colors = theme.colors();
        (colors.text_muted, colors.element_hover.opacity(0.65), colors.border_variant)
    }
}

/// Planned result of dropping a dragged task in the list view:
/// vertical half chooses before/after and horizontal movement chooses the nesting depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDropPlan {
    /// Task row on which to render the horizontal drop indicator line.
    pub target_id: Id,
    /// `false` draws the indicator at the top edge of `target_id`; `true` at the bottom edge.
    pub after: bool,
    /// Nesting level (`0..`) of the drop indicator and resulting task.
    pub target_level: usize,
    /// New `parent_id` for the dragged task (`None` = top-level root).
    pub new_parent: Option<Id>,
    /// Where to move `dragged_id` in manual `sort_order`: `Some((anchor_id, after))`.
    pub order_target: Option<(Id, bool)>,
    /// Collapsed parent that should expand after dropping a child inside it.
    pub expand_parent: Option<Id>,
    /// Group header drop semantics when dropping into a section, Completed, or Notes group.
    pub group_drop: Option<DropTarget>,
}

fn row_task(row: &Row) -> Option<(&Task, usize, bool)> {
    match row {
        Row::Task { task, depth, collapsed, .. } => Some((task, *depth, *collapsed)),
        Row::Section { .. } | Row::Subproject { .. } | Row::Day { .. } => None,
    }
}

fn group_bounds(rows: &[Row], idx: usize) -> (usize, usize, Option<DropTarget>) {
    let mut start = idx;
    while start > 0 && matches!(rows[start - 1], Row::Task { .. }) {
        start -= 1;
    }
    let group_drop = start.checked_sub(1).and_then(|h| match &rows[h] {
        Row::Day { drop, .. } => drop.clone(),
        Row::Subproject { list, .. } => Some(DropTarget::List(Some(list.id))),
        Row::Section { section, .. } => Some(match section {
            Section::Tasks => DropTarget::Kind(Kind::Task),
            Section::Notes => DropTarget::Kind(Kind::Note),
            Section::Completed => DropTarget::Complete,
        }),
        Row::Task { .. } => None,
    });
    let mut end = idx + 1;
    while end < rows.len() && matches!(rows[end], Row::Task { .. }) {
        end += 1;
    }
    (start, end, group_drop)
}

fn visible_subtree_end(rows: &[Row], idx: usize, depth: usize, group_end: usize) -> usize {
    let mut k = idx + 1;
    while k < group_end {
        match row_task(&rows[k]) {
            Some((_, d, _)) if d > depth => k += 1,
            _ => break,
        }
    }
    k
}

/// Plans a list-view task drag over `hovered_id`.
///
/// - `after`: whether the pointer is in the bottom half of `hovered_id`.
/// - `dx`: horizontal pointer displacement since drag start (`pointer_x - start_x`).
/// - `rel_x`: horizontal pointer position relative to the row's left edge.
/// - `indent`: horizontal pixels per nesting level (24 px).
/// - `gutter`: left gutter before the root checkbox (20 px).
/// - `allow_nesting`: whether the active grouping displays nested trees.
#[allow(clippy::too_many_arguments)]
pub fn plan_task_drop(
    rows: &[Row],
    dragged_id: Id,
    hovered_id: Id,
    after: bool,
    dx: f32,
    rel_x: f32,
    indent: f32,
    gutter: f32,
    allow_nesting: bool,
) -> Option<TaskDropPlan> {
    let hovered_idx = rows.iter().position(|r| row_task(r).is_some_and(|(t, _, _)| t.id == hovered_id))?;
    let dragged_idx = rows.iter().position(|r| row_task(r).is_some_and(|(t, _, _)| t.id == dragged_id))?;
    let (dragged_task, dragged_depth, _) = row_task(&rows[dragged_idx])?;
    let (group_start, group_end, group_drop) = group_bounds(rows, hovered_idx);
    let (_, dragged_group_end, _) = group_bounds(rows, dragged_idx);
    let dragged_subtree_end = visible_subtree_end(rows, dragged_idx, dragged_depth, dragged_group_end);

    // Reject dropping a task onto one of its own visible descendants.
    if hovered_idx > dragged_idx && hovered_idx < dragged_subtree_end {
        return None;
    }

    let same_group = dragged_idx >= group_start && dragged_idx < group_end;
    let in_dragged = |i: usize| same_group && i >= dragged_idx && i < dragged_subtree_end;

    let (prev_idx, next_idx) = if hovered_idx == dragged_idx {
        let prev = (dragged_idx > group_start).then(|| dragged_idx - 1);
        let next = (dragged_subtree_end < group_end).then_some(dragged_subtree_end);
        (prev, next)
    } else if !after {
        let prev = (group_start..hovered_idx).rev().find(|&i| !in_dragged(i));
        (prev, Some(hovered_idx))
    } else {
        let next = (hovered_idx + 1..group_end).find(|&i| !in_dragged(i));
        (Some(hovered_idx), next)
    };

    let dragged_is_note = dragged_task.kind == Kind::Note;
    let target_is_notes = matches!(group_drop, Some(DropTarget::Kind(Kind::Note)));
    let target_is_completed = matches!(group_drop, Some(DropTarget::Complete));
    // Notes and completed sections cannot be nested or hold subtasks, nor be dropped inside an expanded subtask block.
    let can_nest = allow_nesting && !dragged_is_note && !target_is_notes && !target_is_completed;

    let min_level = if allow_nesting {
        next_idx.and_then(|i| row_task(&rows[i]).map(|(_, d, _)| d)).unwrap_or(0)
    } else {
        0
    };
    let max_level = if !can_nest {
        0
    } else if let Some(p) = prev_idx {
        let (prev_task, prev_depth, _) = row_task(&rows[p])?;
        if prev_task.kind == Kind::Note {
            0
        } else if !dragged_task.is_completed() && prev_task.is_completed() {
            // Never nest an open task under a completed subtask; clamp to the deepest open
            // non-note ancestor so it can still drop as a sibling under that ancestor or at root.
            let mut ancestor_level = 0;
            let mut want_depth = prev_depth;
            for i in (group_start..p).rev() {
                if in_dragged(i) {
                    continue;
                }
                if let Some((t, d, _)) = row_task(&rows[i])
                    && d < want_depth
                {
                    want_depth = d;
                    if t.kind != Kind::Note && !t.is_completed() {
                        ancestor_level = d + 1;
                        break;
                    }
                    if d == 0 {
                        break;
                    }
                }
            }
            ancestor_level
        } else {
            prev_depth + 1
        }
    } else {
        0
    };
    if min_level > max_level {
        return None;
    }

    let target_level = if min_level == max_level {
        min_level
    } else {
        let base_level = if hovered_idx == dragged_idx {
            dragged_depth
        } else {
            prev_idx.and_then(|p| row_task(&rows[p]).map(|(_, d, _)| d)).unwrap_or(0)
        }
        .clamp(min_level, max_level);

        const STEP_THRESHOLD: f32 = 18.0;
        let step_indent = indent.max(1.0);
        let delta: isize = if dx >= STEP_THRESHOLD {
            ((dx - STEP_THRESHOLD) / step_indent).floor() as isize + 1
        } else if dx <= -STEP_THRESHOLD {
            -(((dx.abs() - STEP_THRESHOLD) / step_indent).floor() as isize + 1)
        } else {
            0
        };
        let mut desired = (base_level as isize + delta).clamp(min_level as isize, max_level as isize) as usize;
        // Ergonomic aid when dragging from near the left margin: moving into the root gutter
        // area snaps cleanly down toward `min_level` even on shorter leftward drags.
        if dx < -4.0 && rel_x < gutter + (desired as f32) * step_indent - 4.0 {
            let abs_level = ((rel_x - gutter).max(0.0) / step_indent).floor() as usize;
            desired = desired.min(abs_level.clamp(min_level, max_level));
        }
        desired
    };

    let new_parent = if target_level == 0 {
        None
    } else {
        let p = prev_idx?;
        let parent_idx = (group_start..=p)
            .rev()
            .filter(|&i| !in_dragged(i))
            .find(|&i| row_task(&rows[i]).is_some_and(|(_, d, _)| d == target_level - 1))?;
        let (parent_task, _, _) = row_task(&rows[parent_idx])?;
        if parent_task.kind == Kind::Note
            || (!dragged_task.is_completed() && parent_task.is_completed())
        {
            return None;
        }
        Some(parent_task.id)
    };

    // Suppress no-op drops that leave the task in its exact current slot and parent.
    let current_prev = (same_group && dragged_idx > group_start).then(|| dragged_idx - 1);
    let current_next = (same_group && dragged_subtree_end < group_end).then_some(dragged_subtree_end);
    if same_group && new_parent == dragged_task.parent_id && prev_idx == current_prev && next_idx == current_next {
        return None;
    }

    let expand_parent = prev_idx.and_then(|p| {
        let (prev_task, _, collapsed) = row_task(&rows[p])?;
        (new_parent == Some(prev_task.id) && collapsed).then_some(prev_task.id)
    });

    // Order target relative to siblings under `new_parent`:
    // 1) If `next` is a sibling at `target_level`, place immediately before `next`.
    // 2) Else if nesting directly under `prev`, place immediately after `prev`.
    // 3) Else place immediately after the nearest preceding sibling at `target_level`.
    let order_target = if let Some(n) = next_idx
        && let Some((next_task, next_depth, _)) = row_task(&rows[n])
        && next_depth == target_level
    {
        Some((next_task.id, false))
    } else if let Some(p) = prev_idx {
        let (prev_task, prev_depth, _) = row_task(&rows[p])?;
        if prev_depth < target_level {
            Some((prev_task.id, true))
        } else {
            let anchor_idx = (group_start..=p)
                .rev()
                .filter(|&i| !in_dragged(i))
                .find(|&i| row_task(&rows[i]).is_some_and(|(_, d, _)| d == target_level))?;
            Some((row_task(&rows[anchor_idx])?.0.id, true))
        }
    } else {
        None
    };

    let (target_id, indicator_after) = if hovered_idx == dragged_idx {
        if target_level < dragged_depth {
            let last_in_sub = row_task(&rows[dragged_subtree_end - 1])?.0.id;
            (last_in_sub, true)
        } else {
            (dragged_id, false)
        }
    } else {
        (hovered_id, after)
    };

    Some(TaskDropPlan {
        target_id,
        after: indicator_after,
        target_level,
        new_parent,
        order_target,
        expand_parent,
        group_drop,
    })
}

/// Plans dropping a dragged task into empty space below the last task in the list:
/// places it as a top-level root task at the end of the last compatible visible group
/// (avoiding accidentally completing an open task or converting a task into a note).
pub fn plan_task_drop_at_end(rows: &[Row], dragged_id: Id) -> Option<TaskDropPlan> {
    let dragged_idx = rows.iter().position(|r| row_task(r).is_some_and(|(t, _, _)| t.id == dragged_id))?;
    let (dragged_task, dragged_depth, _) = row_task(&rows[dragged_idx])?;
    let (_, dragged_group_end, dragged_group_drop) = group_bounds(rows, dragged_idx);
    let last_idx = rows.iter().enumerate().rev().find_map(|(i, r)| {
        if !matches!(r, Row::Task { .. }) {
            return None;
        }
        let (_, _, candidate_drop) = group_bounds(rows, i);
        // Never silently complete an open task or convert a task to a note on an empty-space drop.
        if !dragged_task.is_completed() && candidate_drop == Some(DropTarget::Complete) {
            return None;
        }
        if dragged_task.kind != Kind::Note
            && candidate_drop == Some(DropTarget::Kind(Kind::Note))
            && dragged_group_drop != Some(DropTarget::Kind(Kind::Note))
        {
            return None;
        }
        Some(i)
    })?;
    let (group_start, group_end, group_drop) = group_bounds(rows, last_idx);
    let dragged_subtree_end = visible_subtree_end(rows, dragged_idx, dragged_depth, dragged_group_end);

    let same_group = dragged_idx >= group_start && dragged_idx < group_end;
    if same_group && dragged_task.parent_id.is_none() && dragged_subtree_end == group_end {
        return None;
    }

    let in_dragged = |i: usize| same_group && i >= dragged_idx && i < dragged_subtree_end;
    let last_root = (group_start..group_end)
        .rev()
        .filter(|&i| !in_dragged(i))
        .find(|&i| row_task(&rows[i]).is_some_and(|(_, d, _)| d == 0))
        .and_then(|i| row_task(&rows[i]).map(|(t, _, _)| t.id));

    let (last_task, _, _) = row_task(&rows[last_idx])?;
    Some(TaskDropPlan {
        target_id: last_task.id,
        after: true,
        target_level: 0,
        new_parent: None,
        order_target: last_root.map(|id| (id, true)),
        expand_parent: None,
        group_drop,
    })
}

#[cfg(test)]
mod tests;
