//! One local tab per project. Navigation uses the existing view lifecycle. The strip
//! sits outside the animated pane and keeps its width when opening task details.
#[cfg(test)]
mod behaviors;
mod drafts;
pub use drafts::TaskDraftSnapshot;
#[cfg(test)]
mod gestures;
mod menu;
mod navigation;
mod order;
mod session;
pub use session::WindowTabs;
mod strip;
mod transfer;
pub use transfer::{MoveTab, TabTransfer};
use navigation::Route;
use fern_core::TabBarMode;

use super::*;
use task_ui::project_picker::{active_project_options, filter_project_options};
use task_ui::project_tabs::{ProjectShortcutsChanged, ProjectTabs};

pub(super) const TAB_HEIGHT: f32 = 42.;
pub(super) const TOGGLE_SIZE: f32 = 26.;
pub(super) const HEADER_GAP: f32 = 6.;
pub(super) const TITLE_PADDING: f32 = 4.;
pub(super) const TITLE_RING: f32 = 18.;
const POSITION_HISTORY: usize = 32;
const ROW: f32 = 36.;
const HEADING: f32 = 24.;

#[derive(Clone, Copy)]
enum Notice {
    Closed(Route),
    Group(Option<Id>),
    Error,
    TransferFailed,
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Open,
    Closed,
    Other,
    Smart,
    Filter,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Open,
    Tabs,
    Actions(Id),
    Smart(Route),
    Layout,
}

impl Menu {
    fn searchable(self) -> bool {
        matches!(self, Self::Open | Self::Tabs)
    }
}

struct Entry {
    route: Route,
    label: String,
    group: Group,
    heading: bool,
}

/// Scroll handles belong to a single window. Both parked and transferred
/// tabs remember offsets, so restoring a tab always uses local handles.
#[derive(Clone)]
struct Position {
    view: View,
    timeline: Point<Pixels>,
    timeline_from: Option<NaiveDate>,
    selected: Option<Id>,
    card: Option<Id>,
    board: Point<Pixels>,
    columns: HashMap<String, Point<Pixels>>,
    list: Option<gpui::ListOffset>,
}

type RevealKey = (Route, usize, usize, i32, usize, bool);

pub(super) struct ProjectNav {
    saved: ProjectTabs,
    pins: Vec<Id>,
    tabs: Vec<Id>,
    closed: Vec<Id>,
    smart: Vec<Route>,
    saved_smart: Vec<Route>,
    section: Option<Route>,
    // Extra system pages exist only after an explicit open.
    kept_sections: Vec<Route>,
    last_closed_section: Option<(Route, usize)>,
    preview_next: Option<Id>,
    opening_tab: bool,
    notice: Option<(Notice, gpui::Task<()>)>,
    order: order::TabOrder,
    strip: strip::Interaction,
    strip_scroll: gpui::ScrollHandle,
    fixed_width: std::cell::Cell<Pixels>,
    overflow_extra: std::cell::Cell<Pixels>,
    // Only reveal the active tab after a switch, resize or reorder, never on each frame.
    reveal: std::cell::Cell<Option<RevealKey>>,
    paths: HashMap<Id, String>,
    labels: HashMap<Id, String>,
    input: Entity<TextInput>,
    menu: Option<Menu>,
    window_choice: Option<gpui::WindowId>,
    menu_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    tab_focus: FocusHandle,
    entries: Vec<Entry>,
    selected: usize,
    scroll: ListState,
    save_failed: bool,
    positions: Vec<Position>,
    pending: drafts::Drafts,
    // The bounded scroll history must not evict text a user is still composing.
    drafts: HashMap<View, HashMap<String, (DropTarget, String)>>,
    list_top: Option<gpui::ListOffset>,
}

impl ProjectNav {
    fn page_count(&self) -> usize {
        self.smart.len() + self.tabs.len() + self.kept_sections.len() + usize::from(self.section.is_some())
    }

    fn selected_route(&self) -> Option<Route> {
        self.entries.get(self.selected).map(|entry| entry.route)
    }

    pub(super) fn reset(&mut self) {
        self.menu = None;
        self.window_choice = None;
        self.return_focus = None;
        self.entries.clear();
        self.save_failed = false;
    }
}

