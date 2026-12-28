//! The original's focus mini window: the running clock and what it is for in a small window of
//! its own, with pause, stop and a pin that keeps it over the other windows.

use gpui::{Bounds, Entity, Global, TitlebarOptions, WindowBounds, WindowControlArea, WindowDecorations, WindowHandle, WindowOptions, size};
use ui::prelude::*;

use crate::focus_view::FocusController;
use crate::i18n;

const WIDTH: f32 = 300.;
const HEIGHT: f32 = 96.;

#[derive(Default)]
pub(super) struct OpenFocusMini(Option<WindowHandle<FocusMini>>);

impl Global for OpenFocusMini {}

pub(super) fn current(cx: &App) -> Option<WindowHandle<FocusMini>> {
    cx.try_global::<OpenFocusMini>().and_then(|state| state.0)
}

/// Opens the mini window of `focus`'s clock, kept over the other windows from the start, as the
/// original's is. Reuses an already-open mini window instead of opening duplicates.
pub fn open(focus: Entity<FocusController>, cx: &mut App) {
    if let Some(handle) = current(cx)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let bounds = Bounds::centered(
        None,
        desktop_common::layout::with_linux_csd_pad(size(px(WIDTH), px(HEIGHT))),
        cx,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some(i18n::t(cx).focus.into()), appears_transparent: true, traffic_light_position: None }),
        window_decorations: Some(WindowDecorations::Client),
        app_owns_titlebar_drag: true,
        is_resizable: false,
        app_id: Some(desktop_common::app_id()),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        cx.new(|cx| {
            cx.observe(&focus, |_, _, cx| cx.notify()).detach();
            // Native window-manager closes bypass both the close button and Escape.
            // An older window may be released after a new one has already opened.
            let handle = WindowHandle::<FocusMini>::new(window.window_handle().window_id());
            cx.on_release(move |_, cx| {
                if current(cx) == Some(handle) {
                    cx.set_global(OpenFocusMini(None));
                }
            }).detach();
            #[cfg(not(test))]
            {
                desktop_common::sticky_windows::hide_window_buttons(window);
                desktop_common::sticky_windows::set_topmost(window, true);
            }
            let focus_handle = cx.focus_handle();
            window.focus(&focus_handle, cx);
            FocusMini { focus, focus_handle, pinned: true, should_move: false }
        })
    });
    match opened {
        Ok(handle) => cx.set_global(OpenFocusMini(Some(handle))),
        Err(err) => desktop_common::logging::log_error("focus_ui", format!("failed to open the focus mini window: {err:#}")),
    }
}

/// Toggles the floating focus mini window: closes it if already open, otherwise opens it.
pub fn toggle(focus: Entity<FocusController>, cx: &mut App) {
    if let Some(handle) = current(cx)
        && handle.update(cx, |_, window, _| window.remove_window()).is_ok()
    {
        cx.set_global(OpenFocusMini(None));
        return;
    }
    open(focus, cx);
}

pub struct FocusMini {
    focus: Entity<FocusController>,
    focus_handle: gpui::FocusHandle,
    /// Kept over the other windows by its pin (Windows).
    pinned: bool,
    /// Linux and macOS: a press turns into a window move once the mouse moves.
    should_move: bool,
}

