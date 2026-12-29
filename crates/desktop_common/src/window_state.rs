//! Device-local document geometry and the legacy single-window fallback.
//! Kept outside synced preferences because screen layouts vary across devices.

use fern_core::Store;
use gpui::{App, Bounds, DisplayId, Pixels, PlatformDisplay, Point, Size, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
pub mod x11;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod monitors;
#[cfg(target_os = "linux")]
pub use monitors::Monitors;

const SETTING_KEY: &str = "local_main_window";
pub const DEFAULT_WIDTH: f32 = 1280.;
pub const DEFAULT_HEIGHT: f32 = 760.;
pub const MIN_WIDTH: f32 = 900.;
pub const MIN_HEIGHT: f32 = 400.;
const MAX_DIMENSION: f32 = 4096.;
const MIN_VISIBLE_PATCH_W: f32 = 120.;
const MIN_VISIBLE_PATCH_H: f32 = 40.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    Windowed,
    Maximized,
    Fullscreen,
}

/// Native logical screen coordinates. The zoom adapter scales content and
/// input independently of these bounds, including on a change of DPI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentBounds {
    pub mode: WindowMode,
    pub bounds: Bounds<Pixels>,
    pub display: Option<String>,
    pub display_origin: Point<Pixels>,
}

struct Screen {
    id: DisplayId,
    identity: Option<String>,
    work_area: Bounds<Pixels>,
}

impl Screen {
    fn usable(&self) -> bool {
        self.work_area.size.width > px(0.) && self.work_area.size.height > px(0.)
    }
}

fn identity(display: &dyn PlatformDisplay) -> Option<String> {
    display.uuid().ok().filter(|uuid| !uuid.is_nil()).map(|uuid| uuid.to_string())
}

/// On X11 one GPUI display can span several physical monitors. On
/// Wayland its logical dimensions can differ from the integer scale.
pub fn work_area(window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    #[cfg(target_os = "linux")]
    if let Some(area) = monitors::for_window(window, cx) {
        return Some(area.work_area);
    }
    window.display(cx).map(|display| display.visible_bounds())
}

impl DocumentBounds {
    pub fn capture(window: &Window, cx: &App) -> Self {
        let display = window.display(cx);
        let native = window.window_bounds();
        // X11 reports fullscreen as windowed and macOS does the same for zoom.
        let mode = if window.is_fullscreen() || matches!(native, WindowBounds::Fullscreen(_)) {
            WindowMode::Fullscreen
        } else if window.is_maximized() || matches!(native, WindowBounds::Maximized(_)) {
            WindowMode::Maximized
        } else {
            WindowMode::Windowed
        };
        let mut bounds = native.get_bounds();
        if cx.compositor_name() == "Wayland" {
            // The compositor chooses the physical position. GPUI's origin
            // may simply be the last requested cascade plus its frame.
            bounds.origin = display.as_ref().map(|d| d.visible_bounds().origin).unwrap_or_default();
        }
        #[cfg(target_os = "linux")]
        if let Some(screen) = monitors::for_window(window, cx) {
            return Self {
                mode,
                bounds,
                display: screen.identity.clone(),
                display_origin: screen.work_area.origin,
            };
        }
        Self {
            mode,
            bounds,
            display: display.as_deref().and_then(identity),
            display_origin: display.map(|d| d.visible_bounds().origin).unwrap_or_default(),
        }
    }

    /// X11 and macOS zoom report the maximized rectangle itself. Keep the
    /// most recent normal rectangle so unmaximizing after a restart works.
    pub fn refresh(&mut self, window: &Window, cx: &App) {
        self.record(Self::capture(window, cx), cx.compositor_name(), window.is_visible());
    }

