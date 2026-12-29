//! Device-local shortcuts shared by the project header and the empty global search.
//! The settings contain only ordered, newline-separated IDs. Project metadata, hierarchy,
//! visibility and progress always come from the current snapshot, including after a pull.
use std::collections::HashSet;

use anyhow::Result;
use fern_core::{Id, List, Store};

const PINS: &str = "project_tabs:pins:v1";
// Normal tabs also retain a pinned project's previous slot. Changing the pin state only
// changes the pin list. Older clients can continue to read PINS and RECENT independently.
const OPEN: &str = "project_tabs:open:v1";
const RECENT: &str = "project_tabs:recent:v1";
const HISTORY: usize = 12;
const RECENT_SHOWN: usize = 5;

/// Invalidates only shortcut menus. A visit must not restart task snapshot reads.
pub struct ProjectShortcutsChanged;
impl gpui::Global for ProjectShortcutsChanged {}

#[derive(Default)]
pub struct ProjectTabs {
    pins: Vec<Id>,
    recent: Vec<Id>,
    open: Vec<Id>,
    // Only one workspace maintains the legacy single-window fallback.
    transient: bool,
    restored: bool,
    // Closing a tab never deletes or archives its project. Undo is window-local.
    closed: Vec<(Id, usize)>,
    preview: Option<Id>,
    last_batch: Vec<(Id, usize)>,
}

impl ProjectTabs {
    pub fn load(store: &Store) -> Result<Self> {
        let settings = store.settings_batch(&[PINS, RECENT, OPEN], &[])?;
        let read = |key: &str| {
            let mut seen = HashSet::new();
            settings.get(key).into_iter().flat_map(|s| s.lines())
                .filter_map(|s| s.trim().parse::<Id>().ok())
                .filter(|id| seen.insert(*id))
                .collect::<Vec<_>>()
        };
        let mut recent = read(RECENT);
        recent.truncate(HISTORY);
        Ok(Self { pins: read(PINS), recent, open: read(OPEN), ..Default::default() })
    }

    pub fn for_window(store: &Store, restore_session: bool) -> Self {
        let mut tabs = Self::load(store).unwrap_or_default();
        if !restore_session {
            tabs.transient = true;
            tabs.open.clear();
        }
        tabs
    }

    pub fn saves_session(&self) -> bool {
        !self.transient
    }

    /// Normal slots include those temporarily hidden by a shared pin.
    pub fn open_slots(&self) -> &[Id] {
        &self.open
    }

    pub fn restore_slots(&mut self, open: &[Id]) {
        let mut seen = HashSet::new();
        self.open = open.iter().copied().filter(|id| seen.insert(*id)).collect();
        self.restored = true;
    }

    pub fn save_fallback_slots(&self, store: &Store) -> Result<()> {
        if self.restored && self.saves_session() {
            Self::save(store, OPEN, &self.open)?;
        }
        Ok(())
    }

    pub fn refresh_shared(&mut self, store: &Store) -> Result<()> {
        let saved = Self::load(store)?;
        self.pins = saved.pins;
        self.recent = saved.recent;
        Ok(())
    }

    fn current(&self, store: &Store) -> Result<Self> {
        let mut saved = Self::load(store)?;
        if self.transient || self.restored {
            saved.open.clone_from(&self.open);
        }
        Ok(saved)
    }

    fn save(store: &Store, key: &str, ids: &[Id]) -> Result<()> {
        let value = ids.iter().map(Id::to_string).collect::<Vec<_>>().join("\n");
        store.set_setting(key, &value)
    }

    fn save_open(&mut self, store: &Store, open: Vec<Id>) -> Result<()> {
        if self.saves_session() {
            Self::save(store, OPEN, &open)?;
        }
        self.open = open;
        Ok(())
    }

    fn ensure_open(&mut self, store: &Store, id: Id) -> Result<()> {
        if !self.open.contains(&id) {
            let mut open = self.current(store)?.open;
            if !open.contains(&id) {
                let slot = self.closed.iter().find(|item| item.0 == id)
                    .map_or(open.len(), |item| item.1.min(open.len()));
                open.insert(slot, id);
                self.save_open(store, open)?;
            } else {
                self.open = open;
            }
        }
        self.closed.retain(|item| item.0 != id);
        Ok(())
    }

