//! Local guidance only. The assistant starts OAuth, and Fern Cloud handles consent.

use std::{cell::Cell, rc::Rc, time::Duration};

use fern_core::cloud::DEFAULT_CLOUD_URL;
use fern_i18n as i18n;
use gpui::{ClipboardItem, FontWeight, ScrollAnchor};
use ui::prelude::*;

use super::{CloudSettingsState, SettingsWindow};

impl CloudSettingsState {
    pub(crate) fn close_mcp_guide(&mut self) {
        self.mcp_expanded = false;
        self.mcp_copy_feedback = None;
    }
}

// GPUI moves keyboard focus without scrolling a containing ScrollHandle. Remember each
// control's actual location so narrow, wrapped translations stay reachable with Tab.
pub(super) struct CloudButton {
    focus: gpui::FocusHandle,
    bounds: Rc<Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
}

impl CloudButton {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            bounds: Rc::new(Cell::new(None)),
        }
    }

    pub(super) fn button(&self, id: &'static str, label: &'static str, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors();
        let bounds = self.bounds.clone();
        div()
            .on_children_prepainted(move |children, _, _| bounds.set(children.first().copied()))
            .id(id)
            .debug_selector(move || id.to_owned())
            .track_focus(&self.focus)
            .role(gpui::Role::Button)
            .aria_label(label)
            .min_w_0()
            .max_w_full()
            .flex_shrink(1.)
            .rounded(px(6.))
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(|s| s.border_color(colors.accent))
            .cursor_pointer()
    }

    fn action(&self, id: &'static str, label: &'static str, icon: IconName, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors();
        self.button(id, label, cx).hover(|s| s.bg(colors.element_hover)).child(
            h_flex()
                .gap_1p5()
                .px_2()
                .min_h(px(26.))
                .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Accent))
                .child(Label::new(label).size(LabelSize::Small).truncate()),
        )
    }
}

impl SettingsWindow {
    pub(crate) fn handle_cloud_key(&self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
            return;
        }
        let controls = [
            &self.cloud.open_account,
            &self.cloud.mcp_guide,
            &self.cloud.mcp_copy,
            &self.cloud.mcp_devices,
        ];
        let focused = |window: &Window| controls.iter().find(|button| button.focus.is_focused(window));
        if !self.focus_handle.is_focused(window) && focused(window).is_none() {
            return;
        }