    fn record(&mut self, mut next: Self, compositor: &str, visible: bool) {
        // X11 masks the maximize flags while _NET_WM_STATE_HIDDEN is
        // set. Win32 also reports a minimized showCmd in this situation.
        // Wait for a visible normal frame before dropping the saved mode.
        if !visible && (compositor == "X11" || cfg!(windows))
            && self.mode == WindowMode::Maximized && next.mode == WindowMode::Windowed
        {
            return;
        }
        if next.mode != WindowMode::Windowed
            && (compositor == "X11" || (cfg!(target_os = "macos") && next.mode == WindowMode::Maximized))
        {
            next.bounds = self.bounds;
            next.bounds.origin += next.display_origin - self.display_origin;
        }
        *self = next;
    }

    pub fn valid(&self) -> bool {
        let b = self.bounds;
        [b.left(), b.top(), b.size.width, b.size.height, self.display_origin.x, self.display_origin.y]
            .into_iter().all(|p| f32::from(p).is_finite())
            && b.size.width > px(0.) && b.size.height > px(0.)
    }

    pub fn restore(&self, minimum: Size<Pixels>, index: usize, cx: &App) -> (WindowBounds, Option<DisplayId>) {
        #[cfg(target_os = "linux")]
        if let Some(screens) = monitors::areas(cx) {
            return self.fit(screens, minimum, index);
        }
        let primary = cx.primary_display().map(|d| d.id());
        let mut screens: Vec<_> = cx.displays().iter().map(|display| Screen {
            id: display.id(),
            identity: identity(display.as_ref()),
            work_area: display.visible_bounds(),
        }).filter(Screen::usable).collect();
        screens.sort_by_key(|screen| Some(screen.id) != primary);
        self.fit(&screens, minimum, index)
    }

    fn fit(&self, screens: &[Screen], minimum: Size<Pixels>, index: usize) -> (WindowBounds, Option<DisplayId>) {
        let Some(primary) = screens.first() else {
            return (WindowBounds::Windowed(Bounds::new(Point::default(), minimum)), None);
        };
        let matched = screens.iter().find(|screen| match &self.display {
            Some(id) => screen.identity.as_ref() == Some(id),
            None => screen.work_area.contains(&self.bounds.origin),
        });
        let screen = matched.unwrap_or(primary);
        let area = screen.work_area;
        let mut bounds = self.bounds;
        if matched.is_some() && self.display.is_some() {
            bounds.origin += area.origin - self.display_origin;
        }
        bounds.size.width = bounds.size.width.max(minimum.width).min(area.size.width);
        bounds.size.height = bounds.size.height.max(minimum.height).min(area.size.height);
        let room = area.size - bounds.size;
        if matched.is_none() || !is_visible_on_displays(bounds, &[area]) {
            // Keep recovered title bars separate when several monitors disappeared.
            let offset = px(28. * (index % 8) as f32);
            bounds.origin = area.origin + point(offset.min(room.width), offset.min(room.height));
        } else {
            bounds.origin.x = bounds.left().max(area.left()).min(area.left() + room.width);
            bounds.origin.y = bounds.top().max(area.top()).min(area.top() + room.height);
        }
        let state = match self.mode {
            WindowMode::Windowed => WindowBounds::Windowed(bounds),
            WindowMode::Maximized => WindowBounds::Maximized(bounds),
            WindowMode::Fullscreen => WindowBounds::Fullscreen(bounds),
        };
        (state, Some(screen.id))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MainWindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl MainWindowState {
    pub fn clamped_size(&self) -> gpui::Size<Pixels> {
        let w = if self.width.is_finite() {
            self.width.clamp(MIN_WIDTH, MAX_DIMENSION)
        } else {
            DEFAULT_WIDTH
        };
        let h = if self.height.is_finite() {
            self.height.clamp(MIN_HEIGHT, MAX_DIMENSION)
        } else {
            DEFAULT_HEIGHT
        };
        size(px(w), px(h))
    }

    pub fn candidate_bounds(&self) -> Option<Bounds<Pixels>> {
        if !self.x.is_finite() || !self.y.is_finite() {
            return None;
        }
        Some(Bounds::new(point(px(self.x), px(self.y)), self.clamped_size()))
    }
}

pub fn is_visible_on_displays(candidate: Bounds<Pixels>, displays: &[Bounds<Pixels>]) -> bool {
    displays.iter().any(|screen| {
        candidate.origin.x + px(MIN_VISIBLE_PATCH_W) > screen.origin.x
            && candidate.origin.x + px(MIN_VISIBLE_PATCH_W) <= screen.right()
            && candidate.origin.y >= screen.origin.y
            && candidate.origin.y + px(MIN_VISIBLE_PATCH_H) <= screen.bottom()
    })
}

pub fn load(store: &Store) -> Option<MainWindowState> {
    let raw = store.setting(SETTING_KEY).ok().flatten()?;
    serde_json::from_str(&raw).ok()
}

pub fn save(store: &Store, state: &MainWindowState) {
    if crate::is_dev_state() {
        return;
    }
    if let Ok(json) = serde_json::to_string(state) {
        let _ = store.set_setting(SETTING_KEY, &json);
    }
}

pub fn capture(window: &Window) -> MainWindowState {
    let wb = window.window_bounds();
    let bounds = wb.get_bounds();
    MainWindowState {
        x: bounds.origin.x.into(),
        y: bounds.origin.y.into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
        maximized: matches!(wb, WindowBounds::Maximized(_)),
    }
}

pub fn initial_window_bounds(store: &Store, cx: &App) -> WindowBounds {
    let default_bounds = || WindowBounds::Windowed(Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx));
    if crate::is_dev_state() {
        return default_bounds();
    }
    let Some(saved) = load(store) else {
        return default_bounds();
    };
    let Some(bounds) = saved.candidate_bounds() else {
        return default_bounds();
    };
    let display_bounds: Vec<Bounds<Pixels>> = cx.displays().into_iter().map(|d| d.bounds()).collect();
    if !is_visible_on_displays(bounds, &display_bounds) {
        return default_bounds();
    }
    if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: u64, left: f32) -> Screen {
        Screen {
            id: DisplayId::new(id),
            identity: Some(format!("display-{id}")),
            work_area: Bounds::new(point(px(left), px(32.)), size(px(1440.), px(860.))),
        }
    }