    pub fn toggle_pin(&mut self, store: &Store, id: Id) -> Result<()> {
        // Read before writing so an earlier failed load cannot erase existing shortcuts.
        let mut pins = Self::load(store)?.pins;
        if let Some(index) = pins.iter().position(|&pin| pin == id) {
            // A legacy pin might never have had a normal slot. Save it before removing
            // the pin, so a failed write cannot make the project disappear from the strip.
            self.ensure_open(store, id)?;
            pins.remove(index);
        } else {
            pins.push(id);
        }
        Self::save(store, PINS, &pins)?;
        self.pins = pins;
        if self.preview == Some(id) {
            self.preview = None;
        }
        self.closed.retain(|item| item.0 != id);
        Ok(())
    }

    pub fn resume_preview(&mut self, id: Id) {
        if !self.pins.contains(&id) && !self.open.contains(&id) {
            self.preview = Some(id);
            self.closed.retain(|entry| entry.0 != id);
        }
    }

    pub fn preview_id(&self) -> Option<Id> {
        self.preview
    }

    /// Only ordinary sidebar navigation can replace this transient slot. Neither
    /// the old OPEN key nor pinned tabs ever contain transient projects.
    pub fn preview(&mut self, store: &Store, id: Id) -> Result<()> {
        self.resume_preview(id);
        self.record_visit(store, id)
    }

    pub fn keep(&mut self, store: &Store, id: Id) -> Result<()> {
        if !self.pins.contains(&id) {
            return self.keep_local(store, id);
        }
        if self.preview == Some(id) {
            self.preview = None;
        }
        Ok(())
    }

    /// A moved tab needs its own local slot even while a shared pin is
    /// covering it. Unpinning elsewhere should reveal the destination tab.
    pub fn keep_local(&mut self, store: &Store, id: Id) -> Result<()> {
        self.ensure_open(store, id)?;
        if self.preview == Some(id) {
            self.preview = None;
        }
        Ok(())
    }

    pub fn visit(&mut self, store: &Store, id: Id) -> Result<()> {
        self.keep(store, id)?;
        self.record_visit(store, id)
    }

    /// A plain navigation in a single-page window should not populate the
    /// closed-tab history. Keep pins, hidden slots and the last undo operation.
    pub fn leave_single(&mut self, store: &Store, id: Id) -> Result<()> {
        self.remove_slot(store, id, true)
    }

    /// A transfer moves the ordinary slot without unpinning or closing the project.
    pub fn detach(&mut self, store: &Store, id: Id) -> Result<()> {
        self.remove_slot(store, id, false)?;
        self.last_batch.retain(|&(closed, _)| closed != id);
        self.closed.retain(|&(closed, _)| closed != id);
        Ok(())
    }

    fn remove_slot(&mut self, store: &Store, id: Id, keep_pinned: bool) -> Result<()> {
        if self.open.contains(&id) {
            let mut saved = self.current(store)?;
            if keep_pinned && saved.pins.contains(&id) {
                return Ok(());
            }
            saved.open.retain(|&item| item != id);
            self.save_open(store, saved.open)?;
        }
        if self.preview == Some(id) {
            self.preview = None;
        }
        Ok(())
    }

    /// Record a visit for global search without opening a hidden tab.
    pub fn record_visit(&mut self, store: &Store, id: Id) -> Result<()> {
        let mut recent = Self::load(store)?.recent;
        if recent.first() == Some(&id) {
            self.recent = recent;
            return Ok(());
        }
        recent.retain(|&previous| previous != id);
        recent.insert(0, id);
        recent.truncate(HISTORY);
        Self::save(store, RECENT, &recent)?;
        self.recent = recent;
        Ok(())
    }

    /// Pinned projects cannot be accidentally closed with the middle button or Delete.
    pub fn close(&mut self, store: &Store, id: Id) -> Result<bool> {
        Ok(self.close_many(store, &[id])? != 0)
    }

    /// Only touch the exact visible IDs the caller selected. Preserve hidden
    /// slots and re-check pins against disk. A failed write closes nothing.
    pub fn close_many(&mut self, store: &Store, ids: &[Id]) -> Result<usize> {
        let mut saved = self.current(store)?;
        let targets: HashSet<_> = ids.iter().filter(|id| !saved.pins.contains(id)).copied().collect();
        let mut removed: Vec<_> = saved.open.iter().enumerate()
            .filter(|(_, id)| targets.contains(*id))
            .map(|(index, &id)| (id, index)).collect();
        let remove_preview = self.preview.filter(|id| targets.contains(id));
        if let Some(id) = remove_preview && !saved.open.contains(&id) {
            removed.push((id, saved.open.len()));
        }
        if removed.is_empty() {
            return Ok(0);
        }
        saved.open.retain(|id| !targets.contains(id));
        self.save_open(store, saved.open)?;
        if remove_preview.is_some() {
            self.preview = None;
        }
        self.closed.retain(|entry| !targets.contains(&entry.0));
        // Reopen left-to-right so each subsequent insertion has its original index.
        self.closed.splice(0..0, removed.iter().copied());
        self.closed.truncate(HISTORY);
        self.last_batch = removed;
        Ok(self.last_batch.len())
    }

