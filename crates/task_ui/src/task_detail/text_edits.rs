//! Each editor owns its draft. The index lets a window flush editors in
//! inactive sections too, without retaining the section or moving its inputs.

use std::time::Duration;

use desktop_common::data_version::{DataScope, data_changed_scoped};
use fern_core::{TaskDraft, TaskTextPatch, TextCommit, TextEdit};
use gpui::{AnyWindowHandle, EntityId, Global, WeakEntity};

use super::*;

struct Editing {
    id: EntityId,
    owner: AnyWindowHandle,
    task: Id,
    detail: Option<WeakEntity<TaskDetail>>,
}

#[derive(Default)]
struct ActiveEdits(Vec<Editing>);
impl Global for ActiveEdits {}

impl ActiveEdits {
    fn add_detail(task: Id, owner: AnyWindowHandle, cx: &mut Context<TaskDetail>) {
        let detail = cx.weak_entity();
        cx.default_global::<Self>().0.push(Editing { id: detail.entity_id(), owner, task, detail: Some(detail) });
    }

    fn remove(id: EntityId, cx: &mut App) {
        if let Some(edits) = cx.try_global::<Self>()
            && edits.0.iter().any(|edit| edit.id == id)
        {
            cx.global_mut::<Self>().0.retain(|edit| edit.id != id);
        }
    }

    fn for_window(owner: AnyWindowHandle, cx: &App) -> Vec<Entity<TaskDetail>> {
        cx.try_global::<Self>()
            .into_iter()
            .flat_map(|edits| &edits.0)
            .filter(|edit| edit.owner == owner)
            .filter_map(|edit| edit.detail.as_ref()?.upgrade())
            .collect()
    }
}

/// List and board inputs commit through their owning TodoView. Track their
/// lifetime here as well so other windows can show the same editing hint.
pub fn track_inline_title(task: Id, input: &Entity<TextInput>, owner: AnyWindowHandle, cx: &mut App) {
    let id = input.entity_id();
    cx.default_global::<ActiveEdits>().0.push(Editing { id, owner, task, detail: None });
    cx.observe_release(input, move |_, cx| ActiveEdits::remove(id, cx)).detach();
}

/// Returns false while the user needs to resolve an edit or retry a failed write.
pub fn flush_window_text_edits(owner: AnyWindowHandle, cx: &mut App) -> bool {
    let mut ready = true;
    for editor in ActiveEdits::for_window(owner, cx) {
        ready &= editor.update(cx, |editor, cx| editor.flush_pending_text_edits(cx));
    }
    ready
}

pub(super) fn watch(cx: &mut Context<TaskDetail>) {
    cx.observe_global::<ActiveEdits>(|this, cx| {
        if this.session.task.is_some() {
            cx.notify();
        }
    })
    .detach();
    let id = cx.entity_id();
    cx.on_release(move |this, cx| {
        // A host can release a card without a native window close event.
        if let Some(pending) = this.pending_text_edits.take() {
            match this.session.store.update_task_text_checked(pending.task_id, &pending.patch) {
                Ok(TextCommit::Saved(_)) => data_changed_scoped(id, DataScope::TASKS, cx),
                Ok(TextCommit::Unchanged(_)) => {}
                Ok(TextCommit::Conflict(_)) => {
                    desktop_common::logging::log_warn("task_detail", "editor released with an unresolved text conflict")
                }
                Err(err) => desktop_common::logging::log_error(
                    "task_detail",
                    format!("failed to save task text on release: {err:#}"),
                ),
            }
            ActiveEdits::remove(id, cx);
        }
    })
    .detach();
}

pub(super) struct PendingTextEdits {
    task_id: Id,
    pub(super) patch: TaskTextPatch,
    issue: Option<Box<TextIssue>>,
}

struct TextIssue {
    saved: Option<Task>,
    focus: FocusHandle,
    // Navigation may have already hidden the card when the flush failed.
    // Only resume the requested destination after dealing with this draft.
    next: Option<Option<Id>>,
    selected: usize,
    previous: std::cell::OnceCell<Option<FocusHandle>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Copy,
    Keep,
    NewNote,
    UseSaved,
}

