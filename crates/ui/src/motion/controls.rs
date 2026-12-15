use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, BoxShadow, ElementId, Hsla, IntoElement, MouseButton,
    Pixels, StatefulInteractiveElement, Styled, Window, canvas, fill, point, px, size,
};

use super::{MICRO, NORMAL, Track, state, tint, values};

#[derive(Clone, Copy, Default)]
struct Pointer {
    hover: bool,
    down: bool,
}

struct ControlState {
    pointer: Rc<Cell<Pointer>>,
    amount: Track<2>,
}

/// A button face is drawn behind the label at its natural size. Only the paint
/// contracts on press. The full target remains available to the pointer.
pub struct Feedback {
    pointer: Rc<Cell<Pointer>>,
    owner: gpui::EntityId,
    pub hover: f32,
    pub press: f32,
}

impl Feedback {
    pub fn new(id: ElementId, window: &mut Window, cx: &App) -> Self {
        let now = cx.background_executor().now();
        state(window, id, |s: Option<ControlState>, window| {
            let mut s = s.unwrap_or_else(|| ControlState {
                pointer: Rc::default(),
                amount: Track::at([0.; 2], now),
            });
            let pointer = s.pointer.get();
            let target = [f32::from(pointer.hover), f32::from(pointer.down && !cx.reduce_motion())];
            let [hover, press] = s.amount.update(target, now, MICRO, cx.reduce_motion());
            if [hover, press] != target {
                window.request_animation_frame();
            }
            (Self { pointer: s.pointer.clone(), owner: window.current_view(), hover, press }, s)
        })
    }

    pub fn hovered(&self) -> bool { self.pointer.get().hover }

    pub fn bind<E: StatefulInteractiveElement>(self, el: E) -> E {
        let owner = self.owner;
        let hover = self.pointer.clone();
        let press = self.pointer.clone();
        let release = self.pointer.clone();
        el.on_hover(move |on, _, cx| {
            let previous = hover.get();
            hover.set(Pointer { hover: *on, down: *on && previous.down });
            cx.notify(owner);
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            press.set(Pointer { hover: true, down: true });
            cx.notify(owner);
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            if release.get().down {
                release.set(Pointer { down: false, ..release.get() });
                cx.notify(owner);
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            if self.pointer.get().down {
                self.pointer.set(Pointer::default());
                cx.notify(owner);
            }
        })
    }

    pub fn surface(&self, base: Hsla, hover: Hsla, border: Option<Hsla>) -> impl IntoElement + use<> {
        let press = self.press;
        let color = tint(base, hover, self.hover).opacity(1. - 0.12 * press);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let inset_x = (bounds.size.width * 0.015).min(px(2.)) * press;
                let inset_y = bounds.size.height * (0.025 * press);
                let frame = Bounds::new(
                    bounds.origin + point(inset_x, inset_y),
                    bounds.size - size(inset_x * 2., inset_y * 2.),
                );
                let mut quad = fill(frame, color).corner_radii(px(6.));
                if let Some(border) = border {
                    quad = quad.border_widths(px(1.)).border_color(border);
                }
                window.paint_quad(quad);
            },
        ).absolute().inset_0()
    }
}

/// A selected child reports its bounds in prepaint. A sibling behind the children
/// paints the interpolated selection in parent-local coordinates, including variable
/// label widths and padding. No hitboxes, remeasurement or timers are needed.
#[derive(Clone, Default)]
pub struct Indicator(Rc<Cell<Option<Bounds<Pixels>>>>);

impl Indicator {
    pub fn marker(&self) -> impl IntoElement + use<> {
        let marker = self.0.clone();
        canvas(move |bounds, _, _| marker.set(Some(bounds)), |_, (), _, _| {})
            .absolute().inset_0()
    }

    pub fn background(
        &self, id: ElementId, color: Hsla, border: Option<Hsla>, radius: Pixels,
    ) -> impl IntoElement + use<> {
        let marker = self.0.clone();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let Some(target) = marker.get() else { return };
                let delta = target.origin - bounds.origin;
                let [x, y, w, h] = values(
                    id,
                    [delta.x.into(), delta.y.into(), target.size.width.into(), target.size.height.into()],
                    NORMAL, window, cx,
                );
                let frame = Bounds::new(
                    bounds.origin + point(px(x), px(y)), size(px(w), px(h)),
                );
                let mut quad = fill(frame, color).corner_radii(radius);
                if let Some(border) = border {
                    window.paint_drop_shadows(frame, radius.into(), &[
                        BoxShadow::new(px(0.), px(1.), gpui::black().opacity(0.10)).blur_radius(px(3.))
                    ]);
                    quad = quad.border_widths(px(1.)).border_color(border);
                }
                window.paint_quad(quad);
            },
        ).absolute().inset_0()
    }
}

/// Two halves of a play triangle become the two pause bars. Its layout and
/// center of mass stay fixed while the click action switches immediately.
#[derive(IntoElement)]
pub struct Playback {
    pub playing: bool,
    pub size: Pixels,
    pub color: Hsla,
}

impl gpui::RenderOnce for Playback {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = super::value("playback", f32::from(self.playing), NORMAL, window, cx);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let p = |x: f32, y: f32| bounds.origin + point(
                    bounds.size.width * (x / 20.), bounds.size.height * (y / 20.),
                );
                let mid = super::mix(11., 8., t);
                let far = super::mix(11., 12., t);
                let inner = super::mix(6.5, 3., t);
                let tip = super::mix(10., 3., t);
                for points in [
                    [p(4., 3.), p(mid, inner), p(mid, 20. - inner), p(4., 17.)],
                    [p(far, inner), p(super::mix(18., 16., t), tip),
                     p(super::mix(18., 16., t), 20. - tip), p(far, 20. - inner)],
                ] {
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(points[0]);
                    for point in &points[1..] { path.line_to(*point); }
                    path.close();
                    if let Ok(shape) = path.build() {
                        window.paint_path(shape, self.color);
                    }
                }
            },
        ).size(self.size)
    }
}
