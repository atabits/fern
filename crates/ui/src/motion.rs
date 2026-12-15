//! Small, interruptible transitions. State belongs to the GPUI element, not the domain
//! object: deleting an element or closing a window drops its clock automatically.
//! Use stable IDs within the current parent. Measurements and hit testing stay in GPUI.
mod surfaces;
pub use surfaces::{PanelExits, panel_edge, scrim};
mod accents;
pub use accents::{Bar, CopyMark, Hover, Pin, alert};
mod controls;
mod text;
pub use text::{Counter, Disclosure, disclosure, strike};
pub use controls::Feedback;
pub use controls::{Indicator, Playback};

use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, Pixels, Point, Rgba, Window, point, px,
};
pub use web_time::Instant;
use gpui::{RenderOnce, Styled};

pub const MICRO: Duration = Duration::from_millis(80);
pub const FAST: Duration = Duration::from_millis(125);
pub const NORMAL: Duration = Duration::from_millis(175);
pub const PANEL: Duration = Duration::from_millis(220);
pub const FLOURISH: Duration = Duration::from_millis(440);

pub fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Interpolate RGB channels, including alpha. Interpolating hue directly makes gray
/// to green pass through unrelated colors.
pub fn tint(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0. { return a; }
    if t >= 1. { return b; }
    let (a, b) = (a.to_rgb(), b.to_rgb());
    Rgba {
        r: mix(a.r, b.r, t),
        g: mix(a.g, b.g, t),
        b: mix(a.b, b.b, t),
        a: mix(a.a, b.a, t),
    }.into()
}

pub fn color(
    id: impl Into<ElementId>, target: Hsla, duration: Duration, window: &mut Window, cx: &App,
) -> Hsla {
    let c = target.to_rgb();
    let [r, g, b, a] = values(id, [c.r, c.g, c.b, c.a], duration, window, cx);
    if [r, g, b, a] == [c.r, c.g, c.b, c.a] { target } else { Rgba { r, g, b, a }.into() }
}

pub fn elapsed(start: Instant, now: Instant, duration: Duration) -> f32 {
    if duration.is_zero() {
        1.
    } else {
        (now.saturating_duration_since(start).as_secs_f32() / duration.as_secs_f32()).min(1.)
    }
}

fn state<S: 'static, R>(
    window: &mut Window, id: impl Into<ElementId>,
    update: impl FnOnce(Option<S>, &mut Window) -> (R, S),
) -> R {
    window.with_global_id(id.into(), |key, window| window.with_element_state(key, update))
}

struct Entrance(Option<Instant>);

struct Spin(Instant);

pub fn spin(id: impl Into<ElementId>, window: &mut Window, cx: &App) -> f32 {
    if cx.reduce_motion() || !window.is_visible() || !window.is_window_active() { return 0.; }
    let now = cx.background_executor().now();
    state(window, id, |s: Option<Spin>, window| {
        let s = s.unwrap_or(Spin(now));
        window.request_animation_frame();
        (now.saturating_duration_since(s.0).as_secs_f32().fract() * std::f32::consts::TAU, s)
    })
}

/// Linear phase for an element's first appearance. A disabled animation stays finished
/// if the user re-enables motion while the element is still mounted.
pub fn enter(id: impl Into<ElementId>, duration: Duration, window: &mut Window, cx: &App) -> f32 {
    let now = cx.background_executor().now();
    state(window, id, |s: Option<Entrance>, window| {
        let Some(start) = s.map_or(Some(now), |entry| entry.0) else {
            return (1., Entrance(None));
        };
        let t = if cx.reduce_motion() { 1. } else { elapsed(start, now, duration) };
        if t < 1. {
            window.request_animation_frame();
        }
        (t, Entrance((t < 1.).then_some(start)))
    })
}

/// A retargetable track for use with explicit layout snapshots as well as element state.
/// The caller decides when changes should be animated, e.g. ignore scrolling and resizes.
#[derive(Clone, Copy, Debug)]
pub struct Track<const N: usize> {
    from: [f32; N],
    to: [f32; N],
    start: Instant,
}

impl<const N: usize> Track<N> {
    pub fn at(to: [f32; N], now: Instant) -> Self {
        Self { from: to, to, start: now }
    }

    pub fn sample(&self, now: Instant, duration: Duration) -> [f32; N] {
        let t = elapsed(self.start, now, duration);
        if t >= 1. || self.from == self.to {
            self.to
        } else {
            std::array::from_fn(|i| mix(self.from[i], self.to[i], ease(t)))
        }
    }

