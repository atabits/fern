//! Visual continuity for virtual rows. The list owns layout and scroll anchoring.
//! A removed row leaves only a noninteractive title, never a second task editor.

use super::*;
use ui::motion::{self, Instant};

struct Departing {
    origin: Point<Pixels>,
    width: Pixels,
    title: SharedString,
    start: Instant,
}

#[derive(Default)]
pub(super) struct ListMotion {
    view: Option<View>,
    pub(super) scope: usize,
    revision: u64,
    arrivals: HashMap<Id, Instant>,
    removed: Vec<Departing>,
    completing: HashSet<Id>,
    wheel: Option<Wheel>,
}

struct Wheel {
    start: Instant,
    distance: f32,
    applied: f32,
}

impl Wheel {
    fn push(&mut self, amount: f32, now: Instant) {
        let residual = self.distance - self.applied;
        self.distance = if residual.signum() == amount.signum() { residual + amount } else { amount };
        self.applied = 0.;
        self.start = now;
    }

    fn step(&mut self, now: Instant) -> (f32, bool) {
        let t = motion::elapsed(self.start, now, motion::FAST);
        let next = motion::ease(t) * self.distance;
        let delta = next - self.applied;
        self.applied = next;
        (delta, t < 1.)
    }
}

fn task_id(entry: &ListEntry) -> Option<Id> {
    match entry {
        ListEntry::Row(Row::Task { task, .. }) => Some(task.id),
        _ => None,
    }
}

impl TodoView {
    pub(super) fn track_list_changes(&mut self, entries: &[ListEntry], cx: &App) {
        let motion = &mut self.list_motion;
        let completing = std::mem::replace(&mut motion.completing, self.completing.keys().copied().collect());
        if motion.view.as_ref() != Some(&self.view) || cx.reduce_motion() {
            motion.view = Some(self.view.clone());
            motion.scope = motion.scope.wrapping_add(1);
            motion.arrivals.clear();
            motion.removed.clear();
            motion.wheel = None;
            return;
        }
        let old = &self.list_entries;
        if old.len() == entries.len() && old.iter().zip(entries).all(|(a, b)| a.same_item(b)) {
            return;
        }
        motion.revision = motion.revision.wrapping_add(1);
        let now = cx.background_executor().now();
        let before: HashSet<_> = old.iter().filter_map(task_id).collect();
        let after: HashSet<_> = entries.iter().filter_map(task_id).collect();
        // If a partially clipped anchor is removed, GPUI resets its successor to
        // the viewport edge. Do not animate from the discarded fractional offset.
        let top = self.list_state.logical_scroll_top();
        if top.offset_in_item > px(0.) && old.get(top.item_ix).and_then(task_id).is_some_and(|id| !after.contains(&id)) {
            motion.scope = motion.scope.wrapping_add(1);
            motion.removed.clear();
            motion.wheel = None;
            return;
        }
        if after.len().saturating_sub(before.len()) <= 64 {
            for id in after.difference(&before) {
                motion.arrivals.insert(*id, now);
            }
        }
        let viewport = self.list_state.viewport_bounds();
        for (&ix, &bounds) in self.list_entry_bounds.borrow().iter() {
            let Some(ListEntry::Row(Row::Task { task, depth, .. })) = old.get(ix) else { continue };
            if after.contains(&task.id) || completing.contains(&task.id) || crate::completion_mark::settling(task.id, cx).is_some()
                || !bounds.intersects(&viewport) {
                continue;
            }
            let inset = GUTTER + 16. + ROW_ICON_GAP + *depth as f32 * INDENT;
            motion.removed.push(Departing {
                origin: bounds.origin - viewport.origin + gpui::point(px(inset), px(9.)),
                width: (bounds.size.width - px(inset)).max(px(0.)),
                title: task.title.clone().into(),
                start: now,
            });
        }
    }

