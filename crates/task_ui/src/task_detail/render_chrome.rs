use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone as _};
use fern_core::{Kind, Task};
use gpui::{Focusable, MouseButton};
use ui::prelude::*;
use ui::{Placement, PopoverAttachment, TipSide, with_tip};

use crate::calendar;
use crate::due_picker;
use crate::i18n::Strings;
use crate::task_rows;

use super::{OpenTask, Popup, StickyPaletteTokens, TaskDetail};

/// A text button with an icon, used for the due date and the list.
fn label_button(
    id: &'static str,
    icon: IconName,
    label: SharedString,
    color: Color,
    hover: Hsla,
) -> Stateful<ui::HorizontalStack> {
    h_flex()
        .id(id)
        .relative()
        .min_w_0()
        .max_w_full()
        .gap_1p5()
        .px_1()
        .py_0p5()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(div().flex_none().flex().items_center().child(Icon::new(icon).size(IconSize::Large).color(color)))
        .child(Label::new(label).color(color).truncate_with_tooltip("control-label"))
}

pub(super) struct DueBadge {
    pub(super) text: SharedString,
    pub(super) color: Color,
    icon: IconName,
    has_date: bool,
    repeats: bool,
}

pub(super) struct RenderMeta<'a> {
    pub(super) task: &'a Task,
    pub(super) kind: Kind,
    pub(super) done: bool,
    pub(super) in_progress: bool,
    pub(super) due: DueBadge,
    pub(super) priority_color: Color,
    pub(super) list_icon: IconName,
    pub(super) list_name: SharedString,
    pub(super) read_only: bool,
    pub(super) sticky: bool,
    pub(super) sticky_tokens: Option<StickyPaletteTokens>,
    pub(super) muted: Color,
    pub(super) button_hover: Hsla,
    pub(super) strings: &'static Strings,
    pub(super) theme: &'a theme::Theme,
}

