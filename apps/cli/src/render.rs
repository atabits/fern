use std::io::Write;

use anyhow::Context as _;
use fern_core::{Priority, Store};

use crate::dto::{ErrorBody, ErrorOutput, JSON_SCHEMA_VERSION, TaskSummary};
use crate::error::CliError;

/// Computes a compact display ID prefix (at least 8 chars) that uniquely distinguishes every task
/// in `tasks` even when multiple UUIDv7 IDs share the same millisecond timestamp prefix.
fn unique_display_prefix_len(ids: &[String]) -> usize {
    const MIN_PREFIX: usize = 8;
    let Some(max_len) = ids.iter().map(String::len).max() else {
        return MIN_PREFIX;
    };
    let mut len = MIN_PREFIX.min(max_len);
    while len < max_len {
        let mut seen = std::collections::HashSet::with_capacity(ids.len());
        let all_unique = ids.iter().all(|id| seen.insert(&id[..len.min(id.len())]));
        if all_unique {
            break;
        }
        len = (len + 4).min(max_len);
    }
    len
}

pub fn write_error(err: &CliError, json: bool, out: &mut impl Write) -> std::io::Result<()> {
    if json {
        let payload = ErrorOutput {
            error: ErrorBody {
                code: err.code(),
                message: err.message(),
                details: err.details(),
            },
            json_schema: JSON_SCHEMA_VERSION,
        };
        serde_json::to_writer(&mut *out, &payload)
            .map_err(std::io::Error::other)?;
        writeln!(out)?;
        return Ok(());
    }
    writeln!(out, "error: {err}")
}

pub(crate) fn format_task_line(task: &TaskSummary, prefix_len: usize) -> String {
    let check = match task.kind {
        "note" => "[n]",
        _ => match task.status {
            "completed" => "[x]",
            "wont_do" => "[-]",
            "in_progress" => "[~]",
            _ => "[ ]",
        },
    };
    let short_id = &task.id[..prefix_len.min(task.id.len())];
    let mut parts = vec![format!("{check} {short_id}  {}", task.title)];
    match task.priority {
        Priority::High => parts.push("!high".to_owned()),
        Priority::Medium => parts.push("!med".to_owned()),
        Priority::Low => parts.push("!low".to_owned()),
        Priority::None => {}
    }
    if let Some(list) = &task.list_name {
        parts.push(format!("^{list}"));
    }
    if let Some(due) = &task.due_date {
        match &task.due_time {
            Some(time) => parts.push(format!("due:{due} {time}")),
            None => parts.push(format!("due:{due}")),
        }
    }
    if let Some(dl) = &task.deadline {
        parts.push(format!("deadline:{dl}"));
    }
    for tag in &task.tags {
        parts.push(format!("#{tag}"));
    }
    parts.join("  ")
}

pub(crate) fn write_tasks_output(store: Option<&Store>, tasks: &[TaskSummary], json: bool, out: &mut impl Write) -> Result<(), CliError> {
    if json {
        serde_json::to_writer_pretty(&mut *out, tasks)?;
        writeln!(out)?;
        return Ok(());
    }
    if tasks.is_empty() {
        writeln!(out, "No tasks.")?;
        return Ok(());
    }
    // Filtering or limiting the result cannot narrow the namespace used by `done`.
    let ids: Vec<String> = store.context("missing task store")?.non_deleted_task_ids()?
        .into_iter().map(|id| id.to_string()).collect();
    let prefix_len = unique_display_prefix_len(&ids);
    for task in tasks {
        writeln!(out, "{}", format_task_line(task, prefix_len))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_display_prefix_expands_when_uuidv7_timestamps_collide() {
        let ids = vec![
            "019b1234-5678-7000-8000-000000000001".to_owned(),
            "019b1234-5678-7001-8000-000000000002".to_owned(),
        ];
        let len = unique_display_prefix_len(&ids);
        assert!(len >= 18);
        assert_ne!(&ids[0][..len], &ids[1][..len]);
    }
}
