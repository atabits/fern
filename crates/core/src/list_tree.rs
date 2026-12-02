//! `O(N)` recursive project hierarchy index built over a slice of [`List`]s.
//!
//! Models SingularityApp-style unlimited project nesting (`lists.parent_id`), with cycle safety
//! for synced data, transitive archive/hidden calculation, subtree aggregation, and DFS
//! flattening for sidebars, pickers, and inline subproject rendering.

use std::collections::{HashMap, HashSet};

use crate::model::{Id, List};
use crate::things::ProjectProgress;

/// `O(N)` indexed parent-child hierarchy over a borrowed slice of [`List`]s.
///
/// Preserves the input slice's relative ordering for roots and siblings, and guards against
/// cycles or dangling `parent_id` references in synced data so every project remains reachable.
#[derive(Debug)]
pub struct ListTree<'a> {
    lists: &'a [List],
    index_by_id: HashMap<Id, usize>,
    children_by_parent: HashMap<Id, Vec<usize>>,
    roots: Vec<usize>,
}

impl<'a> ListTree<'a> {
    /// Builds a [`ListTree`] in `O(N)` time and space.
    pub fn build(lists: &'a [List]) -> Self {
        let mut index_by_id = HashMap::with_capacity(lists.len());
        for (idx, list) in lists.iter().enumerate() {
            index_by_id.insert(list.id, idx);
        }

        let mut children_by_parent: HashMap<Id, Vec<usize>> = HashMap::new();
        let mut roots = Vec::new();
        for (idx, list) in lists.iter().enumerate() {
            match list.parent_id {
                Some(parent_id) if parent_id != list.id && index_by_id.contains_key(&parent_id) => {
                    children_by_parent.entry(parent_id).or_default().push(idx);
                }
                _ => roots.push(idx),
            }
        }

        // Guard against disconnected cycles (e.g. A -> B -> A synced from another device):
        // mark everything reachable from `roots`, then promote one representative per cycle.
        let mut visited = vec![false; lists.len()];
        let mut stack = roots.clone();
        while let Some(idx) = stack.pop() {
            if visited[idx] {
                continue;
            }
            visited[idx] = true;
            if let Some(children) = children_by_parent.get(&lists[idx].id) {
                for &child_idx in children {
                    if !visited[child_idx] {
                        stack.push(child_idx);
                    }
                }
            }
        }
        for idx in 0..lists.len() {
            if visited[idx] {
                continue;
            }
            roots.push(idx);
            let mut cycle_stack = vec![idx];
            while let Some(cur) = cycle_stack.pop() {
                if visited[cur] {
                    continue;
                }
                visited[cur] = true;
                if let Some(children) = children_by_parent.get(&lists[cur].id) {
                    for &child_idx in children {
                        if !visited[child_idx] {
                            cycle_stack.push(child_idx);
                        }
                    }
                }
            }
        }

        Self { lists, index_by_id, children_by_parent, roots }
    }

    pub fn len(&self) -> usize {
        self.lists.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }

