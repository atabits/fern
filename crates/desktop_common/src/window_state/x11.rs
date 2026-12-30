//! GPUI exposes each X screen as one display with a nil UUID. RandR names
//! identify individual outputs on that screen across display rearrangements.
use super::*;
use gpui::AppContext as _;
use x11rb::connection::Connection as _;
use x11rb::protocol::{
    randr,
    xproto::{AtomEnum, ConnectionExt as _},
};

pub struct Monitors {
    root_width: u16,
    monitors: Vec<(String, randr::MonitorInfo)>,
    desktop_area: Option<[u32; 4]>,
}

impl Monitors {
    /// Called before entering the event loop, or on the background executor.
    pub fn query() -> Option<Self> {
        use randr::ConnectionExt as _;
        std::env::var_os("DISPLAY")?;
        let (conn, index) = x11rb::connect(None).ok()?;
        let screen = conn.setup().roots.get(index)?;
        let property = |name: &[u8], offset, length| {
            let atom = conn.intern_atom(true, name).ok()?.reply().ok()?.atom;
            let reply =
                conn.get_property(false, screen.root, atom, AtomEnum::CARDINAL, offset, length).ok()?.reply().ok()?;
            Some(reply.value32()?.collect::<Vec<_>>())
        };
        let desktop = property(b"_NET_CURRENT_DESKTOP", 0, 1).and_then(|d| d.first().copied()).unwrap_or(0);
        let desktop_area =
            property(b"_NET_WORKAREA", desktop.saturating_mul(4), 4).and_then(|area| area.try_into().ok());
        let mut monitors: Vec<_> = conn
            .randr_get_monitors(screen.root, true)
            .ok()?
            .reply()
            .ok()?
            .monitors
            .into_iter()
            .filter(|m| m.width > 0 && m.height > 0)
            .filter_map(|monitor| {
                let name = conn.get_atom_name(monitor.name).ok()?.reply().ok()?.name;
                Some((format!("x11:{}", String::from_utf8(name).ok()?), monitor))
            })
            .collect();
        monitors.sort_by_key(|(_, m)| !m.primary);
        Some(Self { root_width: screen.width_in_pixels, monitors, desktop_area })
    }

    pub(super) fn areas(self, cx: &App) -> Vec<Screen> {
        let Some(display) = cx.primary_display() else { return Vec::new() };
        if self.root_width == 0 {
            return Vec::new();
        }
        let logical = f32::from(display.bounds().size.width) / f32::from(self.root_width);
        let desktop = self.desktop_area.map(|[x, y, w, h]| {
            Bounds::new(
                point(px(x as i32 as f32 * logical), px(y as i32 as f32 * logical)),
                size(px(w as f32 * logical), px(h as f32 * logical)),
            )
        });
        self.monitors
            .into_iter()
            .map(|(name, monitor)| {
                let bounds = Bounds::new(
                    point(px(f32::from(monitor.x) * logical), px(f32::from(monitor.y) * logical)),
                    size(px(f32::from(monitor.width) * logical), px(f32::from(monitor.height) * logical)),
                );
                let work_area = desktop
                    .map(|area| bounds.intersect(&area))
                    .filter(|area| area.size.width > px(0.) && area.size.height > px(0.))
                    .unwrap_or(bounds);
                Screen { id: display.id(), identity: Some(name), work_area }
            })
            .collect()
    }
}

/// X11 window managers may replace the requested origin on map. GPUI
/// also sends maximize/fullscreen toggles before the new X window is ready.
pub fn place_after_mapping(window: &mut Window, bounds: WindowBounds) {
    use crate::sticky_windows::{x11_place_window, x11_window_id};
    let mode = match bounds {
        WindowBounds::Windowed(_) => WindowMode::Windowed,
        WindowBounds::Maximized(_) => WindowMode::Maximized,
        WindowBounds::Fullscreen(_) => WindowMode::Fullscreen,
    };
    let origin = bounds.get_bounds().origin;
    window.on_next_frame(move |window, cx| {
        if !window.is_maximized()
            && !window.is_fullscreen()
            && let Some(id) = x11_window_id(window)
        {
            let scale = window.scale_factor() / crate::zoom::UiZoom::factor_in(cx);
            let x = (f32::from(origin.x) * scale).round() as i32;
            let y = (f32::from(origin.y) * scale).round() as i32;
            cx.background_spawn(async move { x11_place_window(id, x, y, mode) }).detach();
        }
    });
}