impl TodoView {
    pub(super) fn new_project_nav(store: &Store, window: &mut Window, restore_session: bool, cx: &mut Context<Self>) -> ProjectNav {
        let strings = i18n::t(cx);
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.project_tabs_search, cx));
        cx.subscribe(&input, |this, _, _: &Changed, cx| {
            if this.projects.menu.is_some_and(Menu::searchable) {
                this.rebuild_project_menu(None, cx);
                cx.notify();
            }
        }).detach();
        cx.subscribe_in(&input, window, |this, _, _: &Submitted, window, cx| {
            if this.projects.menu.is_some_and(Menu::searchable) {
                if let Some(route) = this.projects.selected_route() {
                    this.open_from_switcher(route, window, cx);
                } else if this.projects.menu == Some(Menu::Open) {
                    this.create_from_tab_search(window, cx);
                }
            }
        }).detach();
        cx.subscribe_in(&input, window, |this, _, _: &Cancelled, window, cx| {
            this.close_project_menu(window, cx);
        }).detach();
        cx.observe_global::<ProjectShortcutsChanged>(|this, cx| {
            if let Err(err) = this.projects.saved.refresh_shared(&this.store) {
                desktop_common::logging::log_warn("project_tabs", format!("cannot read shortcuts: {err:#}"));
                return;
            }
            if let Ok(pins) = Route::read_pins(&this.store) {
                this.projects.saved_smart = pins;
            }
            this.refresh_project_shortcuts(cx);
            cx.notify();
        }).detach();
        ProjectNav {
            saved: ProjectTabs::for_window(store, restore_session),
            pins: Vec::new(),
            tabs: Vec::new(),
            closed: Vec::new(),
            smart: Vec::new(),
            saved_smart: Route::load_pins(store),
            section: None,
            kept_sections: Vec::new(),
            last_closed_section: None,
            preview_next: None,
            opening_tab: false,
            notice: None,
            order: order::TabOrder::default(),
            strip: strip::Interaction::default(),
            strip_scroll: gpui::ScrollHandle::new(),
            fixed_width: std::cell::Cell::new(px(0.)),
            overflow_extra: std::cell::Cell::new(px(0.)),
            reveal: std::cell::Cell::new(None),
            paths: HashMap::new(),
            labels: HashMap::new(),
            input,
            menu: None,
            window_choice: None,
            menu_focus: cx.focus_handle(),
            return_focus: None,
            tab_focus: cx.focus_handle().tab_stop(true),
            entries: Vec::new(),
            selected: 0,
            scroll: ListState::new(0, gpui::ListAlignment::Top, px(100.)),
            save_failed: false,
            positions: Vec::new(),
            pending: drafts::Drafts::default(),
            drafts: HashMap::new(),
            list_top: None,
        }
    }

    pub(super) fn project_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.projects.menu.is_some_and(Menu::searchable) && self.projects.input.focus_handle(cx).is_focused(window)
    }

    pub(super) fn project_locale_changed(&self, strings: &Strings, cx: &mut Context<Self>) {
        self.projects.input.update(cx, |input, cx| input.set_placeholder(strings.project_tabs_search, cx));
    }

    pub(super) fn stash_project_drafts(&mut self, cx: &App) {
        if self.is_current_view_archived_list() {
            return;
        }
        self.stash_column_input(cx);
        if self.kanban.quick_adds.is_empty() {
            return;
        }
        let drafts = self.projects.drafts.entry(self.view.clone()).or_default();
        for (key, (target, input)) in &self.kanban.quick_adds {
            let text = input.read(cx).text();
            if text.is_empty() {
                drafts.remove(key);
            } else {
                drafts.insert(key.clone(), (target.clone(), text.to_owned()));
            }
        }
        if drafts.is_empty() {
            self.projects.drafts.remove(&self.view);
        }
    }

    pub(super) fn restore_project_drafts(&mut self, cx: &mut Context<Self>) {
        if self.is_current_view_archived_list() {
            return;
        }
        self.restore_column_input(cx);
        let Some(drafts) = self.projects.drafts.get_mut(&self.view) else { return };
        for (key, (current, input)) in &self.kanban.quick_adds {
            if drafts.get(key).is_some_and(|(target, _)| target == current)
                && input.read(cx).text().is_empty()
                && let Some((_, text)) = drafts.remove(key)
            {
                input.update(cx, |input, cx| input.set_text(text, cx));
            }
        }
        if drafts.is_empty() {
            self.projects.drafts.remove(&self.view);
        }
    }

    pub(super) fn remember_project_position(&mut self, cx: &App) {
        if self.loaded_view.as_ref() != Some(&self.view) || self.is_current_view_archived_list() {
            return;
        }
        self.stash_project_drafts(cx);
        self.projects.pending.inline = self.active_inline_project;
        if !Self::resumable(&self.view) {
            return;
        }
        let position = self.current_tab_position();
        let positions = &mut self.projects.positions;
        positions.retain(|p| p.view != self.view);
        positions.insert(0, position);
        positions.truncate(POSITION_HISTORY);
    }

    pub(super) fn previous_project_selection(&self) -> Option<Task> {
        // Do not reopen a modal, a moved task, or a task outside today's snapshot.
        if self.uses_popup_details() || self.is_current_view_archived_list() {
            return None;
        }
        let task_id = self.projects.positions.iter().find(|p| p.view == self.view)?.selected?;
        self.tasks.iter().find(|task| task.id == task_id && match self.view {
            View::List(id) => task.list_id == Some(id),
            _ => true,
        }).cloned()
    }

    // Called after the destination's own layout, columns and input targets are loaded.
    pub(super) fn restore_project_position(&mut self) {
        self.kanban.scroll = gpui::ScrollHandle::new();
        self.projects.list_top = None;
        let Some(ix) = self.projects.positions.iter().position(|p| p.view == self.view) else { return };
        let position = self.projects.positions.remove(ix);
        if self.is_current_view_archived_list() {
            return;
        }
        self.apply_tab_position(position);
    }

    fn apply_tab_position(&mut self, position: Position) {
        self.projects.list_top = position.list;
        self.kanban.scroll.set_offset(position.board);
        self.timeline.scroll.set_offset(position.timeline);
        if let Some(from) = position.timeline_from {
            self.timeline.from = from;
        }
        for (key, handle) in &self.kanban.col_scrolls {
            handle.set_offset(position.columns.get(key).copied().unwrap_or_default());
        }
    }

    pub(super) fn restore_list_top(&mut self) {
        if let Some(mut top) = self.projects.list_top.take() && !self.list_entries.is_empty() {
            top.item_ix = top.item_ix.min(self.list_entries.len() - 1);
            self.list_state.scroll_to(top);
        }
    }

    pub(super) fn refresh_project_shortcuts(&mut self, cx: &App) {
        self.refresh_section();
        let selected = self.projects.selected_route();
        let nav = &mut self.projects;
        nav.pins = nav.saved.visible(&self.lists, &self.archived_list_ids).0;
        (nav.tabs, nav.closed) = nav.saved.strip(&self.lists, &self.archived_list_ids);
        nav.paths.clear();
        nav.labels.clear();
        if let View::List(current) = self.view
            && !nav.tabs.contains(&current) && self.lists.iter().any(|l| l.id == current)
        {
            // Display the live destination even during a load retry or storage failure.
            nav.tabs.push(current);
        }
        let tree = fern_core::ListTree::build(&self.lists);
        let mut name_counts = HashMap::new();
        for &id in &nav.tabs {
            if let Some(project) = tree.get(id) {
                *name_counts.entry(project.name.as_str()).or_insert(0) += 1;
            }
        }
        for &id in &nav.tabs {
            nav.paths.insert(id, tree.path_label(id, " / "));
            if let Some(project) = tree.get(id)
                && name_counts.get(project.name.as_str()).is_some_and(|n| *n > 1)
                && let Some(parent) = project.parent_id.and_then(|parent| tree.get(parent))
            {
                nav.labels.insert(id, format!("{} / {}", parent.name, project.name));
            }
        }
        if matches!(nav.menu, Some(Menu::Actions(id)) if !nav.tabs.contains(&id)) {
            nav.reset();
        }
        if nav.menu.is_some_and(Menu::searchable) {
            self.rebuild_project_menu(selected, cx);
        }
    }

    pub(super) fn note_project_visit(&mut self, cx: &mut Context<Self>) {
        if let View::List(id) = self.view
            && self.loaded_view.as_ref() == Some(&self.view)
            && self.load_error.is_none()
            && !self.is_list_archived(id)
        {
            let preview = self.projects.preview_next == Some(id) || self.projects.saved.preview_id() == Some(id);
            let result = if self.preferences.tab_bar == TabBarMode::Never {
                self.projects.saved.record_visit(&self.store, id)
            } else if preview && !self.has_tab_draft(&self.view, cx) {
                self.projects.saved.preview(&self.store, id)
            } else {
                self.projects.saved.visit(&self.store, id)
            };
            if let Err(err) = result {
                desktop_common::logging::log_warn("project_tabs", format!("cannot save recent projects: {err:#}"));
                self.tab_notice(Notice::Error, cx);
            } else {
                cx.set_global(ProjectShortcutsChanged);
            }
            self.refresh_project_shortcuts(cx);
        }
    }

    fn rebuild_project_menu(&mut self, selected: Option<Route>, cx: &App) {
        let ordered = (self.projects.menu == Some(Menu::Tabs)
            && (!self.projects.order.pinned.is_empty() || !self.projects.order.ordinary.is_empty()))
            .then(|| self.tab_routes().into_iter().enumerate().map(|(i, r)| (r, i)).collect::<HashMap<_, _>>());
        let nav = &mut self.projects;
        let options = active_project_options(&self.lists, None);
        let query = nav.input.read(cx).text().trim();
        let all_tabs = nav.menu == Some(Menu::Tabs);
        let mut filtered = filter_project_options(&options, query);
        let order: HashMap<_, _> = nav.tabs.iter().enumerate()
            .map(|(rank, id)| (*id, (if all_tabs { 0 } else { 2 }, rank, Group::Open)))
            .chain(nav.closed.iter().enumerate().map(|(rank, id)| (*id, (if all_tabs { 1 } else { 0 }, rank, Group::Closed))))
            .collect();
        if all_tabs {
            filtered.retain(|item| order.contains_key(&item.id));
        }
        filtered.sort_by_key(|item| order.get(&item.id).map_or((1, 0), |&(group, rank, _)| (group, rank)));
        let mut previous = None;
        nav.entries = filtered.into_iter().map(|option| {
            let group = order.get(&option.id).map_or(Group::Other, |item| item.2);
            let heading = query.is_empty() && previous != Some(group);
            previous = Some(group);
            Entry { route: Route::Project(option.id), label: option.path.clone(), group, heading }
        }).collect();
        let strings = i18n::t(cx);
        let sections = if all_tabs {
            nav.smart.iter().chain(&nav.kept_sections).copied().chain(nav.section).collect::<Vec<_>>()
        } else {
            Route::SECTIONS.into_iter().chain(self.filters.iter().map(|(f, _)| Route::Filter(f.id))).collect()
        };
        let needle = query.to_lowercase();
        let mut previous = None;
        let mut rows = Vec::new();
        for route in sections {
            let label = route.name(strings, &self.filters);
            if !(label.to_lowercase().contains(&needle)
                || route == Route::Week && strings.next_7_days.to_lowercase().contains(&needle))
            {
                continue;
            }
            let group = if !all_tabs && matches!(route, Route::Filter(_)) { Group::Filter } else { Group::Smart };
            let heading = query.is_empty() && previous != Some(group);
            previous = Some(group);
            rows.push(Entry { route, label, group, heading });
        }
        // Keep the top of the picker visible even with many saved filters.
        let first = if !all_tabs && query.is_empty() && !nav.entries.is_empty() && rows.len() <= 7 {
            rows.len()
        } else {
            0
        };
        nav.entries.splice(0..0, rows);
        if let Some(ranks) = ordered {
            nav.entries.sort_by_key(|e| ranks.get(&e.route).copied().unwrap_or(usize::MAX));
            for (i, entry) in nav.entries.iter_mut().enumerate() {
                if entry.group != Group::Closed {
                    entry.group = Group::Open;
                    entry.heading = query.is_empty() && i == 0;
                }
            }
        }
        let selected = selected.or_else(|| (all_tabs && query.is_empty()).then(|| Route::current(&self.view)));
        nav.selected = nav.entries.iter().position(|item| Some(item.route) == selected)
            .or_else(|| nav.entries.iter().position(|e| !needle.is_empty() && e.label.to_lowercase() == needle))
            .unwrap_or(first);
        nav.scroll.reset(nav.entries.len());
        if !nav.entries.is_empty() {
            nav.scroll.scroll_to_reveal_item(nav.selected);
        }
    }

    fn show_project_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.menu == Some(menu) {
            self.close_project_menu(window, cx);
            return;
        }
        if self.projects.menu.is_none() {
            self.projects.return_focus = window.focused(cx);
        }
        self.projects.menu = Some(menu);
        self.projects.window_choice = None;
        self.projects.selected = 0;
        self.projects.save_failed = false;
        if menu.searchable() {
            self.projects.input.update(cx, |input, cx| input.set_text("", cx));
            self.rebuild_project_menu(None, cx);
            window.focus(&self.projects.input.focus_handle(cx), cx);
        } else {
            window.focus(&self.projects.menu_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn close_project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.projects.menu.is_none() {
            return false;
        }
        if self.project_input_focused(window, cx) || self.projects.menu_focus.is_focused(window) {
            window.focus(self.projects.return_focus.as_ref().unwrap_or(&self.list_focus), cx);
        }
        self.projects.reset();
        cx.notify();
        true
    }

    fn open_project_tab(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.close_project_menu(window, cx);
        if !self.is_list_archived(id) && self.lists.iter().any(|list| list.id == id) {
            self.projects.notice = None;
            self.projects.reveal.set(None);
            if self.view != View::List(id) {
                self.select_tab_destination(View::List(id), window, cx);
            } else {
                // Re-selecting an active tab also restores keyboard navigation after
                // the focused editor or the global search overlay has disappeared.
                window.focus(&self.list_focus, cx);
                cx.notify();
            }
        }
    }

    fn toggle_project_pin(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_list_archived(id) || !self.lists.iter().any(|list| list.id == id) {
            return;
        }
        let nav = &mut self.projects;
        nav.save_failed = nav.saved.toggle_pin(&self.store, id).is_err();
        if !nav.save_failed {
            cx.set_global(ProjectShortcutsChanged);
        }
        if nav.menu.is_some_and(Menu::searchable) {
            window.focus(&nav.input.focus_handle(cx), cx);
            if let Some(ix) = nav.entries.iter().position(|entry| entry.route == Route::Project(id)) {
                nav.selected = ix;
            }
        } else if nav.save_failed {
            self.tab_notice(Notice::Error, cx);
        }
        self.projects.reveal.set(None);
        self.refresh_project_shortcuts(cx);
        cx.notify();
    }

    fn move_project_tab(&mut self, id: Id, target: Id, cx: &mut Context<Self>) -> bool {
        if !self.keep_tab(id, cx) || !self.keep_tab(target, cx) {
            return false;
        }
        if self.projects.saved.move_to(&self.store, id, target, &self.projects.tabs).is_err() {
            self.tab_notice(Notice::Error, cx);
            return false;
        }
        if self.projects.pins.contains(&id) {
            cx.set_global(ProjectShortcutsChanged);
        }
        self.refresh_project_shortcuts(cx);
        true
    }

    fn close_project_tab(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.close_project_menu(window, cx);
        let row = self.tab_routes();
        let Some(slot) = row.iter().position(|&r| r == Route::Project(id)) else { return };
        if self.projects.pins.contains(&id) || self.is_list_archived(id) {
            return;
        }
        match self.projects.saved.close(&self.store, id) {
            Err(_) => {
                self.tab_notice(Notice::Error, cx);
                return;
            }
            Ok(false) => return,
            Ok(true) => {}
        }
        if self.view == View::List(id) {
            let target = row[slot + 1..].iter().chain(row[..slot].iter().rev())
                .find_map(|route| route.view()).unwrap_or(View::Inbox);
            self.select_view(target, window, cx);
        }
        self.refresh_project_shortcuts(cx);
        self.tab_notice(Notice::Closed(Route::Project(id)), cx);
    }

    // A tab close is a navigation event. Never replace the task editor's own undo entry.
    fn tab_notice(&mut self, id: Notice, cx: &mut Context<Self>) {
        if matches!(id, Notice::Closed(Route::Project(_)) | Notice::Group(_)) {
            self.projects.last_closed_section = None;
        }
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(6)).await;
            this.update(cx, |this, cx| {
                this.projects.notice = None;
                cx.notify();
            }).ok();
        });
        self.projects.notice = Some((id, timer));
        cx.notify();
    }

    /// These commands are local to the task surface. Never steal editor keystrokes,
    /// the window close command, or Fern's numbered smart-list shortcuts.
    pub(super) fn project_shortcuts(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused.is_some() || self.preferences.tab_bar == TabBarMode::Never || self.projects.menu.is_some()
            || !(self.list_focus.is_focused(window) || self.projects.tab_focus.is_focused(window))
            || self.is_multi_selecting()
        {
            return;
        }
        let key = &event.keystroke;
        let mods = key.modifiers;
        if mods.alt {
            return;
        }
        if key.key == "t" && mods.secondary() {
            if mods.shift {
                let last = self.projects.last_closed_section.map(|(route, _)| route)
                    .or_else(|| self.projects.closed.first().copied().map(Route::Project));
                let Some(route) = last else { return };
                self.select_route(route, window, cx);
            } else if self.uses_task_header() {
                self.show_project_menu(Menu::Open, window, cx);
            } else {
                return;
            }
        } else if key.key == "tab" && mods.control && !mods.platform {
            if !self.uses_tab_bar() { return; }
            let current = Route::current(&self.view);
            let row = self.tab_routes();
            let Some(index) = row.iter().position(|&id| id == current) else { return };
            let step = if mods.shift { row.len() - 1 } else { 1 };
            self.select_route(row[(index + step) % row.len()], window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// One tab stop for the row. Editors and ordinary list navigation keep their own keys.
    fn project_tab_keys(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let current = Route::current(&self.view);
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if key == "f10" && mods.shift {
            match current {
                Route::Project(id) => self.show_project_menu(Menu::Actions(id), window, cx),
                Route::Current => return,
                _ => self.show_project_menu(Menu::Smart(current), window, cx),
            }
        } else if matches!(key, "left" | "right") && mods.alt {
            let direction = if key == "left" { -1 } else { 1 };
            if let Some(target) = self.adjacent_tab(current, direction) {
                self.reorder_tab(current, target, cx);
            }
        } else if mods == gpui::Modifiers::default() {
            match key {
                "left" | "right" | "home" | "end" => {
                    let row = self.tab_routes();
                    let Some(index) = row.iter().position(|&id| id == current) else { return };
                    let next = match key {
                        "left" => (index + row.len() - 1) % row.len(),
                        "right" => (index + 1) % row.len(),
                        "home" => 0,
                        _ => row.len() - 1,
                    };
                    self.select_route(row[next], window, cx);
                    window.focus(&self.projects.tab_focus, cx);
                }
                "enter" | "space" => self.show_project_menu(Menu::Open, window, cx),
                "down" => self.show_project_menu(Menu::Tabs, window, cx),
                "delete" | "backspace" => {
                    self.close_route(current, window, cx);
                    let focus = if self.uses_tab_bar() { &self.projects.tab_focus } else { &self.list_focus };
                    window.focus(focus, cx);
                }
                "escape" => window.focus(&self.list_focus, cx),
                _ => return,
            }
        } else {
            return;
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
                if let Some(route) = self.projects.selected_route() {
                    self.toggle_route_pin(route, window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

impl TodoView {
    pub(super) fn title_ring_project(&self) -> Option<&List> {
        let View::List(id) = self.view else { return None };
        if self.project_progress.get(&id)?.total == 0 {
            return None;
        }
        self.lists.iter().find(|list| list.id == id)
    }

    fn project_ring(&self, project: &List, size: f32, cx: &App) -> ui::ProjectRing {
        let progress = self.project_progress.get(&project.id).copied().unwrap_or_default();
        let color = lists_panel::parse_color(project.color.as_deref()).unwrap_or(cx.theme().colors().accent);
        ui::ProjectRing::new(color)
            .progress(progress.completed, progress.total)
            .icon(project.icon.clone())
            .completed(project.completed_at.is_some())
            .size(px(size))
    }

    fn create_from_tab_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.projects.input.read(cx).text().trim().to_owned();
        if self.projects.menu != Some(Menu::Open) || !self.projects.entries.is_empty() || query.is_empty() {
            return;
        }
        self.close_project_menu(window, cx);
        self.open_tab_list_dialog(window, cx);
        if let Some(dialog) = &self.overlays.list_dialog {
            dialog.update(cx, |dialog, cx| dialog.suggest_name(query, cx));
        }
    }

    fn open_from_switcher(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if self.projects.menu == Some(Menu::Open) && let Route::Project(id) = route {
            self.keep_tab(id, cx);
        }
        self.select_route(route, window, cx);
    }

    fn toggle_route_pin(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if let Route::Project(id) = route {
            self.toggle_project_pin(id, window, cx);
        } else {
            if let Some(ix) = self.projects.entries.iter().position(|e| e.route == route) {
                self.projects.selected = ix;
            }
            self.change_smart_pin(route, None, cx);
            window.focus(&self.projects.input.focus_handle(cx), cx);
        }
    }

    fn route_pinned(&self, route: Route) -> bool {
        match route {
            Route::Project(id) => self.projects.pins.contains(&id),
            _ => self.projects.smart.contains(&route),
        }
    }

    fn render_project_choice(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.projects.entries.get(ix) else { return div().into_any_element() };
        let route = entry.route;
        let (id, marker, count) = if let Route::Project(id) = route {
            let Some(project) = self.lists.iter().find(|l| l.id == id) else { return div().into_any_element() };
            (id.to_string(), self.project_ring(project, 16., cx).into_any_element(), project.open_count.to_string())
        } else {
            let count = match route {
                Route::Inbox => self.counts.inbox,
                Route::Today => self.counts.today,
                Route::All => self.counts.all,
                Route::Tomorrow => self.counts.tomorrow,
                Route::Week => self.counts.next_7_days,
                Route::Filter(id) => self.filters.iter().find(|(f, _)| f.id == id).map_or(0, |(_, n)| *n),
                _ => return div().into_any_element(),
            };
            (route.slug(), Icon::new(route.icon()).size(IconSize::Small).color(Color::Icon).into_any_element(), count.to_string())
        };
        let choice = format!("project-choice-{id}");
        let pin = format!("project-pin-{id}");
        let current = Route::current(&self.view) == route;
        let drafted = route.view().is_some_and(|v| self.has_tab_draft(&v, cx));
        let strings = i18n::t(cx);
        let hint = if drafted { format!("{} · {}", entry.label, strings.project_tabs_draft) } else { entry.label.clone() };
        let pinned = self.route_pinned(route);
        let label = if pinned { strings.unpin } else { strings.pin };
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let group = match entry.group {
            Group::Open => strings.project_tabs_active,
            Group::Closed => strings.project_tabs_closed,
            Group::Other => strings.open_project,
            Group::Smart => strings.project_tabs_smart,
            Group::Filter => strings.filters,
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
                            .id(SharedString::from(choice.clone()))
                            .debug_selector(move || choice)
                            .role(gpui::Role::Button).aria_label(hint.clone()).aria_selected(current)
                            .flex_1().min_w_0().h_full().pl_2().gap_2().cursor_pointer()
                            .tooltip(Tooltip::text(hint))
                            .on_click(cx.listener(move |this, _, window, cx| this.open_from_switcher(route, window, cx)))
                            .child(div().flex_none().child(marker))
                            .child(
                                div().min_w_0().flex_shrink(1.).child(
                                    Label::new(entry.label.clone())
                                        .when(current, |label| label.weight(FontWeight::SEMIBOLD))
                                        .truncate(),
                                ),
                            )
                            .when(drafted, |el| el.child(
                                Icon::new(IconName::Pencil).size(IconSize::XSmall).color(Color::Accent),
                            ))
                            .when(current, |el| el.child(
                                Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent),
                            ))
                            .child(div().flex_1())
                            .child(div().flex_none().child(
                                Label::new(count).size(LabelSize::Small).color(Color::Muted),
                            )),
                    )
                    .child(
                        div().flex_none()
                            .debug_selector(move || pin)
                            .child(
                                IconButton::new(SharedString::from(format!("project-pin-{id}")), IconName::Pin)
                                    .aria_label(format!("{label} {}", entry.label))
                                    .icon_size(IconSize::Small)
                                    .icon_color(if pinned { Color::Accent } else { Color::Muted })
                                    .tooltip(Tooltip::text(format!("{label} · {}", strings.project_tabs_local)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.toggle_route_pin(route, window, cx);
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
        let menu = nav.menu;
        let available = PopoverAttachment::available_size(window);
        let width = available.width.min(px(360.));
        let height = nav.entries.iter().map(|e| ROW + if e.heading { HEADING } else { 0. }).sum::<f32>();
        let height = px(height.clamp(48., 392.)).min((available.height - px(122.)).max(px(36.)));
        let pin_key = if cfg!(target_os = "macos") { "⌥↵" } else { "Alt+↵" };
        let create = nav.entries.is_empty() && menu == Some(Menu::Open) && !nav.input.read(cx).text().trim().is_empty();
        let pin_label = if nav.selected_route().is_some_and(|route| self.route_pinned(route)) {
            strings.unpin
        } else {
            strings.pin
        };
        let hint = if create {
            format!("↵ {}", strings.new_project)
        } else if nav.entries.is_empty() {
            strings.nothing_found.to_owned()
        } else {
            format!("↑↓ {}   ↵ {}   {pin_key} {pin_label}", strings.project_tabs_choose, strings.project_tabs_open)
        };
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
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |_, _, window, cx| {
                cx.defer_in(window, move |this, window, cx| {
                    if this.projects.menu == menu {
                        this.close_project_menu(window, cx);
                    }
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
                    .when(create, |el| {
                        let label = format!("{} · {}", strings.new_project, nav.input.read(cx).text().trim());
                        el.flex().items_center().child(
                            h_flex().id("create-from-tab").debug_selector(|| "create-from-tab".to_owned())
                                .w_full().min_w_0().h(px(36.)).px_2().gap_2().rounded(px(6.))
                                .role(gpui::Role::Button).aria_label(label.clone()).cursor_pointer()
                                .bg(theme.colors().element_selected)
                                .hover(|s| s.bg(theme.colors().ghost_element_hover))
                                .on_click(cx.listener(|this, _, window, cx| this.create_from_tab_search(window, cx)))
                                .child(Icon::new(IconName::Plus).size(IconSize::Small).color(Color::Accent))
                                .child(div().min_w_0().flex_1().child(Label::new(label).truncate())))
                    })
                    .when(nav.entries.is_empty() && !create, |el| el.flex().items_center().justify_center()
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

#[cfg(test)]
mod tests {
    use super::*;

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
        cx.update(|_, cx| assert_eq!(view.read(cx).projects.selected_route(), Some(Route::Project(second))));
        store.rename_list(second, "Personal").unwrap();
        store.set_list_archived(third, true).unwrap();
        cx.update(|_, cx| view.update(cx, |v, cx| v.reload_inner(false, false, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let nav = &view.read(cx).projects;
            assert_eq!(nav.selected_route(), Some(Route::Project(second)));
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

    #[gpui::test]
    fn project_tabs_pointer_close_undo_reorder_and_pin(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let [a, b, c] = ["A", "B", "C"].map(|name| store.create_list(name).unwrap().id);
        let (_, cursor) = store.changes_since(0).unwrap();
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let mut v = TodoView::new(store.clone(), window, cx);
            v.toggle_lists(cx);
            for id in [a, b, c, b] {
                v.select_tab_destination(View::List(id), window, cx);
            }
            v
        });
        cx.simulate_resize(gpui::size(px(1320.), px(800.)));
        cx.run_until_parked();
        let mods = gpui::Modifiers::default();
        let click = |cx: &mut gpui::VisualTestContext, name: String| {
            let pt = cx.debug_bounds(name.clone().leak()).unwrap_or_else(|| panic!("missing {name}")).center();
            cx.simulate_click(pt, mods);
            cx.run_until_parked();
        };
        let check = |cx: &mut gpui::VisualTestContext, current, expected: &[Id]| cx.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.view, current);
            assert_eq!(v.projects.tabs, expected);
        });
        check(cx, View::List(b), &[a, b, c]);
        click(cx, format!("project-close-{a}"));
        check(cx, View::List(b), &[b, c]);
        click(cx, "tab-undo".into());
        check(cx, View::List(a), &[a, b, c]);
        let from = cx.debug_bounds(format!("project-tab-{c}").leak()).unwrap().center();
        let to = cx.debug_bounds(format!("project-tab-{a}").leak()).unwrap().center();
        cx.simulate_mouse_move(from, None, mods);
        cx.simulate_mouse_down(from, MouseButton::Left, mods);
        cx.simulate_mouse_move(gpui::point(from.x - px(8.), from.y), Some(MouseButton::Left), mods);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), mods);
        cx.simulate_mouse_up(to, MouseButton::Left, mods);
        cx.run_until_parked();
        check(cx, View::List(a), &[c, a, b]);
        let right_click = |cx: &mut gpui::VisualTestContext, id| {
            let pt = cx.debug_bounds(format!("project-tab-{id}").leak()).unwrap().center();
            cx.simulate_mouse_down(pt, MouseButton::Right, mods);
            cx.simulate_mouse_up(pt, MouseButton::Right, mods);
            cx.run_until_parked();
        };
        right_click(cx, b);
        click(cx, "tab-pin".into());
        check(cx, View::List(a), &[b, c, a]);
        assert!(cx.debug_bounds(format!("project-close-{b}").leak()).is_none());
        right_click(cx, b);
        assert!(cx.debug_bounds("tab-close").is_none());
        click(cx, "tab-pin".into());
        check(cx, View::List(a), &[c, a, b]);
        click(cx, format!("project-close-{a}"));
        check(cx, View::List(b), &[c, b]);
        let middle = cx.debug_bounds(format!("project-tab-{b}").leak()).unwrap().center();
        cx.simulate_mouse_down(middle, MouseButton::Middle, mods);
        cx.simulate_mouse_up(middle, MouseButton::Middle, mods);
        cx.run_until_parked();
        check(cx, View::List(c), &[c]);
        click(cx, format!("project-close-{c}"));
        check(cx, View::Inbox, &[]);
        click(cx, "tab-undo".into());
        check(cx, View::List(c), &[c]);
        click(cx, "project-tabs-more".into());
        click(cx, format!("project-choice-{a}"));
        check(cx, View::List(a), &[c, a]);
        assert_eq!(store.lists().unwrap().len(), 3);
        assert!(store.changes_since(cursor).unwrap().0.is_empty());
    }

    #[gpui::test]
    fn project_tabs_keep_header_and_restore_only_matching_details(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let [board, list, other] = ["Studio", "Inbox zero", "Travel"].map(|name| store.create_list(name).unwrap().id);
        store.set_setting(&format!("kanban:list:{board}"), "1").unwrap();
        let task = store.add_task("Keep this detail").unwrap().id;
        store.set_list(task, Some(board)).unwrap();
        let row = store.add_task("List item").unwrap().id;
        store.set_list(row, Some(list)).unwrap();
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let mut v = TodoView::new(store.clone(), window, cx);
            v.toggle_lists(cx);
            for id in [board, list, other, board] {
                v.select_tab_destination(View::List(id), window, cx);
            }
            v
        });
        cx.simulate_resize(gpui::size(px(1280.), px(800.)));
        cx.run_until_parked();
        let tab = |cx: &mut gpui::VisualTestContext| cx.debug_bounds(format!("project-tab-{list}").leak()).unwrap();
        let original = tab(cx);
        cx.update(|_, cx| view.update(cx, |v, cx| v.select(task, cx)));
        cx.run_until_parked();
        assert_eq!(original, tab(cx));
        cx.simulate_click(original.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(original, tab(cx));
        cx.update(|_, cx| assert_eq!(view.read(cx).selected, Some(row)));
        cx.simulate_keystrokes("ctrl-shift-tab");
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(view.read(cx).view, View::List(board));
            assert_eq!(view.read(cx).selected, Some(task));
        });
        cx.simulate_keystrokes("ctrl-tab");
        cx.run_until_parked();
        store.set_list(task, Some(other)).unwrap();
        let target = cx.debug_bounds(format!("project-tab-{board}").leak()).unwrap();
        cx.simulate_click(target.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.view, View::List(board));
            assert_eq!(v.selected, None, "never resurrect a task moved out by a different client");
        });
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-t" } else { "ctrl-t" });
        cx.run_until_parked();
        assert!(cx.debug_bounds("project-switcher").is_some());
        cx.simulate_input("studio");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).projects.tabs, [board, list, other]));
        let close = cx.debug_bounds(format!("project-close-{list}").leak()).unwrap().center();
        cx.simulate_click(close, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-shift-t" } else { "ctrl-shift-t" });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(view.read(cx).view, View::List(list));
            assert_eq!(view.read(cx).projects.tabs, [board, list, other]);
        });

        // Two regular slots next to one pin. Revealing a third title must not expose
        // a detached close button from the hidden first title or move the pin.
        let fourth = store.create_list("A long fourth project").unwrap().id;
        cx.update(|window, cx| view.update(cx, |v, cx| {
            v.toggle_project_pin(board, window, cx);
            v.select_view(View::List(fourth), window, cx);
        }));
        cx.simulate_resize(gpui::size(px(640.), px(700.)));
        cx.run_until_parked();
        let strip = cx.debug_bounds("project-tabs").unwrap();
        let pin = cx.debug_bounds(format!("project-tab-{board}").leak()).unwrap();
        let active = cx.debug_bounds(format!("project-tab-{fourth}").leak()).unwrap();
        let hidden_close = cx.debug_bounds(format!("project-close-{list}").leak()).unwrap();
        assert_eq!(pin.left(), strip.left());
        assert!(active.right() <= strip.right() && active.left() >= pin.right());
        assert!(hidden_close.right() <= pin.right(), "{hidden_close:?} overlaps {strip:?}");
    }
}
