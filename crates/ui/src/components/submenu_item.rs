use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _,
};

use crate::{
    Clickable, Color, Icon, IconName, IconSize, Label, ListItem, Placement, PopoverAttachment, Toggleable, popover,
    v_flex, v_scroll,
};

type PanelBounds = Rc<Cell<Option<gpui::Bounds<gpui::Pixels>>>>;
type HoverHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(Default)]
struct TriggerState {
    bounds: Cell<Option<gpui::Bounds<gpui::Pixels>>>,
    pending: Cell<Option<gpui::Task<()>>>,
}

/// A menu item with a chevron that opens a side menu while hovered, as menus do in the
/// original. The owner keeps which side menu is open and passes it as `open`; hovering another
/// item of the menu should close it.
#[derive(IntoElement)]
pub struct SubmenuItem {
    id: ElementId,
    icon: Option<IconName>,
    label: SharedString,
    open: bool,
    placement: Placement,
    on_hover: Option<HoverHandler>,
    delay: Duration,
    items: Vec<AnyElement>,
    panel: Option<(gpui::Pixels, AnyElement)>,
    focus: Option<gpui::FocusHandle>,
    badge: Option<AnyElement>,
    height: Option<gpui::Pixels>,
    bounds: Option<PanelBounds>,
}

impl SubmenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            label: label.into(),
            open: false,
            placement: Placement::LeftSide,
            on_hover: None,
            delay: Duration::ZERO,
            items: Vec::new(),
            panel: None,
            focus: None,
            badge: None,
            height: None,
            bounds: None,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// `LeftSide` (the default, for menus at the right of the window) or `RightSide`.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }

    pub fn hover_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// A custom panel can keep a search box fixed above its own scrolling rows.
    pub fn panel(mut self, width: gpui::Pixels, content: impl IntoElement) -> Self {
        self.panel = Some((width, content.into_any_element()));
        self
    }

    /// Clicking the trigger enters the search box. Hovering alone never steals focus.
    pub fn focus_on_click(mut self, focus: gpui::FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }

    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }

    /// The row's height, as `ListItem::height` sets it.
    pub fn height(mut self, height: gpui::Pixels) -> Self {
        self.height = Some(height);
        self
    }

    /// Lets the parent menu include this deferred surface in its outside-click check.
    pub fn track_bounds(mut self, bounds: PanelBounds) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// The side menu's entries, usually `ListItem`s.
    pub fn items(mut self, items: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.items.extend(items.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for SubmenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Snapping a side panel against the window can cover its own trigger. Use
        // the trigger's last painted bounds to prefer the other side when it fits.
        let trigger = window.with_global_id((self.id.clone(), "submenu-trigger").into(), |key, window| {
            window.with_element_state(key, |state: Option<Rc<TriggerState>>, _| {
                let trigger = state.unwrap_or_default();
                (trigger.clone(), trigger)
            })
        });
        let mut placement = self.placement;
        if let Some(bounds) = trigger.bounds.get() {
            let needed = self.panel.as_ref().map_or(gpui::px(180.), |(width, _)| *width) + gpui::px(18.);
            let left = bounds.left();
            let right = window.viewport_size().width - bounds.right();
            placement = match placement {
                Placement::LeftSide if left < needed && right > left => Placement::RightSide,
                Placement::RightSide if right < needed && left > right => Placement::LeftSide,
                other => other,
            };
        }
        let debug_selector = format!("submenu-{}", self.id);
        let open = self.on_hover.clone();
        let click_trigger = trigger.clone();
        let hover_trigger = trigger.clone();
        let item = ListItem::new(self.id.clone())
            .toggle_state(self.open)
            .when_some(self.icon, |item, icon| item.start_slot(Icon::new(icon).color(Color::Icon)))
            .child(Label::new(self.label))
            .end_slot(
                crate::h_flex()
                    .gap_1p5()
                    .children(self.badge)
                    .child(Icon::new(IconName::ChevronRight).size(IconSize::Small).color(Color::Muted)),
            )
            .when_some(self.focus, |item, focus| {
                item.on_click(move |_, window, cx| {
                    click_trigger.pending.set(None);
                    if let Some(open) = &open {
                        open(&true, window, cx);
                    }
                    window.focus(&focus, cx);
                })
            })
            .when_some(self.height, |item, height| item.height(height));
        let menu_selector = format!("submenu-content-{}", self.id);
        let menu = self.open.then(|| {
            PopoverAttachment::new(
                placement,
                popover(cx)
                    .debug_selector(move || menu_selector)
                    .relative()
                    .min_w(gpui::px(180.))
                    .p_0()
                    .child(
                        self.panel
                            .map(|(width, content)| div().w(width).child(content).into_any_element())
                            .unwrap_or_else(|| {
                                v_scroll(
                                    (self.id.clone(), "submenu-scroll"),
                                    v_flex().id((self.id.clone(), "submenu-items")).p_1().children(self.items),
                                )
                                .max_h(gpui::px(320.))
                                .compact()
                                .into_any_element()
                            }),
                    )
                    .when_some(self.bounds, |menu, bounds| {
                        menu.child(
                            gpui::canvas(move |area, _, _| bounds.set(Some(area)), |_, _, _, _| {})
                                .absolute()
                                .inset_0(),
                        )
                    }),
            )
        });
        div()
            .on_children_prepainted(move |children, _, _| trigger.bounds.set(children.first().copied()))
            .id(self.id)
            .debug_selector(move || debug_selector)
            .relative()
            .when_some(self.on_hover, |el, handler| {
                el.on_hover(move |hovered, window, cx| {
                    hover_trigger.pending.set(None);
                    if !hovered || self.open || self.delay.is_zero() {
                        handler(hovered, window, cx);
                        return;
                    }
                    // Crossing the row on the way to a neighbor should not open a picker.
                    let handler = handler.clone();
                    let timer = cx.background_executor().timer(self.delay);
                    hover_trigger.pending.set(Some(window.spawn(cx, async move |cx| {
                        timer.await;
                        cx.update(|window, cx| handler(&true, window, cx)).ok();
                    })));
                })
            })
            .child(item)
            .children(menu)
    }
}
