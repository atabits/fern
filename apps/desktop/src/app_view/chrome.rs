use desktop_common::plugin_bus::PluginBus;
use desktop_common::window_requests::WindowMenu;
use fern_core::RailItemId;
use ui::popover;
use ui::prelude::*;

use crate::i18n;
use crate::settings_window;
use crate::sidebar::{self, Section};
use crate::window_router::WindowRouter;

use super::AppView;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowItem {
    Document(gpui::WindowId),
    BringAll,
}

pub(super) struct WindowSwitcher {
    selected: WindowItem,
    scroll: gpui::ScrollHandle,
}

pub(super) fn reorder_visible_rail_items(
    original: &[RailItemId],
    visible: &[RailItemId],
    from: usize,
    to: usize,
) -> Vec<RailItemId> {
    if from >= visible.len() || to >= visible.len() || from == to {
        return original.to_vec();
    }
    let mut base = original.to_vec();
    for item in visible {
        if !base.contains(item) {
            base.push(item.clone());
        }
    }
    let mut reordered_visible = visible.to_vec();
    let moved = reordered_visible.remove(from);
    reordered_visible.insert(to, moved);
    let mut next_visible = reordered_visible.into_iter();
    base.into_iter()
        .map(|item| {
            if visible.contains(&item) {
                next_visible.next().unwrap_or(item)
            } else {
                item
            }
        })
        .collect()
}

impl AppView {
    pub(super) fn start_rail_drag(&mut self, section: Section, cx: &mut Context<Self>) {
        self.rail_drag_origin = Some(self.rail_items.clone());
        self.dragging_rail = Some(section);
        self.nav_hovered = None;
        cx.notify();
    }

    pub(super) fn cancel_rail_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dragging_rail.take().is_some() {
            cx.stop_active_drag(window);
            if let Some(origin) = self.rail_drag_origin.take() {
                self.rail_items = origin;
            }
            self.nav_hovered = None;
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn finish_rail_drag_up(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != gpui::MouseButton::Left || self.dragging_rail.take().is_none() {
            return;
        }
        cx.stop_active_drag(window);
        let origin = self.rail_drag_origin.take();
        if origin.as_ref() != Some(&self.rail_items) {
            let items = self.rail_items.clone();
            if let Ok(prefs) = self.store.update_preferences(|p| p.set_rail_items(items)) {
                self.rail_items = prefs.rail_items.clone();
                cx.global_mut::<crate::runtime::AppRuntime>().preferences = prefs;
                desktop_common::data_version::data_changed_scoped(
                    cx.entity_id(), desktop_common::data_version::DataScope::PREFS, cx,
                );
            }
        }
        self.nav_hovered = None;
        cx.notify();
    }

    pub(super) fn move_rail_drag(
        &mut self,
        event: &gpui::DragMoveEvent<sidebar::DraggedRailItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).item.clone();
        if self.dragging_rail.is_none() {
            self.rail_drag_origin = Some(self.rail_items.clone());
        }
        let Some(dragged_section) = Section::try_from_rail_item(&dragged) else {
            self.cancel_rail_drag(window, cx);
            return;
        };
        self.dragging_rail = Some(dragged_section);
        let plugin_views = cx
            .try_global::<PluginBus>()
            .map(|bus| bus.sidebar_views.clone())
            .unwrap_or_default();
        let visible = sidebar::visible_rail_items(&self.rail_items, self.features, &plugin_views);
        let Some(slot) = sidebar::rail_slot_at(&self.rail_scroll, visible.len(), event.event.position.y) else {
            self.cancel_rail_drag(window, cx);
            return;
        };
        let Some(current) = visible.iter().position(|item| item == &dragged) else {
            self.cancel_rail_drag(window, cx);
            return;
        };
        if current != slot {
            self.rail_items = reorder_visible_rail_items(&self.rail_items, &visible, current, slot);
            self.nav_hovered = None;
            cx.notify();
        }
    }

    pub(super) fn set_account_menu(&mut self, open: bool, cx: &mut Context<Self>) {
        self.account_menu_open = open;
        self.window_switcher = None;
        cx.notify();
    }

