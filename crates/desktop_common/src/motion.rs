//! Connect Fern's local preference to GPUI and the operating system. Never query
//! platform settings from paint callbacks or on each row.
use fern_core::Preferences;
use gpui::{App, Global};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Motion {
    disabled: bool,
    system_reduced: bool,
}

impl Global for Motion {}

impl Motion {
    fn commit(self, cx: &mut App) {
        if cx.try_global::<Self>() == Some(&self) {
            return;
        }
        cx.set_global(self);
        cx.set_reduce_motion(self.disabled || self.system_reduced);
        cx.refresh_windows();
    }
}

pub fn apply(prefs: &Preferences, cx: &mut App) {
    Motion {
        disabled: !prefs.animations,
        system_reduced: system_reduced(cx),
    }.commit(cx);
}

pub fn system_reduced(cx: &App) -> bool {
    cx.try_global::<Motion>().is_some_and(|s| s.system_reduced)
}

fn set_system_reduced(reduced: bool, cx: &mut App) {
    let current = cx.try_global::<Motion>().copied().unwrap_or_default();
    Motion { system_reduced: reduced, ..current }.commit(cx);
}

/// Refresh on launch and when the main window becomes active again.
#[cfg(not(target_os = "linux"))]
pub fn refresh(cx: &mut App) {
    set_system_reduced(platform_reduced(), cx);
}

#[cfg(windows)]
fn platform_reduced() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = windows::core::BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to this live stack slot.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION, 0,
            Some((&raw mut enabled).cast()), Default::default(),
        ).is_ok() && !enabled.as_bool()
    }
}

#[cfg(target_os = "macos")]
fn platform_reduced() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(target_arch = "wasm32")]
fn platform_reduced() -> bool {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = "export function fernReducedMotion() { return globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false; }")]
    extern "C" {
        #[wasm_bindgen(js_name = fernReducedMotion)]
        fn reduced_motion() -> bool;
    }
    reduced_motion()
}

#[cfg(target_os = "linux")]
pub fn refresh(cx: &mut App) {
    use gpui::AppContext as _;

    // Desktop settings tools can block waiting on D-Bus. Coalesce activation changes.
    struct Pending;
    impl Global for Pending {}
    if cx.has_global::<Pending>() { return; }
    cx.set_global(Pending);
    let read = cx.background_spawn(async {
        use std::process::Command;
        let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|s| s.contains("KDE"));
        if kde {
            for tool in ["kreadconfig6", "kreadconfig5"] {
                if let Ok(result) = Command::new(tool).args([
                    "--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor",
                ]).output() && result.status.success() {
                    return String::from_utf8_lossy(&result.stdout).trim().parse::<f32>() == Ok(0.);
                }
            }
        }
        Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"false")
    });
    cx.spawn(async move |cx| {
        let reduced = read.await;
        cx.update(|cx| {
            cx.remove_global::<Pending>();
            set_system_reduced(reduced, cx);
        });
    }).detach();
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_arch = "wasm32")))]
fn platform_reduced() -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn system_reduction_and_animation_switch_are_independent(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut prefs = Preferences::default();
            apply(&prefs, cx);
            assert!(!cx.reduce_motion());
            set_system_reduced(true, cx);
            assert!(cx.reduce_motion());
            prefs.animations = false;
            apply(&prefs, cx);
            set_system_reduced(false, cx);
            assert!(cx.reduce_motion());
            set_system_reduced(true, cx);
            prefs.animations = true;
            apply(&prefs, cx);
            assert!(cx.reduce_motion());
            set_system_reduced(false, cx);
            assert!(!cx.reduce_motion());
        });
    }
}
