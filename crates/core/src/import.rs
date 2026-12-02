//! Import of a TickTick backup: the CSV file its "Generate Backup" saves. The file starts with a
//! few lines about the backup, then a header row ("Folder Name", "List Name", "Title", …) and one
//! row per task. Columns are found by their names, so their order does not matter.

use std::collections::{HashMap, HashSet};

use anyhow::{Context as _, Result};
use chrono::{DateTime, FixedOffset, Local, NaiveDateTime};
use rusqlite::params;

use crate::model::{Id, Kind, Priority};
use crate::recurrence::Recurrence;
use crate::store::Store;

/// One task of a backup, as written there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BackupTask {
    pub folder: String,
    pub column: String,
    pub column_order: i64,
    /// "Inbox" for tasks in the Inbox.
    pub list: String,
    pub title: String,
    pub kind: Kind,
    pub tags: Vec<String>,
    pub content: String,
    /// The checklist, as (title, done), for "Is Check list" tasks.
    pub checklist: Vec<(String, bool)>,
    pub start: Option<DateTime<FixedOffset>>,
    pub due: Option<DateTime<FixedOffset>>,
    pub all_day: bool,
    pub floating: bool,
    /// Reminder triggers, e.g. "TRIGGER:-PT15M".
    pub reminders: Vec<String>,
    pub repeat: Option<Recurrence>,
    pub priority: Priority,
    pub status: Status,
    pub timezone: Option<String>,
    pub location: Option<String>,
    pub created: Option<DateTime<FixedOffset>>,
    pub completed: Option<DateTime<FixedOffset>>,
    pub id: String,
    pub parent_id: String,
}

/// The backup's "Status": 0 normal, 1 and 2 completed (2 archived), -1 won't do, 3 in progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Open,
    Completed,
    WontDo,
    InProgress,
}

/// What an import added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub tasks: usize,
    pub lists: usize,
}

