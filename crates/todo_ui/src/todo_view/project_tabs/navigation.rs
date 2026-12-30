//! Project IDs stay distinct from built-in views, including in the local settings.
//! One transient slot is shared by ordinary sidebar clicks. Explicit navigation
//! through +, the pin menu or a double click commits that destination.
use super::*;

const SMART_PINS: &str = "project_tabs:smart:v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Route {
    Project(Id),
    Inbox,
    Today,
    All,
    Tomorrow,
    Week,
    Filter(Id),
    /// Another task view occupies the active slot only while displayed.
    Current,
}

impl Route {
    pub(super) const SECTIONS: [Self; 5] = [Self::Inbox, Self::All, Self::Today, Self::Tomorrow, Self::Week];

    pub(super) fn current(view: &View) -> Self {
        match view {
            View::List(id) => Self::Project(*id),
            View::Inbox => Self::Inbox,
            View::Today => Self::Today,
            View::All => Self::All,
            View::Tomorrow => Self::Tomorrow,
            View::Next7Days => Self::Week,
            View::Filter(id) => Self::Filter(*id),
            _ => Self::Current,
        }
    }

    pub(super) fn view(self) -> Option<View> {
        match self {
            Self::Project(id) => Some(View::List(id)),
            Self::Inbox => Some(View::Inbox),
            Self::Today => Some(View::Today),
            Self::All => Some(View::All),
            Self::Tomorrow => Some(View::Tomorrow),
            Self::Week => Some(View::Next7Days),
            Self::Filter(id) => Some(View::Filter(id)),
            Self::Current => None,
        }
    }

    pub(super) fn name(self, strings: &Strings, filters: &[(fern_core::SmartFilter, usize)]) -> String {
        match self {
            Self::Inbox => strings.inbox,
            Self::Today => strings.today,
            Self::All => strings.all,
            Self::Tomorrow => strings.tomorrow,
            Self::Week => strings.next_7_days_short,
            Self::Filter(id) => return filters.iter().find(|(f, _)| f.id == id)
                .map(|(f, _)| f.name.clone()).unwrap_or_default(),
            _ => "",
        }.to_owned()
    }

    pub(super) fn slug(self) -> String {
        match self {
            Self::Inbox => "inbox",
            Self::Today => "today",
            Self::All => "all",
            Self::Tomorrow => "tomorrow",
            Self::Week => "week",
            Self::Filter(id) => return format!("filter:{id}"),
            _ => "current",
        }.to_owned()
    }

    pub(super) fn section(key: &str) -> Option<Self> {
        Some(match key {
            "inbox" => Self::Inbox,
            "today" => Self::Today,
            "all" => Self::All,
            "tomorrow" => Self::Tomorrow,
            "week" => Self::Week,
            _ => Self::Filter(key.strip_prefix("filter:")?.parse().ok()?),
        })
    }

    pub(super) fn available(self, filters: &[(fern_core::SmartFilter, usize)]) -> bool {
        match self {
            Self::Project(_) | Self::Current => false,
            Self::Filter(id) => filters.iter().any(|(f, _)| f.id == id),
            _ => true,
        }
    }

    pub(super) fn icon(self) -> IconName {
        match self {
            Self::Inbox => IconName::Inbox,
            Self::Today => IconName::CalendarCheck,
            Self::Tomorrow => IconName::Sunrise,
            Self::Week => IconName::CalendarRange,
            Self::Filter(_) => IconName::Funnel,
            _ => IconName::Layers,
        }
    }

    pub(super) fn load_pins(store: &Store) -> Vec<Self> {
        Self::read_pins(store).unwrap_or_default()
    }

    pub(super) fn read_pins(store: &Store) -> anyhow::Result<Vec<Self>> {
        let mut pins = Vec::new();
        if let Some(value) = store.setting(SMART_PINS)? {
            for name in value.lines() {
                let Some(route) = Self::section(name) else { continue };
                if !pins.contains(&route) {
                    pins.push(route);
                }
            }
        }
        Ok(pins)
    }
}

impl TodoView {
    pub(in crate::todo_view) fn uses_task_header(&self) -> bool {
        !matches!(self.view, View::Summary | View::Search(_))
            && (Self::resumable(&self.view) || !self.show_lists
                || !self.projects.tabs.is_empty() || !self.projects.smart.is_empty()
                || self.projects.menu.is_some_and(Menu::searchable))
    }

