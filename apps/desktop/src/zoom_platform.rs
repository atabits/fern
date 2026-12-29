//! GPUI renders at the monitor's scale, including fixed-pixel controls. Apply
//! one extra factor at the same boundary and undo it for window-local input.
//! Global desktop coordinates and persisted native window bounds stay unscaled.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use desktop_common::zoom::UiZoom;
use futures::channel::oneshot;
use gpui::{
    A11yCallbacks, Action, ActivationPolicy, ActivityGuard, AnyWindowHandle, AppLifecyclePhase,
    BackgroundExecutor, Bounds, Capslock, ClipboardItem, ClipboardReadError, CursorStyle, Decorations,
    DispatchEventResult, ExternalDragPayload, FileDropEvent, ForegroundExecutor, GpuSpecs,
    GraphicalEnvironment, Keymap, Menu, MenuItem, Modifiers, OwnedMenu, PathPromptOptions, Pixels,
    Platform, PlatformAtlas, PlatformDisplay, PlatformGestures, PlatformInput, PlatformInputHandler,
    PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTextSystem, PlatformWindow, Point,
    PromptButton, PromptLevel, RequestFrameOptions, ResizeEdge, Result, Scene, ScreenCaptureSource,
    ScrollDelta, Size, SystemNotification, SystemNotificationResponse, SystemWindowTab, Task,
    TextInputConfiguration, TextInputStateChange, ThermalState, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowButtonLayout, WindowControlArea, WindowControls,
    WindowDecorations, WindowInsets, WindowKind, WindowParams, WindowVisibility, WindowingRequest,
    accesskit,
};
#[cfg(target_os = "linux")]
use gpui::layer_shell;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle};
use smallvec::SmallVec;

pub(super) fn wrap(inner: Rc<dyn Platform>, zoom: UiZoom) -> Rc<dyn Platform> {
    Rc::new(ZoomPlatform { inner, zoom })
}

/// Detect a change from server to client decorations before drawing the
/// new frame overwrites the old inset. This can happen after mapping.
#[cfg(target_os = "linux")]
pub(crate) fn before_wayland_frame(window: &gpui::Window, cx: &gpui::App) {
    if cx.compositor_name() == "Wayland"
        && window.client_inset() == Some(gpui::px(0.))
        && matches!(window.window_decorations(), Decorations::Client { .. })
        && let normal @ WindowBounds::Windowed(_) = window.window_bounds()
    {
        publish_wayland_frame(window, normal);
    }
}

/// XDG negotiates decorations on map. Commit the normal geometry with
/// those insets before requesting fullscreen, so the compositor has the
/// correct size to restore when the user leaves fullscreen.
#[cfg(target_os = "linux")]
pub(crate) fn restore_wayland_fullscreen(window: &gpui::Window) {
    fn enter(window: &mut gpui::Window, cx: &mut gpui::App) {
        // GPUI runs frame callbacks before presentation. Queue the mode
        // change after the commit so a normal buffer cannot follow it.
        window.spawn(cx, async move |cx| {
            let _ = cx.update(|window, _| {
                if !window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            });
        }).detach();
    }

    window.on_next_frame(|window, _| {
        // The first mapped frame can change from server to client
        // decorations. The following frame publishes the inset.
        window.on_next_frame(|window, _| window.on_next_frame(enter));
    });
}

/// XDG geometry excludes shadows. When the client frame first appears,
/// publish the inset even if the outer size is unchanged. On fullscreen
/// exit only correct a repeated shadow. Respect tiling and other resizes.
#[cfg(target_os = "linux")]
fn wayland_frame_size(
    previous: WindowBounds,
    current: WindowBounds,
    decorations: Decorations,
    zoom: f32,
) -> Option<Size<Pixels>> {
    let normal = match previous {
        WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => bounds.size,
        WindowBounds::Maximized(_) => return None,
    };
    let WindowBounds::Windowed(reported) = current else { return None };
    let Decorations::Client { tiling } = decorations else { return None };
    let extra = desktop_common::layout::TITLE_BAR_SHADOW * (2. * zoom);
    let added = matches!(previous, WindowBounds::Windowed(_)) && reported.size == normal;
    (!tiling.is_tiled() && (added || reported.size == normal.map(|v| v + extra))).then_some(normal)
}

