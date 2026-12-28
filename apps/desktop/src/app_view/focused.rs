//! A document window can gain workspace chrome without replacing its content.
use super::*;
use desktop_common::sticky_windows;
use desktop_common::window_chrome::{FOCUSED_HEADER_HEIGHT, apply_drag_strip};
use desktop_common::window_state::{MIN_HEIGHT, MIN_WIDTH};

pub(super) struct FocusedChrome {
    pub(super) supports_topmost: bool,
    title: SharedString,
}

impl FocusedChrome {
    pub(super) fn new(window: &Window) -> Self {
        Self {
            supports_topmost: sticky_windows::supports_topmost(window),
            title: SharedString::default(),
        }
    }
}

impl AppView {
    pub(crate) fn window_title(&self, cx: &App) -> SharedString {
        if self.section == Section::Tasks {
            self.todo.read(cx).window_title(cx)
        } else {
            self.section.title(i18n::t(cx))
        }
    }

    pub(super) fn selected_window_target(&self, window: &Window, cx: &App) -> Option<FocusedTarget> {
        match self.section {
            Section::Tasks => self.todo.read(cx).selected_window_target(window, cx),
            Section::Calendar => Some(self.calendar.read(cx).window_target()),
            Section::Pomodoro => Some(FocusedTarget::Focus),
            Section::Matrix => self.matrix.read(cx).selected_task().map(FocusedTarget::Task),
            Section::Horizons => self.horizons.read(cx).selected_task().map(FocusedTarget::Task),
            _ => None,
        }
    }

    pub(crate) fn toggle_topmost(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.focused.as_ref().is_some_and(|chrome| chrome.supports_topmost) {
            self.always_on_top = !self.always_on_top;
            sticky_windows::set_topmost(window, self.always_on_top);
            cx.notify();
        }
    }

    pub(super) fn expand_to_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused.take().is_none() {
            return;
        }
        WindowRegistry::expand(self.window_handle, cx);
        let topmost = crate::tray::TrayPrefs::current(&self.store, cx).always_on_top;
        if self.always_on_top != topmost {
            self.always_on_top = topmost;
            sticky_windows::set_topmost(window, topmost);
        }
        window.set_window_title("Fern");
        let size = window.viewport_size();
        if !window.is_maximized() && !window.is_fullscreen() && (size.width < px(MIN_WIDTH) || size.height < px(MIN_HEIGHT)) {
            window.resize(gpui::size(size.width.max(px(MIN_WIDTH)), size.height.max(px(MIN_HEIGHT))));
        }
        self.todo.update(cx, |todo, cx| todo.expand_to_workspace(window, cx));
        self.sync_active_section(cx);
        window.refresh();
        cx.notify();
    }

    pub(super) fn focused_header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.focused.as_ref()?;
        let title = self.window_title(cx);
        let chrome = self.focused.as_mut()?;
        if title != chrome.title {
            window.set_window_title(&format!("{title} — Fern"));
            chrome.title = title.clone();
        }
        let (icon, caption) = self.todo.read(cx).focused_caption(cx).unwrap_or_else(|| (self.section.icon(), title));
        let strings = i18n::t(cx);
        let (left, right) = title_bar::caption_buttons(None, window, cx);
        let strip = div().id("focused-drag").flex().items_center().h_full().flex_1().min_w_0().px_3().gap_2()
            .when(cfg!(target_os = "macos") && !window.is_fullscreen(), |el| {
                el.pl(px(desktop_common::layout::SIDEBAR_WIDTH + 6.))
            })
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Accent))
            .child(div().min_w_0().flex_1().child(Label::new(caption).weight(gpui::FontWeight::SEMIBOLD).truncate()));
        let strip = strip.when(!window.is_fullscreen(), |strip| {
            apply_drag_strip(strip, |this: &mut AppView| &mut this.window_drag, window, cx)
        });
        Some(h_flex().debug_selector(|| "focused-header".to_owned())
            .w_full().flex_none().h(FOCUSED_HEADER_HEIGHT)
            .border_b_1().border_color(cx.theme().colors().border)
            .children(left)
            .child(strip)
            .when(chrome.supports_topmost, |el| {
                el.child(div().debug_selector(|| "focused-pin".to_owned()).child(
                    IconButton::new("focused-pin", if self.always_on_top { IconName::PinOff } else { IconName::Pin })
                        .toggle_state(self.always_on_top)
                        .aria_label(strings.tray_always_on_top)
                        .tip(strings.tray_always_on_top, ui::TipSide::Below)
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_topmost(window, cx))),
                ))
            })
            .child(div().mx_1().debug_selector(|| "focused-expand".to_owned()).child(
                IconButton::new("focused-expand", IconName::SquareArrowOutUpRight)
                    .aria_label(strings.expand_to_workspace)
                    .tip(strings.expand_to_workspace, ui::TipSide::Below)
                    .on_click(cx.listener(|this, _, window, cx| this.expand_to_workspace(window, cx))),
            ))
            .children(right)
            .into_any_element())
    }
}
