//! The browser row uses one actual horizontal scroll surface. Only the tabs scroll,
//! so project search, the overflow list and the layout chooser stay reachable.
use super::*;

const PIN: f32 = 50.;
const MIN_TAB: f32 = 108.;
const MAX_TAB: f32 = 158.;
const CONTROLS: f32 = 68.;

#[derive(Clone)]
struct DraggedTab {
    route: Route,
    index: usize,
    label: String,
    color: Hsla,
    pinned: bool,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        h_flex().h(px(36.)).px_3().gap_2().max_w(px(184.)).rounded(px(9.))
            .bg(colors.elevated_surface_background).text_color(colors.text)
            .border_1().border_color(colors.border).shadow_md()
            .child(dot(self.color))
            .child(Label::new(self.label.clone()).truncate())
    }
}

fn dot(color: Hsla) -> Div {
    div().size(px(9.)).rounded(px(5.)).flex_none().bg(color)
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

impl TodoView {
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
        self.uses_tab_bar() && (self.projects.menu.is_some()
            || (position.y >= bounds.top() && position.y <= bounds.bottom()
                && position.x >= bounds.left() - self.projects.fixed_width.get() - px(32.)
                && position.x <= bounds.right() + px(CONTROLS)))
    }

    fn render_smart_tab(&self, route: Route, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let selected = route == Route::current(&self.view);
        let pinned = self.projects.smart.contains(&route);
        let colors = cx.theme().colors();
        let title = if route == Route::Current { self.view_title(strings, cx).to_string() } else { route.name(strings).to_owned() };
        let view = route.view().unwrap_or_else(|| self.view.clone());
        let draft = self.has_tab_draft(&view, cx);
        let mut hint = title.clone();
        if pinned { hint.push_str(&format!(" · {}", strings.group_pinned)); }
        if draft { hint.push_str(&format!(" · {}", strings.project_tabs_draft)); }
        let menu = Menu::Smart(route);
        let accent = colors.accent;
        let position = self.projects.smart.iter().position(|item| *item == route);
        h_flex().id(SharedString::from(format!("tab-{}", route.slug())))
            .debug_selector(move || format!("tab-{}", route.slug()))
            .role(gpui::Role::Tab).aria_label(hint.clone()).aria_selected(selected)
            .relative().flex_none().w(px(if pinned { PIN } else { width })).h(px(43.))
            .rounded_t(px(10.)).cursor_pointer().justify_center().gap(px(6.))
            .when(!pinned, |el| el.px(px(8.)))
            .when(selected, |el| el.bg(colors.background).track_focus(&self.projects.tab_focus)
                .focus_visible(|s| s.bg(colors.element_selected))
                .on_key_down(cx.listener(Self::project_tab_keys)))
            .when(!selected, |el| el.hover(|s| s.bg(colors.background.opacity(0.68))))
            .when(self.projects.menu.is_none(), |el| el.tooltip(Tooltip::text(hint)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.select_route(route, window, cx)))
            .when(route != Route::Current, |el| el.on_mouse_down(MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.show_project_menu(menu, window, cx);
                })))
            .when_some(position, |el, index| el
                .on_drag(DraggedTab { route, index, label: title.clone(), color: accent, pinned },
                    |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                .drag_over::<DraggedTab>(move |s, dragged, _, _| {
                    if dragged.route == route || matches!(dragged.route, Route::Project(_)) {
                        s
                    } else if dragged.index < index {
                        s.border_r_2().border_color(accent)
                    } else {
                        s.border_l_2().border_color(accent)
                    }
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                    if dragged.route != route
                        && let Some(old) = this.projects.smart.iter().position(|item| *item == dragged.route)
                        && let Some(new) = this.projects.smart.iter().position(|item| *item == route)
                    {
                        this.change_smart_pin(dragged.route, Some(new as isize - old as isize), cx);
                    }
                })))
            .when(pinned || width >= 94., |el| el.child(
                Icon::new(route.icon()).size(IconSize::Small).color(if selected { Color::Accent } else { Color::Icon })))
            .when(!pinned, |el| el.child(div().min_w_0().flex_shrink(1.)
                .child(Label::new(title).weight(FontWeight::SEMIBOLD)
                    .when(width < 134., |label| label.size(LabelSize::Small)).truncate())))
            .when(pinned || draft, |el| el.child(div().absolute().right(px(4.)).bottom(px(5.)).rounded(px(4.))
                .bg(colors.background).p(px(1.))
                .child(Icon::new(if draft { IconName::Pencil } else { IconName::Pin })
                    .size(IconSize::XSmall).color(if draft { Color::Accent } else { Color::Muted }))))
            .when(self.projects.menu == Some(menu), |el| el.child(PopoverAttachment::new(Placement::BelowLeft,
                div().pt(px(14.)).child(self.render_project_commands(menu, cx)))))
            .into_any_element()
    }

    fn render_browser_tab(&self, project: &List, index: usize, width: f32, divider: bool, cx: &mut Context<Self>) -> AnyElement {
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
        let accent = colors.accent;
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
            .relative().flex_none().w(px(if pinned { PIN } else { width })).h(px(43.))
            .rounded_t(px(10.)).cursor_pointer()
            .when(selected, |el| el.bg(colors.background)
                .track_focus(&nav.tab_focus)
                .focus_visible(|s| s.bg(colors.element_selected))
                .on_key_down(cx.listener(Self::project_tab_keys)))
            .when(!selected, |el| el.hover(|s| s.bg(colors.background.opacity(0.68))))
            .when(divider, |el| el.child(div().absolute().left_0().top(px(12.))
                .w(px(1.)).h(px(17.)).bg(colors.text_muted.opacity(0.26))))
            .when(nav.menu.is_none(), |el| el.tooltip(Tooltip::text(hint)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                }))
                .on_drag(DraggedTab { route: Route::Project(id), index, label: label.clone(), color, pinned },
                    |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                .drag_over::<DraggedTab>(move |s, dragged, _, _| {
                    if !matches!(dragged.route, Route::Project(source) if source != id) || dragged.pinned != pinned {
                        s
                    } else if dragged.index < index {
                        s.border_r_2().border_color(accent)
                    } else {
                        s.border_l_2().border_color(accent)
                    }
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                    if let Route::Project(source) = dragged.route
                        && source != id && dragged.pinned == pinned
                    {
                        this.move_project_tab(source, id, cx);
                    }
                })));
        if pinned {
            let initial = label.trim().chars().next().unwrap_or('•').to_uppercase().to_string();
            let badge = h_flex().justify_center().size(px(24.)).rounded(px(7.))
                .bg(color.opacity(if theme.is_dark() { 0.23 } else { 0.18 }))
                .font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).text_color(colors.text)
                .when(theme.is_dark() && color.l > 0.5, |el| el.text_color(color))
                .child(project.icon.clone().filter(|icon| !icon.is_empty()).unwrap_or(initial));
            tab = tab.justify_center()
                .child(badge)
                .child(div().absolute().right(px(4.)).bottom(px(5.)).rounded(px(4.))
                    .bg(colors.background).p(px(1.))
                    .child(Icon::new(if drafted { IconName::Pencil } else { IconName::Pin })
                        .size(IconSize::XSmall).color(if drafted { Color::Accent } else { Color::Muted })));
        } else {
            let compact = width < 134.;
            tab = tab.pl(px(if compact { 7. } else { 13. }))
                .pr(px(if compact { 4. } else { 6. })).gap(px(if compact { 4. } else { 7. }))
                .when(drafted || preview, |el| el.child(div().flex_none()
                    .debug_selector(move || format!("tab-status-{id}"))
                    .child(Icon::new(if drafted { IconName::Pencil } else { IconName::Eye })
                        .size(IconSize::XSmall).color(if drafted { Color::Accent } else { Color::Muted }))))
                .when(!drafted && !preview && width >= 94., |el| el.child(dot(color)))
                .child(div().min_w_0().flex_1().child(Label::new(label.clone())
                    .when(compact, |label| label.size(LabelSize::Small))
                    .when(selected, |label| label.weight(FontWeight::SEMIBOLD))
                    .when(!selected, |label| label.color(Color::Muted))
                    .truncate()))
                .when(editable, |el| el
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_project_tab(id, window, cx);
                    }))
                    .child(
                        h_flex().id(SharedString::from(format!("project-close-{id}")))
                            .debug_selector(move || format!("project-close-{id}"))
                            .role(gpui::Role::Button).aria_label(close.clone())
                            .when(!selected && !crate::touch::active(), |el| el.opacity(0.).group_hover(group, |s| s.opacity(1.)))
                            .flex_none().size(px(23.)).justify_center().rounded(px(6.)).cursor_pointer()
                            .hover(|s| s.bg(colors.text_muted.opacity(0.18)))
                            .tooltip(Tooltip::text(close))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_project_tab(id, window, cx);
                            }))
                            .child(Icon::new(IconName::X).size(IconSize::XSmall).color(Color::Muted)),
                    ));
        }
        tab.when(nav.menu == Some(actions), |el| el.child(
            PopoverAttachment::new(Placement::BelowLeft,
                div().pt(px(14.)).child(self.render_project_commands(actions, cx))),
        )).into_any_element()
    }

    fn project_menu_button(&self, menu: Menu, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let (id, icon, hint, placement) = if menu == Menu::Tabs {
            ("project-tabs-more", IconName::ChevronDown, strings.project_tabs_all, Placement::BelowRight)
        } else {
            ("project-tabs-add", IconName::Plus, strings.project_tabs_new, Placement::BelowLeft)
        };
        let tooltip = if menu == Menu::Open {
            let shortcut = if cfg!(target_os = "macos") { "⌘T" } else { "Ctrl+T" };
            format!("{hint}   {shortcut}")
        } else {
            hint.to_owned()
        };
        let open = self.projects.menu == Some(menu);
        h_flex().id(id).debug_selector(move || id.to_owned())
            .role(gpui::Role::Button).aria_label(hint).aria_expanded(open).tab_index(0)
            .relative().size(px(32.)).flex_none().justify_center().rounded(px(8.)).cursor_pointer()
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
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Icon))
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
        let current = Route::current(&self.view);
        let routes = self.tab_routes();
        let pins = nav.smart.len() + nav.pins.len();
        let (fixed, tab_width, viewport) = tab_sizes(routes.len(), pins, width);
        let fixed_width = PIN * fixed as f32;
        nav.fixed_width.set(px(fixed_width));
        let projects: HashMap<_, _> = self.lists.iter().map(|item| (item.id, item)).collect();
        let mut strip = h_flex().id("project-tabs").debug_selector(|| "project-tabs".to_owned())
            .role(gpui::Role::TabList).aria_label(i18n::t(cx).project_tabs_active)
            .aria_orientation(gpui::Orientation::Horizontal)
            .flex_shrink(1.).min_w_0().w(px(fixed_width + viewport)).h(px(43.));
        let mut row = h_flex().id("project-tab-scroll")
            .flex_shrink(1.).min_w_0().w(px(viewport)).h(px(43.))
            .overflow_x_scroll().track_scroll(&nav.strip_scroll);
        for (ix, &route) in routes.iter().enumerate() {
            let divider = ix > 0 && route != current && routes[ix - 1] != current;
            let tab = if let Route::Project(id) = route {
                let Some(project) = projects.get(&id) else { continue };
                self.render_browser_tab(project, ix, tab_width, divider, cx)
            } else {
                self.render_smart_tab(route, tab_width, cx)
            };
            if ix < fixed {
                strip = strip.child(tab);
            } else {
                row = row.child(tab);
            }
        }
        if let Some(ix) = routes.iter().position(|&id| id == current) {
            let key = (current, ix, routes.len(), width as i32);
            if nav.reveal.replace(Some(key)) != Some(key) {
                // GPUI's scroll_to_item reads the preceding frame's viewport. Use the
                // measured widths of the new row even on its first frame after a resize.
                let item_width = if ix < pins { PIN } else { tab_width };
                let mut offset = -f32::from(nav.strip_scroll.offset().x);
                if fixed == pins && tab_width > 0. {
                    offset = (offset / tab_width).round() * tab_width;
                }
                if ix >= fixed {
                    let left = PIN * (ix.min(pins) - fixed) as f32
                        + tab_width * ix.saturating_sub(pins) as f32;
                    let start = (left + item_width - viewport).max(0.).min(left);
                    offset = offset.clamp(start, left);
                }
                nav.strip_scroll.set_offset(gpui::point(px(-offset), px(0.)));
            }
        }
        h_flex().flex_1().min_w_0().h(px(43.))
            .child(strip.child(row))
            .child(h_flex().flex_none().ml(px(4.)).pb(px(4.)).gap(px(0.))
                .child(self.project_menu_button(Menu::Open, window, cx))
                .child(self.project_menu_button(Menu::Tabs, window, cx)))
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
            .bg(colors.background).border_1().border_color(colors.border_variant)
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