#[cfg(target_os = "linux")]
fn publish_wayland_frame(window: &gpui::Window, previous: WindowBounds) {
    // GPUI finishes publishing the pending configure after a bounds
    // callback. Let that batch finish before setting the XDG geometry.
    window.on_next_frame(move |window, cx| {
        let zoom = UiZoom::factor_in(cx);
        let current = window.window_bounds();
        if let Some(size) = wayland_frame_size(previous, current, window.window_decorations(), zoom) {
            window.resize(size.map(|v| v / zoom));
        }
    });
}

/// XDG geometry excludes the client frame. Publish the inset before the
/// first configure and when UI zoom changes, keeping native bounds fixed.
#[cfg(target_os = "linux")]
pub(crate) fn configure_wayland_frame<T: 'static>(window: &mut gpui::Window, cx: &mut gpui::Context<T>) {
    use desktop_common::layout::TITLE_BAR_SHADOW;
    if cx.compositor_name() != "Wayland" {
        return;
    }
    if matches!(window.window_decorations(), Decorations::Client { .. }) {
        window.set_client_inset(TITLE_BAR_SHADOW);
    }
    let mut previous = window.window_bounds();
    cx.observe_window_bounds(window, move |_, window, _| {
        let bounds = window.window_bounds();
        let last = std::mem::replace(&mut previous, bounds);
        if matches!((last, bounds), (WindowBounds::Fullscreen(_), WindowBounds::Windowed(_))) {
            publish_wayland_frame(window, last);
        }
    }).detach();
    cx.observe_global_in::<UiZoom>(window, |_, window, cx| {
        if matches!(window.window_decorations(), Decorations::Client { .. }) {
            window.set_client_inset(TITLE_BAR_SHADOW);
            if let WindowBounds::Windowed(bounds) = window.window_bounds() {
                // The viewport may still be cached at the previous zoom.
                let factor = UiZoom::factor_in(cx);
                window.resize(bounds.size.map(|v| v / factor));
            }
        }
    }).detach();
}

struct ZoomPlatform {
    inner: Rc<dyn Platform>,
    zoom: UiZoom,
}

struct ZoomWindow {
    inner: Box<dyn PlatformWindow>,
    zoom: UiZoom,
}

impl HasWindowHandle for ZoomWindow {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        self.inner.window_handle()
    }
}

impl HasDisplayHandle for ZoomWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.inner.display_handle()
    }
}

fn view_input(mut input: PlatformInput, factor: f32) -> PlatformInput {
    if factor == 1. {
        return input;
    }
    let inverse = factor.recip();
    match &mut input {
        PlatformInput::MouseDown(e) => e.position *= inverse,
        PlatformInput::MouseUp(e) => e.position *= inverse,
        PlatformInput::MouseMove(e) => e.position *= inverse,
        PlatformInput::MouseExited(e) => e.position *= inverse,
        PlatformInput::MousePressure(e) => e.position *= inverse,
        PlatformInput::Touch(e) => e.position *= inverse,
        PlatformInput::Pinch(e) => e.position *= inverse,
        PlatformInput::LongPress(e) => {
            e.start_position *= inverse;
            e.position *= inverse;
        }
        PlatformInput::TouchDrag(e) => {
            e.start_position *= inverse;
            e.position *= inverse;
        }
        PlatformInput::ScrollWheel(e) => {
            e.position *= inverse;
            // Line counts and gesture magnitudes are dimensionless.
            if let ScrollDelta::Pixels(delta) = &mut e.delta {
                *delta *= inverse;
            }
        }
        PlatformInput::FileDrop(
            FileDropEvent::Entered { position, .. }
            | FileDropEvent::Pending { position }
            | FileDropEvent::Submit { position },
        ) => *position *= inverse,
        PlatformInput::FileDrop(FileDropEvent::Exited | FileDropEvent::Ended)
        | PlatformInput::KeyDown(_)
        | PlatformInput::KeyUp(_)
        | PlatformInput::ModifiersChanged(_) => {}
    }
    input
}

