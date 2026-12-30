//! "Undo" after completing or deleting a task: what to revert and how.

use anyhow::Result;
use chrono::NaiveDate;
use fern_core::{Horizon, Id, List, Store, Task};

/// A project's parent and neighboring active siblings, used to restore exact sibling order on Undo/Redo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectSlot {
    pub parent: Option<Id>,
    /// Active sibling that immediately preceded this project under `parent`.
    pub after_sibling: Option<Id>,
    /// Active sibling that immediately followed this project under `parent`.
    pub before_sibling: Option<Id>,
}

impl ProjectSlot {
    /// Captures `id`'s current parent and neighboring active siblings in `lists`.
    pub fn of(lists: &[List], id: Id) -> Option<Self> {
        let list = lists.iter().find(|l| l.id == id)?;
        let parent = list.parent_id;
        let siblings: Vec<Id> = lists
            .iter()
            .filter(|l| !l.archived && l.parent_id == parent)
            .map(|l| l.id)
            .collect();
        let pos = siblings.iter().position(|&s| s == id);
        let after_sibling = pos.and_then(|i| i.checked_sub(1)).map(|i| siblings[i]);
        let before_sibling = pos.and_then(|i| siblings.get(i + 1).copied());
        Some(Self { parent, after_sibling, before_sibling })
    }

