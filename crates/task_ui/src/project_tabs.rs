//! Device-local shortcuts shared by the project header and the empty global search.
//! The settings contain only ordered, newline-separated IDs. Project metadata, hierarchy,
//! visibility and progress always come from the current snapshot, including after a pull.
use std::collections::HashSet;

use anyhow::Result;
use fern_core::{Id, List, Store};

const PINS: &str = "project_tabs:pins:v1";
const RECENT: &str = "project_tabs:recent:v1";
const HISTORY: usize = 12;
const RECENT_SHOWN: usize = 5;

#[derive(Default)]
pub struct ProjectTabs {
    pins: Vec<Id>,
    recent: Vec<Id>,
}

impl ProjectTabs {
    pub fn load(store: &Store) -> Result<Self> {
        let settings = store.settings_batch(&[PINS, RECENT], &[])?;
        let read = |key: &str| {
            let mut seen = HashSet::new();
            settings.get(key).into_iter().flat_map(|s| s.lines())
                .filter_map(|s| s.trim().parse::<Id>().ok())
                .filter(|id| seen.insert(*id))
                .collect::<Vec<_>>()
        };
        let mut recent = read(RECENT);
        recent.truncate(HISTORY);
        Ok(Self { pins: read(PINS), recent })
    }

    fn save(store: &Store, key: &str, ids: &[Id]) -> Result<()> {
        let value = ids.iter().map(Id::to_string).collect::<Vec<_>>().join("\n");
        store.set_setting(key, &value)
    }

    pub fn toggle_pin(&mut self, store: &Store, id: Id) -> Result<()> {
        // Read before writing so an earlier failed load cannot erase existing shortcuts.
        let mut pins = Self::load(store)?.pins;
        if let Some(index) = pins.iter().position(|&pin| pin == id) {
            pins.remove(index);
        } else {
            pins.push(id);
        }
        Self::save(store, PINS, &pins)?;
        self.pins = pins;
        Ok(())
    }

    pub fn visit(&mut self, store: &Store, id: Id) -> Result<()> {
        if self.recent.first() == Some(&id) {
            return Ok(());
        }
        let mut recent = self.recent.clone();
        recent.retain(|&previous| previous != id);
        recent.insert(0, id);
        recent.truncate(HISTORY);
        Self::save(store, RECENT, &recent)?;
        self.recent = recent;
        Ok(())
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
