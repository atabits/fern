//! TickTick Open API types and the mapping of its tasks to the backup importer's `BackupTask`.
//!
//! The transport lives in `desktop_common`; this module is pure so the mapping can be tested
//! without network access. Credentials and the import ledger are kept in the local `settings`
//! table, which sync never sends to `fern-server`.

use std::collections::HashMap;
use std::str::FromStr as _;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, TimeZone as _};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::import::{BackupTask, Status};
use crate::model::{Id, Kind, Priority};
use crate::store::Store;

/// The `settings` key holding the TickTick OAuth credentials.
pub const CREDENTIALS_KEY: &str = "ticktick.credentials";
/// The `settings` key holding the imported-task ledger.
pub const IMPORTED_KEY: &str = "ticktick.imported";

/// TickTick's placeholder sections for tasks that sit outside a real section.
const DEFAULT_COLUMNS: [&str; 2] = ["not sectioned", "no status"];

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct TickTickCredentials {
    pub client_id: String,
    pub client_secret: String,
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds; access tokens last about an hour.
    pub expires_at: i64,
}

impl TickTickCredentials {
    pub fn is_connected(&self) -> bool {
        !self.refresh_token.is_empty() && !self.client_id.is_empty()
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub kind: Option<String>,
    pub sort_order: i64,
    pub view_mode: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Column {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: Option<String>,
    pub title: String,
    pub status: i64,
    pub sort_order: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Reminder {
    Trigger(String),
    Object { trigger: String },
}

impl Reminder {
    fn trigger(&self) -> &str {
        match self {
            Self::Trigger(trigger) => trigger,
            Self::Object { trigger } => trigger,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Task {
    pub id: String,
    pub project_id: Option<String>,
    pub title: Option<String>,
    pub content: Option<String>,
    pub desc: Option<String>,
    pub kind: Option<String>,
    pub tags: Option<Vec<String>>,
    pub priority: i64,
    pub status: i64,
    pub is_all_day: bool,
    pub is_floating: bool,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub time_zone: Option<String>,
    pub reminders: Option<Vec<Reminder>>,
    pub repeat_flag: Option<String>,
    pub created_time: Option<String>,
    pub completed_time: Option<String>,
    pub sort_order: i64,
    pub column_id: Option<String>,
    pub column_name: Option<String>,
    pub items: Option<Vec<Item>>,
    pub parent_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectData {
    pub project: Option<Project>,
    pub tasks: Option<Vec<Task>>,
    pub columns: Option<Vec<Column>>,
}

/// One project (or the Inbox) with the tasks and sections fetched for it.
#[derive(Clone, Debug, Default)]
pub struct ProjectBundle {
    pub project: Project,
    pub tasks: Vec<Task>,
    pub columns: Vec<Column>,
}

impl ProjectBundle {
    pub fn inbox() -> Self {
        Self {
            project: Project {
                id: "inbox".into(),
                name: "Inbox".into(),
                ..Project::default()
            },
            ..Self::default()
        }
    }
}

/// Maps every fetched task to the importer's neutral task type.
pub fn backup_tasks(bundles: &[ProjectBundle], default_timezone: &str) -> Vec<BackupTask> {
    let mut tasks = Vec::new();
    for bundle in bundles {
        let columns: HashMap<&str, &Column> = bundle
            .columns
            .iter()
            .map(|column| (column.id.as_str(), column))
            .collect();
        for task in &bundle.tasks {
            if let Some(mapped) = backup_task(task, &bundle.project, &columns, default_timezone) {
                tasks.push(mapped);
            }
        }
    }
    tasks
}

fn backup_task(
    task: &Task,
    project: &Project,
    columns: &HashMap<&str, &Column>,
    default_timezone: &str,
) -> Option<BackupTask> {
    let notes = note_text(task);
    let checklist: Vec<(String, bool)> = task
        .items
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            let title = item.title.trim();
            (!title.is_empty()).then(|| (title.to_owned(), item.status == 1))
        })
        .collect();
    let title = task.title.as_deref().unwrap_or("").trim().to_owned();
    if title.is_empty() && notes.is_empty() && checklist.is_empty() {
        return None;
    }
    let title = if title.is_empty() {
        notes
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("(untitled)")
            .trim()
            .to_owned()
    } else {
        title
    };

    let zone = task
        .time_zone
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .and_then(|name| Tz::from_str(name).ok())
        .or_else(|| Tz::from_str(default_timezone).ok())
        .unwrap_or(chrono_tz::UTC);

    let (start, due) = (
        moment(
            task.start_date.as_deref(),
            zone,
            task.is_all_day,
            task.is_floating,
        ),
        moment(
            task.due_date.as_deref(),
            zone,
            task.is_all_day,
            task.is_floating,
        ),
    );

    let column_name = task.column_name.as_deref().unwrap_or("").trim().to_owned();
    let column_name = if DEFAULT_COLUMNS
        .iter()
        .any(|name| name.eq_ignore_ascii_case(&column_name))
    {
        String::new()
    } else {
        column_name
    };
    let column_order = task
        .column_id
        .as_deref()
        .and_then(|id| columns.get(id))
        .map(|column| column.sort_order)
        .unwrap_or(0);

    let tags: Vec<String> = task
        .tags
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|tag| tag.trim().trim_start_matches('#').to_owned())
        .filter(|tag| !tag.is_empty())
        .collect();

    let reminders: Vec<String> = task
        .reminders
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|reminder| reminder.trigger().trim().to_owned())
        .filter(|trigger| !trigger.is_empty())
        .collect();

    Some(BackupTask {
        folder: String::new(),
        column: column_name,
        column_order,
        list: project.name.clone(),
        title,
        kind: if task
            .kind
            .as_deref()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("NOTE"))
        {
            Kind::Note
        } else {
            Kind::Task
        },
        tags,
        content: notes,
        checklist,
        start,
        due,
        all_day: task.is_all_day,
        floating: task.is_floating,
        reminders,
        repeat: task
            .repeat_flag
            .as_deref()
            .and_then(|flag| flag.trim().parse().ok()),
        priority: Priority::from_i64(task.priority),
        status: match task.status {
            2 => Status::Completed,
            -1 => Status::WontDo,
            3 => Status::InProgress,
            _ => Status::Open,
        },
        timezone: task
            .time_zone
            .as_deref()
            .map(str::trim)
            .filter(|tz| !tz.is_empty())
            .map(str::to_owned),
        location: None,
        created: absolute(task.created_time.as_deref()),
        completed: absolute(task.completed_time.as_deref()),
        id: task.id.clone(),
        parent_id: task.parent_id.clone().unwrap_or_default(),
    })
}

fn note_text(task: &Task) -> String {
    let content = task.content.as_deref().unwrap_or("").trim();
    if !content.is_empty() {
        return content.to_owned();
    }
    html_to_text(task.desc.as_deref().unwrap_or(""))
}

fn parse_time(raw: &str) -> Option<DateTime<FixedOffset>> {
    let value = raw.trim();
    DateTime::parse_from_rfc3339(value)
        .ok()
        .or_else(|| DateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%z").ok())
}

fn absolute(raw: Option<&str>) -> Option<DateTime<FixedOffset>> {
    parse_time(raw?)
        .map(|moment| moment.with_timezone(&FixedOffset::east_opt(0).expect("UTC offset")))
}

/// A due/start moment with the shape the CSV importer expects: all-day and floating tasks carry
/// a fixed `+0000` wall clock so Fern's local-date conversion lands on the intended day.
fn moment(
    raw: Option<&str>,
    zone: Tz,
    all_day: bool,
    floating: bool,
) -> Option<DateTime<FixedOffset>> {
    let parsed = parse_time(raw?)?;
    let local = parsed.with_timezone(&zone);
    let utc = FixedOffset::east_opt(0).expect("UTC offset");
    if all_day {
        let midnight = local.date_naive().and_hms_opt(0, 0, 0)?;
        utc.from_local_datetime(&midnight).single()
    } else if floating {
        // Floating tasks carry a wall clock, not an instant: keep the written time as-is.
        utc.from_local_datetime(&parsed.naive_local()).single()
    } else {
        Some(local.fixed_offset())
    }
}

/// A small HTML-to-text pass: `<br>` and block ends become line breaks, tags are dropped and the
/// common entities decoded. TickTick's `content` is preferred; `desc` is the HTML fallback.
fn html_to_text(input: &str) -> String {
    let mut text = String::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            for c in chars.by_ref() {
                if c == '>' {
                    break;
                }
                tag.push(c);
            }
            let tag = tag.trim().trim_start_matches('/').to_ascii_lowercase();
            if tag.starts_with("br")
                || matches!(tag.as_str(), "p" | "div" | "li" | "tr" | "ul" | "ol")
            {
                text.push('\n');
            }
            continue;
        }
        text.push(c);
    }
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&");
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines.join("\n").trim().to_owned()
}

impl Store {
    /// The saved TickTick OAuth credentials, if the user connected an account.
    pub fn ticktick_credentials(&self) -> Result<Option<TickTickCredentials>> {
        let Some(raw) = self.setting(CREDENTIALS_KEY)? else {
            return Ok(None);
        };
        Ok(serde_json::from_str(&raw)
            .ok()
            .filter(TickTickCredentials::is_connected))
    }