    pub(in crate::todo_view) fn uses_tab_bar(&self) -> bool {
        let nav = &self.projects;
        self.focused.is_none() && self.uses_task_header() && match self.preferences.tab_bar {
            TabBarMode::Always => true,
            TabBarMode::Never => false,
            TabBarMode::Automatic => !nav.pins.is_empty() || !nav.smart.is_empty()
                || nav.page_count() > 1,
        }
    }

    /// In Automatic the first destination is just the current page. A normal
    /// navigation replaces it. Explicit opens, pins and unfinished work keep
    /// the source reachable. Never discard a slot before a successful load.
    pub(in crate::todo_view) fn single_page_source(&self, target: &View, cx: &App) -> Option<View> {
        let nav = &self.projects;
        if self.preferences.tab_bar != TabBarMode::Automatic || nav.opening_tab
            || !nav.pins.is_empty() || !nav.smart.is_empty()
            || nav.page_count() != 1
            || Route::current(target) == Route::Current
        {
            return None;
        }
        let source = nav.tabs.first().copied().map(View::List).or_else(|| nav.section.and_then(Route::view))?;
        (source != *target && !self.has_tab_draft(&source, cx)).then_some(source)
    }

    pub(in crate::todo_view) fn finish_single_page(&mut self, source: Option<View>, cx: &mut Context<Self>) {
        let Some(previous) = source else { return };
        if self.load_error.is_some() || self.loaded_view.as_ref() != Some(&self.view)
            || previous == self.view || self.is_current_view_archived_list()
        {
            return;
        }
        if let View::List(id) = previous {
            if self.projects.saved.leave_single(&self.store, id).is_err() {
                self.tab_notice(Notice::Error, cx);
            }
        } else if self.projects.section == Some(Route::current(&previous)) {
            self.projects.section = None;
        }
        self.refresh_project_shortcuts(cx);
    }

    /// The + menu, a modified click and Reopen all keep the source position.
    pub(in crate::todo_view) fn select_tab_destination(&mut self, target: View, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.tab_bar == TabBarMode::Never {
            self.select_view(target, window, cx);
            return;
        }
        if let View::List(id) = self.view
            && self.view != target && !self.uses_tab_bar() && !self.keep_tab(id, cx)
        {
            return;
        }
        // Explicit opens keep existing sections. Ordinary visits still
        // reuse the most recent unpinned section when switching projects.
        let dest = Route::current(&target);
        let nav = &self.projects;
        let restore = nav.last_closed_section.filter(|(route, _)| *route == dest);
        let keep = nav.section.filter(|source| {
            *source != dest && dest.available(&self.filters)
                && !nav.smart.contains(&dest) && !nav.kept_sections.contains(&dest)
        });
        if self.view != target {
            self.projects.notice = None;
        }
        self.projects.opening_tab = true;
        self.select_view(target, window, cx);
        self.projects.opening_tab = false;
        if let Some(source) = keep
            && self.load_error.is_none() && self.projects.section == Some(dest)
            && source.available(&self.filters) && !self.projects.smart.contains(&source)
        {
            let nav = &mut self.projects;
            if let Some((_, slot)) = restore && slot <= nav.kept_sections.len() {
                nav.kept_sections.insert(slot, dest);
                nav.section = Some(source);
            } else {
                nav.kept_sections.push(source);
            }
            nav.reveal.set(None);
            cx.notify();
        }
    }

    pub(in crate::todo_view) fn sync_tab_bar_mode(&mut self, previous: TabBarMode, cx: &mut Context<Self>) {
        if previous == self.preferences.tab_bar {
            return;
        }
        self.projects.reset();
        self.projects.reveal.set(None);
        self.projects.notice = None;
        // Hidden navigation does not mutate the open set. Reintroduce the
        // current page once, without evicting a parked draft.
        if previous == TabBarMode::Never
            && let View::List(id) = self.view
            && !self.is_list_archived(id) && self.lists.iter().any(|list| list.id == id)
            && !self.projects.saved.strip(&self.lists, &self.archived_list_ids).0.contains(&id)
        {
            if let Some(old) = self.projects.saved.preview_id()
                && self.has_tab_draft(&View::List(old), cx) && !self.keep_tab(old, cx)
            {
                return;
            }
            self.projects.saved.resume_preview(id);
        }
    }

