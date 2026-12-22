//! A compact project switcher in the existing title row. Only the IDs of shortcuts
//! live in settings. Scroll positions and unsubmitted column drafts are window-local.
use super::*;
use task_ui::project_picker::{active_project_options, filter_project_options};
use task_ui::project_tabs::ProjectTabs;

const POSITION_HISTORY: usize = 8;
const ROW: f32 = 36.;
const HEADING: f32 = 24.;

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Pinned,
    Recent,
    Other,
}

struct Entry {
    id: Id,
    label: String,
    group: Group,
    heading: bool,
}

struct Position {
    id: Id,
    board: gpui::ScrollHandle,
    columns: HashMap<String, gpui::ScrollHandle>,
    list: Option<gpui::ListOffset>,
}

pub(super) struct ProjectNav {
    saved: ProjectTabs,
    pins: Vec<Id>,
    recent: Vec<Id>,
    paths: HashMap<Id, String>,
    input: Entity<TextInput>,
    open: bool,
    return_focus: Option<FocusHandle>,
    tab_focus: FocusHandle,
    entries: Vec<Entry>,
    selected: usize,
    scroll: ListState,
    save_failed: bool,
    positions: Vec<Position>,
    // The bounded scroll history must not evict text a user is still composing.
    drafts: HashMap<Id, HashMap<String, (DropTarget, String)>>,
    list_top: Option<gpui::ListOffset>,
}

impl ProjectNav {
    fn selected_id(&self) -> Option<Id> {
        self.entries.get(self.selected).map(|entry| entry.id)
    }

    pub(super) fn reset(&mut self) {
        self.open = false;
        self.return_focus = None;
        self.entries.clear();
        self.save_failed = false;
    }
}

