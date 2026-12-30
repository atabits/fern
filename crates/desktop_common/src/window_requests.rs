//! Window routing shared by task surfaces. The desktop shell owns the handles.

use fern_core::{Id, View};
use gpui::{App, Global, Window, WindowId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusedTarget {
    Project(Id),
    Task(Id),
    Today,
    Calendar,
    Focus,
}

impl FocusedTarget {
    pub fn for_view(view: &View) -> Option<Self> {
        match view {
            View::List(id) => Some(Self::Project(*id)),
            View::Today => Some(Self::Today),
            _ => None,
        }
    }

    pub fn open(self, cx: &mut App) {
        if let Some(requests) = cx.try_global::<WindowRequests>() {
            let open = requests.open;
            // The current window must be available for activation and positioning.
            cx.defer(move |cx| open(self, cx));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowChoice {
    pub id: WindowId,
    pub label: String,
    pub workspace: bool,
}

/// One snapshot for the native menu, in-app switcher and search. The
/// desktop shell rechecks the selected id before activating or moving.
#[derive(Default, PartialEq, Eq)]
pub struct WindowMenu {
    pub items: Vec<WindowChoice>,
    pub active: Option<WindowId>,
    pub bring_all: bool,
}

impl Global for WindowMenu {}

pub struct WindowRequests {
    pub open: fn(FocusedTarget, &mut App),
    pub target: fn(WindowId, &App) -> Option<FocusedTarget>,
}

impl Global for WindowRequests {}

pub fn focused_target(window: &Window, cx: &App) -> Option<FocusedTarget> {
    (cx.try_global::<WindowRequests>()?.target)(window.window_handle().window_id(), cx)
}

pub fn other_workspaces(source: WindowId, cx: &App) -> Vec<WindowChoice> {
    cx.try_global::<WindowMenu>().into_iter().flat_map(|menu| &menu.items)
        .filter(|item| item.workspace && item.id != source).cloned().collect()
}
