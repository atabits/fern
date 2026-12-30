//! GPUI owns the pointer gesture (threshold, click suppression and mouse-up).
//! The strip paints the actual tab, so dragging never creates a second floating
//! label or changes what is open. Only a valid release can modify the order.
use super::*;
use std::cell::Cell;
use ui::motion::{self, Instant, Track};

#[derive(Clone, Copy)]
struct Frame {
    layout: StripLayout,
    width: f32,
    offset: f32,
}

struct Hold {
    frame: Frame,
    routes: Vec<Route>,
}

#[derive(Default)]
pub(in crate::todo_view::project_tabs) struct Interaction {
    frame: Cell<Option<Frame>>,
    hold: Option<Hold>,
    down: Point<Pixels>,
    drag: Option<Gesture>,
    motion: RefCell<Option<Motion>>,
}

struct Gesture {
    frame: Frame,
    routes: Vec<Route>,
    from: usize,
    press: Point<Pixels>,
    last: Cell<Instant>,
    tear_off: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
}

struct Motion {
    source: Route,
    tracks: HashMap<Route, Track<1>>,
}

pub(super) struct Placement {
    pub positions: Vec<f32>,
    pub lifted: Option<usize>,
}

#[derive(Clone, Copy)]
struct MovingTab;
impl Render for MovingTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(0.))
    }
}

impl StripLayout {
    // In the fixed prefix and scrolling row, x is relative to that row.
    pub(super) fn x(&self, ix: usize) -> f32 {
        if ix < self.fixed {
            ix as f32 * PIN + if self.expanded.is_some_and(|i| i < ix) { self.extra } else { 0. }
        } else {
            self.left(ix)
        }
    }

    /// Compare the moving edge with the centre of each *original* neighbour.
    /// Animated positions must never feed back into hit testing.
    fn project(&self, count: usize, from: usize, delta: f32) -> (f32, usize) {
        let (first, last) = if from < self.pins { (0, self.pins - 1) } else { (self.pins, count - 1) };
        let width = self.width(from);
        let start = self.x(first);
        let end = (self.x(last) + self.width(last) - width).max(start);
        let left = (self.x(from) + delta).clamp(start, end);
        let middle = |i| self.x(i) + self.width(i) * 0.5;
        let mut to = from;
        // Only the leading edge can cross a neighbour. A wide, expanded pin
        // can cover both centres at once: its trailing edge must not undo the move.
        if delta < 0. {
            while to > first && left < middle(to - 1) {
                to -= 1;
            }
        } else {
            while to < last && left + width > middle(to + 1) {
                to += 1;
            }
        }
        (left, to)
    }
}

impl Gesture {
    fn valid(&self, routes: &[Route], layout: StripLayout) -> bool {
        self.routes == routes && self.frame.layout == layout
    }

    fn project(&self, mouse: Point<Pixels>, offset: f32) -> (f32, usize) {
        let layout = self.frame.layout;
        let scrolled = if self.from < layout.fixed { 0. } else { offset - self.frame.offset };
        layout.project(self.routes.len(), self.from, f32::from(mouse.x - self.press.x) + scrolled)
    }

    fn in_lane(&self, mouse: Point<Pixels>, bounds: gpui::Bounds<Pixels>, offset: f32) -> bool {
        let layout = self.frame.layout;
        let edge = bounds.left() + if layout.fixed > 0 { px(0.) } else { px(layout.left(layout.pins) - offset) };
        let left = bounds.left() - px(layout.fixed_width);
        let right = bounds.right();
        mouse.y >= bounds.top() - px(16.) && mouse.y <= bounds.bottom() + px(16.)
            && mouse.x >= left - px(6.) && mouse.x <= right + px(6.)
            && if self.from < layout.pins { mouse.x < edge } else { mouse.x >= edge }
    }

    fn scroll(&self, handle: &gpui::ScrollHandle, offset: f32, window: &Window, cx: &App) -> f32 {
        let layout = self.frame.layout;
        let mouse = window.mouse_position();
        let bounds = handle.bounds();
        let max = (layout.left(self.routes.len()) - layout.viewport).max(0.);
        let now = cx.background_executor().now();
        let dt = now.saturating_duration_since(self.last.replace(now)).as_secs_f32().min(0.05);
        if self.from < layout.fixed || max == 0. || layout.viewport <= 0. || !self.in_lane(mouse, bounds, offset) {
            return offset;
        }
        let edge = (layout.viewport * 0.24).min(30.);
        let speed = |distance: Pixels| ((edge - f32::from(distance)) / edge).clamp(0., 1.);
        let direction = speed(bounds.right() - mouse.x) - speed(mouse.x - bounds.left());
        if direction == 0. || (direction < 0. && offset <= 0.) || (direction > 0. && offset >= max) {
            return offset;
        }
        // Continue scrolling while the pointer is stationary at an edge.
        let next = (offset + direction * 580. * dt).clamp(0., max);
        handle.set_offset(gpui::point(px(-next), px(0.)));
        window.request_animation_frame();
        next
    }
}

