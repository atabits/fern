//! Mixing sections with projects is a local layout choice. OPEN, PINS and
//! SMART_PINS remain authoritative for membership and their own relative order.
//! A session from an older build has no interleaving information.
use super::*;

#[derive(Default)]
pub(super) struct TabOrder {
    pub(super) pinned: Vec<Route>,
    pub(super) ordinary: Vec<Route>,
}

impl TabOrder {
    /// Older clients can change project or pin order. Use the current canonical
    /// subsequences in their slots. Only ordinary sections have no other order.
    fn apply(slots: &[Route], live: &mut [Route], pinned: bool) {
        if slots.is_empty() || live.len() < 2 {
            return;
        }
        let mut remaining: HashSet<_> = live.iter().copied().collect();
        let mut row: Vec<_> = slots.iter().copied().filter(|r| remaining.remove(r)).collect();
        row.extend(live.iter().copied().filter(|r| remaining.contains(r)));
        let mut projects = live.iter().filter(|r| matches!(r, Route::Project(_)));
        let mut sections = live.iter().filter(|r| !matches!(r, Route::Project(_)));
        for place in &mut row {
            if matches!(place, Route::Project(_)) {
                if let Some(&project) = projects.next() {
                    *place = project;
                }
            } else if pinned && let Some(&section) = sections.next() {
                *place = section;
            }
        }
        if row.len() == live.len() {
            live.copy_from_slice(&row);
        }
    }

    pub(super) fn arrange(&self, tabs: &mut [Route], pins: usize) {
        let (fixed, regular) = tabs.split_at_mut(pins);
        Self::apply(&self.pinned, fixed, true);
        Self::apply(&self.ordinary, regular, false);
    }

    fn record(&mut self, lane: &[Route], pinned: bool) {
        let slots = if pinned { &mut self.pinned } else { &mut self.ordinary };
        // Keep a temporarily hidden filter's slot during sync. Closed tabs
        // are never reopened by these hints. Bound historical metadata.
        let live: HashSet<_> = lane.iter().copied().collect();
        let mut ordered = lane.iter().copied();
        if slots.len() > lane.len() + 128 {
            slots.clear();
        }
        for slot in slots.iter_mut().filter(|r| live.contains(&**r)) {
            if let Some(next) = ordered.next() {
                *slot = next;
            }
        }
        slots.extend(ordered);
    }
}

impl TodoView {
    pub(super) fn adjacent_tab(&self, route: Route, delta: isize) -> Option<Route> {
        let row = self.tab_routes();
        let index = row.iter().position(|&item| item == route)?;
        let next = *row.get(index.checked_add_signed(delta)?)?;
        (next != Route::Current && route != Route::Current
            && self.route_pinned(route) == self.route_pinned(next)).then_some(next)
    }

    /// Pointer, menu and keyboard all commit the same single move, by identity.
    /// During the gesture no project, setting, selection or draft is modified.
    pub(super) fn reorder_tab(&mut self, source: Route, target: Route, cx: &mut Context<Self>) -> bool {
        let pinned = self.route_pinned(source);
        if source == target || pinned != self.route_pinned(target)
            || source == Route::Current || target == Route::Current
        {
            return false;
        }
        let mut row = self.tab_routes();
        let pins = self.projects.pins.len() + self.projects.smart.len();
        let lane = if pinned { &mut row[..pins] } else { &mut row[pins..] };
        let Some(from) = lane.iter().position(|r| *r == source) else { return false };
        let Some(to) = lane.iter().position(|r| *r == target) else { return false };
        let segment = &mut lane[from.min(to)..=from.max(to)];
        if segment.contains(&Route::Current)
            || segment.iter().any(|r| matches!(r, Route::Project(id) if self.is_list_archived(*id)))
        {
            return false;
        }
        let step = if from < to { 1 } else { -1 };
        match source {
            Route::Project(id) => {
                // Project-only storage uses the last crossed project as target.
                let mut crossed = segment.iter().filter_map(|r| match *r {
                    Route::Project(other) if other != id => Some(other),
                    _ => None,
                });
                let project = if from < to { crossed.next_back() } else { crossed.next() };
                if let Some(other) = project {
                    if !self.move_project_tab(id, other, cx) {
                        return false;
                    }
                } else if !self.keep_tab(id, cx) {
                    return false;
                }
            }
            _ if pinned => {
                let count = segment.iter().filter(|r| !matches!(r, Route::Project(_))).count() - 1;
                if count > 0 {
                    self.change_smart_pin(source, Some(step * count as isize), cx);
                    if self.projects.save_failed {
                        return false;
                    }
                }
            }
            _ => {}
        }
        if from < to {
            segment.rotate_left(1);
        } else {
            segment.rotate_right(1);
        }
        self.projects.order.record(lane, pinned);
        self.projects.reveal.set(None);
        cx.notify();
        true
    }
}