    /// Resolves the best `(target_sibling, after)` anchor against the current `lists` snapshot.
    fn resolve_anchor(&self, lists: &[List], id: Id) -> Option<(Id, bool)> {
        let is_active_sibling = |sid: Id| {
            sid != id
                && lists
                    .iter()
                    .any(|l| l.id == sid && !l.archived && l.parent_id == self.parent)
        };
        if let Some(next) = self.before_sibling.filter(|&sid| is_active_sibling(sid)) {
            return Some((next, false));
        }
        if let Some(prev) = self.after_sibling.filter(|&sid| is_active_sibling(sid)) {
            return Some((prev, true));
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoAction {
    /// The task was completed, along with any open subtasks completed in the same cascade.
    Reopen { id: Id, cascaded: Vec<Id> },
    /// The task went to the trash.
    Restore(Id),
    /// A repeating task was completed: its completed copy goes and its dates/horizon/deadline/state come back.
    ReopenRepeat {
        id: Id,
        copy: Id,
        completion: Box<fern_core::store::RepeatCompletion>,
    },
    /// A task's horizon assignment changed (e.g., rollover or drag-and-drop).
    RestoreHorizon {
        id: Id,
        before: Option<Horizon>,
        after: Option<Horizon>,
    },
    /// A task's hard deadline changed.
    RestoreDeadline {
        id: Id,
        before: Option<NaiveDate>,
        after: Option<NaiveDate>,
    },
    /// A completed task's completion timestamp changed.
    RestoreCompletedAt {
        id: Id,
        before: i64,
        after: i64,
    },
    /// A project was reparented (e.g. indented, outdented, or dragged in the tree).
    RestoreProjectParent {
        id: Id,
        before: ProjectSlot,
        after: ProjectSlot,
    },
    /// A project's description (`notes`) changed.
    RestoreProjectNotes {
        id: Id,
        before: String,
        after: String,
    },
}

impl UndoAction {
    /// False means the action was stale and must not enter the redo history.
    pub fn apply(&self, store: &Store) -> Result<bool> {
        match self {
            Self::Reopen { id, cascaded } => {
                let mut ids = Vec::with_capacity(1 + cascaded.len());
                ids.push(*id);
                ids.extend_from_slice(cascaded);
                store.reopen_tasks(&ids)
            }
            Self::Restore(id) => store.restore_task(*id),
            Self::ReopenRepeat { completion, .. } => return completion.undo(store),
            Self::RestoreHorizon { id, before, .. } => {
                let Some(task) = store.task(*id)? else {
                    return Ok(false);
                };
                if task.is_deleted() {
                    return Ok(false);
                }
                store.set_horizon(*id, *before)
            }
            Self::RestoreDeadline { id, before, .. } => {
                let Some(task) = store.task(*id)? else {
                    return Ok(false);
                };
                if task.is_deleted() {
                    return Ok(false);
                }
                store.set_deadline(*id, *before)
            }
            Self::RestoreCompletedAt { id, before, .. } => {
                let Some(task) = store.task(*id)? else {
                    return Ok(false);
                };
                if task.is_deleted() || !task.is_completed() {
                    return Ok(false);
                }
                store.set_completed_at(*id, *before)
            }
            Self::RestoreProjectParent { id, before, .. } => {
                let lists = store.lists()?;
                if !lists.iter().any(|l| l.id == *id) {
                    return Ok(false);
                }
                if let Some(pid) = before.parent
                    && !lists.iter().any(|l| l.id == pid)
                {
                    return Ok(false);
                }
                if fern_core::ListTree::build(&lists).would_cycle(*id, before.parent) {
                    return Ok(false);
                }
                let anchor = before.resolve_anchor(&lists, *id);
                store.move_list_in_tree(*id, before.parent, anchor)
            }
            Self::RestoreProjectNotes { id, before, .. } => {
                if !store.lists()?.iter().any(|l| l.id == *id) {
                    return Ok(false);
                }
                store.set_list_notes(*id, before)
            }
        }?;
        Ok(true)
    }

    pub fn apply_with_feedback(&self, store: &Store, window: gpui::WindowId, cx: &mut gpui::App) -> Result<bool> {
        let applied = self.apply(store)?;
        if !applied {
            crate::plugin_bus::PluginBus::warn_window(window, fern_i18n::t(cx).undo_changed, cx);
        }
        Ok(applied)
    }

    /// Re-applies the original completion or deletion after an undo, returning a fresh `UndoAction`.
    pub fn redo(&self, store: &Store) -> Result<Option<Self>> {
        match self {
            Self::Reopen { id, .. } => {
                let Some(task) = store.task(*id)? else { return Ok(None) };
                if task.is_deleted() || task.is_completed() {
                    return Ok(None);
                }
                Ok(Some(complete(store, &task)?))
            }
            Self::ReopenRepeat { id, copy, completion } => {
                let before = completion.before();
                let Some(task) = store.task(*id)? else { return Ok(None) };
                if task.is_deleted() || task.is_completed() {
                    return Ok(None);
                }
                // Guard against double-advancing when the repeating task was never undone
                // or has already moved past its pre-completion dates/horizon/deadline.
                if store.task(*copy)?.is_some()
                    || task.due_date != before.due_date
                    || task.end_date != before.end_date
                    || task.start_date != before.start_date
                    || task.horizon != before.horizon
                    || task.deadline != before.deadline
                {
                    return Ok(None);
                }
                Ok(Some(complete(store, &task)?))
            }
            Self::Restore(id) => {
                let Some(task) = store.task(*id)? else { return Ok(None) };
                if task.is_deleted() {
                    return Ok(None);
                }
                store.delete_task(*id)?;
                Ok(Some(Self::Restore(*id)))
            }
            Self::RestoreHorizon { id, before, after } => {
                let Some(task) = store.task(*id)? else { return Ok(None) };
                if task.is_deleted() || task.horizon != *before {
                    return Ok(None);
                }
                store.set_horizon(*id, *after)?;
                Ok(Some(Self::RestoreHorizon {
                    id: *id,
                    before: *before,
                    after: *after,
                }))
            }
            Self::RestoreDeadline { id, before, after } => {
                let Some(task) = store.task(*id)? else { return Ok(None) };
                if task.is_deleted() || task.deadline != *before {
                    return Ok(None);
                }
                store.set_deadline(*id, *after)?;
                Ok(Some(Self::RestoreDeadline {
                    id: *id,
                    before: *before,
                    after: *after,
                }))
            }
            Self::RestoreCompletedAt { id, before, after } => {
                let Some(task) = store.task(*id)? else { return Ok(None) };
                if task.is_deleted() || task.completed_at != Some(*before) {
                    return Ok(None);
                }
                store.set_completed_at(*id, *after)?;
                Ok(Some(Self::RestoreCompletedAt {
                    id: *id,
                    before: *before,
                    after: *after,
                }))
            }
            Self::RestoreProjectParent { id, before, after } => {
                let lists = store.lists()?;
                let Some(list) = lists.iter().find(|l| l.id == *id) else {
                    return Ok(None);
                };
                if before.parent != after.parent {
                    if list.parent_id != before.parent {
                        return Ok(None);
                    }
                } else if ProjectSlot::of(&lists, *id) != Some(*before) {
                    return Ok(None);
                }
                if let Some(pid) = after.parent
                    && !lists.iter().any(|l| l.id == pid)
                {
                    return Ok(None);
                }
                if fern_core::ListTree::build(&lists).would_cycle(*id, after.parent) {
                    return Ok(None);
                }
                let anchor = after.resolve_anchor(&lists, *id);
                store.move_list_in_tree(*id, after.parent, anchor)?;
                Ok(Some(Self::RestoreProjectParent {
                    id: *id,
                    before: *before,
                    after: *after,
                }))
            }
            Self::RestoreProjectNotes { id, before, after } => {
                let lists = store.lists()?;
                let Some(list) = lists.iter().find(|l| l.id == *id) else {
                    return Ok(None);
                };
                if list.notes != *before {
                    return Ok(None);
                }
                store.set_list_notes(*id, after)?;
                Ok(Some(Self::RestoreProjectNotes {
                    id: *id,
                    before: before.clone(),
                    after: after.clone(),
                }))
            }
        }
    }
}

/// Completes a task and returns how to undo it; `task` is its state before.
pub fn complete(store: &Store, task: &Task) -> Result<UndoAction> {
    let (completion, cascaded) = store.complete_for_undo(task.id)?;
    Ok(match completion {
        Some(completion) => UndoAction::ReopenRepeat { id: task.id, copy: completion.copy_id(), completion },
        None => UndoAction::Reopen { id: task.id, cascaded },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_reverts() {
        let store = Store::open_in_memory().unwrap();
        let task = store.add_task("water the plants").unwrap();
        store.set_completed(task.id, true).unwrap();
        UndoAction::Reopen { id: task.id, cascaded: Vec::new() }.apply(&store).unwrap();
        assert!(!store.task(task.id).unwrap().unwrap().is_completed());
        store.delete_task(task.id).unwrap();
        UndoAction::Restore(task.id).apply(&store).unwrap();
        assert!(!store.task(task.id).unwrap().unwrap().is_deleted());

        let day = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        store.set_due(task.id, Some(day), None).unwrap();
        store.set_repeat(task.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Weekly, 1)), day).unwrap();
        let before = store.task(task.id).unwrap().unwrap();
        let undo = complete(&store, &before).unwrap();
        assert!(matches!(undo, UndoAction::ReopenRepeat { .. }));
        undo.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(day));
        assert_eq!(store.tasks().unwrap().iter().filter(|t| t.is_completed()).count(), 0);

        let redone = undo.redo(&store).unwrap().unwrap();
        assert!(matches!(redone, UndoAction::ReopenRepeat { .. }));
        assert_eq!(store.tasks().unwrap().iter().filter(|t| t.is_completed()).count(), 1);
        redone.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(day));
    }

    #[test]
    fn undo_reopens_only_newly_cascaded_subtasks() {
        let store = Store::open_in_memory().unwrap();
        let parent = store.add_task("parent").unwrap();
        let open_child = store.add_subtask(parent.id, "open child").unwrap();
        let done_child = store.add_subtask(parent.id, "already done").unwrap();
        store.set_completed(done_child.id, true).unwrap();

        let before = store.task(parent.id).unwrap().unwrap();
        let undo = complete(&store, &before).unwrap();
        assert!(store.task(parent.id).unwrap().unwrap().is_completed());
        assert!(store.task(open_child.id).unwrap().unwrap().is_completed());
        assert!(store.task(done_child.id).unwrap().unwrap().is_completed());

        undo.apply(&store).unwrap();
        assert!(!store.task(parent.id).unwrap().unwrap().is_completed());
        assert!(!store.task(open_child.id).unwrap().unwrap().is_completed());
        assert!(store.task(done_child.id).unwrap().unwrap().is_completed());
    }

    #[test]
    fn stale_repeat_undo_preserves_peer_edits_without_logging_a_delete() {
        let store = Store::open_in_memory().unwrap();
        let id = store.add_task("Review").unwrap().id;
        let day = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        store.set_due(id, Some(day), None).unwrap();
        store.set_repeat(id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), day).unwrap();
        let undo = complete(&store, &store.task(id).unwrap().unwrap()).unwrap();
        let UndoAction::ReopenRepeat { copy, .. } = undo else { panic!("missing repeat copy") };
        store.set_notes(copy, "Peer edit").unwrap();
        let cursor = store.changes_since(0).unwrap().1;
        assert!(!undo.apply(&store).unwrap());
        assert_eq!(store.task(copy).unwrap().unwrap().notes, "Peer edit");
        assert_eq!(store.task(id).unwrap().unwrap().due_date, day.succ_opt());
        assert!(store.changes_since(cursor).unwrap().0.is_empty());
        assert!(undo.redo(&store).unwrap().is_none());
    }

