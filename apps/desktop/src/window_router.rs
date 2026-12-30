//! Resolve workspace destinations when an action is handled. No long-lived
//! callback depends on the window that happened to open at launch.

use desktop_common::window_chrome::{CsdWindowOptions, csd_window_options};
use desktop_common::window_requests::{FocusedTarget, WindowRequests};
use desktop_common::window_state::{self, MIN_HEIGHT, MIN_WIDTH};
use fern_core::{View, link::DeepLink};
use gpui::{
    App, AppContext as _, Bounds, Context, Global, Menu, MenuItem, Pixels, Window, WindowBounds, WindowOptions, point,
    px, size,
};

use crate::actions::{CloseWindow, NewWindow, OpenInNewWindow, OpenSettings, Quit};
use crate::app_view::AppView;
use crate::runtime::AppRuntime;
use crate::shutdown::ExitCoordinator;
use crate::window_registry::{WindowRegistry, Workspace};
use crate::{i18n, title_bar, touch, tray};

pub(crate) struct WindowRouter {
    _closed: gpui::Subscription,
}

enum DocumentRequest {
    Launch { first_start: bool, link: Option<DeepLink> },
    Workspace(Option<View>),
    Focused(FocusedTarget),
}

impl Global for WindowRouter {}

impl WindowRouter {
    pub(crate) fn init(cx: &mut App) {
        let closed = cx.on_window_closed(|cx, id| {
            if WindowRegistry::closed(id, cx) && !Self::keep_running(cx) {
                cx.defer(|cx| {
                    if WindowRegistry::documents(cx).is_empty() && !Self::keep_running(cx) {
                        ExitCoordinator::quit(cx);
                    }
                });
            }
        });
        cx.set_global(Self { _closed: closed });
        cx.set_global(WindowRequests {
            open: |target, cx| { Self::open_focused(target, cx); },
            target: WindowRegistry::target,
            destinations: WindowRegistry::destinations,
        });
        cx.on_action(|_: &NewWindow, cx| Self::request(None, cx));
        cx.on_action(|_: &Quit, cx| {
            cx.defer(|cx| {
                ExitCoordinator::quit(cx);
            })
        });
        cx.on_action(|_: &CloseWindow, cx| {
            let target = cx.active_window().or_else(|| WindowRegistry::front_document(cx).map(Into::into));
            if let Some(target) = target {
                cx.defer(move |cx| Self::close(target, cx));
            }
        });
        cx.on_action(|_: &OpenSettings, cx| {
            cx.defer(|cx| Self::with_workspace(cx, |view, window, cx| view.open_settings(None, window, cx)));
        });
        Self::menus(cx);
        cx.observe_global::<i18n::CurrentLocale>(Self::menus).detach();
    }

    fn menus(cx: &mut App) {
        let strings = i18n::t(cx);
        cx.set_menus([
            Menu::new("Fern").items([
                MenuItem::action(strings.settings, OpenSettings),
                MenuItem::separator(),
                MenuItem::action(strings.tray_quit, Quit),
            ]),
            Menu::new(strings.window_menu).items([
                MenuItem::action(strings.new_window, NewWindow),
                MenuItem::action(strings.open_in_new_window, OpenInNewWindow),
                MenuItem::action(strings.close_window, CloseWindow),
            ]),
        ]);
    }

    fn keep_running(cx: &App) -> bool {
        cfg!(target_os = "macos") || cx.try_global::<tray::TrayPrefs>().is_some_and(|prefs| prefs.minimize_to_tray)
    }

