use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::Result;
use desktop_common::plugin_bus::{PluginBus, PluginSearchHit, ToastLevel as BusToastLevel};
use gpui::{App, AppContext as _, BorrowAppContext as _, Window, WindowId};
use plugins::PromptReplyValue;
use plugins::ui_ast::{UiEvent, UiTreePayload};

use super::updates::{apply_registry_changed, push_toast_capped};
use super::{
    PluginHost, PluginViewOp, WakeSignal, view_map_contains, view_map_get, view_map_insert,
    view_map_remove,
};

impl PluginHost {
    pub(super) fn enqueue_plugin_op(plugin_id: String, op: PluginViewOp, cx: &mut App) {
        let should_start = {
            let Some(host) = cx.try_global::<Self>() else {
                return;
            };
            if host.manager.is_none() {
                return;
            }
            let mut ops = host.op_state.borrow_mut();
            ops.queues
                .entry(plugin_id.clone())
                .or_default()
                .push_back(op);
            ops.running.insert(plugin_id.clone())
        };
        if !should_start {
            return;
        }

        cx.spawn(async move |cx| {
            let bg = cx.background_executor().clone();
            loop {
                let next = cx.update(|cx| {
                    let host = cx.try_global::<PluginHost>()?;
                    let mut ops = host.op_state.borrow_mut();
                    let Some(mgr) = host.manager.clone() else {
                        ops.queues.remove(&plugin_id);
                        ops.running.remove(&plugin_id);
                        return None;
                    };
                    let op = ops
                        .queues
                        .get_mut(&plugin_id)
                        .and_then(VecDeque::pop_front);
                    match op {
                        Some(op) => Some((op, mgr, Arc::clone(&host.wake_signal))),
                        None => {
                            ops.queues.remove(&plugin_id);
                            ops.running.remove(&plugin_id);
                            None
                        }
                    }
                });

                let Some((op, mgr, signal)) = next else {
                    break;
                };

                match op {
                    PluginViewOp::Mount {
                        view_id,
                        generation,
                        origin,
                    } => {
                        let pid = plugin_id.clone();
                        let vid = view_id.clone();
                        let mgr = mgr.in_window(origin.map(|id| id.as_u64()));
                        let res = bg.spawn(async move { mgr.mount_view(&pid, &vid) }).await;
                        if !signal.closed.load(Ordering::Acquire) {
                            cx.update(|cx| {
                                apply_view_render_result(
                                    &plugin_id, &view_id, generation, res, &signal, cx,
                                );
                            });
                        }
                    }
                    PluginViewOp::Render {
                        view_id,
                        generation,
                    } => {
                        let pid = plugin_id.clone();
                        let vid = view_id.clone();
                        let res = bg.spawn(async move { mgr.render_view(&pid, &vid) }).await;
                        if !signal.closed.load(Ordering::Acquire) {
                            cx.update(|cx| {
                                apply_view_render_result(
                                    &plugin_id, &view_id, generation, res, &signal, cx,
                                );
                            });
                        }
                    }
                    PluginViewOp::Unmount { view_id } => {
                        let pid = plugin_id.clone();
                        let _ = bg.spawn(async move { mgr.unmount_view(&pid, &view_id) }).await;
                    }
                    PluginViewOp::Reload => {
                        let pid = plugin_id.clone();
                        let res = bg.spawn(async move { mgr.reload_plugin(&pid) }).await;
                        if !signal.closed.load(Ordering::Acquire) {
                            cx.update(|cx| {
                                let matches = cx
                                    .try_global::<PluginHost>()
                                    .is_some_and(|h| Arc::ptr_eq(&h.wake_signal, &signal));
                                if matches {
                                    cx.update_global::<PluginHost, _>(|host, _| {
                                        host.loaded_theme_signature = None;
                                        host.views.remove(&plugin_id);
                                        host.view_errors.remove(&plugin_id);
                                        host.view_revisions.remove(&plugin_id);
                                        host.op_state
                                            .borrow_mut()
                                            .invalidate_plugin_views(&plugin_id);
                                        let rev = host
                                            .plugin_revisions
                                            .entry(plugin_id.clone())
                                            .or_insert(0);
                                        *rev = rev.wrapping_add(1);
                                        if let Err(err) = res {
                                            view_map_insert(
                                                &mut host.view_errors,
                                                &plugin_id,
                                                String::new(),
                                                format!("{err:#}"),
                                            );
                                        }
                                    });
                                }
                            });
                        }
                    }
                    PluginViewOp::ReloadAndMount {
                        view_id,
                        generation,
                        origin,
                    } => {
                        let mgr = mgr.in_window(origin.map(|id| id.as_u64()));
                        cx.update(|cx| {
                            if let Some(host) = cx.try_global::<PluginHost>() {
                                host.op_state
                                    .borrow_mut()
                                    .in_flight_reload_or_reset
                                    .insert(plugin_id.clone());
                            }
                        });
                        let pid = plugin_id.clone();
                        let vid = view_id.clone();
                        let res = bg
                            .spawn(async move {
                                match mgr.reload_plugin(&pid) {
                                    Ok(()) => Ok(mgr.mount_view(&pid, &vid)),
                                    Err(err) => Err(err),
                                }
                            })
                            .await;
                        if !signal.closed.load(Ordering::Acquire) {
                            cx.update(|cx| {
                                let matches = cx
                                    .try_global::<PluginHost>()
                                    .is_some_and(|h| Arc::ptr_eq(&h.wake_signal, &signal));
                                if !matches {
                                    return;
                                }
                                cx.update_global::<PluginHost, _>(|host, _| {
                                    host.loaded_theme_signature = None;
                                    host.views.remove(&plugin_id);
                                    host.view_errors.remove(&plugin_id);
                                    host.view_revisions.remove(&plugin_id);
                                    let rev = host
                                        .plugin_revisions
                                        .entry(plugin_id.clone())
                                        .or_insert(0);
                                    *rev = rev.wrapping_add(1);
                                    let rev_val = *rev;
                                    let mut ops = host.op_state.borrow_mut();
                                    ops.in_flight_reload_or_reset.remove(&plugin_id);
                                    let is_current =
                                        view_map_get(&ops.view_generations, &plugin_id, &view_id)
                                            == Some(&generation);
                                    if is_current {
                                        ops.clear_mounting(&plugin_id, &view_id);
                                    }
                                    drop(ops);
                                    match res {
                                        Err(reload_err) => {
                                            view_map_insert(
                                                &mut host.view_errors,
                                                &plugin_id,
                                                String::new(),
                                                format!("{reload_err:#}"),
                                            );
                                        }
                                        Ok(mount_res) => {
                                            if is_current {
                                                view_map_insert(
                                                    &mut host.view_revisions,
                                                    &plugin_id,
                                                    view_id.clone(),
                                                    rev_val,
                                                );
                                                match mount_res {
                                                    Ok(payload) => {
                                                        view_map_insert(
                                                            &mut host.views,
                                                            &plugin_id,
                                                            view_id,
                                                            Arc::new(payload),
                                                        );
                                                    }
                                                    Err(mount_err) => {
                                                        view_map_insert(
                                                            &mut host.view_errors,
                                                            &plugin_id,
                                                            view_id,
                                                            format!("{mount_err:#}"),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                });
                            });
                        }
                    }
                    PluginViewOp::ResetAndMount {
                        view_id,
                        generation,
                        origin,
                    } => {
                        let mgr = mgr.in_window(origin.map(|id| id.as_u64()));
                        cx.update(|cx| {
                            if let Some(host) = cx.try_global::<PluginHost>() {
                                host.op_state
                                    .borrow_mut()
                                    .in_flight_reload_or_reset
                                    .insert(plugin_id.clone());
                            }
                        });
                        let pid = plugin_id.clone();
                        let vid = view_id.clone();
                        let res = bg
                            .spawn(async move {
                                mgr.reset_and_enable_plugin(&pid)?;
                                mgr.mount_view(&pid, &vid)
                            })
                            .await;
                        if !signal.closed.load(Ordering::Acquire) {
                            cx.update(|cx| {
                                if let Some(host) = cx.try_global::<PluginHost>()
                                    && Arc::ptr_eq(&host.wake_signal, &signal)
                                {
                                    host.op_state
                                        .borrow_mut()
                                        .in_flight_reload_or_reset
                                        .remove(&plugin_id);
                                }
                                apply_view_render_result(
                                    &plugin_id, &view_id, generation, res, &signal, cx,
                                );
                            });
                        }
                    }
                }
            }
        })
        .detach();
    }

    /// Mounts and renders a plugin sidebar view off the UI thread, updating `PluginHost` state.
    pub fn mount_view_async(plugin_id: String, view_id: String, cx: &mut App) {
        Self::request_view_async(plugin_id, view_id, true, None, cx);
    }

    /// Re-renders an already mounted plugin view off the UI thread.
    pub fn render_view_async(plugin_id: String, view_id: String, cx: &mut App) {
        Self::request_view_async(plugin_id, view_id, false, None, cx);
    }

    pub(crate) fn request_view_async(
        plugin_id: String,
        view_id: String,
        mount: bool,
        origin: Option<WindowId>,
        cx: &mut App,
    ) {
        let generation = {
            let Some(host) = cx.try_global::<Self>() else {
                return;
            };
            if host.manager.is_none() {
                return;
            }
            let mut ops = host.op_state.borrow_mut();
            let generation = ops.next_view_gen(&plugin_id, &view_id);
            if mount {
                ops.set_mounting(&plugin_id, &view_id);
            }
            generation
        };
        let op = if mount {
            PluginViewOp::Mount {
                view_id,
                generation,
                origin,
            }
        } else {
            PluginViewOp::Render {
                view_id,
                generation,
            }
        };
        Self::enqueue_plugin_op(plugin_id, op, cx);
    }

    /// Unmounts a plugin view off the UI thread and evicts its cached tree immediately.
    pub fn unmount_view_async(plugin_id: String, view_id: String, cx: &mut App) {
        let had_cached = cx.try_global::<Self>().is_some_and(|h| {
            view_map_contains(&h.views, &plugin_id, &view_id)
                || view_map_contains(&h.view_errors, &plugin_id, &view_id)
                || view_map_contains(&h.view_revisions, &plugin_id, &view_id)
        });
        if had_cached {
            cx.update_global::<Self, _>(|host, _| {
                view_map_remove(&mut host.views, &plugin_id, &view_id);
                view_map_remove(&mut host.view_errors, &plugin_id, &view_id);
                view_map_remove(&mut host.view_revisions, &plugin_id, &view_id);
            });
        }
        let has_mgr = if let Some(host) = cx.try_global::<Self>() {
            let mut ops = host.op_state.borrow_mut();
            let _ = ops.next_view_gen(&plugin_id, &view_id);
            ops.clear_mounting(&plugin_id, &view_id);
            host.manager.is_some()
        } else {
            false
        };
        if has_mgr {
            Self::enqueue_plugin_op(plugin_id, PluginViewOp::Unmount { view_id }, cx);
        }
    }

    /// Sequentially reloads a plugin and mounts `view_id` in a single queued task (no race or double-mount).
    pub fn reload_and_mount_view_async(plugin_id: String, view_id: String, cx: &mut App) {
        Self::reload_and_mount_in(plugin_id, view_id, None, cx);
    }

    pub(crate) fn reload_and_mount_in(plugin_id: String, view_id: String, origin: Option<WindowId>, cx: &mut App) {
        let generation = {
            let Some(host) = cx.try_global::<Self>() else {
                return;
            };
            if host.manager.is_none() {
                return;
            }
            let mut ops = host.op_state.borrow_mut();
            let generation = ops.next_view_gen(&plugin_id, &view_id);
            ops.set_mounting(&plugin_id, &view_id);
            generation
        };
        cx.update_global::<Self, _>(|host, _| {
            view_map_remove(&mut host.views, &plugin_id, &view_id);
            host.view_errors.remove(&plugin_id);
            view_map_remove(&mut host.view_revisions, &plugin_id, &view_id);
        });
        Self::enqueue_plugin_op(
            plugin_id,
            PluginViewOp::ReloadAndMount {
                view_id,
                generation,
                origin,
            },
            cx,
        );
    }

    /// Sequentially resets a circuit-broken plugin and mounts `view_id` without racing or double-mounting.
    pub fn reset_and_mount_view_async(plugin_id: String, view_id: String, cx: &mut App) {
        Self::reset_and_mount_in(plugin_id, view_id, None, cx);
    }

    pub(crate) fn reset_and_mount_in(plugin_id: String, view_id: String, origin: Option<WindowId>, cx: &mut App) {
        let generation = {
            let Some(host) = cx.try_global::<Self>() else {
                return;
            };
            if host.manager.is_none() {
                return;
            }
            let mut ops = host.op_state.borrow_mut();
            let generation = ops.next_view_gen(&plugin_id, &view_id);
            ops.set_mounting(&plugin_id, &view_id);
            generation
        };
        cx.update_global::<Self, _>(|host, _| {
            host.view_errors.remove(&plugin_id);
        });
        Self::enqueue_plugin_op(
            plugin_id,
            PluginViewOp::ResetAndMount {
                view_id,
                generation,
                origin,
            },
            cx,
        );
    }

    /// Dispatches an interactive `UiEvent` from a native widget back to QuickJS off-thread.
    pub fn dispatch_ui_event_async(plugin_id: String, event: UiEvent, cx: &mut App) {
        Self::dispatch_ui_event_in(plugin_id, event, None, cx);
    }

    pub(crate) fn dispatch_ui_event_in(
        plugin_id: String,
        event: UiEvent,
        origin: Option<WindowId>,
        cx: &mut App,
    ) {
        let Some(host) = Self::global(cx) else { return };
        let Some(mgr) = host.manager.clone() else {
            return;
        };
        let signal = Arc::clone(&host.wake_signal);
        let generation = view_map_get(&host.op_state.borrow().view_generations, &plugin_id, &event.view_id).copied();
        let modal_id = move |cx: &App| PluginBus::global(cx).and_then(|bus| bus.modal_for(origin)).map(|m| m.id);
        let active_modal = modal_id(cx);
        let mgr = mgr.in_window(origin.map(|id| id.as_u64()));
        let pid = plugin_id.clone();
        let vid = event.view_id.clone();
        let task = cx.background_spawn(async move { mgr.dispatch_ui_event(&pid, event) });
        cx.spawn(async move |cx| {
            let res = task.await;
            cx.update(|cx| match res {
                _ if !Self::global(cx).is_some_and(|host| {
                    Arc::ptr_eq(&host.wake_signal, &signal)
                        && view_map_get(&host.op_state.borrow().view_generations, &plugin_id, &vid).copied() == generation
                        && (vid != "__modal__" || modal_id(cx) == active_modal)
                }) => {}
                Ok(Some(payload)) => Self::set_view_tree(plugin_id, vid, payload, cx),
                Ok(None) => {
                    if vid == "__modal__" {
                        Self::clear_view_error(&plugin_id, &vid, cx);
                    }
                }
                Err(err) => {
                    let msg = format!("{err:#}");
                    if vid == "__modal__" {
                        let modal_open = PluginBus::global(cx)
                            .and_then(|b| b.modal_for(origin))
                            .is_some_and(|m| m.spec.plugin_id == plugin_id && m.spec.view_id == vid);
                        if modal_open {
                            Self::set_view_error(plugin_id, vid, msg, cx);
                        } else {
                            push_toast_capped(origin, plugin_id, msg, BusToastLevel::Error, now_ms(), cx);
                        }
                    } else {
                        Self::set_view_error(plugin_id, vid, msg, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Resolves a pending `fern.ui.confirm` / `fern.ui.prompt` JS promise off-thread.
    pub fn resolve_prompt_async(request_id: u64, reply: PromptReplyValue, cx: &mut App) {
        let Some(mgr) = Self::global(cx).and_then(|h| h.manager.clone()) else {
            return;
        };
        cx.background_spawn(async move {
            let _ = mgr.resolve_prompt(request_id, reply);
        })
        .detach();
    }

    /// Executes a contributed plugin command off the UI thread.
    pub fn run_command_async(
        plugin_id: String,
        command_id: String,
        arg: Option<String>,
        window: &Window,
        cx: &mut App,
    ) {
        let Some(mgr) = Self::global(cx).and_then(|h| h.manager.clone()) else {
            return;
        };
        let origin = Some(window.window_handle().window_id());
        let mgr = mgr.in_window(origin.map(|id| id.as_u64()));
        let pid = plugin_id.clone();
        let task = cx.background_spawn(async move { mgr.run_command(&pid, &command_id, arg) });
        cx.spawn(async move |cx| {
            if let Err(err) = task.await {
                let msg = format!("{err:#}");
                cx.update(|cx| {
                    push_toast_capped(origin, plugin_id, msg, BusToastLevel::Error, now_ms(), cx);
                });
            }
        })
        .detach();
    }

    /// Return the results directly to the search that requested them.
    pub fn search_async(query: String, origin: Option<WindowId>, cx: &mut App) -> gpui::Task<Vec<PluginSearchHit>> {
        let Some(manager) = Self::global(cx).and_then(|host| host.manager.clone()) else {
            return gpui::Task::ready(Vec::new());
        };
        if query.trim().is_empty() {
            return gpui::Task::ready(Vec::new());
        }
        let manager = manager.in_window(origin.map(|id| id.as_u64()));
        cx.background_spawn(async move {
            manager.search(&query).unwrap_or_default().into_iter().map(|hit| PluginSearchHit {
                id: hit.id,
                plugin_id: hit.plugin_id,
                provider_id: hit.provider_id,
                title: hit.title,
                subtitle: hit.subtitle,
                badge: hit.badge,
                task_id: hit.task_id,
                command_id: hit.command_id,
                command_arg: hit.command_arg,
            }).collect()
        })
    }

    /// Reloads a single plugin off the UI thread and bumps its view revision once reload finishes.
    pub fn reload_plugin_async(plugin_id: String, cx: &mut App) {
        if Self::global(cx).and_then(|h| h.manager.as_ref()).is_none() {
            return;
        }
        Self::enqueue_plugin_op(plugin_id, PluginViewOp::Reload, cx);
    }

    /// Reloads all plugins from disk off the UI thread.
    pub fn reload_all_async(cx: &mut App) {
        let Some(mgr) = Self::global(cx).and_then(|h| h.manager.clone()) else {
            return;
        };
        if cx.has_global::<Self>() {
            cx.update_global::<Self, _>(|host, _| {
                host.loaded_theme_signature = None;
            });
        }
        let task = cx.background_spawn(async move { mgr.reload_all() });
        cx.spawn(async move |cx| {
            if let Ok(infos) = task.await {
                cx.update(|cx| {
                    apply_registry_changed(infos, cx);
                });
            }
        })
        .detach();
    }
}

fn apply_view_render_result(
    plugin_id: &str,
    view_id: &str,
    generation: u64,
    res: Result<UiTreePayload>,
    signal: &Arc<WakeSignal>,
    cx: &mut App,
) {
    let is_current = cx.try_global::<PluginHost>().is_some_and(|host| {
        if !Arc::ptr_eq(&host.wake_signal, signal) {
            return false;
        }
        let mut ops = host.op_state.borrow_mut();
        if view_map_get(&ops.view_generations, plugin_id, view_id) == Some(&generation) {
            ops.clear_mounting(plugin_id, view_id);
            true
        } else {
            false
        }
    });
    if !is_current {
        return;
    }
    match res {
        Ok(payload) => PluginHost::set_view_tree(plugin_id, view_id, payload, cx),
        Err(err) => {
            cx.update_global::<PluginHost, _>(|host, _| {
                let rev = host.plugin_revision(plugin_id);
                view_map_insert(&mut host.view_revisions, plugin_id, view_id.to_owned(), rev);
                view_map_insert(
                    &mut host.view_errors,
                    plugin_id,
                    view_id.to_owned(),
                    format!("{err:#}"),
                );
            });
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
