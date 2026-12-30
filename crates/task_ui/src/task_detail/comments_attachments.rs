use chrono::{Duration, Local, TimeZone as _, Timelike as _};
use fern_core::TextCommit;
use gpui::{Focusable, MouseButton};
use ui::prelude::*;
use ui::{Placement, PopoverAttachment, popover};

use crate::calendar;
use crate::due_picker;
use crate::i18n::{self, Strings};
use crate::text_input::{Cancelled, Changed, Mode, Submitted, TextInput};

use super::image_preview::{
    self, ATTACHMENT_PREVIEW_MAX_HEIGHT, FittedImage, STICKY_ATTACHMENT_PREVIEW_MAX_HEIGHT,
    is_previewable_image,
};
use super::popup_actions::local_datetime_to_millis;
use super::{CommentEditState, CommentIssue, PendingDelete, TaskDetail, TaskUpdated, format_size};

fn comment_delete_preview(text: &str) -> String {
    const MAX_CHARS: usize = 80;
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let preview: String = chars.by_ref().take(MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{}…", preview.trim_end())
    } else {
        preview
    }
}

impl TaskDetail {
    pub(super) fn start_edit_comment(
        &mut self,
        comment: &fern_core::Comment,
        open_picker: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        if let Some(edit) = &self.editing_comment && edit.changed(cx) {
            window.focus(&edit.input.focus_handle(cx), cx);
            return;
        }
        let editor = self.comment_editor(comment, open_picker, cx);
        window.focus(&editor.input.focus_handle(cx), cx);
        self.editing_comment = Some(editor);
        self.sync_sticky_inputs(cx);
        cx.notify();
    }