        let page = self.page_scroll.bounds();
        let mut offset = self.page_scroll.offset();
        if key.key == "tab" {
            if key.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            if let Some(bounds) = focused(window).and_then(|button| button.bounds.get()) {
                let top = page.top() + px(8.);
                let bottom = page.bottom() - px(8.);
                if bounds.top() < top {
                    offset.y += top - bounds.top();
                } else if bounds.bottom() > bottom {
                    offset.y += bottom - bounds.bottom();
                }
            }
        } else if focused(window).is_some() && !key.modifiers.shift {
            offset.y += match key.key.as_str() {
                "up" => px(36.),
                "down" => -px(36.),
                "pageup" => page.size.height - px(36.),
                "pagedown" => px(36.) - page.size.height,
                _ => return,
            };
        } else {
            return;
        }
        if self.page_scroll.offset() != offset {
            self.page_scroll.set_offset(offset);
            window.refresh();
        }
        cx.stop_propagation();
    }

    // The summary and login page show only the scope and disclosure before expansion.
    // Only the account dashboard can link to the existing devices section.
    pub(super) fn render_mcp(&self, devices: Option<ScrollAnchor>, cx: &Context<Self>) -> Div {
        let strings = i18n::t(cx);
        let colors = cx.theme().colors();
        let expanded = self.cloud.mcp_expanded;
        let copied = self.cloud.mcp_copy_feedback.is_some();
        let toggle = self
            .cloud
            .mcp_guide
            .action(
                "cloud-mcp-guide",
                if expanded {
                    strings.hide_details
                } else {
                    strings.cloud_mcp_how
                },
                if expanded {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                },
                cx,
            )
            .aria_expanded(expanded)
            .on_click(cx.listener(|this, _, _, cx| {
                if this.cloud.mcp_expanded {
                    this.cloud.close_mcp_guide();
                } else {
                    this.cloud.mcp_expanded = true;
                }
                cx.notify();
            }));

        v_flex()
            .debug_selector(|| "cloud-mcp".to_owned())
            .w_full()
            .min_w_0()
            .gap_2()
            .text_size(px(12.))
            .line_height(px(17.))
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_1()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child(
                                Icon::new(IconName::MessageSquareText)
                                    .size(IconSize::Small)
                                    .color(Color::Accent),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(strings.cloud_mcp_title),
                            ),
                    )
                    .child(toggle),
            )
            .child(
                div()
                    .debug_selector(|| "cloud-mcp-scope".to_owned())
                    .child(if devices.is_some() {
                        strings.cloud_mcp_example
                    } else {
                        strings.cloud_mcp_scope
                    }),
            )
            .when(devices.is_some() || expanded, |card| {
                // Never copy the sync URL, session, token, or any user-entered text.
                let address = format!("{DEFAULT_CLOUD_URL}/mcp");
                let copy = self
                    .cloud
                    .mcp_copy
                    .action(
                        "cloud-mcp-copy",
                        if copied {
                            strings.summary_copied
                        } else {
                            strings.cloud_mcp_copy
                        },
                        if copied { IconName::Check } else { IconName::Copy },
                        cx,
                    )
                    .aria_description(address.clone())
                    .on_click(cx.listener({
                        let address = address.clone();
                        move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
                            this.cloud.mcp_copy_feedback = Some(cx.spawn(async move |this, cx| {
                                cx.background_executor().timer(Duration::from_secs(2)).await;
                                let _ = this.update(cx, |this, cx| {
                                    this.cloud.mcp_copy_feedback = None;
                                    cx.notify();
                                });
                            }));
                            cx.notify();
                        }
                    }));

                card.child(
                    h_flex()
                        .debug_selector(|| "cloud-mcp-address".to_owned())
                        .flex_wrap()
                        .gap_1()
                        .justify_between()
                        .bg(colors.background)
                        .rounded(px(7.))
                        .border_1()
                        .border_color(colors.border_variant)
                        .pl_2p5()
                        .pr_1()
                        .py_1()
                        .child(div().font_weight(FontWeight::MEDIUM).child(address))
                        .child(copy),
                )
                .child(
                    div()
                        .debug_selector(|| "cloud-mcp-privacy".to_owned())
                        .text_color(colors.text_muted)
                        .child(strings.cloud_mcp_privacy),
                )
            })
            .when(expanded, |card| {
                card.child(
                    v_flex()
                        .debug_selector(|| "cloud-mcp-steps".to_owned())
                        .gap_2()
                        .border_t_1()
                        .border_color(colors.border_variant)
                        .pt_2p5()
                        .children(strings.cloud_mcp_steps.iter().enumerate().map(|(index, step)| {
                            h_flex()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(18.))
                                        .text_center()
                                        .rounded(px(5.))
                                        .bg(colors.accent.opacity(0.12))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child((index + 1).to_string()),
                                )
                                .child(div().flex_1().min_w_0().child(*step))
                        }))
                        .child(div().text_color(colors.text_muted).child(strings.cloud_mcp_revoke)),
                )
            })
            .when_some(devices, |card, anchor| {
                card.child(
                    h_flex().child(
                        self.cloud
                            .mcp_devices
                            .action(
                                "cloud-mcp-devices",
                                strings.cloud_devices_title,
                                IconName::ArrowDown,
                                cx,
                            )
                            .on_click(move |_, window, cx| {
                                anchor.scroll_to(window, cx);
                                window.on_next_frame(|window, _| window.refresh());
                            }),
                    ),
                )
            })
    }
}
