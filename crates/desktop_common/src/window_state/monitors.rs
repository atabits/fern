use super::{Screen, identity, wayland, x11};
use gpui::{App, AppContext as _, Global, Window};

pub enum Monitors {
    X11(x11::Monitors),
    Wayland(wayland::LogicalSizes),
}

#[derive(Default)]
struct WorkAreas(Vec<Screen>);
impl Global for WorkAreas {}

impl Monitors {
    /// Run before the event loop starts or on the background executor.
    pub fn query(compositor: &str) -> Option<Self> {
        match compositor {
            "X11" => x11::Monitors::query().map(Self::X11),
            "Wayland" => wayland::query().map(Self::Wayland),
            _ => None,
        }
    }

    fn areas(self, cx: &App) -> Vec<Screen> {
        let mut areas = match self {
            Self::X11(monitors) => monitors.areas(cx),
            Self::Wayland(sizes) => cx
                .displays()
                .into_iter()
                .map(|display| {
                    let identity = identity(display.as_ref());
                    let mut work_area = display.visible_bounds();
                    if let Some(size) = identity.as_ref().and_then(|id| sizes.get(id)) {
                        work_area.size = *size;
                    }
                    Screen { id: display.id(), identity, work_area }
                })
                .collect(),
        };
        // Outputs can briefly have no dimensions during a hotplug.
        areas.retain(Screen::usable);
        let primary = cx.primary_display().map(|d| d.id());
        areas.sort_by_key(|screen| Some(screen.id) != primary);
        areas
    }

    pub fn install(initial: Option<Self>, cx: &mut App) {
        let compositor = cx.compositor_name();
        if let Some(initial) = initial {
            cx.set_global(WorkAreas(initial.areas(cx)));
        }
        let mut refresh = None;
        cx.observe_displays(move |_, cx| {
            // Discard the previous layout during a hotplug, including any
            // older query still in flight. GPUI supplies the interim bounds.
            cx.set_global(WorkAreas::default());
            let monitors = cx.background_spawn(async move { Self::query(compositor) });
            drop(refresh.replace(cx.spawn(async move |cx| {
                if let Some(monitors) = monitors.await {
                    cx.update(|cx| cx.set_global(WorkAreas(monitors.areas(cx))));
                }
            })));
        })
        .detach();
    }
}

pub(super) fn areas(cx: &App) -> Option<&[Screen]> {
    let areas = &cx.try_global::<WorkAreas>()?.0;
    (!areas.is_empty()).then_some(areas)
}

pub(super) fn for_window<'a>(window: &Window, cx: &'a App) -> Option<&'a Screen> {
    let screens = areas(cx)?;
    if cx.compositor_name() == "Wayland" {
        let display = window.display(cx)?;
        return screens.iter().find(|screen| screen.id == display.id());
    }
    let bounds = window.window_bounds().get_bounds();
    screens
        .iter()
        .find(|screen| screen.work_area.contains(&bounds.center()))
        .or_else(|| screens.iter().find(|screen| screen.work_area.contains(&bounds.origin)))
}
