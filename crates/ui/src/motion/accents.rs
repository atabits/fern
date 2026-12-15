use super::{FAST, FLOURISH, NORMAL, ease, enter, offset, value};
use crate::prelude::*;
use gpui::Hsla;

/// A bar that grows from the baseline while keeping its track at full size.
#[derive(IntoElement)]
pub struct Bar {
    amount: f32,
    color: Hsla,
    vertical: bool,
}

impl Bar {
    pub fn horizontal(fraction: f32, color: Hsla) -> Self {
        Self { amount: fraction.clamp(0., 1.), color, vertical: false }
    }

    pub fn vertical(height: f32, color: Hsla) -> Self {
        Self { amount: height.max(0.), color, vertical: true }
    }
}

impl RenderOnce for Bar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let start = ease(enter("bar-in", FLOURISH, window, cx));
        let amount = value("bar-value", self.amount, NORMAL, window, cx) * start;
        if self.vertical {
            div().w_full().h(px(amount)).rounded(px(3.)).bg(self.color)
        } else {
            div().h_full().w(gpui::relative(amount)).rounded_full().bg(self.color)
        }
    }
}

#[derive(IntoElement)]
struct Notice {
    id: ElementId,
    child: AnyElement,
}

/// Brief lateral feedback only on appearance. The message remains readable if
/// the user requests reduced motion.
pub fn alert(id: impl Into<ElementId>, child: impl IntoElement) -> impl IntoElement {
    Notice { id: id.into(), child: child.into_any_element() }
}

impl RenderOnce for Notice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = enter(self.id, NORMAL, window, cx);
        offset(self.child, 3.5 * (1. - t) * (t * std::f32::consts::TAU * 2.).sin(), 0.)
    }
}

#[derive(IntoElement)]
pub struct Pin {
    pub size: IconSize,
    pub color: Color,
}

impl RenderOnce for Pin {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let amount = ease(enter("pin-in", FAST, window, cx));
        Icon::new(IconName::Pin).size(self.size).color(self.color)
            .rotate((1. - amount) * -0.75).scale(0.7 + 0.3 * amount)
    }
}

/// Non-occluding paint under custom task rows. Input stays on the row.
#[derive(IntoElement)]
pub struct Hover(pub Hsla);

impl RenderOnce for Hover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let feedback = super::Feedback::new("row-hover".into(), window, cx);
        let shade = self.0.opacity(feedback.hover);
        feedback.bind(div().id("hover-fill").absolute().inset_0().rounded(px(6.)).bg(shade))
    }
}

#[derive(IntoElement)]
pub struct CopyMark(pub bool);

impl RenderOnce for CopyMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = value("copied", f32::from(self.0), NORMAL, window, cx);
        let layer = |icon, color, visible: f32, turn| {
            div().absolute().inset_0().opacity(visible)
                .child(Icon::new(icon).size(IconSize::Small).color(color)
                    .scale(0.65 + 0.35 * visible).rotate(turn))
        };
        div().relative().flex_none().size(IconSize::Small.pixels())
            .child(layer(IconName::Copy, Color::Muted, 1. - t, 0.26 * t))
            .child(layer(IconName::Check, Color::Accent, t, -0.26 * (1. - t)))
    }
}