    pub(super) fn comment_editor(
        &self, comment: &fern_core::Comment, open_picker: bool, cx: &mut Context<Self>,
    ) -> CommentEditState {
        let window = self.editor_window.window;
        let strings = i18n::t(cx);
        let dt = Local
            .timestamp_millis_opt(comment.created_at)
            .earliest()
            .unwrap_or_else(Local::now);
        let date = dt.date_naive();
        let time = dt.time();
        let month = calendar::month_start(date);
        let initial_text = comment.text.clone();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(Mode::Wrapped, strings.write_comment, cx);
            input.set_text(initial_text, cx);
            input
        });
        let time_input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.time_placeholder, cx).without_cancel());
        let subscriptions = vec![
            cx.subscribe(&input, |_, _, _: &Changed, cx| cx.notify()),
            super::window::subscribe(window, cx.weak_entity(), &input, |this, _, _: &Submitted, window, cx| {
                this.save_edit_comment(window, cx);
            }, cx),
            super::window::subscribe(window, cx.weak_entity(), &input, |this, _, _: &Cancelled, window, cx| {
                this.dismiss_comment_edit_escape(window, cx);
            }, cx),
            cx.subscribe(&time_input, |_, _, _: &Changed, cx| cx.notify()),
            super::window::subscribe(window, cx.weak_entity(), &time_input, |this, input, Submitted(text), window, cx| {
                if let Some(parsed) = due_picker::parse_time(text) {
                    if let Some(edit) = this.editing_comment.as_mut() {
                        edit.time = parsed;
                        edit.time_open = false;
                    }
                    input.update(cx, |input, cx| input.clear(window, cx));
                    cx.notify();
                }
            }, cx),
        ];
        CommentEditState {
            original: comment.clone(),
            issue: None,
            input,
            date,
            time,
            month,
            time_input,
            picker_open: open_picker,
            time_open: false,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn dismiss_comment_edit_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A task popup can open without taking focus from the comment.
        if self.dismiss_popup(window, cx) {
            return;
        }
        if let Some(edit) = self.editing_comment.as_mut()
            && edit.picker_open
        {
            edit.picker_open = false;
            edit.time_open = false;
            let input = edit.input.clone();
            window.focus(&input.focus_handle(cx), cx);
            cx.notify();
            return;
        }
        self.cancel_edit_comment(cx);
    }

    pub(super) fn cancel_edit_comment(&mut self, cx: &mut Context<Self>) {
        if self.editing_comment.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn save_edit_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_comment(false, window, cx);
    }

    pub(super) fn commit_comment(&mut self, keep_mine: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let Some(edit) = self.editing_comment.as_mut() else {
            return;
        };
        let text = edit.input.read(cx).text().trim();
        if text.is_empty() {
            return;
        }
        let mut time = edit.time;
        let typed = edit.time_input.read(cx).text().trim();
        if edit.time_open && !typed.is_empty() {
            let Some(parsed) = due_picker::parse_time(typed) else {
                return;
            };
            time = parsed;
        }
        // Preserve the exact instant in a repeated local hour on a text-only edit.
        let created_at = if Local.timestamp_millis_opt(edit.original.created_at).single()
            .is_some_and(|dt| dt.date_naive() == edit.date && dt.time() == time)
        {
            edit.original.created_at
        } else if let Some(value) = local_datetime_to_millis(edit.date, time) {
            value
        } else {
            return;
        };
        // Keep Mine approves only the conflict the user saw. Preserve
        // disjoint edits and check again for a newer version.
        let expected = match &edit.issue {
            Some(CommentIssue::Conflict(saved)) if keep_mine => saved,
            _ => &edit.original,
        };
        let text = if text == edit.original.text.trim() { &expected.text } else { text };
        let created_at = if created_at == edit.original.created_at { expected.created_at } else { created_at };
        match self.session.store.update_comment_checked(expected, text, created_at) {
            Ok(TextCommit::Saved(_) | TextCommit::Unchanged(_)) => {
                self.editing_comment = None;
                self.sync_comments();
                cx.emit(TaskUpdated);
                window.focus(&self.focus, cx);
            }
            Ok(TextCommit::Conflict(saved)) => {
                edit.issue = Some(CommentIssue::Conflict(saved));
                self.sync_comments();
            }
            Err(err) => {
                desktop_common::logging::log_error("task_detail", format!("failed to update comment: {err:#}"));
                edit.issue = Some(CommentIssue::Failed);
            }
        }
        cx.notify();
    }

    fn render_comment_editor(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        let Some(edit) = self.editing_comment.as_ref() else {
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let sticky = self.sticky_tokens();
        let text_non_empty = !edit.input.read(cx).text().trim().is_empty();
        let typed_time = edit.time_input.read(cx).text().trim().to_owned();
        let typed_invalid = edit.time_open && !typed_time.is_empty() && due_picker::parse_time(&typed_time).is_none();
        let missing = !self.session.comments.iter().any(|comment| comment.id == edit.original.id);
        let can_save = text_non_empty && !typed_invalid && !missing && !self.is_read_only();
        let formatted_when = format!(
            "{} {}",
            calendar::format_date(edit.date, strings, cx),
            calendar::format_time(edit.time, strings, cx),
        );
        let time_label: SharedString = calendar::format_time(edit.time, strings, cx).into();
        let today = Local::now().date_naive();
        let yesterday = today - Duration::days(1);
        let picker_open = edit.picker_open;
        let time_open = edit.time_open;
        let draft_date = edit.date;
        let draft_time = edit.time;
        let draft_month = edit.month;
        let surface_bg = sticky.map_or(theme.colors().surface_background, |t| t.surface);
        let input_bg = sticky.map_or(theme.colors().background, |t| t.surface);
        let border_color = sticky.map_or(theme.colors().border_variant, |t| t.border);
        let accent = sticky.map_or(theme.colors().accent, |t| t.accent);
        let muted_color = sticky.map_or(Color::Muted, |t| Color::Custom(t.muted));

        let picker_section = picker_open.then(|| {
            let quick_pill = |id: &'static str, label: &'static str, date: chrono::NaiveDate, selected: bool, cx: &mut Context<Self>| {
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .flex_1()
                    .h(px(24.))
                    .px_1p5()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(if selected { accent.opacity(0.16) } else { input_bg })
                    .hover(|s| s.bg(theme.colors().element_hover))
                    .child(
                        Label::new(label)
                            .size(LabelSize::XSmall)
                            .color(if selected { Color::Accent } else { Color::Default })
                            .truncate(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(edit) = this.editing_comment.as_mut() {
                            edit.date = date;
                            edit.month = calendar::month_start(date);
                            cx.notify();
                        }
                    }))
            };

            let mut grid_cfg = desktop_common::month_calendar::MonthGridConfig::single("comment-time", draft_month, today);
            grid_cfg.selected = Some(draft_date);
            grid_cfg.debug_prefix = Some("comment-time");
            grid_cfg.cell_size = px(26.);
            let entity_pick = cx.entity();
            let weeks = desktop_common::month_calendar::render_month_grid(&grid_cfg, cx, move |date, _, cx| {
                entity_pick.update(cx, |this, cx| {
                    if let Some(edit) = this.editing_comment.as_mut() {
                        edit.date = date;
                        edit.month = calendar::month_start(date);
                        cx.notify();
                    }
                });
            });

            let entity_shift = cx.entity();
            let entity_today = cx.entity();
            let mut header_cfg = desktop_common::month_calendar::MonthHeaderConfig::surface(
                draft_month,
                strings,
                "comment-time-prev-month",
                "comment-time-next-month",
            );
            header_cfg.today_id = Some("comment-time-this-month");
            header_cfg.today_tooltip = Some(strings.this_month);

            v_flex()
                .id("comment-time-picker")
                .debug_selector(|| "task-comment-time-picker".to_owned())
                .p_2()
                .gap_1p5()
                .rounded(px(6.))
                .border_1()
                .border_color(border_color)
                .bg(theme.colors().elevated_surface_background)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .gap_1()
                        .child(quick_pill("comment-time-today", strings.today, today, draft_date == today, cx))
                        .child(quick_pill("comment-time-yesterday", strings.yesterday, yesterday, draft_date == yesterday, cx)),
                )
                .child(desktop_common::month_calendar::render_month_header(
                    header_cfg,
                    cx,
                    move |delta, _, cx| {
                        entity_shift.update(cx, |this, cx| {
                            if let Some(edit) = this.editing_comment.as_mut() {
                                edit.month = calendar::add_months(edit.month, delta);
                                cx.notify();
                            }
                        });
                    },
                    Some(Box::new(move |_, cx| {
                        entity_today.update(cx, |this, cx| {
                            let today = Local::now().date_naive();
                            if let Some(edit) = this.editing_comment.as_mut() {
                                edit.month = calendar::month_start(today);
                                cx.notify();
                            }
                        });
                    })),
                ))
                .child(desktop_common::month_calendar::render_weekday_row(
                    strings,
                    desktop_common::month_calendar::WeekdayStyle::Narrow,
                    false,
                    cx,
                ))
                .child(v_flex().gap_0p5().children(weeks))
                .child(Divider::horizontal())
                .child(
                    h_flex()
                        .id("comment-edit-time-row")
                        .debug_selector(|| "task-comment-time-row".to_owned())
                        .h(px(28.))
                        .px_1()
                        .gap_2()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.colors().element_hover))
                        .child(Icon::new(IconName::Clock).size(IconSize::Small).color(Color::Accent))
                        .child(div().flex_1().child(Label::new(strings.time).size(LabelSize::Small)))
                        .child(Label::new(time_label).size(LabelSize::Small).color(Color::Accent))
                        .child(
                            Icon::new(if time_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(IconSize::XSmall),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(edit) = this.editing_comment.as_mut() {
                                edit.time_open = !edit.time_open;
                                if edit.time_open {
                                    edit.time_input.update(cx, |input, cx| input.set_text("", cx));
                                }
                                cx.notify();
                            }
                        })),
                )
                .when(time_open, |el| {
                    el.child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .h(px(28.))
                                    .px_2()
                                    .rounded(px(6.))
                                    .bg(theme.colors().background)
                                    .border_1()
                                    .border_color(if typed_invalid {
                                        theme.status().error
                                    } else {
                                        theme.colors().border_variant
                                    })
                                    .text_size(px(12.))
                                    .child(edit.time_input.clone()),
                            )
                            .child(
                                v_scroll(
                                    "comment-edit-time-options-scroll",
                                    v_flex().id("comment-edit-time-options").children(
                                        due_picker::time_options().into_iter().map(|t| {
                                            let label: SharedString = calendar::format_time(t, strings, cx).into();
                                            let matched = draft_time.hour() == t.hour() && draft_time.minute() == t.minute();
                                            ListItem::new(SharedString::from(format!("comment-time-{t}")))
                                                .height(px(26.))
                                                .child(Label::new(label).size(LabelSize::Small))
                                                .when(matched, |item| {
                                                    item.end_slot(Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent))
                                                })
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if let Some(edit) = this.editing_comment.as_mut() {
                                                        edit.time = t;
                                                        edit.time_open = false;
                                                        edit.time_input.update(cx, |input, cx| input.clear(window, cx));
                                                    }
                                                    cx.notify();
                                                }))
                                        }),
                                    ),
                                )
                                .max_h(px(140.))
                                .compact(),
                            ),
                    )
                })
        });

        v_flex()
            .id(SharedString::from(format!("comment-edit-{}", edit.original.id)))
            .debug_selector(|| "task-comment-editor".to_owned())
            .gap_2()
            .p_2()
            .rounded(px(6.))
            .border_1()
            .border_color(accent)
            .bg(surface_bg)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(missing || edit.issue.is_some(), |el| {
                let message = match &edit.issue {
                    _ if missing => strings.window_item_unavailable.to_owned(),
                    Some(CommentIssue::Conflict(saved)) => {
                        let when = Local.timestamp_millis_opt(saved.created_at).single()
                            .map(|t| format!("{} {}", calendar::format_date(t.date_naive(), strings, cx),
                                calendar::format_time(t.time(), strings, cx))).unwrap_or_default();
                        format!("{} · {when}\n{}", strings.conflict_saved, saved.text)
                    }
                    _ => strings.task_save_failed.to_owned(),
                };
                el.child(div().text_size(px(13.)).line_clamp(3).text_color(theme.status().error).child(message))
                    .child(h_flex().flex_wrap().gap_1()
                        .child(Button::new("copy-comment-draft", strings.copy_draft)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(edit) = &this.editing_comment {
                                    let text = edit.input.read(cx).text().to_owned();
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                                }
                            })))
                        .when(can_save && matches!(edit.issue, Some(CommentIssue::Conflict(_))), |row| {
                            row.child(Button::new("keep-comment", strings.keep_mine)
                                .on_click(cx.listener(|this, _, window, cx| this.commit_comment(true, window, cx))))
                        }))
            })
            .child(
                div()
                    .w_full()
                    .px_2()
                    .py_1p5()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(border_color)
                    .bg(input_bg)
                    .child(edit.input.clone()),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .id("comment-edit-time-trigger")
                            .debug_selector(|| "task-comment-time-trigger".to_owned())
                            .gap_1()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.colors().element_hover))
                            .tooltip(Tooltip::text(strings.comment_time))
                            .child(Icon::new(IconName::CalendarDays).size(IconSize::XSmall).color(muted_color))
                            .child(Label::new(formatted_when).size(LabelSize::XSmall).color(muted_color))
                            .child(
                                Icon::new(if picker_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(IconSize::XSmall)
                                .color(muted_color),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(edit) = this.editing_comment.as_mut() {
                                    edit.picker_open = !edit.picker_open;
                                    if !edit.picker_open {
                                        edit.time_open = false;
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                div()
                                    .id("comment-edit-cancel")
                                    .debug_selector(|| "task-comment-edit-cancel".to_owned())
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(border_color)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.colors().element_hover))
                                    .child(Label::new(strings.cancel).size(LabelSize::XSmall))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_edit_comment(cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("comment-edit-save")
                                    .debug_selector(|| "task-comment-edit-save".to_owned())
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(5.))
                                    .bg(accent)
                                    .when(!can_save, |el| el.opacity(0.45))
                                    .when(can_save, |el| {
                                        el.cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.save_edit_comment(window, cx);
                                            }))
                                    })
                                    .child(Label::new(strings.save).size(LabelSize::XSmall).color(Color::OnAccent)),
                            ),
                    ),
            )
            .children(picker_section)
            .into_any_element()
    }

    /// Formats a task's comments section.
    pub(super) fn render_comments(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sticky = self.sticky_tokens();
        let read_only = self.is_read_only();
        let editing_id = self.editing_comment.as_ref().map(|e| e.original.id);
        v_flex()
            .pt_3()
            .gap_2()
            .child(
                Label::new(format!("{} {}", strings.comments, self.session.comments.len()))
                    .size(LabelSize::Small)
                    .color(sticky.map_or(Color::Muted, |t| Color::Custom(t.muted))),
            )
            .when(editing_id.is_some_and(|id| !self.session.comments.iter().any(|c| c.id == id)), |el| {
                el.child(self.render_comment_editor(strings, cx))
            })
            .children(self.session.comments.iter().map(|comment| {
                let id = comment.id;
                if editing_id == Some(id) {
                    return self.render_comment_editor(strings, cx);
                }
                let comment_for_edit = comment.clone();
                let comment_for_time = comment.clone();
                let when = chrono::DateTime::from_timestamp_millis(comment.created_at)
                    .map(|t| t.with_timezone(&Local).naive_local())
                    .map(|t| format!("{} {}", crate::calendar::format_date(t.date(), strings, cx), crate::calendar::format_time(t.time(), strings, cx)))
                    .unwrap_or_default();
                let group_name = SharedString::from(format!("comment-row-{id}"));
                let time_label = Label::new(when)
                    .size(LabelSize::XSmall)
                    .color(sticky.map_or(Color::Muted, |t| Color::Custom(t.muted)));
                let time_el: AnyElement = if read_only {
                    time_label.into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("comment-time-{id}")))
                        .debug_selector(|| "task-comment-time".to_owned())
                        .cursor_pointer()
                        .rounded(px(4.))
                        .hover(|s| s.bg(theme.colors().element_hover))
                        .tooltip(Tooltip::text(strings.comment_time))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.start_edit_comment(&comment_for_time, true, window, cx);
                        }))
                        .child(time_label)
                        .into_any_element()
                };
                h_flex()
                    .id(SharedString::from(format!("comment-{id}")))
                    .when(cfg!(test), |el| {
                        el.debug_selector(|| "task-comment-row".to_owned())
                    })
                    .group(group_name.clone())
                    .items_start()
                    .gap_2()
                    .p_2()
                    .rounded(px(6.))
                    .bg(sticky.map_or(theme.colors().surface_background, |t| t.surface))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .items_start()
                            .gap_0p5()
                            .child(Label::new(comment.text.clone()).when_some(sticky, |l, t| l.color(t.ink)))
                            .child(time_el),
                    )
                    .when(!read_only, |el| {
                        let preview = comment_delete_preview(&comment.text);
                        el.child(
                            h_flex()
                                .gap_0p5()
                                .when(!crate::touch::active(), |el| el.invisible())
                                .group_hover(group_name, |s| s.visible())
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .when(cfg!(test), |el| {
                                            el.debug_selector(|| "task-comment-edit".to_owned())
                                        })
                                        .child(
                                            IconButton::new(SharedString::from(format!("comment-edit-btn-{id}")), IconName::Pencil)
                                                .icon_size(IconSize::XSmall)
                                                .icon_color(sticky.map_or(Color::Muted, |t| Color::Custom(t.muted)))
                                                .when_some(sticky, |b, t| b.hover_color(t.surface))
                                                .tooltip(Tooltip::text(strings.edit_comment))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.start_edit_comment(&comment_for_edit, false, window, cx);
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .when(cfg!(test), |el| {
                                            el.debug_selector(|| "task-comment-delete".to_owned())
                                        })
                                        .child(
                                            IconButton::new(SharedString::from(format!("comment-delete-{id}")), IconName::X)
                                                .icon_size(IconSize::XSmall)
                                                .icon_color(sticky.map_or(Color::Muted, |t| Color::Custom(t.muted)))
                                                .when_some(sticky, |b, t| b.hover_color(t.surface))
                                                .tooltip(Tooltip::text(strings.delete))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    if this.is_read_only() {
                                                        return;
                                                    }
                                                    this.request_delete(
                                                        PendingDelete::Comment {
                                                            id,
                                                            preview: preview.clone(),
                                                        },
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        ),
                                ),
                        )
                    })
                    .into_any_element()
            }))
            .into_any_element()
    }

    /// The original's comment field over the bottom bar: "Write a comment" with an emoji button.
    pub(super) fn render_comment_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sticky = self.sticky_tokens();
        let emoji_menu = self.comment_emoji.then(|| {
            let picks: Vec<_> = crate::emoji::search("").into_iter().take(40).map(|e| {
                div()
                    .id(SharedString::from(format!("comment-emoji-{e}")))
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.colors().element_hover))
                    .child(div().text_size(px(18.)).child(e))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.comment_emoji = false;
                        this.comment_input.update(cx, |input, cx| {
                            let (text, selection) = fern_core::markdown::insert(input.text(), input.selection(), e);
                            input.edit(text, selection, window, cx);
                        });
                        window.focus(&this.comment_input.focus_handle(cx), cx);
                        cx.notify();
                    }))
            }).collect();
            PopoverAttachment::new(
                Placement::AboveRight,
                popover(cx)
                    .w(px(260.))
                    .p_2()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.comment_emoji = false;
                        cx.notify();
                    }))
                    .child(h_flex().flex_wrap().children(picks)),
            )
        });
        let has_comment_text = !self.comment_input.read(cx).text().trim().is_empty();
        div()
            .when(sticky.is_some(), |el| el.px_3())
            .when(sticky.is_none(), |el| el.px_5())
            .pb_2()
            .child(
                h_flex()
                    .h(px(36.))
                    .pl_3()
                    .pr_1()
                    .gap_1()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(sticky.map_or(theme.colors().accent, |t| t.accent))
                    .bg(sticky.map_or(theme.colors().surface_background, |t| t.surface))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().flex_1().child(self.comment_input.clone()))
                    .child(
                        div().relative().child(
                            IconButton::new("comment-emoji", IconName::Smile)
                                .icon_color(sticky.map_or(Color::Muted, |t| Color::Custom(t.muted)))
                                .when_some(sticky, |b, t| b.hover_color(t.surface))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.comment_emoji = !this.comment_emoji;
                                    cx.notify();
                                })),
                        )
                        .children(emoji_menu),
                    )
                    .when(has_comment_text, |el| {
                        el.child(
                            IconButton::new("comment-send", IconName::ArrowUp)
                                .icon_color(sticky.map_or(Color::Accent, |t| Color::Custom(t.accent)))
                                .when_some(sticky, |b, t| b.hover_color(t.surface))
                                .tooltip(Tooltip::text(i18n::t(cx).add))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let text = this.comment_input.read(cx).text().trim().to_owned();
                                    if !text.is_empty()
                                        && let Some(task) = this.task_id()
                                        && this.session.store.add_comment(task, &text).is_ok()
                                    {
                                        this.comment_input.update(cx, |input, cx| input.clear(window, cx));
                                        this.sync_comments();
                                        cx.emit(TaskUpdated);
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The attached files under the notes: a click opens one with the system's app.
    pub(super) fn render_attachments(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let sticky = self.sticky_tokens();
        let strings = i18n::t(cx);
        let read_only = self.is_read_only();
        let hover_bg = sticky.map_or(theme.colors().element_hover, |t| t.surface);
        let preview_bg = sticky.map_or(theme.colors().surface_background, |t| t.surface);
        let row_border = sticky.map_or(theme.colors().border_variant, |t| t.border);
        let muted_color = sticky.map_or(Color::Muted, |t| Color::Custom(t.muted));
        let delete_hover_color = sticky.map_or(theme.status().error, |t| t.error);
        let preview_max_h = if sticky.is_some() {
            STICKY_ATTACHMENT_PREVIEW_MAX_HEIGHT
        } else {
            ATTACHMENT_PREVIEW_MAX_HEIGHT
        };
        v_flex().gap_1p5().children(self.session.attachments.iter().map(|attachment| {
            let path = self.attachment_path(attachment);
            let removed = attachment.clone();
            let storage_name = attachment.storage_name();
            let display_name = attachment.name.clone();
            let att_id = attachment.id;
            let group_name = SharedString::from(format!("attachment-{att_id}"));
            let is_image = is_previewable_image(&attachment.name);
            let inline = super::note_images::inline_file(attachment);
            let linked = inline && self.image_in_notes(&storage_name, cx);
            let preview_path = if is_image && !linked { path.clone() } else { None };
            let toggle_label = if linked { strings.keep_as_attachment } else { strings.insert_in_notes };
            v_flex()
                .id(group_name.clone())
                .debug_selector(|| "task-attachment".to_owned())
                .group(group_name.clone())
                .rounded(px(6.))
                .border_1()
                .border_color(row_border)
                .overflow_hidden()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when_some(preview_path, |el, img_path| {
                    el.child(FittedImage::attachment_preview(
                        att_id,
                        &display_name,
                        img_path,
                        preview_max_h,
                        preview_bg,
                        row_border,
                    ))
                })
                .child(
                    h_flex()
                        .h(px(36.))
                        .px_2()
                        .gap_2()
                        .group_hover(group_name, move |s| s.bg(hover_bg))
                        .child(
                            Icon::new(if is_image { IconName::Image } else { IconName::Paperclip })
                                .size(IconSize::Small)
                                .color(muted_color),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Label::new(attachment.name.clone())
                                    .size(LabelSize::Small)
                                    .when_some(sticky, |l, t| l.color(t.ink))
                                    .truncate(),
                            ),
                        )
                        .child(
                            Label::new(format_size(attachment.size))
                                .size(LabelSize::XSmall)
                                .color(muted_color),
                        )
                        .when(inline && !read_only, |el| {
                            el.child(
                                div()
                                    .debug_selector(|| "note-image-toggle".to_owned())
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .child(IconButton::new(SharedString::from(format!("toggle-image-{att_id}")),
                                        if linked { IconName::Paperclip } else { IconName::BetweenVerticalEnd })
                                        .size(px(22.))
                                        .icon_size(IconSize::Small)
                                        .aria_label(toggle_label)
                                        .tooltip(Tooltip::text(toggle_label))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.toggle_image_link(att_id, window, cx);
                                        })))
                            )
                        })
                        .when(inline, |el| el.child(
                            IconButton::new(SharedString::from(format!("image-menu-{att_id}")), IconName::Ellipsis)
                                .size(px(22.)).icon_size(IconSize::Small)
                                .aria_label(strings.more)
                                .tooltip(Tooltip::text(strings.more))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_note_image(att_id, true, window, cx);
                                }))
                        ))
                        .when(!read_only && !linked, |el| {
                            el.child(
                                div()
                                    .when(cfg!(test), |el| {
                                        el.debug_selector(|| "task-attachment-delete".to_owned())
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .child(
                                        IconButton::new(SharedString::from(format!("attachment-delete-{att_id}")), IconName::X)
                                            .size(px(20.))
                                            .icon_size(IconSize::XSmall)
                                            .when_some(sticky, |b, t| b.icon_color(t.muted).hover_color(t.surface))
                                            .hover_icon_color(delete_hover_color)
                                            .tooltip(Tooltip::text(strings.delete))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.request_remove_file(removed.clone(), window, cx);
                                            })),
                                    ),
                            )
                        }),
                )
                .when(inline, |el| el.on_mouse_down(MouseButton::Right, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_note_image(att_id, true, window, cx);
                })))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if linked {
                        this.open_note_image(att_id, false, window, cx);
                    } else if let Some(path) = &path {
                        image_preview::open_path_with_system(path, cx);
                    } else if let Some(bridge) = cx.try_global::<desktop_common::sync::CloudAttachmentBridge>().cloned() {
                        (bridge.open)(storage_name.clone(), display_name.clone(), cx);
                    }
                }))
        }))
    }
}
