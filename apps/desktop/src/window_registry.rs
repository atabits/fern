//! Handles are weak. A window can be removed independently of the lifetime
//! of any of its entities or of the application services.

use crate::app_view::AppView;
use crate::quick_add_window::QuickAddWindow;
use crate::settings_window::SettingsWindow;
use desktop_common::window_requests::{FocusedTarget, WorkspaceChoice};
use gpui::{App, Global, WindowHandle, WindowId};

pub(crate) type Workspace = WindowHandle<AppView>;

#[derive(Default)]
pub(crate) struct WindowRegistry {
    workspaces: Vec<Workspace>,
    entities: Vec<(FocusedTarget, Workspace)>,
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

    /// Reminders keep a single host even after the last workspace closes.
    /// IPC and the tray still route exclusively to workspaces.
    pub(crate) fn front_document(cx: &App) -> Option<Workspace> {
        let registry = cx.try_global::<Self>()?;
        Self::mru(cx).or_else(|| registry.entities.first().map(|&(_, w)| w))
    }

    pub(crate) fn workspaces(cx: &App) -> Vec<Workspace> {
        cx.global::<Self>().workspaces.clone()
    }

    /// Every document window participates in draft checks. Only full
    /// workspaces are destinations for IPC, the tray and tab transfers.
    pub(crate) fn documents(cx: &App) -> Vec<Workspace> {
        let registry = cx.global::<Self>();
        registry.workspaces.iter().copied().chain(registry.entities.iter().map(|&(_, w)| w)).collect()
    }

    pub(crate) fn entity(target: FocusedTarget, cx: &App) -> Option<Workspace> {
        cx.global::<Self>().entities.iter().find(|(key, _)| *key == target).map(|&(_, w)| w)
    }

    pub(crate) fn target(id: WindowId, cx: &App) -> Option<FocusedTarget> {
        cx.try_global::<Self>()?.entities.iter().find(|(_, w)| w.window_id() == id).map(|&(key, _)| key)
    }

    pub(crate) fn register_entity(target: FocusedTarget, handle: Workspace, cx: &mut App) {
        cx.global_mut::<Self>().entities.insert(0, (target, handle));
        #[cfg(any(windows, target_os = "macos"))]
        cx.defer(crate::tray::update_minimize_target);
    }

    pub(crate) fn expand(handle: Workspace, cx: &mut App) {
        cx.global_mut::<Self>().entities.retain(|&(_, other)| other != handle);
        Self::activated(handle, cx);
    }

    pub(crate) fn destinations(source: WindowId, cx: &App) -> Vec<WorkspaceChoice> {
        // Avoid reordering a menu under the pointer when activation changes.
        let mut windows = Self::workspaces(cx);
        windows.sort_by_key(|w| w.window_id().as_u64());
        let name = crate::i18n::t(cx).window_menu;
        windows.into_iter().enumerate().filter_map(|(index, handle)| {
            let id = handle.window_id();
            if id == source {
                return None;
            }
            let title = handle.read(cx).ok()?.window_title(cx);
            Some(WorkspaceChoice { id, label: format!("{name} {} · {title}", index + 1) })
        }).collect()
    }

    pub(crate) fn activated(handle: Workspace, cx: &mut App) {
        if Self::mru(cx) == Some(handle) {
            return;
        }
        if let Some(index) = cx.global::<Self>().entities.iter().position(|&(_, w)| w == handle) {
            if index != 0 {
                cx.global_mut::<Self>().entities[..=index].rotate_right(1);
            }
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

    /// A focused editor keeps the profile alive even with no workspace.
    pub(crate) fn closed(id: WindowId, cx: &mut App) -> bool {
        let registry = cx.global_mut::<Self>();
        if registry.settings.is_some_and(|w| w.window_id() == id) {
            registry.settings = None;
        }
        if registry.quick_add.is_some_and(|w| w.window_id() == id) {
            registry.quick_add = None;
        }
        let count = registry.workspaces.len() + registry.entities.len();
        registry.workspaces.retain(|w| w.window_id() != id);
        registry.entities.retain(|(_, w)| w.window_id() != id);
        let left = registry.workspaces.len() + registry.entities.len();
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
