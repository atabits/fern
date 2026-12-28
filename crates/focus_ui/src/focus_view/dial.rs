//! The session clock is authoritative. Drawing samples it between 1 Hz ticks
//! without changing session data or scheduling a second application timer.
use std::f32::consts::{FRAC_PI_2, TAU};

use gpui::{Bounds, PathBuilder, Pixels, Point, canvas, fill, point, size};
use ui::motion::{self, Instant};

use super::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Dial {
    timer: Option<FocusTimer>,
    on_break: bool,
    completed: Option<Instant>,
}

impl FocusView {
    pub(super) fn update_dial(&self, cx: &mut Context<Self>) {
        let timer = self.controller.read(cx);
        let target = Dial {
            timer: timer.running.as_ref().map(|r| r.timer),
            on_break: timer.running.as_ref().is_some_and(|r| r.on_break.is_some()),
            completed: timer.last_finish,
        };
        if *self.dial.read(cx) != target {
            self.dial.update(cx, |dial, cx| {
                *dial = target;
                cx.notify();
            });
        }
    }
}

fn fraction(timer: &FocusTimer, now: i64) -> f32 {
    if timer.is_stopwatch() {
        // A stopwatch makes one turn per minute.
        (timer.elapsed(now) % 60_000) as f32 / 60_000.
    } else {
        (timer.elapsed(now) as f32 / timer.length_ms.max(1) as f32).clamp(0., 1.)
    }
}

fn polar(center: Point<Pixels>, radius: Pixels, turn: f32) -> Point<Pixels> {
    let a = turn * TAU - FRAC_PI_2;
    center + point(radius * a.cos(), radius * a.sin())
}

fn disc(center: Point<Pixels>, radius: Pixels, color: Hsla, window: &mut Window) {
    let bounds = Bounds::new(center - point(radius, radius), size(radius * 2., radius * 2.));
    window.paint_quad(fill(bounds, color).corner_radii(radius));
}

impl Render for Dial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = now_ms();
        let clock = cx.background_executor().now();
        let progress = self.timer.map_or(0., |timer| fraction(&timer, now));
        let active = self.timer.is_some_and(|t| !t.is_paused() && !t.finished(now));
        let play = !cx.reduce_motion() && window.is_visible() && window.is_window_active();
        let muted = cx.theme().colors().border;
        let base = if self.on_break { cx.theme().status().success } else { cx.theme().colors().accent };
        let target = if self.timer.is_none() { muted } else if active { base } else { motion::tint(base, muted, 0.42) };
        let ink = motion::color("dial-color", target, motion::FLOURISH, window, cx);
        let wave = if play {
            self.completed.map_or(1., |at| motion::elapsed(at, clock, std::time::Duration::from_millis(780)))
        } else { 1. };
        let breath = if play && active {
            let time = self.timer.map_or(0, |t| t.elapsed(now)) as f32 * 0.001;
            Some(0.5 - 0.5 * (time * TAU / 8.).cos())
        } else { None };
        if (play && active) || wave < 1. {
            window.request_animation_frame();
        }
        let running = self.timer.is_some();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let center = bounds.center();
                let radius = bounds.size.width.min(bounds.size.height) * 0.5 - px(6.);
                if radius < px(8.) { return; }
                if let Some(b) = breath {
                    disc(center, radius * (0.82 + 0.16 * b), ink.opacity(0.025 + 0.035 * b), window);
                    disc(center, radius * (0.66 + 0.12 * b), ink.opacity(0.022), window);
                }
                let circle = |r: Pixels| Bounds::new(center - point(r, r), size(r * 2., r * 2.));
                let outline = |r: Pixels, width: f32, color: Hsla| {
                    fill(circle(r), gpui::transparent_black()).corner_radii(r)
                        .border_widths(px(width)).border_color(color)
                };
                window.paint_quad(outline(radius + px(2.5), 5., if running { muted.opacity(0.72) } else { ink }));
                if wave < 1. {
                    window.paint_quad(outline(radius + px(2. + motion::ease(wave) * 20.), 2., ink.opacity(0.55 * (1. - wave))));
                }
                if !running { return; }
                for tick in 0..60 {
                    let major = tick % 5 == 0;
                    let turn = tick as f32 / 60.;
                    disc(polar(center, radius - px(13.), turn), px(if major { 1.6 } else { 0.8 }),
                        ink.opacity(if turn <= progress { 0.70 } else { 0.21 }), window);
                }
                let steps = ((progress * 200.).ceil() as usize).max(1);
                let mut arc = PathBuilder::stroke(px(5.));
                arc.move_to(polar(center, radius, 0.));
                for i in 1..=steps {
                    arc.line_to(polar(center, radius, progress * i as f32 / steps as f32));
                }
                if let Ok(path) = arc.build() { window.paint_path(path, ink); }
                disc(polar(center, radius, 0.), px(2.5), ink, window);
                let hand = polar(center, radius, progress);
                disc(hand, px(9.), ink.opacity(0.17), window);
                disc(hand, px(5.), ink, window);
            },
        ).absolute().inset_0()
    }
}

/// A fixed advance for each clock digit keeps the colon still, including
/// when switching between fonts. Only the changed digits move.
#[derive(IntoElement)]
pub(crate) struct Clock {
    pub text: String,
    pub size: f32,
}

impl gpui::RenderOnce for Clock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let slide = motion::change("focus-time", self.text.clone(), motion::NORMAL, window, cx);
        let t = slide.as_ref().map_or(1., |(_, t)| motion::ease(*t));
        let advance = self.size * 0.32;
        let mut row = h_flex().flex_none().text_size(px(self.size)).line_height(px(self.size * 1.20));
        for (ix, glyph) in self.text.chars().enumerate() {
            let previous = slide.as_ref().and_then(|(old, _)| old.chars().nth(ix)).filter(|&c| c != glyph);
            let digit = |n: char| div().w_full().text_center().child(n.to_string());
            let slot = div().relative().flex_none().overflow_hidden().w(px(self.size * if glyph == ':' { 0.32 } else { 0.63 }));
            row = row.child(if let Some(prev) = previous {
                slot.child(motion::offset(digit(glyph).opacity(t), 0., advance * (1. - t)))
                    .child(digit(prev).absolute().top(px(-t * advance)).left_0().opacity(1. - t))
            } else {
                slot.child(digit(glyph))
            });
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intermediate_frames_pause_and_roll_over_without_affecting_the_timer() {
        let mut timer = FocusTimer::start(1_000, 10_000);
        assert_eq!(fraction(&timer, 1_125), 0.0125);
        timer.pause(3_500);
        assert_eq!(fraction(&timer, 51_000), 0.25);
        timer.resume(51_000);
        assert_eq!(fraction(&timer, 53_500), 0.5);
        assert_eq!(fraction(&timer, 73_500), 1.);
        assert_eq!(fraction(&FocusTimer::stopwatch(1_000), 91_000), 0.5);
    }
}
