//! Shared GPUI global event/UI bus between `plugin_ui` and `apps/desktop`.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use chrono::NaiveDate;
use fern_core::{Id, Priority, Store, Task, TaskDraft};
use fern_i18n as i18n;
use gpui::{App, AppContext as _, Global, WindowId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastLevel {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginToast {
    pub id: u64,
    pub origin: Option<WindowId>,
    pub plugin_id: String,
    pub message: String,
    pub level: ToastLevel,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginModalKind {
    /// Declarative `UiNode` tree serialized as JSON (parsed by `plugin_ui`).
    View { tree: serde_json::Value },
    /// Yes/No confirmation prompt.
    Confirm { body: String, request_id: u64 },
    /// Text input prompt.
    Prompt { placeholder: String, default_value: String, request_id: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginModalSpec {
    pub plugin_id: String,
    pub view_id: String,
    pub title: String,
    pub kind: PluginModalKind,
}

pub struct PluginModal {
    pub id: u64,
    pub origin: Option<WindowId>,
    pub spec: PluginModalSpec,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCommandSpec {
    pub plugin_id: String,
    pub command_id: String,
    pub title: String,
    pub plugin_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginSidebarViewSpec {
    pub plugin_id: String,
    pub view_id: String,
    pub title: String,
    pub icon_svg: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PluginSearchHit {
    pub id: String,
    pub plugin_id: String,
    #[serde(default)]
    pub provider_id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub task_id: Option<Id>,
    #[serde(default)]
    pub command_id: Option<String>,
    #[serde(default)]
    pub command_arg: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginNavAction {
    OpenTask(Id),
    OpenPluginView { plugin_id: String, view_id: String },
    OpenSettingsPlugins,
    OpenPluginSettings { plugin_id: String },
    RunCommand { plugin_id: String, command_id: String, arg: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginNavigation {
    /// Only application-wide events (startup, timers) have no origin.
    pub origin: Option<WindowId>,
    pub action: PluginNavAction,
}

/// Reserved for future Yellow-Zone task row badges.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TaskBadgeSpec {
    pub id: String,
    pub plugin_id: String,
    pub label: String,
    pub color: Option<String>,
}

/// Reserved for future Yellow-Zone task context/detail actions.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TaskActionSpec {
    pub id: String,
    pub plugin_id: String,
    pub title: String,
    pub icon: Option<String>,
}

/// Reserved for future Yellow-Zone plugin-backed virtual lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VirtualListSpec {
    pub id: String,
    pub plugin_id: String,
    pub title: String,
    pub icon: Option<String>,
}

/// GPUI global bus coordinating plugin UI notifications, modals, commands, search, and navigation.
#[derive(Default)]
pub struct PluginBus {
    pub revision: u64,
    next_toast_id: u64,
    pub toasts: Vec<PluginToast>,
    next_modal_id: u64,
    pub modals: Vec<PluginModal>,
    pub commands: Vec<PluginCommandSpec>,
    pub sidebar_views: Vec<PluginSidebarViewSpec>,
    pending_nav: VecDeque<PluginNavigation>,
    // Reserved Yellow-Zone contribution registries.
    pub task_badges: Vec<TaskBadgeSpec>,
    pub task_actions: Vec<TaskActionSpec>,
    pub virtual_lists: Vec<VirtualListSpec>,
}

impl Global for PluginBus {}

impl PluginBus {
    pub fn global(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>()
    }

    pub fn update<R>(cx: &mut App, f: impl FnOnce(&mut Self) -> R) -> R {
        let bus = cx.default_global::<Self>();
        bus.revision = bus.revision.wrapping_add(1);
        f(bus)
    }

    pub fn warn_window(window: WindowId, message: &str, cx: &mut App) {
        Self::update(cx, |bus| {
            bus.push_toast_for(Some(window), "", message, ToastLevel::Warning, chrono::Utc::now().timestamp_millis());
        });
    }

    pub fn push_toast(
        &mut self,
        plugin_id: impl Into<String>,
        message: impl Into<String>,
        level: ToastLevel,
        created_at_ms: i64,
    ) -> u64 {
        self.push_toast_for(None, plugin_id, message, level, created_at_ms)
    }

    pub fn push_toast_for(
        &mut self,
        origin: Option<WindowId>,
        plugin_id: impl Into<String>,
        message: impl Into<String>,
        level: ToastLevel,
        created_at_ms: i64,
    ) -> u64 {
        self.next_toast_id += 1;
        let id = self.next_toast_id;
        self.toasts.push(PluginToast {
            id,
            origin,
            plugin_id: plugin_id.into(),
            message: message.into(),
            level,
            created_at_ms,
        });
        id
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    pub fn open_modal(&mut self, modal: PluginModalSpec) {
        self.open_modal_for(None, modal);
    }

    pub fn modal_for(&self, window: Option<WindowId>) -> Option<&PluginModal> {
        self.modals.iter().find(|m| m.origin == window)
            .or_else(|| self.modals.iter().find(|m| m.origin.is_none()))
    }

    pub fn open_modal_for(&mut self, origin: Option<WindowId>, spec: PluginModalSpec) -> Option<PluginModalSpec> {
        // A window can replace its own overlay or the same plugin's global
        // dialog. Preserve other plugins' global dialogs shown as a fallback.
        let previous = self
            .modal_for(origin)
            .filter(|m| m.origin == origin || m.spec.plugin_id == spec.plugin_id)
            .map(|m| m.id)
            .and_then(|id| self.take_modal(id));
        self.next_modal_id += 1;
        self.modals.push(PluginModal { id: self.next_modal_id, origin, spec });
        previous
    }

    pub fn take_modal(&mut self, id: u64) -> Option<PluginModalSpec> {
        let index = self.modals.iter().position(|m| m.id == id)?;
        Some(self.modals.swap_remove(index).spec)
    }

    pub fn has_navigation(&self) -> bool {
        !self.pending_nav.is_empty()
    }

    pub fn push_nav(&mut self, action: PluginNavAction) {
        self.push_nav_for(None, action);
    }

    pub fn push_nav_for(&mut self, origin: Option<WindowId>, action: PluginNavAction) {
        self.pending_nav.push_back(PluginNavigation { origin, action });
    }

    pub fn drain_nav(&mut self) -> Vec<PluginNavigation> {
        self.pending_nav.drain(..).collect()
    }
}

/// Outcome of running a plugin lifecycle/transform hook (`beforeTaskCreate`, `beforeTaskComplete`,
/// `quickAddTransform`). Mirrors `plugins::runtime::HookDecision` without requiring feature crates
/// to depend on `plugins` or `plugin_ui`.
#[derive(Clone, Debug, PartialEq)]
pub enum PluginHookDecision {
    Allow,
    Modify(serde_json::Value),
    Cancel(String),
}

/// Thread-safe hook closure taking a JSON payload (task draft, task snapshot, or raw quick-add
/// string as `Value::String`) and returning a [`PluginHookDecision`].
pub type PluginHookFn = Arc<dyn Fn(serde_json::Value) -> Result<PluginHookDecision> + Send + Sync>;

/// Optional GPUI global hook bridge registered by `apps/desktop` (or `plugin_ui`) so `task_ui`,
/// `todo_ui`, `things_ui`, and desktop modals can invoke plugin hooks off the UI thread without
/// cross-UI crate dependencies.
#[derive(Clone)]
pub struct PluginHooksGlobal {
    pub before_task_create: PluginHookFn,
    pub before_task_complete: PluginHookFn,
    pub quick_add_transform: PluginHookFn,
    is_active: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl Global for PluginHooksGlobal {}

impl Default for PluginHooksGlobal {
    fn default() -> Self {
        let allow: PluginHookFn = Arc::new(|_| Ok(PluginHookDecision::Allow));
        Self {
            before_task_create: Arc::clone(&allow),
            before_task_complete: Arc::clone(&allow),
            quick_add_transform: allow,
            is_active: Some(Arc::new(|| false)),
        }
    }
}

impl PluginHooksGlobal {
    pub fn new(
        before_task_create: PluginHookFn,
        before_task_complete: PluginHookFn,
        quick_add_transform: PluginHookFn,
    ) -> Self {
        Self {
            before_task_create,
            before_task_complete,
            quick_add_transform,
            is_active: None,
        }
    }

    /// Attaches a fast lock-free/cheap check indicating whether plugin hooks are currently active
    /// (for example `false` in Safe Mode or when no plugins are enabled).
    pub fn with_active_check(
        mut self,
        is_active: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Self {
        self.is_active = Some(is_active);
        self
    }

    /// Clones the registered hook bridge so callers can move it straight into `cx.background_spawn`.
    pub fn global(cx: &App) -> Option<Self> {
        cx.try_global::<Self>().cloned()
    }

    /// Registers or replaces the global plugin hook bridge.
    pub fn set_global(hooks: Self, cx: &mut App) {
        cx.set_global(hooks);
    }

    /// Removes the global plugin hook bridge (e.g. on shutdown or entering Safe Mode).
    pub fn clear_global(cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.remove_global::<Self>();
        }
    }

    /// Returns `true` when hooks should be invoked (defaults to `true` when registered without a
    /// custom active predicate).
    pub fn is_active(&self) -> bool {
        self.is_active.as_ref().is_none_or(|check| check())
    }

    pub fn run_before_task_create(&self, draft: serde_json::Value) -> Result<PluginHookDecision> {
        if !self.is_active() {
            return Ok(PluginHookDecision::Allow);
        }
        (self.before_task_create)(draft)
    }

    pub fn run_before_task_complete(&self, task: serde_json::Value) -> Result<PluginHookDecision> {
        if !self.is_active() {
            return Ok(PluginHookDecision::Allow);
        }
        (self.before_task_complete)(task)
    }

    pub fn run_quick_add_transform(
        &self,
        raw_text: impl Into<String>,
    ) -> Result<PluginHookDecision> {
        if !self.is_active() {
            return Ok(PluginHookDecision::Allow);
        }
        (self.quick_add_transform)(serde_json::Value::String(raw_text.into()))
    }
}

/// Serializes a [`Task`] into the canonical JSON shape expected by plugin `beforeTaskComplete`
/// hooks (matching `plugins::api::task_to_json`).
pub use fern_core::plugin_task::task_to_json as task_to_hook_json;

/// Formats a plugin hook cancel message, falling back to `fallback` when `reason` is empty.
pub fn format_hook_cancel_message(reason: &str, fallback: &str) -> String {
    let trimmed = reason.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Shows a warning toast on [`PluginBus`] when a plugin hook cancels an operation, falling back
/// to a localized message when the plugin provided an empty reason.
pub fn push_hook_cancel_toast(reason: &str, fallback: &str, cx: &mut App) {
    let msg = format_hook_cancel_message(reason, fallback);
    PluginBus::update(cx, |bus| {
        bus.push_toast(
            "plugins",
            msg,
            ToastLevel::Warning,
            chrono::Utc::now().timestamp_millis(),
        );
    });
}

/// Runs active `beforeTaskComplete` plugin hooks off the UI thread, calling `on_done(true, cx)`
/// when allowed (or synchronously when no active hook bridge is registered) and `on_done(false, cx)`
/// after posting a warning toast when cancelled.
pub fn run_before_task_complete_hook(
    task: &Task,
    cx: &mut App,
    on_done: impl FnOnce(bool, &mut App) + 'static,
) {
    let Some(hooks) = PluginHooksGlobal::global(cx).filter(PluginHooksGlobal::is_active) else {
        on_done(true, cx);
        return;
    };
    hooks.approve_completions(vec![task.clone()], cx, move |allowed, _, cx| on_done(allowed, cx));
}

/// Desktop callers revalidate a task after the asynchronous plugin decision.
/// Keep `run_before_task_complete_hook` available to store-independent hosts.
pub fn run_checked_completion_hook(
    store: Rc<Store>,
    task: &Task,
    cx: &mut App,
    on_done: impl FnOnce(bool, &mut App) + 'static,
) {
    let Some(hooks) = PluginHooksGlobal::global(cx).filter(PluginHooksGlobal::is_active) else {
        on_done(true, cx);
        return;
    };
    hooks.approve_current(store, vec![task.clone()], cx, move |allowed, _, cx| on_done(allowed, cx));
}

impl PluginHooksGlobal {
    /// A sync or another window may already have advanced a recurrence. Only
    /// apply the decision to the exact, still-writable tasks shown to the hook.
    pub fn approve_current(
        self,
        store: Rc<Store>,
        tasks: Vec<Task>,
        cx: &mut App,
        on_done: impl FnOnce(bool, &[Task], &mut App) + 'static,
    ) {
        self.approve_completions(tasks, cx, move |allowed, snapshots, cx| {
            let current = allowed && store.read_snapshot(|store| {
                for task in snapshots {
                    if task.is_closed() || task.is_deleted() || store.is_task_read_only(task.id)?
                        || store.task(task.id)?.as_ref() != Some(task)
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }).unwrap_or_else(|err| {
                crate::logging::log_error("plugin_bus", format!("cannot recheck completion: {err:#}"));
                false
            });
            on_done(current, snapshots, cx);
        });
    }

    /// Ask about every explicit completion before committing a group. Cancellation
    /// leaves the whole operation untouched, including moves accompanying a drop.
    fn approve_completions(
        self,
        tasks: Vec<Task>,
        cx: &mut App,
        on_done: impl FnOnce(bool, &[Task], &mut App) + 'static,
    ) {
        let decision = cx.background_spawn(async move {
            for task in &tasks {
                match self.run_before_task_complete(task_to_hook_json(task)) {
                    Ok(PluginHookDecision::Cancel(reason)) => return (Some(reason), tasks),
                    Ok(PluginHookDecision::Allow | PluginHookDecision::Modify(_)) => {}
                    Err(err) => crate::logging::log_error(
                        "plugin_bus", format!("plugin beforeTaskComplete hook failed: {err:#}"),
                    ),
                }
            }
            (None, tasks)
        });
        cx.spawn(async move |cx| {
            let (reason, tasks) = decision.await;
            cx.update(|cx| {
                if let Some(reason) = reason {
                    push_hook_cancel_toast(&reason, i18n::t(cx).plugins_task_complete_cancelled, cx);
                    on_done(false, &tasks, cx);
                } else {
                    on_done(true, &tasks, cx);
                }
            });
        }).detach();
    }
}

/// Callback type for dispatching asynchronous plugin search queries without coupling UI crates to `plugin_ui`.
pub type PluginSearchFn = Rc<dyn Fn(String, Option<WindowId>, &mut App) -> gpui::Task<Vec<PluginSearchHit>>>;

/// Global dispatcher registered by `PluginHost` so `SearchModal` can trigger plugin searches cleanly.
pub struct PluginSearchDispatcher(pub PluginSearchFn);

impl Global for PluginSearchDispatcher {}

pub fn set_plugin_search_dispatcher(dispatcher: Option<PluginSearchFn>, cx: &mut App) {
    match dispatcher {
        Some(f) => cx.set_global(PluginSearchDispatcher(f)),
        None => {
            if cx.has_global::<PluginSearchDispatcher>() {
                cx.remove_global::<PluginSearchDispatcher>();
            }
        }
    }
}

/// The requesting modal owns the task, including cancellation and result delivery.
pub fn dispatch_plugin_search(query: String, origin: Option<WindowId>, cx: &mut App) -> Option<gpui::Task<Vec<PluginSearchHit>>> {
    let dispatcher = cx.try_global::<PluginSearchDispatcher>()?.0.clone();
    Some(dispatcher(query, origin, cx))
}

/// Extracts a transformed quick-add string returned by a `quickAddTransform` plugin hook.
pub fn extract_transformed_quick_add(val: &serde_json::Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    if let Some(obj) = val.as_object() {
        for key in ["text", "input", "title"] {
            if let Some(s) = obj.get(key).and_then(serde_json::Value::as_str) {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    None
}

/// Builds the `beforeTaskCreate` JSON draft using the exact typed > picked > defaults precedence
/// of quick-add creation (`View::All`), including user `task_defaults`.
pub fn build_quick_add_draft_json(
    text: &str,
    picked_date: Option<NaiveDate>,
    picked_priority: Option<Priority>,
    picked_list: Option<Option<Id>>,
    lists: &[fern_core::List],
    preferences: &fern_core::Preferences,
    horizons_enabled: bool,
) -> serde_json::Value {
    let options = fern_core::quick_add::QuickAddOptions {
        date: picked_date,
        priority: picked_priority,
        list: picked_list,
        ..Default::default()
    };
    let (draft, top) = options.resolve(
        text, &fern_core::View::All, lists, preferences,
        chrono::Local::now().date_naive(), horizons_enabled,
    );
    let mut json = task_draft_to_hook_json(&draft, top);
    // Keep the system-wide Quick Add's original optional-field shape for plugins.
    if let Some(obj) = json.as_object_mut() {
        obj.remove("scheduleBucket");
    }
    json
}

/// Output item produced by [`run_quick_add_hooks`] for each non-cancelled line.
pub enum QuickAddCreation {
    Draft { draft: Box<TaskDraft>, top: bool },
    RawLine(String),
}

/// Runs `quickAddTransform` and `beforeTaskCreate` plugin hooks off the UI thread for a batch of
/// quick-add input lines, calling `on_each` for each accepted task and `on_finished(created_any, cx)`
/// once all lines complete.
#[allow(clippy::too_many_arguments)]
pub fn run_quick_add_hooks(
    lines: Vec<String>,
    picked_date: Option<NaiveDate>,
    picked_priority: Option<Priority>,
    picked_list: Option<Option<Id>>,
    lists: Vec<fern_core::List>,
    preferences: fern_core::Preferences,
    cx: &mut App,
    mut on_each: impl FnMut(QuickAddCreation, &mut App) + 'static,
    on_finished: impl FnOnce(bool, &mut App) + 'static,
) {
    run_quick_add_hooks_with_parent(
        lines, picked_date, picked_priority, picked_list, lists, preferences, cx,
        move |item, _, cx| {
            on_each(item, cx);
            true
        },
        move |created, _, cx| on_finished(created, cx),
    );
}

/// The desktop reports whether each write committed. Keep the original text
/// of every unsaved line. A hook can cancel when no prompt editor is free.
#[allow(clippy::too_many_arguments)]
pub fn run_quick_add_hooks_with_parent(
    lines: Vec<String>,
    picked_date: Option<NaiveDate>,
    picked_priority: Option<Priority>,
    picked_list: Option<Option<Id>>,
    lists: Vec<fern_core::List>,
    preferences: fern_core::Preferences,
    cx: &mut App,
    mut on_each: impl FnMut(QuickAddCreation, Option<Id>, &mut App) -> bool + 'static,
    on_finished: impl FnOnce(bool, Vec<String>, &mut App) + 'static,
) {
    let mut created_any = false;
    let mut failed = Vec::new();
    let Some(hooks) = PluginHooksGlobal::global(cx).filter(PluginHooksGlobal::is_active) else {
        for line in lines {
            if on_each(QuickAddCreation::RawLine(line.clone()), None, cx) {
                created_any = true;
            } else {
                failed.push(line);
            }
        }
        on_finished(created_any, failed, cx);
        return;
    };
    let horizons_on = crate::active_preferences::ActivePreferences::get(cx).horizons_enabled;
    cx.spawn(async move |cx| {
        let mut lines = lines.into_iter();
        for original in lines.by_ref() {
            let line = original.clone();
            let hooks_t = hooks.clone();
            let raw_line = line.clone();
            let transform = cx
                .background_spawn(async move {
                    hooks_t.run_quick_add_transform(raw_line)
                })
                .await;
            let transformed = match transform {
                Ok(PluginHookDecision::Cancel(reason)) => {
                    cx.update(|cx| {
                        let fallback = i18n::t(cx).plugins_task_create_cancelled;
                        push_hook_cancel_toast(&reason, fallback, cx);
                    });
                    failed.push(original);
                    continue;
                }
                Ok(PluginHookDecision::Modify(val)) => {
                    extract_transformed_quick_add(&val).unwrap_or(line)
                }
                Ok(PluginHookDecision::Allow) => line,
                Err(err) => {
                    crate::logging::log_error("plugin_bus", format!("plugin quickAddTransform hook failed: {err:#}"));
                    failed.push(original);
                    break;
                }
            };

            let draft_json = build_quick_add_draft_json(
                &transformed,
                picked_date,
                picked_priority,
                picked_list,
                &lists,
                &preferences,
                horizons_on,
            );
            let hooks_c = hooks.clone();
            let before_res = cx
                .background_spawn(async move { hooks_c.run_before_task_create(draft_json) })
                .await;
            let modified = match before_res {
                Ok(PluginHookDecision::Cancel(reason)) => {
                    cx.update(|cx| {
                        let fallback = i18n::t(cx).plugins_task_create_cancelled;
                        push_hook_cancel_toast(&reason, fallback, cx);
                    });
                    failed.push(original);
                    continue;
                }
                Ok(PluginHookDecision::Modify(json)) => {
                    parse_hook_creation(&json, !preferences.task_defaults.add_to_bottom)
                        .map_err(|err| crate::logging::log_error(
                            "plugin_bus", format!("plugin beforeTaskCreate returned invalid draft: {err:#}"),
                        )).ok()
                }
                Ok(PluginHookDecision::Allow) => None,
                Err(err) => {
                    crate::logging::log_error("plugin_bus", format!("plugin beforeTaskCreate hook failed: {err:#}"));
                    failed.push(original);
                    break;
                }
            };
            let (item, parent) = match modified {
                Some((draft, top, parent)) => (QuickAddCreation::Draft { draft: Box::new(draft), top }, parent),
                None => (QuickAddCreation::RawLine(transformed), None),
            };
            if cx.update(|cx| on_each(item, parent, cx)) {
                created_any = true;
            } else {
                failed.push(original);
            }
        }
        // A missing worker reply stops the batch at the first unanswered
        // hook. Keep its original line and the unprocessed tail for retry.
        failed.extend(lines);
        cx.update(|cx| on_finished(created_any, failed, cx));
    })
    .detach();
}

pub use fern_core::plugin_task::{
    draft_to_json as task_draft_to_hook_json,
    parse_draft as parse_task_draft_from_hook_json,
};

/// Parse both pieces of a hook decision, keeping the existing two-field API
/// available to clients that only need the draft for preview.
pub fn parse_hook_creation(input: &serde_json::Value, default_top: bool) -> Result<(TaskDraft, bool, Option<Id>)> {
    let (draft, top) = parse_task_draft_from_hook_json(input, default_top)?;
    Ok((draft, top, fern_core::plugin_task::parent_id(input)?))
}

#[cfg(test)]
mod tests {
    use chrono::NaiveTime;
    use fern_core::{Horizon, ScheduleBucket};
    use std::sync::atomic::{AtomicBool, Ordering};

    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn plugin_hooks_global_dispatches_and_respects_active_check(cx: &mut TestAppContext) {
        let active = Arc::new(AtomicBool::new(true));
        let active_flag = Arc::clone(&active);

        cx.update(|cx| {
            assert!(PluginHooksGlobal::global(cx).is_none());
            let hooks = PluginHooksGlobal::new(
                Arc::new(|mut draft| {
                    if let Some(obj) = draft.as_object_mut() {
                        obj.insert("title".into(), serde_json::json!("Transformed"));
                    }
                    Ok(PluginHookDecision::Modify(draft))
                }),
                Arc::new(|task| {
                    if task.get("title").and_then(|v| v.as_str()) == Some("Blocked") {
                        Ok(PluginHookDecision::Cancel("not allowed".into()))
                    } else {
                        Ok(PluginHookDecision::Allow)
                    }
                }),
                Arc::new(|raw| {
                    let s = raw.as_str().unwrap_or_default();
                    Ok(PluginHookDecision::Modify(serde_json::json!(format!("{s} #auto"))))
                }),
            )
            .with_active_check(Arc::new(move || active_flag.load(Ordering::Relaxed)));
            PluginHooksGlobal::set_global(hooks, cx);
        });

        let cloned = cx.update(|cx| PluginHooksGlobal::global(cx)).expect("global must exist");
        assert!(cloned.is_active());
        assert_eq!(
            cloned.run_before_task_create(serde_json::json!({"title": "Init"})).unwrap(),
            PluginHookDecision::Modify(serde_json::json!({"title": "Transformed"}))
        );
        assert_eq!(
            cloned.run_before_task_complete(serde_json::json!({"title": "Blocked"})).unwrap(),
            PluginHookDecision::Cancel("not allowed".into())
        );
        assert_eq!(
            cloned.run_quick_add_transform("Buy milk").unwrap(),
            PluginHookDecision::Modify(serde_json::json!("Buy milk #auto"))
        );

        // When active check turns false (e.g., Safe Mode), all hooks short-circuit to Allow.
        active.store(false, Ordering::Relaxed);
        assert!(!cloned.is_active());
        assert_eq!(
            cloned.run_before_task_complete(serde_json::json!({"title": "Blocked"})).unwrap(),
            PluginHookDecision::Allow
        );

        cx.update(PluginHooksGlobal::clear_global);
        assert!(cx.update(|cx| PluginHooksGlobal::global(cx)).is_none());

        // Verify task_to_hook_json includes canonical plugin fields.
        let store = fern_core::Store::open_in_memory().unwrap();
        let task = store.add_task("Hook payload").unwrap();
        let json = task_to_hook_json(&task);
        assert_eq!(json["id"], task.id.to_string());
        assert_eq!(json["title"], "Hook payload");
        assert_eq!(json["scheduleBucket"], "none");
        assert_eq!(json["completed"], false);

        // Verify task_draft_to_hook_json <-> parse_task_draft_from_hook_json round-trip.
        let draft = TaskDraft {
            title: "Draft payload".into(),
            notes: "Details".into(),
            priority: Priority::High,
            due_date: NaiveDate::from_ymd_opt(2026, 12, 5),
            due_time: NaiveTime::from_hms_opt(14, 30, 0),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 1),
            schedule_bucket: ScheduleBucket::Evening,
            tags: vec!["ops".into()],
            reminders: vec![0, 15],
            ..Default::default()
        };
        let draft_json = task_draft_to_hook_json(&draft, false);
        let (parsed, top) = parse_task_draft_from_hook_json(&draft_json, true).unwrap();
        assert!(!top);
        assert_eq!(parsed.title, "Draft payload");
        assert_eq!(parsed.notes, "Details");
        assert_eq!(parsed.priority, Priority::High);
        assert_eq!(parsed.due_date, draft.due_date);
        assert_eq!(parsed.due_time, draft.due_time);
        assert_eq!(parsed.start_date, draft.start_date);
        assert_eq!(parsed.schedule_bucket, ScheduleBucket::Evening);
        assert_eq!(parsed.tags, vec!["ops".to_owned()]);
        assert_eq!(parsed.reminders, vec![0, 15]);

        // Verify horizon & deadline serialization & parsing in plugin hook JSON.
        let w48 = Horizon::Week { year: 2026, week: 48 };
        let dl = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let h_task = store
            .create_task(
                TaskDraft {
                    title: "Horizon hook".into(),
                    horizon: Some(w48),
                    deadline: Some(dl),
                    ..Default::default()
                },
                true,
            )
            .unwrap();
        let h_json = task_to_hook_json(&h_task);
        assert_eq!(h_json["horizon"], "W2026-48");
        assert_eq!(h_json["deadline"], "2026-12-18");
        assert_eq!(json["horizon"], serde_json::Value::Null);
        assert_eq!(json["deadline"], serde_json::Value::Null);

        let h_draft = TaskDraft {
            title: "Horizon draft".into(),
            horizon: Some(w48),
            deadline: Some(dl),
            ..Default::default()
        };
        let h_draft_json = task_draft_to_hook_json(&h_draft, true);
        assert_eq!(h_draft_json["horizon"], "W2026-48");
        assert_eq!(h_draft_json["deadline"], "2026-12-18");
        let (parsed_h, _) = parse_task_draft_from_hook_json(&h_draft_json, true).unwrap();
        assert_eq!(parsed_h.horizon, Some(w48));
        assert_eq!(parsed_h.deadline, Some(dl));
        assert!(
            parse_task_draft_from_hook_json(&serde_json::json!({"title": "Bad", "horizon": "W2025-53"}), true)
                .is_err()
        );
    }
}
