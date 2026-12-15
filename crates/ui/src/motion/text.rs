use gpui::{
    App, Bounds, ElementId, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce,
    Styled, Window, canvas, div, fill, point, prelude::FluentBuilder, px, size,
};
use icons::IconName;

use super::{FAST, NORMAL, change, ease, offset, value};
use crate::{Color, Icon, IconSize, Label, LabelSize};

/// A disclosure arrow lives in the keyed row it describes.
#[derive(IntoElement)]
pub struct Disclosure {
    collapsed: bool,
    color: Color,
    size: IconSize,
    hover: Option<(gpui::SharedString, Color)>,
}

pub fn disclosure(collapsed: bool) -> Disclosure {
    Disclosure { collapsed, color: Color::Muted, size: IconSize::XSmall, hover: None }
}

impl Disclosure {
    pub fn group_hover_color(mut self, group: impl Into<gpui::SharedString>, color: impl Into<Color>) -> Self {
        self.hover = Some((group.into(), color.into()));
        self
    }

    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }

    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let amount = value("disclosure-angle", f32::from(!self.collapsed), FAST, window, cx);
        Icon::new(IconName::ChevronRight)
            .size(self.size)
            .color(self.color)
            .rotate(std::f32::consts::FRAC_PI_2 * amount)
            .when_some(self.hover, |el, (group, color)| el.group_hover_color(group, color))
    }
}

/// A line constrained to the actual (possibly truncated) title.
pub fn strike(progress: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let rect = Bounds::new(
                point(bounds.left(), bounds.center().y),
                size(bounds.size.width * progress.clamp(0., 1.), px(1.)),
            );
            window.paint_quad(fill(rect, color));
        },
    ).absolute().inset_0()
}

/// Animate only changed digits, aligned by place value. Separators keep their position.
#[derive(IntoElement)]
pub struct Counter {
    id: ElementId,
    text: String,
    size: LabelSize,
    color: Color,
    weight: Option<FontWeight>,
}

impl Counter {
    pub fn new(id: impl Into<ElementId>, text: impl ToString) -> Self {
        Self {
            id: id.into(), text: text.to_string(), size: LabelSize::Default,
            color: Color::Default, weight: None,
        }
    }

    pub fn size(mut self, size: LabelSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }

    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }
}

impl RenderOnce for Counter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let transition = change(self.id, self.text.clone(), NORMAL, window, cx);
        let label = |text: String| Label::new(text).size(self.size).color(self.color)
            .when_some(self.weight, |el, w| el.weight(w));
        let Some((old, t)) = transition else {
            return label(self.text).into_any_element();
        };
        let direction = if (old.len(), &old) < (self.text.len(), &self.text) { 1. } else { -1. };
        let advance = f32::from(self.size.pixels()) * 0.62 * direction;
        let t = ease(t);
        let count = self.text.chars().count();
        let mut row = div().flex().flex_row().items_center().overflow_hidden();
        for (i, glyph) in self.text.chars().enumerate() {
            let last = old.chars().rev().nth(count - 1 - i);
            if Some(glyph) == last || !glyph.is_ascii_digit() {
                row = row.child(label(glyph.to_string()));
                continue;
            }
            row = row.child(div().relative()
                .child(offset(div().opacity(t).child(label(glyph.to_string())), 0., advance * (1. - t)))
                .when_some(last, |el, last| el.child(
                    div().absolute().top(px(-t * advance)).left_0().opacity(1. - t)
                        .child(label(last.to_string())),
                )));
        }
        row.into_any_element()
    }
}