impl TaskDetail {
    pub(super) fn render_tags_row(&self, strings: &'static Strings, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let sticky = self.sticky_tokens();
        let read_only = self.is_read_only();
        h_flex()
            .flex_wrap()
            .gap_1()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The Estimation (Start Focus → Estimation), which opens it again.
            .children(self.session.task.as_ref().and_then(|t| t.estimate).map(|estimate| {
                let text = match estimate {
                    fern_core::Estimate::Pomos(n) => format!("{n} {}", strings.pomo_unit),
                    fern_core::Estimate::Minutes(n) => strings.format_minutes(n as i64),
                };
                let chip_color = sticky.map_or(Color::Accent, |t| Color::Custom(t.accent));
                let chip_bg = sticky.map_or_else(|| theme.colors().accent.opacity(0.2), |t| t.surface);
                let chip_hover = sticky.map_or_else(|| theme.colors().accent.opacity(0.3), |t| t.accent.opacity(0.2));
                h_flex()
                    .id("estimate-chip")
                    .h(px(18.))
                    .px(px(6.))
                    .gap_1()
                    .rounded_full()
                    .bg(chip_bg)
                    .when(!read_only, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(chip_hover))
                            .tooltip(Tooltip::text(strings.estimation))
                            .on_click(cx.listener(|this, _, _, cx| this.open_popup(Popup::Estimate, cx)))
                    })
                    .child(Icon::new(IconName::CircleDot).size(IconSize::XSmall).color(chip_color))
                    .child(Label::new(text).size(LabelSize::XSmall).color(chip_color))
            }))
            // As the original's, a tag is a plain chip; a click opens the tag picker, where it is
            // unticked.
            .children(self.task_tags().into_iter().enumerate().map(|(ix, tag)| {
                let key = SharedString::from(format!("tag-place-{tag}"));
                let chip = div()
                    .id(SharedString::from(format!("tag-chip-{tag}")))
                    .when(!read_only, |el| {
                        el.cursor_pointer().on_click(cx.listener(|this, _, window, cx| {
                            this.open_tags(Popup::InlineTags, window, cx);
                        }))
                    })
                    .child(match sticky {
                        Some(t) => div()
                            .h(px(18.))
                            .px(px(6.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(t.surface)
                            .text_color(t.ink)
                            .text_size(px(11.))
                            .child(tag)
                            .into_any_element(),
                        None => {
                            let color = self.tag_color(&tag, cx);
                            Chip::new(tag, color).into_any_element()
                        }
                    });
                ui::motion::reflow(key.clone(), ix as u64, ui::motion::appear(key, chip, -3., 0.))
            }))
            .when(!read_only, |el| {
                let add_border = sticky.map_or(theme.colors().accent, |t| t.accent);
                let add_hover = sticky.map_or(theme.colors().element_hover, |t| t.surface);
                let add_color = sticky.map_or(Color::Accent, |t| Color::Custom(t.accent));
                el.child(
                    // The original's "+" after the tags: an accent-outlined circle.
                    div()
                        .id("add-tag")
                        .relative()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(add_border)
                        .cursor_pointer()
                        .hover(move |s| s.bg(add_hover))
                        .child(Icon::new(IconName::Plus).size(IconSize::Custom(px(11.))).color(add_color))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_tags(Popup::InlineTags, window, cx);
                        }))
                        .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::InlineTags), |el| {
                            el.child(PopoverAttachment::new(Placement::BelowLeft, self.render_tags_popup(cx)))
                        }),
                )
            })
    }

    pub(super) fn due_badge(
        &self,
        task: &Task,
        kind: Kind,
        done: bool,
        today: NaiveDate,
        muted: Color,
        cx: &gpui::App,
    ) -> DueBadge {
        let strings = crate::i18n::t(cx);
        let preview = self.session.draft.as_ref().map(|_| self.due_preview(task, today));
        let (date, time, end_date, end_time, repeats, tz_name, is_floating, horizon) =
            preview.as_ref().map_or(
                (
                    task.due_date,
                    task.due_time,
                    task.end_date,
                    task.end_time,
                    task.repeat.is_some(),
                    task.timezone.as_deref(),
                    task.is_floating,
                    task.horizon,
                ),
                |due| {
                    let (end_date, end_time) = due.end().map_or((None, None), |(d, t)| (Some(d), t));
                    (
                        due.date,
                        due.time,
                        end_date,
                        end_time,
                        due.repeat.is_some(),
                        due.timezone.as_deref(),
                        due.is_floating,
                        due.horizon,
                    )
                },
            );
        let tz_suffix = if time.is_some() {
            due_picker::short_timezone_label(tz_name, is_floating, strings)
        } else {
            None
        };
        let (text, color): (SharedString, Color) = match (date, horizon) {
            (Some(date), _) => {
                let effective_end = end_date.unwrap_or(date).max(date);
                let overdue = effective_end < today;
                let (base_label, _) = task_rows::due_label(date, time, today, strings, cx);
                let label = match end_date {
                    Some(end) => due_picker::range_label(date, time, end, end_time, strings, cx),
                    None => base_label,
                };
                // The calendar's card writes the date out, as the original's.
                let mut label = if self.calendar_card && end_date.is_none() {
                    task_rows::card_due_label(date, time, today, strings, cx)
                } else {
                    task_rows::detail_due_label_for_range(label, date, end_date, today, strings)
                };
                if let Some(tz) = tz_suffix {
                    label = format!("{label} · {tz}");
                }
                let overdue_color = if overdue && !done {
                    if task.deadline.is_some_and(|dl| dl >= today) {
                        Color::Warning
                    } else {
                        Color::Error
                    }
                } else {
                    Color::Accent
                };
                (label.into(), overdue_color)
            }
            (None, Some(h)) => {
                let label = calendar::format_horizon_badge(h, strings);
                let is_past = h.is_past_relative_to(today);
                let is_current =
                    h != fern_core::Horizon::Life && h == fern_core::Horizon::current_for(h.granularity(), today);
                let color = if is_past && !done {
                    Color::Warning
                } else if is_current && !done {
                    Color::Accent
                } else {
                    muted
                };
                (label.into(), color)
            }
            // A note, as the original's, offers a reminder rather than a due date.
            (None, None) => (
                (if kind == Kind::Note {
                    strings.set_reminder
                } else {
                    strings.due_date
                })
                .into(),
                muted,
            ),
        };
        let icon = if date.is_none() && horizon.is_some() {
            IconName::FernHorizons
        } else {
            IconName::CalendarDays
        };
        DueBadge {
            text,
            color,
            icon,
            has_date: date.is_some(),
            repeats,
        }
    }

    pub(super) fn render_header(
        &self,
        meta: &RenderMeta<'_>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let task = meta.task;
        let due = &meta.due;
        let RenderMeta {
            kind,
            done,
            in_progress,
            priority_color,
            read_only,
            button_hover,
            strings,
            theme,
            ..
        } = *meta;
        // Keep both side controls level with the date even when later badges wrap.
        // The 48 px header has 8 px padding on each side and a 1 px bottom border.
        let first_row_height = px(31.);
        h_flex()
            .debug_selector(|| "task-detail-header".into())
            .when(self.top_inset, |el| el.mt(desktop_common::layout::header_inset(window, cx)))
            .gap_2()
            .min_h(px(48.))
            .py_2()
            .flex_none()
            .px_5()
            .items_start()
            .border_b_1()
            .border_color(theme.colors().border)
            // The original's 15 px box and the short line after it; a note has neither.
            .when(task.kind != Kind::Note && self.session.draft.is_none(), |el| {
                let checkbox = Checkbox::new("detail-checkbox")
                    .size(px(15.))
                    .toggle_state(done)
                    .animate_completion(crate::completion_mark::started(task.id, cx))
                    .dismissed(task.is_wont_do())
                    .in_progress(in_progress)
                    .lines(!self.checklist.is_empty())
                    .tint(task_rows::priority_color(task.priority, theme))
                    .when(!read_only, |cb| {
                        cb.on_click(cx.listener(|this, _, _, cx| this.toggle_completed(cx)))
                    });
                el.child(
                    h_flex()
                        .debug_selector(|| "task-detail-completion".into())
                        .h(first_row_height)
                        .flex_none()
                        .gap_2()
                        .child(checkbox)
                        .child(div().w(px(1.)).h(px(14.)).flex_none().bg(theme.colors().border)),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_x_2()
                    .gap_y_1()
                    .when(in_progress, |el| el.flex_wrap())
                    .child(if read_only {
                        h_flex()
                            .id("due-date")
                            .debug_selector(|| "task-detail-due-date".into())
                            .min_h(first_row_height)
                            .flex_shrink(1.)
                            .min_w_0()
                            .max_w_full()
                            .gap_1p5()
                            .px_1p5()
                            .py_1()
                            .rounded(px(6.))
                            .opacity(0.75)
                            .child(div().flex_none().flex().items_center().child(Icon::new(due.icon).color(due.color)))
                            .child(Label::new(due.text.clone()).color(due.color).truncate_with_tooltip("due-text"))
                            .when(due.repeats, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .child(Icon::new(IconName::Repeat).size(IconSize::Small).color(due.color)),
                                )
                            })
                            .into_any_element()
                    } else {
                        label_button("due-date", due.icon, due.text.clone(), due.color, button_hover)
                            .debug_selector(|| "task-detail-due-date".into())
                            .min_h(first_row_height)
                            .flex_shrink(1.)
                            .when(due.repeats, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .child(Icon::new(IconName::Repeat).size(IconSize::Small).color(due.color)),
                                )
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.open_popup_from_ui(Popup::Due, window, cx)))
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::Due), |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::BelowLeft,
                                    self.render_due_popup(strings, window, cx),
                                ))
                            })
                            .into_any_element()
                    })
                    .when(kind != Kind::Note, |el| {
                        let today = chrono::Local::now().date_naive();
                        let preview_dl = self.session.draft.as_ref().map(|_| self.due_preview(task, today).deadline);
                        let deadline = preview_dl.unwrap_or(task.deadline);
                        let dl_tone = deadline.map(|dl| {
                            let mut preview_task = task.clone();
                            preview_task.deadline = Some(dl);
                            if let Some(due_preview) = self.session.draft.as_ref().map(|_| self.due_preview(task, today)) {
                                preview_task.due_date = due_preview.date;
                                preview_task.horizon = due_preview.horizon;
                            }
                            let color = match task_rows::deadline_badge_with(&preview_task, today, false, done, strings) {
                                Some((_, task_rows::DeadlineTone::Error, _)) => Color::Error,
                                Some((_, task_rows::DeadlineTone::Warning, _)) => Color::Warning,
                                _ => meta.muted,
                            };
                            let label = task_rows::detail_deadline_label(&preview_task, dl, today, done, strings);
                            (label, color)
                        });
                        let trigger: AnyElement = match (read_only, dl_tone) {
                            (true, None) => return el,
                            (_, Some((label, color))) => h_flex()
                                .id("deadline-date")
                                .debug_selector(|| "task-detail-deadline".into())
                                .min_w_0()
                                .max_w_full()
                                .flex_shrink(1.)
                                .relative()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(6.))
                                .child(Icon::new(IconName::Target).size(IconSize::Small).color(color))
                                .child(Label::new(label).size(LabelSize::Small).color(color).truncate_with_tooltip("deadline-text"))
                                .when(read_only, |el| el.opacity(0.75))
                                .when(!read_only, |el| {
                                    el.cursor_pointer()
                                        .hover(move |s| s.bg(button_hover))
                                        .on_click(cx.listener(|this, _, window, cx| this.open_popup_from_ui(Popup::Deadline, window, cx)))
                                })
                                .when(!read_only && self.sticky_style.is_none() && self.session.popup == Some(Popup::Deadline), |el| {
                                    el.child(PopoverAttachment::new(
                                        Placement::BelowLeft,
                                        self.render_deadline_popup(strings, window, cx),
                                    ))
                                })
                                .into_any_element(),
                            (false, None) => div()
                                .relative()
                                .flex_none()
                                .debug_selector(|| "task-detail-deadline".into())
                                .child(
                                    IconButton::new("deadline-date", IconName::Target)
                                        .size(px(26.))
                                        .icon_size(IconSize::Small)
                                        .icon_color(meta.muted)
                                        .when(self.session.popup != Some(Popup::Deadline), |b| {
                                            b.tip(strings.set_deadline, TipSide::Below)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| this.open_popup_from_ui(Popup::Deadline, window, cx))),
                                )
                                .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::Deadline), |el| {
                                    el.child(PopoverAttachment::new(
                                        Placement::BelowLeft,
                                        self.render_deadline_popup(strings, window, cx),
                                    ))
                                })
                                .into_any_element(),
                        };
                        // Only badges with text need another line. Keep the
                        // empty deadline action next to the date.
                        el.when(deadline.is_some(), |el| el.flex_wrap())
                            .when(deadline.is_none() && !in_progress, |el| el.gap_x_1())
                            .child(trigger)
                    })
                    .when(in_progress, |el| {
                        el.child(
                            h_flex()
                                .id("detail-in-progress-badge")
                                .debug_selector(|| "task-detail-in-progress".into())
                                .flex_none()
                                .px_1p5()
                                .py_0p5()
                                .gap_1()
                                .rounded(px(5.))
                                .bg(theme.colors().accent.opacity(0.14))
                                .child(Icon::new(IconName::Hourglass).size(IconSize::XSmall).color(Color::Accent))
                                .child(Label::new(strings.in_progress).size(LabelSize::XSmall).color(Color::Accent))
                                .when(!read_only, |el| {
                                    el.cursor_pointer()
                                        .tooltip(Tooltip::text(strings.clear_in_progress))
                                        .on_click(cx.listener(|this, _, _, cx| this.toggle_in_progress(cx)))
                                }),
                        )
                    })
                    .when(self.top_inset && cfg!(target_os = "macos"), |badges| {
                        // Only the badges may wrap. The window drag area takes any space left over.
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .child(badges.flex_initial())
                            .child(desktop_common::window_chrome::macos_window_drag_area(
                                div().id("task-detail-header-drag").flex_1().min_w_0().h(px(28.)),
                            ))
                    }),
            )
            .child(
                h_flex()
                    .debug_selector(|| "task-detail-priority".to_owned())
                    .h(first_row_height)
                    .flex_none()
                    .relative()
                    .child(if read_only {
                        h_flex()
                            .size(px(28.))
                            .justify_center()
                            .opacity(0.75)
                            .child(
                                Icon::new(if kind == Kind::Note {
                                    IconName::CircleAlert
                                } else {
                                    IconName::Flag
                                })
                                .color(priority_color),
                            )
                            .into_any_element()
                    } else {
                        // A note's priority shows as the original's "!" in a circle.
                        IconButton::new(
                            "priority",
                            if kind == Kind::Note {
                                IconName::CircleAlert
                            } else {
                                IconName::Flag
                            },
                        )
                        .icon_color(priority_color)
                        .when(self.session.popup != Some(Popup::Priority), |b| {
                            b.tip(strings.summary_priority, TipSide::Below)
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.open_popup(Popup::Priority, cx)))
                        .into_any_element()
                    })
                    .when(!read_only && self.sticky_style.is_none() && self.session.popup == Some(Popup::Priority), |el| {
                        el.child(PopoverAttachment::new(
                            Placement::BelowRight,
                            self.render_priority_popup(strings, cx),
                        ))
                    }),
            )
    }

    pub(super) fn render_completed_bar(
        &self,
        completed_at: i64,
        meta: &RenderMeta<'_>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let RenderMeta {
            read_only,
            muted,
            button_hover,
            strings,
            theme,
            ..
        } = *meta;
        let today = Local::now().date_naive();
        let when = Local
            .timestamp_millis_opt(completed_at)
            .earliest()
            .map(|dt| {
                let day = dt.date_naive();
                let date_label = if day == today {
                    strings.today.to_owned()
                } else if day == today - Duration::days(1) {
                    strings.yesterday.to_owned()
                } else if day.year() == today.year() {
                    calendar::short_date(day, strings)
                } else {
                    calendar::format_date(day, strings, cx)
                };
                format!("{date_label}, {}", calendar::format_time(dt.time(), strings, cx))
            })
            .unwrap_or_default();
        let label = strings.completed_at_label.replace("{when}", &when);
        h_flex()
            .debug_selector(|| "task-detail-completed-bar".into())
            .flex_none()
            .h(px(34.))
            .px_5()
            .border_b_1()
            .border_color(theme.colors().border)
            .items_center()
            .child(
                h_flex()
                    .id("completed-at")
                    .debug_selector(|| "task-detail-completed-at".into())
                    .relative()
                    .gap_1p5()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(6.))
                    .when(read_only, |el| el.opacity(0.75))
                    .when(!read_only, |el| el.cursor_pointer().hover(move |s| s.bg(button_hover)))
                    .child(Icon::new(IconName::CircleCheck).size(IconSize::Small).color(muted))
                    .child(Label::new(label).size(LabelSize::Small).color(muted))
                    .when(!read_only, |el| {
                        el.child(Icon::new(IconName::Pencil).size(IconSize::XSmall).color(muted))
                            .when(self.session.popup != Some(Popup::CompletedAt), |el| {
                                el.tooltip(Tooltip::text(strings.edit_completion_time))
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_popup_from_ui(Popup::CompletedAt, window, cx);
                            }))
                            .when(
                                self.sticky_style.is_none() && self.session.popup == Some(Popup::CompletedAt),
                                |el| {
                                    el.child(PopoverAttachment::new(
                                        Placement::BelowLeft,
                                        self.render_completed_at_popup(strings, window, cx),
                                    ))
                                },
                            )
                    }),
            )
    }

    pub(super) fn render_parent_row(
        &self,
        parent: &Task,
        read_only: bool,
        sticky: bool,
        muted: Color,
        strings: &'static Strings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let parent_id = parent.id;
        let parent_title: SharedString = if parent.title.is_empty() {
            strings.untitled.into()
        } else {
            parent.title.clone().into()
        };
        h_flex()
            .id("detail-parent")
            .group("detail-parent-row")
            .mb(px(-6.))
            .gap_1()
            .min_w_0()
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .id("detail-parent-open")
                    .debug_selector(|| "detail-parent-open".to_owned())
                    .min_w_0()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(OpenTask(parent_id));
                    }))
                    .child(Label::new(parent_title).color(muted).truncate())
                    .child(Icon::new(IconName::ChevronRight).size(IconSize::Small).color(muted)),
            )
            .when(!read_only && !sticky, |el| {
                el.child(
                    h_flex()
                        .flex_none()
                        .gap_0p5()
                        .opacity(if crate::touch::active() { 1. } else { 0. })
                        .group_hover("detail-parent-row", |s| s.opacity(1.))
                        .child(
                            IconButton::new("detail-edit-parent", IconName::Pencil)
                                .size(px(22.))
                                .icon_size(IconSize::XSmall)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text(strings.link_parent))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_popup_from_ui(Popup::LinkParent, window, cx);
                                    let search = this.ensure_link_search(cx);
                                    window.focus(&search.focus_handle(cx), cx);
                                })),
                        )
                        .child(
                            div()
                                .debug_selector(|| "detail-unlink-parent".to_owned())
                                .child(
                                    IconButton::new("detail-unlink-parent-btn", IconName::X)
                                        .size(px(22.))
                                        .icon_size(IconSize::XSmall)
                                        .icon_color(Color::Muted)
                                        .tooltip(Tooltip::text(strings.unlink_parent))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.unlink_current_parent(cx);
                                        })),
                                ),
                        ),
                )
            })
    }

    pub(super) fn render_location_row(
        &self,
        read_only: bool,
        strings: &'static Strings,
        theme: &theme::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .id("detail-location-row")
            .h(px(30.))
            .px_2()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.colors().border_variant)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Icon::new(IconName::MapPin).size(IconSize::Small).color(Color::Muted))
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(self.location_input.clone()))
            .when(!read_only, |el| {
                el.child(
                    IconButton::new("detail-location-clear", IconName::X)
                        .size(px(20.))
                        .icon_size(IconSize::XSmall)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text(strings.clear))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.location_open = false;
                            this.location_input.update(cx, |input, cx| input.clear(window, cx));
                            if !this.edit_draft(cx, |task, _| task.location = None) {
                                this.save(cx, |store, id| store.set_location(id, None));
                            }
                            cx.notify();
                        })),
                )
            })
    }

    pub(super) fn render_footer_bar(
        &self,
        meta: &RenderMeta<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let task = meta.task;
        let due = &meta.due;
        let list_name = meta.list_name.clone();
        let RenderMeta {
            list_icon,
            read_only,
            sticky,
            sticky_tokens,
            muted,
            button_hover,
            strings,
            theme,
            ..
        } = *meta;
        h_flex()
            .gap_2()
            // As the original's: no line over the bottom bar.
            .h(px(44.))
            .flex_none()
            .px_5()
            .when(sticky, |bar| bar.h(px(29.)).px_3())
            .map(|bar| {
                if task.is_deleted() {
                    bar.child(
                        label_button(
                            "restore-task",
                            IconName::ArchiveRestore,
                            strings.restore.into(),
                            sticky_tokens.map_or(Color::Default, |t| Color::Custom(t.ink)),
                            button_hover,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.restore(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        IconButton::new("delete-forever", IconName::Trash)
                            .when_some(sticky_tokens, |b, t| b.icon_color(t.muted).hover_color(t.surface))
                            .tooltip(Tooltip::text(strings.delete_forever))
                            .on_click(cx.listener(|this, _, _, cx| this.delete_forever(cx))),
                    )
                } else if read_only {
                    bar.when(sticky, |bar| {
                        bar.child(
                            div()
                                .id("sticky-date")
                                .debug_selector(|| "task-detail-due-date".into())
                                .flex()
                                .items_center()
                                .min_w_0()
                                .text_size(px(11.))
                                .text_color(sticky_tokens.map_or_else(|| theme.colors().text.opacity(0.68), |t| t.muted))
                                .when(!due.has_date, |date| date.opacity(0.))
                                .child(div().truncate().child(due.text.clone())),
                        )
                    })
                    .when(!sticky, |bar| {
                        bar.child(
                            h_flex()
                                .id("list")
                                .debug_selector(|| "task-detail-list".to_owned())
                                .min_w_0()
                                .flex_shrink(1.)
                                .gap_1p5()
                                .px_1p5()
                                .py_1()
                                .opacity(0.75)
                                .child(div().flex_none().flex().items_center().child(Icon::new(list_icon).color(muted)))
                                .child(Label::new(list_name).color(muted).truncate_with_tooltip("list-name")),
                        )
                    })
                    .child(div().flex_1().min_w_0())
                    .when(!sticky && self.word_count > 0, |bar| {
                        bar.child(
                            div()
                                .debug_selector(|| "task-detail-word-count".to_owned())
                                .flex_none()
                                .child(
                                    Label::new(strings.word_count.replace("{n}", &self.word_count.to_string()))
                                        .size(LabelSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                } else {
                    bar.when(sticky, |bar| {
                        bar.child(
                            div()
                                .id("sticky-date")
                                .debug_selector(|| "task-detail-due-date".into())
                                .flex()
                                .items_center()
                                .relative()
                                .min_w_0()
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(sticky_tokens.map_or_else(|| theme.colors().text.opacity(0.68), |t| t.muted))
                                .when(!due.has_date, |date| {
                                    date.opacity(0.).group_hover("sticky-window", |style| style.opacity(1.))
                                })
                                .child(div().truncate().child(due.text.clone()))
                                .on_click(cx.listener(|this, _, window, cx| this.open_popup_from_ui(Popup::Due, window, cx)))
                                .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::Due), |el| {
                                    el.child(PopoverAttachment::new(
                                        Placement::AboveLeft,
                                        self.render_due_popup(strings, window, cx),
                                    ))
                                }),
                        )
                    })
                    .when(!sticky, |bar| {
                        bar.child(
                            with_tip(
                                label_button("list", list_icon, list_name, muted, button_hover)
                                    .flex_shrink(1.)
                                    .debug_selector(|| "task-detail-list".to_owned()),
                                "list-tip",
                                strings.move_to,
                                TipSide::Above,
                                window,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.open_popup_from_ui(Popup::List, window, cx)))
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::List), |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::AboveLeft,
                                    self.render_list_popup(strings, cx),
                                ))
                            }),
                        )
                    })
                    .child({
                        let saved = self.saved_text_feedback.is_some() && !self.copied_feedback;
                        let amount = ui::motion::value(
                            "changes-saved", f32::from(saved), ui::motion::FAST, window, cx,
                        );
                        div().flex_1().min_w_0().flex().justify_center().items_center()
                            .when(saved || amount > 0., |slot| {
                                // Keep the footer width constant, including on narrow task cards.
                                slot.child(
                                    div().id("changes-saved-icon").debug_selector(|| "task-saved".into())
                                        .min_w_0().overflow_hidden().opacity(amount)
                                        .tooltip(Tooltip::text(strings.task_saved))
                                        .child(Icon::new(IconName::Check)
                                            .scale(0.7 + 0.3 * amount)
                                            .size(IconSize::XSmall)
                                            .color(sticky_tokens.map_or(Color::Accent, |t| Color::Custom(t.accent)))),
                                )
                            })
                    })
                    .when(self.copied_feedback, |bar| {
                        let chip_bg = sticky_tokens.map_or_else(|| theme.colors().accent.opacity(0.14), |t| t.surface);
                        let chip_color = sticky_tokens.map_or(Color::Accent, |t| Color::Custom(t.accent));
                        bar.child(ui::motion::appear("copied-feedback",
                            h_flex()
                                .flex_none()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.))
                                .bg(chip_bg)
                                .child(Icon::new(IconName::Check).size(IconSize::XSmall).color(chip_color))
                                .child(Label::new(strings.summary_copied).size(LabelSize::XSmall).color(chip_color)),
                            0., 3.,
                        ))
                    })
                    .when(!sticky && self.word_count > 0, |bar| {
                        bar.child(
                            div()
                                .debug_selector(|| "task-detail-word-count".to_owned())
                                .flex_none()
                                .child(
                                    Label::new(strings.word_count.replace("{n}", &self.word_count.to_string()))
                                        .size(LabelSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .when(!sticky && self.session.draft.is_none(), |bar| {
                        bar.child(
                            h_flex()
                                .flex_none()
                                .gap_1()
                                .child(
                                    IconButton::new("format", IconName::Baseline)
                                        .toggle_state(self.format_bar)
                                        .when(!self.format_bar, |b| b.tip(strings.text_format, TipSide::Above))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.format_bar = !this.format_bar;
                                            this.format_headings = false;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    IconButton::new("comments", IconName::MessageSquareText)
                                        .toggle_state(self.comment_open)
                                        .when(!self.comment_open, |b| b.tip(strings.comment_tip, TipSide::Above))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.comment_open = !this.comment_open;
                                            if this.comment_open {
                                                window.focus(&this.comment_input.focus_handle(cx), cx);
                                            } else {
                                                this.comment_emoji = false;
                                            }
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    .child(
                        div()
                            .debug_selector(|| "task-detail-more".to_owned())
                            .flex_none()
                            .relative()
                            .child(
                                IconButton::new("more", IconName::Ellipsis)
                                    .when(sticky, |button| {
                                        button
                                            .size(px(20.))
                                            .icon_size(IconSize::XSmall)
                                            .icon_color(muted)
                                            .hover_color(button_hover)
                                    })
                                    .when(
                                        !sticky
                                            && !matches!(
                                                self.session.popup,
                                                Some(
                                                    Popup::More
                                                        | Popup::Tags
                                                        | Popup::Templates
                                                        | Popup::Estimate
                                                        | Popup::LinkParent
                                                )
                                            ),
                                        |b| b.tip(strings.more, TipSide::Above),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.open_popup(Popup::More, cx))),
                            )
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::More), |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::AboveRight,
                                    self.render_more_popup(strings, cx),
                                ))
                            })
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::Tags), |el| {
                                el.child(PopoverAttachment::new(Placement::AboveRight, self.render_tags_popup(cx)))
                            })
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::Templates), |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::AboveRight,
                                    self.render_draft_templates(cx),
                                ))
                            })
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::Estimate), |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::AboveRight,
                                    self.render_estimate(strings, cx),
                                ))
                            })
                            .when(self.sticky_style.is_none() && self.session.popup == Some(Popup::LinkParent), |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::AboveRight,
                                    self.render_link_parent(strings, cx),
                                ))
                            }),
                    )
                }
            })
    }
}