fn view_insets(insets: WindowInsets, factor: f32) -> WindowInsets {
    let inverse = factor.recip();
    WindowInsets {
        safe_area: insets.safe_area.map(|v| *v * inverse),
        ime: insets.ime.map(|v| *v * inverse),
    }
}

fn scale_centered(mut bounds: Bounds<Pixels>, factor: f32) -> Bounds<Pixels> {
    let old_size = bounds.size;
    bounds.size *= factor;
    bounds.origin.x += (old_size.width - bounds.size.width) * 0.5;
    bounds.origin.y += (old_size.height - bounds.size.height) * 0.5;
    bounds
}

// Preserve the full platform contract, including optional backend overrides.
// Only coordinate-bearing calls are implemented by hand below.
macro_rules! forward {
    ($(
        $(#[$attr:meta])*
        fn $method:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $out:ty)?;
    )*) => {
        $(
            $(#[$attr])*
            fn $method(&self $(, $arg: $ty)*) $(-> $out)? {
                self.inner.$method($($arg),*)
            }
        )*
    };
}

impl Platform for ZoomPlatform {
    fn open_window(&self, handle: AnyWindowHandle, mut options: WindowParams) -> Result<Box<dyn PlatformWindow>> {
        let factor = self.zoom.factor();
        // The mini timer and review dialog have a fixed logical canvas. Native
        // popups are positioned by their owner in screen coordinates instead.
        if !options.is_resizable && options.kind == WindowKind::Normal {
            options.bounds = scale_centered(options.bounds, factor);
        }
        if let Some(position) = options.titlebar.as_mut().and_then(|bar| bar.traffic_light_position.as_mut()) {
            *position *= factor;
        }
        let inner = self.inner.open_window(handle, options)?;
        Ok(Box::new(ZoomWindow { inner, zoom: self.zoom.clone() }))
    }

    forward! {
        fn background_executor(&self) -> BackgroundExecutor;
        fn foreground_executor(&self) -> ForegroundExecutor;
        fn text_system(&self) -> Arc<dyn PlatformTextSystem>;
        fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>);
        fn quit(&self);
        fn set_initial_windowing(&self, request: WindowingRequest);
        fn request_windowing(&self, request: WindowingRequest) -> Task<anyhow::Result<()>>;
        fn restart(&self, binary_path: Option<PathBuf>, arguments: Vec<OsString>);
        fn activate(&self, ignoring_other_apps: bool);
        fn set_activation_policy(&self, policy: ActivationPolicy);
        fn hide(&self);
        fn hide_other_apps(&self);
        fn unhide_other_apps(&self);
        fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
        fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn on_displays_changed(&self, callback: Box<dyn FnMut()>);
        fn active_window(&self) -> Option<AnyWindowHandle>;
        fn window_stack(&self) -> Option<Vec<AnyWindowHandle>>;
        fn is_screen_capture_supported(&self) -> bool;
        fn screen_capture_sources(&self) -> oneshot::Receiver<anyhow::Result<Vec<Rc<dyn ScreenCaptureSource>>>>;
        fn window_appearance(&self) -> WindowAppearance;
        fn set_window_appearance(&self, appearance: Option<WindowAppearance>);
        fn button_layout(&self) -> Option<WindowButtonLayout>;
        fn open_url(&self, url: &str);
        fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);
        fn register_url_scheme(&self, url: &str) -> Task<Result<()>>;
        fn prompt_for_paths(&self, options: PathPromptOptions) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
        fn prompt_for_new_path(&self, directory: &Path, suggested_name: Option<&str>) -> oneshot::Receiver<Result<Option<PathBuf>>>;
        fn can_select_mixed_files_and_dirs(&self) -> bool;
        fn reveal_path(&self, path: &Path);
        fn open_with_system(&self, path: &Path);
        fn on_quit(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_reopen(&self, callback: Box<dyn FnMut()>);
        fn on_system_sleep(&self, callback: Box<dyn FnMut()>);
        fn on_system_wake(&self, callback: Box<dyn FnMut()>);
        fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>);
        fn on_memory_warning(&self, callback: Box<dyn FnMut()>);
        fn gestures(&self) -> Option<Rc<dyn PlatformGestures>>;
        fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
        fn get_menus(&self) -> Option<Vec<OwnedMenu>>;
        fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
        fn perform_dock_menu_action(&self, action: usize);
        fn add_recent_document(&self, path: &Path);
        fn update_jump_list(&self, menus: Vec<MenuItem>, entries: Vec<SmallVec<[PathBuf; 2]>>) -> Task<Vec<SmallVec<[PathBuf; 2]>>>;
        fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
        fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>);
        fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);
        fn thermal_state(&self) -> ThermalState;
        fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>);
        fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>>;
        fn set_app_identity(&self, identifier: &str, name: &str);
        fn show_system_notification(&self, notification: SystemNotification);
        fn dismiss_system_notification(&self, tag: &str);
        fn on_system_notification_response(&self, callback: Box<dyn FnMut(SystemNotificationResponse)>);
        fn compositor_name(&self) -> &'static str;
        fn graphical_environment(&self) -> Option<GraphicalEnvironment>;
        fn app_path(&self) -> Result<PathBuf>;
        fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf>;
        fn set_cursor_style(&self, style: CursorStyle);
        fn hide_cursor_until_mouse_moves(&self);
        fn is_cursor_visible(&self) -> bool;
        fn should_auto_hide_scrollbars(&self) -> bool;
        fn read_from_clipboard(&self) -> Option<ClipboardItem>;
        fn write_to_clipboard(&self, item: ClipboardItem);
        fn read_from_clipboard_async(&self) -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        fn read_from_primary(&self) -> Option<ClipboardItem>;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        fn write_to_primary(&self, item: ClipboardItem);
        #[cfg(target_os = "macos")]
        fn read_from_find_pasteboard(&self) -> Option<ClipboardItem>;
        #[cfg(target_os = "macos")]
        fn write_to_find_pasteboard(&self, item: ClipboardItem);
        fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        fn delete_credentials(&self, url: &str) -> Task<Result<()>>;
        fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout>;
        fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper>;
        fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>);
    }
}

