//! One cancellable decision for the main window, menu, tray and update restart.
//! Hiding to the tray never gets here. No approval survives cancellation.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExitIntent {
    Close,
    Quit,
    Restart,
}

pub(super) struct DraftExit {
    intent: ExitIntent,
    previous: Option<gpui::FocusHandle>,
    focus: gpui::FocusHandle,
    discard: bool,
    recovery: Option<String>,
}

impl AppView {
    pub(crate) fn prepare_update_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.prepare_exit(ExitIntent::Restart, window, cx)
    }

    pub(super) fn prepare_exit(&mut self, intent: ExitIntent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(dialog) = &mut self.draft_exit {
            dialog.discard = false;
            window.focus(&dialog.focus, cx);
            cx.notify();
            return false;
        }
        if !self.prepare_to_leave_calendar(window, cx) {
            return false;
        }
        if !self.todo.update(cx, |todo, cx| todo.begin_draft_exit(cx)) {
            return true;
        }
        let focus = cx.focus_handle();
        self.draft_exit = Some(DraftExit {
            intent, previous: window.focused(cx), focus: focus.clone(), discard: false, recovery: None,
        });
        crate::tray::restore_main_window();
        window.activate_window();
        window.focus(&focus, cx);
        cx.notify();
        false
    }

    pub(super) fn cancel_draft_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = self.draft_exit.take() {
            self.todo.update(cx, |todo, _| todo.cancel_draft_exit());
            if let Some(focus) = prompt.previous {
                window.focus(&focus, cx);
            }
            cx.notify();
        }
    }

    fn review_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.draft_exit else { return };
        if let Some(text) = &dialog.recovery {
            if !text.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            }
            self.cancel_draft_exit(window, cx);
            return;
        }
        self.close_search(window, cx);
        self.account_menu_open = false;
        self.notices_open = false;
        if self.statistics_open {
            self.statistics_open = false;
            self.focus.update(cx, |focus, cx| focus.close_stats(cx));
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
        if dialog.recovery.is_some() {
            if let Some(previous) = dialog.previous {
                window.focus(&previous, cx);
            }
            cx.notify();
            return;
        }
        match dialog.intent {
            ExitIntent::Close => {
                self.shutdown_for_main_window_close(cx);
                window.remove_window();
            }
            ExitIntent::Quit => {
                self.flush_window_state(cx);
                self.unmount_all_plugin_views(cx);
                self.close_settings(cx);
                App::defer(cx, |cx| {
                    crate::shutdown::AppShutdown::run_once(cx);
                    cx.quit();
                });
            }
            ExitIntent::Restart => {
                if let Some(updater) = crate::updater::updater(cx) {
                    updater.update(cx, |updater, cx| updater.restart_confirmed(cx));
                }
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
        let leave = if recovery.is_some() { t.cancel } else if dialog.intent == ExitIntent::Restart {
            t.restart_to_update
        } else {
            t.draft_exit_discard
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
                    .child(if recovery.is_some() { t.draft_exit_unavailable } else { t.draft_exit_detail }))
                .when_some(recovery, |el, text| el.child(div().min_w_0().child(Label::new(text.clone()).truncate())))
                .child(actions))
            .into_any_element())
    }
}
