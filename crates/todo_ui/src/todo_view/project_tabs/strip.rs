//! The browser row uses one actual horizontal scroll surface. Only the tabs scroll,
//! so project search, the overflow list and the layout chooser stay reachable.
use super::*;

const PIN: f32 = 50.;
const MIN_TAB: f32 = 108.;
const MAX_TAB: f32 = 158.;
const COMPACT_TAB: f32 = 146.;
const CONTROLS: f32 = 68.;

mod drag;
pub(super) use drag::Interaction;

const CLOSE_SIZE: f32 = 24.;
const CLOSE_INSET: f32 = 8.;
const CLOSE_SPACE: f32 = CLOSE_INSET + CLOSE_SIZE + 4.;

fn draft_marker() -> Div {
    div().absolute().right(px(5.)).bottom(px(4.))
        .child(Icon::new(IconName::Pencil).size(IconSize::XSmall).color(Color::Accent))
}

fn dot(color: Hsla) -> Div {
    div().size(px(8.)).rounded(px(4.)).flex_none().bg(color)
}

// Keep pins fixed while one readable title still fits. When the pinned group itself
// overflows we scroll the entire set, so a project can never get stranded behind it.
// Size the viewport in whole tabs: revealing the last tab shouldn't leave just the
// close button of an otherwise hidden project at the leading edge.
fn tab_sizes(total: usize, pins: usize, available: f32) -> (usize, f32, f32) {
    let regular = total.saturating_sub(pins);
    let space = (available - CONTROLS).max(0.);
    if regular == 0 {
        let count = (space / PIN).floor().max(1.).min(pins as f32);
        return (0, 0., (count * PIN).min(space));
    }
    let fixed = if space >= PIN * pins as f32 + MIN_TAB { pins } else { 0 };
    let room = space - PIN * fixed as f32;
    let count = (room / MIN_TAB).floor().max(1.).min((total - fixed) as f32);
    let width = (room / count).clamp(70., MAX_TAB).floor();
    (fixed, width, (width * count).min(room))
}

#[derive(Clone, Copy, PartialEq)]
struct StripLayout {
    pins: usize,
    fixed: usize,
    fixed_width: f32,
    viewport: f32,
    regular: f32,
    expanded: Option<usize>,
    extra: f32,
    more: f32,
}

impl StripLayout {
    fn new(total: usize, pins: usize, space: f32, active: Option<usize>, preview: bool) -> Self {
        let ordinary = total - pins;
        let room = space - CONTROLS - pins as f32 * PIN;
        // Never resize other tabs to reveal the active pin name or the Keep caption.
        let spare = room - ordinary as f32 * MAX_TAB;
        let expanded = active.filter(|&ix| (ix < pins && spare >= 78.) || (preview && spare >= 36.));
        let extra = if expanded.is_some() { spare.min(96.).floor() } else { 0. };
        let available = space - extra;
        let (fixed, regular, viewport) = tab_sizes(total, pins, available);
        // Spend only slack on the overflow label. Never hide a tab to count it.
        let slack = if fixed == pins && ordinary > 0 {
            let slots = (viewport / regular).round();
            if slots < ordinary as f32 { room - slots * MIN_TAB } else { 0. }
        } else {
            0.
        };
        let more = if slack >= 54. { 54. } else if slack >= 16. { 16. } else { 0. };
        let (fixed, regular, viewport) = if more > 0. {
            tab_sizes(total, pins, available - more)
        } else {
            (fixed, regular, viewport)
        };
        let fixed_extra = if expanded.is_some_and(|ix| ix < fixed) { extra } else { 0. };
        Self {
            pins, fixed, fixed_width: PIN * fixed as f32 + fixed_extra,
            viewport: viewport + extra - fixed_extra, regular, expanded, extra, more,
        }
    }

    fn width(&self, ix: usize) -> f32 {
        let base = if ix < self.pins { PIN } else { self.regular };
        if self.expanded == Some(ix) { base + self.extra } else { base }
    }