    // The last unpinned section stays reachable while browsing projects. Pinned
    // shortcuts already have their own slot and never evict that return path.
    pub(super) fn refresh_section(&mut self) {
        let current = Route::current(&self.view);
        let nav = &mut self.projects;
        // A saved filter can arrive after the first sync snapshot. Like project
        // pins, hide missing destinations without erasing their local order.
        nav.smart.clear();
        nav.smart.extend(nav.saved_smart.iter().copied().filter(|r| r.available(&self.filters)));
        nav.kept_sections.retain(|r| r.available(&self.filters) && !nav.smart.contains(r));
        if self.preferences.tab_bar != TabBarMode::Never
            && current.available(&self.filters) && !nav.smart.contains(&current)
            && !nav.kept_sections.contains(&current)
        {
            nav.section = Some(current);
        } else if nav.section.is_some_and(|r| !r.available(&self.filters) || nav.smart.contains(&r)) {
            nav.section = None;
        }
        if nav.section.is_none() {
            nav.section = nav.kept_sections.pop();
        }
        if nav.last_closed_section.is_some_and(|(r, _)| !r.available(&self.filters)
            || nav.section == Some(r) || nav.smart.contains(&r) || nav.kept_sections.contains(&r))
        {
            nav.last_closed_section = None;
        }
        if let Some(Menu::Smart(route)) = nav.menu
            && !nav.smart.contains(&route) && nav.section != Some(route) && !nav.kept_sections.contains(&route)
        {
            nav.reset();
        }
    }

    pub(super) fn tab_routes(&self) -> Vec<Route> {
        let nav = &self.projects;
        let current = Route::current(&self.view);
        let pin_count = nav.pins.len();
        let mut tabs = nav.smart.clone();
        tabs.extend(nav.tabs.iter().take(pin_count).copied().map(Route::Project));
        tabs.extend(nav.kept_sections.iter().copied());
        tabs.extend(nav.section);
        if current == Route::Current {
            tabs.push(current);
        }
        tabs.extend(nav.tabs.iter().skip(pin_count).copied().map(Route::Project));
        nav.order.arrange(&mut tabs, nav.smart.len() + pin_count);
        tabs
    }

    pub(super) fn select_route(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if let Route::Project(id) = route {
            self.open_project_tab(id, window, cx);
        } else if let Some(view) = route.view() {
            self.close_project_menu(window, cx);
            self.projects.notice = None;
            self.projects.reveal.set(None);
            if self.view == view {
                window.focus(&self.list_focus, cx);
            }
            self.select_tab_destination(view, window, cx);
        }
    }

    pub(super) fn can_close_section(&self, route: Route) -> bool {
        let nav = &self.projects;
        nav.page_count() > 1 && (nav.section == Some(route) || nav.kept_sections.contains(&route))
    }

    pub(super) fn close_route(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if let Route::Project(id) = route {
            self.close_project_tab(id, window, cx);
            return;
        }
        if !self.can_close_section(route) {
            return;
        }
        self.close_project_menu(window, cx);
        if Route::current(&self.view) == route {
            let routes = self.tab_routes();
            let Some(slot) = routes.iter().position(|r| *r == route) else { return };
            let next = routes[slot + 1..].iter().chain(routes[..slot].iter().rev()).find_map(|r| r.view());
            let Some(target) = next else { return };
            self.select_view(target, window, cx);
            if self.load_error.is_some() || Route::current(&self.view) == route {
                return;
            }
        }
        let slot = self.projects.kept_sections.iter().position(|&r| r == route)
            .unwrap_or(self.projects.kept_sections.len());
        if self.projects.section == Some(route) {
            self.projects.section = None;
        }
        self.projects.kept_sections.retain(|&r| r != route);
        self.projects.reveal.set(None);
        self.refresh_project_shortcuts(cx);
        self.projects.last_closed_section = Some((route, slot));
        self.tab_notice(Notice::Closed(route), cx);
    }

    pub(super) fn change_smart_pin(&mut self, route: Route, shift: Option<isize>, cx: &mut Context<Self>) {
        if !route.available(&self.filters) {
            return;
        }
        let Ok(mut pins) = Route::read_pins(&self.store) else {
            self.tab_notice(Notice::Error, cx);
            return;
        };
        if let Some(ix) = pins.iter().position(|item| *item == route) {
            if let Some(delta) = shift {
                // Match project dragging: insert at the destination, keeping the
                // other visible pins in order and unsynced filters in their slots.
                let mut row: Vec<_> = pins.iter().copied().filter(|r| r.available(&self.filters)).collect();
                let Some(from) = row.iter().position(|r| *r == route) else { return };
                let Some(to) = from.checked_add_signed(delta).filter(|&i| i < row.len()) else { return };
                row.remove(from);
                row.insert(to, route);
                let slots = pins.iter_mut().filter(|r| r.available(&self.filters));
                for (slot, item) in slots.zip(row) {
                    *slot = item;
                }
            } else {
                pins.remove(ix);
            }
        } else if shift.is_none() {
            pins.push(route);
        }
        let value = pins.iter().map(|r| r.slug()).collect::<Vec<_>>().join("\n");
        self.projects.save_failed = self.store.set_setting(SMART_PINS, &value).is_err();
        if !self.projects.save_failed {
            self.projects.saved_smart = pins;
            cx.set_global(ProjectShortcutsChanged);
            self.projects.reveal.set(None);
            self.refresh_project_shortcuts(cx);
        } else if self.projects.menu.is_none() {
            self.tab_notice(Notice::Error, cx);
        }
        cx.notify();
    }