const CHOICES: [Choice; 4] = [Choice::Copy, Choice::Keep, Choice::NewNote, Choice::UseSaved];

fn commit(store: &Store, id: Id, patch: &TaskTextPatch, cx: &mut Context<TaskDetail>) -> Result<Task, Box<TextIssue>> {
    let saved = match store.update_task_text_checked(id, patch) {
        Ok(TextCommit::Saved(task)) => {
            data_changed_scoped(cx.entity_id(), DataScope::TASKS, cx);
            return Ok(task);
        }
        Ok(TextCommit::Unchanged(task)) => return Ok(task),
        Ok(TextCommit::Conflict(task)) => Some(task),
        Err(err) => {
            desktop_common::logging::log_error("task_detail", format!("failed to save task text: {err:#}"));
            None
        }
    };
    Err(Box::new(TextIssue { saved, focus: cx.focus_handle(), next: None, selected: 0, previous: Default::default() }))
}

fn edit<T: Clone + PartialEq>(field: &mut Option<TextEdit<T>>, old: &mut T, new: &T) {
    let change = field.get_or_insert_with(|| TextEdit { expected: old.clone(), value: new.clone() });
    change.value.clone_from(new);
    old.clone_from(new);
    if change.expected == change.value {
        *field = None;
    }
}

impl TaskDetail {
    pub(super) fn editing_elsewhere(&self, task: Id, cx: &App) -> bool {
        cx.try_global::<ActiveEdits>().is_some_and(|edits| {
            edits.0.iter().any(|edit| edit.task == task && edit.owner != self.editor_window.window)
        })
    }