impl TodoView {
    pub(super) fn new_project_nav(store: &Store, window: &mut Window, cx: &mut Context<Self>) -> ProjectNav {
        let strings = i18n::t(cx);
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.find_project, cx));
        cx.subscribe(&input, |this, _, _: &Changed, cx| {
            if this.projects.open {
                this.rebuild_project_menu(None, cx);
                cx.notify();
            }
        }).detach();
        cx.subscribe_in(&input, window, |this, _, _: &Submitted, window, cx| {
            if this.projects.open && let Some(id) = this.projects.selected_id() {
                this.open_project_tab(id, window, cx);
            }
        }).detach();
        cx.subscribe_in(&input, window, |this, _, _: &Cancelled, window, cx| {
            this.close_project_menu(window, cx);
        }).detach();
        ProjectNav {
            saved: ProjectTabs::load(store).unwrap_or_default(),
            pins: Vec::new(),
            recent: Vec::new(),
            paths: HashMap::new(),
            input,
            open: false,
            return_focus: None,
            tab_focus: cx.focus_handle().tab_stop(true),
            entries: Vec::new(),
            selected: 0,
            scroll: ListState::new(0, gpui::ListAlignment::Top, px(100.)),
            save_failed: false,
            positions: Vec::new(),
            drafts: HashMap::new(),
            list_top: None,
        }
    }

    pub(super) fn project_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.projects.open && self.projects.input.focus_handle(cx).is_focused(window)
    }

    pub(super) fn project_locale_changed(&self, strings: &Strings, cx: &mut Context<Self>) {
        self.projects.input.update(cx, |input, cx| input.set_placeholder(strings.find_project, cx));
    }

    pub(super) fn has_project_tabs(&self) -> bool {
        matches!(self.view, View::List(_)) && !self.projects.pins.is_empty()
    }

    pub(super) fn stash_project_drafts(&mut self, cx: &App) {
        let View::List(id) = self.view else { return };
        if self.kanban.quick_adds.is_empty() || self.is_list_archived(id) {
            return;
        }
        let drafts = self.projects.drafts.entry(id).or_default();
        for (key, (target, input)) in &self.kanban.quick_adds {
            let text = input.read(cx).text();
            if text.is_empty() {
                drafts.remove(key);
            } else {
                drafts.insert(key.clone(), (target.clone(), text.to_owned()));
            }
        }
        if drafts.is_empty() {
            self.projects.drafts.remove(&id);
        }
    }

    pub(super) fn restore_project_drafts(&mut self, cx: &mut Context<Self>) {
        let View::List(id) = self.view else { return };
        if self.is_list_archived(id) {
            return;
        }
        let Some(drafts) = self.projects.drafts.get_mut(&id) else { return };
        for (key, (current, input)) in &self.kanban.quick_adds {
            if drafts.get(key).is_some_and(|(target, _)| target == current)
                && input.read(cx).text().is_empty()
                && let Some((_, text)) = drafts.remove(key)
            {
                input.update(cx, |input, cx| input.set_text(text, cx));
            }
        }
        if drafts.is_empty() {
            self.projects.drafts.remove(&id);
        }
    }

    pub(super) fn remember_project_position(&mut self, cx: &App) {
        let View::List(id) = self.view else { return };
        if self.loaded_view.as_ref() != Some(&self.view) || self.is_list_archived(id) {
            return;
        }
        self.stash_project_drafts(cx);
        let list = (!self.uses_board_layout()).then(|| self.list_state.logical_scroll_top());
        let positions = &mut self.projects.positions;
        positions.retain(|p| p.id != id);
        positions.insert(0, Position {
            id,
            board: std::mem::take(&mut self.kanban.scroll),
            columns: std::mem::take(&mut self.kanban.col_scrolls),
            list,
        });
        positions.truncate(POSITION_HISTORY);
    }

    // Called after the destination's own layout, columns and input targets are loaded.
    pub(super) fn restore_project_position(&mut self, cx: &mut Context<Self>) {
        self.kanban.scroll = gpui::ScrollHandle::new();
        self.projects.list_top = None;
        self.restore_project_drafts(cx);
        let View::List(id) = self.view else { return };
        let Some(ix) = self.projects.positions.iter().position(|p| p.id == id) else { return };
        let mut position = self.projects.positions.remove(ix);
        if self.is_list_archived(id) {
            return;
        }
        self.projects.list_top = position.list;
        self.kanban.scroll = position.board;
        for (key, handle) in &mut self.kanban.col_scrolls {
            if let Some(previous) = position.columns.remove(key) {
                *handle = previous;
            }
        }
    }

    pub(super) fn restore_list_top(&mut self) {
        if let Some(mut top) = self.projects.list_top.take() && !self.list_entries.is_empty() {
            top.item_ix = top.item_ix.min(self.list_entries.len() - 1);
            self.list_state.scroll_to(top);
        }
    }

    pub(super) fn refresh_project_shortcuts(&mut self, cx: &App) {
        let selected = self.projects.selected_id();
        let nav = &mut self.projects;
        (nav.pins, nav.recent) = nav.saved.visible(&self.lists, &self.archived_list_ids);
        nav.paths.clear();
        if let View::List(current) = self.view {
            let tree = fern_core::ListTree::build(&self.lists);
            for &id in nav.pins.iter().chain(std::iter::once(&current)) {
                nav.paths.insert(id, tree.path_label(id, " / "));
            }
        }
        if nav.open {
            self.rebuild_project_menu(selected, cx);
        }
    }

    pub(super) fn note_project_visit(&mut self, cx: &App) {
        if let View::List(id) = self.view
            && self.loaded_view.as_ref() == Some(&self.view)
            && self.load_error.is_none()
            && !self.is_list_archived(id)
        {
            if let Err(err) = self.projects.saved.visit(&self.store, id) {
                desktop_common::logging::log_warn("project_tabs", format!("cannot save recent projects: {err:#}"));
            }
            self.refresh_project_shortcuts(cx);
        }
    }

    fn rebuild_project_menu(&mut self, selected: Option<Id>, cx: &App) {
        let nav = &mut self.projects;
        let options = active_project_options(&self.lists, None);
        let query = nav.input.read(cx).text().trim();
        let filtered = filter_project_options(&options, query);
        let shortcuts: HashMap<_, _> = nav.pins.iter().enumerate()
            .map(|(rank, id)| (*id, (0, rank)))
            .chain(nav.recent.iter().enumerate().map(|(rank, id)| (*id, (1, rank))))
            .collect();
        let mut sorted = filtered;
        sorted.sort_by_key(|entry| shortcuts.get(&entry.id).copied().unwrap_or((2, 0)));
        let mut previous = None;
        nav.entries = sorted.into_iter().map(|option| {
            let group = match shortcuts.get(&option.id) {
                Some((0, _)) => Group::Pinned,
                Some(_) => Group::Recent,
                None => Group::Other,
            };
            let heading = query.is_empty() && previous != Some(group);
            previous = Some(group);
            Entry { id: option.id, label: option.path.clone(), group, heading }
        }).collect();
        nav.selected = nav.entries.iter().position(|item| Some(item.id) == selected).unwrap_or(0);
        nav.scroll.reset(nav.entries.len());
        if !nav.entries.is_empty() {
            nav.scroll.scroll_to_reveal_item(nav.selected);
        }
    }

    fn show_project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.open {
            self.close_project_menu(window, cx);
            return;
        }
        self.projects.return_focus = window.focused(cx);
        self.projects.open = true;
        self.projects.input.update(cx, |input, cx| input.set_text("", cx));
        self.rebuild_project_menu(None, cx);
        window.focus(&self.projects.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn close_project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.projects.open {
            return false;
        }
        if self.project_input_focused(window, cx) {
            window.focus(self.projects.return_focus.as_ref().unwrap_or(&self.list_focus), cx);
        }
        self.projects.reset();
        cx.notify();
        true
    }

    fn open_project_tab(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.close_project_menu(window, cx);
        if !self.is_list_archived(id) && self.lists.iter().any(|list| list.id == id) {
            self.select_view(View::List(id), window, cx);
        }
    }

    fn toggle_project_pin(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_list_archived(id) || !self.lists.iter().any(|list| list.id == id) {
            return;
        }
        let nav = &mut self.projects;
        nav.save_failed = nav.saved.toggle_pin(&self.store, id).is_err();
        window.focus(&nav.input.focus_handle(cx), cx);
        if let Some(ix) = nav.entries.iter().position(|entry| entry.id == id) {
            nav.selected = ix;
        }
        self.refresh_project_shortcuts(cx);
        cx.notify();
    }

    /// Use one tab stop for the strip. Only a focused tab takes arrow keys, so ordinary
    /// list and editor navigation (including modified shortcuts) keeps working.
    fn project_tab_keys(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers != gpui::Modifiers::default() {
            return;
        }
        let View::List(current) = self.view else { return };
        match event.keystroke.key.as_str() {
            "left" | "right" => {
                let pins = &self.projects.pins;
                if pins.is_empty() {
                    return;
                }
                let index = pins.iter().position(|&id| id == current);
                let next = if event.keystroke.key == "left" {
                    (index.unwrap_or(0) + pins.len() - 1) % pins.len()
                } else {
                    index.map_or(0, |ix| (ix + 1) % pins.len())
                };
                self.open_project_tab(pins[next], window, cx);
                window.focus(&self.projects.tab_focus, cx);
            }
            "enter" | "space" | "down" => self.show_project_menu(window, cx),
            "escape" => window.focus(&self.list_focus, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn move_project_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let nav = &mut self.projects;
        if !nav.entries.is_empty() {
            nav.selected = (nav.selected as isize + delta).rem_euclid(nav.entries.len() as isize) as usize;
            nav.scroll.scroll_to_reveal_item(nav.selected);
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn project_menu_keys(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.move_project_selection(-1, cx),
            "down" => self.move_project_selection(1, cx),
            "enter" if event.keystroke.modifiers.alt => {
                if let Some(id) = self.projects.selected_id() {
                    self.toggle_project_pin(id, window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

impl TodoView {
    fn project_ring(&self, project: &List, size: f32, cx: &App) -> ui::ProjectRing {
        let progress = self.project_progress.get(&project.id).copied().unwrap_or_default();
        let color = lists_panel::parse_color(project.color.as_deref()).unwrap_or(cx.theme().colors().accent);
        ui::ProjectRing::new(color)
            .progress(progress.completed, progress.total)
            .icon(project.icon.clone())
            .completed(project.completed_at.is_some())
            .size(px(size))
    }

    fn render_project_choice(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.projects.entries.get(ix) else { return div().into_any_element() };
        let id = entry.id;
        let Some(project) = self.lists.iter().find(|l| l.id == id) else { return div().into_any_element() };
        let current = self.view == View::List(id);
        let strings = i18n::t(cx);
        let pinned = entry.group == Group::Pinned;
        let label = if pinned { strings.unpin } else { strings.pin };
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let group = match entry.group {
            Group::Pinned => strings.group_pinned,
            Group::Recent => strings.recent_projects,
            Group::Other => strings.other_projects,
        };
        v_flex()
            .w_full()
            .min_w_0()
            .when(entry.heading, |el| el.child(
                h_flex().h(px(HEADING)).px_2()
                    .child(Label::new(group).size(LabelSize::XSmall).color(Color::Muted)),
            ))
            .child(
                h_flex()
                    .id(SharedString::from(format!("project-choice-row-{id}")))
                    .w_full().min_w_0().h(px(ROW)).rounded(px(5.)).pr_1().gap_2()
                    .when(self.projects.selected == ix, |el| el.bg(colors.element_selected))
                    .hover(|s| s.bg(colors.ghost_element_hover))
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("project-choice-{id}")))
                            .debug_selector(move || format!("project-choice-{id}"))
                            .role(gpui::Role::Button).aria_label(entry.label.clone()).aria_selected(current)
                            .flex_1().min_w_0().h_full().pl_2().gap_2().cursor_pointer()
                            .tooltip(Tooltip::text(entry.label.clone()))
                            .on_click(cx.listener(move |this, _, window, cx| this.open_project_tab(id, window, cx)))
                            .child(div().flex_none().child(self.project_ring(project, 16., cx)))
                            .child(
                                div().min_w_0().flex_shrink(1.).child(
                                    Label::new(entry.label.clone())
                                        .when(current, |label| label.weight(FontWeight::SEMIBOLD))
                                        .truncate(),
                                ),
                            )
                            .when(current, |el| el.child(
                                Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent),
                            ))
                            .child(div().flex_1())
                            .child(div().flex_none().child(
                                Label::new(project.open_count.to_string()).size(LabelSize::Small).color(Color::Muted),
                            )),
                    )
                    .child(
                        div().flex_none()
                            .debug_selector(move || format!("project-pin-{id}"))
                            .child(
                                IconButton::new(SharedString::from(format!("project-pin-{id}")), IconName::Pin)
                                    .aria_label(format!("{label} {}", entry.label))
                                    .icon_size(IconSize::Small)
                                    .icon_color(if pinned { Color::Accent } else { Color::Muted })
                                    .tooltip(Tooltip::text(format!("{label} · {}", strings.project_tabs_local)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.toggle_project_pin(id, window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_project_menu(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let nav = &self.projects;
        let theme = cx.theme().clone();
        let available = PopoverAttachment::available_size(window);
        let width = available.width.min(px(336.));
        let height = nav.entries.iter().map(|e| ROW + if e.heading { HEADING } else { 0. }).sum::<f32>();
        let height = px(height.clamp(48., 392.)).min((available.height - px(122.)).max(px(36.)));
        let pin_key = if cfg!(target_os = "macos") { "⌥↵" } else { "Alt+↵" };
        let pin_label = if nav.entries.get(nav.selected).is_some_and(|e| e.group == Group::Pinned) {
            strings.unpin
        } else {
            strings.pin
        };
        let hint = format!("↑↓ {}   ↵ {}   {pin_key} {pin_label}", strings.project_tabs_choose, strings.project_tabs_open);
        popover(cx)
            .id("project-switcher")
            .debug_selector(|| "project-switcher".to_owned())
            .w(width)
            .min_w_0()
            .p_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            // Let a click on the trigger toggle the existing popover before dismissing it.
            // Closing it on left mouse-down would reopen it on that same click.
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                if event.button != MouseButton::Left {
                    this.close_project_menu(window, cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|_, _, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    this.close_project_menu(window, cx);
                });
            }))
            // GPUI dispatches keymap actions before key-down listeners. Capture the
            // single-line editor's arrow actions, and keep raw keys for custom keymaps.
            .capture_action(cx.listener(|this, _: &crate::text_input::Up, _, cx| this.move_project_selection(-1, cx)))
            .capture_action(cx.listener(|this, _: &crate::text_input::Down, _, cx| this.move_project_selection(1, cx)))
            .capture_key_down(cx.listener(Self::project_menu_keys))
            .child(
                h_flex().px_3().gap_2().h(px(44.)).border_b_1().border_color(theme.colors().border)
                    .child(Icon::new(IconName::Search).color(Color::Muted))
                    .child(div().flex_1().min_w_0().text_size(px(14.)).child(nav.input.clone()))
                    .child(
                        div().id("project-switcher-dismiss")
                            .role(gpui::Role::Button).aria_label(strings.close)
                            .cursor_pointer().rounded(px(4.)).border_1().border_color(theme.colors().border)
                            .hover(|s| s.bg(theme.colors().ghost_element_hover))
                            .px_1().on_click(cx.listener(|this, _, window, cx| {
                                this.close_project_menu(window, cx);
                            }))
                            .child(Label::new("Esc").color(Color::Muted).size(LabelSize::XSmall)),
                    ),
            )
            .child(
                div().relative().mx_1p5().my_1().h(height)
                    .when(nav.entries.is_empty(), |el| el.flex().items_center().justify_center()
                        .child(Label::new(strings.nothing_found).color(Color::Muted)))
                    .when(!nav.entries.is_empty(), |el| el
                        .child(gpui::list(nav.scroll.clone(), cx.processor(|this, ix, _, cx| {
                            this.render_project_choice(ix, cx)
                        })).size_full())
                        .child(ui::VerticalScrollbar::for_list("project-choice-scroll", nav.scroll.clone()))),
            )
            .child(
                h_flex().h(px(32.)).min_w_0().px_3().border_t_1().border_color(theme.colors().border)
                    .child(Label::new(if nav.save_failed { strings.project_tabs_save_failed.to_owned() } else { hint })
                        .size(LabelSize::XSmall)
                        .color(if nav.save_failed { Color::Error } else { Color::Muted })
                        .truncate_with_tooltip("project-shortcuts-hint")),
            )
            .into_any_element()
    }
}

// Keep pin order stable across switches. A temporary project uses the last visible
// slot and never evicts a pin from settings, even when the pane is reduced to one slot.
fn visible_tabs(pins: &[Id], current: Id, width: f32) -> (Vec<Id>, usize) {
    let capacity = (((width - 38.) / 108.).floor() as usize).max(1);
    let total = pins.len() + usize::from(!pins.contains(&current));
    let mut ids: Vec<_> = pins.iter().take(capacity).copied().collect();
    if !ids.contains(&current) {
        ids.truncate(capacity - 1);
        ids.push(current);
    }
    let hidden = total - ids.len();
    (ids, hidden)
}

impl TodoView {
    pub(super) fn render_project_tabs(
        &self,
        current: Id,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (ids, hidden) = visible_tabs(&self.projects.pins, current, width);
        let compact = !self.projects.pins.is_empty();
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let mut strip = h_flex().relative().flex_1().min_w_0().max_w_full().gap(px(2.));
        for id in ids {
            let Some(project) = self.lists.iter().find(|l| l.id == id) else { continue };
            let selected = id == current;
            let full_name = self.projects.paths.get(&id).unwrap_or(&project.name).clone();
            let hint = if selected {
                format!("{full_name} · {}", strings.all_lists)
            } else {
                full_name
            };
            let tab = h_flex()
                .id(SharedString::from(format!("project-tab-{id}")))
                .debug_selector(move || format!("project-tab-{id}"))
                .role(gpui::Role::Button).aria_label(hint.clone())
                .aria_selected(selected)
                .when(selected, |el| el
                    .track_focus(&self.projects.tab_focus)
                    .aria_expanded(self.projects.open)
                    .focus_visible(|style| style.bg(colors.element_selected))
                    .on_key_down(cx.listener(Self::project_tab_keys)))
                .min_w_0().max_w_full().flex_shrink(1.).gap(px(6.))
                .cursor_pointer()
                .when(compact, |el| el
                    .flex_1().max_w(px(124.)).h(px(36.)).px_2()
                    .border_b_2().border_color(colors.accent.opacity(f32::from(selected)))
                    .when(selected, |el| el.bg(colors.accent.opacity(0.065))))
                .when(!compact, |el| el.rounded(px(5.)).py(px(3.)).pr_1())
                .hover(|s| s.bg(colors.ghost_element_hover))
                .when(!self.projects.open, |el| el.tooltip(Tooltip::text(hint)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if selected {
                        this.show_project_menu(window, cx);
                    } else {
                        this.open_project_tab(id, window, cx);
                    }
                }))
                .child(div().flex_none().child(self.project_ring(project, if compact { 16. } else { 20. }, cx)))
                .child(
                    div().min_w_0().max_w_full().flex_shrink(1.)
                        .when(!compact, |el| el.line_height(px(23.)).line_clamp(2).text_ellipsis()
                            .text_size(px(20.)).font_weight(FontWeight::BOLD).child(project.name.clone()))
                        .when(compact, |el| el.child(
                            Label::new(project.name.clone())
                                .when(selected, |label| label.weight(FontWeight::SEMIBOLD))
                                .when(!selected, |label| label.color(Color::Muted))
                                .truncate(),
                        )),
                )
                .when(selected, |el| el.child(
                    div().flex_none().child(Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall).color(if compact { Color::Accent } else { Color::Muted })),
                ));
            strip = strip.child(tab);
        }
        strip
            .when(compact, |el| el.child(
                h_flex().id("project-tabs-more")
                    .debug_selector(|| "project-tabs-more".to_owned())
                    .role(gpui::Role::Button).aria_label(strings.all_lists).aria_expanded(self.projects.open)
                    .flex_none().min_w(px(28.)).h(px(28.)).px_1().justify_center()
                    .rounded(px(5.)).cursor_pointer()
                    .hover(|s| s.bg(colors.ghost_element_hover))
                    .when(!self.projects.open, |el| el.tooltip(Tooltip::text(strings.all_lists)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| this.show_project_menu(window, cx)))
                    .when(hidden == 0, |el| el.child(Icon::new(IconName::Ellipsis).color(Color::Muted)))
                    .when(hidden > 0, |el| el.child(Label::new(format!("+{hidden}")).size(LabelSize::Small).color(Color::Muted))),
            ))
            .when(self.projects.open, |el| el.child(
                PopoverAttachment::new(Placement::BelowLeft, div().pt(px(10.)).child(self.render_project_menu(window, cx))),
            ))
            .into_any_element()
    }

    /// Use the existing per-project layout and its normal selection/column lifecycle.
    /// Timeline and other view options remain in the header's existing menu.
    pub(super) fn project_layout_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let board = self.kanban.enabled;
        let (icon, current, destination) = if board {
            (IconName::Kanban, strings.layout_kanban, strings.layout_list)
        } else {
            (IconName::List, strings.layout_list, strings.layout_kanban)
        };
        let hint = format!("{current} → {destination}");
        h_flex().id("project-layout-switch")
            .debug_selector(|| "project-layout-switch".to_owned())
            .role(gpui::Role::Button).aria_label(hint.clone()).tab_index(0)
            .flex_none().max_w(px(128.)).h(px(28.)).px_2().gap_1().rounded(px(6.))
            .border_1().border_color(gpui::transparent_black())
            .focus_visible(|style| style.border_color(colors.accent))
            .bg(colors.element_selected).cursor_pointer()
            .hover(|s| s.bg(colors.element_hover))
            .tooltip(Tooltip::text(hint))
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Accent))
            .child(Label::new(current).size(LabelSize::Small).color(Color::Accent).truncate())
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.modifiers == gpui::Modifiers::default()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    cx.stop_propagation();
                    this.set_layout(!board, false, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.set_layout(!board, false, cx)))
            .into_any_element()
    }

    /// Keep the switcher discoverable even if the user hides the sidebar in Inbox.
    pub(super) fn project_switch_button(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        div()
            .relative().flex_none().debug_selector(|| "project-switch-button".to_owned())
            .child(
                IconButton::new("project-switch-button", IconName::ListTree)
                    .aria_label(strings.all_lists)
                    .when(!self.projects.open, |b| b.tip(strings.all_lists, ui::TipSide::Below))
                    .on_click(cx.listener(|this, _, window, cx| this.show_project_menu(window, cx))),
            )
            .when(self.projects.open, |el| el.child(
                PopoverAttachment::new(Placement::BelowLeft, self.render_project_menu(window, cx)),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_tabs_overflow_keeps_current_visible_and_order_stable() {
        let pins = [Id::new_v4(), Id::new_v4(), Id::new_v4(), Id::new_v4()];
        let other = Id::new_v4();
        assert_eq!(visible_tabs(&pins, pins[1], 600.), (pins.to_vec(), 0));
        assert_eq!(visible_tabs(&pins, pins[3], 280.), (vec![pins[0], pins[3]], 2));
        assert_eq!(visible_tabs(&pins, other, 280.), (vec![pins[0], other], 3));
        assert_eq!(visible_tabs(&pins, other, 72.), (vec![other], 4));
        assert_eq!(visible_tabs(&[], other, 72.), (vec![other], 0));
    }

    #[gpui::test]
    fn project_tabs_keyboard_toggle_and_live_refresh(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let first = store.create_list("Work").unwrap().id;
        let second = store.create_list("Home").unwrap().id;
        let third = store.create_list("Travel").unwrap().id;
        let mut tabs = ProjectTabs::load(&store).unwrap();
        tabs.toggle_pin(&store, first).unwrap();
        tabs.toggle_pin(&store, second).unwrap();
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let mut v = TodoView::new(store.clone(), window, cx);
            v.toggle_lists(cx);
            v.select_view(View::List(first), window, cx);
            window.focus(&v.projects.tab_focus, cx);
            v
        });
        cx.simulate_resize(gpui::size(px(1180.), px(740.)));
        cx.run_until_parked();
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert_eq!(view.read(cx).view, View::List(second));
            assert!(view.read(cx).projects.tab_focus.is_focused(window));
        });
        cx.simulate_keystrokes("left enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("project-switcher").is_some());
        cx.simulate_input("trav");
        cx.run_until_parked();
        cx.simulate_keystrokes("alt-enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(view.read(cx).view, View::List(first));
            assert_eq!(view.read(cx).projects.pins, [first, second, third]);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        let trigger = cx.debug_bounds("project-tabs-more").unwrap().center();
        for open in [true, false, true] {
            cx.simulate_click(trigger, gpui::Modifiers::default());
            cx.run_until_parked();
            assert_eq!(cx.debug_bounds("project-switcher").is_some(), open, "the trigger toggles once per click");
        }
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).projects.selected_id(), Some(second)));
        store.rename_list(second, "Personal").unwrap();
        store.set_list_archived(third, true).unwrap();
        cx.update(|_, cx| view.update(cx, |v, cx| v.reload_inner(false, false, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let nav = &view.read(cx).projects;
            assert_eq!(nav.selected_id(), Some(second));
            assert_eq!(nav.entries[nav.selected].label, "Personal");
            assert_eq!(nav.pins, [first, second]);
        });
        assert!(cx.debug_bounds(format!("project-tab-{third}").leak()).is_none());
        let toggle = cx.debug_bounds("todo-header-toggle-sidebar").unwrap().center();
        cx.simulate_click(toggle, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("project-switcher").is_none());
        store.set_list_archived(third, false).unwrap();
        store.delete_list(first).unwrap();
        cx.update(|_, cx| view.update(cx, |v, cx| v.reload_inner(false, false, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(view.read(cx).view, View::Inbox);
            assert_eq!(view.read(cx).projects.pins, [second, third]);
        });
    }
}
