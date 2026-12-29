//! Handles are weak. A window can be removed independently of the lifetime
//! of any of its entities or of the application services.

use crate::app_view::AppView;
use crate::quick_add_window::QuickAddWindow;
use crate::settings_window::SettingsWindow;
use desktop_common::window_requests::FocusedTarget;
use gpui::{App, Global, WindowHandle, WindowId};

pub(crate) type Workspace = WindowHandle<AppView>;

#[derive(Default)]
pub(crate) struct WindowRegistry {
    // One MRU order across both document kinds. Routing can still select
    // just workspaces without letting a focused editor intercept IPC.
    documents: Vec<(Workspace, Option<FocusedTarget>)>,
    settings: Option<WindowHandle<SettingsWindow>>,
    quick_add: Option<WindowHandle<QuickAddWindow>>,
}

impl Global for WindowRegistry {}

impl WindowRegistry {
    pub(crate) fn init(cx: &mut App) {
        cx.set_global(Self::default());
    }

    pub(crate) fn mru(cx: &App) -> Option<Workspace> {
        cx.try_global::<Self>()?.documents.iter().find(|(_, target)| target.is_none()).map(|&(w, _)| w)
    }

    /// Reminders keep a single host even after the last workspace closes.
    /// IPC and the tray still route exclusively to workspaces.
    pub(crate) fn front_document(cx: &App) -> Option<Workspace> {
        let registry = cx.try_global::<Self>()?;
        Self::mru(cx).or_else(|| registry.documents.first().map(|&(w, _)| w))
    }

    pub(crate) fn workspaces(cx: &App) -> Vec<Workspace> {
        cx.global::<Self>().documents.iter().filter_map(|&(w, target)| target.is_none().then_some(w)).collect()
    }

    pub(crate) fn by_recency(cx: &App) -> Vec<Workspace> {
        cx.global::<Self>().documents.iter().map(|&(w, _)| w).collect()
    }

    /// Every document window participates in draft checks. Only full
    /// workspaces are destinations for IPC, the tray and tab transfers.
    pub(crate) fn documents(cx: &App) -> Vec<Workspace> {
        let mut handles = Self::workspaces(cx);
        handles.extend(cx.global::<Self>().documents.iter().filter_map(|&(w, target)| target.map(|_| w)));
        handles
    }

    pub(crate) fn entity(target: FocusedTarget, cx: &App) -> Option<Workspace> {
        cx.global::<Self>().documents.iter().find(|(_, key)| *key == Some(target)).map(|&(w, _)| w)
    }

    pub(crate) fn target(id: WindowId, cx: &App) -> Option<FocusedTarget> {
        cx.try_global::<Self>()?.documents.iter().find(|(w, _)| w.window_id() == id)?.1
    }

    pub(crate) fn register_entity(target: FocusedTarget, handle: Workspace, cx: &mut App) {
        cx.global_mut::<Self>().documents.insert(0, (handle, Some(target)));
        #[cfg(any(windows, target_os = "macos"))]
        cx.defer(crate::tray::update_minimize_target);
    }

    pub(crate) fn expand(handle: Workspace, cx: &mut App) {
        cx.global_mut::<Self>().documents.retain(|&(other, _)| other != handle);
        Self::activated(handle, cx);
    }

    pub(crate) fn document(id: WindowId, cx: &App) -> Option<Workspace> {
        cx.global::<Self>().documents.iter().find(|(w, _)| w.window_id() == id).map(|&(w, _)| w)
    }

    pub(crate) fn multiple(cx: &App) -> bool {
        cx.global::<Self>().documents.len() > 1
    }

    pub(crate) fn activated(handle: Workspace, cx: &mut App) {
        if let Some(index) = cx.global::<Self>().documents.iter().position(|&(w, _)| w == handle) {
            if index != 0 {
                cx.global_mut::<Self>().documents[..=index].rotate_right(1);
            }
            return;
        }
        cx.global_mut::<Self>().documents.insert(0, (handle, None));
        #[cfg(any(windows, target_os = "macos"))]
        cx.defer(crate::tray::update_minimize_target);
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
        let count = registry.documents.len();
        registry.documents.retain(|(w, _)| w.window_id() != id);
        let left = registry.documents.len();
        if count != left {
            cx.defer(crate::session_restore::SessionRestore::closed);
            #[cfg(any(windows, target_os = "macos"))]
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