    pub fn update(
        &mut self, to: [f32; N], now: Instant, duration: Duration, reduced: bool,
    ) -> [f32; N] {
        if reduced || duration.is_zero() {
            *self = Self::at(to, now);
            return to;
        }
        if self.to != to {
            self.from = self.sample(now, duration);
            self.to = to;
            self.start = now;
        }
        let value = self.sample(now, duration);
        if value == to {
            self.from = to;
        }
        value
    }
}

/// Animate only target *changes*. The first frame always has its final geometry.
pub fn values<const N: usize>(
    id: impl Into<ElementId>, to: [f32; N], duration: Duration, window: &mut Window, cx: &App,
) -> [f32; N] {
    let now = cx.background_executor().now();
    state(window, id, |s: Option<Track<N>>, window| {
        let mut track = s.unwrap_or_else(|| Track::at(to, now));
        let current = track.update(to, now, duration, cx.reduce_motion());
        if current != to {
            window.request_animation_frame();
        }
        (current, track)
    })
}

pub fn value(
    id: impl Into<ElementId>, to: f32, duration: Duration, window: &mut Window, cx: &App,
) -> f32 {
    values(id, [to], duration, window, cx)[0]
}

struct Change<T> {
    value: T,
    previous: Option<(T, Instant)>,
}

/// Returns the previous value and linear progress only during a change.
pub fn change<T: Clone + Eq + 'static>(
    id: impl Into<ElementId>, value: T, duration: Duration, window: &mut Window, cx: &App,
) -> Option<(T, f32)> {
    let now = cx.background_executor().now();
    state(window, id, |s: Option<Change<T>>, window| {
        let mut s = s.unwrap_or_else(|| Change { value: value.clone(), previous: None });
        if s.value != value {
            s.previous = Some((std::mem::replace(&mut s.value, value), now));
        }
        if let Some((old, start)) = &s.previous {
            let t = elapsed(*start, now, duration);
            if t < 1. && !cx.reduce_motion() {
                window.request_animation_frame();
                return (Some((old.clone(), t)), s);
            }
            s.previous = None;
        }
        (None, s)
    })
}

#[derive(IntoElement)]
struct Appearance<E: IntoElement + Styled + 'static> {
    id: ElementId,
    child: E,
    x: f32,
    y: f32,
}

impl<E: IntoElement + Styled + 'static> RenderOnce for Appearance<E> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = ease(enter(self.id, FAST, window, cx));
        offset(self.child.opacity(0.35 + t * 0.65), self.x * (1. - t), self.y * (1. - t))
    }
}

pub fn appear(
    id: impl Into<ElementId>, child: impl IntoElement + Styled + 'static, x: f32, y: f32,
) -> impl IntoElement {
    Appearance { id: id.into(), child, x, y }
}

/// Move just the visual content inside a stable drag target.
#[derive(IntoElement)]
struct Nudge {
    id: ElementId,
    child: AnyElement,
    target: [f32; 2],
}

impl RenderOnce for Nudge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let [x, y] = values(self.id, self.target, FAST, window, cx);
        offset(self.child, x, y)
    }
}

pub fn nudge(id: impl Into<ElementId>, child: impl IntoElement, x: f32, y: f32) -> impl IntoElement {
    Nudge { id: id.into(), child: child.into_any_element(), target: [x, y] }
}

/// Shift at prepaint rather than changing the parent's layout. GPUI records both
/// the hitboxes and the paint commands in the translated coordinate system.
pub fn offset(child: impl IntoElement, x: f32, y: f32) -> impl IntoElement {
    Offset { child: child.into_any_element(), offset: point(px(x), px(y)), reflow: None, reveal: None }
}

/// Animate a retained item only when its collection changed. Ordinary wheel
/// scrolling, moving the window and resizing do not start a transition.
pub fn reflow(
    id: impl Into<ElementId>, revision: u64, child: impl IntoElement,
) -> impl IntoElement {
    Offset {
        child: child.into_any_element(), offset: Point::default(),
        reflow: Some((id.into(), revision)), reveal: None,
    }
}

/// Uncover a page from a normalized focal point without relaying out its children.
/// Both clipping and picking use the same rectangle until the reveal finishes.
pub fn reveal(child: impl IntoElement, focus: Point<f32>, fraction: f32) -> impl IntoElement {
    Offset {
        child: child.into_any_element(),
        offset: Point::default(),
        reflow: None,
        reveal: (fraction < 1.).then_some((focus, fraction.clamp(0., 1.))),
    }
}

struct Placement {
    origin: Point<Pixels>,
    revision: u64,
    shift: Track<2>,
}

