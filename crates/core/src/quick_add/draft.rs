//! Resolve a line and optional picker choices without writing to storage.
//! The regular task form and the plugin preview must agree on every field.
use chrono::{Duration, NaiveDate, NaiveTime};

use super::{list_match_candidates, parse_quick_add_with_horizons, resolve_list_id};
use crate::{Horizon, Id, Kind, List, Preferences, Priority, Recurrence, TaskDraft, View};

/// Explicit choices from the editor. `Some(None)` for a project means Inbox.
#[derive(Default)]
pub struct QuickAddOptions<'a> {
    pub priority: Option<Priority>,
    pub list: Option<Option<Id>>,
    pub note: bool,
    pub tags: &'a [String],
    pub date: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub reminders: Option<&'a [i64]>,
    pub repeat: Option<&'a Recurrence>,
    pub end: Option<(NaiveDate, Option<NaiveTime>)>,
    pub horizon: Option<Horizon>,
    pub deadline: Option<NaiveDate>,
    pub active_inline_project: Option<Id>,
}

impl QuickAddOptions<'_> {
    /// Apply typed values, then explicit choices, view context and user defaults.
    pub fn resolve(
        &self,
        input: &str,
        view: &View,
        lists: &[List],
        preferences: &Preferences,
        today: NaiveDate,
        horizons_enabled: bool,
    ) -> (TaskDraft, bool) {
        let active_inline_project = self.active_inline_project;
        let list_names = list_match_candidates(lists);
        let parsed = parse_quick_add_with_horizons(
            input,
            today,
            &list_names,
            preferences.recognition,
            preferences.features.horizons && horizons_enabled,
        );
        let title = if parsed.title.is_empty() {
            input.trim().to_owned()
        } else {
            parsed.title
        };
        let view_due = match view {
            View::Today | View::Next7Days => Some(today),
            View::Tomorrow => Some(today + Duration::days(1)),
            View::Day(day) => Some(*day),
            _ => None,
        };
        let defaults = &preferences.task_defaults;
        let from_picker = parsed.due_date.is_none() && self.date.is_some();
        let due_time = if from_picker { self.time } else { parsed.due_time };
        let explicit_due = parsed.due_date.or(self.date).or(view_due);
        let horizon = if explicit_due.is_none() {
            parsed.horizon.or(self.horizon)
        } else {
            None
        };
        let due_date = explicit_due.or_else(|| {
            if horizon.is_some() {
                None
            } else {
                defaults.date.map(|d| d.date(today))
            }
        });
        let (end_date, end_time) = if due_date.is_some() && from_picker {
            match self.end {
                Some((d, t)) => (Some(d), t),
                None => (None, None),
            }
        } else {
            (None, None)
        };
        let deadline = parsed.deadline.or(self.deadline);
        let mut tags = parsed.tags;
        if let Some(tag) = &defaults.tag
            && !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase())
        {
            tags.push(tag.clone());
        }
        if let View::Tag(tag) = view
            && !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase())
        {
            tags.push(tag.clone());
        }
        for tag in self.tags {
            if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                tags.push(tag.clone());
            }
        }
        let repeat = parsed
            .repeat
            .or_else(|| self.repeat.cloned().filter(|_| self.date.is_some()));
        let draft_priority = self.priority.filter(|p| *p != Priority::None);
        let priority = parsed.priority.or(draft_priority).unwrap_or(defaults.priority);
        let parsed_list = parsed.list.as_deref().and_then(|name| resolve_list_id(name, lists));
        let view_list = match view {
            View::List(id) => Some(active_inline_project.unwrap_or(*id)),
            _ => None,
        };
        let default_list = match view {
            View::Inbox | View::List(_) => None,
            _ => preferences.default_list,
        };
        let list_id = parsed_list
            .map(Some)
            .or(self.list)
            .or(view_list.map(Some))
            .or(default_list.map(Some))
            .flatten();
        let note_list = list_id.is_some_and(|id| lists.iter().any(|l| l.id == id && l.kind == Kind::Note));
        let kind = if self.note || note_list { Kind::Note } else { Kind::Task };
        let mut draft = TaskDraft {
            title,
            list_id,
            kind,
            priority,
            due_date,
            due_time,
            deadline,
            end_date,
            end_time,
            repeat,
            tags,
            horizon,
            ..Default::default()
        };
        draft.anchor_undated_repeat(today);
        if draft.due_date.is_some() || deadline.is_some() {
            draft.reminders = match self.reminders.filter(|_| from_picker) {
                Some(reminders) => reminders.to_vec(),
                None => defaults.reminders_for(due_time.is_some()).to_vec(),
            };
        }
        (draft, !defaults.add_to_bottom)
    }
}