    // Leading edge inside the scrolling region (excluding fixed pins).
    fn left(&self, ix: usize) -> f32 {
        let bonus = if self.expanded.is_some_and(|e| e >= self.fixed && e < ix) { self.extra } else { 0. };
        PIN * ix.min(self.pins).saturating_sub(self.fixed) as f32
            + self.regular * ix.saturating_sub(self.pins) as f32 + bonus
    }

    fn hidden(&self, total: usize, offset: f32) -> usize {
        (self.fixed..total).filter(|&ix| {
            let center = self.left(ix) + self.width(ix) * 0.5;
            center < offset || center >= offset + self.viewport
        }).count()
    }
}

impl TodoView {
    /// The lower corners flare into the workspace. Paint one continuous surface
    /// inside the hit target, so the scroll clip never cuts off a neighbouring tab.
    fn tab_surface(&self, selected: bool, group: SharedString, cx: &App) -> Div {
        let colors = cx.theme().colors();
        let surface = div().absolute().inset_0();
        if !selected {
            let hover = colors.background.blend(colors.text.opacity(0.012));
            return surface.mx(px(3.)).my(px(4.)).rounded(px(9.))
                .group_hover(group, |s| s.bg(hover));
        }

        let focus = self.projects.tab_focus.clone();
        let background = colors.background;
        let accent = colors.text_accent;
        surface.child(gpui::canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                use gpui::point;
                let (left, right) = (bounds.left(), bounds.right());
                let (top, bottom) = (bounds.top(), bounds.bottom());
                let foot = px(6.).min(bounds.size.width / 8.);
                let x = left + foot;
                let end = right - foot;
                let radius = px(11.).min((end - x) / 2.);
                // Cubic control distance for a quarter circle.
                let a = foot * 0.552_285;
                let b = radius * 0.552_285;
                let mut path = gpui::PathBuilder::fill();
                path.move_to(point(left, bottom));
                path.cubic_bezier_to(point(x, bottom - foot), point(left + a, bottom), point(x, bottom - foot + a));
                path.line_to(point(x, top + radius));
                path.cubic_bezier_to(point(x + radius, top), point(x, top + radius - b), point(x + radius - b, top));
                path.line_to(point(end - radius, top));
                path.cubic_bezier_to(point(end, top + radius), point(end - radius + b, top), point(end, top + radius - b));
                path.line_to(point(end, bottom - foot));
                path.cubic_bezier_to(point(right, bottom), point(end, bottom - foot + a), point(right - a, bottom));
                path.close();
                if let Ok(face) = path.build() {
                    window.paint_path(face, background);
                }
                if focus.is_focused(window) {
                    let mark = gpui::Bounds::new(point(bounds.center().x - px(8.), top + px(3.)), gpui::size(px(16.), px(2.)));
                    window.paint_quad(gpui::fill(mark, accent).corner_radii(px(1.)));
                }
            },
        ).size_full())
    }

    pub(in crate::todo_view) fn is_tab_navigation(&self, position: Point<Pixels>) -> bool {
        // A sidebar click changes the same destination as a tab click. In the
        // temporary Kanban editor it must never mean "submit this task".
        let sidebar = self.panel_dnd.lists_scroll.bounds();
        if self.show_lists && position.x >= sidebar.left() && position.x <= sidebar.right()
            && position.y >= sidebar.top() && position.y <= sidebar.bottom()
        {
            return true;
        }
        let bounds = self.projects.strip_scroll.bounds();
        self.uses_task_header() && (self.projects.menu.is_some()
            || (self.uses_tab_bar() && position.y >= bounds.top() && position.y <= bounds.bottom()
                && position.x >= bounds.left() - self.projects.fixed_width.get() - px(32.)
                && position.x <= bounds.right() + px(CONTROLS) + self.projects.overflow_extra.get()))
    }

    fn tab_close_button(
        &self,
        route: Route,
        selected: bool,
        group: SharedString,
        label: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = match route {
            Route::Project(id) => format!("project-close-{id}"),
            _ => format!("section-close-{}", route.slug()),
        };
        let hover = cx.theme().colors().text_muted.opacity(0.18);
        h_flex().id(SharedString::from(name.clone())).debug_selector(move || name)
            .role(gpui::Role::Button).aria_label(label.clone())
            .when(!selected && !crate::touch::active(), |el| el.opacity(0.).group_hover(group, |s| s.opacity(1.)))
            .absolute().right(px(CLOSE_INSET)).top(px((TAB_HEIGHT - CLOSE_SIZE) / 2.))
            .flex_none().size(px(CLOSE_SIZE)).justify_center().rounded(px(6.)).cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(Tooltip::text(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.pointer_close(route, window, cx);
            }))
            .child(Icon::new(IconName::X).size(IconSize::XSmall).color(Color::Muted))
            .into_any_element()
    }

    fn render_smart_tab(&self, route: Route, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let selected = route == Route::current(&self.view);
        let pinned = self.projects.smart.contains(&route);
        let compact_pin = pinned && width <= PIN;
        let colors = cx.theme().colors();
        let title = if route == Route::Current { self.view_title(strings, cx).to_string() } else { route.name(strings, &self.filters) };
        let view = route.view().unwrap_or_else(|| self.view.clone());
        let draft = self.has_tab_draft(&view, cx);
        let mut hint = title.clone();
        if pinned { hint.push_str(&format!(" · {}", strings.group_pinned)); }
        if draft { hint.push_str(&format!(" · {}", strings.project_tabs_draft)); }
        let menu = Menu::Smart(route);
        let group = SharedString::from(format!("tab-hover-{}", route.slug()));
        let closable = self.can_close_section(route);
        let close = format!("{} · {title}", strings.project_tabs_close);
        h_flex().id(SharedString::from(format!("tab-{}", route.slug())))
            .debug_selector(move || format!("tab-{}", route.slug()))
            .role(gpui::Role::Tab).aria_label(hint.clone()).aria_selected(selected)
            .relative().flex_none().w(px(width)).h(px(TAB_HEIGHT))
            .group(group.clone()).cursor_pointer().gap(px(7.))
            .when(pinned, |el| el.justify_center())
            .when(!compact_pin, |el| el.px(px(12.)))
            .when(closable, |el| el.pr(px(CLOSE_SPACE)).gap(px(5.)))
            .when(selected, |el| el.track_focus(&self.projects.tab_focus)
                .on_key_down(cx.listener(Self::project_tab_keys)))
            .child(self.tab_surface(selected, group.clone(), cx))
            .when(self.projects.menu.is_none(), |el| el.tooltip(Tooltip::text(hint)))
            .map(|el| self.draggable_tab(el, route, cx))
            .on_click(cx.listener(move |this, _, window, cx| this.select_route(route, window, cx)))
            .when(route != Route::Current, |el| el.on_mouse_down(MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_project_menu(menu, window, cx);
                })))
            .when(pinned || draft || width >= 94., |el| el.child(
                Icon::new(if draft && !pinned { IconName::Pencil } else { route.icon() }).size(IconSize::Small)
                    .color(if selected || draft { Color::Accent } else { Color::Icon })))
            .when(!compact_pin, |el| el.child(div().min_w_0().flex_shrink(1.)
                .child(Label::new(title)
                    .when(selected, |label| label.weight(FontWeight::SEMIBOLD))
                    .when(!selected, |label| label.color(Color::Custom(colors.background.blend(colors.text.opacity(0.73)))))
                    .when(width < COMPACT_TAB, |label| label.size(LabelSize::Small)).truncate())))
            .when(draft && pinned, |el| el.child(draft_marker()))
            .when(closable, |el| el
                .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.pointer_close(route, window, cx);
                }))
                .child(self.tab_close_button(route, selected, group, close, cx)))
            .when(self.projects.menu == Some(menu), |el| el.child(PopoverAttachment::new(Placement::BelowLeft,
                div().pt(px(14.)).child(self.render_project_commands(menu, cx)))))
            .into_any_element()
    }

    fn render_browser_tab(&self, project: &List, width: f32, divider: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = project.id;
        let nav = &self.projects;
        let selected = self.view == View::List(id);
        let pinned = nav.pins.contains(&id);
        let editable = !self.is_list_archived(id);
        let full_name = nav.paths.get(&id).unwrap_or(&project.name).clone();
        let label = nav.labels.get(&id).unwrap_or(&project.name);
        let preview = nav.saved.preview_id() == Some(id);
        let drafted = self.has_tab_draft(&View::List(id), cx);
        let group = SharedString::from(format!("tab-hover-{id}"));
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let color = lists_panel::parse_color(project.color.as_deref()).unwrap_or(colors.accent);
        let actions = Menu::Actions(id);
        let mut hint = full_name;
        if pinned { hint.push_str(&format!(" · {}", strings.group_pinned)); }
        if preview { hint.push_str(&format!(" · {}", strings.project_tabs_preview)); }
        if drafted { hint.push_str(&format!(" · {}", strings.project_tabs_draft)); }
        let close = format!("{} · {label}", strings.project_tabs_close);
        let mut tab = h_flex()
            .id(SharedString::from(format!("project-tab-{id}")))
            .group(group.clone())
            .debug_selector(move || format!("project-tab-{id}"))
            .role(gpui::Role::Tab).aria_label(hint.clone()).aria_selected(selected)
            .relative().flex_none().w(px(width)).h(px(TAB_HEIGHT))
            .cursor_pointer()
            .when(selected, |el| el.track_focus(&nav.tab_focus)
                .on_key_down(cx.listener(Self::project_tab_keys)))
            .child(self.tab_surface(selected, group.clone(), cx))
            .when(divider && !pinned, |el| el.child(div().absolute().left_0().top(px(13.))
                .w(px(1.)).h(px(16.)).bg(colors.text_muted.opacity(0.22))))
            .when(nav.menu.is_none(), |el| el.tooltip(Tooltip::text(hint)))
            .map(|el| if editable {
                self.draggable_tab(el, Route::Project(id), cx)
            } else {
                el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if event.click_count() >= 2 || event.modifiers().secondary() {
                    this.keep_tab(id, cx);
                }
                this.open_project_tab(id, window, cx);
            }))
            .when(editable, |el| el
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_project_menu(actions, window, cx);
                })));
        if pinned {
            let initial = label.trim().chars().next().unwrap_or('•').to_uppercase().to_string();
            let badge = h_flex().flex_none().justify_center().size(px(24.)).rounded(px(7.))
                .bg(color.opacity(if theme.is_dark() { 0.23 } else { 0.18 }))
                .font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).text_color(colors.text)
                .when(theme.is_dark() && color.l > 0.5, |el| el.text_color(color))
                .child(project.icon.clone().filter(|icon| !icon.is_empty()).unwrap_or(initial));
            tab = tab.justify_center().child(badge)
                .when(width > PIN, |el| el.px(px(12.)).gap(px(7.)).child(
                    div().min_w_0().flex_shrink(1.).child(Label::new(label.clone()).weight(FontWeight::SEMIBOLD).truncate()),
                ))
                .when(drafted, |el| el.child(draft_marker()));
        } else {
            let compact = width < COMPACT_TAB;
            let (leading, gap) = if width < MIN_TAB { (9., 3.) } else if compact { (13., 5.) } else { (16., 7.) };
            tab = tab.pl(px(leading)).pr(px(if editable { CLOSE_SPACE } else { CLOSE_INSET })).gap(px(gap))
                .when(drafted || (preview && width >= 215.), |el| el.child(div().flex_none()
                    .debug_selector(move || format!("tab-status-{id}"))
                    .child(Icon::new(if drafted { IconName::Pencil } else { IconName::Eye })
                        .size(IconSize::XSmall).color(if drafted { Color::Accent } else { Color::Muted }))))
                .when(!drafted && !preview && width >= 94., |el| el.child(dot(color)))
                .child(div().min_w_0().flex_1().child(Label::new(label.clone())
                    .when(compact, |label| label.size(LabelSize::Small))
                    .when(selected, |label| label.weight(FontWeight::SEMIBOLD))
                    .when(!selected, |label| label.color(Color::Custom(colors.background.blend(colors.text.opacity(0.73)))))
                    .truncate()))
                .when(editable && preview, |el| el.child(
                    h_flex().id("project-tab-keep").debug_selector(|| "project-tab-keep".to_owned())
                        .role(gpui::Role::Button).aria_label(strings.project_tabs_keep).tab_index(0)
                        .flex_none().h(px(24.)).rounded(px(7.)).justify_center().cursor_pointer()
                        .focus_visible(|s| s.bg(colors.accent.opacity(0.25)))
                        .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                if this.keep_tab(id, cx) {
                                    window.focus(&this.projects.tab_focus, cx);
                                }
                            }
                        }))
                        .bg(colors.accent.opacity(0.11)).hover(|s| s.bg(colors.accent.opacity(0.21)))
                        .tooltip(Tooltip::text(strings.project_tabs_keep))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.keep_tab(id, cx);
                        }))
                        .map(|button| if width >= 194. {
                            button.px(px(8.)).child(Label::new(strings.project_tabs_keep_short)
                                .size(LabelSize::Small).weight(FontWeight::SEMIBOLD).color(Color::Accent))
                        } else {
                            button.w(px(24.)).child(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent))
                        }),
                ))
                .when(editable, |el| el
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.pointer_close(Route::Project(id), window, cx);
                    }))
                    .child(self.tab_close_button(Route::Project(id), selected, group, close, cx)));
        }
        tab.when(nav.menu == Some(actions), |el| el.child(
            PopoverAttachment::new(Placement::BelowLeft,
                div().pt(px(14.)).child(self.render_project_commands(actions, cx))),
        )).into_any_element()
    }

    fn project_menu_button(&self, menu: Menu, hidden: usize, extra: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let (id, icon, hint, placement) = if menu == Menu::Tabs {
            ("project-tabs-more", IconName::ChevronDown, strings.project_tabs_all, Placement::BelowRight)
        } else {
            ("project-tabs-add", IconName::Plus, strings.project_tabs_new, Placement::BelowLeft)
        };
        let more = strings.project_tabs_more.replace("{n}", &hidden.to_string());
        let caption = if extra >= 54. { more.clone() } else if hidden > 99 { "99+".into() } else { hidden.to_string() };
        let tooltip = if menu == Menu::Open {
            let shortcut = if cfg!(target_os = "macos") { "⌘T" } else { "Ctrl+T" };
            format!("{hint}   {shortcut}")
        } else if hidden > 0 {
            format!("{hint} · {more}")
        } else {
            hint.to_owned()
        };
        let open = self.projects.menu == Some(menu);
        h_flex().id(id).debug_selector(move || id.to_owned())
            .role(gpui::Role::Button).aria_label(tooltip.clone()).aria_expanded(open).tab_index(0)
            .relative().w(px(32. + extra)).h(px(32.)).flex_none().justify_center().rounded(px(8.)).cursor_pointer()
            .when(menu == Menu::Open, |el| el.aria_keyshortcuts(
                if cfg!(target_os = "macos") { "Meta+T" } else { "Control+T" },
            ))
            .when(open, |el| el.bg(colors.element_selected))
            .when(self.projects.menu.is_none(), |el| el.tooltip(Tooltip::text(tooltip)))
            .hover(|s| s.bg(colors.ghost_element_hover))
            .focus_visible(|s| s.bg(colors.element_selected))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.show_project_menu(menu, window, cx)))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                // The popup editor is a child of the trigger. Its space and enter
                // keystrokes must never toggle the trigger while entering a name.
                if !open && matches!(event.keystroke.key.as_str(), "enter" | "space" | "down") {
                    this.show_project_menu(menu, window, cx);
                    cx.stop_propagation();
                }
            }))
            .when(hidden > 0, |el| el.gap(px(2.)).h(px(26.)).rounded(px(8.))
                .when(!open, |el| el.bg(colors.accent.opacity(0.085)))
                .child(div().debug_selector(|| "tab-overflow-count".to_owned()).min_w_0().child(
                    Label::new(caption).size(LabelSize::Small).weight(FontWeight::SEMIBOLD)
                        .color(Color::Accent).truncate(),
                )))
            .when(hidden < 100 || extra > 0., |el| el.child(
                Icon::new(icon).size(if hidden > 0 { IconSize::XSmall } else { IconSize::Small }).color(Color::Icon),
            ))
            .when(open, |el| el.child(PopoverAttachment::new(placement,
                div().pt(px(8.)).child(self.render_project_menu(window, cx)))))
            .into_any_element()
    }

    pub(in crate::todo_view) fn render_project_tabs(
        &self,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let nav = &self.projects;
        if !self.uses_tab_bar() {
            // Keep the same caption and task origin when a second tab opens.
            // In Automatic the picker remains available without drawing a tab.
            nav.reveal.set(None);
            let title = self.view_title(i18n::t(cx), cx);
            return h_flex().flex_1().min_w_0().h(px(TAB_HEIGHT)).gap(px(6.))
                .child(div().id("task-single-title").debug_selector(|| "task-single-title".to_owned())
                    .flex_1().min_w_0().pl(px(TITLE_PADDING)).flex().items_center().gap(px(HEADER_GAP))
                    .when_some(self.title_ring_project(), |row, project| {
                        row.child(div().flex_none().debug_selector(|| "task-title-ring".to_owned())
                            .child(self.project_ring(project, TITLE_RING, cx)))
                    })
                    .child(div().min_w_0().truncate().text_size(px(18.))
                        .debug_selector(|| "task-title-text".to_owned())
                        .font_weight(FontWeight::SEMIBOLD).child(title))
                    .on_click(cx.listener(|this, _, window, cx| window.focus(&this.list_focus, cx))))
                .when(self.focused.is_none() && self.preferences.tab_bar == TabBarMode::Automatic, |row| {
                    row.child(self.project_menu_button(Menu::Open, 0, 0., window, cx))
                })
                .into_any_element();
        }
        let current = Route::current(&self.view);
        let routes = self.tab_routes();
        let pins = nav.smart.len() + nav.pins.len();
        let active = routes.iter().position(|&route| route == current);
        let preview = matches!(current, Route::Project(id) if nav.saved.preview_id() == Some(id));
        // Today adds a 32pt toolbar action. Budget for it while it is among the
        // closable tabs, otherwise closing its left neighbour moves every cross
        // at the very moment Today takes focus.
        let width = if current != Route::Today && routes[pins..].contains(&Route::Today) {
            (width - 32.).max(width.min(CONTROLS + MIN_TAB))
        } else {
            width
        };
        let hold = nav.strip.held(&routes, width, pins);
        let layout = hold.map(|(layout, _)| layout)
            .unwrap_or_else(|| StripLayout::new(routes.len(), pins, width, active, preview));
        let StripLayout { fixed, fixed_width, viewport, regular: tab_width, .. } = layout;
        nav.fixed_width.set(px(fixed_width));
        nav.overflow_extra.set(px(layout.more));
        // Use this frame's geometry. GPUI's scroll bounds still refer to the
        // previous frame when expanding a pin, keeping a preview or resizing.
        let max_offset = (layout.left(routes.len()) - viewport).max(0.);
        let mut offset = (-f32::from(nav.strip_scroll.offset().x)).clamp(0., max_offset);
        if let Some((_, held)) = hold {
            offset = held;
            nav.reveal.set(None);
        } else if let Some(ix) = active {
            let key = (current, ix, routes.len(), width as i32, pins, preview);
            if nav.reveal.replace(Some(key)) != Some(key) {
                if fixed == pins && tab_width > 0. {
                    offset = (offset / tab_width).round() * tab_width;
                }
                if ix >= fixed {
                    let left = layout.left(ix);
                    let start = (left + layout.width(ix) - viewport).max(0.).min(left);
                    offset = offset.clamp(start, left);
                }
                offset = offset.min(max_offset);
                nav.strip_scroll.set_offset(gpui::point(px(-offset), px(0.)));
            }
        }
        offset = nav.strip.scrolling(&routes, layout, &nav.strip_scroll, offset, window, cx);
        let placement = nav.strip.place(&routes, layout, width, offset, window, cx);
        let projects: HashMap<_, _> = self.lists.iter().map(|item| (item.id, item)).collect();
        let mut strip = h_flex().id("project-tabs").debug_selector(|| "project-tabs".to_owned())
            .role(gpui::Role::TabList).aria_label(i18n::t(cx).project_tabs_active)
            .aria_orientation(gpui::Orientation::Horizontal)
            .relative().flex_shrink(1.).min_w_0().w(px(fixed_width + viewport)).h(px(TAB_HEIGHT));
        let mut row = h_flex().id("project-tab-scroll")
            .relative().flex_shrink(1.).min_w_0().w(px(viewport)).h(px(TAB_HEIGHT))
            .overflow_x_scroll().track_scroll(&nav.strip_scroll);
        let mut lifted = None;
        for (ix, &route) in routes.iter().enumerate() {
            let item_width = layout.width(ix);
            let divider = placement.lifted.is_none() && ix > 0 && route != current && routes[ix - 1] != current;
            let tab = if let Route::Project(id) = route {
                let Some(project) = projects.get(&id) else { continue };
                self.render_browser_tab(project, item_width, divider, cx)
            } else {
                self.render_smart_tab(route, item_width, cx)
            };
            let x = placement.positions[ix];
            let cell = if placement.lifted == Some(ix) {
                // Paint last, in the same clipping region, with the same icon,
                // title, close button and width. Leave the flow slot intact.
                let colors = cx.theme().colors();
                lifted = Some((ix, div().absolute().top_0().left(px(x)).w(px(item_width)).h(px(TAB_HEIGHT))
                    .debug_selector(|| "moving-tab".to_owned())
                    .child(div().absolute().left(px(4.)).right(px(4.)).top(px(2.)).bottom(px(1.)).rounded(px(10.))
                        .bg(colors.background).border_1().border_color(colors.border).shadow_md())
                    .child(tab)));
                div().flex_none().w(px(item_width)).h(px(TAB_HEIGHT)).into_any_element()
            } else if x != layout.x(ix) {
                ui::motion::offset(tab, x - layout.x(ix), 0.).into_any_element()
            } else {
                tab
            };
            if ix < fixed {
                strip = strip.child(cell);
            } else {
                row = row.child(cell);
            }
        }
        if hold.is_some() && offset > max_offset {
            row = row.child(div().flex_none().w(px(offset - max_offset + (viewport - layout.left(routes.len())).max(0.))));
        }
        if let Some((ix, tab)) = lifted {
            if ix < fixed { strip = strip.child(tab); } else { row = row.child(tab); }
        }
        let hidden = layout.hidden(routes.len(), offset);
        h_flex().flex_1().min_w_0().h(px(TAB_HEIGHT))
            .child(self.watch_strip(strip.child(row), cx))
            .child(h_flex().flex_none().ml(px(4.))
                .child(self.project_menu_button(Menu::Open, 0, 0., window, cx))
                .child(self.project_menu_button(Menu::Tabs, hidden, layout.more, window, cx)))
            .into_any_element()
    }

    pub(in crate::todo_view) fn project_layout_switch(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let (icon, current) = if self.uses_timeline_layout() {
            (IconName::ChartGantt, strings.layout_timeline)
        } else if self.kanban.enabled {
            (IconName::Kanban, strings.layout_kanban)
        } else {
            (IconName::List, strings.layout_list)
        };
        let open = self.projects.menu == Some(Menu::Layout);
        let hint = format!("{} · {current}", strings.view_options);
        h_flex().id("project-layout-switch").debug_selector(|| "project-layout-switch".to_owned())
            .relative().role(gpui::Role::Button).aria_label(hint.clone()).aria_expanded(open).tab_index(0)
            .flex_none().w(px(if compact { 32. } else { 112. })).justify_center()
            .h(px(30.)).px(px(6.)).gap_1().rounded(px(8.)).cursor_pointer()
            .bg(colors.background.opacity(0.76)).border_1().border_color(colors.text.opacity(0.075))
            .focus_visible(|s| s.border_color(colors.accent))
            .hover(|s| s.bg(colors.element_hover))
            .when(self.projects.menu.is_none(), |el| el.tooltip(Tooltip::text(hint)))
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Icon))
            .when(!compact, |el| el.child(div().min_w_0().flex_shrink(1.)
                .child(Label::new(current).size(LabelSize::Small).truncate()))
                .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted)))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space" | "down") {
                    this.show_project_menu(Menu::Layout, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| this.show_project_menu(Menu::Layout, window, cx)))
            .when(open, |el| el.child(PopoverAttachment::new(Placement::BelowRight,
                div().pt(px(8.)).child(self.render_project_commands(Menu::Layout, cx)))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_tabs_budget_expansion_and_overflow_without_losing_a_visible_tab() {
        let wide = StripLayout::new(5, 2, 788., Some(1), false);
        assert!(wide.width(1) > PIN && wide.width(0) == PIN);
        let preview = StripLayout::new(3, 0, 600., Some(2), true);
        assert!(preview.width(2) >= 194.);
        assert_eq!(preview.hidden(3, 0.), 0);
        for px_width in 150..1500 {
            for (total, pins) in [(1, 1), (5, 5), (7, 6), (8, 2), (18, 0)] {
                let available = px_width as f32;
                let plan = StripLayout::new(total, pins, available, Some(0), false);
                let (fixed, regular, viewport) = tab_sizes(total, pins, available);
                assert!(plan.fixed_width + plan.viewport + CONTROLS + plan.more <= available);
                if fixed == pins && regular > 0. {
                    let visible = (viewport / regular).round() as usize;
                    assert!(plan.hidden(total, 0.) <= total - pins - visible);
                }
                let end = (plan.left(total) - plan.viewport).max(0.);
                assert!(plan.hidden(total, end) < total);
                if plan.expanded.is_some() {
                    assert_eq!(plan.hidden(total, 0.), 0);
                }
            }
        }
    }

    #[test]
    fn project_tabs_fit_without_shrinking_hit_targets_into_each_other() {
        assert_eq!(tab_sizes(4, 1, 800.), (1, 158., 474.));
        assert_eq!(tab_sizes(4, 1, 508.), (1, 130., 390.));
        assert_eq!(tab_sizes(4, 1, 344.), (1, 113., 226.));
        assert_eq!(tab_sizes(12, 3, 382.), (3, 158., 158.));
        assert_eq!(tab_sizes(5, 5, 180.), (0, 0., 100.));
        assert_eq!(tab_sizes(7, 6, 150.), (0, 82., 82.));
        for pixels in 150..1600 {
            let (pins, width, viewport) = tab_sizes(18, 2, pixels as f32);
            assert!(pins as f32 * PIN + viewport + CONTROLS <= pixels as f32);
            assert!(viewport >= width);
            assert_eq!(viewport % width, 0., "partial tab at {pixels} px");
        }
    }
}
