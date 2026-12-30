//! Undoable planner moves. A hard deadline is independent of the schedule.
//! Only the global Inbox destination may move tasks between projects.

use anyhow::{Context as _, Result};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::params;

use super::{DATE_FORMAT, SNOOZE_FORMAT, Store, TIME_FORMAT};
use crate::{Horizon, Id, Kind, ScheduleBucket, Task};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleTarget {
    /// Explicitly move the branch out of its project.
    Inbox,
    /// Remove the plan from this task only.
    Unscheduled,
    Day(NaiveDate),
    Horizon(Horizon),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Schedule {
    due_date: Option<NaiveDate>,
    due_time: Option<NaiveTime>,
    end_date: Option<NaiveDate>,
    end_time: Option<NaiveTime>,
    start_date: Option<NaiveDate>,
    bucket: ScheduleBucket,
    horizon: Option<Horizon>,
    snooze: Option<NaiveDateTime>,
}

impl From<&Task> for Schedule {
    fn from(task: &Task) -> Self {
        Self {
            due_date: task.due_date,
            due_time: task.due_time,
            end_date: task.end_date,
            end_time: task.end_time,
            start_date: task.start_date,
            bucket: task.schedule_bucket,
            horizon: task.horizon,
            snooze: task.snoozed_until,
        }
    }
}

impl Schedule {
    fn write(self, store: &Store, id: Id) -> Result<()> {
        store.conn.execute(
            "UPDATE tasks SET due_date = ?2, due_time = ?3, end_date = ?4, end_time = ?5,
                    start_date = ?6, schedule_bucket = ?7, horizon = ?8, snoozed_until = ?9
             WHERE id = ?1",
            params![
                id.to_string(),
                self.due_date.map(|d| d.format(DATE_FORMAT).to_string()),
                self.due_time.map(|t| t.format(TIME_FORMAT).to_string()),
                self.end_date.map(|d| d.format(DATE_FORMAT).to_string()),
                self.end_time.map(|t| t.format(TIME_FORMAT).to_string()),
                self.start_date.map(|d| d.format(DATE_FORMAT).to_string()),
                self.bucket.as_str(),
                self.horizon.map(|h| h.as_code()),
                self.snooze.map(|s| s.format(SNOOZE_FORMAT).to_string()),
            ],
        )?;
        Ok(())
    }
}

/// Only explicit moves to the global Inbox change placement. A different subtree,
/// parent or destination after sync must never be moved by a stale undo or redo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Placement {
    list: Option<Id>,
    section: Option<Id>,
    parent: Option<Id>,
    descendants: Vec<Id>,
}

impl Placement {
    fn read(store: &Store, task: &Task) -> Result<Self> {
        let mut descendants = store.descendants(task.id)?;
        descendants.sort_unstable();
        Ok(Self { list: task.list_id, section: task.section_id, parent: task.parent_id, descendants })
    }