    /// One Undo reopens the entire most recent group, including groups larger
    /// than the bounded history. Never re-open deleted or archived projects.
    pub fn undo_close_many(&mut self, store: &Store, active: &HashSet<Id>) -> Result<()> {
        let saved = self.current(store)?;
        let mut open = saved.open;
        let mut skipped = 0;
        for &(id, slot) in &self.last_batch {
            if open.contains(&id) {
                continue;
            }
            if active.contains(&id) && !saved.pins.contains(&id) && self.preview != Some(id) {
                open.insert(slot.saturating_sub(skipped).min(open.len()), id);
            } else {
                // A deleted tab must not shift the next tab past an untouched neighbour.
                skipped += 1;
            }
        }
        self.save_open(store, open)?;
        self.closed.retain(|(id, _)| !self.open.contains(id) && !self.last_batch.iter().any(|item| item.0 == *id));
        self.last_batch.clear();
        Ok(())
    }

    /// Dragging or moving to the adjacent tab never crosses the pinned boundary.
    /// Hidden projects and pin placeholders retain their slots through a reorder.
    pub fn move_to(&mut self, store: &Store, id: Id, target: Id, visible: &[Id]) -> Result<()> {
        let saved = self.current(store)?;
        let pinned = saved.pins.contains(&id);
        if id == target || pinned != saved.pins.contains(&target) {
            return Ok(());
        }
        let mut order = if pinned { saved.pins.clone() } else { saved.open };
        let slots: Vec<_> = order.iter().enumerate()
            .filter(|(_, item)| visible.contains(item) && (pinned || !saved.pins.contains(item)))
            .map(|(ix, _)| ix).collect();
        let slot = |id| slots.iter().position(|&index| order[index] == id);
        let (Some(from), Some(to)) = (slot(id), slot(target)) else { return Ok(()) };
        let mut row: Vec<_> = slots.iter().map(|&index| order[index]).collect();
        row.remove(from);
        row.insert(to, id);
        for (index, item) in slots.into_iter().zip(row) {
            order[index] = item;
        }
        if pinned {
            Self::save(store, PINS, &order)?;
            self.pins = order;
        } else {
            self.save_open(store, order)?;
        }
        Ok(())
    }

    pub fn strip(&self, lists: &[List], archived: &HashSet<Id>) -> (Vec<Id>, Vec<Id>) {
        let active: HashSet<_> = lists.iter().map(|l| l.id).filter(|id| !archived.contains(id)).collect();
        let tabs = self.pins.iter().chain(self.open.iter().filter(|id| !self.pins.contains(id)))
            .chain(self.preview.iter().filter(|id| !self.open.contains(id) && !self.pins.contains(id)))
            .copied().filter(|id| active.contains(id)).collect();
        let closed = self.closed.iter().map(|item| item.0).filter(|id| active.contains(id)).collect();
        (tabs, closed)
    }

