//! Only local navigation metadata crosses a restart. No task content, search
//! queries, pending inputs, attachments or order changes are written to the feed.
use super::*;
use serde_json::{Value, json};

const SESSION: &str = "project_tabs:session:v1";

/// A workspace's local slots and display state. Pins and recent projects
/// always come from the live profile, and input buffers never enter this type.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowTabs {
    pub open: Vec<Id>,
    pub active: String,
    pub sidebar: bool,
    lists_width: f32,
    detail_width: f32,
    mini_expanded: bool,
    // The same bounded position and order hints used by the single-window session.
    navigation: Value,
}

impl WindowTabs {
    pub fn valid(&self) -> bool {
        self.open.len() <= 4096 && self.navigation.is_object()
            && self.lists_width.is_finite() && self.detail_width.is_finite()
            && (Route::section(&self.active).is_some()
                || matches!(self.active.as_str(), "completed" | "wont_do" | "trash" | "summary")
                || self.active.strip_prefix("tag:").is_some_and(|name| !name.is_empty())
                || self.active.strip_prefix("day:").is_some_and(|date| date.parse::<NaiveDate>().is_ok())
                || self.active.strip_prefix("list:").is_some_and(|id| id.parse::<Id>().is_ok()))
    }
}

fn key(view: &View) -> Option<String> {
    match view {
        View::List(id) => Some(format!("list:{id}")),
        View::Day(date) => Some(format!("day:{date}")),
        _ => match Route::current(view) {
            Route::Current => None,
            section => Some(section.slug()),
        },
    }
}

// Optional hints only. Ignore unknown, duplicate and non-destination entries.
// These IDs never open a tab and never make a missing filter available.
fn encode_row(row: &[Route]) -> Vec<String> {
    row.iter().filter_map(|r| key(&r.view()?)).collect()
}

fn read_row(value: &Value) -> Vec<Route> {
    let mut seen = HashSet::new();
    value.as_array().into_iter().flatten().take(4096)
        .filter_map(Value::as_str)
        .filter_map(|s| Route::section(s).or_else(|| {
            Some(Route::Project(s.strip_prefix("list:")?.parse().ok()?))
        }))
        .filter(|r| seen.insert(*r))
        .collect()
}

fn offset(p: &Point<Pixels>) -> [f32; 2] {
    [p.x.into(), p.y.into()]
}

fn read_offset(value: &Value) -> Point<Pixels> {
    let pixel = |v: &Value| px(v.as_f64().unwrap_or_default().clamp(-10_000_000., 0.) as f32);
    gpui::point(pixel(&value[0]), pixel(&value[1]))
}

impl Position {
    fn encode(&self) -> Option<Value> {
        let view = key(&self.view)?;
        let columns: serde_json::Map<_, _> = self.columns.iter()
            .filter(|(k, h)| !k.starts_with("tag:") && offset(h) != [0., 0.])
            .take(128)
            .map(|(k, h)| (k.clone(), json!(offset(h)))).collect();
        Some(json!({
            "view": view,
            "selected": self.selected.map(|id| id.to_string()),
            "board": offset(&self.board),
            "timeline": offset(&self.timeline),
            "columns": columns,
            "list": self.list.as_ref().map(|top| (top.item_ix, f32::from(top.offset_in_item))),
        }))
    }

    fn decode(view: View, data: &Value) -> Self {
        let columns = data["columns"].as_object().into_iter().flatten()
            .filter(|(key, _)| key.len() <= 96)
            .take(128).map(|(k, v)| (k.clone(), read_offset(v))).collect();
        let list = data["list"][0].as_u64().map(|ix| gpui::ListOffset {
            item_ix: ix.min(10_000_000) as usize,
            offset_in_item: px(data["list"][1].as_f64().unwrap_or_default().clamp(0., 8192.) as f32),
        });
        Self {
            view,
            selected: data["selected"].as_str().and_then(|s| s.parse().ok()),
            card: None,
            board: read_offset(&data["board"]),
            timeline: read_offset(&data["timeline"]),
            timeline_from: None,
            columns,
            list,
        }
    }
}

impl TodoView {
    pub(super) fn resumable(view: &View) -> bool {
        !matches!(view, View::Summary | View::Search(_) | View::Completed | View::Trash | View::WontDo)
    }

    pub(super) fn current_tab_position(&self) -> Position {
        Position {
            view: self.view.clone(),
            selected: self.selected.filter(|_| !self.is_multi_selecting()),
            card: self.card,
            board: self.kanban.scroll.offset(),
            timeline: self.timeline.scroll.offset(),
            timeline_from: self.uses_timeline_layout().then_some(self.timeline.from),
            columns: self.kanban.col_scrolls.iter().map(|(k, h)| (k.clone(), h.offset())).collect(),
            list: (!self.uses_board_layout()).then(|| self.projects.list_top.unwrap_or_else(|| self.list_state.logical_scroll_top())),
        }
    }

    fn navigation_hints(&self) -> Value {
        let current = self.current_tab_position();
        let positions: Vec<_> = std::iter::once(&current).chain(self.projects.positions.iter())
            .filter(|position| !matches!(position.view, View::List(id) if !self.projects.tabs.contains(&id) || self.is_list_archived(id)))
            .filter_map(Position::encode)
            .take(POSITION_HISTORY)
            .collect();
        json!({
            "section": self.projects.section.map(Route::slug),
            "kept_sections": self.projects.kept_sections.iter().map(|r| r.slug()).collect::<Vec<_>>(),
            "preview": self.projects.saved.preview_id().map(|id| id.to_string()),
            "positions": positions,
            "layout": {
                "pinned": encode_row(&self.projects.order.pinned),
                "ordinary": encode_row(&self.projects.order.ordinary),
            },
        })
    }

