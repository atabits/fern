//! Window routing shared by task surfaces. The desktop shell owns the handles.

use fern_core::{Id, View};
use gpui::{App, Global, Window, WindowId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

pub struct WorkspaceChoice {
    pub id: WindowId,
    pub label: String,
}

pub struct WindowRequests {
    pub open: fn(FocusedTarget, &mut App),
    pub target: fn(WindowId, &App) -> Option<FocusedTarget>,
    pub destinations: fn(WindowId, &App) -> Vec<WorkspaceChoice>,
}

impl Global for WindowRequests {}

pub fn focused_target(window: &Window, cx: &App) -> Option<FocusedTarget> {
    (cx.try_global::<WindowRequests>()?.target)(window.window_handle().window_id(), cx)
}

pub fn other_workspaces(source: WindowId, cx: &App) -> Vec<WorkspaceChoice> {
    cx.try_global::<WindowRequests>().map(|requests| (requests.destinations)(source, cx)).unwrap_or_default()
}