/// Splits CSV text into rows of fields: fields may be quoted, with `""` for a quote and line
/// breaks inside quotes.
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn parse_time(value: &str) -> Option<DateTime<FixedOffset>> {
    let value = value.trim();
    DateTime::parse_from_rfc3339(value).ok()
        .or_else(|| DateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%z").ok())
}

/// Reads the tasks of a TickTick backup.
pub fn parse_backup(text: &str) -> Result<Vec<BackupTask>> {
    let rows = parse_csv(text);
    let header_at = rows
        .iter()
        .position(|row| row.iter().any(|c| c == "Title") && row.iter().any(|c| c == "List Name"))
        .context("not a TickTick backup: no header row with \"List Name\" and \"Title\"")?;
    let columns: HashMap<&str, usize> = rows[header_at].iter().enumerate().map(|(i, name)| (name.as_str(), i)).collect();
    let mut tasks = Vec::new();
    for row in &rows[header_at + 1..] {
        let get = |name: &str| columns.get(name).and_then(|i| row.get(*i)).map(|s| s.as_str()).unwrap_or("");
        let title = get("Title").trim();
        if title.is_empty() && get("Content").trim().is_empty() {
            continue;
        }
        let is_checklist = get("Is Check list").eq_ignore_ascii_case("Y") || get("Kind").eq_ignore_ascii_case("CHECKLIST");
        let (content, checklist) = if is_checklist { split_checklist(get("Content")) } else { (get("Content").to_owned(), Vec::new()) };
        tasks.push(BackupTask {
            folder: get("Folder Name").trim().to_owned(),
            column: get("Column Name").trim().to_owned(),
            column_order: get("Column Order").trim().parse().unwrap_or(0),
            list: get("List Name").trim().to_owned(),
            title: title.to_owned(),
            kind: if get("Kind").eq_ignore_ascii_case("NOTE") { Kind::Note } else { Kind::Task },
            tags: get("Tags")
                .split(',')
                .map(|t| t.trim().trim_start_matches('#').to_owned())
                .filter(|t| !t.is_empty())
                .collect(),
            content,
            checklist,
            start: parse_time(get("Start Date")),
            due: parse_time(get("Due Date")),
            all_day: get("Is All Day").eq_ignore_ascii_case("true"),
            floating: get("Is Floating").eq_ignore_ascii_case("true"),
            reminders: get("Reminder").split(',').map(|r| r.trim().to_owned()).filter(|r| !r.is_empty()).collect(),
            repeat: get("Repeat").trim().parse().ok(),
            priority: Priority::from_i64(get("Priority").trim().parse().unwrap_or(0)),
            status: match get("Status").trim() {
                "1" | "2" => Status::Completed,
                "-1" => Status::WontDo,
                "3" | "inProgress" => Status::InProgress,
                _ => Status::Open,
            },
            timezone: {
                let tz = get("Timezone").trim();
                let tz = if tz.is_empty() { get("TimeZone").trim() } else { tz };
                (!tz.is_empty()).then(|| tz.to_owned())
            },
            location: {
                let loc = get("Location").trim();
                (!loc.is_empty()).then(|| loc.to_owned())
            },
            created: parse_time(get("Created Time")),
            completed: parse_time(get("Completed Time")),
            id: get("taskId").trim().to_owned(),
            parent_id: get("parentId").trim().to_owned(),
        });
    }
    Ok(tasks)
}

/// A checklist task's content: lines starting with "▫" (open) or "▪" (done) are its items, the
/// rest is its description.
fn split_checklist(content: &str) -> (String, Vec<(String, bool)>) {
    let mut notes = Vec::new();
    let mut items = Vec::new();
    for line in content.lines() {
        if let Some(item) = line.strip_prefix('▫') {
            items.push((item.trim().to_owned(), false));
        } else if let Some(item) = line.strip_prefix('▪') {
            items.push((item.trim().to_owned(), true));
        } else {
            notes.push(line);
        }
    }
    (notes.join("\n").trim().to_owned(), items)
}

/// A reminder trigger as minutes before the due time (before 09:00 on the due day for all-day
/// tasks, which TickTick counts from midnight): "-PT15M" → 15, "PT0S" → 0, "-P1DT15H0M0S" on an
/// all-day task → two days before at 09:00.
pub fn reminder_minutes(trigger: &str, all_day: bool) -> Option<i64> {
    let value = trigger.trim().trim_start_matches("TRIGGER:");
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, value.trim_start_matches('+')),
    };
    let rest = rest.strip_prefix('P')?;
    let (days, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut minutes = 0i64;
    if let Some(d) = days.strip_suffix('D') {
        minutes += d.parse::<i64>().ok()? * 24 * 60;
    } else if let Some(w) = days.strip_suffix('W') {
        minutes += w.parse::<i64>().ok()? * 7 * 24 * 60;
    } else if !days.is_empty() {
        return None;
    }
    let mut number = String::new();
    for c in time.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let n: i64 = std::mem::take(&mut number).parse().ok()?;
        match c {
            'H' => minutes += n * 60,
            'M' => minutes += n,
            'S' => {}
            _ => return None,
        }
    }
    let offset = sign * minutes;
    Some(if all_day { 9 * 60 - offset } else { -offset })
}

fn is_inbox_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("inbox")
        || trimmed == "收集箱"
        || trimmed.to_lowercase() == "входящие"
}

fn local(time: DateTime<FixedOffset>) -> NaiveDateTime {
    time.with_timezone(&Local).naive_local()
}