    pub fn get(&self, id: Id) -> Option<&'a List> {
        self.index_by_id.get(&id).map(|&idx| &self.lists[idx])
    }

    pub fn contains(&self, id: Id) -> bool {
        self.index_by_id.contains_key(&id)
    }

    /// Top-level projects in their original slice order (including projects whose parent is
    /// missing from this slice).
    pub fn roots(&self) -> impl Iterator<Item = &'a List> + '_ {
        self.roots.iter().map(|&idx| &self.lists[idx])
    }

    /// Non-archived top-level projects in their original slice order.
    pub fn active_roots(&self) -> impl Iterator<Item = &'a List> + '_ {
        self.roots().filter(|l| !l.archived)
    }

    /// Direct children of `parent` in their original slice order.
    pub fn children(&self, parent: Id) -> impl Iterator<Item = &'a List> + '_ {
        self.children_by_parent
            .get(&parent)
            .into_iter()
            .flat_map(|indices| indices.iter().map(|&idx| &self.lists[idx]))
    }

    /// Non-archived direct children of `parent` in their original slice order.
    pub fn active_children(&self, parent: Id) -> impl Iterator<Item = &'a List> + '_ {
        self.children(parent).filter(|l| !l.archived)
    }

    pub fn has_children(&self, parent: Id) -> bool {
        self.children_by_parent.get(&parent).is_some_and(|c| !c.is_empty())
    }

    pub fn has_active_children(&self, parent: Id) -> bool {
        self.children(parent).any(|l| !l.archived)
    }

    pub fn child_count(&self, parent: Id) -> usize {
        self.children_by_parent.get(&parent).map_or(0, Vec::len)
    }

    /// Immediate parent within this tree, if present and not self.
    pub fn parent(&self, id: Id) -> Option<&'a List> {
        let parent_id = self.get(id)?.parent_id?;
        if parent_id == id {
            return None;
        }
        self.get(parent_id)
    }

    /// Ancestors of `id` from immediate parent up to root, cycle-safe.
    pub fn ancestors(&self, id: Id) -> Vec<&'a List> {
        let mut out = Vec::new();
        let mut seen = HashSet::from([id]);
        let mut cur = id;
        while let Some(parent_id) = self.get(cur).and_then(|l| l.parent_id) {
            if !seen.insert(parent_id) {
                break;
            }
            let Some(parent) = self.get(parent_id) else {
                break;
            };
            out.push(parent);
            cur = parent_id;
        }
        out
    }

    /// Ancestors of `id` from root down to immediate parent (for breadcrumb navigation).
    pub fn breadcrumb_path(&self, id: Id) -> Vec<&'a List> {
        let mut path = self.ancestors(id);
        path.reverse();
        path
    }

    /// Full path label from root to `id`, joined by `sep` (e.g. `"Work / Q4 / Launch"`).
    pub fn path_label(&self, id: Id, sep: &str) -> String {
        let Some(list) = self.get(id) else {
            return String::new();
        };
        let mut parts: Vec<&str> = self.breadcrumb_path(id).into_iter().map(|l| l.name.as_str()).collect();
        parts.push(list.name.as_str());
        parts.join(sep)
    }

    /// Nesting depth of `id` (`0` for roots), cycle-safe.
    pub fn depth(&self, id: Id) -> usize {
        self.ancestors(id).len()
    }

    /// Returns `true` if setting `id`'s parent to `new_parent` would introduce a cycle.
    pub fn would_cycle(&self, id: Id, new_parent: Option<Id>) -> bool {
        let Some(target) = new_parent else {
            return false;
        };
        if target == id {
            return true;
        }
        self.ancestors(target).iter().any(|anc| anc.id == id)
    }

    /// All descendants of `parent` in pre-order DFS order, cycle-safe.
    pub fn descendants(&self, parent: Id) -> Vec<&'a List> {
        self.descendants_filtered(parent, false)
    }

    /// Active (non-archived) descendants of `parent` in pre-order DFS order, stopping at any
    /// archived branch.
    pub fn active_descendants(&self, parent: Id) -> Vec<&'a List> {
        self.descendants_filtered(parent, true)
    }

    fn descendants_filtered(&self, parent: Id, active_only: bool) -> Vec<&'a List> {
        let mut out = Vec::new();
        let mut seen = HashSet::from([parent]);
        let mut stack: Vec<usize> = self
            .children_by_parent
            .get(&parent)
            .map(|kids| kids.iter().rev().copied().collect())
            .unwrap_or_default();
        while let Some(idx) = stack.pop() {
            let list = &self.lists[idx];
            if !seen.insert(list.id) {
                continue;
            }
            if active_only && list.archived {
                continue;
            }
            out.push(list);
            if let Some(kids) = self.children_by_parent.get(&list.id) {
                for &kid_idx in kids.iter().rev() {
                    if !seen.contains(&self.lists[kid_idx].id) {
                        stack.push(kid_idx);
                    }
                }
            }
        }
        out
    }

    /// `root` plus all of its descendant IDs, cycle-safe.
    pub fn subtree_ids(&self, root: Id) -> HashSet<Id> {
        let mut ids = HashSet::from([root]);
        for desc in self.descendants(root) {
            ids.insert(desc.id);
        }
        ids
    }

    /// `root` plus all descendant IDs reachable without passing through an archived subproject.
    pub fn active_subtree_ids(&self, root: Id) -> HashSet<Id> {
        let mut ids = HashSet::from([root]);
        for desc in self.active_descendants(root) {
            ids.insert(desc.id);
        }
        ids
    }

    /// Returns `true` if `list_id` or any of its ancestors is in `selected`.
    /// Walks upward from `list_id` without allocating.
    pub fn matches_list_filter(&self, list_id: Option<Id>, selected: &[Option<Id>]) -> bool {
        if selected.contains(&list_id) {
            return true;
        }
        let Some(mut cur) = list_id else {
            return false;
        };
        for _ in 0..self.lists.len() {
            let Some(parent_id) = self.get(cur).and_then(|l| l.parent_id) else {
                break;
            };
            if parent_id == cur || !self.contains(parent_id) {
                break;
            }
            if selected.contains(&Some(parent_id)) {
                return true;
            }
            cur = parent_id;
        }
        false
    }

    /// Expands a list selection (e.g. filter / search / summary / calendar / matrix) so selecting
    /// a parent project also matches tasks in all of its subprojects.
    pub fn expand_list_ids(&self, selected: &[Option<Id>]) -> HashSet<Option<Id>> {
        let mut expanded = HashSet::with_capacity(selected.len());
        for item in selected {
            match item {
                None => {
                    expanded.insert(None);
                }
                Some(id) => {
                    for sub in self.subtree_ids(*id) {
                        expanded.insert(Some(sub));
                    }
                }
            }
        }
        expanded
    }

    /// Whether `id` or any of its ancestors is archived.
    pub fn is_effectively_archived(&self, id: Id) -> bool {
        let Some(list) = self.get(id) else {
            return false;
        };
        if list.archived {
            return true;
        }
        self.ancestors(id).into_iter().any(|anc| anc.archived)
    }

    /// Whether `id` or any of its ancestors is archived, completed, or hidden from smart lists.
    pub fn is_effectively_hidden(&self, id: Id) -> bool {
        let Some(list) = self.get(id) else {
            return false;
        };
        let hidden = |l: &List| l.archived || l.completed_at.is_some() || !l.in_smart_lists;
        if hidden(list) {
            return true;
        }
        self.ancestors(id).into_iter().any(hidden)
    }

    /// All project IDs that are archived directly or transitively through an archived ancestor.
    pub fn effectively_archived_ids(&self) -> HashSet<Id> {
        let mut out = HashSet::new();
        for list in self.lists {
            if list.archived {
                out.insert(list.id);
                for desc in self.descendants(list.id) {
                    out.insert(desc.id);
                }
            }
        }
        out
    }

    /// All project IDs hidden from smart lists directly or transitively through an ancestor.
    pub fn effectively_hidden_ids(&self) -> HashSet<Id> {
        let mut out = HashSet::new();
        for list in self.lists {
            if list.archived || list.completed_at.is_some() || !list.in_smart_lists {
                out.insert(list.id);
                for desc in self.descendants(list.id) {
                    out.insert(desc.id);
                }
            }
        }
        out
    }

    /// Pre-order DFS flattening of all projects starting from [`Self::roots`].
    pub fn flatten_with_depth(&self, is_expanded: impl Fn(Id) -> bool) -> Vec<(&'a List, usize)> {
        self.flatten_inner(is_expanded, false)
    }

    /// Pre-order DFS flattening of active (non-archived) projects starting from [`Self::active_roots`].
    pub fn flatten_active_with_depth(&self, is_expanded: impl Fn(Id) -> bool) -> Vec<(&'a List, usize)> {
        self.flatten_inner(is_expanded, true)
    }

    fn flatten_inner(&self, is_expanded: impl Fn(Id) -> bool, active_only: bool) -> Vec<(&'a List, usize)> {
        let mut out = Vec::with_capacity(self.lists.len());
        let mut seen = HashSet::with_capacity(self.lists.len());
        let mut stack: Vec<(usize, usize)> = self.roots.iter().rev().map(|&idx| (idx, 0)).collect();
        while let Some((idx, depth)) = stack.pop() {
            let list = &self.lists[idx];
            if !seen.insert(list.id) {
                continue;
            }
            if active_only && list.archived {
                continue;
            }
            out.push((list, depth));
            if is_expanded(list.id)
                && let Some(kids) = self.children_by_parent.get(&list.id)
            {
                for &kid_idx in kids.iter().rev() {
                    if !seen.contains(&self.lists[kid_idx].id) {
                        stack.push((kid_idx, depth + 1));
                    }
                }
            }
        }
        out
    }

    /// Pre-order DFS flattening of `root`'s descendants with relative depth (`1` for direct
    /// children, `2` for grandchildren, etc.), recursing only when `is_expanded(id)` is `true`.
    pub fn flatten_descendants_with_depth(
        &self,
        root: Id,
        is_expanded: impl Fn(Id) -> bool,
        active_only: bool,
    ) -> Vec<(&'a List, usize)> {
        let mut out = Vec::new();
        let mut seen = HashSet::from([root]);
        let mut stack: Vec<(usize, usize)> = self
            .children_by_parent
            .get(&root)
            .map(|kids| kids.iter().rev().map(|&idx| (idx, 1)).collect())
            .unwrap_or_default();
        while let Some((idx, depth)) = stack.pop() {
            let list = &self.lists[idx];
            if !seen.insert(list.id) {
                continue;
            }
            if active_only && list.archived {
                continue;
            }
            out.push((list, depth));
            if is_expanded(list.id)
                && let Some(kids) = self.children_by_parent.get(&list.id)
            {
                for &kid_idx in kids.iter().rev() {
                    if !seen.contains(&self.lists[kid_idx].id) {
                        stack.push((kid_idx, depth + 1));
                    }
                }
            }
        }
        out
    }

    /// Total open tasks in `id` plus all of its active (non-archived) descendant subprojects.
    pub fn subtree_open_count(&self, id: Id) -> usize {
        let Some(root) = self.get(id) else {
            return 0;
        };
        let mut total = root.open_count;
        for desc in self.active_descendants(id) {
            total += desc.open_count;
        }
        total
    }

    /// Aggregated `(completed, total)` progress for `id` plus all of its active descendant
    /// subprojects.
    pub fn subtree_progress(&self, id: Id, per_list: &HashMap<Id, ProjectProgress>) -> ProjectProgress {
        let mut completed = 0usize;
        let mut total = 0usize;
        for sub_id in self.active_subtree_ids(id) {
            if let Some(p) = per_list.get(&sub_id) {
                completed += p.completed;
                total += p.total;
            }
        }
        ProjectProgress { list_id: id, completed, total }
    }

    /// Resolves a project by either a slash-delimited hierarchy path (e.g. `"Work/Q4/Launch"`)
    /// or a plain project name (case-insensitive), preferring active projects.
    pub fn resolve_path(&self, query: &str) -> Option<&'a List> {
        let trimmed = query.trim().trim_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let segments: Vec<String> = trimmed
            .split('/')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if segments.is_empty() {
            return None;
        }
        let archived = self.effectively_archived_ids();
        if segments.len() == 1 {
            let needle = &segments[0];
            return self
                .lists
                .iter()
                .find(|l| !archived.contains(&l.id) && l.name.to_lowercase() == *needle)
                .or_else(|| self.lists.iter().find(|l| l.name.to_lowercase() == *needle));
        }
        // Match full path from root first, then suffix match anywhere in the tree.
        let matches_path = |list: &List, exact_root: bool| -> bool {
            let mut chain: Vec<String> = self
                .breadcrumb_path(list.id)
                .into_iter()
                .map(|l| l.name.to_lowercase())
                .collect();
            chain.push(list.name.to_lowercase());
            if exact_root {
                chain == segments
            } else {
                chain.len() >= segments.len() && chain[chain.len() - segments.len()..] == segments[..]
            }
        };
        self.lists
            .iter()
            .find(|l| !archived.contains(&l.id) && matches_path(l, true))
            .or_else(|| self.lists.iter().find(|l| !archived.contains(&l.id) && matches_path(l, false)))
            .or_else(|| self.lists.iter().find(|l| matches_path(l, true)))
            .or_else(|| self.lists.iter().find(|l| matches_path(l, false)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, List};
    use uuid::Uuid;

    fn make_list(name: &str, parent_id: Option<Id>) -> List {
        List {
            id: Uuid::now_v7(),
            name: name.to_owned(),
            color: None,
            open_count: 0,
            icon: None,
            folder: None,
            parent_id,
            kind: Kind::Task,
            in_smart_lists: true,
            archived: false,
            notes: String::new(),
            deadline: None,
            completed_at: None,
        }
    }

    #[test]
    fn builds_deep_tree_breadcrumbs_counts_and_transitive_flags() {
        let mut root = make_list("Work", None);
        root.open_count = 2;
        let mut sub = make_list("Q4", Some(root.id));
        sub.open_count = 3;
        let mut leaf = make_list("Launch", Some(sub.id));
        leaf.open_count = 5;
        let mut archived_branch = make_list("Old", Some(root.id));
        archived_branch.archived = true;
        archived_branch.open_count = 7;
        let mut archived_child = make_list("OldChild", Some(archived_branch.id));
        archived_child.open_count = 11;

        let lists = vec![root.clone(), sub.clone(), leaf.clone(), archived_branch.clone(), archived_child.clone()];
        let tree = ListTree::build(&lists);

        assert_eq!(tree.depth(root.id), 0);
        assert_eq!(tree.depth(sub.id), 1);
        assert_eq!(tree.depth(leaf.id), 2);
        assert_eq!(tree.path_label(leaf.id, " / "), "Work / Q4 / Launch");
        assert_eq!(tree.subtree_open_count(root.id), 10);
        assert!(tree.is_effectively_archived(archived_branch.id));
        assert!(tree.is_effectively_archived(archived_child.id));
        assert!(!tree.is_effectively_archived(leaf.id));
        assert!(tree.effectively_hidden_ids().contains(&archived_child.id));
        assert!(!tree.effectively_hidden_ids().contains(&leaf.id));
        assert!(tree.would_cycle(root.id, Some(leaf.id)));
        assert!(tree.would_cycle(root.id, Some(root.id)));
        assert!(!tree.would_cycle(leaf.id, Some(root.id)));

        assert_eq!(tree.resolve_path("Work/Q4/Launch").map(|l| l.id), Some(leaf.id));
        assert_eq!(tree.resolve_path("q4/launch").map(|l| l.id), Some(leaf.id));
        assert_eq!(tree.resolve_path("Launch").map(|l| l.id), Some(leaf.id));

        assert!(tree.matches_list_filter(Some(leaf.id), &[Some(root.id)]));
        assert!(tree.matches_list_filter(Some(sub.id), &[Some(root.id)]));
        assert!(tree.matches_list_filter(Some(root.id), &[Some(root.id)]));
        assert!(!tree.matches_list_filter(Some(root.id), &[Some(sub.id)]));
        assert!(!tree.matches_list_filter(None, &[Some(root.id)]));
        assert!(tree.matches_list_filter(None, &[None]));

        let flat: Vec<(Id, usize)> = tree
            .flatten_active_with_depth(|_| true)
            .into_iter()
            .map(|(l, d)| (l.id, d))
            .collect();
        assert_eq!(flat, vec![(root.id, 0), (sub.id, 1), (leaf.id, 2)]);
    }

    #[test]
    fn survives_synced_cycles_without_infinite_loop() {
        let id_a = Uuid::now_v7();
        let id_b = Uuid::now_v7();
        let mut a = make_list("A", Some(id_b));
        a.id = id_a;
        let mut b = make_list("B", Some(id_a));
        b.id = id_b;
        let lists = vec![a, b];
        let tree = ListTree::build(&lists);

        assert_eq!(tree.flatten_with_depth(|_| true).len(), 2);
        assert_eq!(tree.subtree_ids(id_a).len(), 2);
        assert!(tree.depth(id_a) <= 2);
    }
}