impl Render for FocusMini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let now = chrono::Local::now().timestamp_millis();
        let (clock, label, running, paused) = self.focus.read(cx).clock_state(now, strings);
        let progress = self.focus.read(cx).clock_progress(now);
        let progress = progress.map(|ratio| ui::motion::value("mini-progress", ratio, ui::motion::PANEL, window, cx));
        let color = ui::motion::color("mini-color", if paused { theme.status().warning } else { theme.colors().accent }, ui::motion::PANEL, window, cx);
        let title_t = ui::motion::change("mini-label", label.clone(), ui::motion::NORMAL, window, cx)
            .map_or(1., |(_, t)| ui::motion::ease(t));
        let entrance = ui::motion::ease(ui::motion::enter("mini-entrance", ui::motion::FAST, window, cx));
        let noise = self.focus.read(cx).white_noise();
        let active_noise = noise != desktop_common::sound::WhiteNoise::Off;
        let noise_name = strings.focus_white_noise_names[noise.index()];
        let button = |id: &'static str, icon: IconName| IconButton::new(id, icon).size(px(28.)).icon_size(IconSize::Small);
        let root = v_flex()
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .opacity(0.44 + 0.56 * entrance)
            .key_context("FocusMini")
            .on_action(cx.listener(|this, _: &crate::actions::TogglePause, _, cx| {
                this.focus.update(cx, |focus, cx| focus.toggle_pause_or_start(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::actions::StartStop, window, cx| {
                this.focus.update(cx, |focus, cx| focus.start_or_end(window, cx));
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "space" => {
                        this.focus.update(cx, |focus, cx| {
                            if focus.is_running() {
                                focus.toggle_pause(cx);
                            } else {
                                focus.start_next(cx);
                            }
                        });
                        cx.stop_propagation();
                    }
                    "escape" => {
                        cx.set_global(OpenFocusMini(None));
                        window.remove_window();
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .bg(theme.colors().background)
            .border_1()
            .border_color(theme.colors().border)
            .text_color(theme.colors().text)
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .pr_2()
                    .gap_1()
                    .child(
                        // The clock and its name move the window, as the title bar does; the buttons
                        // stay out of that area.
                        v_flex()
                            .id("focus-mini-drag")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .justify_center()
                            .pl_4()
                            .tooltip(Tooltip::text(label.clone()))
                            .window_control_area(WindowControlArea::Drag)
                            .when(!cfg!(windows), |el| {
                                el.on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, _| this.should_move = true))
                                    .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, _, _| this.should_move = false))
                                    .on_mouse_move(cx.listener(|this, _, window, _| {
                                        if this.should_move {
                                            this.should_move = false;
                                            window.start_window_move();
                                        }
                                    }))
                            })
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .when(running, |el| {
                                        el.child(
                                            div()
                                                .flex_none()
                                                .size(px(6.))
                                                .rounded_full()
                                                .bg(color),
                                        )
                                    })
                                    .child(ui::motion::offset(div().min_w_0().flex_1().opacity(0.35 + title_t * 0.65)
                                        .child(Label::new(label).size(LabelSize::Small).color(Color::Muted).truncate()), 0., 4. * (1. - title_t))),
                            )
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(crate::focus_view::dial::Clock {
                                size: if clock.len() > 5 { 22. } else { 30. }, text: clock,
                            })),
                    )
                    .child(
                        button("focus-mini-play", IconName::Play).playback(running && !paused)
                            .icon_color(Color::Accent)
                            .tooltip(Tooltip::text(if !running { strings.focus_start } else if paused { strings.focus_continue } else { strings.focus_pause }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.focus.update(cx, |focus, cx| if running { focus.toggle_pause(cx) } else { focus.start_next(cx) });
                            })),
                    )
                    .when(running, |el| {
                        el.child(
                            button("focus-mini-stop", IconName::Square)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text(strings.focus_end))
                                .on_click(cx.listener(|this, _, window, cx| this.focus.update(cx, |focus, cx| focus.request_finish(window, cx)))),
                        )
                    })
                    .child(
                        button("focus-mini-noise", IconName::Bell)
                            .icon_color(if active_noise { Color::Accent } else { Color::Muted })
                            .tooltip(Tooltip::text(format!("{}: {noise_name}", strings.focus_white_noise)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus.update(cx, |focus, cx| focus.cycle_white_noise(cx));
                                cx.notify();
                            })),
                    )
                    .when(!desktop_common::is_wayland_session(), |el| {
                        el.child(
                            button("focus-mini-pin", if self.pinned { IconName::PinOff } else { IconName::Pin })
                                .icon_color(if self.pinned { Color::Accent } else { Color::Muted })
                                .tooltip(Tooltip::text(if self.pinned { strings.unpin } else { strings.pin }))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.pinned = !this.pinned;
                                    desktop_common::sticky_windows::set_topmost(window, this.pinned);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        button("focus-mini-close", IconName::X)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text(strings.close))
                            .on_click(|_, window, cx| {
                                cx.set_global(OpenFocusMini(None));
                                window.remove_window();
                            }),
                    ),
            )
            .when_some(progress, |el, ratio| {
                el.child(
                    div()
                        .w_full()
                        .h(px(3.))
                        .bg(theme.colors().border_variant)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(ratio))
                                .bg(color),
                        ),
                )
            });
        desktop_common::layout::linux_window_frame(root, px(8.), window, cx)
    }
}
