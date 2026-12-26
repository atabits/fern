use std::io::Write;

use fern_core::Priority;

use crate::dto::{ErrorBody, ErrorOutput, JSON_SCHEMA_VERSION, TaskSummary};
use crate::error::CliError;
use crate::exec::Output;

pub(crate) const MIN_DISPLAY_PREFIX_LEN: usize = 8;

/// Finds a compact unique prefix even when UUIDv7 IDs share a timestamp.
pub(crate) fn unique_display_prefix_len(ids: &[impl AsRef<str>]) -> usize {
    let Some(max_len) = ids.iter().map(|id| id.as_ref().len()).max() else {
        return MIN_DISPLAY_PREFIX_LEN;
    };
    let mut len = MIN_DISPLAY_PREFIX_LEN.min(max_len);
    while len < max_len {
        let mut seen = std::collections::HashSet::with_capacity(ids.len());
        let all_unique = ids.iter().all(|id| {
            let id = id.as_ref();
            seen.insert(&id[..len.min(id.len())])
        });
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

fn write_task_summary(label: &str, summary: &TaskSummary, json: bool, out: &mut impl Write) -> Result<(), CliError> {
    if json {
        serde_json::to_writer_pretty(&mut *out, summary)?;
        writeln!(out)?;
    } else {
        writeln!(out, "{label} {}", format_task_line(summary, summary.id.len()))?;
    }
    Ok(())
}

pub fn write_output(output: &Output, json: bool, out: &mut impl Write) -> Result<(), CliError> {
    match output {
        Output::Help(usage) => {
            writeln!(out, "{usage}")?;
        }
        Output::Version(info) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, info)?;
                writeln!(out)?;
            } else {
                writeln!(out, "fern-cli {}", env!("CARGO_PKG_VERSION"))?;
            }
        }
        Output::Added(summary) => {
            write_task_summary("Added", summary, json, out)?;
        }
        Output::Updated(summary) => {
            write_task_summary("Updated", summary, json, out)?;
        }
        Output::Shown(summary) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, summary)?;
                writeln!(out)?;
            } else {
                writeln!(out, "{}", format_task_line(summary, summary.id.len()))?;
                if !summary.notes.is_empty() {
                    writeln!(out)?;
                    let notes = summary.notes.trim_end_matches('\n');
                    writeln!(out, "{notes}")?;
                }
            }
        }
        Output::Done(result) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, result)?;
                writeln!(out)?;
            } else if result.already_completed {
                writeln!(out, "Already completed {}  {}", result.id, result.title)?;
            } else if let Some(next_due) = result.next_due_date.as_deref() {
                writeln!(
                    out,
                    "Completed {}  {} (next due: {next_due})",
                    result.id, result.title
                )?;
            } else {
                writeln!(out, "Completed {}  {}", result.id, result.title)?;
            }
        }
        Output::Deleted(result) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, result)?;
                writeln!(out)?;
            } else {
                writeln!(out, "Moved to Trash {}  {}", result.id, result.title)?;
            }
        }
        Output::Items { items, short_id_len } => {
            if json {
                serde_json::to_writer_pretty(&mut *out, items)?;
                writeln!(out)?;
            } else if items.is_empty() {
                writeln!(out, "No tasks.")?;
            } else {
                for task in items {
                    writeln!(out, "{}", format_task_line(task, *short_id_len))?;
                }
            }
        }
        Output::Lists(lists) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, lists)?;
                writeln!(out)?;
            } else if lists.is_empty() {
                writeln!(out, "No lists.")?;
            } else {
                let ids: Vec<_> = lists.iter().map(|list| list.id.as_str()).collect();
                let len = unique_display_prefix_len(&ids);
                for list in lists {
                    let short_id = &list.id[..len.min(list.id.len())];
                    let path = list.path.replace(['\r', '\n'], " ");
                    let marker = if list.archived { "  [archived]" } else { "" };
                    writeln!(
                        out,
                        "{short_id}  {path}  {}  {} open, {} total{marker}",
                        list.kind, list.open_count, list.total_count
                    )?;
                }
            }
        }
        Output::Tags(tags) => {
            if json {
                serde_json::to_writer_pretty(&mut *out, tags)?;
                writeln!(out)?;
            } else if tags.is_empty() {
                writeln!(out, "No tags.")?;
            } else {
                for tag in tags {
                    let name = tag.name.replace(['\r', '\n'], " ");
                    writeln!(
                        out,
                        "#{name}  {} open, {} total",
                        tag.open_count, tag.total_count
                    )?;
                }
            }
        }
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
