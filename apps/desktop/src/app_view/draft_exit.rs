//! One workspace’s part in a close, application quit or update restart.
use super::*;
use crate::shutdown::ExitCoordinator;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitIntent {
    Close,
    Quit,
    Restart,
}

/// A discard decision covers the exact unsent inputs in one window.
#[derive(PartialEq, Eq)]
pub(crate) struct WorkspaceDrafts {
    tasks: todo_ui::TaskDraftSnapshot,
    search: VecDeque<String>,
    pending_search: HashSet<String>,
    matrix: Vec<(usize, String)>,
}

impl WorkspaceDrafts {
    fn has_search_tasks(&self) -> bool {
        !self.search.is_empty() || !self.pending_search.is_empty()
    }
}

pub(super) struct DraftExit {
    intent: ExitIntent,
    drafts: WorkspaceDrafts,
    previous: Option<gpui::FocusHandle>,
    focus: gpui::FocusHandle,
    discard: bool,
    recovery: Option<String>,
}

impl AppView {
    pub(super) fn draft_snapshot(&self, cx: &App) -> WorkspaceDrafts {
        WorkspaceDrafts {
            tasks: self.todo.read(cx).draft_snapshot(cx),
            search: self.failed_search_tasks.clone(),
            pending_search: self.pending_search_tasks.clone(),
            matrix: self.matrix.read(cx).add_drafts(cx),
        }
    }

    pub(crate) fn prepare_exit(&mut self, intent: ExitIntent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(dialog) = &mut self.draft_exit {
            if intent == ExitIntent::Close && dialog.intent != intent {
                ExitCoordinator::cancel(cx);
            }
            dialog.intent = intent;
            dialog.discard = false;
            window.focus(&dialog.focus, cx);
            cx.notify();
            return false;
        }
        if !self.todo.update(cx, |todo, cx| todo.flush_title_edit(cx))
            || !crate::task_detail::flush_window_text_edits(window.window_handle(), cx)
            || !self.prepare_to_leave_calendar(window, cx)
        {
            ExitCoordinator::cancel(cx);
            return false;
        }
        if !self.focus.update(cx, |focus, cx| focus.flush_record_note(cx)) {
            ExitCoordinator::cancel(cx);
            self.close_search(window, cx);
            if !self.statistics_open {
                self.select(Section::Pomodoro, window, cx);
            }
            return false;
        }
        let drafts = self.draft_snapshot(cx);
        if ExitCoordinator::approved(window.window_handle().window_id(), intent, &drafts, cx) {
            return true;
        }
        if !self.todo.update(cx, |todo, cx| todo.begin_draft_exit(cx))
            && !drafts.has_search_tasks() && drafts.matrix.is_empty()
        {
            return true;
        }
        let focus = cx.focus_handle();
        self.draft_exit = Some(DraftExit {
            intent,
            drafts,
            previous: window.focused(cx),
            focus: focus.clone(),
            discard: false,
            recovery: None,
        });
        window.focus(&focus, cx);
        cx.notify();
        false
    }

