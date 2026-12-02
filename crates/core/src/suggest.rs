//! Today's "Suggested Tasks", as the original's light bulb offers them: open tasks not planned
//! for today, the recently added ones and the ones left unfinished for long.

use chrono::{DateTime, Duration, Local, NaiveDate};

use crate::model::Task;

/// How many days a task stays "recently added", from how many it is "long unfinished",
/// and how many days ahead approaching deadlines are surfaced.
const RECENT_DAYS: i64 = 3;
const LONG_DAYS: i64 = 7;
const DEADLINE_WINDOW_DAYS: i64 = 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestions {
    /// Unplanned open tasks whose hard deadline is within the next week (earliest first).
    pub approaching_deadline: Vec<Task>,
    /// Newest first.
    pub recent: Vec<Task>,
    /// Oldest first.
    pub long_unfinished: Vec<Task>,
}

/// The day a task was added, in local time.
pub fn created_day(task: &Task) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(task.created_at).map(|t| t.with_timezone(&Local).date_naive())
}

/// Open top-level tasks (not notes) that are not planned by today: approaching deadlines first,
/// then recently added ones, and ones left unfinished for a week or more.
pub fn suggestions(tasks: &[Task], today: NaiveDate) -> Suggestions {
    let candidates = tasks.iter().filter(|t| {
        !t.is_closed()
            && !t.is_deleted()
            && t.parent_id.is_none()
            && t.kind == crate::model::Kind::Task
            && t.due_date.is_none_or(|d| d > today)
    });
    let deadline_horizon = today + Duration::days(DEADLINE_WINDOW_DAYS);
    let mut out = Suggestions::default();
    for task in candidates {
        if task.deadline.is_some_and(|dl| dl <= deadline_horizon) {
            out.approaching_deadline.push(task.clone());
            continue;
        }
        let Some(day) = created_day(task) else { continue };
        let age = (today - day).num_days();
        if age < RECENT_DAYS {
            out.recent.push(task.clone());
        } else if age >= LONG_DAYS {
            out.long_unfinished.push(task.clone());
        }
    }
    out.approaching_deadline.sort_by_key(|t| {
        (
            t.deadline,
            std::cmp::Reverse(t.priority),
            t.created_at,
        )
    });
    out.recent.sort_by_key(|t| std::cmp::Reverse(t.created_at));
    out.long_unfinished.sort_by_key(|t| t.created_at);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn recent_and_long_unfinished() -> anyhow::Result<()> {
        let store = Store::open_in_memory()?;
        let today = Local::now().date_naive();
        let fresh = store.add_task("Fresh")?;
        let planned = store.add_task("Planned")?;
        store.set_due(planned.id, Some(today), None)?;
        let mut tasks = store.tasks()?;
        // An old task, made old by its creation time.
        let mut old = tasks.iter().find(|t| t.id == fresh.id).unwrap().clone();
        old.title = "Old".into();
        old.id = uuid::Uuid::now_v7();
        old.created_at -= 10 * 24 * 3600 * 1000;
        tasks.push(old);
        let s = suggestions(&tasks, today);
        assert_eq!(s.recent.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Fresh"], "planned for today is left out");
        assert_eq!(s.long_unfinished.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Old"]);
        Ok(())
    }

    #[test]
    fn approaching_deadline_surfaces_unplanned_urgent_tasks_first() -> anyhow::Result<()> {
        let store = Store::open_in_memory()?;
        let today = Local::now().date_naive();
        let soon = store.add_task("Deadline in 2d")?;
        store.set_deadline(soon.id, Some(today + chrono::Duration::days(2)))?;
        let sooner = store.add_task("Deadline tomorrow")?;
        store.set_deadline(sooner.id, Some(today + chrono::Duration::days(1)))?;
        let far = store.add_task("Deadline in 20d")?;
        store.set_deadline(far.id, Some(today + chrono::Duration::days(20)))?;
        let planned = store.add_task("Already planned")?;
        store.set_due(planned.id, Some(today), None)?;
        store.set_deadline(planned.id, Some(today + chrono::Duration::days(2)))?;

        let s = suggestions(&store.tasks()?, today);
        assert_eq!(
            s.approaching_deadline.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["Deadline tomorrow", "Deadline in 2d"],
            "unplanned deadlines within 7d are sorted earliest-first"
        );
        assert!(
            !s.recent.iter().any(|t| t.id == soon.id || t.id == sooner.id),
            "approaching deadlines are not duplicated in recent"
        );
        Ok(())
    }
}
