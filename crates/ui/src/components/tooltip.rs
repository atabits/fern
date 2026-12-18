use gpui::{AnyView, App, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};
use theme::ActiveTheme;

/// A small text tooltip. Use with `.tooltip(Tooltip::text("…"))` on a stateful element.
pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    pub fn text(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let phase = crate::motion::enter("tooltip", crate::motion::MICRO, window, cx);
        div()
            .debug_selector(|| "tooltip".to_owned())
            .opacity(crate::motion::ease(phase))
            // A tooltip wider than its window cannot be repositioned into view.
            .max_w((window.viewport_size().width - px(16.)).max(px(0.)))
            .whitespace_normal()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .bg(colors.elevated_surface_background)
            .border_1()
            .border_color(colors.border)
            .shadow_lg()
            .text_color(colors.text)
            .text_size(px(12.))
            .child(self.text.clone())
    }
}

#[cfg(test)]
#[gpui::test]
fn long_tooltip_wraps_inside_the_viewport(cx: &mut gpui::TestAppContext) {
    // A window root always fills the viewport. Measure a content-sized child as on hover.
    struct Host(gpui::Entity<Tooltip>);
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().flex().items_start().child(self.0.clone())
        }
    }

    cx.update(theme::init);
    let tip = cx.new(|_| Tooltip { text: "Short".into() });
    let (_, cx) = cx.add_window_view(|_, _| Host(tip.clone()));
    cx.simulate_resize(gpui::size(px(320.), px(240.)));
    cx.run_until_parked();
    let one_line = cx.debug_bounds("tooltip").unwrap().size.height;
    for title in ["West–East 東京 Обсуждение ".repeat(8), "Worldwide12345".repeat(17)] {
        tip.update(cx, |tip, cx| {
            tip.text = title.into();
            cx.notify();
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("tooltip").unwrap();
        assert!(bounds.size.width <= px(304.));
        assert!(bounds.size.height > one_line);
    }
}

/// Which side of its element a `with_tip` tooltip shows on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipSide {
    Above,
    Below,
}

/// A tooltip centered over or under its element while it is hovered, as the original's buttons
/// show theirs (GPUI's own tooltips follow the pointer). `key` must be unique among the view's
/// elements; `el` must have room to be `relative()`.
pub fn with_tip<E: gpui::StatefulInteractiveElement + Styled + ParentElement + IntoElement>(
    el: E,
    key: impl Into<gpui::ElementId>,
    text: impl Into<SharedString>,
    side: TipSide,
    window: &mut Window,
    cx: &mut App,
) -> E {
    let key = key.into();
    let hovered = window.use_keyed_state(key.clone(), cx, |_, _| false);
    let shown = *hovered.read(cx);
    let element = el.on_hover(move |on, _, cx| {
        hovered.update(cx, |state, cx| {
            if *state != *on {
                *state = *on;
                cx.notify();
            }
        })
    });
    let amount = tip_visibility(key, shown, window, cx);
    attach_tip(element, amount, text.into(), side, cx)
}

pub(super) fn tip_visibility(key: gpui::ElementId, shown: bool, window: &mut Window, cx: &App) -> f32 {
    crate::motion::value((key, "tip"), f32::from(shown), crate::motion::MICRO, window, cx)
}

pub(super) fn attach_tip<E: Styled + ParentElement + IntoElement>(
    el: E, amount: f32, text: SharedString, side: TipSide, cx: &App,
) -> E {
    use gpui::prelude::FluentBuilder as _;
    let colors = cx.theme().colors();
    let tip = div()
        .px_2()
        .py_1()
        .rounded(px(6.))
        .bg(colors.elevated_surface_background)
        .border_1()
        .border_color(colors.border)
        .shadow_lg()
        .text_color(colors.text)
        .text_size(px(12.))
        .whitespace_nowrap()
        .child(text);
    el.relative()
        .when(amount > 0., |el| {
            let place = div().absolute().left(px(-200.)).right(px(-200.)).flex().justify_center();
            let place = match side {
                TipSide::Above => place.bottom(gpui::relative(1.)).pb(px(6.)),
                TipSide::Below => place.top(gpui::relative(1.)).pt(px(6.)),
            };
            let offset = if side == TipSide::Above { 2. } else { -2. };
            let tip = crate::motion::offset(tip.opacity(amount), 0., offset * (1. - amount));
            el.child(place.child(gpui::deferred(tip).priority(3)))
        })
}
