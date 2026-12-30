//! Plugin modal overlays (`View`, `Confirm`, `Prompt`) and auto-expiring toast stack.

use std::rc::Rc;
use std::sync::Arc;

use desktop_common::actions::{DismissSettings, DismissTransient};
use desktop_common::plugin_bus::{
    PluginBus, PluginModal, PluginModalKind, PluginModalSpec, PluginToast, ToastLevel,
};
use desktop_common::text_input::{Cancelled, Mode, Submitted, TextInput};
use fern_i18n as i18n;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AnyWindowHandle, App, Context, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, Global, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, Subscription, WeakEntity, Window, div, px,
};
use icons::IconName;
use plugins::PromptReplyValue;
use plugins::ui_ast::{UiNode, UiTreePayload};
use theme::ActiveTheme as _;
use ui::prelude::*;
use ui::{
    Button, ButtonVariant, ConfirmDialog, Icon, IconButton, IconSize, Label, LabelSize, Modal,
    v_scroll,
};

use crate::host::{PluginHost, resolve_displaced_modal, schedule_toast_expiry};
use crate::view::{UiNotifySink, UiTreeState};

#[derive(Default)]
struct OverlayWindows(Vec<(AnyWindowHandle, Option<WeakEntity<PluginOverlayView>>)>);

impl Global for OverlayWindows {}

fn register_overlay_window(
    handle: AnyWindowHandle,
    view: Option<WeakEntity<PluginOverlayView>>,
    cx: &mut App,
) {
    let open = cx.windows();
    let mounted = cx.default_global::<OverlayWindows>();
    mounted.0.retain(|(h, _)| open.contains(h));
    if let Some((_, existing)) = mounted.0.iter_mut().find(|(h, _)| *h == handle) {
        if view.is_some() {
            *existing = view;
        }
    } else {
        mounted.0.push((handle, view));
    }
}

fn unregister_overlay_window(handle: AnyWindowHandle, cx: &mut App) {
    if cx.has_global::<OverlayWindows>() {
        cx.update_global::<OverlayWindows, _>(|mounted, _| {
            mounted.0.retain(|(h, _)| *h != handle);
        });
    }
}

pub(crate) fn fallback_overlay_window(
    cx: &App,
    available: impl Fn(gpui::WindowId) -> bool,
) -> Option<AnyWindowHandle> {
    let open = cx.windows();
    let active = cx.active_window();
    cx.try_global::<OverlayWindows>()?.0.iter()
        .map(|(handle, _)| *handle)
        .filter(|handle| open.contains(handle) && available(handle.window_id()))
        .min_by_key(|handle| Some(*handle) != active)
}

struct ActivePromptState {
    modal_id: u64,
    input: Entity<TextInput>,
    _subs: [Subscription; 2],
}

/// Stateful GPUI overlay view rendering active plugin modals and the floating toast stack.
pub struct PluginOverlayView {
    focus_handle: FocusHandle,
    previous_focus: Option<FocusHandle>,
    focused_modal: Option<u64>,
    prompt: Option<ActivePromptState>,
    modal_tree_key: Option<(String, String)>,
    modal_title: String,
    seen_modal_id: u64,
    modal_tree_payload: Option<Result<Arc<UiTreePayload>, String>>,
    modal_tree_state: UiTreeState,
    modal_scroll: gpui::ScrollHandle,
    _bus_sub: Subscription,
    _host_sub: Subscription,
    _activation_sub: Option<Subscription>,
}