    pub(crate) fn window_menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(switcher) = self.window_switcher.as_mut().filter(|_| self.account_menu_open) else {
            return false;
        };
        let menu = cx.global::<WindowMenu>();
        let count = menu.items.len() + usize::from(menu.bring_all);
        if count == 0 {
            return false;
        }
        // Track the highlighted window by id. Closing a neighbor must
        // never change which document will receive an Enter keystroke.
        let index = menu.items.iter().position(|item| switcher.selected == WindowItem::Document(item.id))
            .or_else(|| (switcher.selected == WindowItem::BringAll && menu.bring_all).then_some(menu.items.len()));
        let next = match key {
            "left" | "escape" => {
                self.set_account_menu(key == "left", cx);
                return true;
            }
            "enter" => {
                if index.is_some() {
                    match switcher.selected {
                        WindowItem::Document(id) => crate::window_menu::activate(id, cx),
                        WindowItem::BringAll => crate::window_menu::bring_all(cx),
                    }
                }
                self.set_account_menu(false, cx);
                return true;
            }
            "up" => (index.unwrap_or(0) + count - 1) % count,
            "down" => (index.unwrap_or(count - 1) + 1) % count,
            _ => return false,
        };
        switcher.selected = menu.items.get(next).map_or(WindowItem::BringAll, |item| WindowItem::Document(item.id));
        switcher.scroll.scroll_to_item(next);
        cx.notify();
        true
    }

    pub(super) fn render_rail_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (target, at) = self.rail_menu?;
        let menu = popover(cx)
            .debug_selector(|| "rail-window-menu".to_owned())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.rail_menu = None;
                cx.notify();
            }))
            .child(ListItem::new("rail-open-window")
                .start_slot(Icon::new(IconName::SquareArrowOutUpRight))
                .child(Label::new(i18n::t(cx).open_in_new_window))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rail_menu = None;
                    target.open(cx);
                    cx.notify();
                })))
            .into_any_element();
        Some(task_ui::task_menu::place(at, menu))
    }

    fn render_window_menu(&self, switcher: &WindowSwitcher, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let menu = cx.global::<WindowMenu>();
        let items = v_flex().id("window-menu-list").w_full()
        .children(menu.items.iter().enumerate().map(|(index, item)| {
            let id = item.id;
            div().flex_none().debug_selector(move || format!("window-choice-{index}")).child(
                ListItem::new(("window-choice", id.as_u64()))
                    .toggle_state(switcher.selected == WindowItem::Document(id))
                    .child(div().min_w_0().flex_1().child(Label::new(item.label.clone()).truncate()))
                    .when(menu.active == Some(id), |item| {
                        item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_account_menu(false, cx);
                        crate::window_menu::activate(id, cx);
                    })),
            )
        }))
        .when(menu.bring_all, |items| {
            items.child(v_flex().flex_none()
                .child(div().my_1().child(Divider::horizontal()))
                .child(ListItem::new("bring-all")
                    .toggle_state(switcher.selected == WindowItem::BringAll)
                    .start_slot(Icon::new(IconName::Layers).color(Color::Icon))
                    .child(Label::new(strings.bring_all_to_front).truncate())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_account_menu(false, cx);
                        crate::window_menu::bring_all(cx);
                    }))))
        });
        let height = (ui::PopoverAttachment::available_size(window).height - px(56.)).max(px(32.));
        popover(cx)
            .child(ListItem::new("windows-back")
                .start_slot(Icon::new(IconName::ChevronLeft).color(Color::Icon))
                .child(Label::new(strings.window_menu))
                .on_click(cx.listener(|this, _, _, cx| this.set_account_menu(true, cx))))
            .child(div().my_1().child(Divider::horizontal()))
            .child(ui::v_scroll("window-menu-scroll", items).track_scroll(&switcher.scroll).max_h(height).compact())
            .id("window-menu-popover")
            .w(px(288.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.set_account_menu(false, cx)))
            .into_any_element()
    }

    pub(super) fn render_account_menu(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let multiple = cx.global::<WindowMenu>().items.len() > 1;
        if multiple && let Some(switcher) = &self.window_switcher {
            return self.render_window_menu(switcher, window, cx);
        }
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let status = theme.status();
        let topmost = self.always_on_top;
        let fullscreen = window.is_fullscreen();
        let cloud = cx
            .try_global::<desktop_common::sync::LiveCloudSnapshot>()
            .map(|g| g.0.clone())
            .filter(|s| s.signed_in);
        popover(cx)
            .id("account-menu-popover")
            .min_w(px(224.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.set_account_menu(false, cx)))
            .when_some(cloud, |menu, snap| {
                let title = if snap.display_name.trim().is_empty() {
                    snap.email.clone()
                } else {
                    snap.display_name.clone()
                };
                let rt_color = match snap.realtime {
                    desktop_common::sync::RealtimeStatus::Live => status.success,
                    desktop_common::sync::RealtimeStatus::Connecting => status.warning,
                    desktop_common::sync::RealtimeStatus::Disconnected => colors.text_muted,
                    desktop_common::sync::RealtimeStatus::SessionExpired => status.error,
                };
                menu.child(
                    v_flex()
                        .px_3()
                        .py_2()
                        .gap_1()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .size(px(8.))
                                        .rounded_full()
                                        .flex_none()
                                        .bg(rt_color),
                                )
                                .child(
                                    Label::new(title)
                                        .size(LabelSize::Small)
                                        .weight(gpui::FontWeight::SEMIBOLD)
                                        .truncate(),
                                ),
                        )
                        .child(
                            Label::new(snap.email)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted)
                                .truncate(),
                        )
                        .child(Chip::new(strings.cloud_e2ee_badge, status.success)),
                )
                .child(
                    ListItem::new("account-cloud-sync-now")
                        .start_slot(Icon::new(IconName::RefreshCw).color(Color::Icon))
                        .child(Label::new(if crate::sync_loop::SyncController::cloud_needs_sign_in(cx) {
                            strings.cloud_sign_in_again
                        } else {
                            strings.cloud_sync_now
                        }))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.account_menu_open = false;
                            this.sync_or_sign_in(window, cx);
                        })),
                )
                .child(
                    ListItem::new("account-cloud-manage")
                        .start_slot(Icon::new(IconName::User).color(Color::Accent))
                        .child(Label::new(strings.cloud_manage_account))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings_page(settings_window::Page::Cloud, window, cx);
                        })),
                )
                .child(div().my_1().child(Divider::horizontal()))
            })
            .child(
                ListItem::new("account-new-window")
                    .start_slot(Icon::new(IconName::SquareArrowOutUpRight).color(Color::Icon))
                    .child(Label::new(strings.new_window))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_account_menu(false, cx);
                        WindowRouter::request(None, cx);
                    })),
            )
            .when(multiple, |menu| {
                menu.child(div().debug_selector(|| "account-windows".to_owned()).child(
                    ListItem::new("account-windows")
                        .start_slot(Icon::new(IconName::Layers).color(Color::Icon))
                        .child(Label::new(strings.window_menu))
                        .end_slot(Icon::new(IconName::ChevronRight).size(IconSize::Small).color(Color::Muted))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let id = this.window_handle.window_id();
                            let scroll = gpui::ScrollHandle::new();
                            if let Some(index) = cx.global::<WindowMenu>().items.iter().position(|item| item.id == id) {
                                scroll.scroll_to_item(index);
                            }
                            this.window_switcher = Some(WindowSwitcher { selected: WindowItem::Document(id), scroll });
                            cx.notify();
                        })),
                ))
            })
            .child(
                ListItem::new("account-settings")
                    .start_slot(Icon::new(IconName::Settings).color(Color::Icon))
                    .child(Label::new(strings.settings))
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(None, window, cx))),
            )
            .child(
                ListItem::new("account-statistics")
                    .start_slot(Icon::new(IconName::ChartNoAxesColumn).color(Color::Icon))
                    .child(Label::new(strings.statistics))
                    .on_click(cx.listener(|this, _, window, cx| this.open_statistics(window, cx))),
            )
            .child(
                ListItem::new("account-shortcuts")
                    .start_slot(Icon::new(IconName::Keyboard).color(Color::Icon))
                    .child(Label::new(strings.shortcuts))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings_page(settings_window::Page::Shortcuts, window, cx);
                    })),
            )
            .child(div().my_1().child(Divider::horizontal()))
            .child(
                ListItem::new("account-fullscreen")
                    .start_slot(Icon::new(if fullscreen { IconName::WindowRestore } else { IconName::WindowMaximize }).color(if fullscreen { Color::Accent } else { Color::Icon }))
                    .child(Label::new(strings.fullscreen).color(if fullscreen { Color::Accent } else { Color::Default }))
                    .when(fullscreen, |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.account_menu_open = false;
                        this.toggle_fullscreen(&crate::actions::ToggleFullscreen, window, cx);
                    })),
            )
            .when(!desktop_common::is_wayland_session(), |menu| {
                menu.child(
                    ListItem::new("account-always-on-top")
                        .start_slot(Icon::new(if topmost { IconName::PinOff } else { IconName::Pin }).color(if topmost { Color::Accent } else { Color::Icon }))
                        .child(Label::new(strings.tray_always_on_top).color(if topmost { Color::Accent } else { Color::Default }))
                        .when(topmost, |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.account_menu_open = false;
                            if let Err(err) = crate::tray::set_always_on_top(&this.store, !topmost, cx) {
                                desktop_common::logging::log_error("tray", format!("failed to toggle always_on_top: {err:#}"));
                            }
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_update_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notes = self.update_notice.as_ref()?;
        let strings = i18n::t(cx);
        let message = strings.update_installed.replace("{version}", &notes.version);
        Some(
            popover(cx)
                .id("update-notice")
                .debug_selector(|| "update-notice".to_owned())
                .w(px(296.))
                .p_2()
                .gap_1()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    h_flex().items_start().gap_2()
                        .child(div().flex_none().pl_1().pt(px(5.)).child(
                            Icon::new(IconName::CircleCheck).size(IconSize::Small).color(Color::Accent),
                        ))
                        .child(div().flex_1().min_w_0().pt_1().line_height(px(20.)).child(
                            Label::new(message).weight(gpui::FontWeight::MEDIUM),
                        ))
                        .child(
                            div()
                                .debug_selector(|| "dismiss-update-notice".to_owned())
                                .child(
                                    IconButton::new("dismiss-update-notice", IconName::X)
                                        .icon_size(IconSize::Small)
                                        .icon_color(Color::Muted)
                                        .tooltip(Tooltip::text(strings.close))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.update_notice = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    h_flex().pl(px(26.)).pb_1().child(
                        div()
                            .debug_selector(|| "updated-whats-new".to_owned())
                            .child(
                                Button::new("updated-whats-new", strings.whats_new)
                                    .variant(ButtonVariant::Secondary)
                                    .size(ButtonSize::Sm)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(notes) = this.update_notice.take() {
                                            this.open_settings(Some(notes), window, cx);
                                        }
                                    })),
                            ),
                    ),
                )
                .into_any_element(),
        )
    }
}
