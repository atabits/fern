//! Shared branch control for project and tag pickers. Each picker keeps its
//! own indentation, icons, stable element IDs and filtering rules.

use gpui::{AnyElement, App, MouseButton, SharedString, Styled, Window, div, px};
use ui::prelude::*;

pub type ToggleCollapseFn = Box<dyn Fn(&mut Window, &mut App)>;

const CHEVRON_SLOT_W: f32 = 16.0;

/// Reserve the same gutter for leaves and branches. A fold click must not
/// also select the underlying row or take focus from the filter input.
pub(crate) fn fold_control(
    id: String,
    has_children: bool,
    collapsed: bool,
    on_toggle: Option<ToggleCollapseFn>,
    cx: &App,
) -> AnyElement {
    let slot = div().flex_none().size(px(CHEVRON_SLOT_W));
    let Some(toggle) = on_toggle.filter(|_| has_children) else {
        return slot.into_any_element();
    };
    let colors = cx.theme().colors();
    let group = SharedString::from(id.clone());
    slot.id(group.clone())
        .debug_selector(move || id)
        .group(group.clone())
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(colors.element_hover))
        .child(
            Icon::new(if collapsed {
                IconName::ChevronRight
            } else {
                IconName::ChevronDown
            })
            .size(IconSize::XSmall)
            .color(Color::Muted)
            .group_hover_color(group, colors.text),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            toggle(window, cx);
        })
        .into_any_element()
}
