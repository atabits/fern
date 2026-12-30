use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone as _};
use uuid::Uuid;

use crate::horizon::Horizon;
use crate::recurrence::Recurrence;

pub type Id = Uuid;

/// Stored as 0/1/3/5, the same values TickTick uses, so imports need no mapping table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
}

impl Priority {
    pub fn to_i64(self) -> i64 {
        match self {
            Priority::None => 0,
            Priority::Low => 1,
            Priority::Medium => 3,
            Priority::High => 5,
        }
    }

    pub fn from_i64(value: i64) -> Self {
        match value {
            5.. => Priority::High,
            3..=4 => Priority::Medium,
            1..=2 => Priority::Low,
            _ => Priority::None,
        }
    }
}

/// A checkable task or a note (TickTick's `kind` TEXT / NOTE).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Task,
    Note,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Note => "note",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "note" => Kind::Note,
            _ => Kind::Task,
        }
    }
}

/// Optional Things-style schedule bucket (`""`, `"evening"`, or `"someday"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleBucket {
    #[default]
    None,
    Evening,
    Someday,
}

impl ScheduleBucket {
    pub fn as_str(self) -> &'static str {
        match self {
            ScheduleBucket::None => "",
            ScheduleBucket::Evening => "evening",
            ScheduleBucket::Someday => "someday",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "evening" => ScheduleBucket::Evening,
            "someday" => ScheduleBucket::Someday,
            _ => ScheduleBucket::None,
        }
    }
}

/// Fields written together when creating a task from an editor or quick-add form.
#[derive(Clone, Default)]
pub struct TaskDraft {
    pub title: String,
    pub notes: String,
    pub list_id: Option<Id>,
    pub kind: Kind,
    pub priority: Priority,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<NaiveTime>,
    pub repeat: Option<Recurrence>,
    pub reminders: Vec<i64>,
    pub tags: Vec<String>,
    pub end_date: Option<NaiveDate>,
    pub end_time: Option<NaiveTime>,
    pub section_id: Option<Id>,
    pub checklist: Vec<(String, bool)>,
    pub location: Option<String>,
    pub timezone: Option<String>,
    pub is_floating: bool,
    pub constant_reminder: bool,
    pub start_date: Option<NaiveDate>,
    pub schedule_bucket: ScheduleBucket,
    pub horizon: Option<Horizon>,
    pub deadline: Option<NaiveDate>,
}

impl TaskDraft {
    /// A bare recurrence needs a first occurrence. Explicit schedules (including
    /// horizons with their own rollover rules) keep their original meaning.
    pub fn anchor_undated_repeat(&mut self, today: NaiveDate) {
        if self.repeat.is_some()
            && self.due_date.is_none()
            && self.start_date.is_none()
            && self.deadline.is_none()
            && self.horizon.is_none()
        {
            self.due_date = Some(today);
        }
    }
}

/// Fields to change on an existing task; `None` leaves the field untouched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub notes: Option<String>,
    /// `Some(None)` moves the task to the Inbox.
    pub list_id: Option<Option<Id>>,
    /// `Some(None)` detaches the task. Linking moves its subtree to the parent's list and section.
    pub parent_id: Option<Option<Id>>,
    pub kind: Option<Kind>,
    pub priority: Option<Priority>,
    /// `Some(None)` clears the due date (and time). `Some(Some((date, Some(time))))`
    /// moves the start date and time preserving the duration; `Some(Some((date, None)))`
    /// moves it as an all-day task, shifting any multi-day span with it.
    pub due: Option<Option<(NaiveDate, Option<NaiveTime>)>>,
    /// Removes every tag before `add_tags` and `remove_tags` are applied.
    pub clear_tags: bool,
    pub add_tags: Vec<String>,
    pub remove_tags: Vec<String>,
}