    pub(super) fn tick_list_motion(&mut self, window: &Window, cx: &App) {
        let motion = &mut self.list_motion;
        let now = cx.background_executor().now();
        motion.arrivals.retain(|_, start| !cx.reduce_motion() && now.saturating_duration_since(*start) < motion::NORMAL);
        motion.removed.retain(|d| !cx.reduce_motion() && now.saturating_duration_since(d.start) < motion::FAST);
        if !motion.arrivals.is_empty() || !motion.removed.is_empty() {
            window.request_animation_frame();
        }
        if cx.reduce_motion() || self.list_state.is_scrollbar_dragging() || cx.has_active_drag() {
            motion.wheel = None;
        } else if let Some(wheel) = &mut motion.wheel {
            let (delta, more) = wheel.step(now);
            self.list_state.scroll_by(px(delta));
            if more {
                window.request_animation_frame();
            } else {
                motion.wheel = None;
            }
        }
    }

    pub(super) fn scroll_task_list(&mut self, event: &gpui::ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let motion = &mut self.list_motion;
        let gpui::ScrollDelta::Lines(lines) = event.delta else {
            // Precise input already has its own momentum.
            motion.wheel = None;
            return;
        };
        if cx.reduce_motion() || event.modifiers.modified() || lines.x != 0. || lines.y == 0.
            || self.list_state.is_scrollbar_dragging() || cx.has_active_drag() {
            motion.wheel = None;
            return;
        }
        let now = cx.background_executor().now();
        motion.wheel.get_or_insert(Wheel { start: now, distance: 0., applied: 0. })
            .push(-lines.y * 20., now);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn departing_rows(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let removed = &self.list_motion.removed;
        if removed.is_empty() { return None; }
        let now = cx.background_executor().now();
        Some(div().absolute().inset_0().overflow_hidden().children(removed.iter().map(|d| {
            let t = motion::ease(motion::elapsed(d.start, now, motion::FAST));
            div().absolute().top(d.origin.y - px(t * 3.)).left(d.origin.x + px(LIST_COLUMN_INSET))
                .max_w(d.width).opacity((1. - t) * 0.72)
                .child(Label::new(d.title.clone()).color(Color::Muted).truncate())
        })))
    }

    pub(super) fn animate_entry(&self, ix: usize, row: gpui::Div, cx: &App) -> AnyElement {
        let Some(entry) = self.list_entries.get(ix) else { return row.into_any_element() };
        let motion = &self.list_motion;
        let mut enter = 1.;
        let id = match entry {
            ListEntry::Row(Row::Task { task, .. }) => {
                if let Some(&start) = motion.arrivals.get(&task.id) {
                    enter = motion::ease(motion::elapsed(start, cx.background_executor().now(), motion::NORMAL));
                }
                ElementId::Uuid(task.id)
            }
            ListEntry::Row(Row::Subproject { list, .. }) => ElementId::Uuid(list.id),
            ListEntry::Row(Row::Section { section, .. }) => ("moving-section", *section as usize).into(),
            ListEntry::Row(Row::Day { label, .. }) => {
                let owner = self.list_entry_ctx.get(ix).and_then(|ctx| ctx.owner);
                SharedString::from(format!("moving-day-{owner:?}-{label}")).into()
            }
            ListEntry::Habits => "moving-habits".into(),
            ListEntry::Countdowns => "moving-countdowns".into(),
            ListEntry::NewSection => "new-section".into(),
        };
        let row = motion::offset(row.opacity(0.18 + 0.82 * enter), 0., (1. - enter) * -5.);
        motion::reflow(id, motion.revision, row).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn wheel_accumulates_bursts_but_reverses_immediately() {
        let start = Instant::now();
        let mut wheel = Wheel { start, distance: 60., applied: 0. };
        let first = wheel.step(start + Duration::from_millis(32)).0;
        wheel.push(60., start + Duration::from_millis(32));
        let (last, more) = wheel.step(start + Duration::from_secs(1));
        assert_eq!(first + last, 120.);
        assert!(!more);
        wheel.push(60., start);
        wheel.push(-20., start);
        assert_eq!(wheel.step(start + motion::FAST), (-20., false));
    }
}
