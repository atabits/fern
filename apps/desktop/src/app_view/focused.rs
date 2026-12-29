//! A document window can gain workspace chrome without replacing its content.
use super::*;
use desktop_common::sticky_windows;
use desktop_common::window_chrome::{FOCUSED_HEADER_HEIGHT, apply_drag_strip};
use desktop_common::window_state::{MIN_HEIGHT, MIN_WIDTH};

pub(super) struct FocusedChrome {
    pub(super) supports_topmost: bool,
}

impl FocusedChrome {
    pub(super) fn new(window: &Window) -> Self {
        Self {
            supports_topmost: sticky_windows::supports_topmost(window),
        }
    }
}

impl AppView {
    pub(crate) fn window_title(&self, cx: &App) -> SharedString {
        let strings = i18n::t(cx);
        let title = if self.statistics_open {
            strings.statistics.into()
        } else if self.section == Section::Tasks {
            self.todo.read(cx).window_title(cx)
        } else if let Section::Plugin { plugin_id, view_id } = &self.section
            && let Some(view) = PluginBus::global(cx).and_then(|bus| {
                bus.sidebar_views.iter().find(|v| v.plugin_id == *plugin_id && v.view_id == *view_id)
            })
        {
            view.title.clone().into()
        } else {
            self.section.title(strings)
        };
        // A task title can contain multiple lines. Native menu labels and
        // window titles must stay on one line and free of embedded NULs.
        let text = title.trim();
        if text.is_empty() {
            return self.section.title(strings);
        }
        if let Some((end, _)) = text.char_indices().nth(120) {
            return format!("{}…", text[..end].replace(char::is_control, " ")).into();
        }
        if text.len() != title.len() || text.contains(char::is_control) {
            return text.replace(char::is_control, " ").into();
        }
        title
    }

    pub(super) fn sync_window_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.window_title(cx);
        let named = self.focused.is_some() || WindowRegistry::multiple(cx);
        if self.document_title != title || self.named_window != named {
            if named {
                window.set_window_title(&format!("{title} — Fern"));
            } else if self.named_window {
                window.set_window_title("Fern");
            }
            self.named_window = named;
            self.document_title = title;
            cx.defer(crate::window_menu::refresh);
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
            SessionRestore::schedule(cx);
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
        let chrome = self.focused.as_ref()?;
        let title = self.document_title.clone();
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
