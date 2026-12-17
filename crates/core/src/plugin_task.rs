//! Stable task JSON shared by the QuickJS API and desktop interception hooks.
//! Keep JS names and optional fields independent of SQLite and sync wire formats.
use std::str::FromStr as _;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use chrono::{NaiveDate, NaiveTime, Timelike as _};

use crate::{Horizon, Id, Kind, Priority, Recurrence, ScheduleBucket, Task, TaskDraft};

/// The optional parent is resolved by the store in the same transaction as creation.
pub fn parent_id(input: &serde_json::Value) -> Result<Option<Id>> {
    match input.get("parentId") {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(raw)) if raw.trim().is_empty() => Ok(None),
        Some(serde_json::Value::String(raw)) => Ok(Some(raw.trim().parse().context("invalid parentId")?)),
        Some(_) => bail!("invalid parentId"),
    }
}

pub fn task_to_json(task: &Task) -> serde_json::Value {
    let bucket = match task.schedule_bucket {
        ScheduleBucket::None => "none",
        ScheduleBucket::Evening => "evening",
        ScheduleBucket::Someday => "someday",
    };
    serde_json::json!({
        "id": task.id.to_string(),
        "title": task.title,
        "notes": task.notes,
        "listId": task.list_id.map(|i| i.to_string()),
        "parentId": task.parent_id.map(|i| i.to_string()),
        "sectionId": task.section_id.map(|i| i.to_string()),
        "kind": task.kind.as_str(),
        "priority": match task.priority {
            Priority::None => "none",
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
        },
        "dueDate": task.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
        "dueTime": task.due_time.map(|t| t.format("%H:%M").to_string()),
        "deadline": task.deadline.map(|d| d.format("%Y-%m-%d").to_string()),
        "endDate": task.end_date.map(|d| d.format("%Y-%m-%d").to_string()),
        "endTime": task.end_time.map(|t| t.format("%H:%M").to_string()),
        "startDate": task.start_date.map(|d| d.format("%Y-%m-%d").to_string()),
        "scheduleBucket": bucket,
        "horizon": task.horizon.map(|h| h.as_code()),
        "repeat": task.repeat.as_ref().map(ToString::to_string),
        "tags": task.tags,
        "checklist": task.checklist.map(|(done, total)| serde_json::json!({ "done": done, "total": total })),
        "completed": task.is_completed(),
        "completedAt": task.completed_at,
        "deletedAt": task.deleted_at,
        "wontDoAt": task.wont_do_at,
        "inProgressAt": task.in_progress_at,
        "pinnedAt": task.pinned_at,
        "createdAt": task.created_at,
        "modifiedAt": task.modified_at,
        "location": task.location,
        "timezone": task.timezone,
        "isFloating": task.is_floating,
        "constantReminder": task.constant_reminder,
        "reminders": task.reminders,
    })
}