impl PlatformWindow for ZoomWindow {
    fn scale_factor(&self) -> f32 {
        self.inner.scale_factor() * self.zoom.factor()
    }

    fn content_size(&self) -> Size<Pixels> {
        self.inner.content_size().map(|v| v * self.zoom.factor().recip())
    }

    fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        self.inner.visual_viewport_bounds().map(|v| v * self.zoom.factor().recip())
    }

    fn resize(&mut self, mut size: Size<Pixels>) {
        size *= self.zoom.factor();
        self.inner.resize(size);
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.inner.mouse_position().map(|v| v * self.zoom.factor().recip())
    }

    fn on_input(&self, mut callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        let zoom = self.zoom.clone();
        self.inner.on_input(Box::new(move |input| callback(view_input(input, zoom.factor()))));
    }

    fn on_resize(&self, mut callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        let zoom = self.zoom.clone();
        self.inner.on_resize(Box::new(move |size, scale| {
            let factor = zoom.factor();
            callback(size.map(|v| v * factor.recip()), scale * factor);
        }));
    }

    fn update_ime_position(&self, mut bounds: Bounds<Pixels>) {
        bounds *= self.zoom.factor();
        self.inner.update_ime_position(bounds);
    }

    fn insets(&self) -> WindowInsets {
        view_insets(self.inner.insets(), self.zoom.factor())
    }

    fn on_insets_changed(&self, mut callback: Box<dyn FnMut(WindowInsets)>) {
        let zoom = self.zoom.clone();
        self.inner.on_insets_changed(Box::new(move |insets| callback(view_insets(insets, zoom.factor()))));
    }

    fn set_client_inset(&self, inset: Pixels) {
        self.inner.set_client_inset(inset * self.zoom.factor());
    }

    fn set_exclusive_zone(&self, zone: Pixels) {
        self.inner.set_exclusive_zone(zone * self.zoom.factor());
    }

    fn set_input_region(&self, region: Option<&[Bounds<Pixels>]>) {
        let factor = self.zoom.factor();
        let native = region.map(|rects| rects.iter().map(|rect| rect.map(|v| v * factor)).collect::<Vec<_>>());
        self.inner.set_input_region(native.as_deref());
    }

    fn show_window_menu(&self, mut position: Point<Pixels>) {
        position *= self.zoom.factor();
        self.inner.show_window_menu(position);
    }

    #[cfg(target_os = "macos")]
    fn set_traffic_light_position(&self, mut position: Point<Pixels>) {
        position *= self.zoom.factor();
        self.inner.set_traffic_light_position(position);
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.inner.set_input_handler(input_handler)
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.inner.take_input_handler()
    }

    fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration) {
        self.inner.set_text_input_configuration(configuration)
    }

    fn set_title(&mut self, title: &str) {
        self.inner.set_title(title)
    }

    fn set_edited(&mut self, edited: bool) {
        self.inner.set_edited(edited)
    }

    fn set_app_id(&mut self, app_id: &str) {
        self.inner.set_app_id(app_id)
    }

    fn map_window(&mut self) -> anyhow::Result<()> {
        self.inner.map_window()
    }

    forward! {
        fn bounds(&self) -> Bounds<Pixels>;
        fn is_maximized(&self) -> bool;
        fn window_bounds(&self) -> WindowBounds;
        fn on_visual_viewport_changed(&self, callback: Box<dyn FnMut()>);
        fn prepare_frame(&self) -> bool;
        fn appearance(&self) -> WindowAppearance;
        fn display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn modifiers(&self) -> Modifiers;
        fn capslock(&self) -> Capslock;
        fn prompt(&self, level: PromptLevel, msg: &str, detail: Option<&str>, answers: &[PromptButton]) -> Option<oneshot::Receiver<usize>>;
        fn activate(&self);
        fn request_attention(&self);
        fn is_active(&self) -> bool;
        fn visibility(&self) -> WindowVisibility;
        fn is_hovered(&self) -> bool;
        fn background_appearance(&self) -> WindowBackgroundAppearance;
        fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance);
        fn minimize(&self);
        fn zoom(&self);
        fn toggle_fullscreen(&self);
        fn is_fullscreen(&self) -> bool;
        fn frame_waker(&self) -> Option<Rc<dyn Fn()>>;
        fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>);
        fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>);
        fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_moved(&self, callback: Box<dyn FnMut()>);
        fn on_display_changed(&self, callback: Box<dyn FnMut()>);
        fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>);
        fn on_close(&self, callback: Box<dyn FnOnce()>);
        fn on_appearance_changed(&self, callback: Box<dyn FnMut()>);
        fn on_button_layout_changed(&self, callback: Box<dyn FnMut()>);
        fn draw(&self, scene: &Scene);
        fn schedule_frame(&self);
        fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas>;
        fn is_subpixel_rendering_supported(&self) -> bool;
        fn get_title(&self) -> String;
        fn tabbed_windows(&self) -> Option<Vec<SystemWindowTab>>;
        fn tab_bar_visible(&self) -> bool;
        fn set_document_path(&self, path: Option<&std::path::Path>);
        fn toggle_simple_fullscreen(&self);
        fn is_simple_fullscreen(&self) -> bool;
        fn show_character_palette(&self);
        fn titlebar_double_click(&self, is_resizable: bool, is_minimizable: bool);
        fn on_move_tab_to_new_window(&self, callback: Box<dyn FnMut()>);
        fn on_merge_all_windows(&self, callback: Box<dyn FnMut()>);
        fn on_select_previous_tab(&self, callback: Box<dyn FnMut()>);
        fn on_select_next_tab(&self, callback: Box<dyn FnMut()>);
        fn on_toggle_tab_bar(&self, callback: Box<dyn FnMut()>);
        fn merge_all_windows(&self);
        fn move_tab_to_new_window(&self);
        fn toggle_window_tab_overview(&self);
        fn set_tabbing_identifier(&self, identifier: Option<String>);
        fn native_window_state(&self) -> Option<Vec<u8>>;
        fn restore_native_window_state(&self, state: &[u8]);
        #[cfg(target_os = "windows")]
        fn get_raw_handle(&self) -> windows::Win32::Foundation::HWND;
        fn inner_window_bounds(&self) -> WindowBounds;
        fn request_decorations(&self, decorations: WindowDecorations);
        fn start_window_move(&self);
        fn can_start_external_drag(&self) -> bool;
        fn start_external_drag(&self, payload: &ExternalDragPayload) -> bool;
        fn start_window_resize(&self, edge: ResizeEdge);
        #[cfg(target_os = "linux")]
        fn set_exclusive_edge(&self, edge: layer_shell::Anchor);
        fn window_decorations(&self) -> Decorations;
        fn window_controls(&self) -> WindowControls;
        fn gpu_specs(&self) -> Option<GpuSpecs>;
        fn set_back_handler(&self, callback: Box<dyn FnMut()>);
        fn set_back_enabled(&self, enabled: bool);
        fn show_soft_keyboard(&self);
        fn hide_soft_keyboard(&self);
        fn text_input_state_changed(&self, change: TextInputStateChange);
        fn play_system_bell(&self);
        fn a11y_init(&self, callbacks: A11yCallbacks);
        fn a11y_tree_update(&self, tree_update: accesskit::TreeUpdate);
        fn a11y_update_window_bounds(&self);
    }
}