    #[test]
    fn document_modes_and_relative_position_follow_the_same_display() {
        let screens = [screen(1, 0.), screen(2, -1440.)];
        for mode in [WindowMode::Windowed, WindowMode::Maximized, WindowMode::Fullscreen] {
            let state = DocumentBounds {
                mode,
                bounds: Bounds::new(point(px(1570.), px(100.)), size(px(512.), px(680.))),
                display: Some("display-2".to_owned()),
                display_origin: point(px(1440.), px(20.)),
            };
            let json = serde_json::to_vec(&state).unwrap();
            let decoded = serde_json::from_slice::<DocumentBounds>(&json).unwrap();
            assert_eq!(decoded, state);
            let (restored, id) = decoded.fit(&screens, size(px(390.), px(400.)), 0);
            assert!(id == Some(screens[1].id));
            let expected = Bounds::new(point(px(-1310.), px(112.)), state.bounds.size);
            assert_eq!(restored, match mode {
                WindowMode::Windowed => WindowBounds::Windowed(expected),
                WindowMode::Maximized => WindowBounds::Maximized(expected),
                WindowMode::Fullscreen => WindowBounds::Fullscreen(expected),
            });
        }
    }

    #[test]
    fn minimizing_a_maximized_window_keeps_its_mode_and_normal_bounds() {
        let screen = screen(1, 0.);
        let normal = DocumentBounds {
            mode: WindowMode::Windowed,
            bounds: Bounds::new(point(px(48.), px(76.)), size(px(960.), px(540.))),
            display: screen.identity,
            display_origin: screen.work_area.origin,
        };
        let mut state = normal.clone();
        let mut reported = DocumentBounds {
            mode: WindowMode::Maximized,
            bounds: screen.work_area,
            ..normal.clone()
        };
        state.record(reported.clone(), "X11", true);
        reported.mode = WindowMode::Windowed;
        state.record(reported, "X11", false);
        assert_eq!(state.mode, WindowMode::Maximized);
        assert_eq!(state.bounds, normal.bounds);
        state.record(normal.clone(), "X11", true);
        assert_eq!(state, normal);
    }