    /// Never prune the saved IDs on refresh. Projects can be absent mid-sync, or unarchived
    /// later. Only return visible shortcuts, in pin order followed by most recent first.
    pub fn visible(&self, lists: &[List], archived: &HashSet<Id>) -> (Vec<Id>, Vec<Id>) {
        if self.pins.is_empty() && self.recent.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let active: HashSet<_> = lists.iter()
            .filter(|list| !archived.contains(&list.id))
            .map(|list| list.id)
            .collect();
        let pinned = self.pins.iter().copied().filter(|id| active.contains(id)).collect();
        let recent = self.recent.iter().copied()
            .filter(|id| active.contains(id) && !self.pins.contains(id))
            .take(RECENT_SHOWN)
            .collect();
        (pinned, recent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fern_core::ListTree;

    fn visible(store: &Store) -> (Vec<Id>, Vec<Id>) {
        let lists = store.lists().unwrap();
        let archived = ListTree::build(&lists).effectively_archived_ids();
        ProjectTabs::load(store).unwrap().visible(&lists, &archived)
    }

    #[test]
    fn moving_a_pinned_tab_only_moves_its_local_slot_and_preserves_recent_visits() -> Result<()> {
        let store = Store::open_in_memory()?;
        let project = store.create_list("Studio")?.id;
        let mut source = ProjectTabs::for_window(&store, true);
        source.visit(&store, project)?;
        source.toggle_pin(&store, project)?;
        let mut destination = ProjectTabs::for_window(&store, false);
        destination.keep_local(&store, project)?;
        source.detach(&store, project)?;
        let lists = store.lists()?;
        let strip = |tabs: &ProjectTabs| tabs.strip(&lists, &HashSet::new());
        assert_eq!(strip(&source), (vec![project], vec![]));
        assert_eq!(strip(&destination), strip(&source));
        ProjectTabs::for_window(&store, false).toggle_pin(&store, project)?;
        source.refresh_shared(&store)?;
        destination.refresh_shared(&store)?;
        assert_eq!(strip(&source), (vec![], vec![]));
        assert_eq!(strip(&destination), (vec![project], vec![]));
        assert_eq!(visible(&store), (vec![], vec![project]));
        Ok(())
    }

    #[test]
    fn project_tabs_single_navigation_retains_undo_and_invisible_slots() -> Result<()> {
        let db = Store::open_in_memory()?;
        let hidden = db.create_list("Hidden")?.id;
        let current = db.create_list("Current")?.id;
        let recent = db.create_list("Closed")?.id;
        db.set_list_archived(hidden, true)?;
        let cursor = db.changes_since(0)?.1;
        let mut tabs = ProjectTabs::load(&db)?;
        for id in [hidden, current, recent] {
            tabs.visit(&db, id)?;
        }
        assert!(tabs.close(&db, recent)?);
        tabs.leave_single(&db, current)?;
        assert_eq!(ProjectTabs::load(&db)?.open, [hidden]);
        assert_eq!(tabs.closed, [(recent, 2)]);
        assert_eq!(tabs.last_batch, tabs.closed);
        tabs.preview(&db, current)?;
        tabs.leave_single(&db, current)?;
        assert_eq!(tabs.preview_id(), None);
        tabs.visit(&db, current)?;
        // A second view may have pinned the page since this window loaded it.
        ProjectTabs::load(&db)?.toggle_pin(&db, current)?;
        tabs.leave_single(&db, current)?;
        let latest = ProjectTabs::load(&db)?;
        assert_eq!(latest.open, [hidden, current]);
        assert_eq!(latest.pins, [current]);
        assert_eq!(tabs.closed, [(recent, 2)]);
        assert!(db.changes_since(cursor)?.0.is_empty());
        Ok(())
    }

    #[test]
    fn project_tabs_are_local_across_sync_rename_archive_restore_and_deletion() -> Result<()> {
        let a = Store::open_in_memory()?;
        let b = Store::open_in_memory()?;
        let parent = a.create_list("Home")?.id;
        let child = a.create_list("Work")?.id;
        a.set_list_parent(child, Some(parent))?;
        let other = a.create_list("Other")?.id;
        let (changes, mut cursor) = a.changes_since(0)?;
        b.apply_changes(&changes)?;
        assert_eq!(visible(&a), (vec![], vec![]));
        let mut tabs = ProjectTabs::load(&a)?;
        tabs.visit(&a, other)?;
        tabs.visit(&a, child)?;
        tabs.visit(&a, parent)?;
        tabs.visit(&a, child)?;
        tabs.toggle_pin(&a, child)?;
        tabs.toggle_pin(&a, other)?;
        assert_eq!(visible(&a), (vec![child, other], vec![parent]));
        assert_eq!(tabs.visible(&[], &HashSet::new()), (vec![], vec![]));
        let (local, after) = a.changes_since(cursor)?;
        assert!(local.is_empty());
        assert_eq!(cursor, after);
        assert_eq!(visible(&b), (vec![], vec![]));

        let pull = |since: &mut i64| -> Result<()> {
            let (changes, next) = a.changes_since(*since)?;
            b.apply_changes(&changes)?;
            *since = next;
            Ok(())
        };
        let mut remote = ProjectTabs::load(&b)?;
        remote.toggle_pin(&b, child)?;
        a.rename_list(child, "Studio")?;
        pull(&mut cursor)?;
        assert!(b.lists()?.iter().any(|l| l.id == child && l.name == "Studio"));
        assert_eq!(visible(&b), (vec![child], vec![]));
        a.set_list_archived(parent, true)?;
        pull(&mut cursor)?;
        assert_eq!(visible(&b), (vec![], vec![]));
        assert_eq!(visible(&a), (vec![other], vec![]));
        a.set_list_archived(parent, false)?;
        pull(&mut cursor)?;
        assert_eq!(visible(&b), (vec![child], vec![]));
        tabs.toggle_pin(&a, child)?;
        assert_eq!(visible(&a), (vec![other], vec![child, parent]));
        a.delete_list(child)?;
        pull(&mut cursor)?;
        assert_eq!(visible(&b), (vec![], vec![]));
        assert_eq!(visible(&a), (vec![other], vec![parent]));
        Ok(())
    }

    #[test]
    fn project_tabs_keep_order_reopen_and_restore_pin_slots_without_syncing() -> Result<()> {
        let db = Store::open_in_memory()?;
        let a = db.create_list("A")?.id;
        let b = db.create_list("B")?.id;
        let c = db.create_list("C")?.id;
        let d = db.create_list("D")?.id;
        let lists = db.lists()?;
        let row = |tabs: &ProjectTabs| tabs.strip(&lists, &HashSet::new());
        let cursor = db.changes_since(0)?.1;
        let mut tabs = ProjectTabs::load(&db)?;
        for id in [a, b, c, d, a, b] {
            tabs.visit(&db, id)?;
        }
        assert_eq!(row(&tabs), (vec![a, b, c, d], vec![]));
        tabs.toggle_pin(&db, b)?;
        tabs.toggle_pin(&db, c)?;
        assert!(!tabs.close(&db, b)?);
        tabs.move_to(&db, d, b, &row(&tabs).0)?;
        assert_eq!(row(&tabs).0, [b, c, a, d]);
        tabs.move_to(&db, b, c, &row(&tabs).0)?;
        tabs.move_to(&db, d, a, &row(&tabs).0)?;
        assert_eq!(row(&tabs).0, [c, b, d, a]);
        tabs.toggle_pin(&db, b)?;
        tabs.toggle_pin(&db, c)?;
        assert_eq!(row(&tabs).0, [d, b, c, a]);
        assert!(tabs.close(&db, b)?);
        assert!(tabs.close(&db, d)?);
        assert_eq!(row(&tabs), (vec![c, a], vec![d, b]));
        assert_eq!(tabs.strip(&lists, &HashSet::from([b, c])), (vec![a], vec![d]));
        tabs.visit(&db, d)?;
        tabs.visit(&db, b)?;
        assert_eq!(row(&tabs), (vec![d, b, c, a], vec![]));
        assert_eq!(row(&ProjectTabs::load(&db)?), row(&tabs));
        assert!(db.changes_since(cursor)?.0.is_empty());
        Ok(())
    }

    #[test]
    fn project_tabs_preview_and_bulk_undo_are_local_and_keep_hidden_slots() -> Result<()> {
        let db = Store::open_in_memory()?;
        let ids: Vec<_> = (0..18).map(|i| db.create_list(&format!("P{i}")).map(|list| list.id)).collect::<Result<_>>()?;
        let cursor = db.changes_since(0)?.1;
        let mut tabs = ProjectTabs::load(&db)?;
        for id in &ids[..16] {
            tabs.visit(&db, *id)?;
        }
        tabs.toggle_pin(&db, ids[0])?;
        tabs.preview(&db, ids[16])?;
        tabs.preview(&db, ids[17])?;
        tabs.preview(&db, ids[2])?;
        assert_eq!(tabs.preview_id(), Some(ids[17]));
        assert_eq!(ProjectTabs::load(&db)?.open, &ids[..16]);
        let archived = HashSet::from([ids[5]]);
        let row = tabs.strip(&db.lists()?, &archived).0;
        assert_eq!(tabs.close_many(&db, &row)?, 15);
        assert_eq!(tabs.strip(&db.lists()?, &archived).0, [ids[0]]);
        assert_eq!(tabs.open, [ids[0], ids[5]]);
        let mut active: HashSet<_> = ids.iter().copied().collect();
        active.remove(&ids[2]);
        active.remove(&ids[9]);
        tabs.undo_close_many(&db, &active)?;
        let expected: Vec<_> = ids.iter().copied().filter(|id| ![ids[2], ids[9], ids[16]].contains(id)).collect();
        assert_eq!(tabs.open, expected);
        assert!(tabs.closed.is_empty());
        assert!(db.changes_since(cursor)?.0.is_empty());
        Ok(())
    }

    #[test]
    fn project_tabs_ignore_duplicate_corrupt_and_future_settings() -> Result<()> {
        let store = Store::open_in_memory()?;
        let id = store.create_list("Board")?.id;
        let v1 = format!("bad\n{id}\n{id}\n");
        store.set_setting(PINS, &v1)?;
        store.set_setting("project_tabs:pins:v2", "future")?;
        assert_eq!(visible(&store), (vec![id], vec![]));
        assert_eq!(store.setting(PINS)?, Some(v1));
        ProjectTabs::load(&store)?.toggle_pin(&store, id)?;
        assert_eq!(store.setting("project_tabs:pins:v2")?.as_deref(), Some("future"));
        assert_eq!(visible(&store), (vec![], vec![]));
        Ok(())
    }
}