impl Interaction {
    pub(super) fn held(&self, routes: &[Route], width: f32, pins: usize) -> Option<(StripLayout, f32)> {
        let hold = self.hold.as_ref()?;
        let frame = hold.frame;
        // Today has one additional 32pt header action. Switching to or from it
        // can change the budget even when the window itself has not resized.
        let space = frame.layout.fixed_width + frame.layout.viewport + frame.layout.more + CONTROLS;
        (hold.routes == routes && (frame.width - width).abs() <= 32. && space <= width && frame.layout.pins == pins)
            .then_some((frame.layout, frame.offset))
    }

    pub(super) fn scrolling(&self, routes: &[Route], layout: StripLayout, handle: &gpui::ScrollHandle,
                            offset: f32, window: &Window, cx: &App) -> f32 {
        self.drag.as_ref().filter(|d| d.valid(routes, layout))
            .map_or(offset, |d| d.scroll(handle, offset, window, cx))
    }

    pub(super) fn place(&self, routes: &[Route], layout: StripLayout, width: f32, offset: f32,
                        window: &Window, cx: &App) -> Placement {
        self.frame.set(Some(Frame { layout, width, offset }));
        let drag = self.drag.as_ref().filter(|d| d.valid(routes, layout));
        let mut result = Placement {
            positions: (0..routes.len()).map(|i| layout.x(i)).collect(), lifted: None,
        };
        let mut motion = self.motion.borrow_mut();
        let Some(anim) = motion.as_mut() else { return result };
        let now = cx.background_executor().now();
        if let Some(drag) = drag {
            let (left, to) = drag.project(window.mouse_position(), offset);
            let from = drag.from;
            let shift = layout.width(from);
            for (ix, x) in result.positions.iter_mut().enumerate() {
                if ix == from {
                    *x = left;
                } else if from < ix && ix <= to {
                    *x -= shift;
                } else if to <= ix && ix < from {
                    *x += shift;
                }
            }
        }
        let mut moving = false;
        for (i, &route) in routes.iter().enumerate() {
            let Some(track) = anim.tracks.get_mut(&route) else { continue };
            let target = result.positions[i];
            let lifted = route == anim.source;
            let current = track.update([target], now, motion::FAST, cx.reduce_motion() || (lifted && drag.is_some()))[0];
            if current != target {
                moving = true;
                result.positions[i] = current;
            }
            if lifted && (current != target || drag.is_some()) {
                result.lifted = Some(i);
            }
        }
        if moving {
            window.request_animation_frame();
        } else if drag.is_none() {
            *motion = None;
        }
        result
    }
}

