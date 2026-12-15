//! Original Fern artwork drawn at the destination resolution. The rachis grows
//! along a curved centerline, then the pairs of leaflets unfurl from base to tip.
use std::time::Duration;

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, canvas, fill, point, px, size};

use crate::{motion, prelude::*};

#[derive(IntoElement)]
pub struct Frond {
    id: ElementId,
    growth: f32,
    seed: usize,
    delay: f32,
    ground: bool,
}

impl Frond {
    pub fn new(id: impl Into<ElementId>, growth: f32) -> Self {
        Self { id: id.into(), growth: growth.clamp(0., 1.), seed: 0, delay: 0., ground: true }
    }

    pub fn variant(mut self, seed: usize) -> Self { self.seed = seed; self }

    pub fn delay(mut self, fraction: f32) -> Self {
        self.delay = fraction.clamp(0., 0.6);
        self
    }

    pub fn floating(mut self) -> Self { self.ground = false; self }
}

impl RenderOnce for Frond {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let time = motion::enter(self.id.clone(), Duration::from_millis(1050), window, cx);
        let t = ((time - self.delay) / (1. - self.delay)).clamp(0., 1.);
        let growth = motion::value(self.id, self.growth, motion::FLOURISH, window, cx);
        let dark = cx.theme().is_dark();
        let colors = if dark {
            [0x439c87, 0x78c98b, 0xb9df83]
        } else {
            [0x10675b, 0x299263, 0x77b848]
        }.map(|hex| Hsla::from(gpui::rgb(hex)));
        let ground = self.ground;
        let seed = self.seed;
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                if w < 1. || h < 1. { return; }
                let unit = w.min(h * 0.82);
                let base = point(bounds.center().x, bounds.bottom() - px(unit * 0.10));
                if ground {
                    let shadow = size(px(unit * (0.27 + 0.32 * growth)), px(unit * 0.067));
                    let origin = base - point(shadow.width * 0.5, shadow.height * 0.4);
                    window.paint_quad(fill(Bounds::new(origin, shadow), colors[0].opacity(0.13))
                        .corner_radii(shadow.height));
                }
                if growth <= 0. {
                    let r = px(unit * 0.032);
                    window.paint_quad(fill(Bounds::new(base - point(r, r * 2.), size(r * 2., r * 2.)),
                        colors[0].opacity(0.6)).corner_radii(r));
                    return;
                }
                let height = (h - 0.12 * unit) * (0.20 + 0.76 * growth);
                let plant = Plant { base, colors, unit, height };
                let lean = ((seed % 7) as f32 - 3.) * 0.025;
                let handedness = if seed.is_multiple_of(2) { -1. } else { 1. };
                if growth > 0.22 {
                    plant.stem(window, (t * 1.18 - 0.12).max(0.), 0.55 + 0.14 * growth, handedness * 0.32, 0.63, 5);
                }
                if growth > 0.46 {
                    plant.stem(window, (t * 1.22 - 0.21).max(0.), 0.46 + 0.12 * growth, -handedness * 0.33, 0.57, 4);
                }
                plant.stem(window, t, 1., lean + 0.068 * handedness, 1., 3 + (growth * 5.) as usize);
            },
        ).size_full()
    }
}

struct Plant {
    base: Point<Pixels>,
    colors: [Hsla; 3],
    unit: f32,
    height: f32,
}

impl Plant {
    fn stem(&self, window: &mut Window, phase: f32, scale: f32, lean: f32, spread: f32, pairs: usize) {
        let h = self.height * scale;
        let w = self.unit;
        let direction = if lean < 0. { -1. } else { 1. };
        let reach = motion::ease(phase * 1.18);
        let spine = |s: f32| {
            let x = w * (lean * s * s - 0.043 * direction * (s * std::f32::consts::PI).sin());
            self.base + point(px(x), px(-s * h))
        };
        let stroke = px((w * 0.017 * spread).clamp(0.8, 2.8));
        if reach < 0.015 { return; }
        let mut stem = PathBuilder::stroke(stroke);
        stem.move_to(self.base);
        for i in 1..=16 { stem.line_to(spine(reach * i as f32 / 16.)); }
        let tip = spine(reach);
        // Fiddlehead curl unwinds as the last leaf opens.
        let curl = (1. - phase).max(0.) * w * 0.061;
        if curl > 0.5 {
            for i in 1..=16 {
                let a = i as f32 / 16.;
                let angle = a * std::f32::consts::TAU * 1.26;
                let r = curl * (1. - 0.84 * a);
                stem.line_to(tip + point(px(direction * (curl - angle.cos() * r)), px(-angle.sin() * r)));
            }
        }
        if let Ok(path) = stem.build() { window.paint_path(path, self.colors[0]); }
        for side in [-1., 1.] {
            for i in 0..pairs {
                let f = i as f32 / pairs as f32;
                let s = 0.15 + f * 0.82 + if side < 0. { 0.025 } else { 0. };
                if s >= reach { continue; }
                let open = motion::ease((phase - f * 0.57 - 0.08) / 0.32);
                if open <= 0.01 { continue; }
                let length = (0.195 + 0.094 * (std::f32::consts::PI * f).sin() - 0.117 * f)
                    * w.min(h * 1.66) * spread * open;
                let drift = 2. * lean * w * s * (1. / pairs as f32).min(0.17);
                let p = spine(s);
                let x = side * length * (0.16 + 0.84 * open) + drift;
                let y = -length * (0.44 + 0.41 * f + 0.4 * (1. - open));
                let at = |a: f32, b: f32| p + point(px(a * x), px(a * y + b * length));
                let mut leaf = PathBuilder::fill();
                leaf.move_to(p);
                leaf.cubic_bezier_to(at(1., 0.), at(0.21, -0.29), at(0.75, -0.14));
                leaf.cubic_bezier_to(p, at(0.76, 0.19), at(0.39, 0.25));
                leaf.close();
                let color = if side < 0. {
                    motion::tint(self.colors[0], self.colors[1], 0.18 + 0.80 * f)
                } else {
                    motion::tint(self.colors[1], self.colors[2], 0.12 + 0.72 * f)
                };
                if let Ok(path) = leaf.build() { window.paint_path(path, color); }
            }
        }
    }
}
