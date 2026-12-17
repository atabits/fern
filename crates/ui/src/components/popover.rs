use gpui::{
    AnyElement, Anchor, App, Div, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
    anchored, deferred, div, px,
};
use theme::ActiveTheme;

/// The frame of a popover menu. Build the content with children, then attach it with
/// [`PopoverAttachment`].
pub fn popover(cx: &App) -> Div {
    let colors = cx.theme().colors();
    div()
        // As Zed's menus: the pointer does not reach what lies under it.
        .occlude()
        .flex()
        .flex_col()
        .p_1p5()
        .rounded(px(8.))
        .bg(colors.elevated_surface_background)
        .border_1()
        .border_color(colors.border)
        .shadow_lg()
        .text_color(colors.text)
        .text_size(px(13.))
}

/// A menu whose actions scroll together if the available surface is short.
/// Native popup windows supply their screen limit. Embedded popovers use the viewport.
/// Keep the shadow, outside-click handler and border on the stationary frame.
pub fn scrollable_popover(id: &'static str, items: Div, max_height: Option<Pixels>, cx: &App) -> Div {
    popover(cx).p_0().child(MenuViewport { id, items, max_height })
}

#[derive(IntoElement)]
struct MenuViewport {
    id: &'static str,
    items: Div,
    max_height: Option<Pixels>,
}

impl RenderOnce for MenuViewport {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        // A sticky note measures its native popup inside the owner window
        // before opening it. The owner's height must not constrain that popup.
        let limit = self.max_height.unwrap_or_else(|| PopoverAttachment::available_size(window).height);
        // The frame has a one-pixel border on each side. The inner column must
        // keep its natural height so headers and separators never get squeezed.
        let viewport = div().id(self.id).p_1p5().child(self.items.flex_none());
        crate::v_scroll((gpui::ElementId::from(self.id), "menu-scroll"), viewport)
            .max_h((limit - px(2.)).max(px(0.)))
            .compact()
    }
}

/// Where a popover attaches to the element it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    BelowLeft,
    BelowRight,
    /// Below the parent, centered under it.
    BelowCenter,
    /// Opens upwards, for buttons at the bottom of a panel.
    AboveRight,
    /// Opens upwards from the parent's left edge, for a button at the bottom left of a panel.
    AboveLeft,
    RightTop,
    /// To the right, growing upwards: for buttons at the bottom of the sidebar.
    RightBottom,
    /// Beside the parent on its left, level with its top: a side menu of a menu item.
    LeftSide,
    /// Beside the parent on its right, level with its top.
    RightSide,
    /// Beside the parent on its left, level with its top, 10 px apart: a card for a small item.
    LeftOf,
    /// Beside the parent on its right, level with its top, 10 px apart.
    RightOf,
}

/// Renders a popover on top of the rest of the UI, attached to its parent, which must be
/// `relative()`. The popover is moved inside the window when it would overflow.
#[derive(IntoElement)]
pub struct PopoverAttachment {
    placement: Placement,
    content: AnyElement,
}

impl PopoverAttachment {
    const MARGIN: f32 = 8.;

    /// Match GPUI's anchor margins, including invisible client-side window borders.
    pub fn available_size(window: &Window) -> gpui::Size<gpui::Pixels> {
        let inset = (px(Self::MARGIN) + window.client_inset().unwrap_or_default()) * 2.;
        window.viewport_size() - gpui::size(inset, inset)
    }

    pub fn new(placement: Placement, content: impl IntoElement) -> Self {
        Self { placement, content: content.into_any_element() }
    }
}

impl RenderOnce for PopoverAttachment {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (attach, anchor) = match self.placement {
            Placement::BelowLeft => (div().absolute().top(px(30.)).left_0(), Anchor::TopLeft),
            Placement::BelowRight => (div().absolute().top(px(30.)).right_0(), Anchor::TopRight),
            Placement::BelowCenter => (div().absolute().top(px(30.)).left_1_2(), Anchor::TopCenter),
            Placement::AboveRight => (div().absolute().top(px(-4.)).right_0(), Anchor::BottomRight),
            Placement::AboveLeft => (div().absolute().top(px(-4.)).left_0(), Anchor::BottomLeft),
            Placement::RightTop => (div().absolute().top_0().left(px(38.)), Anchor::TopLeft),
            Placement::RightBottom => (div().absolute().bottom_0().left(px(38.)), Anchor::BottomLeft),
            // The menu's own padding (6 px) is kept between the two menus.
            Placement::LeftSide => (div().absolute().top(px(-6.)).left(px(-8.)), Anchor::TopRight),
            Placement::RightSide => (div().absolute().top(px(-6.)).right(px(-8.)), Anchor::TopLeft),
            Placement::LeftOf => (div().absolute().top_0().left(px(-10.)), Anchor::TopRight),
            Placement::RightOf => (div().absolute().top_0().right(px(-10.)), Anchor::TopLeft),
        };
        let (x, y) = match self.placement {
            Placement::AboveRight | Placement::AboveLeft => (0., 4.),
            // Cascading menus share a pointer corridor and may fit their window exactly.
            Placement::LeftSide | Placement::RightSide => (0., 0.),
            Placement::LeftOf => (4., 0.),
            Placement::RightBottom => (2., 0.),
            Placement::RightOf | Placement::RightTop => (-4., 0.),
            Placement::BelowLeft | Placement::BelowRight | Placement::BelowCenter => (0., -4.),
        };
        let panel = crate::motion::appear("popover-open", div().relative()
            .child(crate::motion::panel_edge(x, y)).child(self.content), x, y);
        // Side menus open from inside another popover, so they paint above it.
        let priority = if matches!(self.placement, Placement::LeftSide | Placement::RightSide) { 2 } else { 1 };
        attach.child(
            deferred(anchored().anchor(anchor).snap_to_window_with_margin(px(Self::MARGIN)).child(panel))
                .priority(priority),
        )
    }
}
