//! Responsive task rows shared by the task list and Eisenhower matrix.
use fern_core::Task;
use ui::prelude::*;

use crate::{
    calendar,
    i18n::Strings,
    task_rows::{self, DeadlineTone},
};

/// Keep the localized priority on the existing marker without adding a row slot.
pub fn marker(task: &Task, strings: &Strings, child: impl IntoElement) -> Stateful<Div> {
    let id = task.id;
    let label = task_rows::priority_label(task.priority, strings);
    div()
        .id(SharedString::from(format!("row-marker-{id}")))
        .flex_none()
        .flex()
        .items_center()
        .role(gpui::Role::Group)
        .aria_label(format!("{} · {label}", strings.summary_priority))
        .when(task.priority != fern_core::Priority::None, |el| {
            el.tooltip(Tooltip::text(label))
        })
        .child(child)
}

/// FileText occupies exactly the same 16 px as a task checkbox.
pub fn note_marker(task: &Task, theme: &theme::Theme) -> Div {
    let id = task.id;
    let tint = task_rows::priority_color(task.priority, theme);
    div()
        .size(px(16.))
        .flex_none()
        .when(tint.is_some(), |el| {
            el.debug_selector(move || format!("tinted-note-{id}"))
        })
        .child(Icon::new(IconName::FileText).color(tint.map_or(Color::Muted, Color::Custom)))
}

/// Keep the title and its metadata on one line when they fit. Wrapping the
/// metadata as a unit lets the title use the whole first line on narrow panes.
/// The flex basis is a preferred width, so even deeply indented rows can shrink.
pub fn content(title: impl IntoElement, metadata: impl IntoElement) -> ui::HorizontalStack {
    h_flex()
        .flex_1()
        .min_w_0()
        .flex_wrap()
        .gap_x(px(8.))
        .gap_y(px(2.))
        .py(px(6.))
        .child(
            div()
                .min_w_0()
                .flex_grow(1.)
                .flex_basis(px(164.))
                .child(title),
        )
        .child(metadata)
}

pub const TITLE_LINES: usize = 2;
pub const TITLE_LINE_HEIGHT: Pixels = px(19.);

/// Allow a second line for longer names while bounding even a pasted paragraph.
pub fn title(label: Label) -> Div {
    div()
        .min_w_0()
        .max_w_full()
        .line_height(TITLE_LINE_HEIGHT)
        .line_clamp(TITLE_LINES)
        .text_ellipsis()
        .child(label)
}

/// Groups of badges may wrap independently on rows with several dates, tags
/// or progress indicators. Never hide a partially visible control at the edge.
pub fn metadata() -> ui::HorizontalStack {
    h_flex()
        .min_w_0()
        .max_w_full()
        .flex_wrap()
        .gap_x(px(5.))
        .gap_y(px(3.))
}

/// Keep reminder and repeat indicators beside the date when metadata wraps.
pub fn schedule(task: &Task, closed_view: bool) -> ui::HorizontalStack {
    h_flex()
        .min_w_0()
        .max_w_full()
        .gap_0p5()
        .when(!task.reminders.is_empty() && !closed_view, |row| {
            row.child(
                Icon::new(IconName::AlarmClock)
                    .size(IconSize::XSmall)
                    .color(if task.constant_reminder {
                        Color::Accent
                    } else {
                        Color::Muted
                    }),
            )
        })
        .when(task.repeat.is_some(), |row| {
            row.child(
                Icon::new(IconName::Repeat)
                    .size(IconSize::XSmall)
                    .color(Color::Accent),
            )
        })
}

/// Width limits for secondary labels. Keep the compact layout's title space,
/// then let both the project and the tag chips use a wider column.
pub struct LabelWidths {
    pub tags: Pixels,
    pub project: Pixels,
}

pub fn label_widths(row_width: Pixels, has_tags: bool) -> LabelWidths {
    let extra = (row_width - px(480.)).clamp(px(0.), px(160.));
    LabelWidths {
        tags: px(144.) + extra * 0.4,
        project: if has_tags {
            px(80.) + extra * 0.6
        } else {
            px(120.) + extra * 0.5
        },
    }
}