    pub fn window_tabs(&self) -> WindowTabs {
        let navigation = self.navigation_hints();
        let active = match &self.view {
            View::Completed => "completed".into(),
            View::WontDo => "wont_do".into(),
            View::Trash => "trash".into(),
            View::Summary => "summary".into(),
            View::Tag(name) => format!("tag:{name}"),
            // Do not copy search text into a session file.
            view => key(view).unwrap_or_else(|| navigation["positions"][0]["view"].as_str().unwrap_or("inbox").into()),
        };
        WindowTabs {
            open: self.projects.saved.open_slots().to_vec(),
            active,
            sidebar: self.show_lists,
            lists_width: self.lists_width,
            detail_width: self.detail_width,
            mini_expanded: self.mini_expanded,
            navigation,
        }
    }

    /// Called from normal close, quit and update/restart, never on every scroll event.
    pub fn save_tab_session(&self) {
        if !self.projects.saved.saves_session() || self.load_error.is_some() || self.loaded_view.as_ref() != Some(&self.view) {
            return;
        }
        let mut data = self.navigation_hints();
        data["active"] = data["positions"][0]["view"].clone();
        data["sidebar"] = self.show_lists.into();
        if let Err(err) = self.projects.saved.save_fallback_slots(&self.store)
            .and_then(|()| self.store.set_setting(SESSION, &data.to_string()))
        {
            desktop_common::logging::log_warn("project_tabs", format!("cannot save session: {err:#}"));
        }
    }

    fn session_view(&self, name: &str) -> Option<View> {
        if let Some(route) = Route::section(name) {
            return route.view().filter(|_| route.available(&self.filters));
        }
        match name {
            "completed" => return Some(View::Completed),
            "wont_do" => return Some(View::WontDo),
            "trash" => return Some(View::Trash),
            "summary" => return Some(View::Summary),
            _ => {}
        }
        let (kind, value) = name.split_once(':')?;
        match kind {
            "day" => Some(View::Day(value.parse().ok()?)),
            "tag" if self.tags.iter().any(|t| t.name == value) => Some(View::Tag(value.into())),
            "list" => {
                let id = value.parse().ok()?;
                (self.projects.tabs.contains(&id)
                    || (self.preferences.tab_bar == TabBarMode::Never && !self.is_list_archived(id)
                        && self.lists.iter().any(|list| list.id == id)))
                    .then_some(View::List(id))
            }
            _ => None,
        }
    }

    pub(in crate::todo_view) fn restore_window_tabs(&mut self, tabs: &WindowTabs, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.saved.restore_slots(&tabs.open);
        self.show_lists = tabs.sidebar;
        self.lists_width = tabs.lists_width.clamp(lists_panel::MIN_WIDTH, lists_panel::MAX_WIDTH);
        self.detail_width = tabs.detail_width.clamp(DETAIL_MIN_WIDTH, 4096.);
        self.mini_expanded = tabs.mini_expanded;
        if self.load_error.is_none() {
            self.refresh_project_shortcuts(cx);
            self.resume_navigation(&tabs.navigation, Some(&tabs.active), window, cx);
        }
    }

    /// Validate against the first real snapshot. Missing projects may be temporarily
    /// unavailable during sync. Ignore their session position without pruning OPEN.
    pub(in crate::todo_view) fn restore_tab_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.projects.saved.saves_session() || self.load_error.is_some() {
            return;
        }
        let Some(data) = self.store.setting(SESSION).ok().flatten()
            .filter(|s| s.len() <= 1_048_576)
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .filter(|v| v.is_object()) else { return };
        if let Some(show) = data["sidebar"].as_bool() {
            self.show_lists = show;
        }
        self.resume_navigation(&data, data["active"].as_str(), window, cx);
    }

    fn resume_navigation(&mut self, data: &Value, active: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.order.pinned = read_row(&data["layout"]["pinned"]);
        self.projects.order.ordinary = read_row(&data["layout"]["ordinary"]);
        if let Some(id) = data["preview"].as_str().and_then(|s| s.parse().ok())
            && !self.is_list_archived(id) && self.lists.iter().any(|l| l.id == id)
            && !self.projects.tabs.contains(&id)
        {
            self.projects.saved.resume_preview(id);
            self.refresh_project_shortcuts(cx);
        }
        let mut seen = HashSet::new();
        self.projects.positions = data["positions"].as_array().into_iter().flatten().take(POSITION_HISTORY)
            .filter_map(|item| {
                let view = self.session_view(item["view"].as_str()?)?;
                seen.insert(view.clone()).then(|| Position::decode(view, item))
            }).collect();
        let Some(active) = active.and_then(|name| self.session_view(name)) else { return };
        // Sessions from earlier builds can omit the section. Do not inherit
        // a placeholder Inbox from the first snapshot of a project session.
        self.projects.section = data["section"].as_str().and_then(Route::section);
        // Optional and ID-only. Older sessions just have the last section.
        for key in data["kept_sections"].as_array().into_iter().flatten().take(256) {
            if let Some(route) = key.as_str().and_then(Route::section)
                && Some(route) != self.projects.section && !self.projects.kept_sections.contains(&route)
                && route.available(&self.filters) && !self.projects.smart.contains(&route)
            {
                self.projects.kept_sections.push(route);
            }
        }
        self.view = active;
        self.reload_inner(true, false, cx);
        if self.view == View::Summary {
            window.focus(&self.summary.focus_handle(cx), cx);
        } else {
            window.focus(&self.list_focus, cx);
        }
    }
}