    pub fn set_ticktick_credentials(&self, credentials: &TickTickCredentials) -> Result<()> {
        self.set_setting(CREDENTIALS_KEY, &serde_json::to_string(credentials)?)
    }

    pub fn clear_ticktick_credentials(&self) -> Result<()> {
        self.set_setting(CREDENTIALS_KEY, "")
    }

    /// The TickTick task ids imported so far, mapped to their Fern ids.
    pub(crate) fn ticktick_imported(&self) -> Result<HashMap<String, Id>> {
        let Some(raw) = self.setting(IMPORTED_KEY)? else {
            return Ok(HashMap::new());
        };
        let stored: HashMap<String, String> = serde_json::from_str(&raw).unwrap_or_default();
        Ok(stored
            .into_iter()
            .filter_map(|(ticktick, fern)| Id::from_str(&fern).ok().map(|id| (ticktick, id)))
            .collect())
    }

    pub(crate) fn set_ticktick_imported(&self, imported: &HashMap<String, Id>) -> Result<()> {
        let stored: HashMap<String, String> = imported
            .iter()
            .map(|(ticktick, fern)| (ticktick.clone(), fern.to_string()))
            .collect();
        self.set_setting(IMPORTED_KEY, &serde_json::to_string(&stored)?)
    }

    /// Forgets which TickTick tasks were imported; the tasks themselves stay.
    pub fn clear_ticktick_imports(&self) -> Result<()> {
        self.set_setting(IMPORTED_KEY, "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn bundle(project: Project, tasks: Vec<&str>, columns: Vec<&str>) -> ProjectBundle {
        ProjectBundle {
            project,
            tasks: tasks
                .into_iter()
                .map(|json| serde_json::from_str(json).expect("task fixture"))
                .collect(),
            columns: columns
                .into_iter()
                .map(|json| serde_json::from_str(json).expect("column fixture"))
                .collect(),
        }
    }

    #[test]
    fn all_day_tasks_use_their_local_date() {
        // 22:00 UTC is already the next day in Berlin.
        let all_day = bundle(
            Project {
                id: "p1".into(),
                name: "Work".into(),
                ..Project::default()
            },
            vec![
                r##"{
                "id": "t1", "title": "Pay rent", "isAllDay": true,
                "dueDate": "2026-08-16T22:00:00+0000", "timeZone": "Europe/Berlin",
                "tags": ["#home", "money"], "priority": 5,
                "reminders": ["TRIGGER:P0DT9H0M0S"], "repeatFlag": "RRULE:FREQ=WEEKLY;WKST=SU;INTERVAL=2;BYDAY=TH"
            }"##,
            ],
            vec![],
        );
        let tasks = backup_tasks(&[all_day], "UTC");
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(task.title, "Pay rent");
        assert_eq!(task.list, "Work");
        assert_eq!(task.tags, ["home", "money"]);
        assert_eq!(task.priority, Priority::High);
        let due = task.due.expect("due");
        assert_eq!(
            due.date_naive(),
            NaiveDate::from_ymd_opt(2026, 8, 17).unwrap()
        );
        assert_eq!(task.reminders, ["TRIGGER:P0DT9H0M0S"]);
        assert!(task.repeat.is_some());
    }