/// Show the first two tags and a count. Keep the complete set available on hover.
pub fn tags(tags: &[String], max_width: Pixels, color: impl Fn(&str) -> Hsla) -> Stateful<ui::HorizontalStack> {
    const VISIBLE: usize = 2;
    let remaining = tags.len().saturating_sub(VISIBLE);
    h_flex()
        .id("row-tags")
        .min_w_0()
        .max_w(max_width)
        .gap_1()
        .tooltip(Tooltip::text(tags.join(", ")))
        .children(
            tags.iter()
                .take(VISIBLE)
                .map(|name| Chip::new(name.clone(), color(name)).truncate()),
        )
        .when(remaining > 0, |row| {
            row.child(
                div().flex_none().child(
                    Label::new(format!("+{remaining}"))
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                ),
            )
        })
}

pub fn project(name: SharedString, max_width: Pixels) -> Stateful<Div> {
    div()
        .id("row-project")
        .min_w_0()
        .max_w(max_width)
        .child(
            Label::new(name)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate_with_tooltip("project-name"),
        )
}

/// Keep the full date or range available even if a narrow row shortens the label.
pub fn due_button(
    id: SharedString,
    task: &Task,
    label: String,
    header_day: Option<chrono::NaiveDate>,
    color: Color,
    strings: &Strings,
    cx: &App,
) -> Stateful<Div> {
    let tip = match task.due_date {
        Some(start) if task.end_date.is_some_and(|end| end > start) => label.clone(),
        Some(date) => calendar::format_date(date, strings, cx),
        None => label.clone(),
    };
    // Keep an all-day task's countdown toggle available without repeating the heading.
    let text = if task.due_date.is_some_and(|date| {
        header_day == Some(date) && task.end_date.is_none_or(|end| end == date)
    }) {
        task.due_time.map(|time| calendar::format_time(time, strings, cx))
    } else {
        Some(label)
    };
    let hover = cx.theme().colors().element_hover;
    div()
        .id(id)
        .min_w_0()
        .max_w(px(170.))
        .px(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(Tooltip::text(format!(
            "{tip} · {}",
            strings.show_countdown_mode
        )))
        .map(|button| match text {
            Some(label) => button.child(Label::new(label).size(LabelSize::Small).color(color).truncate()),
            None => button
                .flex()
                .items_center()
                .justify_center()
                .size(px(18.))
                .child(Icon::new(IconName::CalendarDays).size(IconSize::XSmall).color(color)),
        })
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

pub fn horizon(label: String, past: bool, closed: bool, cx: &App) -> Div {
    let (fg, bg, border) = task_rows::horizon_badge_style(past, closed, cx.theme());
    div()
        .min_w_0()
        .max_w_full()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .color(Color::Custom(fg))
                .truncate(),
        )
}

pub fn deadline(
    id: SharedString,
    task: &Task,
    (label, tone, warning): (String, DeadlineTone, Option<&str>),
    strings: &Strings,
    cx: &App,
) -> Stateful<ui::HorizontalStack> {
    let color = match tone {
        DeadlineTone::Error => Color::Error,
        DeadlineTone::Warning => Color::Warning,
        DeadlineTone::Muted => Color::Muted,
    };
    let tip = match (warning, task.deadline) {
        (Some(warn), Some(date)) => format!(
            "{}: {} · {warn}",
            strings.deadline,
            calendar::format_date(date, strings, cx)
        ),
        (Some(warn), None) => warn.to_owned(),
        (None, Some(date)) => format!(
            "{}: {}",
            strings.deadline,
            calendar::format_date(date, strings, cx)
        ),
        (None, None) => strings.deadline.to_owned(),
    };
    h_flex()
        .id(id)
        .min_w_0()
        .max_w_full()
        .gap_0p5()
        .px(px(2.))
        .rounded(px(4.))
        .tooltip(Tooltip::text(tip))
        .child(
            Icon::new(IconName::Target)
                .size(IconSize::XSmall)
                .color(color),
        )
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(color)
                .truncate(),
        )
}
