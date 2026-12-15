//! Closing a menu immediately releases its handlers, input fields and focus.
//! Only the frame and scrim fade away. Never keep a snapshot of private text,
//! replay controls, or block the next click while a panel is disappearing.
use std::{cell::RefCell, collections::HashMap};

use gpui::{
    App, Bounds, BoxShadow, Global, GlobalElementId, IntoElement, Pixels, RenderOnce,
    Styled, Window, WindowId, canvas, fill, point, px,
};
use theme::ActiveTheme as _;

use super::{FAST, Instant, ease, elapsed, state};

struct Panel {
    id: GlobalElementId,
    bounds: Bounds<Pixels>,
    kind: Surface,
}

enum Surface {
    Panel(f32, f32),
    Scrim(f32),
}

/// Popovers may be deferred, so collect bounds in prepaint and compare them
/// in paint once all the window's layers have been positioned.
#[derive(Default)]
struct Current(RefCell<HashMap<WindowId, Vec<Panel>>>);
impl Global for Current {}

#[derive(Default)]
struct Frames {
    previous: Vec<Panel>,
    fading: Vec<(Panel, Instant)>,
}

pub fn panel_edge(x: f32, y: f32) -> impl IntoElement {
    marker(Surface::Panel(x, y))
}

pub fn scrim(alpha: f32) -> impl IntoElement {
    marker(Surface::Scrim(alpha))
}

fn marker(kind: Surface) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let Some(frame) = cx.try_global::<Current>() else { return };
            let mut collectors = frame.0.borrow_mut();
            let Some(stack) = collectors.get_mut(&window.window_handle().window_id()) else { return };
            let key = match kind { Surface::Panel(..) => "panel", Surface::Scrim(_) => "scrim" };
            window.with_global_id(key.into(), |id, _| {
                stack.push(Panel { id: id.clone(), bounds, kind });
            });
        },
        |_, (), _, _| {},
    ).absolute().inset_0()
}

/// A paint-only child of the host window. No active transitions means no
/// requested frames. Activity in another window cannot consume these bounds.
#[derive(IntoElement)]
pub struct PanelExits;

impl RenderOnce for PanelExits {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = window.window_handle().window_id();
        if !cx.has_global::<Current>() { cx.set_global(Current::default()); }
        cx.global::<Current>().0.borrow_mut().insert(handle, Vec::new());
        canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                let current = cx.global::<Current>().0.borrow_mut().remove(&handle).unwrap_or_default();
                if cx.reduce_motion() { return; }
                let now = cx.background_executor().now();
                state(window, "panel-exits", |previous: Option<Frames>, window| {
                    let mut frames = previous.unwrap_or_default();
                    for panel in frames.previous {
                        if !current.iter().any(|other| other.id == panel.id) {
                            frames.fading.push((panel, now));
                        }
                    }
                    frames.fading.retain(|(panel, start)| {
                        let phase = elapsed(*start, now, FAST);
                        if phase >= 1. || current.iter().any(|other| other.id == panel.id) {
                            return false;
                        }
                        let remaining = 1. - ease(phase);
                        match panel.kind {
                            Surface::Scrim(alpha) => {
                                // Replacing a dialog should not stack two dim backgrounds.
                                if current.iter().any(|other| matches!(other.kind, Surface::Scrim(_))) {
                                    return false;
                                }
                                window.paint_quad(fill(panel.bounds, gpui::black().opacity(alpha * remaining)));
                            }
                            Surface::Panel(x, y) => {
                                let colors = cx.theme().colors();
                                let mut bounds = panel.bounds;
                                bounds.origin += point(px(x * (1. - remaining)), px(y * (1. - remaining)));
                                window.paint_drop_shadows(bounds, px(8.).into(), &[
                                    BoxShadow::new(px(0.), px(4.), gpui::black().opacity(0.13 * remaining))
                                        .blur_radius(px(12.)),
                                ]);
                                window.paint_quad(fill(bounds, colors.elevated_surface_background.opacity(0.32 * remaining))
                                    .corner_radii(px(8.)).border_widths(px(1.))
                                    .border_color(colors.border.opacity(remaining)));
                            }
                        }
                        true
                    });
                    frames.previous = current;
                    if !frames.fading.is_empty() { window.request_animation_frame(); }
                    ((), frames)
                });
            },
        ).absolute().inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;
    use gpui::{Modifiers, TestAppContext};

    struct Host {
        open: bool,
        clicks: usize,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().relative().size_full()
                .child(div().id("target").size_full()
                    .on_click(cx.listener(|this, _, _, _| this.clicks += 1)))
                .when(self.open, |el| el.child(crate::Modal::new("dialog").child("Content")))
                .child(PanelExits)
        }
    }

    #[gpui::test]
    fn closed_panel_releases_input_immediately_then_stops_drawing(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let (host, cx) = cx.add_window_view(|_, _| Host { open: true, clicks: 0 });
        cx.executor().advance_clock(FAST);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        host.update(cx, |host, cx| {
            host.open = false;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!cx.update(|window, _| window.painted_quads()).is_empty());
        cx.simulate_click(point(px(30.), px(30.)), Modifiers::default());
        cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 1));
        cx.executor().advance_clock(FAST);
        assert!(cx.update(|window, cx| window.simulate_next_frame(cx)) > 0);
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0);
        assert!(cx.update(|window, _| window.painted_quads()).is_empty());
    }
}