    #[test]
    fn timed_and_floating_tasks_keep_the_intended_wall_clock() {
        let bundle = bundle(
            Project {
                id: "p2".into(),
                name: "Work".into(),
                ..Project::default()
            },
            vec![
                r#"{"id":"t2","title":"Call","isAllDay":false,"dueDate":"2026-11-23T06:37:00+0000","timeZone":"Europe/Berlin"}"#,
                r#"{"id":"t3","title":"Local","isAllDay":false,"isFloating":true,"dueDate":"2026-11-23T14:00:00+0000","timeZone":"Asia/Dhaka"}"#,
            ],
            vec![],
        );
        let tasks = backup_tasks(&[bundle], "UTC");
        assert_eq!(
            tasks[0].due.expect("due").to_rfc3339(),
            "2026-11-23T07:37:00+01:00"
        );
        assert_eq!(
            tasks[1].due.expect("due").to_rfc3339(),
            "2026-11-23T14:00:00+00:00"
        );
        assert!(tasks[1].floating);
    }

    #[test]
    fn checklists_sections_and_html_notes() {
        let bundle = bundle(
            Project {
                id: "p3".into(),
                name: "Home".into(),
                ..Project::default()
            },
            vec![
                r#"{
                "id":"t4","title":"Kitchen","desc":"<b>Before</b> guests<br>line two",
                "isAllDay":true,"dueDate":"2026-11-13T00:00:00+0000","timeZone":"UTC",
                "columnId":"c2","columnName":"Today",
                "items":[{"title":"Dishes","status":0},{"title":"Floor","status":1}]
            }"#,
            ],
            vec![
                r#"{"id":"c1","name":"Not Sectioned","sortOrder":0}"#,
                r#"{"id":"c2","name":"Today","sortOrder":549755813888}"#,
            ],
        );
        let tasks = backup_tasks(&[bundle], "UTC");
        let task = &tasks[0];
        assert_eq!(task.content, "Before guests\nline two");
        assert_eq!(
            task.checklist,
            [("Dishes".into(), false), ("Floor".into(), true)]
        );
        assert_eq!(task.column, "Today");
        assert_eq!(task.column_order, 549755813888);
    }

