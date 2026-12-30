//! Scoped cross-window/cross-view data invalidation via [`DataVersion`] and [`ViewRefreshState`].

use std::cell::Cell;
use std::ops::BitOr;

use gpui::{App, EntityId, Global};

const DOMAIN_COUNT: usize = 6;

/// Coarse data domains carried in [`DataVersion`] so views ignore edits outside their scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataScope(u16);

impl DataScope {
    pub const NONE: Self = Self(0);
    pub const TASKS: Self = Self(1 << 0);
    pub const LISTS: Self = Self(1 << 1);
    pub const HABITS: Self = Self(1 << 2);
    pub const FOCUS: Self = Self(1 << 3);
    pub const COUNTDOWN: Self = Self(1 << 4);
    pub const PREFS: Self = Self(1 << 5);
    pub const ALL: Self = Self((1 << DOMAIN_COUNT) - 1);

    pub const fn bits(self) -> u16 {
        self.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl BitOr for DataScope {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

/// GPUI can coalesce multiple global notifications. For each domain we only
/// need the newest revision and the revision just before the current writer's
/// run. One of those is the newest change by anyone other than an observer.
#[derive(Clone, Copy, Default)]
struct DomainRevision {
    revision: u64,
    writer: Option<EntityId>,
    before_writer: u64,
}

impl DomainRevision {
    fn advance(&mut self, writer: Option<EntityId>) {
        if self.writer != writer {
            self.before_writer = self.revision;
            self.writer = writer;
        }
        self.revision += 1;
    }

    fn external_to(&self, observer: EntityId) -> u64 {
        if self.writer == Some(observer) { self.before_writer } else { self.revision }
    }
}

/// Application-wide commit sequence. Memory usage is independent of the
/// number of edits and the lifetime of windows and editors.
#[derive(Default)]
pub struct DataVersion {
    revision: u64,
    domains: [DomainRevision; DOMAIN_COUNT],
    // Unscoped observers skip a notification only if they made every edit
    // in that GPUI delivery. Keep the delivered value until the next write.
    pending: Cell<bool>,
    sole_writer: Option<EntityId>,
}

impl Global for DataVersion {}

impl DataVersion {
    pub fn revision(cx: &App) -> u64 {
        cx.try_global::<Self>().map_or(0, |data| data.revision)
    }

    pub fn snapshot(cx: &App) -> [u64; DOMAIN_COUNT] {
        cx.try_global::<Self>().map_or([0; DOMAIN_COUNT], |data| data.domains.map(|domain| domain.revision))
    }

    fn publish(writer: Option<EntityId>, scope: DataScope, cx: &mut App) {
        let data = cx.default_global::<Self>();
        data.revision += 1;
        let revision = data.revision;
        if !data.pending.replace(true) {
            data.sole_writer = writer;
        } else if data.sole_writer != writer {
            data.sole_writer = None;
        }
        for (index, domain) in data.domains.iter_mut().enumerate() {
            if scope == DataScope::NONE || scope.bits() & (1 << index) != 0 {
                domain.advance(writer);
            }
        }
        // The global notification is queued before this callback. A write
        // from inside an observer extends the batch through its own delivery.
        cx.defer(move |cx| {
            if let Some(data) = cx.try_global::<Self>()
                && data.revision == revision
            {
                data.pending.set(false);
            }
        });
    }
}

/// Publish a committed external change (e.g. CLI reload or a sync batch).
pub fn data_reloaded(cx: &mut App) {
    DataVersion::publish(None, DataScope::ALL, cx);
}

pub fn data_changed(by: EntityId, cx: &mut App) {
    data_changed_scoped(by, DataScope::ALL, cx);
}

pub fn data_changed_scoped(by: EntityId, scope: DataScope, cx: &mut App) {
    DataVersion::publish(Some(by), scope, cx);
}

/// Whether any change in this notification originated outside the observer.
pub fn changed_elsewhere(observer: EntityId, cx: &App) -> bool {
    cx.try_global::<DataVersion>().is_some_and(|data| data.revision > 0 && data.sole_writer != Some(observer))
}

/// Tracks active visibility, deferred dirty state, and seen per-domain versions for a workspace view.
#[derive(Clone, Debug)]
pub struct ViewRefreshState {
    active: bool,
    dirty: bool,
    scope: DataScope,
    seen_versions: [u64; DOMAIN_COUNT],
}

impl ViewRefreshState {
    pub fn new(active: bool, scope: DataScope, cx: &App) -> Self {
        Self { active, dirty: !active, scope, seen_versions: DataVersion::snapshot(cx) }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Marks the view clean after loading from `Store`.
    pub fn mark_clean(&mut self, cx: &App) {
        self.dirty = false;
        self.seen_versions = DataVersion::snapshot(cx);
    }

    /// Evaluates a `DataVersion` global update for `observer`.
    /// Returns `true` if the view is active and at least one subscribed domain advanced.
    pub fn on_data_version(&mut self, observer: EntityId, cx: &App) -> bool {
        if !self.observe_pending(observer, cx) {
            return false;
        }
        self.mark_clean(cx);
        true
    }

    /// For fallible or asynchronous reads, acknowledge the revision only when
    /// the view has installed a complete replacement snapshot.
    pub fn observe_pending(&mut self, observer: EntityId, cx: &App) -> bool {
        let Some(data) = cx.try_global::<DataVersion>() else { return false };
        let relevant = data.domains.iter().enumerate().any(|(idx, domain)| {
            self.scope.bits() & (1 << idx) != 0 && domain.external_to(observer) > self.seen_versions[idx]
        });
        if !relevant {
            return false;
        }
        self.mark_dirty();
        self.active
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Handles an unconditional external sync trigger (e.g. server sync or Settings close).
    /// Returns `true` if the view is currently active and should reload now; otherwise flags `dirty`.
    pub fn mark_dirty_or_reload(&mut self) -> bool {
        if self.active {
            self.dirty = false;
            true
        } else {
            self.dirty = true;
            false
        }
    }

    /// Switches active state and returns `true` when transitioning to active with pending changes.
    pub fn set_active(&mut self, active: bool, cx: &App) -> bool {
        if self.set_active_pending(active) {
            self.mark_clean(cx);
            true
        } else {
            false
        }
    }

    /// Switch visibility while leaving acknowledgement to `mark_clean`.
    pub fn set_active_pending(&mut self, active: bool) -> bool {
        self.active = active;
        active && self.dirty
    }
}

#[cfg(test)]
mod tests {
    use gpui::AppContext as _;

    use super::*;

    struct DummyView;

    #[gpui::test]
    fn scoped_notifications_filter_unrelated_domains_and_defer_inactive_views(cx: &mut gpui::TestAppContext) {
        let emitter_a = cx.update(|cx| cx.new(|_| DummyView)).entity_id();
        let observer_habits = cx.update(|cx| cx.new(|_| DummyView)).entity_id();
        let observer_countdown = cx.update(|cx| cx.new(|_| DummyView)).entity_id();

        cx.update(|cx| {
            let mut active_habits = ViewRefreshState::new(true, DataScope::HABITS | DataScope::PREFS, cx);
            let mut inactive_countdown = ViewRefreshState::new(false, DataScope::COUNTDOWN | DataScope::PREFS, cx);
            inactive_countdown.mark_clean(cx);

            // 1. Mutate TASKS -> neither HABITS nor COUNTDOWN cares.
            data_changed_scoped(emitter_a, DataScope::TASKS, cx);
            assert!(!active_habits.on_data_version(observer_habits, cx));
            assert!(!inactive_countdown.on_data_version(observer_countdown, cx));
            assert!(!inactive_countdown.is_dirty());

            // 2. Self-mutation of HABITS by observer_habits does not reload observer_habits.
            data_changed_scoped(observer_habits, DataScope::HABITS, cx);
            assert!(!active_habits.on_data_version(observer_habits, cx));

            // 3. Peer mutation of HABITS triggers active_habits immediately.
            data_changed_scoped(emitter_a, DataScope::HABITS, cx);
            assert!(active_habits.on_data_version(observer_habits, cx));
            assert!(!active_habits.on_data_version(observer_habits, cx));

            // 4. Countdown mutation followed immediately by unrelated TASKS mutation
            //    never shadows the pending COUNTDOWN reload for the inactive countdown view.
            data_changed_scoped(emitter_a, DataScope::COUNTDOWN, cx);
            assert!(!inactive_countdown.on_data_version(observer_countdown, cx));
            assert!(inactive_countdown.is_dirty());
            data_changed_scoped(emitter_a, DataScope::TASKS, cx);
            assert!(!inactive_countdown.on_data_version(observer_countdown, cx));
            assert!(inactive_countdown.set_active(true, cx));
            assert!(!inactive_countdown.is_dirty());
        });
    }

    #[gpui::test]
    fn coalesced_commits_keep_every_peer_visible(cx: &mut gpui::TestAppContext) {
        let (a, b) = cx.update(|cx| (cx.new(|_| DummyView), cx.new(|_| DummyView)));
        let (a, b) = (a.entity_id(), b.entity_id());
        let deliveries = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = deliveries.clone();
        let _watch = cx.update(|cx| {
            let mut first = ViewRefreshState::new(true, DataScope::TASKS, cx);
            let mut second = first.clone();
            cx.observe_global::<DataVersion>(move |cx| {
                observed.borrow_mut().push((
                    DataVersion::revision(cx),
                    first.on_data_version(a, cx),
                    second.on_data_version(b, cx),
                    changed_elsewhere(a, cx),
                    changed_elsewhere(b, cx),
                ));
            })
        });
        cx.update(|cx| {
            for i in 0..100 {
                data_changed_scoped(if i % 2 == 0 { a } else { b }, DataScope::TASKS, cx);
                assert_eq!(DataVersion::revision(cx), i + 1);
            }
        });
        cx.update(|cx| data_changed_scoped(b, DataScope::TASKS, cx));
        cx.update(|cx| {
            data_reloaded(cx);
            data_changed(a, cx);
        });
        assert_eq!(
            *deliveries.borrow(),
            [(100, true, true, true, true), (101, true, false, true, false), (103, true, true, true, true),]
        );
    }

    #[gpui::test]
    fn pending_peer_revision_survives_own_writes_and_late_ack(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let a = cx.new(|_| DummyView).entity_id();
            let b = cx.new(|_| DummyView).entity_id();
            let mut tasks = ViewRefreshState::new(true, DataScope::TASKS, cx);
            let mut lists = ViewRefreshState::new(true, DataScope::LISTS, cx);
            data_changed_scoped(b, DataScope::TASKS, cx);
            data_changed_scoped(a, DataScope::LISTS, cx);
            data_changed_scoped(a, DataScope::TASKS, cx);
            data_changed_scoped(a, DataScope::TASKS, cx);
            assert!(tasks.observe_pending(a, cx));
            assert!(!lists.observe_pending(a, cx));
            assert!(tasks.is_dirty());
            tasks.mark_clean(cx);
            data_changed_scoped(a, DataScope::TASKS, cx);
            assert!(!tasks.observe_pending(a, cx));
            assert!(!tasks.is_dirty());
        });
    }
}
