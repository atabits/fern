//! Profile-wide services outlive any individual workspace window.

use std::path::PathBuf;
use std::rc::Rc;

use desktop_common::plugin_bus::PluginBus;
use fern_core::{Preferences, Store};
use focus_ui::FocusController;
use gpui::{App, AppContext as _, Entity, Global};
use plugin_ui::PluginHost;

use crate::app_view::{AppView, dismiss_plugin_modal};
use crate::i18n;
use crate::reminders::ReminderController;
use crate::settings_window::{SettingsEvent, SettingsWindow};
use crate::sync_loop::SyncController;
use crate::window_registry::WindowRegistry;
use crate::window_router::WindowRouter;

pub(crate) struct AppRuntime {
    pub(crate) store: Rc<Store>,
    pub(crate) preferences: Preferences,
    pub(crate) sync: Entity<SyncController>,
    pub(crate) reminders: Entity<ReminderController>,
    pub(crate) focus: Entity<FocusController>,
}

impl Global for AppRuntime {}

impl AppRuntime {
    pub(crate) fn start(store: Rc<Store>, preferences: Preferences, safe_mode: bool, path: PathBuf, cx: &mut App) {
        if cx.has_global::<Self>() {
            return;
        }
        init_plugin_host(safe_mode, path, cx.global::<i18n::CurrentLocale>().0.code(), cx);
        Self::install(store, preferences, cx);
    }

    pub(crate) fn install(store: Rc<Store>, preferences: Preferences, cx: &mut App) {
        if cx.has_global::<Self>() {
            return;
        }
        cx.set_quit_mode(gpui::QuitMode::Explicit);
        desktop_common::ActivePreferences::sync_from_preferences(
            &preferences,
            desktop_common::sound::enabled(&store),
            cx,
        );
        let focus = cx.new(|cx| FocusController::new(store.clone(), cx));
        let sync = cx.new(|cx| SyncController::new(store.clone(), cx));
        let reminders = cx.new(|cx| ReminderController::new(store.clone(), cx));
        let mut last_tip = "Fern".to_owned();
        cx.observe(&focus, move |focus, cx| {
            let tip = match focus.read(cx).running_clock() {
                Some((clock, true)) => format!("Fern — ⏸ {clock}"),
                Some((clock, false)) => format!("Fern — {clock}"),
                None => "Fern".to_owned(),
            };
            if last_tip != tip {
                crate::tray::set_tooltip(&tip);
                last_tip = tip;
            }
        })
        .detach();
        cx.set_global(Self { store, preferences, focus, sync, reminders });
        WindowRegistry::init(cx);
        WindowRouter::init(cx);
        cx.observe_global::<i18n::CurrentLocale>(|cx| {
            let code = cx.global::<i18n::CurrentLocale>().0.code().to_owned();
            PluginHost::set_appearance(Some(code), None, cx);
        })
        .detach();
        cx.observe_global::<PluginBus>(|cx| {
            if cx.global::<PluginBus>().has_navigation() {
                cx.defer(AppView::route_plugin_actions);
            }
        })
        .detach();
        cx.intercept_keystrokes(|event, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let key = event.keystroke.key.as_str();
            if (key == "escape" && dismiss_plugin_modal(cx))
                || (matches!(key, "escape" | "left" | "up" | "down" | "enter")
                    && window.root::<AppView>().flatten().is_some_and(|root| {
                        root.read(cx).account_menu_open && root.update(cx, |view, cx| view.window_menu_key(key, cx))
                    }))
            {
                cx.stop_propagation();
            }
        })
        .detach();
    }

    pub(crate) fn watch_settings(handle: gpui::WindowHandle<SettingsWindow>, cx: &mut App) {
        WindowRegistry::set_settings(Some(handle), cx);
        if let Ok(settings) = handle.update(cx, |_, _, cx| cx.entity()) {
            cx.subscribe(&settings, move |_, event, cx| match event {
                SettingsEvent::Changed => Self::settings_changed(cx),
                SettingsEvent::Dismissed => {
                    if WindowRegistry::settings(cx) == Some(handle) {
                        WindowRegistry::set_settings(None, cx);
                    }
                }
            })
            .detach();
        }
    }

    pub(crate) fn start_focus_from_tray(stopwatch: bool, cx: &mut App) {
        let timer = cx.global::<Self>().focus.clone();
        timer.update(cx, |timer, cx| timer.start_mode(stopwatch, cx));
        focus_ui::focus_mini::open(timer, cx);
    }

    pub(crate) fn toggle_focus_mini(cx: &mut App) {
        focus_ui::focus_mini::toggle(cx.global::<Self>().focus.clone(), cx);
    }

    pub(crate) fn sync_now(cx: &mut App) {
        cx.global::<Self>().sync.clone().update(cx, |sync, cx| sync.sync_now(cx));
    }

    pub(crate) fn settings_changed(cx: &mut App) {
        cx.global::<Self>().sync.clone().update(cx, |sync, cx| sync.reconfigure(cx));
        Self::publish_external_change(cx);
    }

    pub(crate) fn publish_external_change(cx: &mut App) {
        let store = cx.global::<Self>().store.clone();
        match store.preferences() {
            Ok(prefs) => {
                desktop_common::ActivePreferences::sync_from_preferences(
                    &prefs,
                    desktop_common::sound::enabled(&store),
                    cx,
                );
                cx.global_mut::<Self>().preferences = prefs;
            }
            Err(err) => desktop_common::logging::log_error("app", format!("failed to refresh preferences: {err:#}")),
        }
        desktop_common::data_version::data_reloaded(cx);
    }

    pub(crate) fn shutdown(cx: &mut App) {
        if let Some(runtime) = cx.try_global::<Self>() {
            let sync = runtime.sync.clone();
            let reminders = runtime.reminders.clone();
            let focus = runtime.focus.clone();
            focus.update(cx, |timer, _| timer.shutdown());
            sync.update(cx, |sync, cx| sync.stop(cx));
            reminders.update(cx, |reminders, _| reminders.stop());
        }
        PluginHost::shutdown(cx);
    }
}

fn init_plugin_host(safe_mode: bool, db_path: PathBuf, locale: &str, cx: &mut App) {
    use theme::ActiveTheme as _;
    crate::user_themes::set_plugin_themes_provider(
        |cx| {
            let plugins = PluginHost::global(cx)?.plugins_arc();
            Some(Box::new(move || plugin_ui::collect_plugin_themes(&plugins)))
        },
        cx,
    );
    let appearance = if cx.theme().is_dark() { "dark" } else { "light" };
    match plugin_ui::PluginHostConfig::from_desktop_paths(Some(db_path), safe_mode, locale, appearance, true) {
        Ok(config) => {
            if let Err(err) = PluginHost::init(config, cx) {
                desktop_common::logging::log_error("plugin", format!("failed to initialize plugin host: {err:#}"));
            }
        }
        Err(err) => desktop_common::logging::log_error("plugin", format!("failed to configure plugin host: {err:#}")),
    }
}