impl Store {
    /// Adds the tasks of a TickTick backup to the ones here: lists match by folder and name or
    /// created, subtasks keep their parents, completed tasks keep their completion time. The
    /// backup is read whole before anything is added; the adding itself is not one transaction,
    /// as the store's own steps open theirs.
    pub fn import_ticktick(&self, text: &str) -> Result<ImportSummary> {
        let backup = parse_backup(text)?;
        // Reject malformed hierarchies before adding anything. A cyclic parent tree makes
        // recursive views and lifecycle operations unsafe, and duplicate IDs are ambiguous.
        let mut parents = HashMap::new();
        for item in &backup {
            if !item.id.is_empty() {
                anyhow::ensure!(parents.insert(item.id.as_str(), item.parent_id.as_str()).is_none(), "duplicate task ID in backup: {}", item.id);
            }
        }
        let mut validated = HashSet::new();
        for item in &backup {
            let mut seen = HashSet::new();
            let mut cursor = item.id.as_str();
            while !cursor.is_empty() && !validated.contains(cursor) {
                anyhow::ensure!(seen.insert(cursor), "cyclic task hierarchy in backup: {}", item.title);
                let Some(parent) = parents.get(cursor) else { break };
                cursor = parent;
            }
            validated.extend(seen);
        }
        let mut summary = ImportSummary::default();
        let existing_lists = self.lists()?;
        // Map lowercased active root project names to their project ID (ignoring stale/deleted/archived
        // legacy `list_folders` rows).
        let mut parent_projects: HashMap<String, Id> = existing_lists
            .iter()
            .filter(|l| !l.archived && l.parent_id.is_none() && l.folder.is_none())
            .map(|l| (l.name.to_lowercase(), l.id))
            .collect();
        let mut lists: HashMap<(Option<Id>, String), Id> = existing_lists
            .iter()
            .filter(|l| !l.archived)
            .map(|l| ((l.parent_id.or(l.folder), l.name.to_lowercase()), l.id))
            .collect();
        let mut sections: HashMap<(Option<Id>, String), Id> = HashMap::new();
        let mut imported_columns: Vec<_> = backup.iter().filter(|item| !item.column.is_empty()).collect();
        imported_columns.sort_by_key(|item| item.column_order);
        // Resolve projects in file order (`Folder Name` becomes parent project, `List Name` becomes subproject),
        // then sections in their explicit column order below.
        for item in &backup {
            if is_inbox_name(&item.list) { continue; }
            let parent_id = if item.folder.is_empty() { None } else {
                let key = item.folder.to_lowercase();
                Some(match parent_projects.get(&key) {
                    Some(id) => *id,
                    None => {
                        let parent = self.add_list(&crate::model::ListDraft { name: item.folder.clone(), ..Default::default() })?;
                        parent_projects.insert(key, parent.id);
                        lists.insert((None, item.folder.to_lowercase()), parent.id);
                        summary.lists += 1;
                        parent.id
                    }
                })
            };
            let key = (parent_id, item.list.to_lowercase());
            if let std::collections::hash_map::Entry::Vacant(entry) = lists.entry(key) {
                let list = self.add_list(&crate::model::ListDraft { name: item.list.clone(), parent_id, ..Default::default() })?;
                entry.insert(list.id);
                summary.lists += 1;
            }
        }
        let list_for = |item: &BackupTask| {
            if is_inbox_name(&item.list) { return None; }
            let parent_id = parent_projects.get(&item.folder.to_lowercase()).copied();
            lists.get(&(parent_id, item.list.to_lowercase())).copied()
        };
        for item in imported_columns {
            let list = list_for(item);
            let key = (list, item.column.to_lowercase());
            if let std::collections::hash_map::Entry::Vacant(entry) = sections.entry(key) {
                let existing = self.list_sections(list)?.into_iter().find(|s| s.name.to_lowercase() == item.column.to_lowercase());
                let section = match existing { Some(section) => section, None => self.add_list_section(list, &item.column)? };
                entry.insert(section.id);
            }
        }
        let mut ids: HashMap<&str, Id> = HashMap::new();
        for item in &backup {
            let list = list_for(item);
            let task = self.add_task_at(&item.title, false)?;
            if !item.id.is_empty() {
                ids.insert(&item.id, task.id);
            }
            self.set_list(task.id, list)?;
            if let Some(section) = sections.get(&(list, item.column.to_lowercase())) {
                self.set_section(task.id, Some(*section))?;
            }
            if item.kind == Kind::Note {
                self.set_kind(task.id, Kind::Note)?;
            }
            if !item.content.is_empty() {
                self.set_notes(task.id, &item.content)?;
            }
            if item.priority != Priority::None {
                self.set_priority(task.id, item.priority)?;
            }
            if !item.tags.is_empty() {
                self.set_tags(task.id, &item.tags)?;
            }
            let mut after = None;
            for (title, done) in &item.checklist {
                let entry = self.add_checklist_item(task.id, title, after)?;
                if *done {
                    self.set_checklist_item_completed(entry.id, true)?;
                }
                after = Some(entry.id);
            }
            let as_local = |time: DateTime<FixedOffset>| if item.all_day || item.floating { time.naive_local() } else { local(time) };
            if let Some(start) = item.start.or(item.due).map(as_local) {
                let time = (!item.all_day).then_some(start.time());
                self.set_due(task.id, Some(start.date()), time)?;
                if let (Some(_), Some(end)) = (item.start, item.due.map(as_local)) {
                    // A due date after the start date is the end of a duration; all-day spans end
                    // at midnight after their last day.
                    let end = if item.all_day { end - chrono::Duration::days(1) } else { end };
                    if end > start {
                        self.set_due_end(task.id, Some((end.date(), time.map(|_| end.time()))))?;
                    }
                }
                if let Some(repeat) = &item.repeat {
                    self.conn.execute(
                        "UPDATE tasks SET repeat = ?2 WHERE id = ?1",
                        params![task.id.to_string(), repeat.to_string()],
                    )?;
                }
                let reminders: Vec<i64> = item.reminders.iter().filter_map(|r| reminder_minutes(r, item.all_day)).collect();
                if !reminders.is_empty() {
                    self.set_reminders(task.id, &reminders)?;
                }
            }
            if let Some(tz) = item.timezone.as_deref() {
                self.set_timezone(task.id, Some(tz), item.floating).ok();
            } else if item.floating {
                self.set_timezone(task.id, None, true).ok();
            }
            if let Some(loc) = item.location.as_deref() {
                self.set_location(task.id, Some(loc))?;
            }
            let created = item.created.map(|t| t.timestamp_millis());
            let closed = item.completed.map(|t| t.timestamp_millis()).or(created).unwrap_or_else(|| Local::now().timestamp_millis());
            self.conn.execute(
                "UPDATE tasks SET created_at = COALESCE(?2, created_at), completed_at = ?3, wont_do_at = ?4, in_progress_at = ?5 WHERE id = ?1",
                params![
                    task.id.to_string(),
                    created,
                    (item.status == Status::Completed).then_some(closed),
                    (item.status == Status::WontDo).then_some(closed),
                    (item.status == Status::InProgress).then_some(closed),
                ],
            )?;
            summary.tasks += 1;
        }
        for item in &backup {
            if let (Some(id), Some(parent)) = (ids.get(item.id.as_str()), ids.get(item.parent_id.as_str())) {
                self.set_parent(*id, Some(*parent))?;
            }
        }
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::model::View;
    use crate::recurrence::Frequency;

    const BACKUP: &str = "\u{feff}\"Date: 2026-10-18+0000\"
\"Version: 7.1\"
\"Status:
0 Normal
1 Completed
2 Archived\"
\"Folder Name\",\"List Name\",\"Title\",\"Kind\",\"Tags\",\"Content\",\"Is Check list\",\"Start Date\",\"Due Date\",\"Reminder\",\"Repeat\",\"Priority\",\"Status\",\"Created Time\",\"Completed Time\",\"Order\",\"Timezone\",\"Is All Day\",\"Is Floating\",\"Column Name\",\"Column Order\",\"View Mode\",\"taskId\",\"parentId\"
\"\",\"Inbox\",\"Pay rent\",\"TEXT\",\"home, money\",\"Transfer, then \"\"save\"\" the receipt\",\"N\",\"2026-11-13T12:00:00+0000\",\"2026-11-13T12:00:00+0000\",\"TRIGGER:P0DT9H0M0S\",\"RRULE:FREQ=MONTHLY;INTERVAL=1\",\"5\",\"0\",\"2026-10-01T08:00:00+0000\",\"\",\"0\",\"UTC\",\"true\",\"false\",\"\",\"\",\"list\",\"1\",\"\"
\"Home\",\"Chores\",\"Clean the kitchen\",\"CHECKLIST\",\"\",\"Before guests
▫Dishes
▪Floor\",\"Y\",\"\",\"\",\"\",\"\",\"0\",\"0\",\"\",\"\",\"1\",\"UTC\",\"\",\"false\",\"\",\"\",\"list\",\"2\",\"\"
\"Home\",\"Chores\",\"Buy soap\",\"TEXT\",\"\",\"\",\"N\",\"\",\"\",\"\",\"\",\"1\",\"2\",\"2026-10-02T08:00:00+0000\",\"2026-10-03T08:00:00+0000\",\"2\",\"UTC\",\"\",\"false\",\"\",\"\",\"list\",\"3\",\"2\"
\"\",\"Inbox\",\"Ideas\",\"NOTE\",\"\",\"Write more\",\"N\",\"\",\"\",\"\",\"\",\"0\",\"0\",\"\",\"\",\"3\",\"UTC\",\"\",\"false\",\"\",\"\",\"list\",\"4\",\"\"
";

    #[test]
    fn csv_quotes_and_line_breaks() {
        let rows = parse_csv("a,\"b,c\",\"d\"\"e\"\n\"f\ng\",h\r\n");
        assert_eq!(rows, [vec!["a", "b,c", "d\"e"], vec!["f\ng", "h"]]);
    }

    #[test]
    fn reads_a_backup() {
        let tasks = parse_backup(BACKUP).unwrap();
        assert_eq!(tasks.len(), 4);
        let rent = &tasks[0];
        assert_eq!(rent.list, "Inbox");
        assert_eq!(rent.tags, ["home", "money"]);
        assert_eq!(rent.content, "Transfer, then \"save\" the receipt");
        assert_eq!(rent.priority, Priority::High);
        assert_eq!(rent.repeat.as_ref().map(|r| r.frequency), Some(Frequency::Monthly));
        assert!(rent.all_day);
        let chores = &tasks[1];
        assert_eq!(chores.content, "Before guests");
        assert_eq!(chores.checklist, [("Dishes".to_owned(), false), ("Floor".to_owned(), true)]);
        assert_eq!(tasks[2].status, Status::Completed);
        assert_eq!(tasks[2].parent_id, "2");
        assert_eq!(tasks[3].kind, Kind::Note);
        assert!(parse_backup("just,some\ncsv,file\n").is_err());
    }

    #[test]
    fn reminder_triggers() {
        assert_eq!(reminder_minutes("TRIGGER:-PT15M", false), Some(15));
        assert_eq!(reminder_minutes("TRIGGER:PT0S", false), Some(0));
        assert_eq!(reminder_minutes("TRIGGER:-P1D", false), Some(24 * 60));
        assert_eq!(reminder_minutes("TRIGGER:P0DT9H0M0S", true), Some(0));
        assert_eq!(reminder_minutes("TRIGGER:-P1DT15H0M0S", true), Some(2 * 24 * 60));
        assert_eq!(reminder_minutes("TRIGGER:-PT15H", true), Some(24 * 60));
        assert_eq!(reminder_minutes("nonsense", false), None);
    }

    #[test]
    fn imports_into_the_store() -> Result<()> {
        let store = Store::open_in_memory()?;
        let folder = store.create_list("home")?;
        let existing = store.add_list(&crate::model::ListDraft { name: "chores".into(), parent_id: Some(folder.id), ..Default::default() })?;
        let summary = store.import_ticktick(BACKUP)?;
        assert_eq!(summary, ImportSummary { tasks: 4, lists: 0 }, "lists match by name, ignoring case");

        let tasks = store.tasks()?;
        let find = |title: &str| tasks.iter().find(|t| t.title == title).cloned().unwrap();
        let rent = find("Pay rent");
        assert_eq!(rent.list_id, None);
        assert_eq!(rent.due_date, Some(NaiveDate::from_ymd_opt(2026, 11, 13).unwrap()));
        assert_eq!(rent.due_time, None);
        assert_eq!(rent.reminders, [0]);
        assert_eq!(rent.priority, Priority::High);
        assert!(rent.repeat.is_some());
        let mut tags = rent.tags;
        tags.sort();
        assert_eq!(tags, ["home", "money"]);

        let kitchen = find("Clean the kitchen");
        assert_eq!(kitchen.list_id, Some(existing.id));
        assert_eq!(kitchen.notes, "Before guests");
        assert_eq!(kitchen.checklist, Some((1, 2)));
        let soap = find("Buy soap");
        assert!(soap.is_completed());
        assert_eq!(soap.parent_id, Some(kitchen.id));
        assert_eq!(find("Ideas").kind, Kind::Note);

        let today = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        assert_eq!(store.tasks_in(&View::Inbox, today)?.len(), 2);
        Ok(())
    }

    #[test]
    fn localized_inbox_names_import_into_inbox() -> Result<()> {
        let csv = "\
\"List Name\",\"Title\"
\"Входящие\",\"Позвонить\"
\"收集箱\",\"买菜\"
\"Work\",\"Review\"
";
        let store = Store::open_in_memory()?;
        let summary = store.import_ticktick(csv)?;
        assert_eq!(summary, ImportSummary { tasks: 3, lists: 1 });
        let tasks = store.tasks()?;
        assert_eq!(tasks.iter().filter(|t| t.list_id.is_none()).count(), 2);
        assert_eq!(store.lists()?.len(), 1);
        Ok(())
    }

    #[test]
    fn ticktick_import_ignores_stale_deleted_and_archived_list_folders() -> Result<()> {
        let store = Store::open_in_memory()?;
        // Stale row in `list_folders` whose corresponding project was deleted from `lists`.
        let deleted_folder = store.add_list_folder("Clients")?;
        // Archived root project that also has a legacy `list_folders` row.
        let archived_folder = store.add_list_folder("ArchiveBox")?;
        let archived_project = store.create_list("ArchiveBox")?;
        store.set_list_archived(archived_project.id, true)?;

        let csv = "\
\"Folder Name\",\"List Name\",\"Title\"
\"Clients\",\"Acme\",\"Send invoice\"
\"ArchiveBox\",\"Legacy\",\"Check notes\"
";
        let summary = store.import_ticktick(csv)?;
        assert_eq!(summary.tasks, 2);
        assert_eq!(summary.lists, 4, "fresh parent and child projects created for both");

        let lists = store.lists()?;
        let acme = lists.iter().find(|l| l.name == "Acme").unwrap();
        let clients_parent = lists.iter().find(|l| Some(l.id) == acme.parent_id).unwrap();
        assert_ne!(clients_parent.id, deleted_folder.id);
        assert!(!clients_parent.archived);

        let legacy = lists.iter().find(|l| l.name == "Legacy").unwrap();
        let archive_parent = lists.iter().find(|l| Some(l.id) == legacy.parent_id).unwrap();
        assert_ne!(archive_parent.id, archived_folder.id);
        assert_ne!(archive_parent.id, archived_project.id);
        assert!(!archive_parent.archived);
        Ok(())
    }
}