    #[test]
    fn default_sections_and_empty_tasks_are_dropped() {
        let bundle = bundle(
            Project {
                id: "p4".into(),
                name: "Work".into(),
                ..Project::default()
            },
            vec![
                r#"{"id":"t5","title":"No section","columnId":"c1","columnName":"Not Sectioned"}"#,
                r#"{"id":"t6","title":"","content":""}"#,
            ],
            vec![r#"{"id":"c1","name":"Not Sectioned","sortOrder":0}"#],
        );
        let tasks = backup_tasks(&[bundle], "UTC");
        assert_eq!(tasks.len(), 1);
        assert!(tasks[0].column.is_empty());
    }

    #[test]
    fn credentials_and_ledger_roundtrip() -> Result<()> {
        let store = Store::open_in_memory()?;
        assert!(store.ticktick_credentials()?.is_none());
        let credentials = TickTickCredentials {
            client_id: "id".into(),
            client_secret: "secret".into(),
            access_token: "access".into(),
            refresh_token: "refresh".into(),
            expires_at: 123,
        };
        store.set_ticktick_credentials(&credentials)?;
        assert_eq!(store.ticktick_credentials()?, Some(credentials));

        let mut imported = HashMap::new();
        let id = crate::model::Id::now_v7();
        imported.insert("tt-1".to_owned(), id);
        store.set_ticktick_imported(&imported)?;
        assert_eq!(store.ticktick_imported()?, imported);
        store.clear_ticktick_imports()?;
        assert!(store.ticktick_imported()?.is_empty());
        Ok(())
    }
}