/// Serializes a [`TaskDraft`] + `top` insertion hint into the canonical JSON shape expected by
/// `beforeTaskCreate` plugin hooks.
pub fn draft_to_json(draft: &TaskDraft, top: bool) -> serde_json::Value {
    let priority = match draft.priority {
        Priority::None => "none",
        Priority::Low => "low",
        Priority::Medium => "medium",
        Priority::High => "high",
    };
    let bucket = match draft.schedule_bucket {
        ScheduleBucket::None => "none",
        ScheduleBucket::Evening => "evening",
        ScheduleBucket::Someday => "someday",
    };
    let mut obj = serde_json::Map::new();
    obj.insert("title".to_owned(), serde_json::Value::String(draft.title.clone()));
    if !draft.notes.is_empty() {
        obj.insert("notes".to_owned(), serde_json::Value::String(draft.notes.clone()));
    }
    obj.insert(
        "kind".to_owned(),
        serde_json::Value::String(draft.kind.as_str().to_owned()),
    );
    obj.insert("priority".to_owned(), serde_json::Value::String(priority.to_owned()));
    obj.insert(
        "scheduleBucket".to_owned(),
        serde_json::Value::String(bucket.to_owned()),
    );
    obj.insert("top".to_owned(), serde_json::Value::Bool(top));
    if let Some(id) = draft.list_id {
        obj.insert("listId".to_owned(), serde_json::Value::String(id.to_string()));
    }
    if let Some(id) = draft.section_id {
        obj.insert("sectionId".to_owned(), serde_json::Value::String(id.to_string()));
    }
    if let Some(d) = draft.due_date {
        obj.insert(
            "dueDate".to_owned(),
            serde_json::Value::String(d.format("%Y-%m-%d").to_string()),
        );
    }
    if let Some(t) = draft.due_time {
        obj.insert(
            "dueTime".to_owned(),
            serde_json::Value::String(format!("{:02}:{:02}", t.hour(), t.minute())),
        );
    }
    if let Some(d) = draft.deadline {
        obj.insert(
            "deadline".to_owned(),
            serde_json::Value::String(d.format("%Y-%m-%d").to_string()),
        );
    }
    if let Some(d) = draft.end_date {
        obj.insert(
            "endDate".to_owned(),
            serde_json::Value::String(d.format("%Y-%m-%d").to_string()),
        );
    }
    if let Some(t) = draft.end_time {
        obj.insert(
            "endTime".to_owned(),
            serde_json::Value::String(format!("{:02}:{:02}", t.hour(), t.minute())),
        );
    }
    if let Some(d) = draft.start_date {
        obj.insert(
            "startDate".to_owned(),
            serde_json::Value::String(d.format("%Y-%m-%d").to_string()),
        );
    }
    if let Some(h) = draft.horizon {
        obj.insert("horizon".to_owned(), serde_json::Value::String(h.as_code()));
    }
    if let Some(rep) = &draft.repeat {
        obj.insert("repeat".to_owned(), serde_json::Value::String(rep.to_string()));
    }
    if !draft.reminders.is_empty() {
        obj.insert(
            "reminders".to_owned(),
            serde_json::Value::Array(draft.reminders.iter().copied().map(serde_json::Value::from).collect()),
        );
    }
    if !draft.tags.is_empty() {
        obj.insert(
            "tags".to_owned(),
            serde_json::Value::Array(draft.tags.iter().cloned().map(serde_json::Value::String).collect()),
        );
    }
    if !draft.checklist.is_empty() {
        obj.insert(
            "checklist".to_owned(),
            serde_json::Value::Array(
                draft
                    .checklist
                    .iter()
                    .map(|(title, completed)| serde_json::json!({ "title": title, "completed": completed }))
                    .collect(),
            ),
        );
    }
    if let Some(loc) = &draft.location {
        obj.insert("location".to_owned(), serde_json::Value::String(loc.clone()));
    }
    if let Some(tz) = &draft.timezone {
        obj.insert("timezone".to_owned(), serde_json::Value::String(tz.clone()));
    }
    if draft.is_floating {
        obj.insert("isFloating".to_owned(), serde_json::Value::Bool(true));
    }
    if draft.constant_reminder {
        obj.insert("constantReminder".to_owned(), serde_json::Value::Bool(true));
    }
    serde_json::Value::Object(obj)
}

pub fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .with_context(|| format!("invalid date {s:?}, expected YYYY-MM-DD"))
}

pub fn parse_time(s: &str) -> Result<NaiveTime> {
    let trimmed = s.trim();
    NaiveTime::parse_from_str(trimmed, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(trimmed, "%H:%M:%S"))
        .with_context(|| format!("invalid time {s:?}, expected HH:MM"))
}

fn parse_hook_priority(v: &serde_json::Value) -> Result<Priority> {
    if let Some(s) = v.as_str() {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "" => Ok(Priority::None),
            "low" => Ok(Priority::Low),
            "medium" | "med" => Ok(Priority::Medium),
            "high" => Ok(Priority::High),
            other => bail!("invalid priority {other:?}"),
        }
    } else if let Some(n) = v.as_i64() {
        Ok(Priority::from_i64(n))
    } else {
        bail!("priority must be a string or integer")
    }
}

/// Preserve the original JS API's fallback for numeric values outside of
/// signed integers. Interception hooks have always rejected those payloads.
pub fn parse_api_priority(value: &serde_json::Value) -> Result<Priority> {
    match value {
        serde_json::Value::Number(n) => Ok(Priority::from_i64(n.as_i64().unwrap_or(0))),
        _ => parse_hook_priority(value),
    }
}

