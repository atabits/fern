use std::sync::Arc;

use fern_core::{ThemeMode, ThemeSelection};
use gpui::{FontWeight, SharedString};
use theme::{Theme, ThemeRegistry};
use ui::prelude::*;

use desktop_common::i18n;
use desktop_common::zoom::{LEVELS, UiZoom};
use desktop_common::user_themes::{
    self, TemporaryTheme, apply_theme, clear_temporary, remembered, set_temporary, system_dark,
};

use super::{ActiveConfirm, ROW_HEIGHT, SettingsWindow};

fn night_swatches(
    night: &Theme,
    show_tooltips: bool,
    pick: impl Fn(Arc<Theme>, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> ui::HorizontalStack {
    let colors = cx.theme().colors();
    let registry = ThemeRegistry::global(cx);
    let dark_names = i18n::t(cx).dark_theme_names;
    let bundled = registry
        .bundled_dark()
        .iter()
        .enumerate()
        .map(|(idx, theme)| {
            let name = if theme.is_custom() {
                SharedString::from(theme.name().to_owned())
            } else {
                SharedString::from(
                    dark_names
                        .get(idx)
                        .copied()
                        .unwrap_or_else(|| theme.name())
                        .to_owned(),
                )
            };
            (theme.clone(), name)
        });
    let custom = registry.custom_dark().iter().map(|theme| {
        let name = SharedString::from(theme.name().to_owned());
        (theme.clone(), name)
    });

    h_flex()
        .flex_wrap()
        .gap_2()
        .children(bundled.chain(custom).map(|(theme, name)| {
            let selected = theme.id() == night.id();
            let click_pick = pick.clone();
            let key_pick = pick.clone();
            let key_theme = theme.clone();
            let id = SharedString::from(format!("night-swatch-{}", theme.id()));
            div()
                .id(id)
                .tab_index(0)
                .aria_label(name.clone())
                .role(gpui::Role::RadioButton)
                .aria_toggled(selected.into())
                .size(px(30.))
                .flex_none()
                .rounded_full()
                .border_2()
                .p(px(2.))
                .border_color(if selected {
                    theme.swatch_color()
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .hover(|s| s.bg(colors.element_hover))
                .focus_visible(|s| s.border_color(colors.text))
                .when(show_tooltips, |el| el.tooltip(Tooltip::text(name)))
                .child(div().size_full().rounded_full().bg(theme.swatch()))
                .on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
                    let key = event.keystroke.key.as_str();
                    let m = &event.keystroke.modifiers;
                    if !m.control && !m.alt && !m.platform && !m.shift && matches!(key, "enter" | "space") {
                        cx.stop_propagation();
                        key_pick(key_theme.clone(), window, cx);
                    }
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    click_pick(theme.clone(), window, cx)
                })
        }))
}

impl SettingsWindow {
    fn save_theme(
        &mut self,
        selection: ThemeSelection,
        temporary: Option<TemporaryTheme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.store.save_theme_selection(&selection) {
            self.themes.save_error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.preferences.theme = selection;
        if let Some(choice) = temporary {
            set_temporary(choice, cx);
        } else {
            clear_temporary(cx);
        }
        apply_theme(&self.preferences.theme, window, cx);
        cx.notify();
    }

    fn pick_theme(&mut self, theme: Arc<Theme>, window: &mut Window, cx: &mut Context<Self>) {
        if cx.theme().id() == theme.id() {
            return;
        }
        let system_dark = system_dark(window);
        if self.preferences.theme.mode == ThemeMode::System
            && theme.is_dark() != system_dark
            && cx.theme().is_dark() == system_dark
        {
            self.confirm = Some(ActiveConfirm::SwitchTheme(theme));
            cx.notify();
        } else {
            self.use_theme(theme, false, window, cx);
        }
    }

    pub(super) fn confirm_theme_switch(
        &mut self,
        always: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ActiveConfirm::SwitchTheme(theme)) = self.confirm.take() {
            self.use_theme(theme, always, window, cx);
        }
    }

    pub(super) fn render_theme_save_error(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let error = self.themes.save_error.as_ref()?;
        let strings = i18n::t(cx);
        let colors = cx.theme().colors();
        Some(
            div()
                .absolute()
                .inset_0()
                .when(cfg!(test), |el| el.debug_selector(|| "theme-save-error".to_owned()))
                .child(
                    Modal::new("theme-save-error-modal")
                        .width(px(380.))
                        .on_dismiss(cx.listener(|this, _, _, cx| {
                            this.themes.save_error = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.text)
                                .child(strings.theme_save_failed),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_size(LabelSize::Small.pixels())
                                .line_height(px(18.))
                                .text_color(colors.text_muted)
                                .child(error.clone()),
                        )
                        .child(
                            h_flex().w_full().pt_1().justify_end().child(
                                Button::new("theme-save-error-ok", strings.ok)
                                    .variant(ButtonVariant::Primary)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.themes.save_error = None;
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn use_theme(
        &mut self,
        theme: Arc<Theme>,
        fixed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut selection = self.preferences.theme.clone();
        let dark = theme.is_dark();
        let system_dark = system_dark(window);
        if !fixed && selection.mode == ThemeMode::System && dark != system_dark {
            // "Just this time" leaves the saved opposite-appearance palette intact.
            set_temporary(
                TemporaryTheme {
                    system_dark,
                    dark,
                    theme_id: theme.id_shared(),
                },
                cx,
            );
            apply_theme(&self.preferences.theme, window, cx);
            cx.notify();
            return;
        }
        if dark {
            selection.dark = Some(theme.id().into());
        } else {
            selection.light = Some(theme.id().into());
        }
        if fixed || selection.mode != ThemeMode::System {
            selection.mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
        }
        self.save_theme(selection, None, window, cx);
    }

    fn toggle_system_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut selection = self.preferences.theme.clone();
        selection.mode = match selection.mode {
            ThemeMode::Light | ThemeMode::Dark => ThemeMode::System,
            ThemeMode::System => {
                let active = cx.theme();
                if active.is_dark() {
                    selection.dark = Some(active.id().into());
                    ThemeMode::Dark
                } else {
                    selection.light = Some(active.id().into());
                    ThemeMode::Light
                }
            }
        };
        self.save_theme(selection, None, window, cx);
    }

    fn pick_night_theme(&mut self, theme: Arc<Theme>, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.theme.mode == ThemeMode::System
            && !system_dark(window)
            && cx.theme().is_light()
        {
            let mut selection = self.preferences.theme.clone();
            selection.dark = Some(theme.id().into());
            self.save_theme(selection, None, window, cx);
        } else {
            self.use_theme(theme, false, window, cx);
        }
    }

    fn toggle_animations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update(window, cx, |p| p.animations = !p.animations);
    }

    fn zoom_controls(&self, cx: &Context<Self>) -> impl IntoElement {
        let title = i18n::t(cx).interface_scale;
        let current = UiZoom::current(cx);
        let colors = cx.theme().colors();
        h_flex()
            .min_h(px(ROW_HEIGHT))
            .px_4()
            .py_2()
            .gap_2()
            .flex_wrap()
            .justify_between()
            .child(Label::new(title))
            .child(
                h_flex().min_w_0().max_w_full().flex_wrap().gap_1().children(LEVELS.map(|level| {
                    let selected = level == current;
                    let label = format!("{level}%");
                    div()
                        .id(("zoom-level", u64::from(level)))
                        .debug_selector(move || format!("settings-zoom-{level}"))
                        .tab_index(0)
                        .role(gpui::Role::RadioButton)
                        .aria_toggled(selected.into())
                        .aria_label(SharedString::from(format!("{title} {label}")))
                        .flex_none()
                        .rounded(px(6.))
                        .px_2()
                        .py_1()
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .cursor_pointer()
                        .when(selected, |el| el.bg(colors.element_selected))
                        .hover(|style| style.bg(colors.element_hover))
                        .focus_visible(|style| style.border_color(colors.accent))
                        .child(Label::new(label).color(if selected { Color::Accent } else { Color::Default }))
                        .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                            if event.keystroke.modifiers == gpui::Modifiers::default()
                                && matches!(event.keystroke.key.as_str(), "enter" | "space")
                            {
                                cx.stop_propagation();
                                UiZoom::choose(&this.store, level, cx);
                            }
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| UiZoom::choose(&this.store, level, cx)))
                })),
            )
    }

    fn animation_switch(&self, cx: &Context<Self>) -> impl IntoElement {
        let strings = i18n::t(cx);
        let enabled = self.preferences.animations;
        let reduced = enabled && desktop_common::motion::system_reduced(cx);
        let colors = cx.theme().colors();
        h_flex()
            .id("animations")
            .debug_selector(|| "settings-animations".to_owned())
            .tab_index(0)
            .role(gpui::Role::Switch)
            .aria_label(strings.motion_title)
            .aria_toggled(enabled.into())
            .min_h(px(ROW_HEIGHT))
            .px_4()
            .py_1()
            .gap_2()
            .rounded(px(8.))
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .focus_visible(|s| s.border_color(colors.accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(strings.motion_title))
                    .when(reduced, |row| {
                        row.child(Label::new(strings.motion_reduced_by_system).size(LabelSize::Small).color(Color::Muted))
                    }),
            )
            .child(Switch::new().toggle_state(enabled))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers == gpui::Modifiers::default()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    cx.stop_propagation();
                    if !event.is_held {
                        this.toggle_animations(window, cx);
                    }
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_animations(window, cx)))
    }

    pub(super) fn render_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = i18n::t(cx);
        let registry = ThemeRegistry::global(cx);
        let bundled_light = registry.bundled_light().to_vec();
        let bundled_dark = registry.bundled_dark().to_vec();
        let custom_themes = registry.custom_themes().to_vec();
        let theme_errors: Vec<SharedString> = registry
            .errors()
            .iter()
            .cloned()
            .map(SharedString::from)
            .collect();
        let active = cx.theme().clone();
        let night = if active.is_dark() {
            active.clone()
        } else {
            remembered(&self.preferences.theme, true, cx)
        };
        let follow = self.preferences.theme.mode == ThemeMode::System;
        let colors = active.colors();
        let night_owner = cx.weak_entity();

        let tile = |id: SharedString,
                    theme: Arc<Theme>,
                    label: SharedString,
                    selected: bool,
                    tooltip: Option<SharedString>| {
            let debug_id = id.clone();
            let click_theme = theme.clone();
            let key_theme = theme.clone();
            v_flex()
                .id(id)
                .when(cfg!(test), |el| {
                    el.debug_selector(move || format!("theme-tile-{debug_id}"))
                })
                .tab_index(0)
                .role(gpui::Role::RadioButton)
                .aria_toggled(selected.into())
                .aria_label(label.clone())
                .w(px(88.))
                .flex_none()
                .items_center()
                .py_1()
                .gap_1p5()
                .rounded(px(8.))
                .border_1()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .hover(|s| s.bg(colors.ghost_element_hover))
                .focus_visible(|s| s.border_color(colors.accent))
                .when_some(tooltip, |el, text| el.tooltip(Tooltip::text(text)))
                .child(
                    div()
                        .relative()
                        .size(px(52.))
                        .child(
                            div()
                                .size_full()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(colors.border)
                                .bg(theme.swatch()),
                        )
                        .when(selected, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .right(px(-6.))
                                    .bottom(px(-6.))
                                    .size(px(20.))
                                    .rounded_full()
                                    .bg(colors.background)
                                    .p(px(2.))
                                    .child(
                                        div()
                                            .size_full()
                                            .rounded_full()
                                            .bg(colors.accent)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                Icon::new(IconName::Check)
                                                    .size(IconSize::XSmall)
                                                    .color(Color::IconOnAccent),
                                            ),
                                    ),
                            )
                        }),
                )
                .child(
                    div().w_full().overflow_hidden().child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .centered()
                            .truncate()
                            .color(if selected {
                                Color::Default
                            } else {
                                Color::Muted
                            }),
                    ),
                )
                .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    let key = event.keystroke.key.as_str();
                    let m = &event.keystroke.modifiers;
                    if !m.control && !m.alt && !m.platform && !m.shift && matches!(key, "enter" | "space") {
                        cx.stop_propagation();
                        this.pick_theme(key_theme.clone(), window, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick_theme(click_theme.clone(), window, cx)
                }))
        };

        let night_picker = move |cx: &App| {
            let night_owner = night_owner.clone();
            night_swatches(
                &night,
                true,
                move |theme, window, cx| {
                    night_owner
                        .update(cx, |settings, cx| settings.pick_night_theme(theme, window, cx))
                        .ok();
                },
                cx,
            )
        };

        let action_link = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .tab_index(0)
                .px_1p5()
                .py_0p5()
                .rounded(px(4.))
                .border_1()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .hover(|s| s.bg(colors.ghost_element_hover))
                .focus_visible(|s| s.border_color(colors.accent))
                .child(Label::new(label).size(LabelSize::Small).color(Color::Accent))
        };

        let custom_section = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(Label::new(strings.custom_themes).weight(FontWeight::SEMIBOLD))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                action_link("create-theme-template", strings.create_theme_template)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        user_themes::create_and_open_sample_async(
                                            this.store.clone(),
                                            window.window_handle(),
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                action_link("open-themes-folder", strings.open_themes_folder)
                                    .on_click(|_, _, cx| user_themes::open_themes_dir_async(cx)),
                            )
                            .child(
                                action_link("reload-themes", strings.reload_themes)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        user_themes::reload_and_apply_async(
                                            this.store.clone(),
                                            window.window_handle(),
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(if custom_themes.is_empty() {
                div()
                    .rounded(px(8.))
                    .bg(colors.surface_background)
                    .px_4()
                    .py_3()
                    .text_size(px(12.))
                    .text_color(colors.text_muted)
                    .child(strings.custom_themes_hint)
                    .into_any_element()
            } else {
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap_x_1()
                    .gap_y_2()
                    .children(custom_themes.into_iter().map(|theme| {
                        let id = SharedString::from(format!("custom-theme-{}", theme.id()));
                        let selected = active.id() == theme.id();
                        let badge = if theme.is_dark() {
                            strings.theme_dark_badge
                        } else {
                            strings.theme_light_badge
                        };
                        let tooltip = match theme.author() {
                            Some(author) => format!("{} — {author} ({badge})", theme.name()),
                            None => format!("{} ({badge})", theme.name()),
                        };
                        let label = SharedString::from(theme.name().to_owned());
                        tile(id, theme, label, selected, Some(tooltip.into()))
                    }))
                    .into_any_element()
            })
            .when(!theme_errors.is_empty(), |el| {
                let error_color = active.status().error;
                el.child(
                    v_flex()
                        .rounded(px(8.))
                        .bg(colors.surface_background)
                        .border_1()
                        .border_color(error_color.opacity(0.4))
                        .px_4()
                        .py_2()
                        .gap_1()
                        .children(theme_errors.into_iter().map(|err| {
                            div().text_size(px(12.)).text_color(error_color).child(err)
                        })),
                )
            });

        v_flex()
            .gap_4()
            .child(
                v_flex()
                    .rounded(px(8.))
                    .bg(colors.surface_background)
                    .child(
                        h_flex()
                            .id("follow-system")
                            .tab_index(0)
                            .aria_label(strings.follow_system_dark_mode)
                            .role(gpui::Role::Switch)
                            .aria_toggled(follow.into())
                            .min_h(px(ROW_HEIGHT))
                            .px_4()
                            .gap_2()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .cursor_pointer()
                            .focus_visible(|s| s.border_color(colors.accent))
                            .child(div().flex_1().child(Label::new(strings.follow_system_dark_mode)))
                            .child(Switch::new().toggle_state(follow))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_system_theme(window, cx)
                            })),
                    )
                    .when(follow, |el| {
                        el.child(div().px_4().child(Divider::horizontal())).child(
                            h_flex()
                                .min_h(px(ROW_HEIGHT))
                                .px_4()
                                .py_2()
                                .gap_3()
                                .child(div().flex_1().child(Label::new(strings.night_theme)))
                                .child(night_picker(cx)),
                        )
                    })
                    .child(div().px_4().child(Divider::horizontal()))
                    .child(self.zoom_controls(cx))
                    .child(div().px_4().child(Divider::horizontal()))
                    .child(self.animation_switch(cx))
                    .child(div().px_4().child(Divider::horizontal()))
                    .child(self.project_icons_row(cx))
                    .child(div().px_4().child(Divider::horizontal()))
                    .child(self.tab_bar_row(cx)),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(Label::new(strings.color_series).weight(FontWeight::SEMIBOLD))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_start()
                            .gap_x_1()
                            .gap_y_2()
                            .children(bundled_light.into_iter().enumerate().map(|(idx, theme)| {
                                let selected = active.id() == theme.id();
                                let label: SharedString = if theme.is_custom() {
                                    theme.name().to_owned().into()
                                } else {
                                    strings
                                        .light_theme_names
                                        .get(idx)
                                        .copied()
                                        .unwrap_or_else(|| theme.name())
                                        .to_owned()
                                        .into()
                                };
                                tile(theme.id_shared(), theme, label, selected, None)
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(Label::new(strings.dark_theme).weight(FontWeight::SEMIBOLD))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_start()
                            .gap_x_1()
                            .gap_y_2()
                            .children(bundled_dark.into_iter().enumerate().map(|(idx, theme)| {
                                let selected = active.id() == theme.id();
                                let label: SharedString = if theme.is_custom() {
                                    theme.name().to_owned().into()
                                } else {
                                    strings
                                        .dark_theme_names
                                        .get(idx)
                                        .copied()
                                        .unwrap_or_else(|| theme.name())
                                        .to_owned()
                                        .into()
                                };
                                tile(theme.id_shared(), theme, label, selected, None)
                            })),
                    ),
            )
            .child(custom_section)
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use fern_core::{Store, ThemeMode, ThemeSelection};

    use super::*;
    use crate::SettingsHost;

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn zoom_buttons_and_shortcuts_share_one_local_value(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let (_, cursor) = store.changes_since(0).unwrap();
        let initial = store.preferences().unwrap();
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
            UiZoom::load(&store).install(store.clone(), cx);
            assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let mut view = SettingsWindow::new(store.clone(), host, cx);
            view.set_page(super::super::Page::Appearance, cx);
            window.focus(&view.focus_handle, cx);
            view
        });
        cx.simulate_resize(gpui::size(px(720.), px(550.)));
        let button = cx.debug_bounds("settings-zoom-125").expect("zoom in Appearance");
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        cx.update(|_, cx| assert_eq!(UiZoom::current(cx), 125));
        assert_eq!(UiZoom::load(&store).factor(), 1.25);
        for (key, percent) in [
            ("secondary-+", 150), ("secondary-=", 150), ("secondary--", 125),
            ("secondary-0", 100), ("secondary--", 90), ("secondary--", 90),
            ("secondary-=", 100), ("secondary-shift-=", 110), ("secondary-0", 100),
        ] {
            cx.simulate_keystrokes(key);
            cx.update(|_, cx| assert_eq!(UiZoom::current(cx), percent, "{key}"));
        }
        assert_eq!(UiZoom::load(&store).factor(), 1.);
        assert_eq!(store.preferences().unwrap().theme, initial.theme);
        assert!(store.changes_since(cursor).unwrap().0.is_empty());
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn animation_switch_applies_and_saves_without_changing_theme(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
        });
        let store = Rc::new(Store::open_in_memory().unwrap());
        let original = store.preferences().unwrap();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let mut view = SettingsWindow::new(store.clone(), host, cx);
            view.set_page(super::super::Page::Appearance, cx);
            window.focus(&view.focus_handle, cx);
            view
        });
        cx.simulate_resize(gpui::size(px(820.), px(570.)));
        for enabled in [false, true] {
            let switch = cx.debug_bounds("settings-animations").unwrap();
            let page = cx.debug_bounds("settings-page").unwrap();
            assert!(switch.top() >= page.top() && switch.bottom() <= page.bottom());
            cx.simulate_click(switch.center(), gpui::Modifiers::default());
            cx.update(|_, cx| assert_eq!(cx.reduce_motion(), !enabled));
            let saved = store.preferences().unwrap();
            assert_eq!(saved.animations, enabled);
            assert_eq!(saved.theme, original.theme);
        }
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn project_tabs_appearance_menu_preserves_other_preferences(cx: &mut gpui::TestAppContext) {
        use fern_core::TabBarMode;
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
        });
        let store = Rc::new(Store::open_in_memory().unwrap());
        let mut expected = store.preferences().unwrap();
        assert_eq!(expected.tab_bar, TabBarMode::Automatic);
        let (settings, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let mut view = SettingsWindow::new(store.clone(), host, cx);
            view.set_page(super::super::Page::Appearance, cx);
            window.focus(&view.focus_handle, cx);
            view
        });
        cx.simulate_resize(gpui::size(px(840.), px(680.)));
        cx.run_until_parked();
        for (mode, offset) in [(TabBarMode::Always, 0.5), (TabBarMode::Never, 5. / 6.), (TabBarMode::Automatic, 1. / 6.)] {
            let row = cx.debug_bounds("settings-row-TabBar").unwrap();
            cx.simulate_click(gpui::point(row.right() - px(30.), row.center().y), gpui::Modifiers::default());
            cx.run_until_parked();
            let menu = cx.debug_bounds("settings-select-popover-TabBar").unwrap();
            let y = menu.top() + menu.size.height * offset;
            cx.simulate_click(gpui::point(menu.center().x, y), gpui::Modifiers::default());
            cx.run_until_parked();
            expected.tab_bar = mode;
            assert_eq!(store.preferences().unwrap(), expected);
            cx.update(|_, cx| {
                let window = settings.read(cx);
                assert!(window.menu.is_none());
                assert_eq!(window.preferences, expected);
            });
        }
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn project_icons_menu_round_trips_without_changing_other_preferences(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
        });
        let store = Rc::new(Store::open_in_memory().unwrap());
        let mut expected = store.preferences().unwrap();
        let (settings, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let mut view = SettingsWindow::new(store.clone(), host, cx);
            view.set_page(super::super::Page::Appearance, cx);
            window.focus(&view.focus_handle, cx);
            view
        });
        cx.simulate_resize(gpui::size(px(640.), px(400.)));
        cx.run_until_parked();
        for folders in [true, false] {
            let row = cx.debug_bounds("settings-row-ProjectIcons").unwrap();
            let motion = cx.debug_bounds("settings-animations").unwrap();
            assert!(row.top() >= motion.bottom());
            cx.simulate_click(gpui::point(row.right() - px(30.), row.center().y), gpui::Modifiers::default());
            cx.run_until_parked();
            let menu = cx.debug_bounds("settings-select-popover-ProjectIcons").unwrap();
            let y = menu.top() + menu.size.height * if folders { 0.75 } else { 0.25 };
            cx.simulate_click(gpui::point(menu.center().x, y), gpui::Modifiers::default());
            cx.run_until_parked();
            expected.folder_list_icons = folders;
            assert_eq!(store.preferences().unwrap(), expected);
            cx.update(|_, cx| {
                let window = settings.read(cx);
                assert!(window.menu.is_none());
                assert_eq!(window.preferences, expected);
            });
        }
    }

    #[gpui::test]
    fn temporary_override_preserves_saved_palettes_and_locks_on_system_toggle(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(theme::init);
        let store = Rc::new(Store::open_in_memory().unwrap());
        let initial = ThemeSelection {
            mode: ThemeMode::System,
            light: Some("matcha".into()),
            dark: Some("darkcyan".into()),
        };
        store.save_theme_selection(&initial).unwrap();
        let (settings, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let settings = SettingsWindow::new(store.clone(), host, cx);
            apply_theme(&settings.preferences.theme, window, cx);
            settings
        });

        let dark_system = cx.update(|window, _| system_dark(window));
        assert!(!dark_system, "headless test window defaults to light appearance");
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "matcha"));

        let darkpink = cx.update(|_, cx| ThemeRegistry::global(cx).resolve(true, Some("darkpink")));
        cx.update(|window, cx| {
            settings.update(cx, |settings, cx| settings.pick_night_theme(darkpink, window, cx));
        });
        assert_eq!(store.preferences().unwrap().theme.dark.as_deref(), Some("darkpink"));
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "matcha"));

        let darkpurple =
            cx.update(|_, cx| ThemeRegistry::global(cx).resolve(true, Some("darkpurple")));
        cx.update(|window, cx| {
            settings.update(cx, |settings, cx| settings.use_theme(darkpurple, false, window, cx));
        });
        assert_eq!(store.preferences().unwrap().theme.dark.as_deref(), Some("darkpink"));
        assert_eq!(store.preferences().unwrap().theme.mode, ThemeMode::System);
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "darkpurple"));

        let darkgreen =
            cx.update(|_, cx| ThemeRegistry::global(cx).resolve(true, Some("darkgreen")));
        cx.update(|window, cx| {
            settings.update(cx, |settings, cx| settings.pick_theme(darkgreen, window, cx));
        });
        assert_eq!(store.preferences().unwrap().theme.dark.as_deref(), Some("darkpink"));
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "darkgreen"));

        cx.update(|window, cx| {
            settings.update(cx, |settings, cx| settings.toggle_system_theme(window, cx));
        });
        let saved = store.preferences().unwrap().theme;
        assert_eq!(saved.mode, ThemeMode::Dark);
        assert_eq!(saved.dark.as_deref(), Some("darkgreen"));
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "darkgreen"));

        cx.update(|window, cx| {
            settings.update(cx, |settings, cx| settings.toggle_system_theme(window, cx));
        });
        assert_eq!(store.preferences().unwrap().theme.mode, ThemeMode::System);
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "matcha"));
    }

    #[gpui::test]
    fn custom_theme_selection_live_reload_and_fallback(cx: &mut gpui::TestAppContext) {
        cx.update(theme::init);
        let v1_json = r##"{
            "name": "Ocean",
            "themes": [
                {
                    "id": "ocean",
                    "name": "Ocean",
                    "appearance": "dark",
                    "style": { "background": "#0f172a", "accent": "#38bdf8" }
                }
            ]
        }"##;
        let (themes_v1, warnings) = theme::load_theme_family_from_str(v1_json).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        cx.update(|cx| theme::reload_user_themes(themes_v1, Vec::new(), cx));

        let store = Rc::new(Store::open_in_memory().unwrap());
        let (settings, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let settings = SettingsWindow::new(store.clone(), host, cx);
            apply_theme(&settings.preferences.theme, window, cx);
            settings
        });

        let ocean = cx.update(|_, cx| ThemeRegistry::global(cx).resolve(true, Some("ocean")));
        cx.update(|window, cx| {
            settings.update(cx, |settings, cx| settings.use_theme(ocean, true, window, cx));
        });
        assert_eq!(store.preferences().unwrap().theme.mode, ThemeMode::Dark);
        assert_eq!(store.preferences().unwrap().theme.dark.as_deref(), Some("ocean"));
        cx.update(|_, cx| {
            assert_eq!(cx.theme().id(), "ocean");
            assert_eq!(cx.theme().colors().accent, theme::try_parse_color("#38bdf8").unwrap());
        });

        let v2_json = r##"{
            "name": "Ocean",
            "themes": [
                {
                    "id": "ocean",
                    "name": "Ocean",
                    "appearance": "dark",
                    "style": { "background": "#0f172a", "accent": "#f97316" }
                }
            ]
        }"##;
        let (themes_v2, warnings) = theme::load_theme_family_from_str(v2_json).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        cx.update(|window, cx| {
            theme::reload_user_themes(themes_v2, Vec::new(), cx);
            apply_theme(&store.preferences().unwrap().theme, window, cx);
        });
        cx.update(|_, cx| {
            assert_eq!(cx.theme().id(), "ocean");
            assert_eq!(cx.theme().colors().accent, theme::try_parse_color("#f97316").unwrap());
        });

        cx.update(|window, cx| {
            theme::reload_user_themes(Vec::new(), Vec::new(), cx);
            apply_theme(&store.preferences().unwrap().theme, window, cx);
        });
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "night"));
    }

    #[gpui::test]
    fn switching_dark_preset_in_system_mode_uses_confirm_dialog_and_renders_inline_dark_tiles(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            theme::init(cx);
            assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        });
        let store = Rc::new(Store::open_in_memory().unwrap());
        let initial = ThemeSelection {
            mode: ThemeMode::System,
            light: Some("matcha".into()),
            dark: Some("darkcyan".into()),
        };
        store.save_theme_selection(&initial).unwrap();
        let (settings, cx) = cx.add_window_view(|window, cx| {
            let host = SettingsHost::noop(cx);
            let mut settings = SettingsWindow::new(store.clone(), host, cx);
            apply_theme(&settings.preferences.theme, window, cx);
            settings.set_page(super::super::Page::Appearance, cx);
            window.focus(&settings.focus_handle, cx);
            settings
        });
        cx.simulate_resize(gpui::size(px(900.), px(780.)));
        cx.run_until_parked();

        for id in ["night", "darkcyan", "darkgreen", "darkyellow", "darkpink", "darkpurple"] {
            let sel: &'static str = Box::leak(format!("theme-tile-{id}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "missing inline dark tile {sel}");
        }

        let purple_tile = cx.debug_bounds("theme-tile-darkpurple").unwrap().center();
        cx.simulate_click(purple_tile, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-switch-theme").is_some());
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "matcha"));

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-switch-theme").is_none());
        cx.update(|_, cx| {
            assert!(!settings.read(cx).is_closing());
            assert_eq!(cx.theme().id(), "matcha");
        });

        let purple_tile = cx.debug_bounds("theme-tile-darkpurple").unwrap().center();
        cx.simulate_click(purple_tile, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-switch-theme").is_some());
        cx.update(|window, cx| {
            settings.update(cx, |s, cx| s.confirm_theme_switch(false, window, cx));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-switch-theme").is_none());
        assert_eq!(store.preferences().unwrap().theme.mode, ThemeMode::System);
        assert_eq!(store.preferences().unwrap().theme.dark.as_deref(), Some("darkcyan"));
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "darkpurple"));

        let matcha_tile = cx.debug_bounds("theme-tile-matcha").unwrap().center();
        cx.simulate_click(matcha_tile, gpui::Modifiers::default());
        cx.run_until_parked();
        let green_tile = cx.debug_bounds("theme-tile-darkgreen").unwrap().center();
        cx.simulate_click(green_tile, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-switch-theme").is_some());
        cx.update(|window, cx| {
            settings.update(cx, |s, cx| s.confirm_theme_switch(true, window, cx));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-switch-theme").is_none());
        let saved = store.preferences().unwrap().theme;
        assert_eq!(saved.mode, ThemeMode::Dark);
        assert_eq!(saved.dark.as_deref(), Some("darkgreen"));
        cx.update(|_, cx| assert_eq!(cx.theme().id(), "darkgreen"));
    }
}
