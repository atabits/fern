use super::*;
use super::panel_dnd::{
    move_project_into_parent_end, move_project_into_parent_start, move_project_relative_in_memory,
    move_tag_into_parent_start, normalize_lists_in_memory, normalize_tags_in_memory,
};

impl TodoView {
    fn pointer_in_vacant_row(
        &mut self,
        vacant_ix: Option<usize>,
        content_y: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(v_ix) = vacant_ix else { return false };
        let Some(vb) = self.panel_dnd.lists_scroll.bounds_for_item(v_ix) else { return false };
        if content_y < f32::from(vb.top()) - 3. || content_y > f32::from(vb.bottom()) + 3. {
            return false;
        }
        self.panel_dnd.drag_expand = None;
        if let Some(drag) = self.panel_dnd.panel_drag.as_mut()
            && drag.highlight.take().is_some()
        {
            cx.notify();
        }
        true
    }

    fn panel_drag_hit_row(
        &self,
        range: std::ops::Range<usize>,
        content_y: f32,
    ) -> Option<(usize, f32, f32)> {
        for r_ix in range {
            let Some(rb) = self.panel_dnd.lists_scroll.bounds_for_item(r_ix) else { continue };
            let top = f32::from(rb.top());
            let bot = f32::from(rb.bottom());
            if content_y >= top && content_y <= bot {
                return Some((r_ix, top, bot));
            }
        }
        None
    }

    fn finish_hierarchical_drag_move(
        &mut self,
        changed: bool,
        next_highlight: Option<lists_panel::HighlightTarget>,
        keep_expand: bool,
        cx: &mut Context<Self>,
    ) {
        if !keep_expand {
            self.panel_dnd.drag_expand = None;
        }
        let highlight_changed = self
            .panel_dnd.panel_drag
            .as_mut()
            .is_some_and(|d| std::mem::replace(&mut d.highlight, next_highlight) != d.highlight);
        if changed || highlight_changed {
            cx.notify();
        }
    }

    pub(super) fn move_smart_list_drag(
        &mut self,
        event: &gpui::DragMoveEvent<DraggedSmartList>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use fern_core::SmartList;
        use lists_panel::{ActiveDragItem, PanelChild};
        let dragged = event.drag(cx).list;
        if !self.panel_dnd.panel_drag.as_ref().is_some_and(|d| d.item == ActiveDragItem::SmartList(dragged)) {
            return;
        }
        let content_y = self.lists_panel_content_y(event.event.position, cx);
        let visible: Vec<(SmartList, f32)> = {
            let rows = self.panel_dnd.lists_rows.borrow();
            rows.iter()
                .enumerate()
                .filter_map(|(ix, r)| match r {
                    PanelChild::SmartList(s) => {
                        let b = self.panel_dnd.lists_scroll.bounds_for_item(ix)?;
                        Some((*s, f32::from(b.center().y)))
                    }
                    _ => None,
                })
                .collect()
        };
        let Some(cur_pos) = visible.iter().position(|(s, _)| *s == dragged) else { return };
        let centers: Vec<f32> = visible.iter().map(|(_, c)| *c).collect();
        let pos = hysteresis_slot(&centers, cur_pos, content_y);
        if pos != cur_pos {
            if self.preferences.smart_list_order.is_empty() {
                self.preferences.smart_list_order = SmartList::TOP_DRAGGABLE.to_vec();
            }
            let items: Vec<SmartList> = visible.into_iter().map(|(s, _)| s).collect();
            reorder_visible_subset(&mut self.preferences.smart_list_order, &items, cur_pos, pos);
            cx.notify();
        }
    }