impl TodoView {
    pub(super) fn draggable_tab<E: gpui::StatefulInteractiveElement>(
        &self, tab: E, route: Route, cx: &Context<Self>,
    ) -> E {
        let tab = tab.on_mouse_down(MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
            this.projects.strip.down = event.position;
            cx.stop_propagation();
        }));
        if route == Route::Current {
            return tab;
        }
        let view = cx.weak_entity();
        tab.on_drag(MovingTab, move |_, _, _, cx| {
            let _ = view.update(cx, |this, cx| {
                let routes = this.tab_routes();
                let Some(from) = routes.iter().position(|&r| r == route) else { return };
                let state = &mut this.projects.strip;
                let Some(mut frame) = state.frame.get() else { return };
                frame.offset = -f32::from(this.projects.strip_scroll.offset().x);
                let now = cx.background_executor().now();
                let tracks = routes.iter().enumerate()
                    .map(|(i, &r)| (r, Track::at([frame.layout.x(i)], now))).collect();
                *state.motion.get_mut() = Some(Motion { source: route, tracks });
                state.drag = Some(Gesture {
                    frame, routes, from, press: state.down, last: Cell::new(now), tear_off: Rc::default(),
                });
                cx.notify();
            });
            cx.new(|_| MovingTab)
        })
    }

    pub(super) fn watch_strip<E: gpui::StatefulInteractiveElement>(
        &self, strip: E, cx: &Context<Self>,
    ) -> E {
        strip.on_drag_move(cx.listener(|_, _: &gpui::DragMoveEvent<MovingTab>, window, cx| {
            if cx.active_drag_cursor_style() != Some(gpui::CursorStyle::ClosedHand) {
                cx.set_active_drag_cursor_style(gpui::CursorStyle::ClosedHand, window);
            }
            cx.notify();
        }))
        .capture_any_mouse_up(cx.listener(Self::finish_tab_drag))
        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_tab_drag))
        .on_hover(cx.listener(|this, over: &bool, _, cx| {
            if !*over && this.projects.strip.drag.is_none() && this.projects.strip.hold.take().is_some() {
                this.projects.reveal.set(None);
                cx.notify();
            }
        }))
        .on_scroll_wheel(cx.listener(|this, _, _, cx| {
            if this.projects.strip.hold.take().is_some() {
                cx.notify();
            }
        }))
    }

    pub(super) fn pointer_close(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        // When closing several tabs, the next cross stays under the pointer.
        // Keep a full strip hit area until mouse exit, including the trailing
        // space, so a repeated click cannot unexpectedly activate the + menu.
        let frame = self.projects.strip.frame.get();
        let mut expected = self.tab_routes();
        expected.retain(|r| *r != route);
        self.close_route(route, window, cx);
        if let Some(frame) = frame && self.uses_tab_bar() && expected == self.tab_routes() {
            self.projects.strip.hold = Some(Hold { frame, routes: expected });
            self.projects.strip.motion.get_mut().take();
        }
    }

    /// A local drop target keeps a release elsewhere (including outside the
    /// app) a cancellation. No cross-window drag payload is needed.
    pub(in crate::todo_view) fn render_tear_off(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let drag = self.projects.strip.drag.as_ref()?;
        if !cx.has_global::<desktop_common::window_requests::WindowRequests>() || !self.uses_tab_bar() {
            return None;
        }
        let bounds = drag.tear_off.clone();
        let over = bounds.get().is_some_and(|rect| rect.contains(&window.mouse_position()));
        let colors = cx.theme().colors();
        Some(div().absolute().left_0().right_0().flex().justify_center()
            .top(crate::title_bar::header_inset(window, cx) + px(TAB_HEIGHT + 32.))
            .on_children_prepainted(move |children, _, _| bounds.set(children.first().copied()))
            .child(h_flex().debug_selector(|| "tab-tear-off".to_owned()).occlude()
                .bg(colors.elevated_surface_background).rounded(px(10.)).shadow_lg()
                .border_color(if over { colors.accent } else { colors.border }).border_1()
                .when(over, |el| el.bg(colors.element_selected))
                .gap_2().h(px(44.)).px_4().max_w_full().min_w_0()
                .child(Icon::new(IconName::SquareArrowOutUpRight).size(IconSize::Small).color(Color::Accent))
                .child(Label::new(i18n::t(cx).move_to_new_window).truncate()))
            .into_any_element())
    }

    fn finish_tab_drag(&mut self, event: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        let Some(drag) = self.projects.strip.drag.take() else { return };
        let handle = self.projects.strip_scroll.clone();
        let offset = -f32::from(handle.offset().x);
        let routes = self.tab_routes();
        let valid = self.projects.strip.frame.get().is_some_and(|f| drag.valid(&routes, f.layout))
            && self.uses_tab_bar() && cx.has_active_drag();
        let reorder = valid && drag.in_lane(event.position, handle.bounds(), offset);
        let (_, to) = drag.project(event.position, offset);
        self.projects.strip.hold = None;
        if !reorder || !self.reorder_tab(drag.routes[drag.from], drag.routes[to], cx) {
            handle.set_offset(gpui::point(px(-drag.frame.offset), px(0.)));
        }
        cx.stop_active_drag(window);
        if valid && !reorder && drag.tear_off.get().is_some_and(|bounds| bounds.contains(&event.position))
            && let Some(view) = drag.routes[drag.from].view()
        {
            cx.emit(MoveTab { view, destination: None });
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(in crate::todo_view) fn cancel_tab_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.projects.strip.drag.take() else { return false };
        self.projects.strip_scroll.set_offset(gpui::point(px(-drag.frame.offset), px(0.)));
        cx.stop_active_drag(window);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_tabs_drag_uses_edges_and_preserves_the_pin_boundary() {
        let layout = StripLayout::new(6, 2, 1190., Some(0), false);
        assert!(layout.width(0) > layout.width(1));
        let half = layout.width(2) * 0.5;
        assert_eq!(layout.project(6, 2, half - 1.).1, 2);
        assert_eq!(layout.project(6, 2, half + 1.).1, 3);
        assert_eq!(layout.project(6, 5, -half - 1.).1, 4);
        assert_eq!(layout.project(6, 0, 3000.).1, 1);
        assert_eq!(layout.project(6, 1, -3000.), (0., 0));
        assert_eq!(layout.project(6, 4, -3000.), (0., 2));
        assert_eq!(layout.project(6, 2, 3000.).1, 5);
        let wide = StripLayout::new(7, 3, 1190., Some(2), false);
        assert!(wide.width(2) > 2. * PIN);
        assert_eq!(wide.project(7, 2, -PIN * 0.49).1, 2);
        assert_eq!(wide.project(7, 2, -PIN * 0.51).1, 1);
        assert_eq!(wide.project(7, 2, -200.).1, 0);
        let preview = StripLayout::new(3, 0, 840., Some(1), true);
        assert!(preview.width(1) > preview.width(0));
        assert_eq!(preview.project(3, 1, -MAX_TAB * 0.51).1, 0);
        assert_eq!(preview.project(3, 1, MAX_TAB * 0.51).1, 2);
    }
}