impl TaskPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.notes.is_none()
            && self.list_id.is_none()
            && self.parent_id.is_none()
            && self.kind.is_none()
            && self.priority.is_none()
            && self.due.is_none()
            && !self.clear_tags
            && self.add_tags.is_empty()
            && self.remove_tags.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: Id,
    /// `None` means the task is in the Inbox.
    pub list_id: Option<Id>,
    pub parent_id: Option<Id>,
    pub kind: Kind,
    pub title: String,
    pub notes: String,
    pub priority: Priority,
    pub due_date: Option<NaiveDate>,
    /// `None` with a date set means an all-day task.
    pub due_time: Option<NaiveTime>,
    /// Repeat rule; completing the task moves its due date to the next occurrence.
    pub repeat: Option<Recurrence>,
    pub tags: Vec<String>,
    /// Checklist progress as (done, total); `None` when the task has no checklist items.
    pub checklist: Option<(usize, usize)>,
    pub completed_at: Option<i64>,
    /// When the task was moved to the trash.
    pub deleted_at: Option<i64>,
    /// When the task was marked "Won't Do".
    pub wont_do_at: Option<i64>,
    /// When the task was explicitly marked "In Progress".
    pub in_progress_at: Option<i64>,
    /// The end of a duration ("Duration" tab): the task spans from the due date and time to here.
    pub end_date: Option<NaiveDate>,
    pub end_time: Option<NaiveTime>,
    /// Optional place / location associated with the task.
    pub location: Option<String>,
    /// Optional IANA time zone (e.g. "America/New_York"); `None` uses local time.
    pub timezone: Option<String>,
    /// Floating tasks keep their wall-clock time regardless of `timezone`.
    pub is_floating: bool,
    /// Snoozed reminder timestamp in local time, if snoozed.
    pub snoozed_until: Option<NaiveDateTime>,
    /// Whether this task's reminders repeat persistently until dismissed/snoozed/completed.
    pub constant_reminder: bool,
    /// When the task was pinned to the top of its lists.
    pub pinned_at: Option<i64>,
    /// The section of its list ("Add Section"), if any.
    pub section_id: Option<Id>,
    /// Unix milliseconds of the last edit; `None` for tasks never edited since they were added.
    pub modified_at: Option<i64>,
    /// Reminders as minutes before the due time (09:00 on the due day for all-day tasks).
    pub reminders: Vec<i64>,
    /// "Estimation" from Start Focus: how much focus the task is expected to take.
    pub estimate: Option<Estimate>,
    /// Things-style scheduled start date ("When").
    pub start_date: Option<NaiveDate>,
    /// Things-style schedule bucket (`None`, `Evening`, `Someday`).
    pub schedule_bucket: ScheduleBucket,
    /// Optional horizon planning bucket (`Week`, `Month`, `Quarter`, `Year`, `Decade`, `Life`).
    pub horizon: Option<Horizon>,
    /// Hard external deadline ("must be done by"), independent from scheduled `due_date` and `horizon`.
    pub deadline: Option<NaiveDate>,
    pub created_at: i64,
}

/// The original's "Estimated Pomo" or "Estimated Duration".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estimate {
    Pomos(u32),
    Minutes(u32),
}

impl Estimate {
    /// Stored as "p:3" or "m:90".
    pub fn to_storage(self) -> String {
        match self {
            Estimate::Pomos(n) => format!("p:{n}"),
            Estimate::Minutes(n) => format!("m:{n}"),
        }
    }

    pub fn from_storage(value: &str) -> Option<Self> {
        let (kind, n) = value.split_once(':')?;
        let n = n.parse().ok().filter(|n| *n > 0)?;
        match kind {
            "p" => Some(Estimate::Pomos(n)),
            "m" => Some(Estimate::Minutes(n)),
            _ => None,
        }
    }
}

/// One entry of a task's activity: when and what ("created", "renamed", "completed", "reopened",
/// "date", "date_cleared", "priority", "moved", "deleted", "restored", "wont_do").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    /// Unix milliseconds.
    pub at: i64,
    pub kind: String,
}

/// A file attached to a task, kept as a copy in the app's attachment folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub id: Id,
    pub task_id: Id,
    pub name: String,
    /// Bytes.
    pub size: u64,
    pub created_at: i64,
}

impl Attachment {
    /// Canonical storage filename (`<id>-<name>`) shared across local disk and cloud E2EE sync.
    pub fn storage_name(&self) -> String {
        format!("{}-{}", self.id, self.name)
    }

    /// Where the copy lives in the attachment folder `dir`.
    pub fn path(&self, dir: &std::path::Path) -> std::path::PathBuf {
        dir.join(self.storage_name())
    }
}

/// One item of a task's checklist (TickTick's `items`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistItem {
    pub id: Id,
    pub task_id: Id,
    pub title: String,
    pub completed: bool,
}

impl Task {
    pub fn is_completed(&self) -> bool {
        self.completed_at.is_some()
    }

    /// Effective end date of the task's scheduled range: `end_date` clamped to at least
    /// `due_date`, or `due_date` itself for single-day tasks. `None` when `due_date` is `None`.
    pub fn effective_end_date(&self) -> Option<NaiveDate> {
        self.due_date.map(|start| self.end_date.unwrap_or(start).max(start))
    }