    pub(super) fn save_text(&mut self, cx: &mut Context<Self>, field: TaskTextField) {
        if self.session.draft.is_some() {
            return;
        }
        let Some(task) = self.session.task.as_mut() else { return };
        let id = task.id;
        if self.pending_text_edits.is_none() {
            ActiveEdits::add_detail(id, self.editor_window.window, cx);
        }
        let pending = self.pending_text_edits.get_or_insert_with(|| PendingTextEdits {
            task_id: id,
            patch: TaskTextPatch::default(),
            issue: None,
        });
        debug_assert_eq!(pending.task_id, id);
        // Freeze the expected value on the first keystroke, before patching
        // the local preview. Refreshes must never rebase an uncommitted field.
        match &field {
            TaskTextField::Title(value) => edit(&mut pending.patch.title, &mut task.title, value),
            TaskTextField::Notes(value) => edit(&mut pending.patch.notes, &mut task.notes, value),
            TaskTextField::Location(value) => edit(&mut pending.patch.location, &mut task.location, value),
        }
        self.saved_text_feedback = None;
        cx.emit(TaskTextEdited { id, field });
        self.pending_text_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |this, cx| this.flush_pending_text_edits(cx));
        }));
        cx.notify();
    }

    pub(super) fn finish_text_before_show(&mut self, task: Option<&Task>, cx: &mut Context<Self>) -> bool {
        if self.pending_text_edits.is_none() {
            return true;
        }
        let next = task.map(|t| t.id);
        if self.flush_pending_text_edits(cx) {
            // A caller may have loaded the same row before we flushed it.
            return self.task_id() != next;
        }
        if let Some(issue) = self.pending_text_edits.as_mut().and_then(|p| p.issue.as_mut()) {
            issue.next = Some(next);
        }
        false
    }

    /// The row and board editors keep their own input until blur or Enter.
    /// On a failed write, transfer the draft to the window's conflict dialog
    /// before the row can disappear from the list.
    pub fn commit_inline_title(&mut self, mut base: Task, value: String, cx: &mut Context<Self>) -> bool {
        if self.pending_text_edits.is_some() && !self.flush_pending_text_edits(cx) {
            return false;
        }
        let id = base.id;
        let patch = TaskTextPatch {
            title: Some(TextEdit { expected: base.title.clone(), value: value.clone() }),
            ..Default::default()
        };
        if let Err(mut issue) = commit(&self.session.store, id, &patch, cx) {
            let current = self.task_id();
            issue.next = (current != Some(id)).then_some(current);
            if let Some(saved) = &issue.saved {
                base = saved.clone();
            }
            base.title = value;
            self.show(Some(base), cx);
            ActiveEdits::add_detail(id, self.editor_window.window, cx);
            self.pending_text_edits = Some(PendingTextEdits { task_id: id, patch, issue: Some(issue) });
            cx.refresh_windows();
            cx.notify();
            return false;
        }
        true
    }

    /// Returns true only when there was a draft and its fields are now saved.
    pub fn flush_pending_text_edits(&mut self, cx: &mut Context<Self>) -> bool {
        self.pending_text_timer = None;
        let Some(pending) = self.pending_text_edits.as_mut() else { return false };
        if pending.issue.is_some() {
            return false;
        }
        let id = pending.task_id;
        let saved = match commit(&self.session.store, id, &pending.patch, cx) {
            Ok(task) => task,
            Err(issue) => {
                pending.issue = Some(issue);
                cx.refresh_windows();
                cx.notify();
                return false;
            }
        };
        self.pending_text_edits = None;
        ActiveEdits::remove(cx.entity_id(), cx);
        self.refresh(Some(saved), cx);
        cx.emit(TaskTextFlushed(id));
        self.saved_text_feedback = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1400)).await;
            let _ = this.update(cx, |this, cx| {
                this.saved_text_feedback = None;
                cx.notify();
            });
        }));
        cx.notify();
        true
    }

    fn resolve_text(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.session.task.as_ref() else { return };
        let Some(pending) = self.pending_text_edits.as_mut() else { return };
        let Some(mut issue) = pending.issue.take() else { return };
        let next = issue.next;
        let previous = issue.previous.get().cloned().flatten();
        match choice {
            Choice::Copy => {
                let text = [Some(&task.title), Some(&task.notes), task.location.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                pending.issue = Some(issue);
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                return;
            }
            Choice::Keep => {
                // "Keep mine" authorizes replacing only the version that
                // prompted the question. A subsequent edit conflicts again.
                if let Some(saved) = issue.saved.take() {
                    if let Some(edit) = &mut pending.patch.title {
                        edit.expected = saved.title;
                    }
                    if let Some(edit) = &mut pending.patch.notes {
                        edit.expected = saved.notes;
                    }
                    if let Some(edit) = &mut pending.patch.location {
                        edit.expected = saved.location;
                    }
                }
                if !self.flush_pending_text_edits(cx) {
                    if let Some(issue) = self.pending_text_edits.as_mut().and_then(|p| p.issue.as_mut()) {
                        issue.next = next;
                        let _ = issue.previous.set(previous);
                    }
                    return;
                }
            }
            Choice::NewNote | Choice::UseSaved => {
                let saved = match self.session.store.task(task.id) {
                    Ok(saved) => saved,
                    Err(err) => {
                        desktop_common::logging::log_error("task_detail", format!("cannot read saved task: {err:#}"));
                        pending.issue = Some(issue);
                        return;
                    }
                };
                if choice == Choice::NewNote {
                    let note = TaskDraft {
                        kind: Kind::Note,
                        title: task.title.clone(),
                        notes: task.notes.clone(),
                        location: task.location.clone(),
                        ..Default::default()
                    };
                    if let Err(err) = self.session.store.create_task(note, true) {
                        desktop_common::logging::log_error(
                            "task_detail",
                            format!("cannot save draft as note: {err:#}"),
                        );
                        issue.saved = None;
                        pending.issue = Some(issue);
                        cx.refresh_windows();
                        return;
                    }
                    data_changed_scoped(cx.entity_id(), DataScope::TASKS, cx);
                }
                self.pending_text_edits = None;
                ActiveEdits::remove(cx.entity_id(), cx);
                if let Some(task) = &saved {
                    for field in [
                        TaskTextField::Title(task.title.clone()),
                        TaskTextField::Notes(task.notes.clone()),
                        TaskTextField::Location(task.location.clone()),
                    ] {
                        cx.emit(TaskTextEdited { id: task.id, field });
                    }
                }
                self.refresh(saved, cx);
            }
        }
        if let Some(previous) = previous {
            window.focus(&previous, cx);
        }
        if let Some(next) = next {
            match next.map(|id| self.session.store.task(id)).transpose() {
                Ok(task) => self.show(task.flatten(), cx),
                Err(err) => desktop_common::logging::log_error("task_detail", format!("cannot reopen task: {err:#}")),
            }
        }
        cx.refresh_windows();
        cx.notify();
    }
}