    #[test]
    fn disconnected_and_offscreen_documents_are_reachable_on_a_smaller_monitor() {
        let screens = [screen(1, 0.)];
        let area = screens[0].work_area;
        let min = size(px(MIN_WIDTH), px(MIN_HEIGHT));
        let mut state = DocumentBounds {
            mode: WindowMode::Windowed,
            bounds: Bounds::new(point(px(2400.), px(-90.)), size(px(1100.), px(500.))),
            display: Some("disconnected".into()),
            display_origin: point(px(1920.), px(0.)),
        };
        let restored = state.fit(&screens, min, 1).0.get_bounds();
        assert_ne!(restored.origin, state.fit(&screens, min, 2).0.get_bounds().origin);
        assert!(is_visible_on_displays(restored, &[area]));
        state.display = None;
        state.bounds.size = size(px(40000.), px(15.));
        let restored = state.fit(&screens, min, 0).0.get_bounds();
        assert_eq!(restored.size, size(area.size.width, min.height));
        assert_eq!(restored.origin, area.origin);
        state.bounds.origin = point(px(1100.), px(700.));
        let restored = state.fit(&screens, min, 3).0.get_bounds();
        assert!(restored.right() <= area.right() && restored.bottom() <= area.bottom());
        state.bounds.origin.x = px(f32::NAN);
        assert!(!state.valid());
    }

    #[test]
    fn state_json_roundtrip() {
        let state = MainWindowState {
            x: 120.5,
            y: 48.0,
            width: 1400.0,
            height: 820.0,
            maximized: true,
        };
        let json = serde_json::to_string(&state).unwrap();
        let decoded: MainWindowState = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, state);

        // Missing `maximized` defaults to false.
        let legacy: MainWindowState =
            serde_json::from_str(r#"{"x":10,"y":20,"width":1000,"height":700}"#).unwrap();
        assert!(!legacy.maximized);
    }

    #[test]
    fn clamped_size_handles_nan_and_bounds() {
        let bad = MainWindowState {
            x: 0.,
            y: 0.,
            width: f32::NAN,
            height: 120.,
            maximized: false,
        };
        assert_eq!(bad.clamped_size(), size(px(DEFAULT_WIDTH), px(MIN_HEIGHT)));

        let huge = MainWindowState {
            x: 0.,
            y: 0.,
            width: 99999.,
            height: 8000.,
            maximized: false,
        };
        assert_eq!(huge.clamped_size(), size(px(MAX_DIMENSION), px(MAX_DIMENSION)));

        let bad_origin = MainWindowState {
            x: f32::INFINITY,
            y: 10.,
            width: 1100.,
            height: 700.,
            maximized: false,
        };
        assert!(bad_origin.candidate_bounds().is_none());
    }

    #[test]
    fn visibility_check_requires_onscreen_header() {
        let displays = vec![Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)))];
        let visible = Bounds::new(point(px(100.), px(100.)), size(px(1280.), px(760.)));
        assert!(is_visible_on_displays(visible, &displays));

        let offscreen = Bounds::new(point(px(2500.), px(100.)), size(px(1280.), px(760.)));
        assert!(!is_visible_on_displays(offscreen, &displays));

        let above_top = Bounds::new(point(px(100.), px(-20.)), size(px(1280.), px(760.)));
        assert!(!is_visible_on_displays(above_top, &displays));
    }
}
