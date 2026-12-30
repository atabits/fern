//! Cross-platform system tray / menu bar icon, context menu, always-on-top, and minimize-to-tray.
//!
//! - **Windows**: Win32 `Shell_NotifyIconW` subclass (`tray/windows.rs`).
//! - **macOS**: AppKit `NSStatusBar` / `NSStatusItem` menu bar item (`tray/macos.rs`).
//! - **Linux**: freedesktop / KDE `StatusNotifierItem` over D-Bus via `ksni` (`tray/linux.rs`).

use std::rc::Rc;

use fern_core::{BadgeCountMode, Store};
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{App, Global, Window};

use crate::runtime::AppRuntime;
use crate::window_router::WindowRouter;
use crate::i18n::{self, CurrentLocale, Strings};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "macos")]
pub(crate) use macos::{install_quit_guard, refresh_dock_badge};
#[cfg(windows)]
use windows as platform;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
    use futures::channel::mpsc::UnboundedReceiver;
    use gpui::Window;

    use super::{TrayAction, TrayLabels, TrayPrefs};

    pub(super) fn set_tooltip(_tip: &str) {}
    pub(super) fn set_enabled(_is_enabled: bool) {}
    pub(super) fn set_always_on_top(_topmost: bool) {}
    pub(super) fn hide_to_tray_if_enabled(_window: &Window) -> bool {
        false
    }
    pub(super) fn prepare_quit() {}
    pub(super) fn restore_window(_window: &Window) -> bool {
        false
    }
    pub(super) fn update_labels(_labels: TrayLabels) {}
    pub(super) fn prepare_channel() -> UnboundedReceiver<TrayAction> {
        futures::channel::mpsc::unbounded().1
    }
    pub(super) fn init(_window: &Window, _prefs: TrayPrefs, _labels: TrayLabels) {}
}

const SETTING: &str = "minimize_to_tray";
const TOPMOST_SETTING: &str = "always_on_top";
const HIDE_DOCK_ICON_SETTING: &str = "hide_dock_icon";
const BADGE_COUNT_MODE_SETTING: &str = "badge_count_mode";

/// Cached tray preferences stored as a GPUI Global so `render()` never queries SQLite
/// and tray/hotkey toggles keep Settings and Account Menu in sync.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayPrefs {
    pub minimize_to_tray: bool,
    pub always_on_top: bool,
    pub hide_dock_icon: bool,
    pub badge_count_mode: BadgeCountMode,
}

impl Global for TrayPrefs {}

impl TrayPrefs {
    pub fn load(store: &Store) -> Self {
        Self {
            minimize_to_tray: enabled(store),
            always_on_top: always_on_top(store),
            hide_dock_icon: hide_dock_icon(store),
            badge_count_mode: badge_count_mode(store),
        }
    }

    pub fn current(store: &Store, cx: &mut App) -> Self {
        if let Some(prefs) = cx.try_global::<Self>() {
            *prefs
        } else {
            let prefs = Self::load(store);
            cx.set_global(prefs);
            prefs
        }
    }
}

/// Formats the macOS menu bar title shown beside the template icon.
/// A running Focus timer takes precedence over the task counter; zero hides the counter.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(super) fn format_status_title(focus_title: &str, badge_count: Option<usize>) -> String {
    if !focus_title.is_empty() {
        format!(" {focus_title}")
    } else if let Some(count) = badge_count.filter(|&n| n > 0) {
        format!(" {count}")
    } else {
        String::new()
    }
}

/// Hiding the Dock icon must not discard the count used by the menu bar.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(super) fn format_dock_badge(badge_count: Option<usize>, hide_dock_icon: bool) -> Option<String> {
    badge_count.filter(|&n| !hide_dock_icon && n > 0).map(|n| n.to_string())
}

#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TrayLabels {
    pub focus: &'static str,
    pub start_pomo: &'static str,
    pub stopwatch: &'static str,
    pub always_on_top: &'static str,
    pub quit: &'static str,
}

impl TrayLabels {
    pub(super) fn from_strings(strings: &'static Strings) -> Self {
        Self {
            focus: strings.tray_focus,
            start_pomo: strings.tray_start_pomo,
            stopwatch: strings.tray_stopwatch,
            always_on_top: strings.tray_always_on_top,
            quit: strings.tray_quit,
        }
    }
}

#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), allow(dead_code))]
pub enum TrayAction {
    StartPomo,
    StartStopwatch,
    ToggleAlwaysOnTop,
    Activate,
    #[cfg(windows)]
    Ipc,
    #[cfg(windows)]
    Reload,
    Quit,
}

/// Updates the tray icon hover tooltip (e.g. to show a running Focus timer).
pub fn set_tooltip(tip: &str) {
    platform::set_tooltip(tip);
}

pub fn enabled(store: &Store) -> bool {
    store.setting(SETTING).ok().flatten().as_deref() == Some("1")
}