    /// Whether the task falls on `date`: its due date, or any day of its duration.
    pub fn occurs_on(&self, date: NaiveDate) -> bool {
        self.due_date.is_some_and(|start| start <= date && date <= self.end_date.unwrap_or(start).max(start))
    }

    /// Whether the task's scheduled date range `[due_date, effective_end_date]` overlaps `[first, last]`.
    pub fn overlaps_range(&self, first: NaiveDate, last: NaiveDate) -> bool {
        self.due_date
            .is_some_and(|start| start <= last && self.end_date.unwrap_or(start).max(start) >= first)
    }

    /// Anchor date relative to `today` for grouping and overdue checks:
    /// - `end` when the whole range has already passed (`end < today`),
    /// - `today` when `today` falls inside `[start, end]`,
    /// - `start` when the range starts in the future (`start > today`).
    ///
    /// For single-day tasks (`start == end`), this always returns `due_date`.
    pub fn effective_date_on(&self, today: NaiveDate) -> Option<NaiveDate> {
        let start = self.due_date?;
        let end = self.end_date.unwrap_or(start).max(start);
        Some(today.clamp(start, end))
    }

    pub fn is_wont_do(&self) -> bool {
        self.wont_do_at.is_some()
    }

    pub fn is_in_progress(&self) -> bool {
        !self.is_closed() && self.in_progress_at.is_some()
    }

    /// Due timestamp converted into the local time zone when a timed task specifies an IANA zone
    /// and is not floating; all-day tasks anchor at `ALL_DAY_REMINDER_HOUR` local time.
    pub fn effective_due_local(&self) -> Option<NaiveDateTime> {
        self.effective_due_in(&Local)
    }

    /// Due timestamp converted into `target` time zone (useful for deterministic timezone tests).
    /// Falls back to `deadline` at `ALL_DAY_REMINDER_HOUR` when no scheduled `due_date` is set.
    pub fn effective_due_in<T: chrono::TimeZone>(&self, target: &T) -> Option<NaiveDateTime> {
        let Some(date) = self.due_date else {
            let dl = self.deadline?;
            return NaiveTime::from_hms_opt(crate::reminder::ALL_DAY_REMINDER_HOUR, 0, 0).map(|t| dl.and_time(t));
        };
        let Some(time) = self.due_time else {
            return NaiveTime::from_hms_opt(crate::reminder::ALL_DAY_REMINDER_HOUR, 0, 0).map(|t| date.and_time(t));
        };
        let wall = date.and_time(time);
        if !self.is_floating
            && let Some(tz_name) = self.timezone.as_deref()
            && let Ok(tz) = tz_name.parse::<chrono_tz::Tz>()
            && let Some(dt) = tz.from_local_datetime(&wall).earliest()
        {
            return Some(dt.with_timezone(target).naive_local());
        }
        Some(wall)
    }

    /// Completed or marked "Won't Do": no longer something to do.
    pub fn is_closed(&self) -> bool {
        self.is_completed() || self.is_wont_do()
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// True when the scheduled date range (or an unscheduled deadline) has ended before `today`.
    pub fn is_overdue(&self, today: NaiveDate) -> bool {
        !self.is_completed()
            && (self.effective_end_date().is_some_and(|end| end < today)
                || (self.due_date.is_none() && self.deadline.is_some_and(|dl| dl < today)))
    }

    /// True when the task is open and its hard `deadline` has already passed.
    pub fn is_deadline_overdue(&self, today: NaiveDate) -> bool {
        !self.is_closed() && self.deadline.is_some_and(|dl| dl < today)
    }

    /// True when the task is open and its scheduled date (or duration end) falls after `deadline`.
    pub fn is_scheduled_after_deadline(&self) -> bool {
        if self.is_closed() {
            return false;
        }
        let Some(dl) = self.deadline else {
            return false;
        };
        self.due_date.is_some_and(|d| d > dl) || self.end_date.is_some_and(|e| e > dl)
    }

    /// Days of buffer between the planned finish (`end_date` or `due_date`) and `deadline`.
    /// Positive = days of slack, `0` = planned on deadline day, negative = planned past deadline.
    pub fn deadline_buffer_days(&self) -> Option<i64> {
        let dl = self.deadline?;
        let due = self.due_date?;
        let planned_end = self.end_date.map_or(due, |e| e.max(due));
        Some((dl - planned_end).num_days())
    }

    /// Primary date anchor for grouping/bucketing: scheduled `due_date`, falling back to `deadline`.
    pub fn effective_schedule_date(&self) -> Option<NaiveDate> {
        self.due_date.or(self.deadline)
    }
}

/// A user-defined list (a "project" in TickTick).
/// "Save as Template": what a new task made from it starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub id: Id,
    pub title: String,
    pub notes: String,
    pub priority: Priority,
    pub tags: Vec<String>,
    pub checklist: Vec<String>,
}