impl Focusable for PluginOverlayView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PluginOverlayView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::create(None, cx)
    }

    fn new_in_window(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::create(Some(window), cx)
    }

    fn create(window: Option<&mut Window>, cx: &mut Context<Self>) -> Self {
        let bus_sub = cx.observe_global::<PluginBus>(|_, cx| {
            cx.notify();
        });
        let host_sub = cx.observe_global::<PluginHost>(|_, cx| {
            let viewing_modal = PluginBus::global(cx).is_some_and(|bus| {
                bus.modals.iter().any(|m| matches!(m.spec.kind, PluginModalKind::View { .. }))
            });
            if viewing_modal {
                cx.notify();
            }
        });
        let activation_sub = window.map(|win| {
            let handle = win.window_handle();
            register_overlay_window(handle, Some(cx.weak_entity()), cx);
            cx.on_release(move |_, cx| {
                unregister_overlay_window(handle, cx);
            })
            .detach();
            cx.observe_window_activation(win, |_, _, cx| {
                cx.notify();
            })
        });
        Self {
            focus_handle: cx.focus_handle(),
            previous_focus: None,
            focused_modal: None,
            prompt: None,
            modal_tree_key: None,
            modal_title: String::new(),
            seen_modal_id: 0,
            modal_tree_payload: None,
            modal_tree_state: UiTreeState::new(),
            modal_scroll: gpui::ScrollHandle::new(),
            _bus_sub: bus_sub,
            _host_sub: host_sub,
            _activation_sub: activation_sub,
        }
    }

    fn dismiss_active_modal_on_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.modal_tree_key.is_some() && self.modal_tree_state.close_select() {
            cx.notify();
            return true;
        }
        self.focused_modal.is_some_and(|id| dismiss_modal(id, cx))
    }

    fn sync_prompt(
        &mut self,
        modal_id: u64,
        placeholder: &str,
        default_value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(active) = &self.prompt
            && active.modal_id == modal_id
        {
            return active.input.clone();
        }

        let ph = placeholder.to_owned();
        let dv = default_value.to_owned();
        let input = cx.new(|cx| {
            let mut inp = TextInput::new(Mode::SingleLine, ph, cx);
            inp.set_text(dv, cx);
            inp
        });

        let sub_submit = cx.subscribe(&input, move |_, _, ev: &Submitted, cx| {
            let text = ev.0.clone();
            resolve_and_close_prompt(modal_id, PromptReplyValue::Prompt(Some(text)), cx);
        });
        let sub_cancel = cx.subscribe(&input, move |_, _, _: &Cancelled, cx| {
            resolve_and_close_prompt(modal_id, PromptReplyValue::Prompt(None), cx);
        });

        window.focus(&input.focus_handle(cx), cx);
        self.prompt = Some(ActivePromptState {
            modal_id,
            input: input.clone(),
            _subs: [sub_submit, sub_cancel],
        });
        input
    }

    fn render_modal(
        &mut self,
        spec: &PluginModalSpec,
        modal_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let status_colors = theme.status();
        let title = spec.title.clone();

        match &spec.kind {
            PluginModalKind::Confirm { body, .. } => {
                ConfirmDialog::new("plugin-confirm-modal", title, strings.cancel, strings.confirm)
                    .description(body.clone())
                    .on_cancel(move |_, _, cx| {
                        resolve_and_close_prompt(modal_id, PromptReplyValue::Confirm(false), cx);
                    })
                    .on_confirm(move |_, _, cx| {
                        resolve_and_close_prompt(modal_id, PromptReplyValue::Confirm(true), cx);
                    })
                    .into_any_element()
            }
            PluginModalKind::Prompt {
                placeholder,
                default_value,
                ..
            } => {
                let input =
                    self.sync_prompt(modal_id, placeholder, default_value, window, cx);
                let input_confirm = input.clone();

                Modal::new("plugin-prompt-modal")
                    .width(px(420.))
                    .on_dismiss(move |_, _, cx| {
                        resolve_and_close_prompt(modal_id, PromptReplyValue::Prompt(None), cx);
                    })
                    .child(
                        div()
                            .w_full()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(32.))
                            .px_2p5()
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .rounded(px(6.))
                            .bg(colors.background)
                            .border_1()
                            .border_color(colors.border)
                            .child(input),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .pt_1()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("plugin-prompt-cancel", strings.cancel)
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(move |_, _, cx| {
                                        resolve_and_close_prompt(
                                            modal_id,
                                            PromptReplyValue::Prompt(None),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("plugin-prompt-ok", strings.ok)
                                    .variant(ButtonVariant::Primary)
                                    .on_click(move |_, _, cx| {
                                        let val = input_confirm.read(cx).text().to_owned();
                                        resolve_and_close_prompt(
                                            modal_id,
                                            PromptReplyValue::Prompt(Some(val)),
                                            cx,
                                        );
                                    }),
                            ),
                    )
                    .into_any_element()
            }
            PluginModalKind::View { tree } => {
                let next_key = (spec.plugin_id.clone(), spec.view_id.clone());
                let key_changed = self.modal_tree_key.as_ref() != Some(&next_key);
                let gen_changed = self.seen_modal_id != modal_id;
                if key_changed || gen_changed || self.modal_tree_payload.is_none() {
                    if key_changed || gen_changed {
                        self.modal_scroll = gpui::ScrollHandle::new();
                        self.modal_tree_state.close_select();
                        if key_changed || self.modal_title != spec.title {
                            self.modal_tree_state.clear();
                        }
                        self.modal_tree_key = Some(next_key);
                        self.modal_title = spec.title.clone();
                        self.seen_modal_id = modal_id;
                    }
                    self.modal_tree_payload = Some(
                        serde_json::from_value::<UiNode>(tree.clone())
                            .map(|root| {
                                Arc::new(UiTreePayload {
                                    plugin_id: spec.plugin_id.clone(),
                                    view_id: spec.view_id.clone(),
                                    root,
                                })
                            })
                            .map_err(|err| format!("{err}")),
                    );
                }

                let modal_error = PluginHost::global(cx)
                    .and_then(|h| h.view_error(&spec.plugin_id, &spec.view_id).map(str::to_owned));

                let body = match self.modal_tree_payload.as_ref() {
                    Some(Ok(payload)) => {
                        let pid = spec.plugin_id.clone();
                        let origin = window.window_handle().window_id();
                        let sink = Rc::new(move |ev, cx: &mut App| {
                            PluginHost::dispatch_ui_event_in(pid.clone(), ev, Some(origin), cx);
                        });
                        let weak = cx.weak_entity();
                        let notify_sink: UiNotifySink = Rc::new(move |cx| {
                            let _ = weak.update(cx, |_, cx| cx.notify());
                        });
                        self.modal_tree_state
                            .render_tree(payload, sink, notify_sink, cx)
                    }
                    Some(Err(err)) => Label::new(err.clone())
                        .size(LabelSize::Small)
                        .color(Color::Error)
                        .into_any_element(),
                    None => div().into_any_element(),
                };

                Modal::new("plugin-view-modal")
                    .max_width(px(560.))
                    .max_height(px(620.))
                    .on_dismiss(move |_, _, cx| {
                        dismiss_modal(modal_id, cx);
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .gap_2()
                            .child(
                                Label::new(title)
                                    .size(LabelSize::Default)
                                    .weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                IconButton::new("plugin-view-modal-close", IconName::X)
                                    .icon_color(Color::Muted)
                                    .on_click(move |_, _, cx| {
                                        dismiss_modal(modal_id, cx);
                                    }),
                            ),
                    )
                    .when_some(modal_error, |modal, err| {
                        modal.child(
                            h_flex()
                                .w_full()
                                .p_2p5()
                                .gap_2()
                                .items_start()
                                .rounded(px(6.))
                                .bg(status_colors.error.opacity(0.12))
                                .when(cfg!(test), |el| {
                                    el.debug_selector(|| "plugin-view-modal-error".to_owned())
                                })
                                .child(
                                    Icon::new(IconName::CircleAlert)
                                        .size(IconSize::Small)
                                        .color(Color::Error),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(LabelSize::Small.pixels())
                                        .text_color(status_colors.error)
                                        .child(err),
                                ),
                        )
                    })
                    .child(
                        v_scroll(
                            "plugin-view-modal-scroll",
                            v_flex().id("plugin-view-modal-vp").w_full().child(body),
                        )
                        .track_scroll(&self.modal_scroll)
                        .max_h(px(520.))
                        .w_full(),
                    )
                    .into_any_element()
            }
        }
    }
}

impl Render for PluginOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = fallback_overlay_window(cx, |_| true).is_none_or(|handle| handle == window.window_handle());
        let id = window.window_handle().window_id();
        let visible = |origin: Option<gpui::WindowId>| origin.map_or(active, |owner| owner == id);
        let (active_modal, modal_id, toasts) = PluginBus::global(cx)
            .map(|bus| {
                let modal = bus.modal_for(Some(id)).filter(|m| visible(m.origin));
                let toasts: Vec<_> = bus.toasts.iter().filter(|t| visible(t.origin)).cloned().collect();
                (modal.map(|m| m.spec.clone()), modal.map_or(0, |m| m.id), toasts)
            })
            .unwrap_or_default();

        for toast in &toasts {
            schedule_toast_expiry(toast.id, cx);
        }

        if !matches!(
            active_modal.as_ref().map(|m| &m.kind),
            Some(PluginModalKind::Prompt { .. })
        ) {
            self.prompt = None;
        }
        if !matches!(
            active_modal.as_ref().map(|m| &m.kind),
            Some(PluginModalKind::View { .. })
        ) && (self.modal_tree_key.is_some() || self.modal_tree_payload.is_some())
        {
            self.modal_tree_key = None;
            self.modal_tree_payload = None;
            self.modal_title.clear();
            self.modal_tree_state.clear();
            self.modal_scroll = gpui::ScrollHandle::new();
        }

        if let Some(spec) = &active_modal {
            if self.focused_modal != Some(modal_id) {
                if self.previous_focus.is_none() {
                    self.previous_focus = window
                        .focused(cx)
                        .filter(|handle| *handle != self.focus_handle);
                }
                self.focused_modal = Some(modal_id);
                if !matches!(spec.kind, PluginModalKind::Prompt { .. }) {
                    window.focus(&self.focus_handle, cx);
                }
            }
        } else {
            self.focused_modal = None;
            if let Some(prev) = self.previous_focus.take() {
                window.focus(&prev, cx);
            }
        }

        // Keep only the presentation of a dismissed toast alive. Its command,
        // dismiss button and expiry timer belong exclusively to the live bus.
        let closing = ui::motion::change("toast-stack", toasts.clone(), ui::motion::FAST, window, cx);
        if active_modal.is_none() && toasts.is_empty() && closing.is_none() {
            return div().into_any_element();
        }

        let has_modal = active_modal.is_some();
        let modal_el = active_modal.map(|spec| self.render_modal(&spec, modal_id, window, cx));
        let toast_stack = (!toasts.is_empty() || closing.is_some())
            .then(|| render_toast_stack(&toasts, closing, window, cx));

        div()
            .absolute()
            .inset_0()
            .when(has_modal, |el| {
                el.when(cfg!(test), |el| {
                    el.debug_selector(|| "plugin-overlay-modal".to_owned())
                })
                .track_focus(&self.focus_handle)
                    .key_context("PluginModal")
                    .on_action(cx.listener(|this, _: &DismissTransient, _, cx| {
                        this.dismiss_active_modal_on_escape(cx);
                    }))
                    .on_action(cx.listener(|this, _: &DismissSettings, _, cx| {
                        this.dismiss_active_modal_on_escape(cx);
                    }))
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape"
                            && !event.keystroke.modifiers.modified()
                            && this.dismiss_active_modal_on_escape(cx)
                        {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            if this.dismiss_active_modal_on_escape(cx) {
                                cx.stop_propagation();
                            }
                        } else if this.prompt.is_none() || event.keystroke.key_char.is_none() {
                            // Printable keys must reach the platform text input handler.
                            cx.stop_propagation();
                        }
                    }))
            })
            .children(modal_el)
            .children(toast_stack)
            .into_any_element()
    }
}

