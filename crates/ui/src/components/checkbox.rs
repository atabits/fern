use std::time::Duration;
use web_time::Instant;

use gpui::{
    App, Bounds, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, Pixels, RenderOnce, StatefulInteractiveElement, Styled, Window, canvas, div, fill,
    point, prelude::FluentBuilder as _, px, size,
};
use theme::ActiveTheme;

use crate::traits::ClickHandler;
use crate::{Clickable, Icon, IconName, IconSize, Toggleable};

pub const CHECKBOX_COMPLETION_DURATION: Duration = Duration::from_millis(180);

/// A square checkbox. A custom `tint` colors the border and fills the box lightly, which is how
/// task priorities are shown.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    dismissed: bool,
    in_progress: bool,
    lines: bool,
    tint: Option<Hsla>,
    size: Pixels,
    on_click: Option<ClickHandler>,
    accent: bool,
    check_mark: CheckMark,
}

enum CheckMark {
    Icon,
    Stroke(Option<Instant>),
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), checked: false, dismissed: false, in_progress: false, lines: false, tint: None, size: px(16.), on_click: None, accent: false, check_mark: CheckMark::Icon }
    }

    pub fn tint(mut self, tint: Option<Hsla>) -> Self {
        self.tint = tint;
        self
    }

    /// A muted box with a cross, for tasks closed as "Won't Do".
    pub fn dismissed(mut self, dismissed: bool) -> Self {
        self.dismissed = dismissed;
        self
    }

    /// An active "In Progress" task: half-filled indicator inside the box.
    pub fn in_progress(mut self, in_progress: bool) -> Self {
        self.in_progress = in_progress;
        self
    }

    /// Lines inside the open box, as the original marks a task kept as a checklist.
    pub fn lines(mut self, lines: bool) -> Self {
        self.lines = lines;
        self
    }

    /// Checked in the accent color, as the original's settings boxes are (tasks are grey).
    pub fn accent(mut self) -> Self {
        self.accent = true;
        self
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// A filled task checkbox with a drawn check. The outline never changes size.
    pub fn animate_completion(mut self, started: Option<Instant>) -> Self {
        self.check_mark = CheckMark::Stroke(started);
        self
    }
}

impl Toggleable for Checkbox {
    fn toggle_state(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

impl Clickable for Checkbox {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        if self.dismissed {
            return div()
                .id(self.id)
                .size(self.size)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .border_1()
                .border_color(self.tint.unwrap_or(colors.text_muted.opacity(0.6)))
                .bg(colors.text_muted.opacity(0.25))
                .cursor_pointer()
                .child(Icon::new(IconName::X)
                    .size(IconSize::Custom(self.size - px(2.)))
                    .color(colors.text_muted))
                .when_some(self.on_click, |el, handler| el.on_click(handler));
        }
        if let CheckMark::Stroke(started) = self.check_mark {
            let progress_color = self.tint.unwrap_or(colors.accent);
            let border = if !self.checked && self.in_progress { progress_color } else { self.tint.unwrap_or(colors.checkbox_border) };
            let border = crate::motion::color(self.id.clone(), border, crate::motion::NORMAL, window, cx);
            return div()
                .id(self.id)
                .size(self.size)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.5))
                .overflow_hidden()
                .cursor_pointer()
                .when(self.checked, |el| {
                    el.child(check_stroke(
                        started,
                        border,
                        self.tint,
                        progress_color,
                        colors.icon_on_accent,
                    ))
                })
                .when(!self.checked, |el| {
                    el.border_1()
                        .border_color(border)
                        .when(self.tint.is_some(), |el| el.bg(border.opacity(0.12)))
                        .when(self.in_progress && self.tint.is_none(), |el| el.bg(progress_color.opacity(0.12)))
                        .hover(|style| style.border_color(colors.accent).bg(colors.accent.opacity(0.08)))
                        .active(|style| style.bg(colors.accent.opacity(0.18)))
                        .when(self.in_progress && !self.lines, |el| {
                            el.items_end().child(div().w_full().h(self.size * 0.44).bg(progress_color.opacity(0.75)))
                        })
                        .when(self.lines, |el| {
                            el.child(div().flex().flex_col().gap(px(2.)).children(
                                (0..3).map(|_| div().w(self.size * 0.45).h(px(1.)).bg(border)),
                            ))
                        })
                })
                .when_some(self.on_click, |el, handler| el.on_click(handler));
        }
        let fill = if self.accent { colors.accent } else { colors.text_muted.opacity(0.6) };
        let progress_color = self.tint.unwrap_or(colors.accent);
        let border = self.tint.unwrap_or(if self.checked {
            fill
        } else if self.in_progress {
            colors.accent
        } else {
            colors.checkbox_border
        });
        div()
            .id(self.id)
            .size(self.size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .overflow_hidden()
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .when(self.checked, |el| el.bg(fill).child(
                Icon::new(IconName::Check)
                    .size(IconSize::Custom(self.size - px(2.)))
                    .color(if self.accent { colors.icon_on_accent } else { colors.background }),
            ))
            .when(!self.checked && self.in_progress && !self.lines, |el| {
                el.bg(progress_color.opacity(0.14))
                    .items_end()
                    .child(div().w_full().h(self.size * 0.44).bg(progress_color.opacity(0.75)))
            })
            .when(self.lines && !self.checked, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children((0..3).map(|_| div().w(self.size * 0.45).h(px(1.)).bg(border))),
                )
            })
            .when_some(self.tint.filter(|_| !self.checked && !self.in_progress), |el, tint| el.bg(tint.opacity(0.15)))
            .when_some(self.on_click, |el, handler| el.on_click(handler))
    }
}