#[cfg(test)]
mod tests {
    use super::{scale_centered, view_input};
    use gpui::{
        Bounds, FileDropEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
        PlatformInput, Point, ScrollDelta, ScrollWheelEvent, point, px, size,
    };

    fn near(actual: Point<Pixels>, expected: Point<Pixels>) {
        assert!((f32::from(actual.x) - f32::from(expected.x)).abs() < 0.001);
        assert!((f32::from(actual.y) - f32::from(expected.y)).abs() < 0.001);
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn reset_remains_clickable_at_large_zoom_in_a_small_settings_window(cx: &mut gpui::TestAppContext) {
        use std::rc::Rc;
        use desktop_common::zoom::UiZoom;
        use gpui::Focusable as _;
        use settings_ui::{Page, SettingsHost, SettingsWindow};

        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(crate::i18n::CurrentLocale(crate::i18n::Locale::Ru));
            UiZoom::load(&store).install(store.clone(), cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let mut view = SettingsWindow::new(store, host, cx);
            view.set_page(Page::Appearance, cx);
            window.focus(&view.focus_handle(cx), cx);
            view
        });
        cx.simulate_resize(size(px(840.), px(680.)));
        let large = cx.debug_bounds("settings-zoom-150").unwrap();
        cx.simulate_click(large.center(), gpui::Modifiers::default());
        cx.update(|_, cx| assert_eq!(UiZoom::current(cx), 150));

        // Reproduce the logical size reported for a 640 x 400 native window.
        // A TestWindow has no platform adapter, so feed its events through the
        // same conversion as ZoomWindow::on_input.
        cx.simulate_resize(size(px(640. / 1.5), px(400. / 1.5)));
        cx.simulate_scale_factor_change(1.5);
        cx.run_until_parked();
        let reset = cx.debug_bounds("settings-zoom-100").unwrap();
        let page = cx.debug_bounds("settings-page").unwrap();
        assert!(page.contains(&reset.center()), "reset {reset:?} outside {page:?}");
        let position = reset.center().map(|v| v * 1.5);
        let press = PlatformInput::MouseDown(MouseDownEvent { position, click_count: 1, ..Default::default() });
        let release = PlatformInput::MouseUp(MouseUpEvent { position, click_count: 1, ..Default::default() });
        let PlatformInput::MouseDown(press) = view_input(press, 1.5) else { panic!() };
        let PlatformInput::MouseUp(release) = view_input(release, 1.5) else { panic!() };
        cx.simulate_event(press);
        cx.simulate_event(release);
        cx.update(|_, cx| assert_eq!(UiZoom::current(cx), 100));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn wayland_frame_changes_keep_native_sizes_without_overriding_compositor_resizes() {
        use super::wayland_frame_size;
        use gpui::{Decorations, Tiling, WindowBounds};

        let normal = Bounds::new(Point::default(), size(px(1280.), px(760.)));
        let initial = WindowBounds::Windowed(normal);
        let fullscreen = WindowBounds::Fullscreen(normal);
        let resized = WindowBounds::Windowed(Bounds::new(Point::default(), size(px(1350.), px(790.))));
        let floating = Decorations::Client { tiling: Tiling::default() };
        let tiled = Decorations::Client { tiling: Tiling::tiled() };
        for percent in desktop_common::zoom::LEVELS {
            let zoom = f32::from(percent) / 100.;
            let extra = 2. * f32::from(desktop_common::layout::TITLE_BAR_SHADOW) * zoom;
            let reported = WindowBounds::Windowed(Bounds::new(Point::default(), normal.size.map(|v| v + px(extra))));
            for previous in [initial, fullscreen] {
                assert_eq!(wayland_frame_size(previous, reported, floating, zoom), Some(normal.size));
                assert_eq!(wayland_frame_size(previous, reported, tiled, zoom), None);
                assert_eq!(wayland_frame_size(previous, reported, Decorations::Server, zoom), None);
                assert_eq!(wayland_frame_size(previous, resized, floating, zoom), None);
                assert_eq!(wayland_frame_size(previous, fullscreen, floating, zoom), None);
            }
            assert_eq!(wayland_frame_size(initial, initial, floating, zoom), Some(normal.size));
            assert_eq!(wayland_frame_size(fullscreen, initial, floating, zoom), None);
            assert_eq!(wayland_frame_size(WindowBounds::Maximized(normal), reported, floating, zoom), None);
        }
    }

    #[test]
    fn pointer_drag_and_drop_match_drawn_coordinates_at_every_level() {
        for percent in desktop_common::zoom::LEVELS {
            let factor = f32::from(percent) / 100.;
            let start = point(px(84.), px(96.));
            let end = point(px(400.), px(241.));
            let press = PlatformInput::MouseDown(MouseDownEvent {
                position: start.map(|v| v * factor),
                ..Default::default()
            });
            let PlatformInput::MouseDown(e) = view_input(press, factor) else { panic!() };
            near(e.position, start);
            let destination = end.map(|v| v * factor);
            let drag = PlatformInput::MouseMove(MouseMoveEvent {
                position: destination,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            });
            let PlatformInput::MouseMove(e) = view_input(drag, factor) else { panic!() };
            assert_eq!(e.pressed_button, Some(MouseButton::Left));
            near(e.position, end);
            let release = PlatformInput::MouseUp(MouseUpEvent { position: destination, ..Default::default() });
            let PlatformInput::MouseUp(e) = view_input(release, factor) else { panic!() };
            near(e.position, end);
            let drop = PlatformInput::FileDrop(FileDropEvent::Submit { position: destination });
            let PlatformInput::FileDrop(FileDropEvent::Submit { position }) = view_input(drop, factor) else { panic!() };
            near(position, end);
        }
    }

    #[test]
    fn scroll_pixels_follow_zoom_but_lines_and_native_window_center_are_stable() {
        let wheel = |delta| PlatformInput::ScrollWheel(ScrollWheelEvent {
            position: point(px(125.), px(250.)),
            delta,
            ..Default::default()
        });
        let input = wheel(ScrollDelta::Pixels(point(px(10.), px(-25.))));
        let PlatformInput::ScrollWheel(e) = view_input(input, 1.25) else { panic!() };
        near(e.position, point(px(100.), px(200.)));
        let ScrollDelta::Pixels(delta) = e.delta else { panic!() };
        near(delta, point(px(8.), px(-20.)));
        let input = wheel(ScrollDelta::Lines(point(0., -3.)));
        let PlatformInput::ScrollWheel(e) = view_input(input, 1.25) else { panic!() };
        let ScrollDelta::Lines(lines) = e.delta else { panic!() };
        assert_eq!(lines, point(0., -3.));
        let bounds = Bounds::new(point(px(75.), px(120.)), size(px(300.), px(96.)));
        let enlarged = scale_centered(bounds, 1.5);
        assert_eq!(enlarged.size, size(px(450.), px(144.)));
        assert_eq!(enlarged.center(), bounds.center());
    }
}