/// Handles Escape for an active plugin modal: closes any open `Select` popover inside a
/// `View` modal first, otherwise dismisses the modal itself via [`dismiss_active_plugin_modal`].
pub fn handle_plugin_modal_escape(cx: &mut App) -> bool {
    let Some(modal) = active_plugin_modal(cx) else { return false };
    let owner = modal.origin.or_else(|| cx.active_window().map(|w| w.window_id()));
    if matches!(modal.spec.kind, PluginModalKind::View { .. }) {
        let views: Vec<WeakEntity<PluginOverlayView>> = cx
            .try_global::<OverlayWindows>()
            .map(|mounted| {
                mounted
                    .0
                    .iter()
                    .filter(|(handle, _)| owner.is_none_or(|id| id == handle.window_id()))
                    .filter_map(|(_, v)| v.clone())
                    .collect()
            })
            .unwrap_or_default();
        for weak in views {
            if let Ok(true) = weak.update(cx, |view, cx| {
                if view.modal_tree_state.close_select() {
                    cx.notify();
                    true
                } else {
                    false
                }
            }) {
                return true;
            }
        }
    }
    dismiss_active_plugin_modal(cx)
}

fn active_plugin_modal(cx: &App) -> Option<&PluginModal> {
    PluginBus::global(cx)?.modal_for(cx.active_window().map(|w| w.window_id()))
}

