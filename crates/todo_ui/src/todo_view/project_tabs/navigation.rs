//! Project IDs stay distinct from built-in views, including in the local settings.
//! One transient slot is shared by ordinary sidebar clicks. Explicit navigation
//! through +, the pin menu or a double click commits that destination.
use super::*;

const SMART_PINS: &str = "project_tabs:smart:v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    Project(Id),
    Inbox,
    Today,
    /// Another task view occupies the active slot only while displayed.
    Current,
}

impl Route {
    pub(super) fn current(view: &View) -> Self {
        match view {
            View::List(id) => Self::Project(*id),
            View::Inbox => Self::Inbox,
            View::Today => Self::Today,
            _ => Self::Current,
        }
    }

    pub(super) fn view(self) -> Option<View> {
        match self {
            Self::Project(id) => Some(View::List(id)),
            Self::Inbox => Some(View::Inbox),
            Self::Today => Some(View::Today),
            Self::Current => None,
        }
    }

    pub(super) fn name(self, strings: &Strings) -> &'static str {
        match self {
            Self::Inbox => strings.inbox,
            Self::Today => strings.today,
            _ => "",
        }
    }

    pub(super) fn slug(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Today => "today",
            _ => "current",
        }
    }

    pub(super) fn icon(self) -> IconName {
        match self {
            Self::Inbox => IconName::Inbox,
            Self::Today => IconName::CalendarCheck,
            _ => IconName::Layers,
        }
    }

    pub(super) fn load_pins(store: &Store) -> Vec<Self> {
        let mut pins = Vec::new();
        if let Ok(Some(value)) = store.setting(SMART_PINS) {
            for name in value.lines() {
                let route = match name {
                    "inbox" => Self::Inbox,
                    "today" => Self::Today,
                    _ => continue,
                };
                if !pins.contains(&route) {
                    pins.push(route);
                }
            }
        }
        pins
    }
}

impl TodoView {
    pub(in crate::todo_view) fn uses_tab_bar(&self) -> bool {
        !matches!(self.view, View::Summary | View::Search(_))
            && (Self::resumable(&self.view) || !self.show_lists
                || !self.projects.tabs.is_empty() || !self.projects.smart.is_empty()
                || self.projects.menu.is_some_and(Menu::searchable))
    }

    pub(super) fn tab_routes(&self) -> Vec<Route> {
        let nav = &self.projects;
        let current = Route::current(&self.view);
        let pin_count = nav.pins.len();
        let mut tabs = nav.smart.clone();
        tabs.extend(nav.tabs.iter().take(pin_count).copied().map(Route::Project));
        if !matches!(current, Route::Project(_)) && !tabs.contains(&current) {
            tabs.push(current);
        }
        tabs.extend(nav.tabs.iter().skip(pin_count).copied().map(Route::Project));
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
            self.select_view(view, window, cx);
        }
    }

    pub(super) fn change_smart_pin(&mut self, route: Route, shift: Option<isize>, cx: &mut Context<Self>) {
        if !matches!(route, Route::Today | Route::Inbox) {
            return;
        }
        let mut pins = self.projects.smart.clone();
        if let Some(ix) = pins.iter().position(|item| *item == route) {
            if let Some(delta) = shift {
                let Some(to) = ix.checked_add_signed(delta).filter(|ix| *ix < pins.len()) else { return };
                pins.swap(ix, to);
            } else {
                pins.remove(ix);
            }
        } else if shift.is_none() {
            pins.push(route);
        }
        let value = pins.iter().map(|r| r.slug()).collect::<Vec<_>>().join("\n");
        self.projects.save_failed = self.store.set_setting(SMART_PINS, &value).is_err();
        if !self.projects.save_failed {
            self.projects.smart = pins;
            self.projects.reveal.set(None);
            self.refresh_project_shortcuts(cx);
        } else if self.projects.menu.is_none() {
            self.tab_notice(Notice::Error, cx);
        }
        cx.notify();
    }

    pub(in crate::todo_view) fn keep_tab(&mut self, id: Id, cx: &mut Context<Self>) -> bool {
        if self.projects.saved.preview_id() != Some(id) {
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
        if keep || self.is_list_archived(id) {
            self.keep_tab(id, cx);
        } else if let Some(previous) = self.projects.saved.preview_id()
            && previous != id && self.has_tab_draft(&View::List(previous), cx)
            && !self.keep_tab(previous, cx)
        {
            return;
        }
        self.projects.preview_next = (!keep).then_some(id);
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
            Notice::Closed(id) => self.open_project_tab(id, window, cx),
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
            Notice::Error => {}
        }
    }
}