pub fn set_enabled(store: &Store, is_enabled: bool, cx: &mut App) -> anyhow::Result<()> {
    store.set_setting(SETTING, if is_enabled { "1" } else { "0" })?;
    platform::set_enabled(is_enabled);
    let mut prefs = TrayPrefs::current(store, cx);
    prefs.minimize_to_tray = is_enabled;
    cx.set_global(prefs);
    cx.refresh_windows();
    Ok(())
}

pub fn always_on_top(store: &Store) -> bool {
    store.setting(TOPMOST_SETTING).ok().flatten().as_deref() == Some("1")
}

pub fn set_always_on_top(store: &Store, topmost: bool, cx: &mut App) -> anyhow::Result<()> {
    store.set_setting(TOPMOST_SETTING, if topmost { "1" } else { "0" })?;
    platform::set_always_on_top(topmost);
    let mut prefs = TrayPrefs::current(store, cx);
    prefs.always_on_top = topmost;
    cx.set_global(prefs);
    cx.refresh_windows();
    Ok(())
}

pub fn hide_dock_icon(store: &Store) -> bool {
    store.setting(HIDE_DOCK_ICON_SETTING).ok().flatten().as_deref() == Some("1")
}

pub fn set_hide_dock_icon(store: &Store, hide: bool, cx: &mut App) -> anyhow::Result<()> {
    store.set_setting(HIDE_DOCK_ICON_SETTING, if hide { "1" } else { "0" })?;
    #[cfg(target_os = "macos")]
    platform::set_hide_dock_icon(hide);
    let mut prefs = TrayPrefs::current(store, cx);
    prefs.hide_dock_icon = hide;
    cx.set_global(prefs);
    cx.refresh_windows();
    Ok(())
}

pub fn badge_count_mode(store: &Store) -> BadgeCountMode {
    store
        .setting(BADGE_COUNT_MODE_SETTING)
        .ok()
        .flatten()
        .as_deref()
        .and_then(BadgeCountMode::from_code)
        .unwrap_or_default()
}

pub fn set_badge_count_mode(store: &Store, mode: BadgeCountMode, cx: &mut App) -> anyhow::Result<()> {
    store.set_setting(BADGE_COUNT_MODE_SETTING, mode.code())?;
    let mut prefs = TrayPrefs::current(store, cx);
    prefs.badge_count_mode = mode;
    cx.set_global(prefs);
    #[cfg(target_os = "macos")]
    refresh_badge_count(store, mode);
    cx.refresh_windows();
    Ok(())
}

#[cfg(target_os = "macos")]
fn refresh_badge_count(store: &Store, mode: BadgeCountMode) {
    let count = match store.badge_count(mode, chrono::Local::now().date_naive()) {
        Ok(count) => count,
        Err(err) => {
            desktop_common::logging::log_error("tray", format!("failed to compute badge count: {err:#}"));
            return;
        }
    };
    platform::set_badge_count(count);
}

/// When more than one workspace is open, use normal minimization. This
/// keeps each window individually reachable from the OS window switcher.
pub fn hide_to_tray_if_enabled(window: &Window, cx: &App) -> bool {
    crate::window_registry::WindowRegistry::documents(cx).len() == 1
        && crate::window_registry::WindowRegistry::mru(cx).is_some_and(|w| w.window_id() == window.window_handle().window_id())
        && platform::hide_to_tray_if_enabled(window)
}

/// Native minimize buttons on macOS and Windows can bypass GPUI actions.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn update_minimize_target(cx: &mut App) {
    let windows = crate::window_registry::WindowRegistry::documents(cx);
    if let [only] = windows.as_slice()
        && crate::window_registry::WindowRegistry::mru(cx) == Some(*only)
        && only.update(cx, |_, window, _| platform::set_minimize_target(Some(window))).is_ok()
    {
        return;
    }
    platform::set_minimize_target(None);
}

/// Marks the app as quitting and removes the tray icon so the window can close cleanly.
pub fn prepare_quit() {
    platform::prepare_quit();
}

#[cfg(windows)]
pub(crate) fn register_ipc_window(dir: &std::path::Path) {
    platform::register_ipc_window(dir);
}

/// Restore the requested workspace, even if it was hidden by a native minimize button.
pub fn restore_window(window: &Window) -> bool {
    platform::restore_window(window)
}

pub fn update_labels(strings: &'static Strings) {
    platform::update_labels(TrayLabels::from_strings(strings));
}

/// Creates and registers the tray action channel BEFORE `init()` adds the tray icon,
/// so early tray clicks during startup are queued rather than dropped.
pub fn prepare_channel() -> UnboundedReceiver<TrayAction> {
    platform::prepare_channel()
}

/// The application channel exists even when the tray icon is disabled.
/// Cancel AppKit's request and let the normal quit action check every
/// editor. Only the subsequent quit after prepare_quit may terminate.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn native_quit_allowed(sender: Option<&futures::channel::mpsc::UnboundedSender<TrayAction>>) -> bool {
    let Some(sender) = sender else { return true };
    if let Err(err) = sender.unbounded_send(TrayAction::Quit) {
        desktop_common::logging::log_error("tray", format!("could not forward native quit: {err}"));
    }
    false
}