impl Placement {
    fn place(&mut self, origin: Point<Pixels>, revision: u64, now: Instant, reduced: bool) -> [f32; 2] {
        if self.revision != revision {
            let delta = self.origin - origin;
            let [x, y] = self.shift.sample(now, NORMAL);
            // Do not fly across the viewport after a large jump or page change.
            self.shift = if delta.x.abs() > px(640.) || delta.y.abs() > px(440.) {
                Track::at([0.; 2], now)
            } else {
                Track::at([x + f32::from(delta.x), y + f32::from(delta.y)], now)
            };
            self.revision = revision;
        }
        self.origin = origin;
        self.shift.update([0.; 2], now, NORMAL, reduced)
    }
}

struct Offset {
    child: AnyElement,
    offset: Point<Pixels>,
    reflow: Option<(ElementId, u64)>,
    reveal: Option<(Point<f32>, f32)>,
}

impl Offset {
    fn mask(&self, bounds: Bounds<Pixels>) -> Option<gpui::ContentMask<Pixels>> {
        self.reveal.map(|(focus, fraction)| {
            let extent = gpui::size(bounds.size.width * fraction, bounds.size.height * fraction);
            let spare = bounds.size - extent;
            let origin = bounds.origin + point(spare.width * focus.x, spare.height * focus.y);
            gpui::ContentMask { bounds: Bounds::new(origin, extent) }
        })
    }
}

impl IntoElement for Offset {
    type Element = Self;
    fn into_element(self) -> Self { self }
}

impl Element for Offset {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> { None }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }

    fn request_layout(
        &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>,
        window: &mut Window, cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>,
        _: &mut (), window: &mut Window, cx: &mut App,
    ) {
        if let Some((id, revision)) = self.reflow.take() {
            let now = cx.background_executor().now();
            let origin = bounds.origin;
            self.offset = state(window, id, |s: Option<Placement>, window| {
                let mut s = s.unwrap_or_else(|| Placement {
                    origin, revision, shift: Track::at([0.; 2], now),
                });
                let [x, y] = s.place(origin, revision, now, cx.reduce_motion());
                if x != 0. || y != 0. {
                    window.request_animation_frame();
                }
                (point(px(x), px(y)), s)
            });
        }
        window.with_content_mask(self.mask(bounds), |window| {
            window.with_element_offset(window.pixel_snap_point(self.offset), |window| {
                self.child.prepaint(window, cx);
            });
        });
    }

    fn paint(
        &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>,
        _: &mut (), _: &mut (), window: &mut Window, cx: &mut App,
    ) {
        window.with_content_mask(self.mask(bounds), |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_time_is_independent_of_refresh_rate_and_never_overshoots() {
        let now = Instant::now();
        for hz in [60, 120, 144] {
            let mut track = Track::at([0.], now);
            let mut last = 0.;
            for frame in 0..=hz / 2 {
                let stamp = now + Duration::from_secs_f64(frame as f64 / hz as f64);
                let [x] = track.update([1.], stamp, NORMAL, false);
                assert!(x >= last && x <= 1.);
                assert_eq!(x, ease(elapsed(now, stamp, NORMAL)));
                last = x;
            }
            assert_eq!(last, 1.);
        }
    }

    #[test]
    fn scrolling_in_place_is_immediate_and_reordering_keeps_visual_continuity() {
        let now = Instant::now();
        let pos = |top| point(px(0.), px(top));
        let mut item = Placement { origin: pos(96.), revision: 1, shift: Track::at([0.; 2], now) };
        assert_eq!(item.place(pos(60.), 1, now, false), [0., 0.]);
        assert_eq!(item.place(pos(20.), 2, now, false), [0., 40.]);
        let mid = now + NORMAL / 2;
        let shift = item.place(pos(20.), 2, mid, false)[1];
        assert!(shift > 0. && shift < 40.);
        assert_eq!(item.place(pos(80.), 3, mid, false)[1] + 80., shift + 20.);
        assert_eq!(item.place(pos(120.), 4, mid, true), [0., 0.]);
    }

    #[test]
    fn change_direction_from_the_current_position_without_queueing() {
        let now = Instant::now();
        let mut tween = Track::at([0., 100.], now);
        let target = [24., 60.];
        assert_eq!(tween.update(target, now, NORMAL, false), [0., 100.]);
        let halfway = now + NORMAL / 2;
        let mid = tween.sample(halfway, NORMAL);
        assert!(mid[0] > 0. && mid[0] < 24.);
        assert_eq!(tween.update([0., 100.], halfway, NORMAL, false), mid);
        assert_eq!(tween.sample(halfway + NORMAL, NORMAL), [0., 100.]);
        assert_eq!(tween.update(target, halfway, NORMAL, true), target);
        assert_eq!(tween.update(target, halfway, NORMAL, false), target);
    }
}