fn check_stroke(started: Option<Instant>, border: Hsla, tint: Option<Hsla>, accent: Hsla, ink: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let progress = match started {
                Some(started) if !cx.reduce_motion() => {
                    (cx.background_executor().now().saturating_duration_since(started).as_secs_f32()
                        / CHECKBOX_COMPLETION_DURATION.as_secs_f32()).min(1.)
                }
                _ => 1.,
            };
            if progress < 1. {
                window.request_animation_frame();
            }

            // The fill settles first; the check follows a moment later. All paint stays in
            // the original box, including its border, so neither phase changes the layout.
            let ease_out = crate::motion::ease;
            // Keep the 16px click target. Only the painted square dips on contact.
            let dip = (progress / 0.36).min(1.) * std::f32::consts::PI;
            let bounds = bounds.dilate(-bounds.size.width * (0.055 * dip.sin()));
            let filled = ease_out(progress / 0.65);
            if let Some(tint) = tint {
                window.paint_quad(fill(bounds, tint.opacity(0.12 * (1. - filled))).corner_radii(px(3.5)));
            }
            window.paint_quad(
                fill(bounds, accent.opacity(filled))
                    .corner_radii(px(3.5))
                    .border_widths(px(1.))
                    .border_color(border.blend(accent.opacity(filled))),
            );
            let stroke = ease_out((progress - 0.16) / 0.84);
            if stroke <= 0. { return; }

            let center = bounds.center();
            let side = bounds.size.width.min(bounds.size.height);
            let start = point(center.x - side * 0.23, center.y + side * 0.01);
            let bend = point(center.x - side * 0.075, center.y + side * 0.17);
            let end = point(center.x + side * 0.25, center.y - side * 0.18);
            let tip = if stroke <= 0.32 {
                start + (bend - start) * (stroke / 0.32)
            } else {
                bend + (end - bend) * ((stroke - 0.32) / 0.68)
            };
            let width = side * 0.115;
            let mut path = PathBuilder::stroke(width);
            path.move_to(start);
            if stroke > 0.32 { path.line_to(bend); }
            path.line_to(tip);
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
            // Round caps and join keep a small check crisp without adding a font glyph.
            let radius = width / 2.;
            for at in [Some(start), (stroke > 0.32).then_some(bend), Some(tip)].into_iter().flatten() {
                window.paint_quad(fill(
                    Bounds::new(at - point(radius, radius), size(width, width)), ink,
                ).corner_radii(radius));
            }
        },
    )
    .size_full()
}