    fn close(target: gpui::AnyWindowHandle, cx: &mut App) {
        if let Some(workspace) = target.downcast::<AppView>() {
            let _ = workspace.update(cx, |view, window, cx| {
                if view.prepare_close(window, cx) {
                    window.remove_window();
                }
            });
        } else if let Some(settings) = target.downcast::<crate::settings_window::SettingsWindow>() {
            let _ = settings.update(cx, |settings, window, cx| settings.close(window, cx));
        } else if let Some(sticky) = target.downcast::<crate::sticky_note::StickyNote>() {
            let _ = sticky.update(cx, |note, window, cx| note.close_and_forget(window, cx));
        } else {
            let _ = target.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// Defer until the originating window is available for the bounds lookup.
    pub(crate) fn request(route: Option<View>, cx: &mut App) {
        cx.defer(move |cx| {
            Self::open(route, cx);
        });
    }

    pub(crate) fn request_tab_move(source: Workspace, request: todo_ui::MoveTab, cx: &mut App) {
        cx.defer(move |cx| Self::move_tab_with(source, request, |cx| Self::open(None, cx), cx));
    }

    pub(crate) fn move_tab_with(
        source: Workspace,
        request: todo_ui::MoveTab,
        create: impl FnOnce(&mut App) -> Option<Workspace>,
        cx: &mut App,
    ) {
        let transfer = source.update(cx, |view, _, cx| view.prepare_tab_move(&request, cx)).ok().flatten();
        let moved = transfer.is_some_and(|transfer| {
            let destination = match request.destination {
                None => create(cx),
                Some(id) => WindowRegistry::workspaces(cx).into_iter().find(|w| w.window_id() == id && *w != source),
            };
            let Some(destination) = destination else { return false };
            let new_window = request.destination.is_none();
            destination.update(cx, |view, window, cx| {
                if !view.accept_tab(source, transfer, new_window, window, cx) {
                    if new_window {
                        window.remove_window();
                    }
                    return false;
                }
                if !new_window {
                    tray::restore_window(window);
                }
                window.activate_window();
                true
            }).unwrap_or(false)
        });
        if !moved {
            let _ = source.update(cx, |view, _, cx| view.tab_move_failed(cx));
        }
    }

    pub(crate) fn launch(first_start: bool, link: Option<DeepLink>, cx: &mut App) -> anyhow::Result<Workspace> {
        Self::create(DocumentRequest::Launch { first_start, link }, cx)
    }

    fn try_create(request: DocumentRequest, cx: &mut App) -> Option<Workspace> {
        Self::create(request, cx).inspect_err(|err| {
            desktop_common::logging::log_error("window", format!("failed to open window: {err:#}"));
        }).ok()
    }

    pub(crate) fn open(route: Option<View>, cx: &mut App) -> Option<Workspace> {
        Self::try_create(DocumentRequest::Workspace(route), cx)
    }

    pub(crate) fn open_focused(target: FocusedTarget, cx: &mut App) -> Option<Workspace> {
        let existing = WindowRegistry::entity(target, cx);
        let handle = existing.or_else(|| Self::try_create(DocumentRequest::Focused(target), cx))?;
        if let Err(err) = handle.update(cx, |_, window, _| {
            if existing.is_some() {
                tray::restore_window(window);
            }
            window.activate_window();
        }) {
            desktop_common::logging::log_error("window", format!("could not activate editor: {err:#}"));
            return None;
        }
        Some(handle)
    }

    /// A focused window owns its pin, including when the configurable
    /// system shortcut is used. Unsupported backends leave it off.
    pub(crate) fn toggle_focused_pin(cx: &mut App) -> bool {
        let Some(active) = cx.active_window().and_then(|window| window.downcast::<AppView>()) else {
            return false;
        };
        if WindowRegistry::target(active.window_id(), cx).is_none() {
            return false;
        }
        let _ = active.update(cx, |view, window, cx| view.toggle_topmost(window, cx));
        true
    }

    fn create(request: DocumentRequest, cx: &mut App) -> anyhow::Result<Workspace> {
        let store = cx.global::<AppRuntime>().store.clone();
        let target = match request {
            DocumentRequest::Focused(target) => Some(target),
            _ => None,
        };
        let dimensions = target.map(|target| {
            let (width, height, min_width) = match target {
                FocusedTarget::Task(_) => (540., 680., 390.),
                FocusedTarget::Project(_) | FocusedTarget::Today => (820., 680., 420.),
                FocusedTarget::Calendar => (1000., 720., 760.),
                FocusedTarget::Focus => (840., 680., 600.),
            };
            let pad = desktop_common::layout::with_linux_csd_pad;
            (pad(size(px(width), px(height))), pad(size(px(min_width), px(MIN_HEIGHT))))
        });
        let origin = cx.active_window().and_then(|w| w.downcast::<AppView>()).or_else(|| WindowRegistry::mru(cx));
        let parent = origin.and_then(|handle| {
            handle
                .update(cx, |_, window, cx| {
                    let display = window.display(cx);
                    let mut bounds = window.window_bounds().get_bounds();
                    if let Some((preferred, _)) = dimensions {
                        bounds.size = preferred;
                    } else {
                        bounds.size.width = bounds.size.width.max(px(MIN_WIDTH));
                        bounds.size.height = bounds.size.height.max(px(MIN_HEIGHT));
                    }
                    let bounds = cascade(bounds, display.as_ref().map(|d| d.visible_bounds()));
                    (WindowBounds::Windowed(bounds), display.map(|d| d.id()))
                })
                .ok()
        });
        let display_id = parent.and_then(|(_, display)| display);
        let options = if let Some((preferred, minimum)) = dimensions {
            let mut opts = CsdWindowOptions::new(preferred, cx);
            opts.title = Some("Fern".into());
            opts.display_id = display_id;
            opts.min_size = Some(minimum);
            opts.bounds_override = parent.map(|(bounds, _)| bounds.get_bounds());
            opts.traffic_light_position = Some(desktop_common::layout::MACOS_MAIN_TRAFFIC_LIGHTS);
            csd_window_options(opts)
        } else {
            let bounds = parent.map(|(b, _)| b).unwrap_or_else(|| window_state::initial_window_bounds(&store, cx));
            let (titlebar, decorations) = title_bar::window_options();
            WindowOptions {
                window_bounds: Some(bounds),
                display_id,
                titlebar: Some(titlebar),
                window_decorations: Some(decorations),
                app_owns_titlebar_drag: true,
                app_id: Some(desktop_common::app_id()),
                window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
                ..Default::default()
            }
        };
        let handle = cx.open_window(options, |window, cx| {
            touch::init(window, cx);
            #[cfg(target_os = "linux")]
            if let Some((bounds, _)) = parent {
                // X11 window managers can replace the initial bounds when mapping.
                // Reapply the cascade once, leaving Wayland placement to the compositor.
                let origin = bounds.get_bounds().origin;
                window.on_next_frame(move |window, cx| {
                    use desktop_common::sticky_windows::{x11_move_window, x11_window_id};
                    if !window.is_maximized()
                        && !window.is_fullscreen()
                        && let Some(id) = x11_window_id(window)
                    {
                        let scale = window.scale_factor() / desktop_common::zoom::UiZoom::factor_in(cx);
                        let x = (f32::from(origin.x) * scale).round() as i32;
                        let y = (f32::from(origin.y) * scale).round() as i32;
                        cx.background_spawn(async move { x11_move_window(id, x, y) }).detach();
                    }
                });
            }
            if matches!(request, DocumentRequest::Launch { .. }) {
                tray::init(window, &store, cx);
            }
            cx.new(|cx| {
                let first_start = matches!(request, DocumentRequest::Launch { first_start: true, .. });
                let mut view = AppView::document(first_start, target, window, cx);
                match request {
                    DocumentRequest::Workspace(Some(route)) => view.show_view(route, window, cx),
                    DocumentRequest::Launch { link: Some(link), .. } => view.open_deep_link(link, window, cx),
                    _ => {}
                }
                view
            })
        })?;
        Ok(handle)
    }

    pub(crate) fn ensure(cx: &mut App) -> Option<Workspace> {
        WindowRegistry::mru(cx).or_else(|| Self::open(None, cx))
    }

    pub(crate) fn with_workspace(cx: &mut App, action: impl FnOnce(&mut AppView, &mut Window, &mut Context<AppView>)) {
        if let Some(handle) = Self::ensure(cx)
            && let Err(err) = handle.update(cx, action)
        {
            desktop_common::logging::log_error("window", format!("could not route workspace action: {err:#}"));
        }
    }

    pub(crate) fn activate(cx: &mut App) {
        if !cx.has_global::<AppRuntime>() || cx.has_global::<crate::shutdown::AppShutdown>() {
            return;
        }
        Self::with_workspace(cx, |_, window, _| {
            tray::restore_window(window);
            window.activate_window();
        });
    }

    pub(crate) fn toggle(cx: &mut App) {
        if WindowRegistry::mru(cx).is_none() {
            Self::activate(cx);
            return;
        }
        Self::with_workspace(cx, |_, window, cx| {
            if window.is_window_active() {
                if !tray::hide_to_tray_if_enabled(window, cx) {
                    window.minimize_window();
                }
            } else {
                tray::restore_window(window);
                window.activate_window();
            }
        });
    }

    pub(crate) fn open_links(links: impl IntoIterator<Item = DeepLink>, cx: &mut App) {
        Self::with_workspace(cx, |view, window, cx| {
            tray::restore_window(window);
            window.activate_window();
            for link in links {
                view.open_deep_link(link, window, cx);
            }
        });
    }
}

fn cascade(parent: Bounds<Pixels>, screen: Option<Bounds<Pixels>>) -> Bounds<Pixels> {
    let offset = px(28.);
    let mut bounds = parent;
    bounds.origin += point(offset, offset);
    if let Some(screen) = screen {
        // Leave room for a visible offset even when the parent is maximized.
        bounds.size.width = bounds.size.width.min((screen.size.width - offset).max(px(MIN_WIDTH)));
        bounds.size.height = bounds.size.height.min((screen.size.height - offset).max(px(MIN_HEIGHT)));
        if bounds.right() > screen.right() || bounds.left() < screen.left() {
            bounds.origin.x = screen.left();
        }
        if bounds.bottom() > screen.bottom() || bounds.top() < screen.top() {
            bounds.origin.y = screen.top();
        }
        if bounds.origin == parent.origin {
            bounds.origin += point(offset, offset);
        }
    }
    bounds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_offsets_normal_bounds_and_wraps_on_the_source_display() {
        let parent = Bounds::new(point(px(-1380.), px(50.)), size(px(960.), px(610.)));
        let display = Bounds::new(point(px(-1440.), px(20.)), size(px(1440.), px(900.)));
        let expected = Bounds::new(point(px(-1352.), px(78.)), parent.size);
        assert_eq!(cascade(parent, None), expected);
        assert_eq!(cascade(parent, Some(display)), expected);
        let edge = Bounds::new(point(px(-960.), px(310.)), parent.size);
        assert_eq!(cascade(edge, Some(display)), Bounds::new(display.origin, parent.size));
        let maximized = cascade(display, Some(display));
        assert_ne!(maximized.origin, display.origin);
        assert_eq!(maximized.right(), display.right());
        assert_eq!(maximized.bottom(), display.bottom());
    }
}
