//! Unsent comments belong to a task. Only values travel between windows,
//! so the destination creates its own inputs and keyboard subscriptions.
use std::collections::BTreeMap;

use chrono::TimeZone as _;
use gpui::{AnyWindowHandle, Global, WeakEntity};

use super::*;

pub type CommentDrafts = BTreeMap<Id, CommentDraft>;

// Cards in Calendar, Horizons and Matrix can be hidden when the user
// closes a workspace. Keep only weak references to the owning editors.
#[derive(Default)]
struct Editors(Vec<(AnyWindowHandle, WeakEntity<TaskDetail>)>);
impl Global for Editors {}

pub(super) fn watch(owner: AnyWindowHandle, cx: &mut Context<TaskDetail>) {
    let editor = cx.weak_entity();
    let id = editor.entity_id();
    cx.default_global::<Editors>().0.push((owner, editor));
    cx.on_release(move |_, cx| {
        cx.global_mut::<Editors>().0.retain(|(_, editor)| editor.entity_id() != id);
    }).detach();
}

pub fn window_comment_editors(owner: AnyWindowHandle, cx: &App) -> impl Iterator<Item = Entity<TaskDetail>> {
    cx.try_global::<Editors>().into_iter().flat_map(|editors| &editors.0)
        .filter(move |(window, _)| *window == owner)
        .filter_map(|(_, editor)| editor.upgrade())
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct CommentDraft {
    text: String,
    edit: Option<CommentEdit>,
}

#[derive(Clone, PartialEq, Eq)]
struct CommentEdit {
    original: fern_core::Comment,
    text: String,
    date: NaiveDate,
    time: NaiveTime,
    typed_time: String,
}

impl CommentDraft {
    pub fn recovery_text(&self) -> String {
        let mut text = self.text.clone();
        if let Some(edit) = &self.edit {
            if !text.is_empty() {
                text.push('\n');
            }
            let time = if edit.typed_time.is_empty() { edit.time.to_string() } else { edit.typed_time.clone() };
            text.push_str(&format!("{} {time}\n{}", edit.date, edit.text));
        }
        text
    }
}

impl CommentEditState {
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.input.read(cx).text() != self.original.text
            || (self.time_open && !self.time_input.read(cx).text().trim().is_empty())
            || !Local.timestamp_millis_opt(self.original.created_at).single()
                .is_some_and(|dt| dt.date_naive() == self.date && dt.time() == self.time)
    }
}

impl TaskDetail {
    fn current_comment_draft(&self, cx: &App) -> Option<CommentDraft> {
        let text = self.comment_input.read(cx).text();
        let edit = self.editing_comment.as_ref().filter(|edit| edit.changed(cx)).map(|edit| CommentEdit {
            original: edit.original.clone(),
            text: edit.input.read(cx).text().to_owned(),
            date: edit.date,
            time: edit.time,
            typed_time: if edit.time_open { edit.time_input.read(cx).text().to_owned() } else { String::new() },
        });
        (!text.trim().is_empty() || edit.is_some()).then(|| CommentDraft { text: text.to_owned(), edit })
    }

    pub fn has_comment_drafts(&self, cx: &App) -> bool {
        !self.parked_comments.is_empty()
            || !self.comment_input.read(cx).text().trim().is_empty()
            || self.editing_comment.as_ref().is_some_and(|edit| edit.changed(cx))
    }

    pub fn comment_drafts(&self, cx: &App) -> CommentDrafts {
        let mut drafts = self.parked_comments.clone();
        if let Some(id) = self.task_id() && let Some(draft) = self.current_comment_draft(cx) {
            drafts.insert(id, draft);
        }
        drafts
    }

    pub(super) fn park_comments(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.task_id() && let Some(draft) = self.current_comment_draft(cx) {
            self.parked_comments.insert(id, draft);
        }
        self.comment_input.update(cx, |input, cx| input.set_text("", cx));
        self.comment_open = false;
        self.comment_emoji = false;
        self.editing_comment = None;
    }

    pub(super) fn restore_comments(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let Some(id) = self.task_id() else { return };
        let Some(draft) = self.parked_comments.remove(&id) else { return };
        self.comment_open = !draft.text.is_empty();
        self.comment_input.update(cx, |input, cx| input.set_text(draft.text, cx));
        if let Some(edit) = draft.edit {
            let typed = !edit.typed_time.is_empty();
            let mut state = self.comment_editor(&edit.original, typed, cx);
            state.date = edit.date;
            state.month = calendar::month_start(edit.date);
            state.time = edit.time;
            state.time_open = typed;
            state.input.update(cx, |input, cx| input.set_text(edit.text, cx));
            state.time_input.update(cx, |input, cx| input.set_text(edit.typed_time, cx));
            self.editing_comment = Some(state);
            self.sync_sticky_inputs(cx);
        }
    }

    pub fn replace_comment_drafts(&mut self, drafts: CommentDrafts, cx: &mut Context<Self>) -> CommentDrafts {
        self.park_comments(cx);
        let old = std::mem::replace(&mut self.parked_comments, drafts);
        self.restore_comments(cx);
        cx.notify();
        old
    }

    pub fn focus_comment_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_read_only() {
            return false;
        }
        if !self.comment_input.read(cx).text().trim().is_empty() {
            self.comment_open = true;
            window.focus(&self.comment_input.focus_handle(cx), cx);
        } else if let Some(edit) = &self.editing_comment {
            window.focus(&edit.input.focus_handle(cx), cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }
}