    pub(super) fn move_sidebar_section_drag(
        &mut self,
        event: &gpui::DragMoveEvent<DraggedSidebarSection>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use fern_core::SidebarSection;
        use lists_panel::{ActiveDragItem, PanelChild};
        let dragged = event.drag(cx).section;
        let Some((grab_offset_y, spans)) = self
            .panel_dnd.panel_drag
            .as_ref()
            .filter(|d| d.item == ActiveDragItem::SidebarSection(dragged))
            .map(|d| (d.grab_offset_y, d.block_spans.clone()))
        else {
            return;
        };
        let content_y = self.lists_panel_content_y(event.event.position, cx);
        let visible: Vec<(usize, SidebarSection)> = {
            let rows = self.panel_dnd.lists_rows.borrow();
            rows.iter()
                .enumerate()
                .filter_map(|(ix, r)| match r {
                    PanelChild::SectionHeading(s) => Some((ix, *s)),
                    _ => None,
                })
                .collect()
        };
        let Some(&(first_ix, _)) = visible.first() else { return };
        let Some(cur_pos) = visible.iter().position(|(_, s)| *s == dragged) else { return };
        let Some(first_b) = self.panel_dnd.lists_scroll.bounds_for_item(first_ix) else { return };
        let new_pos = invariant_block_slot(f32::from(first_b.top()), &spans, cur_pos, content_y - grab_offset_y);
        if new_pos != cur_pos {
            if self.preferences.sidebar_section_order.is_empty() {
                self.preferences.sidebar_section_order = SidebarSection::ALL.to_vec();
            }
            let items: Vec<SidebarSection> = visible.into_iter().map(|(_, s)| s).collect();
            reorder_visible_subset(&mut self.preferences.sidebar_section_order, &items, cur_pos, new_pos);
            cx.notify();
        }
    }

    pub(super) fn move_filter_drag(
        &mut self,
        event: &gpui::DragMoveEvent<DraggedFilter>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use lists_panel::{ActiveDragItem, PanelChild};
        let dragged = event.drag(cx).id;
        if !self.panel_dnd.panel_drag.as_ref().is_some_and(|d| d.item == ActiveDragItem::Filter(dragged)) {
            return;
        }
        let content_y = self.lists_panel_content_y(event.event.position, cx);
        let (heading_bounds, visible): (Option<gpui::Bounds<Pixels>>, Vec<(Id, f32)>) = {
            let rows = self.panel_dnd.lists_rows.borrow();
            let h = rows
                .iter()
                .position(|r| *r == PanelChild::SectionHeading(fern_core::SidebarSection::Filters))
                .and_then(|ix| self.panel_dnd.lists_scroll.bounds_for_item(ix));
            let vis = rows
                .iter()
                .enumerate()
                .filter_map(|(ix, r)| match r {
                    PanelChild::Filter(id) => {
                        let b = self.panel_dnd.lists_scroll.bounds_for_item(ix)?;
                        Some((*id, f32::from(b.center().y)))
                    }
                    _ => None,
                })
                .collect();
            (h, vis)
        };
        let Some(cur_pos) = visible.iter().position(|(id, _)| *id == dragged) else { return };
        let pos = if heading_bounds.is_some_and(|hb| content_y >= f32::from(hb.top()) && content_y <= f32::from(hb.bottom())) {
            0
        } else {
            let centers: Vec<f32> = visible.iter().map(|(_, c)| *c).collect();
            hysteresis_slot(&centers, cur_pos, content_y)
        };
        if pos != cur_pos
            && let Some(from) = self.filters.iter().position(|(f, _)| f.id == dragged)
        {
            let entry = self.filters.remove(from);
            let insert_at = pos.min(self.filters.len());
            self.filters.insert(insert_at, entry);
            cx.notify();
        }
    }

    pub(super) fn move_parent_tag_drag(
        &mut self,
        event: &gpui::DragMoveEvent<DraggedParentTag>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use lists_panel::{ActiveDragItem, PanelChild};
        let dragged_name = event.drag(cx).name.to_string();
        let Some((grab_offset_y, spans, orig_pinned)) = self
            .panel_dnd.panel_drag
            .as_ref()
            .filter(|d| d.item == ActiveDragItem::Tag(dragged_name.clone()))
            .map(|d| (d.grab_offset_y, d.block_spans.clone(), d.orig_tag_pinned))
        else {
            return;
        };
        let content_y = self.lists_panel_content_y(event.event.position, cx);
        let (heading_bounds, roots) = {
            let rows = self.panel_dnd.lists_rows.borrow();
            let h = rows
                .iter()
                .position(|r| *r == PanelChild::SectionHeading(fern_core::SidebarSection::Tags))
                .and_then(|ix| self.panel_dnd.lists_scroll.bounds_for_item(ix));
            let vis: Vec<(usize, String, bool)> = rows
                .iter()
                .enumerate()
                .filter_map(|(ix, r)| match r {
                    PanelChild::TopTag { name, pinned, .. } => Some((ix, name.clone(), *pinned)),
                    _ => None,
                })
                .collect();
            (h, vis)
        };
        let Some(&(first_ix, _, _)) = roots.first() else { return };
        let Some(cur_pos) = roots.iter().position(|(_, n, _)| *n == dragged_name) else { return };
        let Some(first_b) = self.panel_dnd.lists_scroll.bounds_for_item(first_ix) else { return };
        let new_pos = if heading_bounds.is_some_and(|hb| {
            content_y >= f32::from(hb.top()) && content_y <= f32::from(hb.bottom())
        }) {
            0
        } else {
            invariant_block_slot(f32::from(first_b.top()), &spans, cur_pos, content_y - grab_offset_y)
        };
        if new_pos != cur_pos {
            let visible_others: Vec<(String, bool)> = roots
                .into_iter()
                .filter(|(_, n, _)| *n != dragged_name)
                .map(|(_, n, p)| (n, p))
                .collect();
            reorder_parent_tag_in_memory(&mut self.tags, &dragged_name, &visible_others, new_pos, orig_pinned);
            cx.notify();
        }
    }

