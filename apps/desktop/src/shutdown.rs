//! Coordinate drafts across windows before quitting or restarting. Release
//! process-wide resources once, even when the platform also calls `on_app_quit`.

use std::collections::HashMap;

use gpui::{App, Global, WindowId};
use todo_ui::TaskDraftSnapshot;

use crate::app_view::ExitIntent;
use crate::session_restore::SessionRestore;
use crate::window_registry::WindowRegistry;

#[derive(Default)]
pub struct AppShutdown {
    completed: bool,
}

impl Global for AppShutdown {}

impl AppShutdown {
    fn run_once_with(cx: &mut App, shutdown_fn: impl FnOnce(&mut App)) -> bool {
        if cx.try_global::<Self>().is_some_and(|state| state.completed) {
            return false;
        }
        cx.set_global(Self { completed: true });
        shutdown_fn(cx);
        true
    }

    /// Executes OS resource cleanup (global hotkeys, plugin workers, tray icon, single-instance lock)
    /// at most once across the lifetime of the process.
    pub fn run_once(cx: &mut App) -> bool {
        Self::run_once_with(cx, |cx| {
            SessionRestore::stop(cx);
            crate::hotkeys::shutdown(cx);
            crate::runtime::AppRuntime::shutdown(cx);
            crate::tray::prepare_quit();
            #[cfg(any(windows, unix))]
            crate::single_instance::disconnect(cx);
        })
    }
}

/// Collect discard decisions without throwing away any input until *every*
/// window has agreed. Earlier windows remain usable while another asks.
#[derive(Default)]
pub(crate) struct ExitCoordinator {
    intent: Option<ExitIntent>,
    approved: HashMap<WindowId, TaskDraftSnapshot>,
}

impl Global for ExitCoordinator {}

impl ExitCoordinator {
    pub(crate) fn cancel(cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.remove_global::<Self>();
        }
    }

    pub(crate) fn approved(id: WindowId, intent: ExitIntent, todo: &todo_ui::TodoView, cx: &App) -> bool {
        cx.try_global::<Self>()
            .filter(|state| state.intent == Some(intent))
            .and_then(|state| state.approved.get(&id))
            .is_some_and(|saved| *saved == todo.draft_snapshot(cx))
    }

    pub(crate) fn resume(id: WindowId, intent: ExitIntent, drafts: TaskDraftSnapshot, cx: &mut App) {
        if !cx.try_global::<Self>().is_some_and(|state| state.intent == Some(intent)) {
            return;
        }
        cx.global_mut::<Self>().approved.insert(id, drafts);
        cx.defer(move |cx| {
            if !cx.try_global::<Self>().is_some_and(|state| state.intent == Some(intent)) {
                return;
            }
            match intent {
                ExitIntent::Quit => {
                    Self::quit(cx);
                }
                ExitIntent::Restart => Self::restart(cx),
                ExitIntent::Close => {}
            }
        });
    }

    fn ready(intent: ExitIntent, cx: &mut App) -> bool {
        if let Some(launcher) = WindowRegistry::quick_add(cx)
            && !matches!(launcher.update(cx, |qa, window, cx| qa.prepare_exit(window, cx)), Ok(true))
        {
            Self::cancel(cx);
            return false;
        }
        if !cx.try_global::<Self>().is_some_and(|state| state.intent == Some(intent)) {
            cx.set_global(Self { intent: Some(intent), ..Self::default() });
        }
        // Include sticky notes and inactive editors. A conflict or a failed
        // write always leaves its owning window open with the draft intact.
        for owner in cx.windows() {
            let ready = if let Some(note) = owner.downcast::<crate::sticky_note::StickyNote>() {
                matches!(note.update(cx, |note, window, cx| note.prepare_exit(window, cx)), Ok(true))
            } else {
                task_ui::task_detail::flush_window_text_edits(owner, cx)
            };
            if !ready {
                Self::cancel(cx);
                let _ = owner.update(cx, |_, window, _| {
                    crate::tray::restore_window(window);
                    window.activate_window();
                });
                return false;
            }
        }
        for handle in WindowRegistry::documents(cx) {
            let ready = handle.update(cx, |view, window, cx| {
                if view.prepare_exit(intent, window, cx) {
                    true
                } else {
                    crate::tray::restore_window(window);
                    window.activate_window();
                    false
                }
            });
            if !matches!(ready, Ok(true)) {
                return false;
            }
        }
        true
    }

    pub(crate) fn finish(cx: &mut App) {
        Self::cancel(cx);
        for handle in WindowRegistry::documents(cx).into_iter().rev() {
            let _ = handle.update(cx, |view, _, cx| view.finish_close(cx));
        }
        if let Some(settings) = WindowRegistry::settings(cx) {
            let _ = settings.update(cx, |settings, window, cx| settings.close_now(window, cx));
        }
        AppShutdown::run_once(cx);
    }

    pub(crate) fn quit(cx: &mut App) -> bool {
        if !Self::ready(ExitIntent::Quit, cx) {
            return false;
        }
        Self::finish(cx);
        cx.quit();
        true
    }

    pub(crate) fn restart(cx: &mut App) {
        if Self::ready(ExitIntent::Restart, cx)
            && let Some(updater) = crate::updater::updater(cx)
        {
            updater.update(cx, |updater, cx| updater.restart_confirmed(cx));
        }
    }

    /// Only the global shortcuts and the single-instance lock must be free
    /// before spawning the replacement. Keep the editors and workers intact
    /// until launch succeeds so a failure can return to a usable application.
    pub(crate) fn launch_update(cx: &mut App, launch: impl FnOnce() -> anyhow::Result<()>) -> anyhow::Result<()> {
        let session = SessionRestore::stop(cx);
        let shortcuts = crate::hotkeys::shutdown(cx);
        #[cfg(any(windows, unix))]
        let profile = crate::single_instance::disconnect(cx);
        if let Err(error) = launch() {
            if let Some(session) = session {
                cx.set_global(session);
            }
            Self::cancel(cx);
            #[cfg(any(windows, unix))]
            if let Some(profile) = profile
                && let Err(err) = crate::single_instance::reconnect(profile, cx)
            {
                desktop_common::logging::log_error("ipc", format!("failed to reconnect after update: {err:#}"));
            }
            if let Some(store) = shortcuts {
                crate::hotkeys::init(store, cx);
            }
            return Err(error);
        }
        Self::finish(cx);
        cx.quit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn app_shutdown_runs_exactly_once(cx: &mut gpui::TestAppContext) {
        let mut calls = 0usize;
        cx.update(|cx| {
            assert!(AppShutdown::run_once_with(cx, |_| calls += 1));
            assert!(!AppShutdown::run_once_with(cx, |_| calls += 1));
            assert!(!AppShutdown::run_once_with(cx, |_| calls += 1));
        });
        assert_eq!(calls, 1);
    }
}