    /// Whether the recorded placement can still be restored as it was.
    fn can_restore(&self, store: &Store) -> Result<bool> {
        if let Some(list) = self.list
            && !matches!(store.list_name_and_archived(list)?, Some((_, false)))
        {
            return Ok(false);
        }
        if let Some(id) = self.section
            && store
                .list_section(id)?
                .is_none_or(|section| section.list_id != self.list)
        {
            return Ok(false);
        }
        if let Some(parent_id) = self.parent {
            let Some(parent) = store.task(parent_id)? else {
                return Ok(false);
            };
            if parent.is_deleted()
                || parent.kind == Kind::Note
                || (parent.list_id, parent.section_id) != (self.list, self.section)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn restore(&self, store: &Store, id: Id) -> Result<()> {
        store.set_list(id, self.list)?;
        store.set_section(id, self.section)?;
        store.set_parent(id, self.parent)
    }
}

#[derive(Clone, Debug)]
struct MoveState {
    schedule: Schedule,
    placement: Option<Placement>,
}

impl MoveState {
    fn read(store: &Store, task: &Task, move_tree: bool) -> Result<Self> {
        Ok(Self {
            schedule: Schedule::from(task),
            placement: move_tree.then(|| Placement::read(store, task)).transpose()?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ScheduleChange {
    id: Id,
    before: MoveState,
    after: MoveState,
}

impl ScheduleChange {
    fn replace(&self, store: &Store, expected: &MoveState, next: &MoveState) -> Result<bool> {
        store.in_tx(|| {
            let Some(task) = store.task(self.id)? else { return Ok(false) };
            if task.is_deleted()
                || task.is_wont_do()
                || store.is_task_read_only(self.id)?
                || Schedule::from(&task) != expected.schedule
            {
                return Ok(false);
            }
            if let (Some(from), Some(to)) = (&expected.placement, &next.placement) {
                if Placement::read(store, &task)? != *from || !to.can_restore(store)? {
                    return Ok(false);
                }
                to.restore(store, self.id)?;
            }
            if next.schedule != expected.schedule {
                next.schedule.write(store, self.id)?;
            }
            Ok(true)
        })
    }

    pub fn undo(&self, store: &Store) -> Result<bool> {
        self.replace(store, &self.after, &self.before)
    }

    pub fn redo(&self, store: &Store) -> Result<bool> {
        self.replace(store, &self.before, &self.after)
    }
}

impl Store {
    /// Record the affected fields from the same revision as the write. A filtered
    /// drop is always schedule-only, even if the card belongs to a subproject.
    pub fn reschedule_task(&self, id: Id, target: ScheduleTarget) -> Result<Option<ScheduleChange>> {
        self.in_tx(|| {
            let Some(task) = self.task(id)? else { return Ok(None) };
            if task.is_wont_do() || self.is_task_read_only(id)? {
                return Ok(None);
            }
            let move_tree =
                target == ScheduleTarget::Inbox && (task.list_id.is_some() || task.section_id.is_some());
            let before = MoveState::read(self, &task, move_tree)?;
            match target {
                ScheduleTarget::Unscheduled | ScheduleTarget::Inbox => {
                    if before.schedule != Schedule::default() {
                        Schedule::default().write(self, id)?;
                    } else if !move_tree {
                        return Ok(None);
                    }
                    if move_tree {
                        self.set_list(id, None)?;
                        self.set_section(id, None)?;
                    }
                }
                ScheduleTarget::Day(day) if task.due_date != Some(day) || task.horizon.is_some() => {
                    self.move_dates(id, day)?;
                }
                ScheduleTarget::Horizon(h) if task.horizon != Some(h) => {
                    self.set_horizon(id, Some(h))?;
                }
                _ => return Ok(None),
            }
            let updated = self.task(id)?.context("task no longer exists")?;
            let after = MoveState::read(self, &updated, move_tree)?;
            Ok(Some(ScheduleChange { id, before, after }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TaskDraft;

    #[test]
    fn schedule_undo_restores_bucket_and_snooze_but_keeps_later_edits() -> Result<()> {
        let db = Store::open_in_memory()?;
        let date = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let id = db
            .create_task(
                TaskDraft {
                    title: "Draft".into(),
                    start_date: Some(date),
                    schedule_bucket: ScheduleBucket::Evening,
                    ..Default::default()
                },
                false,
            )?
            .id;
        let at = date.and_hms_opt(18, 15, 0).unwrap();
        db.snooze_task(id, at)?;
        let change = db.reschedule_task(id, ScheduleTarget::Unscheduled)?.unwrap();
        assert_eq!(Schedule::from(&db.task(id)?.unwrap()), Schedule::default());
        assert!(db.reschedule_task(id, ScheduleTarget::Unscheduled)?.is_none());
        db.set_title(id, "Other window")?;
        assert!(change.undo(&db)?);
        let restored = db.task(id)?.unwrap();
        assert_eq!(restored.title, "Other window");
        assert_eq!(restored.start_date, Some(date));
        assert_eq!(restored.schedule_bucket, ScheduleBucket::Evening);
        assert_eq!(restored.snoozed_until, Some(at));
        assert!(change.redo(&db)?);

        db.set_due(id, Some(date), None)?;
        assert!(!change.undo(&db)?);
        assert_eq!(db.task(id)?.unwrap().due_date, Some(date));
        Ok(())
    }

    #[test]
    fn global_inbox_move_restores_branch_and_refuses_an_updated_tree() -> Result<()> {
        let db = Store::open_in_memory()?;
        let list = db.create_list("House")?.id;
        let section = db.add_list_section(Some(list), "Rooms")?.id;
        let root = db.add_task("Paint")?.id;
        db.set_list(root, Some(list))?;
        db.set_section(root, Some(section))?;
        let child = db.add_subtask(root, "Prepare")?.id;
        let leaf = db.add_subtask(child, "Supplies")?.id;
        db.set_horizon(child, Some(Horizon::Life))?;
        let change = db.reschedule_task(child, ScheduleTarget::Inbox)?.unwrap();
        let check = |in_project: bool| -> Result<()> {
            let t = db.task(child)?.unwrap();
            assert_eq!(t.parent_id, in_project.then_some(root));
            assert_eq!(t.horizon, in_project.then_some(Horizon::Life));
            let sub = db.task(leaf)?.unwrap();
            assert_eq!(sub.parent_id, Some(child));
            for task in [t, sub] {
                assert_eq!(task.list_id, in_project.then_some(list));
                assert_eq!(task.section_id, in_project.then_some(section));
            }
            Ok(())
        };
        check(false)?;
        assert!(change.undo(&db)?);
        check(true)?;
        assert!(change.redo(&db)?);
        check(false)?;
        db.add_subtask(child, "New on peer")?;
        assert!(!change.undo(&db)?);
        check(false)
    }
}

#[cfg(test)]
mod archived_and_trashed_parent_tests {
    use super::*;

    #[test]
    fn reschedule_and_undo_redo_leave_archived_list_tasks_unchanged() -> Result<()> {
        let db = Store::open_in_memory()?;
        let list = db.create_list("Archive")?.id;
        let id = db.add_task("Plan")?.id;
        db.set_list(id, Some(list))?;
        let day = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let change = db.reschedule_task(id, ScheduleTarget::Day(day))?.expect("rescheduled");
        db.set_list_archived(list, true)?;
        let position = db.sync_position()?;

        assert!(db.reschedule_task(id, ScheduleTarget::Unscheduled)?.is_none());
        assert!(!change.undo(&db)?);
        assert_eq!(db.task(id)?.unwrap().due_date, Some(day));
        assert!(!change.redo(&db)?);
        assert_eq!(db.sync_position()?, position);

        db.set_list_archived(list, false)?;
        assert!(change.undo(&db)?);
        assert_eq!(db.task(id)?.unwrap().due_date, None);
        Ok(())
    }

    #[test]
    fn undo_of_inbox_move_returns_false_when_original_parent_is_trashed() -> Result<()> {
        let db = Store::open_in_memory()?;
        let list = db.create_list("House")?.id;
        let parent = db.add_task("Parent")?.id;
        db.set_list(parent, Some(list))?;
        let child = db.add_subtask(parent, "Child")?.id;
        let change = db.reschedule_task(child, ScheduleTarget::Inbox)?.expect("moved");
        assert_eq!(db.task(child)?.unwrap().list_id, None);
        db.delete_task(parent)?;
        let position = db.sync_position()?;

        assert!(!change.undo(&db)?);
        let after = db.task(child)?.unwrap();
        assert_eq!(after.list_id, None);
        assert_eq!(after.parent_id, None);
        assert_eq!(db.sync_position()?, position);
        Ok(())
    }

    #[test]
    fn undo_skips_a_deleted_list_or_missing_or_moved_section() -> Result<()> {
        for (delete_list, move_section) in [(true, false), (false, false), (false, true)] {
            let db = Store::open_in_memory()?;
            let list = db.create_list("Project")?.id;
            let section = db.add_list_section(Some(list), "Stage")?.id;
            let task = db.add_task("Task")?.id;
            db.set_list(task, Some(list))?;
            if !delete_list {
                db.set_section(task, Some(section))?;
            }
            let change = db.reschedule_task(task, ScheduleTarget::Inbox)?.unwrap();
            if delete_list {
                db.delete_list(list)?;
            } else if move_section {
                db.move_list_section(section, None)?;
            } else {
                db.delete_list_section(section)?;
            }
            let position = db.sync_position()?;
            assert!(!change.undo(&db)?);
            assert_eq!(db.sync_position()?, position);
            assert!(db.task(task)?.unwrap().list_id.is_none());
        }

        // A missing section is different from an existing section owned by Inbox.
        let db = Store::open_in_memory()?;
        let section = db.add_list_section(None, "Inbox stage")?.id;
        let task = db.add_task("Task")?.id;
        db.set_section(task, Some(section))?;
        let change = db.reschedule_task(task, ScheduleTarget::Inbox)?.unwrap();
        assert!(change.undo(&db)?);
        assert_eq!(db.task(task)?.unwrap().section_id, Some(section));
        assert!(change.redo(&db)?);
        db.delete_list_section(section)?;
        assert!(!change.undo(&db)?);
        Ok(())
    }
}