    pub(super) fn move_list_drag(
        &mut self,
        event: &gpui::DragMoveEvent<DraggedList>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use lists_panel::{ActiveDragItem, HighlightTarget, PanelChild};
        let dragged_id = event.drag(cx).id;
        if !self.panel_dnd.panel_drag.as_ref().is_some_and(|d| d.item == ActiveDragItem::List(dragged_id)) {
            return;
        }
        let pos_x = f32::from(event.event.position.x);
        let content_y = self.lists_panel_content_y(event.event.position, cx);
        let rows_snapshot: Vec<PanelChild> = self.panel_dnd.lists_rows.borrow().clone();

        let vacant_ix = rows_snapshot.iter().position(|r| {
            matches!(r, PanelChild::Project { id, .. } if *id == dragged_id)
        });
        if self.pointer_in_vacant_row(vacant_ix, content_y, cx) {
            const HORIZ_STEP: f32 = 18.0;
            let anchor_x = self
                .panel_dnd
                .panel_drag
                .as_mut()
                .map(|d| *d.drag_x_anchor.get_or_insert(pos_x))
                .unwrap_or(pos_x);
            let dx = pos_x - anchor_x;
            let mut changed = false;
            if dx >= HORIZ_STEP
                && let Some(v_ix) = vacant_ix
                && v_ix > 0
                && let PanelChild::Project { id: prev_id, depth: prev_depth, .. } = rows_snapshot[v_ix - 1]
            {
                let target_parent = {
                    let tree = fern_core::ListTree::build(&self.lists);
                    let cur_depth = tree.depth(dragged_id);
                    if cur_depth <= prev_depth && !tree.would_cycle(dragged_id, Some(prev_id)) {
                        // Find the ancestor of `prev_id` (or `prev_id` itself) at depth `cur_depth`.
                        let mut chain = tree.breadcrumb_path(prev_id);
                        if let Some(prev_list) = tree.get(prev_id) {
                            chain.push(prev_list);
                        }
                        chain.get(cur_depth).map(|l| l.id)
                    } else {
                        None
                    }
                };
                if let Some(parent_id) = target_parent
                    && move_project_into_parent_end(&mut self.lists, dragged_id, parent_id)
                {
                    self.collapsed_folders.remove(&parent_id);
                    changed = true;
                }
            } else if dx <= -HORIZ_STEP {
                let outdent = {
                    let tree = fern_core::ListTree::build(&self.lists);
                    tree.get(dragged_id)
                        .and_then(|l| l.parent_id)
                        .map(|old_parent| (old_parent, tree.get(old_parent).and_then(|p| p.parent_id)))
                };
                if let Some((old_parent, grandparent)) = outdent
                    && move_project_relative_in_memory(&mut self.lists, dragged_id, old_parent, true, grandparent)
                {
                    changed = true;
                }
            }
            if changed {
                if let Some(drag) = self.panel_dnd.panel_drag.as_mut() {
                    drag.drag_x_anchor = Some(pos_x);
                }
                cx.notify();
            }
            return;
        }

        let Some(heading_ix) = rows_snapshot
            .iter()
            .position(|r| *r == PanelChild::SectionHeading(fern_core::SidebarSection::Lists))
        else {
            return;
        };
        let active_end_ix = section_end_ix(&rows_snapshot, heading_ix, true);

        let mut next_highlight: Option<HighlightTarget> = None;
        let mut keep_expand = false;
        let mut lists_changed = false;

        let dragged_subtree = fern_core::ListTree::build(&self.lists).subtree_ids(dragged_id);

        if let Some(hb) = self.panel_dnd.lists_scroll.bounds_for_item(heading_ix)
            && content_y <= f32::from(hb.bottom())
        {
            lists_changed = move_list_first_in_memory(&mut self.lists, dragged_id);
        } else if active_end_ix > heading_ix + 1
            && let Some(last_b) = self.panel_dnd.lists_scroll.bounds_for_item(active_end_ix - 1)
            && content_y > f32::from(last_b.bottom())
        {
            lists_changed = move_list_last_top_in_memory(&mut self.lists, dragged_id);
        } else if let Some((r_ix, top, bot)) = self.panel_drag_hit_row((heading_ix + 1)..active_end_ix, content_y) {
            let h = bot - top;
            let rel_y = content_y - top;

            if let PanelChild::Project {
                id: target_id,
                parent_id: target_parent,
                has_children,
                collapsed,
                ..
            } = rows_snapshot[r_ix]
                && !dragged_subtree.contains(&target_id)
            {
                match row_zone(rel_y, h, 8.5) {
                    RowZone::Before => {
                        lists_changed = move_project_relative_in_memory(
                            &mut self.lists,
                            dragged_id,
                            target_id,
                            false,
                            target_parent,
                        );
                    }
                    RowZone::Middle => {
                        next_highlight = Some(HighlightTarget::List(target_id));
                        if has_children && collapsed {
                            keep_expand = true;
                            self.schedule_drag_expand(DragExpandTarget::Folder(target_id), cx);
                        }
                    }
                    RowZone::After => {
                        if has_children && !collapsed {
                            lists_changed = move_project_into_parent_start(
                                &mut self.lists,
                                dragged_id,
                                target_id,
                            );
                        } else {
                            lists_changed = move_project_relative_in_memory(
                                &mut self.lists,
                                dragged_id,
                                target_id,
                                true,
                                target_parent,
                            );
                        }
                    }
                }
            }
        }

        if lists_changed
            && let Some(drag) = self.panel_dnd.panel_drag.as_mut()
        {
            drag.drag_x_anchor = Some(pos_x);
        }

        self.finish_hierarchical_drag_move(lists_changed, next_highlight, keep_expand, cx);
    }

