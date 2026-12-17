//! Consistent task, project and tag reads for views that keep a local cache.

use fern_core::{List, Store, Tag, Task};
use fern_i18n as i18n;
use ui::Tooltip;
use ui::prelude::*;

pub struct TaskSnapshot {
    pub tasks: Vec<Task>,
    pub lists: Vec<List>,
    pub tags: Vec<Tag>,
}

impl TaskSnapshot {
    pub fn load(store: &Store) -> anyhow::Result<Self> {
        store.read_snapshot(|store| {
            Ok(Self {
                tasks: store.tasks()?,
                lists: store.lists()?,
                tags: store.tags()?,
            })
        })
    }
}

/// Keep this separate from transient edit errors until a complete read succeeds.
pub fn report_error(scope: &str, err: &anyhow::Error) -> String {
    let detail = crate::diagnostics::redact_sensitive(&format!("{err:#}"));
    crate::logging::log_error(scope, format!("failed to read task snapshot: {detail}"));
    detail
}

pub fn retry_banner<T: 'static>(
    detail: &str,
    retry: fn(&mut T, &mut Context<T>),
    cx: &mut Context<T>,
) -> impl IntoElement + use<T> {
    let strings = i18n::t(cx);
    let text = format!("{} · {detail}", strings.task_read_failed);
    h_flex()
        .w_full()
        .min_w_0()
        .flex_none()
        .gap_2()
        .px_3()
        .py_1()
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(Label::new(text.clone()).truncate().color(Color::Error)),
        )
        .child(
            Button::new("retry-task-read", strings.retry)
                .variant(ButtonVariant::Ghost)
                .tooltip(Tooltip::text(text))
                .on_click(cx.listener(move |this, _, _, cx| retry(this, cx))),
        )
}