/// A section of a list: a named group of its tasks, a column in the kanban view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSection {
    pub id: Id,
    /// The list, or `None` for the Inbox.
    pub list_id: Option<Id>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub id: Id,
    pub name: String,
    pub color: Option<String>,
    /// Number of open tasks in the list.
    pub open_count: usize,
    /// An emoji shown instead of the list icon, as the original's lists have.
    pub icon: Option<String>,
    /// The folder the list is grouped in (legacy 1-level grouping, kept for sync/Things compat).
    pub folder: Option<Id>,
    /// Parent project ID for unlimited nested project hierarchies (`None` = top-level project).
    pub parent_id: Option<Id>,
    /// The original's List Type: a note list adds notes rather than tasks.
    pub kind: Kind,
    /// The original's "Show in Smart List": whether the list's tasks appear in All, Today,
    /// Tomorrow and Next 7 Days.
    pub in_smart_lists: bool,
    /// Archived lists leave the lists column for "Archived Lists" and the smart lists.
    pub archived: bool,
    /// Project notes (used by Things frontend).
    pub notes: String,
    /// Optional project deadline (used by Things frontend).
    pub deadline: Option<NaiveDate>,
    /// Unix milliseconds when the project was completed (used by Things frontend).
    pub completed_at: Option<i64>,
}

/// A comment on a task, as the original's comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: Id,
    pub task: Id,
    pub text: String,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// A folder of lists in the lists column, as the original's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListFolder {
    pub id: Id,
    pub name: String,
}

/// What the Add List / Edit List dialog sets on a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListDraft {
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub folder: Option<Id>,
    pub parent_id: Option<Id>,
    pub kind: Kind,
    pub in_smart_lists: bool,
    pub notes: String,
    pub deadline: Option<NaiveDate>,
    pub completed_at: Option<i64>,
}

impl Default for ListDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            icon: None,
            color: None,
            folder: None,
            parent_id: None,
            kind: Kind::Task,
            in_smart_lists: true,
            notes: String::new(),
            deadline: None,
            completed_at: None,
        }
    }
}

impl ListDraft {
    pub fn of(list: &List) -> Self {
        Self {
            name: list.name.clone(),
            icon: list.icon.clone(),
            color: list.color.clone(),
            folder: list.folder,
            parent_id: list.parent_id,
            kind: list.kind,
            in_smart_lists: list.in_smart_lists,
            notes: list.notes.clone(),
            deadline: list.deadline,
            completed_at: list.completed_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    /// Color as `#RRGGBB`.
    pub color: Option<String>,
    /// Number of open tasks with this tag.
    pub open_count: usize,
    /// The original's Parent Tag: a sub-tag sits under it in the lists column, one level deep.
    pub parent: Option<String>,
    /// Pinned tags come first among the tags.
    pub pinned: bool,
}

/// What the task list shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Inbox,
    All,
    Today,
    Tomorrow,
    Next7Days,
    Completed,
    WontDo,
    Trash,
    List(Id),
    Tag(String),
    /// Tasks whose title, notes or tags contain the text, ignoring case.
    Search(String),
    /// A saved filter ("Filters" in the lists column).
    Filter(Id),
    /// The Summary report; it lists no tasks of its own.
    Summary,
    /// A day picked in the mini calendar: the tasks due that day.
    Day(NaiveDate),
}

impl View {
    /// Whether the view gathers tasks from several lists, so that its rows name each task's list
    /// after the tags, as the original's smart lists, tags and searches do.
    pub fn shows_list_names(&self) -> bool {
        !matches!(self, Self::Inbox | Self::List(_) | Self::Summary)
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;

    #[test]
    fn list_names_in_views_across_lists() {
        assert!(View::Next7Days.shows_list_names());
        assert!(View::Tag("work".into()).shows_list_names());
        assert!(View::Completed.shows_list_names());
        assert!(!View::Inbox.shows_list_names());
        assert!(!View::List(uuid::Uuid::now_v7()).shows_list_names());
    }
}

/// Open-task counters for the lists column.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewCounts {
    pub inbox: usize,
    pub all: usize,
    pub today: usize,
    pub tomorrow: usize,
    pub next_7_days: usize,
}