/// Dismiss only the active window's prompt or view, resolving any JS promise.
pub fn dismiss_active_plugin_modal(cx: &mut App) -> bool {
    let Some(id) = active_plugin_modal(cx).map(|m| m.id) else { return false };
    dismiss_modal(id, cx)
}

fn dismiss_modal(id: u64, cx: &mut App) -> bool {
    if let Some(modal) = PluginBus::update(cx, |bus| bus.take_modal(id)) {
        resolve_displaced_modal(modal, true, cx);
        true
    } else {
        false
    }
}

/// The closed window is no longer the active window by the time GPUI notifies us.
pub fn dismiss_window_overlays(id: gpui::WindowId, cx: &mut App) {
    let Some(bus) = PluginBus::global(cx) else { return };
    let modal = bus.modals.iter().find(|m| m.origin == Some(id)).map(|m| m.id);
    if bus.toasts.iter().any(|t| t.origin == Some(id)) {
        PluginBus::update(cx, |bus| bus.toasts.retain(|t| t.origin != Some(id)));
    }
    if let Some(modal) = modal {
        dismiss_modal(modal, cx);
    }
}

fn resolve_and_close_prompt(id: u64, reply: PromptReplyValue, cx: &mut App) {
    // A delayed button or input event must not resolve a replacement prompt.
    let Some(modal) = PluginBus::update(cx, |bus| bus.take_modal(id)) else { return };
    match modal.kind {
        PluginModalKind::Confirm { request_id, .. } | PluginModalKind::Prompt { request_id, .. } => {
            PluginHost::resolve_prompt_async(request_id, reply, cx);
        }
        PluginModalKind::View { .. } => resolve_displaced_modal(modal, true, cx),
    }
}

