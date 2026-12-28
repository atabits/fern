//! Handles are weak. A window can be removed independently of the lifetime
//! of any of its entities or of the application services.

use crate::app_view::AppView;
use crate::quick_add_window::QuickAddWindow;
use crate::settings_window::SettingsWindow;
use gpui::{App, Global, WindowHandle, WindowId};

pub(crate) type Workspace = WindowHandle<AppView>;

#[derive(Default)]
pub(crate) struct WindowRegistry {
    workspaces: Vec<Workspace>,
    settings: Option<WindowHandle<SettingsWindow>>,
    quick_add: Option<WindowHandle<QuickAddWindow>>,
}

impl Global for WindowRegistry {}

impl WindowRegistry {
    pub(crate) fn init(cx: &mut App) {
        cx.set_global(Self::default());
    }

    pub(crate) fn mru(cx: &App) -> Option<Workspace> {
        cx.try_global::<Self>()?.workspaces.first().copied()
    }

    pub(crate) fn workspaces(cx: &App) -> Vec<Workspace> {
        cx.global::<Self>().workspaces.clone()
    }

    pub(crate) fn focused(handle: Workspace, cx: &mut App) {
        if Self::mru(cx) == Some(handle) {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if !cx.global::<Self>().workspaces.contains(&handle) {
            cx.defer(crate::tray::update_minimize_target);
        }
        let windows = &mut cx.global_mut::<Self>().workspaces;
        windows.retain(|other| *other != handle);
        windows.insert(0, handle);
    }

    /// Returns true only when the last workspace was removed. Auxiliary
    /// windows do not participate in the last-workspace policy.
    pub(crate) fn closed(id: WindowId, cx: &mut App) -> bool {
        let registry = cx.global_mut::<Self>();
        if registry.settings.is_some_and(|w| w.window_id() == id) {
            registry.settings = None;
        }
        if registry.quick_add.is_some_and(|w| w.window_id() == id) {
            registry.quick_add = None;
        }
        let count = registry.workspaces.len();
        registry.workspaces.retain(|w| w.window_id() != id);
        let left = registry.workspaces.len();
        #[cfg(any(windows, target_os = "macos"))]
        if count != left {
            cx.defer(crate::tray::update_minimize_target);
        }
        count != 0 && left == 0
    }

    pub(crate) fn settings(cx: &App) -> Option<WindowHandle<SettingsWindow>> {
        cx.try_global::<Self>()?.settings
    }

    pub(crate) fn set_settings(handle: Option<WindowHandle<SettingsWindow>>, cx: &mut App) {
        cx.global_mut::<Self>().settings = handle;
    }

    pub(crate) fn quick_add(cx: &App) -> Option<WindowHandle<QuickAddWindow>> {
        cx.try_global::<Self>()?.quick_add
    }

    pub(crate) fn set_quick_add(handle: Option<WindowHandle<QuickAddWindow>>, cx: &mut App) {
        cx.global_mut::<Self>().quick_add = handle;
    }
}
