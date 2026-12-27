use std::collections::HashMap;

use fern_core::{Id, Priority, Task};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TaskSummary {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub kind: &'static str,
    pub notes: String,
    pub status: &'static str,
    pub completed: bool,
    pub priority: Priority,
    pub list_id: Option<String>,
    pub list_name: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub end_date: Option<String>,
    pub deadline: Option<String>,
    pub repeat: Option<String>,
    pub tags: Vec<String>,
    pub location: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub modified_at: Option<i64>,
}

impl TaskSummary {
    pub fn from_task(task: &Task, list_names: &HashMap<Id, String>) -> Self {
        let status = if task.is_wont_do() {
            "wont_do"
        } else if task.is_completed() {
            "completed"
        } else if task.is_in_progress() {
            "in_progress"
        } else {
            "open"
        };
        Self {
            id: task.id.to_string(),
            parent_id: task.parent_id.map(|id| id.to_string()),
            title: task.title.clone(),
            kind: task.kind.as_str(),
            notes: task.notes.clone(),
            status,
            completed: task.is_completed(),
            priority: task.priority,
            list_id: task.list_id.map(|id| id.to_string()),
            list_name: task.list_id.and_then(|id| list_names.get(&id).cloned()),
            due_date: task.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
            due_time: task.due_time.map(|t| t.format("%H:%M").to_string()),
            end_date: task.end_date.map(|d| d.format("%Y-%m-%d").to_string()),
            deadline: task.deadline.map(|d| d.format("%Y-%m-%d").to_string()),
            repeat: task.repeat.as_ref().map(ToString::to_string),
            tags: task.tags.clone(),
            location: task.location.clone(),
            created_at: task.created_at,
            completed_at: task.completed_at,
            modified_at: task.modified_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListSummary {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub parent_id: Option<String>,
    pub archived: bool,
    pub open_count: usize,
    pub total_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagSummary {
    pub name: String,
    pub open_count: usize,
    pub total_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DoneResult {
    pub id: String,
    pub title: String,
    pub completed: bool,
    pub already_completed: bool,
    pub repeated: bool,
    pub completed_copy_id: Option<String>,
    pub next_due_date: Option<String>,
    pub task: TaskSummary,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeleteResult {
    pub id: String,
    pub title: String,
    pub kind: &'static str,
    pub trashed: bool,
    pub deleted_at: Option<i64>,
}

pub const JSON_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VersionInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub json_schema: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ErrorOutput {
    pub error: ErrorBody,
    pub json_schema: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
    pub message: String,
    pub details: serde_json::Value,
}
