use std::{collections::HashMap, panic::Location};

use gpui::{
    App, Bounds, Element, ElementId, Global, GlobalElementId, InspectorElementId,
    InteractiveElement, IntoElement, LayoutId, Pixels, Point, SharedString, Styled, Svg, Window,
    point, px, svg,
};
use icons::IconName;
use theme::ActiveTheme;

use super::inline_icons::RowCaptions;
use crate::Color;

#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub enum IconSize {
    /// 12px
    XSmall,
    /// 14px
    Small,
    /// 16px
    #[default]
    Medium,
    /// 18px
    Large,
    /// 20px
    XLarge,
    Custom(Pixels),
}

impl IconSize {
    pub fn pixels(self) -> Pixels {
        match self {
            IconSize::XSmall => px(12.),
            IconSize::Small => px(14.),
            IconSize::Medium => px(16.),
            IconSize::Large => px(18.),
            IconSize::XLarge => px(20.),
            IconSize::Custom(size) => size,
        }
    }
}

pub struct Icon {
    name: IconName,
    size: IconSize,
    transform: gpui::Transformation,
    color: Color,
    hover_group: Option<(SharedString, Color)>,
    pub(super) row: Option<RowCaptions>,
    source: &'static Location<'static>,
}

impl Icon {
    #[track_caller]
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: IconSize::default(),
            transform: gpui::Transformation::default(),
            color: Color::Muted,
            hover_group: None,
            row: None,
            source: Location::caller(),
        }
    }

    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    pub fn scale(mut self, factor: f32) -> Self {
        self.transform = self.transform.with_scaling(gpui::size(factor, factor));
        self
    }

    pub fn rotate(mut self, radians: f32) -> Self {
        self.transform = self.transform.with_rotation(gpui::radians(radians));
        self
    }

    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = color.into();
        self
    }

    pub fn group_hover_color(mut self, group: impl Into<SharedString>, color: impl Into<Color>) -> Self {
        self.hover_group = Some((group.into(), color.into()));
        self
    }
}

/// The displacement from the artwork's center to its viewport's center, in units
/// of viewport width. GPUI scales both axes of an SVG by the requested width.
#[derive(Default)]
struct IconMetrics(HashMap<IconName, Point<f32>>);

impl Global for IconMetrics {}

impl IconMetrics {
    fn offset(name: IconName, path: &str, cx: &mut App) -> Point<f32> {
        if let Some(offset) = cx
            .try_global::<Self>()
            .and_then(|metrics| metrics.0.get(&name))
        {
            return *offset;
        }
        let offset = if matches!(name, IconName::Play) {
            // Lucide intentionally offsets directional play triangles right for optical balance.
            Point::default()
        } else {
            cx.asset_source()
                .load(path)
                .ok()
                .flatten()
                .and_then(|bytes| artwork_offset(&bytes))
                .unwrap_or_default()
        };
        cx.default_global::<Self>().0.insert(name, offset);
        offset
    }
}

fn artwork_offset(bytes: &[u8]) -> Option<Point<f32>> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let viewport = tree.size();
    let drawing = tree.root().abs_stroke_bounding_box();
    Some(point(
        (viewport.width() - drawing.left() - drawing.right()) / (2. * viewport.width()),
        (viewport.height() - drawing.top() - drawing.bottom()) / (2. * viewport.width()),
    ))
}

impl IntoElement for Icon {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Icon {
    type RequestLayoutState = (Svg, <Svg as Element>::RequestLayoutState, Point<f32>);
    type PrepaintState = <Svg as Element>::PrepaintState;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static Location<'static>> {
        Some(self.source)
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut svg = svg()
            .with_transformation(self.transform)
            .flex_none()
            .size(self.size.pixels())
            .text_color(self.color.color(cx));
        let offset = if PriorityBars::for_icon(self.name).is_some() {
            Point::default()
        } else {
            let path = self.name.path();
            let offset = IconMetrics::offset(self.name, &path, cx);
            svg = svg.path(path);
            offset
        };
        if let Some((group, hover_color)) = &self.hover_group {
            let hover_color = hover_color.color(cx);
            svg = svg.group_hover(group.clone(), move |el| el.text_color(hover_color));
        }
        let (layout, state) = svg.request_layout(id, inspector, window, cx);
        (layout, (svg, state, offset))
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (svg, layout, _) = layout;
        svg.prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        mut bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (svg, layout, offset) = layout;
        let axis = self
            .row
            .as_ref()
            .and_then(|row| row.axis_for(bounds, window))
            .unwrap_or(bounds.center().y);
        bounds.origin = window.pixel_snap_point(point(
            bounds.left() + bounds.size.width * offset.x,
            axis - bounds.size.height / 2. + bounds.size.width * offset.y,
        ));
        if let Some(bars) = PriorityBars::for_icon(self.name) {
            bars.paint(bounds, self.color.color(cx), cx.theme(), window);
        } else {
            svg.paint(id, inspector, bounds, layout, state, window, cx);
        }
    }
}