/// Show the first difference, even if it is near the end of a long note.
/// A small bounded excerpt also keeps the prompt cheap to lay out.
fn preview(value: &str, common_chars: usize) -> String {
    if value.is_empty() {
        return "—".to_owned();
    }
    let start = common_chars.saturating_sub(12);
    let mut chars = value.chars().skip(start);
    let mut text = if start > 0 { "…".to_owned() } else { String::new() };
    text.extend(chars.by_ref().take(90).map(|c| if c.is_whitespace() { ' ' } else { c }));
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

/// Render above the workspace so even a closed card or inactive section can
/// resolve a conflict. A copy never dismisses the draft.
pub fn render_text_conflict(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let editor = ActiveEdits::for_window(window.window_handle(), cx)
        .into_iter()
        .find(|editor| editor.read(cx).pending_text_edits.as_ref().is_some_and(|p| p.issue.is_some()))?;
    let detail = editor.read(cx);
    let pending = detail.pending_text_edits.as_ref()?;
    let issue = pending.issue.as_ref()?;
    let focus = issue.focus.clone();
    let selected = issue.selected;
    let strings = i18n::t(cx);
    let title = if issue.saved.is_some() { strings.text_conflict } else { strings.task_save_failed };
    let keep = if issue.saved.is_some() { strings.keep_mine } else { strings.retry };
    issue.previous.get_or_init(|| window.focused(cx));
    let mut body = v_flex()
        .gap_2()
        .w_full()
        .min_w_0()
        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
        .child(Label::new(detail.task_title().unwrap_or_default().to_owned()).truncate());
    if let Some(saved) = &issue.saved {
        let patch = &pending.patch;
        let fields = [
            (strings.preview_task, patch.title.as_ref().map(|edit| edit.value.as_str()), saved.title.as_str()),
            (strings.group_notes, patch.notes.as_ref().map(|edit| edit.value.as_str()), saved.notes.as_str()),
            (
                strings.location,
                patch.location.as_ref().map(|edit| edit.value.as_deref().unwrap_or_default()),
                saved.location.as_deref().unwrap_or_default(),
            ),
        ];
        for (field, draft, stored) in fields {
            let Some(draft) = draft.filter(|text| *text != stored) else { continue };
            let common = draft.chars().zip(stored.chars()).take_while(|(a, b)| a == b).count();
            let column = |label: &'static str, value: &str| {
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(Label::new(label).color(Color::Muted).size(LabelSize::Small).truncate())
                    .child(
                        div()
                            .min_w_0()
                            .w_full()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .line_clamp(3)
                            .child(preview(value, common)),
                    )
            };
            body = body.child(
                v_flex().w_full().min_w_0().gap_1().child(Label::new(field).size(LabelSize::Small)).child(
                    h_flex()
                        .items_start()
                        .w_full()
                        .min_w_0()
                        .gap_3()
                        .child(column(strings.conflict_draft, draft))
                        .child(column(strings.conflict_saved, stored)),
                ),
            );
        }
    }
    for (index, choice) in CHOICES.into_iter().enumerate() {
        let label = match choice {
            Choice::Copy => strings.copy_draft,
            Choice::Keep => keep,
            Choice::NewNote => strings.save_as_new_note,
            Choice::UseSaved => strings.use_saved,
        };
        let editor = editor.downgrade();
        body = body.child(
            Button::new(("text-conflict-choice", index), label)
                .variant(if index == selected { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                .on_click(move |_, window, cx| {
                    let _ = editor.update(cx, |detail, cx| detail.resolve_text(choice, window, cx));
                }),
        );
    }
    if !focus.is_focused(window) {
        window.focus(&focus, cx);
    }
    Some(
        Modal::new("text-conflict")
            .width(px(430.))
            .max_height(Modal::available_height(window))
            .padding(px(10.))
            .scrollable_body(
                body.id("text-conflict-actions")
                    .track_focus(&focus)
                    .debug_selector(|| "text-conflict-actions".into())
                    .role(gpui::Role::Dialog)
                    .aria_label(title)
                    .on_key_down(move |event, window, cx| {
                        editor.update(cx, |detail, cx| {
                            let Some(issue) = detail.pending_text_edits.as_mut().and_then(|p| p.issue.as_mut()) else {
                                return;
                            };
                            match event.keystroke.key.as_str() {
                                "enter" | "space" => {
                                    let choice = CHOICES[issue.selected];
                                    detail.resolve_text(choice, window, cx);
                                }
                                "tab" | "up" | "down" => {
                                    let back = event.keystroke.key == "up" || event.keystroke.modifiers.shift;
                                    let step = if back { CHOICES.len() - 1 } else { 1 };
                                    issue.selected = (issue.selected + step) % CHOICES.len();
                                    cx.refresh_windows();
                                }
                                _ => {}
                            }
                            cx.stop_propagation();
                        });
                    }),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, WindowHandle};

    #[test]
    fn note_previews_include_the_difference_in_long_multibyte_text() {
        let common = "日".repeat(400);
        let draft = format!("{common}🍎\n{}", "字".repeat(100));
        assert_eq!(preview("", 0), "—");
        assert_eq!(preview("Here", 0), "Here");
        let excerpt = preview(&draft, common.chars().count());
        assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
        assert!(excerpt.contains("🍎 字"));
        assert_eq!(excerpt.chars().count(), 92);
    }

    fn open_editor(store: &Rc<Store>, id: Id, cx: &mut TestAppContext) -> WindowHandle<TaskDetail> {
        cx.add_window(|window, cx| {
            let mut detail = TaskDetail::new(store.clone(), window, cx);
            detail.show(store.task(id).unwrap(), cx);
            detail
        })
    }

    fn edit_notes(editor: WindowHandle<TaskDetail>, text: &str, cx: &mut TestAppContext) {
        editor
            .update(cx, |detail, window, cx| {
                detail.notes.update(cx, |input, cx| input.edit(text.into(), 1..1, window, cx));
            })
            .unwrap();
    }

    #[gpui::test]
    fn inline_edit_hint_is_scoped_to_peers_and_follows_the_input_lifetime(cx: &mut TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let id = store.add_task("Original").unwrap().id;
        cx.update(theme::init);
        let left = open_editor(&store, id, cx);
        let right = open_editor(&store, id, cx);
        let input = cx.update(|cx| {
            let input = cx.new(|cx| TextInput::new(Mode::Wrapped, "", cx));
            track_inline_title(id, &input, left.into(), cx);
            assert!(flush_window_text_edits(left.into(), cx));
            input
        });
        assert!(!left.read_with(cx, |detail, cx| detail.editing_elsewhere(id, cx)).unwrap());
        assert!(right.read_with(cx, |detail, cx| detail.editing_elsewhere(id, cx)).unwrap());
        cx.update(|_| drop(input));
        assert!(!right.read_with(cx, |detail, cx| detail.editing_elsewhere(id, cx)).unwrap());
    }

    #[gpui::test]
    fn two_editors_merge_preserve_selection_and_recheck_keep_mine(cx: &mut TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let id = store.add_task("Original").unwrap().id;
        cx.update(theme::init);
        let left = open_editor(&store, id, cx);
        let right = open_editor(&store, id, cx);
        edit_notes(right, "My notes", cx);
        left.update(cx, |detail, window, cx| {
            assert!(detail.editing_elsewhere(id, cx));
            detail.title.update(cx, |input, cx| input.edit("Peer".into(), 4..4, window, cx));
        })
        .unwrap();
        assert!(cx.update(|cx| flush_window_text_edits(left.into(), cx)));
        assert_eq!(store.task(id).unwrap().unwrap().notes, "");
        right
            .update(cx, |detail, _, cx| {
                detail.refresh(store.task(id).unwrap(), cx);
                assert_eq!(detail.title.read(cx).text(), "Peer");
                assert_eq!(detail.notes.read(cx).text(), "My notes");
                assert_eq!(detail.notes.read(cx).selection(), 1..1);
                assert!(detail.flush_pending_text_edits(cx));
            })
            .unwrap();
        let saved = store.task(id).unwrap().unwrap();
        assert_eq!((saved.title.as_str(), saved.notes.as_str()), ("Peer", "My notes"));
        left.update(cx, |detail, _, cx| detail.refresh(Some(saved), cx)).unwrap();
        edit_notes(left, "Left", cx);
        edit_notes(right, "Right", cx);
        edit_notes(right, "Right again", cx);
        assert!(cx.update(|cx| flush_window_text_edits(left.into(), cx)));
        right.update(cx, |detail, _, cx| detail.refresh(store.task(id).unwrap(), cx)).unwrap();
        assert!(!cx.update(|cx| flush_window_text_edits(right.into(), cx)));
        assert_eq!(store.task(id).unwrap().unwrap().notes, "Left");
        right
            .update(cx, |detail, window, cx| {
                assert_eq!(detail.notes.read(cx).text(), "Right again");
                detail.resolve_text(Choice::Copy, window, cx);
                assert!(detail.pending_text_edits.is_some());
                store.set_notes(id, "Later").unwrap();
                detail.resolve_text(Choice::Keep, window, cx);
                assert_eq!(store.task(id).unwrap().unwrap().notes, "Later");
                assert!(detail.pending_text_edits.is_some());
                detail.resolve_text(Choice::Keep, window, cx);
                assert_eq!(store.task(id).unwrap().unwrap().notes, "Right again");
                assert!(detail.pending_text_edits.is_none());
            })
            .unwrap();
        assert!(cx.read_from_clipboard().unwrap().text().unwrap().contains("Right again"));
    }

    #[gpui::test]
    fn conflict_during_navigation_can_be_saved_as_a_note_or_discarded(cx: &mut TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let id = store.add_task("First").unwrap().id;
        let next = store.add_task("Second").unwrap().id;
        cx.update(theme::init);
        let editor = open_editor(&store, id, cx);
        edit_notes(editor, "My draft", cx);
        store.set_notes(id, "Remote").unwrap();
        editor
            .update(cx, |detail, window, cx| {
                detail.show(store.task(next).unwrap(), cx);
                assert_eq!(detail.task_id(), Some(id));
                assert_eq!(detail.notes.read(cx).text(), "My draft");
                detail.resolve_text(Choice::NewNote, window, cx);
                assert_eq!(detail.task_id(), Some(next));
                assert!(detail.pending_text_edits.is_none());
            })
            .unwrap();
        assert!(store.tasks().unwrap().iter().any(|t| t.kind == Kind::Note && t.notes == "My draft"));
        assert_eq!(store.task(id).unwrap().unwrap().notes, "Remote");
        edit_notes(editor, "Another draft", cx);
        store.set_notes(next, "Accepted").unwrap();
        editor
            .update(cx, |detail, window, cx| {
                assert!(!detail.flush_pending_text_edits(cx));
                detail.resolve_text(Choice::UseSaved, window, cx);
                assert_eq!(detail.notes.read(cx).text(), "Accepted");
                assert!(detail.pending_text_edits.is_none());
            })
            .unwrap();
        assert!(cx.update(|cx| flush_window_text_edits(editor.into(), cx)));
    }
}