    pub(in crate::todo_view) fn keep_tab(&mut self, id: Id, cx: &mut Context<Self>) -> bool {
        if self.preferences.tab_bar == TabBarMode::Never || self.projects.saved.preview_id() != Some(id) {
            return true;
        }
        if self.projects.saved.keep(&self.store, id).is_err() {
            self.tab_notice(Notice::Error, cx);
            return false;
        }
        self.refresh_project_shortcuts(cx);
        cx.notify();
        true
    }

    pub(in crate::todo_view) fn track_tab_input(&mut self, cx: &mut Context<Self>) {
        if let View::List(id) = self.view
            && self.projects.saved.preview_id() == Some(id)
            && self.has_tab_draft(&self.view, cx)
        {
            self.keep_tab(id, cx);
        }
        cx.notify();
    }

    pub(in crate::todo_view) fn select_sidebar_project(&mut self, id: Id, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.tab_bar == TabBarMode::Never || self.is_list_archived(id) {
            self.select_view(View::List(id), window, cx);
            return;
        }
        if keep {
            if self.keep_tab(id, cx) {
                self.select_tab_destination(View::List(id), window, cx);
            }
            return;
        }
        if let Some(previous) = self.projects.saved.preview_id()
            && previous != id && self.has_tab_draft(&View::List(previous), cx)
            && !self.keep_tab(previous, cx)
        {
            return;
        }
        self.projects.preview_next = Some(id);
        self.select_view(View::List(id), window, cx);
        self.projects.preview_next = None;
    }

    fn closable_tabs(&self, anchor: Id, right: bool, cx: &App) -> Vec<Id> {
        let nav = &self.projects;
        let Some(at) = nav.tabs.iter().position(|id| *id == anchor) else { return Vec::new() };
        nav.tabs.iter().enumerate().filter(|(ix, id)| {
            (!right || *ix > at) && **id != anchor && !nav.pins.contains(id)
                && !self.is_list_archived(**id) && !self.has_tab_draft(&View::List(**id), cx)
        }).map(|(_, id)| *id).collect()
    }

    pub(super) fn can_close_group(&self, anchor: Id, right: bool, cx: &App) -> bool {
        !self.closable_tabs(anchor, right, cx).is_empty()
    }

    pub(super) fn close_tab_group(&mut self, anchor: Id, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.closable_tabs(anchor, right, cx);
        if ids.is_empty() {
            return;
        }
        let return_to = match self.view {
            View::List(id) if ids.contains(&id) => Some(id),
            _ => None,
        };
        match self.projects.saved.close_many(&self.store, &ids) {
            Ok(0) => return,
            Ok(_) => {}
            Err(_) => return self.tab_notice(Notice::Error, cx),
        }
        if return_to.is_some() {
            self.open_project_tab(anchor, window, cx);
        }
        self.refresh_project_shortcuts(cx);
        self.tab_notice(Notice::Group(return_to), cx);
    }

    pub(super) fn undo_tab_notice(&mut self, notice: Notice, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.notice = None;
        match notice {
            Notice::Closed(route) => self.select_route(route, window, cx),
            Notice::Group(previous) => {
                let valid = self.lists.iter().map(|l| l.id).filter(|id| !self.is_list_archived(*id)).collect();
                if self.projects.saved.undo_close_many(&self.store, &valid).is_err() {
                    return self.tab_notice(Notice::Error, cx);
                }
                self.refresh_project_shortcuts(cx);
                if let Some(id) = previous && self.projects.tabs.contains(&id) {
                    self.open_project_tab(id, window, cx);
                }
                cx.notify();
            }
            Notice::Error | Notice::TransferFailed => {}
        }
    }
}
