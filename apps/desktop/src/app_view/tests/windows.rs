use super::*;
use crate::window_registry::Workspace;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};

pub(super) fn visual(window: Workspace, cx: &mut TestAppContext) -> VisualTestContext {
    let surface = VisualTestContext::from_window(window.into(), cx);
    surface.simulate_resize(size(px(1350.), px(950.)));
    surface.run_until_parked();
    surface
}

pub(super) fn click(surface: &mut VisualTestContext, selector: &'static str) {
    let at = surface.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center();
    surface.simulate_click(at, Modifiers::default());
    surface.run_until_parked();
}

pub(super) fn context(surface: &mut VisualTestContext, selector: &'static str) {
    let at = surface.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center();
    surface.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    surface.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    surface.run_until_parked();
}