    pub(super) fn cancel_draft_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = self.draft_exit.take() {
            ExitCoordinator::cancel(cx);
            self.todo.update(cx, |todo, _| todo.cancel_draft_exit());
            if let Some(focus) = prompt.previous {
                window.focus(&focus, cx);
            }
            cx.notify();
        }
    }

    fn review_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.draft_exit else { return };
        ExitCoordinator::cancel(cx);
        if let Some(text) = &dialog.recovery {
            if !text.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            }
            self.cancel_draft_exit(window, cx);
            return;
        }
        if dialog.drafts.has_search_tasks() {
            self.cancel_draft_exit(window, cx);
            // A retry may have committed while the dialog was open. Restore
            // only live failures, leaving any newer Search in place.
            if !self.failed_search_tasks.is_empty() {
                self.open_search(window, cx);
            }
            return;
        }
        let review_matrix = !dialog.drafts.matrix.is_empty();
        self.close_search(window, cx);
        self.account_menu_open = false;
        self.notices_open = false;
        if self.statistics_open {
            self.statistics_open = false;
            self.focus.update(cx, |focus, cx| focus.close_stats(cx));
        }
        if review_matrix {
            self.cancel_draft_exit(window, cx);
            if self.select(Section::Matrix, window, cx) {
                self.matrix.update(cx, |matrix, cx| matrix.resume_add_draft(window, cx));
            }
            return;
        }
        if !self.select(Section::Tasks, window, cx) {
            self.cancel_draft_exit(window, cx);
            return;
        }
        if self.todo.update(cx, |todo, cx| todo.resume_task_draft(window, cx)) {
            self.todo.update(cx, |todo, _| todo.cancel_draft_exit());
            self.draft_exit = None;
        } else if let Some(dialog) = &mut self.draft_exit {
            dialog.recovery = Some(self.todo.read(cx).unavailable_task_text(cx));
            dialog.discard = false;
            window.focus(&dialog.focus, cx);
        }
        cx.notify();
    }

    fn discard_and_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.draft_exit.take() else { return };
        self.todo.update(cx, |todo, _| todo.cancel_draft_exit());
        if dialog.recovery.is_some() || dialog.drafts != self.draft_snapshot(cx) {
            // A background action changed a draft while the prompt was open.
            // Require a fresh decision for the new text.
            ExitCoordinator::cancel(cx);
            if let Some(previous) = dialog.previous {
                window.focus(&previous, cx);
            }
            cx.notify();
            return;
        }
        match dialog.intent {
            ExitIntent::Close => {
                if crate::task_detail::flush_window_text_edits(window.window_handle(), cx) {
                    self.finish_close(window, cx);
                    window.remove_window();
                }
            }
            ExitIntent::Quit | ExitIntent::Restart => {
                if let Some(previous) = dialog.previous {
                    window.focus(&previous, cx);
                }
                ExitCoordinator::resume(window.window_handle().window_id(), dialog.intent, dialog.drafts, cx);
            }
        }
        cx.notify();
    }

    fn exit_key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.draft_exit else { return };
        match event.keystroke.key.as_str() {
            "escape" => self.cancel_draft_exit(window, cx),
            "tab" | "left" | "right" => {
                dialog.discard = !dialog.discard;
                cx.notify();
            }
            "enter" | "space" if dialog.discard => self.discard_and_exit(window, cx),
            "enter" | "space" => self.review_draft(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_draft_exit(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.draft_exit.as_ref()?;
        let t = i18n::t(cx);
        let colors = cx.theme().colors();
        let recovery = dialog.recovery.as_ref();
        let back = match recovery {
            Some(text) if text.is_empty() => t.cancel,
            Some(_) => t.copy_plain_text,
            None => t.draft_exit_return,
        };
        let (message, leave) = match (recovery, dialog.intent) {
            (Some(_), _) => (t.draft_exit_unavailable, t.cancel),
            (_, ExitIntent::Close) => (t.draft_close_detail, t.draft_close_discard),
            (_, ExitIntent::Restart) => (t.draft_exit_detail, t.restart_to_update),
            (_, ExitIntent::Quit) => (t.draft_exit_detail, t.draft_exit_discard),
        };
        let ring = |active| if active && dialog.focus.is_focused(window) { colors.accent } else { gpui::transparent_black() };
        let action = |id: &'static str, name: &'static str, active| {
            div().id(id).debug_selector(move || id.to_owned())
                .role(gpui::Role::Button).aria_label(name)
                .p(px(2.)).rounded(px(9.)).border_1().border_color(ring(active))
        };
        let mut actions = h_flex().w_full().justify_end().flex_wrap().gap_1().pt_1()
            .child(action("draft-return", back, !dialog.discard).child(
                Button::new("draft-review", back).variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|this, _, window, cx| this.review_draft(window, cx))),
            ));
        if !recovery.is_some_and(String::is_empty) {
            actions = actions.child(action("draft-leave", leave, dialog.discard).child(
                Button::new("draft-discard", leave).variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|this, _, window, cx| this.discard_and_exit(window, cx))),
            ));
        }
        Some(Modal::new("draft-exit").width(px(426.))
            .on_dismiss(cx.listener(|this, _, window, cx| this.cancel_draft_exit(window, cx)))
            .child(v_flex().id("draft-exit-body").debug_selector(|| "draft-exit-body".to_owned())
                .role(gpui::Role::Dialog).aria_label(t.draft_exit_title)
                .track_focus(&dialog.focus).on_key_down(cx.listener(Self::exit_key))
                .w_full().min_w_0().gap_2()
                .child(div().text_size(px(17.)).font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(colors.text).child(t.draft_exit_title))
                .child(div().text_size(px(14.)).line_height(px(20.)).text_color(colors.text_muted)
                    .child(message))
                .when_some(recovery, |el, text| el.child(div().min_w_0().child(Label::new(text.clone()).truncate())))
                .child(actions))
            .into_any_element())
    }
}