/// Window-owned prompts stay with their inputs. Application-wide overlays
/// follow the active window (or the first mounted fallback).
pub fn render_plugin_overlays(window: &mut Window, cx: &mut App) -> AnyElement {
    let view = window.use_keyed_state("plugin-overlays-root", cx, |window, cx| {
        PluginOverlayView::new_in_window(window, cx)
    });
    register_overlay_window(window.window_handle(), Some(view.downgrade()), cx);
    view.into_any_element()
}

fn render_toast_stack(
    toasts: &[PluginToast],
    closing: Option<(Vec<PluginToast>, f32)>,
    window: &mut Window, cx: &App,
) -> AnyElement {
    let mut visible: Vec<_> = toasts.iter().map(|toast| (toast, None)).collect();
    if let Some((old, progress)) = &closing {
        for (index, toast) in old.iter().enumerate() {
            if !toasts.iter().any(|t| t.id == toast.id) {
                visible.insert(index.min(visible.len()), (toast, Some(ui::motion::ease(*progress))));
            }
        }
    }
    let revision = visible.iter().fold(0_u64, |sum, (toast, _)| sum.rotate_left(11) ^ toast.id);
    let theme = cx.theme();
    let colors = theme.colors();
    let status = theme.status();

    v_flex()
        .id("plugin-toast-stack")
        .when(cfg!(test), |el| el.debug_selector(|| "plugin-toast-stack".to_owned()))
        .absolute()
        .bottom_4()
        .right_4()
        .w(px(340.))
        .max_w_full()
        .gap_2()
        .children(visible.into_iter().map(|(toast, exit)| {
            let (icon, accent) = match toast.level {
                ToastLevel::Info => (IconName::Info, status.info),
                ToastLevel::Success => (IconName::CircleCheck, status.success),
                ToastLevel::Warning => (IconName::CircleAlert, status.warning),
                ToastLevel::Error => (IconName::CircleAlert, status.error),
            };
            let toast_id = toast.id;
            let enter = ui::motion::ease(ui::motion::enter(("toast-show", toast_id), ui::motion::NORMAL, window, cx));
            let amount = exit.map_or(enter, |t| 1. - t);
            let row = h_flex()
                .id(ElementId::Name(SharedString::from(format!(
                    "plugin-toast-{toast_id}"
                ))))
                .when(exit.is_none(), |el| el.occlude()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()))
                .opacity(amount)
                .w_full()
                .p_3()
                .gap_2p5()
                .items_start()
                .rounded(px(8.))
                .bg(colors.elevated_surface_background)
                .border_1()
                .border_color(colors.border)
                .shadow_lg()
                .child(
                    div()
                        .pt(px(2.))
                        .child(Icon::new(icon).size(IconSize::Small).color(Color::Custom(accent))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(LabelSize::Small.pixels())
                                .text_color(colors.text)
                                .child(toast.message.clone()),
                        )
                        .when(!toast.plugin_id.is_empty(), |col| {
                            col.child(
                                Label::new(toast.plugin_id.clone())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted)
                                    .truncate(),
                            )
                        }),
                )
                .when(exit.is_some(), |el| el.child(div().flex_none().size(px(22.))))
                .when(exit.is_none(), |el| el.child(
                    IconButton::new(
                        ElementId::Name(SharedString::from(format!(
                            "plugin-toast-dismiss-{toast_id}"
                        ))),
                        IconName::X,
                    )
                    .size(px(22.))
                    .icon_size(IconSize::XSmall)
                    .icon_color(Color::IconMuted)
                    .on_click(move |_, _, cx| {
                        PluginBus::update(cx, |bus| bus.dismiss_toast(toast_id));
                    }),
                ));
            ui::motion::reflow(
                ("toast-position", toast_id), revision,
                ui::motion::offset(row, (1. - amount) * 8., 0.),
            )
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext, size};
    use plugins::PluginUiEffect;

    #[gpui::test]
    fn headless_prompts_require_a_mounted_overlay(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let prompt = |request_id| PluginUiEffect::Prompt {
            origin: None,
            request_id,
            plugin_id: "one".into(),
            title: "Name".into(),
            placeholder: String::new(),
            default_value: String::new(),
        };
        let auxiliary = cx.add_window(|_, cx| TextInput::new(Mode::SingleLine, "", cx));
        auxiliary.update(cx, |_, window, cx| {
            window.activate_window();
            crate::host::apply_ui_effect(prompt(2), cx);
            assert!(PluginBus::global(cx).is_none_or(|bus| bus.modals.is_empty()));
        }).unwrap();
        let owner = cx.add_window(PluginOverlayView::new_in_window);
        auxiliary.update(cx, |_, window, cx| {
            window.activate_window();
            crate::host::apply_ui_effect(prompt(3), cx);
            assert_eq!(PluginBus::global(cx).unwrap().modals[0].origin, Some(owner.window_id()));
        }).unwrap();
        cx.run_until_parked();
        owner.update(cx, |overlay, _, cx| {
            overlay.prompt.as_ref().unwrap().input.update(cx, |input, cx| input.set_text("Draft", cx));
            // The only available overlay is busy. A new headless prompt
            // must not replace the input the user is still editing.
            crate::host::apply_ui_effect(prompt(4), cx);
        }).unwrap();
        let other = cx.add_window(PluginOverlayView::new_in_window);
        other.update(cx, |_, window, cx| {
            window.activate_window();
            crate::host::apply_ui_effect(prompt(5), cx);
            assert_eq!(PluginBus::global(cx).unwrap().modals.len(), 2);
        }).unwrap();
        cx.run_until_parked();
        owner.update(cx, |overlay, _, cx| {
            assert_eq!(overlay.prompt.as_ref().unwrap().input.read(cx).text(), "Draft");
        }).unwrap();
    }

    #[gpui::test]
    fn pending_prompts_keep_their_input_and_dismiss_independently(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let a = cx.add_window(PluginOverlayView::new_in_window);
        let b = cx.add_window(PluginOverlayView::new_in_window);
        let mut first = VisualTestContext::from_window(a.into(), cx);
        let mut second = VisualTestContext::from_window(b.into(), cx);
        for (window, plugin, request_id) in [(&mut first, "one", 11), (&mut second, "two", 22)] {
            window.simulate_resize(size(px(640.), px(480.)));
            window.update(|window, cx| {
                window.activate_window();
                crate::host::apply_ui_effect(PluginUiEffect::Prompt {
                    origin: Some(window.window_handle().window_id().as_u64()),
                    request_id,
                    plugin_id: plugin.into(),
                    title: "Name".into(),
                    placeholder: String::new(),
                    default_value: String::new(),
                }, cx);
            });
            window.run_until_parked();
            window.simulate_input(plugin);
        }
        cx.run_until_parked();
        for (handle, expected) in [(a, "one"), (b, "two")] {
            handle.update(cx, |overlay, _, cx| {
                let prompt = overlay.prompt.as_ref().expect("both prompts stay mounted");
                assert_eq!(prompt.input.read(cx).text(), expected);
            }).unwrap();
        }
        second.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(second.debug_bounds("plugin-overlay-modal").is_none());
        a.update(cx, |overlay, _, cx| {
            assert_eq!(overlay.prompt.as_ref().unwrap().input.read(cx).text(), "one");
        }).unwrap();
        first.update(|window, _| window.activate_window());
        first.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(first.debug_bounds("plugin-overlay-modal").is_none());
    }

    #[gpui::test]
    fn window_confirmation_does_not_displace_another_plugins_global_confirmation(
        cx: &mut TestAppContext,
    ) {
        cx.update(theme::init);
        let a = cx.add_window(PluginOverlayView::new_in_window);
        let b = cx.add_window(PluginOverlayView::new_in_window);
        a.update(cx, |_, window, cx| {
            window.activate_window();
            for (plugin, request_id, origin) in
                [("one", 1, None), ("two", 2, Some(b.window_id().as_u64()))]
            {
                crate::host::apply_ui_effect(
                    PluginUiEffect::Confirm {
                        origin,
                        request_id,
                        plugin_id: plugin.into(),
                        title: "Save".into(),
                        body: String::new(),
                    },
                    cx,
                );
            }
            let bus = PluginBus::global(cx).unwrap();
            assert_eq!(bus.modal_for(Some(a.window_id())).unwrap().origin, None);
            assert_eq!(
                bus.modal_for(Some(b.window_id())).unwrap().origin,
                Some(b.window_id())
            );
            dismiss_window_overlays(b.window_id(), cx);
            let global = PluginBus::global(cx).unwrap().modal_for(None).unwrap();
            assert!(matches!(
                global.spec.kind,
                PluginModalKind::Confirm { request_id: 1, .. }
            ));
        })
        .unwrap();
    }

    #[gpui::test]
    fn closing_a_background_owner_only_dismisses_its_prompt(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let a = cx.add_window(PluginOverlayView::new_in_window);
        let b = cx.add_window(PluginOverlayView::new_in_window);
        a.update(cx, |_, window, cx| {
            window.activate_window();
            crate::host::apply_ui_effect(PluginUiEffect::Prompt {
                origin: None,
                request_id: 1,
                plugin_id: "one".into(),
                title: "Name".into(),
                placeholder: String::new(),
                default_value: "Unsent".into(),
            }, cx);
        }).unwrap();
        cx.run_until_parked();
        b.update(cx, |_, window, cx| {
            window.activate_window();
            for request_id in [2, 3] {
                crate::host::apply_ui_effect(PluginUiEffect::Confirm {
                    origin: Some(b.window_id().as_u64()),
                    request_id,
                    plugin_id: "two".into(),
                    title: "Save".into(),
                    body: String::new(),
                }, cx);
            }
        }).unwrap();
        cx.run_until_parked();
        a.update(cx, |first, window, cx| {
            assert_eq!(first.prompt.as_ref().unwrap().input.read(cx).text(), "Unsent");
            window.remove_window();
        }).unwrap();
        cx.update(|cx| {
            dismiss_window_overlays(a.window_id(), cx);
            let bus = PluginBus::global(cx).unwrap();
            assert_eq!(bus.modals.len(), 1);
            assert_eq!(bus.modals[0].origin, Some(b.window_id()));
            assert!(matches!(bus.modals[0].spec.kind, PluginModalKind::Confirm { request_id: 3, .. }));
            assert!(handle_plugin_modal_escape(cx));
            assert!(PluginBus::global(cx).unwrap().modals.is_empty());
        });
    }

    #[gpui::test]
    fn delayed_toast_stays_in_its_window_and_expires_when_closed(cx: &mut TestAppContext) {
        cx.update(theme::init);
        let a = cx.add_window(PluginOverlayView::new_in_window);
        let b = cx.add_window(PluginOverlayView::new_in_window);
        let mut first = VisualTestContext::from_window(a.into(), cx);
        let mut second = VisualTestContext::from_window(b.into(), cx);
        first.simulate_resize(size(px(640.), px(480.)));
        second.simulate_resize(size(px(640.), px(480.)));
        let toast = PluginUiEffect::Toast {
            origin: Some(a.window_id().as_u64()),
            plugin_id: "one".into(),
            message: "Saved".into(),
            level: plugins::ToastLevel::Success,
            created_at_ms: 123,
        };
        second.update(|window, cx| {
            window.activate_window();
            crate::host::apply_ui_effect(toast.clone(), cx);
        });
        cx.run_until_parked();
        assert!(first.debug_bounds("plugin-toast-stack").is_some());
        assert!(second.debug_bounds("plugin-toast-stack").is_none());

        first.update(|window, _| window.remove_window());
        cx.run_until_parked();
        cx.update(|cx| {
            dismiss_window_overlays(a.window_id(), cx);
            crate::host::apply_ui_effect(toast, cx);
            assert!(PluginBus::global(cx).unwrap().toasts.is_empty());
        });
    }
}
