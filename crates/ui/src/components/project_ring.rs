use std::f32::consts::{FRAC_PI_2, TAU};

use gpui::{
    App, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, RenderOnce, SharedString, Styled,
    Window, canvas, div, point, px,
};

/// Lightweight vector project ring (SingularityApp / Things style):
/// - Renders an emoji when `icon` is set.
/// - At 0% progress (or empty project), draws a crisp colored outline ring (never muted grey).
/// - Between 0% and 100%, draws the colored outline ring with a filled clockwise progress wedge
///   from 12 o'clock (~28 segments, fast at 14–22 px).
/// - At 100% or when `is_completed`, draws a solid filled colored circle.
#[derive(IntoElement)]
pub struct ProjectRing {
    color: Hsla,
    completed: usize,
    total: usize,
    is_completed: bool,
    icon: Option<SharedString>,
    size: Pixels,
    stroke: Pixels,
}

impl ProjectRing {
    pub fn new(color: Hsla) -> Self {
        Self {
            color,
            completed: 0,
            total: 0,
            is_completed: false,
            icon: None,
            size: px(16.),
            stroke: px(1.6),
        }
    }

    pub fn progress(mut self, completed: usize, total: usize) -> Self {
        self.completed = completed;
        self.total = total;
        self
    }

    pub fn completed(mut self, is_completed: bool) -> Self {
        self.is_completed = is_completed;
        self
    }

    pub fn icon(mut self, icon: Option<impl Into<SharedString>>) -> Self {
        self.icon = icon.map(Into::into).filter(|s| !s.is_empty());
        self
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn stroke(mut self, stroke: Pixels) -> Self {
        self.stroke = stroke;
        self
    }
}

/// Computes normalized fill ratio in `0.0..=1.0`.
pub fn project_ring_ratio(completed: usize, total: usize, is_completed: bool) -> f32 {
    if is_completed {
        return 1.0;
    }
    if total == 0 {
        return 0.0;
    }
    (completed as f32 / total as f32).clamp(0.0, 1.0)
}

impl RenderOnce for ProjectRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(emoji) = self.icon {
            let font_px = f32::from(self.size) * 0.85;
            return div()
                .flex_none()
                .size(self.size)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(font_px))
                .line_height(self.size)
                .child(emoji);
        }

        let color = self.color;
        let stroke = self.stroke;
        let ratio = project_ring_ratio(self.completed, self.total, self.is_completed);
        let ratio = crate::motion::value("project-ratio", ratio, crate::motion::PANEL, window, cx);
        let ring = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let center = bounds.center();
                let outer_r = (bounds.size.width.min(bounds.size.height) / 2. - stroke / 2.).max(px(1.));
                const RING_STEPS: usize = 28;

                // Outer colored ring (always visible, even at 0%).
                let mut outline = PathBuilder::stroke(stroke);
                for i in 0..=RING_STEPS {
                    let angle = TAU * (i as f32) / (RING_STEPS as f32) - FRAC_PI_2;
                    let p = point(center.x + outer_r * angle.cos(), center.y + outer_r * angle.sin());
                    if i == 0 {
                        outline.move_to(p);
                    } else {
                        outline.line_to(p);
                    }
                }
                if let Ok(path) = outline.build() {
                    window.paint_path(path, color);
                }

                // Inner fill for completed (> 0%) projects.
                if ratio >= 0.999 {
                    let fill_r = outer_r;
                    let mut disc = PathBuilder::fill();
                    for i in 0..=RING_STEPS {
                        let angle = TAU * (i as f32) / (RING_STEPS as f32) - FRAC_PI_2;
                        let p = point(center.x + fill_r * angle.cos(), center.y + fill_r * angle.sin());
                        if i == 0 {
                            disc.move_to(p);
                        } else {
                            disc.line_to(p);
                        }
                    }
                    disc.close();
                    if let Ok(path) = disc.build() {
                        window.paint_path(path, color);
                    }
                } else if ratio > 0.001 {
                    let inner_r = (outer_r - stroke * 1.15).max(px(1.));
                    let steps = ((ratio * RING_STEPS as f32).ceil() as usize).clamp(2, RING_STEPS);
                    let mut wedge = PathBuilder::fill();
                    wedge.move_to(center);
                    for i in 0..=steps {
                        let angle = ratio * TAU * (i as f32) / (steps as f32) - FRAC_PI_2;
                        wedge.line_to(point(
                            center.x + inner_r * angle.cos(),
                            center.y + inner_r * angle.sin(),
                        ));
                    }
                    wedge.close();
                    if let Ok(path) = wedge.build() {
                        window.paint_path(path, color);
                    }
                }
            },
        )
        .size_full();

        div()
            .flex_none()
            .size(self.size)
            .flex()
            .items_center()
            .justify_center()
            .child(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_ratio_handles_empty_partial_full_and_completed() {
        assert_eq!(project_ring_ratio(0, 0, false), 0.0);
        assert_eq!(project_ring_ratio(0, 5, false), 0.0);
        assert!((project_ring_ratio(2, 4, false) - 0.5).abs() < 1e-5);
        assert_eq!(project_ring_ratio(5, 5, false), 1.0);
        assert_eq!(project_ring_ratio(8, 5, false), 1.0);
        assert_eq!(project_ring_ratio(0, 0, true), 1.0);
    }
}