    pub(super) fn move_tag_drag(
        &mut self,
        event: &gpui::DragMoveEvent<DraggedTag>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use lists_panel::{ActiveDragItem, HighlightTarget, PanelChild};
        let dragged_name = event.drag(cx).name.to_string();
        if !self.panel_dnd.panel_drag.as_ref().is_some_and(|d| d.item == ActiveDragItem::Tag(dragged_name.clone())) {
            return;
        }
        let content_y = self.lists_panel_content_y(event.event.position, cx);
        let rows_snapshot: Vec<PanelChild> = self.panel_dnd.lists_rows.borrow().clone();

        let vacant_ix = rows_snapshot.iter().position(|r| match r {
            PanelChild::TopTag { name, .. } | PanelChild::SubTag { name, .. } => *name == dragged_name,
            _ => false,
        });
        if self.pointer_in_vacant_row(vacant_ix, content_y, cx) {
            return;
        }

        let Some(heading_ix) = rows_snapshot
            .iter()
            .position(|r| *r == PanelChild::SectionHeading(fern_core::SidebarSection::Tags))
        else {
            return;
        };
        let tags_end_ix = section_end_ix(&rows_snapshot, heading_ix, false);

        let mut next_highlight: Option<HighlightTarget> = None;
        let mut keep_expand = false;
        let mut tags_changed = false;

        let cur_parent = self.tags.iter().find(|t| t.name == dragged_name).and_then(|t| t.parent.clone());
        let can_slide_adjacent = cur_parent.is_none()
            || self.preferences.visibility(fern_core::SmartList::Tags)
                != fern_core::Visibility::IfNotEmpty;

        if let Some(hb) = self.panel_dnd.lists_scroll.bounds_for_item(heading_ix)
            && content_y <= f32::from(hb.bottom())
        {
            tags_changed = move_tag_first_in_memory(&mut self.tags, &dragged_name);
        } else if !self.tags_collapsed
            && tags_end_ix > heading_ix + 1
            && let Some(last_b) = self.panel_dnd.lists_scroll.bounds_for_item(tags_end_ix - 1)
            && content_y > f32::from(last_b.bottom())
        {
            tags_changed = move_tag_last_top_in_memory(&mut self.tags, &dragged_name);
        } else if let Some((r_ix, top, bot)) = self.panel_drag_hit_row((heading_ix + 1)..tags_end_ix, content_y) {
            let h = bot - top;
            let mid = (top + bot) * 0.5;
            let rel_y = content_y - top;
            let vacant_above = vacant_ix.is_none_or(|v| v < r_ix);

            match &rows_snapshot[r_ix] {
                PanelChild::TopTag { name: target_name, is_parent: false, .. }
                    if *target_name != dragged_name =>
                {
                    match row_zone(rel_y, h, 9.5) {
                        RowZone::Before => {
                            tags_changed = move_tag_around_root_in_memory(
                                &mut self.tags,
                                &dragged_name,
                                target_name,
                                false,
                            );
                        }
                        RowZone::Middle => {
                            next_highlight = Some(HighlightTarget::Tag(target_name.clone()));
                            if can_slide_adjacent {
                                tags_changed = move_tag_around_root_in_memory(
                                    &mut self.tags,
                                    &dragged_name,
                                    target_name,
                                    !vacant_above,
                                );
                            }
                        }
                        RowZone::After => {
                            tags_changed = move_tag_around_root_in_memory(
                                &mut self.tags,
                                &dragged_name,
                                target_name,
                                true,
                            );
                        }
                    }
                }
                PanelChild::TopTag { name: target_name, is_parent: true, collapsed, .. }
                    if *target_name != dragged_name =>
                {
                    if *collapsed {
                        match row_zone(rel_y, h, 9.5) {
                            RowZone::Before => {
                                tags_changed = move_tag_around_root_in_memory(
                                    &mut self.tags,
                                    &dragged_name,
                                    target_name,
                                    false,
                                );
                            }
                            RowZone::Middle => {
                                next_highlight = Some(HighlightTarget::Tag(target_name.clone()));
                                keep_expand = true;
                                self.schedule_drag_expand(DragExpandTarget::Tag(target_name.clone()), cx);
                                if can_slide_adjacent {
                                    tags_changed = move_tag_around_root_in_memory(
                                        &mut self.tags,
                                        &dragged_name,
                                        target_name,
                                        !vacant_above,
                                    );
                                }
                            }
                            RowZone::After => {
                                tags_changed = move_tag_around_root_in_memory(
                                    &mut self.tags,
                                    &dragged_name,
                                    target_name,
                                    true,
                                );
                            }
                        }
                    } else if rel_y < 9.5 {
                        tags_changed = move_tag_around_root_in_memory(
                            &mut self.tags,
                            &dragged_name,
                            target_name,
                            false,
                        );
                    } else {
                        tags_changed = move_tag_into_parent_start(
                            &mut self.tags,
                            &dragged_name,
                            target_name,
                        );
                    }
                }
                PanelChild::SubTag { name: sub_name, parent: parent_name }
                    if *sub_name != dragged_name =>
                {
                    let same_parent = |ix: usize| {
                        matches!(
                            rows_snapshot.get(ix),
                            Some(PanelChild::SubTag { parent, .. }) if parent == parent_name
                        )
                    };
                    let adj_before = vacant_ix == Some(r_ix.saturating_sub(1)) && same_parent(r_ix.saturating_sub(1));
                    let adj_after = vacant_ix == Some(r_ix + 1) && same_parent(r_ix + 1);
                    if let Some(after) = adjacent_sub_after(content_y, mid, adj_before, adj_after) {
                        tags_changed = move_subtag_relative_in_memory(
                            &mut self.tags,
                            &dragged_name,
                            sub_name,
                            parent_name,
                            after,
                        );
                    }
                }
                _ => {}
            }
        }

        self.finish_hierarchical_drag_move(tags_changed, next_highlight, keep_expand, cx);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowZone {
    Before,
    Middle,
    After,
}

fn row_zone(rel_y: f32, height: f32, edge: f32) -> RowZone {
    if rel_y < edge {
        RowZone::Before
    } else if rel_y <= height - edge {
        RowZone::Middle
    } else {
        RowZone::After
    }
}

fn adjacent_sub_after(content_y: f32, mid: f32, adj_before: bool, adj_after: bool) -> Option<bool> {
    if adj_before {
        (content_y > mid + 4.).then_some(true)
    } else if adj_after {
        (content_y < mid - 4.).then_some(false)
    } else {
        Some(content_y >= mid)
    }
}

fn hysteresis_slot(centers: &[f32], cur_pos: usize, content_y: f32) -> usize {
    let mut pos = cur_pos;
    while pos > 0 && content_y < centers[pos - 1] - 4. {
        pos -= 1;
    }
    while pos + 1 < centers.len() && content_y > centers[pos + 1] + 4. {
        pos += 1;
    }
    pos
}

fn reorder_visible_subset<T: Copy + Eq + std::hash::Hash>(
    order: &mut [T],
    visible: &[T],
    from: usize,
    to: usize,
) {
    let vis_set: HashSet<T> = visible.iter().copied().collect();
    let mut reordered: Vec<T> = visible.to_vec();
    let item = reordered.remove(from);
    reordered.insert(to.min(reordered.len()), item);
    let mut it = reordered.into_iter();
    for slot in order {
        if vis_set.contains(slot)
            && let Some(next) = it.next()
        {
            *slot = next;
        }
    }
}

fn section_end_ix(rows: &[lists_panel::PanelChild], heading_ix: usize, stop_at_archived: bool) -> usize {
    use lists_panel::PanelChild;
    rows.iter()
        .enumerate()
        .skip(heading_ix + 1)
        .find_map(|(ix, r)| {
            let is_boundary = matches!(
                r,
                PanelChild::SectionHeading(_) | PanelChild::Separator | PanelChild::BottomSmart(_)
            ) || (stop_at_archived && matches!(r, PanelChild::ArchivedHeader));
            is_boundary.then_some(ix)
        })
        .unwrap_or(rows.len())
}

fn invariant_block_slot(first_top: f32, spans: &[f32], cur_slot: usize, drag_top_y: f32) -> usize {
    let mut thresholds = Vec::with_capacity(spans.len());
    let mut acc = first_top;
    for &span in spans {
        thresholds.push(acc + span * 0.5);
        acc += span;
    }
    let mut slot = cur_slot.min(spans.len());
    while slot > 0 && drag_top_y < thresholds[slot - 1] - 5. {
        slot -= 1;
    }
    while slot < thresholds.len() && drag_top_y > thresholds[slot] + 5. {
        slot += 1;
    }
    slot
}

fn move_list_first_in_memory(lists: &mut Vec<List>, dragged_id: Id) -> bool {
    let before = lists.clone();
    normalize_lists_in_memory(lists);
    let Some(pos) = lists.iter().position(|l| l.id == dragged_id) else { return false };
    let mut dragged = lists.remove(pos);
    dragged.parent_id = None;
    lists.insert(0, dragged);
    normalize_lists_in_memory(lists);
    *lists != before
}

fn move_list_last_top_in_memory(lists: &mut Vec<List>, dragged_id: Id) -> bool {
    let before = lists.clone();
    normalize_lists_in_memory(lists);
    let archived = fern_core::ListTree::build(lists).effectively_archived_ids();
    let Some(pos) = lists.iter().position(|l| l.id == dragged_id) else { return false };
    let mut dragged = lists.remove(pos);
    dragged.parent_id = None;
    let at = lists
        .iter()
        .rposition(|l| !archived.contains(&l.id))
        .map_or(0, |p| p + 1);
    lists.insert(at, dragged);
    normalize_lists_in_memory(lists);
    *lists != before
}

fn move_tag_first_in_memory(tags: &mut Vec<Tag>, dragged_name: &str) -> bool {
    let before = tags.clone();
    normalize_tags_in_memory(tags);
    let first_pinned = tags
        .iter()
        .find(|t| t.name != dragged_name && t.parent.is_none())
        .is_some_and(|t| t.pinned);
    let Some(pos) = tags.iter().position(|t| t.name == dragged_name) else { return false };
    let mut dragged = tags.remove(pos);
    dragged.parent = None;
    dragged.pinned = first_pinned;
    tags.insert(0, dragged);
    normalize_tags_in_memory(tags);
    *tags != before
}

fn move_tag_last_top_in_memory(tags: &mut Vec<Tag>, dragged_name: &str) -> bool {
    let before = tags.clone();
    normalize_tags_in_memory(tags);
    let last_pinned = tags
        .iter()
        .rev()
        .find(|t| t.name != dragged_name && t.parent.is_none())
        .is_some_and(|t| t.pinned);
    let Some(pos) = tags.iter().position(|t| t.name == dragged_name) else { return false };
    let mut dragged = tags.remove(pos);
    dragged.parent = None;
    dragged.pinned = last_pinned;
    tags.push(dragged);
    normalize_tags_in_memory(tags);
    *tags != before
}

fn move_tag_around_root_in_memory(
    tags: &mut Vec<Tag>,
    dragged_name: &str,
    target_root: &str,
    after: bool,
) -> bool {
    if dragged_name == target_root {
        return false;
    }
    let before = tags.clone();
    normalize_tags_in_memory(tags);
    let Some(target_pinned) = tags.iter().find(|t| t.name == target_root).map(|t| t.pinned) else {
        return false;
    };
    let Some(from) = tags.iter().position(|t| t.name == dragged_name) else { return false };
    let mut dragged = tags.remove(from);
    dragged.parent = None;
    dragged.pinned = target_pinned;
    let insert_at = if !after {
        tags.iter().position(|t| t.name == target_root).unwrap_or(tags.len())
    } else {
        tags.iter()
            .rposition(|t| t.name == target_root || t.parent.as_deref() == Some(target_root))
            .map_or(tags.len(), |p| p + 1)
    };
    tags.insert(insert_at, dragged);
    normalize_tags_in_memory(tags);
    *tags != before
}

fn move_subtag_relative_in_memory(
    tags: &mut Vec<Tag>,
    dragged_name: &str,
    target_sub: &str,
    parent_name: &str,
    after: bool,
) -> bool {
    if dragged_name == target_sub || dragged_name == parent_name {
        return false;
    }
    let before = tags.clone();
    normalize_tags_in_memory(tags);
    if tags.iter().any(|t| t.parent.as_deref() == Some(dragged_name)) {
        return false;
    }
    let Some(from) = tags.iter().position(|t| t.name == dragged_name) else { return false };
    let mut dragged = tags.remove(from);
    dragged.parent = Some(parent_name.to_owned());
    dragged.pinned = false;
    let Some(to) = tags.iter().position(|t| t.name == target_sub) else {
        tags.insert(from.min(tags.len()), dragged);
        return false;
    };
    tags.insert(to + usize::from(after), dragged);
    normalize_tags_in_memory(tags);
    *tags != before
}

fn reorder_parent_tag_in_memory(
    tags: &mut Vec<Tag>,
    dragged_name: &str,
    visible_others: &[(String, bool)],
    new_pos: usize,
    orig_pinned: bool,
) {
    normalize_tags_in_memory(tags);
    let pinned_count = visible_others.iter().filter(|(_, p)| *p).count();
    let new_pinned = if orig_pinned {
        new_pos <= pinned_count
    } else {
        new_pos < pinned_count
    };

    let mut dragged_family: Vec<Tag> = tags
        .iter()
        .filter(|t| t.name == dragged_name || t.parent.as_deref() == Some(dragged_name))
        .cloned()
        .collect();
    let Some(root) = dragged_family.first_mut() else { return };
    root.parent = None;
    root.pinned = new_pinned;

    tags.retain(|t| t.name != dragged_name && t.parent.as_deref() != Some(dragged_name));

    let clamped = new_pos.min(visible_others.len());
    let insert_at = if clamped < visible_others.len() {
        let target_name = &visible_others[clamped].0;
        tags.iter().position(|t| t.name == *target_name).unwrap_or(tags.len())
    } else if let Some((last_vis, _)) = visible_others.last() {
        tags.iter()
            .rposition(|t| t.name == *last_vis || t.parent.as_deref() == Some(last_vis.as_str()))
            .map_or(tags.len(), |p| p + 1)
    } else {
        0
    };
    tags.splice(insert_at..insert_at, dragged_family);
    normalize_tags_in_memory(tags);
}