pub fn init(window: &Window, store: &Store, cx: &mut App) {
    let labels = TrayLabels::from_strings(i18n::t(cx));
    let prefs = TrayPrefs::load(store);
    cx.set_global(prefs);
    platform::init(window, prefs, labels);
    #[cfg(target_os = "macos")]
    refresh_badge_count(store, prefs.badge_count_mode);
}

pub fn connect(
    mut rx: UnboundedReceiver<TrayAction>,
    store: Rc<Store>,
    cx: &mut App,
) {
    cx.observe_global::<CurrentLocale>(|cx| update_labels(i18n::t(cx))).detach();
    #[cfg(target_os = "macos")]
    {
        let store_for_data = store.clone();
        let seen = std::cell::Cell::new(desktop_common::data_version::DataVersion::snapshot(cx));
        cx.observe_global::<desktop_common::data_version::DataVersion>(move |cx| {
            let current = desktop_common::data_version::DataVersion::snapshot(cx);
            let prev = seen.replace(current);
            // DataScope::TASKS (bit 0) and DataScope::LISTS (bit 1) affect badge counts.
            if current[0] != prev[0] || current[1] != prev[1] {
                let mode = TrayPrefs::current(&store_for_data, cx).badge_count_mode;
                refresh_badge_count(&store_for_data, mode);
            }
        })
        .detach();

        // Recompute once the local calendar date rolls over past midnight.
        let store_for_day = store.clone();
        cx.spawn(async move |cx| {
            let mut last_day = chrono::Local::now().date_naive();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                let today = chrono::Local::now().date_naive();
                if today != last_day {
                    last_day = today;
                    cx.update(|cx| {
                        let mode = TrayPrefs::current(&store_for_day, cx).badge_count_mode;
                        refresh_badge_count(&store_for_day, mode);
                    });
                }
            }
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        while let Some(action) = rx.next().await {
            match action {
                TrayAction::StartPomo => {
                    cx.update(|cx| AppRuntime::start_focus_from_tray(false, cx));
                }
                TrayAction::StartStopwatch => {
                    cx.update(|cx| AppRuntime::start_focus_from_tray(true, cx));
                }
                TrayAction::ToggleAlwaysOnTop => {
                    cx.update(|cx| {
                        let next = !TrayPrefs::current(&store, cx).always_on_top;
                        if let Err(err) = set_always_on_top(&store, next, cx) {
                            desktop_common::logging::log_error("tray", format!("failed to save always_on_top setting: {err:#}"));
                        }
                    });
                }
                TrayAction::Activate => cx.update(WindowRouter::activate),
                #[cfg(windows)]
                TrayAction::Ipc => {
                    let command = crate::data_dir().ok()
                        .and_then(|dir| crate::single_instance::take_pending_command(&dir))
                        .unwrap_or(crate::single_instance::IpcCommand::Activate);
                    cx.update(|cx| crate::handle_ipc_command(command, cx));
                }
                #[cfg(windows)]
                TrayAction::Reload => {
                    cx.update(|cx| crate::handle_ipc_command(crate::single_instance::IpcCommand::Reload, cx));
                }
                TrayAction::Quit => {
                    if cx.update(crate::shutdown::ExitCoordinator::quit) {
                        break;
                    }
                }
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_badge_formatting_prefers_focus_timer_and_hides_zero() {
        assert_eq!(format_status_title("", None), "");
        assert_eq!(format_status_title("", Some(0)), "");
        assert_eq!(format_status_title("", Some(3)), " 3");
        assert_eq!(format_status_title("24:59", Some(3)), " 24:59");
        assert_eq!(format_status_title("12:00 (Paused)", None), " 12:00 (Paused)");

        assert_eq!(format_dock_badge(None, false), None);
        assert_eq!(format_dock_badge(Some(0), false), None);
        assert_eq!(format_dock_badge(Some(12), false), Some("12".to_owned()));
        assert_eq!(format_dock_badge(Some(12), true), None);
    }

    #[gpui::test]
    fn dock_and_badge_prefs_round_trip_through_store_and_global(cx: &mut gpui::TestAppContext) {
        let store = Store::open_in_memory().unwrap();
        cx.update(|cx| {
            let initial = TrayPrefs::current(&store, cx);
            assert!(!initial.hide_dock_icon);
            assert_eq!(initial.badge_count_mode, BadgeCountMode::Off);

            set_hide_dock_icon(&store, true, cx).unwrap();
            assert!(hide_dock_icon(&store));
            assert!(TrayPrefs::current(&store, cx).hide_dock_icon);

            set_badge_count_mode(&store, BadgeCountMode::Today, cx).unwrap();
            assert_eq!(badge_count_mode(&store), BadgeCountMode::Today);
            assert_eq!(TrayPrefs::current(&store, cx).badge_count_mode, BadgeCountMode::Today);

            set_badge_count_mode(&store, BadgeCountMode::Overdue, cx).unwrap();
            assert_eq!(TrayPrefs::load(&store).badge_count_mode, BadgeCountMode::Overdue);

            set_hide_dock_icon(&store, false, cx).unwrap();
            assert!(!TrayPrefs::load(&store).hide_dock_icon);
        });
    }
}