/// Reuse the icon slot and caption alignment in buttons, menus and legends.
/// Snap dimensions once in device pixels so all bars share a width and baseline.
struct PriorityBars(usize);

impl PriorityBars {
    fn for_icon(name: IconName) -> Option<Self> {
        Some(Self(match name {
            IconName::PriorityNone => 0,
            IconName::PriorityLow => 1,
            IconName::PriorityMedium => 2,
            IconName::PriorityHigh => 3,
            _ => return None,
        }))
    }

    fn paint(
        &self,
        slot: Bounds<Pixels>,
        active: gpui::Hsla,
        theme: &theme::Theme,
        window: &mut Window,
    ) {
        let muted = theme.colors().text_muted;
        let scale = window.scale_factor();
        let snap = |v: Pixels| (v * scale).round() / scale;
        let side = slot.size.width.min(slot.size.height);
        let center = slot.center();
        let width = snap(side / 6.);
        let gap = snap(side / 12.);
        let span = width * 3. + gap * 2.;
        let left = snap(center.x - span / 2.);
        if self.0 == 0 {
            let h = snap(side / 10.);
            let rect = Bounds::new(point(left, snap(center.y - h / 2.)), gpui::size(span, h));
            window.paint_quad(gpui::fill(rect, muted).corner_radii(h / 2.));
            return;
        }
        let ghost = muted.opacity(if theme.is_light() { 0.40 } else { 0.34 });
        let tall = snap(side * 0.75);
        let baseline = snap(center.y + tall / 2.);
        for (i, height) in [snap(side / 3.), snap(side * (13. / 24.)), tall]
            .into_iter()
            .enumerate()
        {
            let x = left + (width + gap) * i as f32;
            let rect = Bounds::new(point(x, baseline - height), gpui::size(width, height));
            let color = if i < self.0 { active } else { ghost };
            window.paint_quad(gpui::fill(rect, color).corner_radii(width * 0.28));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [IconSize; 4] = [
        IconSize::XSmall,
        IconSize::Small,
        IconSize::Medium,
        IconSize::Large,
    ];

    struct Glyphs;

    impl gpui::Render for Glyphs {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            use gpui::ParentElement as _;
            let levels = [
                IconName::PriorityNone,
                IconName::PriorityLow,
                IconName::PriorityMedium,
                IconName::PriorityHigh,
            ];
            let mut row = crate::h_flex();
            for size in SIZES {
                for (i, name) in levels.into_iter().enumerate() {
                    assert_eq!(PriorityBars::for_icon(name).unwrap().0, i);
                    row = row.child(
                        gpui::div()
                            .flex_none()
                            .debug_selector(move || format!("{size:?}-{i}"))
                            .child(Icon::new(name).size(size)),
                    );
                }
            }
            row
        }
    }

    #[gpui::test]
    fn priority_slots_have_equal_bounds(cx: &mut gpui::TestAppContext) {
        cx.update(theme::init);
        let (_, view) = cx.add_window_view(|_, _| Glyphs);
        view.simulate_resize(gpui::size(px(400.), px(80.)));
        view.run_until_parked();
        for size in SIZES {
            for i in 0..4 {
                let bounds = view.debug_bounds(format!("{size:?}-{i}").leak()).unwrap();
                assert_eq!(bounds.size, gpui::size(size.pixels(), size.pixels()));
            }
        }
    }

    #[test]
    fn asymmetric_artwork_is_centered_at_the_svg_paint_scale() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">
                <rect x="4" y="5" width="16" height="4" stroke="black" stroke-width="2"/>
            </svg>"#;
        assert_eq!(artwork_offset(svg), Some(point(8. / 40., 3. / 40.)));
        assert_eq!(
            artwork_offset(include_bytes!("../../../../assets/icons/clock.svg")),
            Some(Point::default())
        );
    }
}