pub fn parse_schedule_bucket(value: &str) -> Result<ScheduleBucket> {
    match value.trim().to_ascii_lowercase().as_str() {
        "none" | "" => Ok(ScheduleBucket::None),
        "evening" => Ok(ScheduleBucket::Evening),
        "someday" => Ok(ScheduleBucket::Someday),
        other => bail!("invalid scheduleBucket {other:?}"),
    }
}

pub fn parse_api_draft(input: &serde_json::Value) -> Result<(TaskDraft, bool)> {
    decode_draft(input, true, parse_api_priority)
}

/// Parse a plugin-modified `beforeTaskCreate` payload, preserving the placement
/// selected by the user when the plugin omits `top`.
pub fn parse_draft(input: &serde_json::Value, default_top: bool) -> Result<(TaskDraft, bool)> {
    decode_draft(input, default_top, parse_hook_priority)
}

fn decode_draft(
    input: &serde_json::Value,
    default_top: bool,
    priority: fn(&serde_json::Value) -> Result<Priority>,
) -> Result<(TaskDraft, bool)> {
    if let Some(title) = input.as_str() {
        let trimmed = title.trim();
        ensure!(!trimmed.is_empty(), "task title must not be empty");
        return Ok((
            TaskDraft {
                title: trimmed.to_owned(),
                ..Default::default()
            },
            default_top,
        ));
    }
    let obj = input.as_object().context("task draft must be a string or object")?;
    let title = obj
        .get("title")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("task title must not be empty")?
        .to_owned();

    let mut draft = TaskDraft {
        title,
        ..Default::default()
    };
    if let Some(notes) = obj.get("notes").and_then(serde_json::Value::as_str) {
        draft.notes = notes.to_owned();
    }
    if let Some(list_id) = obj.get("listId").and_then(serde_json::Value::as_str)
        && !list_id.trim().is_empty()
    {
        draft.list_id = Some(
            list_id
                .trim()
                .parse::<Id>()
                .with_context(|| format!("invalid listId {list_id:?}"))?,
        );
    }
    if let Some(section_id) = obj.get("sectionId").and_then(serde_json::Value::as_str)
        && !section_id.trim().is_empty()
    {
        draft.section_id = Some(
            section_id
                .trim()
                .parse::<Id>()
                .with_context(|| format!("invalid sectionId {section_id:?}"))?,
        );
    }
    if let Some(kind) = obj.get("kind").and_then(serde_json::Value::as_str) {
        draft.kind = Kind::parse(kind);
    }
    if let Some(prio) = obj.get("priority")
        && !prio.is_null()
    {
        draft.priority = priority(prio)?;
    }
    if let Some(d) = obj.get("dueDate").and_then(serde_json::Value::as_str)
        && !d.trim().is_empty()
    {
        draft.due_date = Some(parse_date(d)?);
    }
    if let Some(t) = obj.get("dueTime").and_then(serde_json::Value::as_str)
        && !t.trim().is_empty()
    {
        draft.due_time = Some(parse_time(t)?);
    }
    if let Some(d) = obj.get("deadline").and_then(serde_json::Value::as_str)
        && !d.trim().is_empty()
    {
        draft.deadline = Some(parse_date(d)?);
    }
    if let Some(d) = obj.get("endDate").and_then(serde_json::Value::as_str)
        && !d.trim().is_empty()
    {
        draft.end_date = Some(parse_date(d)?);
    }
    if let Some(t) = obj.get("endTime").and_then(serde_json::Value::as_str)
        && !t.trim().is_empty()
    {
        draft.end_time = Some(parse_time(t)?);
    }
    if let Some(d) = obj.get("startDate").and_then(serde_json::Value::as_str)
        && !d.trim().is_empty()
    {
        draft.start_date = Some(parse_date(d)?);
    }
    if let Some(b) = obj.get("scheduleBucket").and_then(serde_json::Value::as_str) {
        draft.schedule_bucket = parse_schedule_bucket(b)?;
    }
    if let Some(h_val) = obj.get("horizon") {
        match h_val {
            serde_json::Value::Null => {}
            serde_json::Value::String(s) if s.trim().is_empty() => {}
            serde_json::Value::String(s) => {
                draft.horizon = Some(Horizon::parse(s).with_context(|| format!("invalid horizon {s:?}"))?);
            }
            _ => bail!("invalid horizon"),
        }
    }
    if let Some(rep) = obj.get("repeat").and_then(serde_json::Value::as_str)
        && !rep.trim().is_empty()
    {
        draft.repeat = Some(Recurrence::from_str(rep).map_err(|e| anyhow!("invalid repeat rule: {e}"))?);
    }
    if let Some(tags) = obj.get("tags").and_then(serde_json::Value::as_array) {
        draft.tags = tags
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    if let Some(checklist) = obj.get("checklist").and_then(serde_json::Value::as_array) {
        for item in checklist {
            if let Some(text) = item.as_str() {
                draft.checklist.push((text.to_owned(), false));
            } else if let Some(item_obj) = item.as_object()
                && let Some(title) = item_obj.get("title").and_then(serde_json::Value::as_str)
            {
                let done = item_obj
                    .get("completed")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                draft.checklist.push((title.to_owned(), done));
            }
        }
    }
    if let Some(loc) = obj.get("location").and_then(serde_json::Value::as_str) {
        draft.location = Some(loc.to_owned());
    }
    if let Some(tz) = obj.get("timezone").and_then(serde_json::Value::as_str) {
        draft.timezone = Some(tz.to_owned());
    }
    if let Some(fl) = obj.get("isFloating").and_then(serde_json::Value::as_bool) {
        draft.is_floating = fl;
    }
    if let Some(cr) = obj.get("constantReminder").and_then(serde_json::Value::as_bool) {
        draft.constant_reminder = cr;
    }
    if let Some(rems) = obj.get("reminders").and_then(serde_json::Value::as_array) {
        draft.reminders = rems.iter().filter_map(serde_json::Value::as_i64).collect();
    }
    let top = obj
        .get("top")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(default_top);
    Ok((draft, top))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plugin_create_and_hook_payloads_round_trip_the_same_schedule_and_parent() -> Result<()> {
        let parent = Id::now_v7();
        let mut payload = json!({
            "title": "Call",
            "parentId": parent.to_string(),
            "top": false,
            "dueDate": "2026-10-19",
            "dueTime": "09:30",
            "endTime": "10:00",
            "deadline": "2026-10-25",
            "repeat": "FREQ=DAILY;INTERVAL=1",
            "checklist": [{"title":"Brief","completed":true}],
            "reminders": [0, 15],
            "tags": ["work"],
            "priority": "high",
        });
        let (api, top) = parse_api_draft(&payload)?;
        assert!(!top);
        assert_eq!(parent_id(&payload)?, Some(parent));
        let encoded = draft_to_json(&api, top);
        let (hook, hook_top) = parse_draft(&encoded, true)?;
        assert_eq!(draft_to_json(&hook, hook_top), encoded);
        assert_eq!(hook.due_date, NaiveDate::from_ymd_opt(2026, 10, 19));
        assert_eq!(hook.deadline, NaiveDate::from_ymd_opt(2026, 10, 25));
        assert!(hook.repeat.is_some());
        assert_eq!(hook.checklist, [("Brief".to_owned(), true)]);
        payload["parentId"] = json!(null);
        assert_eq!(parent_id(&payload)?, None);
        payload["parentId"] = json!(42);
        assert!(parent_id(&payload).is_err());
        payload["parentId"] = json!("invalid");
        assert!(parent_id(&payload).is_err());
        Ok(())
    }

    #[test]
    fn legacy_defaults_are_specific_to_the_calling_api() -> Result<()> {
        let numeric = json!({"title":"Legacy", "priority": 1.5});
        assert_eq!(parse_api_draft(&numeric)?.0.priority, Priority::None);
        assert!(parse_draft(&numeric, true).is_err());
        assert!(parse_api_draft(&json!("Plain text"))?.1);
        assert!(!parse_draft(&json!("Plain text"), false)?.1);
        Ok(())
    }
}