    #[test]
    fn undo_repeat_preserves_in_progress_and_snooze_and_guards_purged_parent() {
        let store = Store::open_in_memory().unwrap();
        let task = store.add_task("Standup").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        let snooze = day.and_hms_opt(14, 30, 0).unwrap();
        store.set_due(task.id, Some(day), None).unwrap();
        store
            .set_repeat(task.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), day)
            .unwrap();
        store.set_in_progress(task.id, true).unwrap();
        store.snooze_task(task.id, snooze).unwrap();

        let before = store.task(task.id).unwrap().unwrap();
        assert!(before.is_in_progress());
        assert_eq!(before.snoozed_until, Some(snooze));

        let undo = complete(&store, &before).unwrap();
        let after_complete = store.task(task.id).unwrap().unwrap();
        assert!(!after_complete.is_in_progress());
        assert_eq!(after_complete.snoozed_until, None);

        // Undo restores due date, in_progress_at, and snoozed_until.
        assert!(undo.apply(&store).unwrap());
        let restored = store.task(task.id).unwrap().unwrap();
        assert_eq!(restored.due_date, Some(day));
        assert!(restored.is_in_progress());
        assert_eq!(restored.snoozed_until, Some(snooze));

        // Guard: if the repeating parent was purged, undo_repeat must NOT delete the completed copy.
        let undo2 = complete(&store, &restored).unwrap();
        let copy_id = match &undo2 {
            UndoAction::ReopenRepeat { copy, .. } => *copy,
            other => panic!("expected ReopenRepeat, got {other:?}"),
        };
        store.delete_task(task.id).unwrap();
        store.purge_task(task.id).unwrap();
        assert!(store.task(task.id).unwrap().is_none());
        assert!(!undo2.apply(&store).unwrap());
        assert!(
            store.task(copy_id).unwrap().is_some(),
            "completed copy must not be deleted when parent was purged"
        );
    }

    #[test]
    fn redo_does_not_double_advance_already_completed_repeating_task() {
        let store = Store::open_in_memory().unwrap();
        let task = store.add_task("Pay rent").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        store.set_due(task.id, Some(day), None).unwrap();
        store
            .set_repeat(task.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Weekly, 1)), day)
            .unwrap();
        let before = store.task(task.id).unwrap().unwrap();
        let undo = complete(&store, &before).unwrap();
        let next_due = store.task(task.id).unwrap().unwrap().due_date;
        assert!(next_due > Some(day));

        // Calling redo without undoing first must NOT advance the task a second time.
        assert!(undo.redo(&store).unwrap().is_none());
        assert_eq!(store.task(task.id).unwrap().unwrap().due_date, next_due);
        assert_eq!(store.tasks().unwrap().iter().filter(|t| t.is_completed()).count(), 1);

        // After undoing, redo succeeds once, then a second redo is a no-op.
        undo.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(day));
        let redone = undo.redo(&store).unwrap();
        assert!(redone.is_some());
        assert_eq!(store.task(task.id).unwrap().unwrap().due_date, next_due);
        assert!(undo.redo(&store).unwrap().is_none());
        assert_eq!(store.task(task.id).unwrap().unwrap().due_date, next_due);
    }

    #[test]
    fn undo_and_redo_work_for_start_date_only_repeating_task() {
        let store = Store::open_in_memory().unwrap();
        let today = chrono::Local::now().date_naive();
        let tomorrow = today + chrono::Duration::days(1);
        let task = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Things habit".into(),
                    start_date: Some(today),
                    repeat: Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)),
                    ..Default::default()
                },
                true,
            )
            .unwrap();
        let undo = complete(&store, &task).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().start_date, Some(tomorrow));
        // Double redo before undo must be a no-op.
        assert!(undo.redo(&store).unwrap().is_none());
        // Undo restores start_date back to today.
        undo.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().start_date, Some(today));
        // Redo re-advances cleanly.
        let redone = undo.redo(&store).unwrap().expect("redo must re-advance");
        assert_eq!(store.task(task.id).unwrap().unwrap().start_date, Some(tomorrow));
        // Second redo is guarded by start_date mismatch even if copy were deleted.
        assert!(redone.redo(&store).unwrap().is_none());
    }

    #[test]
    fn undo_and_redo_work_for_repeating_horizon_task_and_restore_horizon() {
        let store = Store::open_in_memory().unwrap();
        let w48 = Horizon::Week { year: 2026, week: 48 };
        let w49 = Horizon::Week { year: 2026, week: 49 };
        let task = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Weekly horizon habit".into(),
                    horizon: Some(w48),
                    repeat: Some(fern_core::Recurrence::new(fern_core::Frequency::Weekly, 1)),
                    ..Default::default()
                },
                true,
            )
            .unwrap();
        let undo = complete(&store, &task).unwrap();
        assert!(matches!(undo, UndoAction::ReopenRepeat { ref completion, .. } if completion.before().horizon == Some(w48)));
        assert_eq!(store.task(task.id).unwrap().unwrap().horizon, Some(w49));

        // Double redo before undo must be a no-op.
        assert!(undo.redo(&store).unwrap().is_none());

        // Undo restores horizon back to W48 and removes completed copy.
        undo.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().horizon, Some(w48));
        assert_eq!(store.tasks().unwrap().iter().filter(|t| t.is_completed()).count(), 0);

        // Redo advances cleanly back to W49.
        let redone = undo.redo(&store).unwrap().expect("redo must advance horizon repeat");
        assert_eq!(store.task(task.id).unwrap().unwrap().horizon, Some(w49));
        assert!(redone.redo(&store).unwrap().is_none());

        // RestoreHorizon undo/redo roundtrip.
        let m12 = Horizon::Month { year: 2026, month: 12 };
        let move_task = store.add_task("Horizon move").unwrap();
        store.set_horizon(move_task.id, Some(m12)).unwrap();
        let restore = UndoAction::RestoreHorizon {
            id: move_task.id,
            before: None,
            after: Some(m12),
        };
        restore.apply(&store).unwrap();
        assert_eq!(store.task(move_task.id).unwrap().unwrap().horizon, None);
        let redone_move = restore.redo(&store).unwrap().expect("redo must reapply horizon");
        assert_eq!(store.task(move_task.id).unwrap().unwrap().horizon, Some(m12));
        // Redo again without undo is guarded.
        assert!(redone_move.redo(&store).unwrap().is_none());
    }

    #[test]
    fn restore_deadline_and_repeat_undo_redo_preserve_deadline() {
        let store = Store::open_in_memory().unwrap();
        let d1 = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();

        let t = store.add_task("Tax filing").unwrap();
        store.set_deadline(t.id, Some(d2)).unwrap();
        let action = UndoAction::RestoreDeadline {
            id: t.id,
            before: Some(d1),
            after: Some(d2),
        };
        action.apply(&store).unwrap();
        assert_eq!(store.task(t.id).unwrap().unwrap().deadline, Some(d1));

        let redone = action.redo(&store).unwrap().expect("redo reapplies deadline");
        assert_eq!(store.task(t.id).unwrap().unwrap().deadline, Some(d2));
        // Second redo without undo is a no-op because current deadline already matches after.
        assert!(redone.redo(&store).unwrap().is_none());

        // Repeating task completion shifts deadline and undo/redo restores it.
        let rep = store.add_task("Weekly report").unwrap();
        store.set_due(rep.id, Some(d1), None).unwrap();
        store.set_deadline(rep.id, Some(d2)).unwrap();
        store
            .set_repeat(rep.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Weekly, 1)), d1)
            .unwrap();
        let before = store.task(rep.id).unwrap().unwrap();
        let undo = complete(&store, &before).unwrap();
        assert_eq!(
            store.task(rep.id).unwrap().unwrap().deadline,
            Some(d2 + chrono::Duration::days(7))
        );
        undo.apply(&store).unwrap();
        assert_eq!(store.task(rep.id).unwrap().unwrap().deadline, Some(d2));
        let redone_rep = undo.redo(&store).unwrap().expect("redo advances repeating deadline");
        assert_eq!(
            store.task(rep.id).unwrap().unwrap().deadline,
            Some(d2 + chrono::Duration::days(7))
        );
        redone_rep.apply(&store).unwrap();
        assert_eq!(store.task(rep.id).unwrap().unwrap().deadline, Some(d2));
    }

    #[test]
    fn restore_project_parent_and_notes_undo_redo_and_guards() {
        let store = Store::open_in_memory().unwrap();
        let parent = store
            .add_list(&fern_core::ListDraft { name: "Parent".into(), ..Default::default() })
            .unwrap();
        let child = store
            .add_list(&fern_core::ListDraft { name: "Child".into(), ..Default::default() })
            .unwrap();
        let before_slot = ProjectSlot::of(&store.lists().unwrap(), child.id).unwrap();
        store.set_list_parent(child.id, Some(parent.id)).unwrap();
        let after_slot = ProjectSlot::of(&store.lists().unwrap(), child.id).unwrap();

        let parent_undo = UndoAction::RestoreProjectParent {
            id: child.id,
            before: before_slot,
            after: after_slot,
        };
        // Redo without undo is a no-op because parent_id already equals after.
        assert!(parent_undo.redo(&store).unwrap().is_none());
        // Undo moves child back to root.
        parent_undo.apply(&store).unwrap();
        assert_eq!(
            store.lists().unwrap().into_iter().find(|l| l.id == child.id).unwrap().parent_id,
            None
        );
        // Redo nests child back under parent.
        let redone = parent_undo.redo(&store).unwrap().expect("redo must reparent");
        assert_eq!(
            store.lists().unwrap().into_iter().find(|l| l.id == child.id).unwrap().parent_id,
            Some(parent.id)
        );
        // Cycle guard: if parent is moved under child in the meantime, undo/redo safely no-ops.
        store.set_list_parent(child.id, None).unwrap();
        store.set_list_parent(parent.id, Some(child.id)).unwrap();
        assert!(redone.redo(&store).unwrap().is_none());
        let stale_cycle = UndoAction::RestoreProjectParent {
            id: child.id,
            before: ProjectSlot { parent: Some(parent.id), after_sibling: None, before_sibling: None },
            after: ProjectSlot { parent: None, after_sibling: None, before_sibling: None },
        };
        stale_cycle.apply(&store).unwrap();
        assert_eq!(
            store.lists().unwrap().into_iter().find(|l| l.id == child.id).unwrap().parent_id,
            None
        );

        // RestoreProjectNotes undo/redo roundtrip + deleted-list guard.
        store.set_list_notes(child.id, "New project brief").unwrap();
        let notes_undo = UndoAction::RestoreProjectNotes {
            id: child.id,
            before: String::new(),
            after: "New project brief".into(),
        };
        assert!(notes_undo.redo(&store).unwrap().is_none());
        notes_undo.apply(&store).unwrap();
        assert_eq!(
            store.lists().unwrap().into_iter().find(|l| l.id == child.id).unwrap().notes,
            ""
        );
        let redone_notes = notes_undo.redo(&store).unwrap().expect("redo must restore notes");
        assert_eq!(
            store.lists().unwrap().into_iter().find(|l| l.id == child.id).unwrap().notes,
            "New project brief"
        );
        store.delete_list(child.id).unwrap();
        redone_notes.apply(&store).unwrap();
        assert!(redone_notes.redo(&store).unwrap().is_none());
    }

    #[test]
    fn restore_project_parent_preserves_exact_sibling_order_on_undo_and_redo() {
        let store = Store::open_in_memory().unwrap();
        let add = |name: &str, parent_id: Option<Id>| {
            store
                .add_list(&fern_core::ListDraft { name: name.into(), parent_id, ..Default::default() })
                .unwrap()
        };
        let root_a = add("Root A", None);
        let root_b = add("Root B", None);
        let root_c = add("Root C", None);
        let a1 = add("A1", Some(root_a.id));
        let a2 = add("A2", Some(root_a.id));
        let a3 = add("A3", Some(root_a.id));

        let siblings_of = |parent: Option<Id>| -> Vec<Id> {
            store
                .lists()
                .unwrap()
                .into_iter()
                .filter(|l| !l.archived && l.parent_id == parent)
                .map(|l| l.id)
                .collect()
        };

        // 1. Move middle root (Root B) between A1 and A2 under Root A.
        let before = ProjectSlot::of(&store.lists().unwrap(), root_b.id).unwrap();
        store.move_list_in_tree(root_b.id, Some(root_a.id), Some((a2.id, false))).unwrap();
        let after = ProjectSlot::of(&store.lists().unwrap(), root_b.id).unwrap();
        assert_eq!(siblings_of(None), vec![root_a.id, root_c.id]);
        assert_eq!(siblings_of(Some(root_a.id)), vec![a1.id, root_b.id, a2.id, a3.id]);

        let undo = UndoAction::RestoreProjectParent { id: root_b.id, before, after };
        undo.apply(&store).unwrap();
        assert_eq!(siblings_of(None), vec![root_a.id, root_b.id, root_c.id]);
        assert_eq!(siblings_of(Some(root_a.id)), vec![a1.id, a2.id, a3.id]);

        let redone = undo.redo(&store).unwrap().expect("redo restores exact middle slot");
        assert_eq!(siblings_of(None), vec![root_a.id, root_c.id]);
        assert_eq!(siblings_of(Some(root_a.id)), vec![a1.id, root_b.id, a2.id, a3.id]);
        redone.apply(&store).unwrap();
        assert_eq!(siblings_of(None), vec![root_a.id, root_b.id, root_c.id]);

        // 2. Outdent first child (A1) to root (immediately after Root A, before Root B).
        let before_first = ProjectSlot::of(&store.lists().unwrap(), a1.id).unwrap();
        assert!(store.outdent_list(a1.id).unwrap());
        let after_first = ProjectSlot::of(&store.lists().unwrap(), a1.id).unwrap();
        assert_eq!(siblings_of(None), vec![root_a.id, a1.id, root_b.id, root_c.id]);
        assert_eq!(siblings_of(Some(root_a.id)), vec![a2.id, a3.id]);

        let undo_first = UndoAction::RestoreProjectParent {
            id: a1.id,
            before: before_first,
            after: after_first,
        };
        undo_first.apply(&store).unwrap();
        assert_eq!(siblings_of(Some(root_a.id)), vec![a1.id, a2.id, a3.id]);
        assert_eq!(siblings_of(None), vec![root_a.id, root_b.id, root_c.id]);

        let redone_first = undo_first.redo(&store).unwrap().expect("redo restores exact root slot");
        assert_eq!(siblings_of(None), vec![root_a.id, a1.id, root_b.id, root_c.id]);
        assert_eq!(siblings_of(Some(root_a.id)), vec![a2.id, a3.id]);
        redone_first.apply(&store).unwrap();
        assert_eq!(siblings_of(Some(root_a.id)), vec![a1.id, a2.id, a3.id]);

        // 3. Fallback when following sibling was deleted: still anchors right after preceding sibling.
        let before_mid = ProjectSlot::of(&store.lists().unwrap(), a2.id).unwrap();
        assert!(store.outdent_list(a2.id).unwrap());
        let after_mid = ProjectSlot::of(&store.lists().unwrap(), a2.id).unwrap();
        store.delete_list(a3.id).unwrap();
        let a4 = add("A4", Some(root_a.id));
        let undo_mid = UndoAction::RestoreProjectParent {
            id: a2.id,
            before: before_mid,
            after: after_mid,
        };
        undo_mid.apply(&store).unwrap();
        assert_eq!(siblings_of(Some(root_a.id)), vec![a1.id, a2.id, a4.id]);
    }

    #[test]
    fn restore_completed_at_undoes_and_redoes_only_while_completed() {
        let store = Store::open_in_memory().unwrap();
        let task = store.add_task("Ship release").unwrap();
        store.set_completed(task.id, true).unwrap();
        let before = store.task(task.id).unwrap().unwrap().completed_at.unwrap();
        let after = before - 86_400_000;
        store.set_completed_at(task.id, after).unwrap();

        let action = UndoAction::RestoreCompletedAt { id: task.id, before, after };
        action.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().completed_at, Some(before));

        let redone = action.redo(&store).unwrap().expect("redo reapplies timestamp");
        assert_eq!(store.task(task.id).unwrap().unwrap().completed_at, Some(after));

        // Reopening the task disables stale undo/redo so it cannot silently re-complete it.
        store.set_completed(task.id, false).unwrap();
        redone.apply(&store).unwrap();
        assert_eq!(store.task(task.id).unwrap().unwrap().completed_at, None);
        assert!(action.redo(&store).unwrap().is_none());
    }
}
