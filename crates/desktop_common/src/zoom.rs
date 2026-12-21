//! Local desktop magnification. No fields in the synced preferences, task payloads
//! or saved native window bounds depend on this setting.

use std::cell::Cell;
use std::rc::Rc;

use fern_core::Store;
use gpui::{App, Global};

use crate::actions::{ResetZoom, ZoomIn, ZoomOut};

const SETTING: &str = "desktop:ui_zoom";
pub const LEVELS: [u16; 5] = [90, 100, 110, 125, 150];

/// The platform and the application must read the same value, including for
/// events delivered to a window that was opened before the change.
#[derive(Clone)]
pub struct UiZoom(Rc<Cell<u16>>);

impl Global for UiZoom {}

impl UiZoom {
    pub fn load(store: &Store) -> Self {
        let percent = store.setting(SETTING).unwrap_or_else(|err| {
            crate::logging::log_error("zoom", format!("could not read interface scale: {err:#}"));
            None
        })
        .and_then(|raw| raw.parse().ok())
        .filter(|value| LEVELS.contains(value))
        .unwrap_or(100);
        Self(Rc::new(Cell::new(percent)))
    }

    pub fn factor(&self) -> f32 {
        f32::from(self.0.get()) / 100.
    }

    /// Convert between logical content coordinates and native screen points.
    pub fn factor_in(cx: &App) -> f32 {
        f32::from(Self::current(cx)) / 100.
    }

    pub fn current(cx: &App) -> u16 {
        cx.try_global::<Self>().map_or(100, |zoom| zoom.0.get())
    }

    pub fn install(self, store: Rc<Store>, cx: &mut App) {
        cx.set_global(self);
        let increase = store.clone();
        let decrease = store.clone();
        cx.on_action(move |_: &ZoomIn, cx| {
            if let Some(level) = LEVELS.into_iter().find(|&level| level > Self::current(cx)) {
                Self::choose(&increase, level, cx);
            }
        });
        cx.on_action(move |_: &ZoomOut, cx| {
            if let Some(level) = LEVELS.into_iter().rev().find(|&level| level < Self::current(cx)) {
                Self::choose(&decrease, level, cx);
            }
        });
        cx.on_action(move |_: &ResetZoom, cx| Self::choose(&store, 100, cx));
    }

    pub fn choose(store: &Store, percent: u16, cx: &mut App) {
        if !LEVELS.contains(&percent) || Self::current(cx) == percent {
            return;
        }
        if let Err(err) = store.set_setting(SETTING, &percent.to_string()) {
            crate::logging::log_error("zoom", format!("could not save interface scale: {err:#}"));
            return;
        }
        let zoom = cx.try_global::<Self>().cloned().unwrap_or_else(|| Self::load(store));
        zoom.0.set(percent);
        cx.set_global(zoom);
        // The window dispatching the shortcut or click is still borrowed.
        // Refresh after dispatch, including that window and any background ones.
        cx.defer(|cx| {
            for handle in cx.windows() {
                let _ = handle.update(cx, |_, window, cx| {
                    if !window.is_resizable() {
                        // Fixed-size tools such as the mini timer need to keep their
                        // original layout size. User-sized windows keep their outer bounds.
                        window.resize(window.viewport_size());
                    }
                    window.bounds_changed(cx);
                    window.invalidate_character_coordinates();
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn levels_are_local_bounded_and_compatible_with_profiles_without_zoom(cx: &mut gpui::TestAppContext) {
        let store = Store::open_in_memory().unwrap();
        let other = Store::open_in_memory().unwrap();
        assert_eq!(UiZoom::load(&store).factor(), 1.);
        let (_, cursor) = store.changes_since(0).unwrap();
        for raw in ["", "-1", "0", "99", "NaN", "99999"] {
            store.set_setting(SETTING, raw).unwrap();
            assert_eq!(UiZoom::load(&store).factor(), 1.);
        }
        let platform_zoom = UiZoom::load(&store);
        cx.update(|cx| {
            cx.set_global(platform_zoom.clone());
            for level in LEVELS {
                UiZoom::choose(&store, level, cx);
                assert_eq!(UiZoom::current(cx), level);
                assert_eq!(platform_zoom.factor(), f32::from(level) / 100.);
                assert_eq!(UiZoom::load(&store).factor(), platform_zoom.factor());
            }
            UiZoom::choose(&store, 0, cx);
            assert_eq!(UiZoom::current(cx), 150);
        });
        assert_eq!(UiZoom::load(&other).factor(), 1.);
        assert!(store.changes_since(cursor).unwrap().0.is_empty());
    }
}
