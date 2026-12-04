//! Unified hierarchical project picker model and rendering helpers shared across all views.
//!
//! Flattens active (non-archived, including transitively archived) projects using
//! [`fern_core::ListTree`] in tree order, clamping visual indentation so deep trees remain
//! legible in compact popovers and dropdowns.

use std::collections::HashSet;

use fern_core::{Id, List, ListTree};
use gpui::{AnyElement, App, MouseButton, Pixels, SharedString, Styled, Window, div, px};
use ui::{ProjectRing, prelude::*};

use crate::lists_panel::parse_color;

/// Maximum visual indent level before clamping (`6 * 12 px = 72 px`).
pub const MAX_PICKER_INDENT_DEPTH: usize = 6;
/// Horizontal indentation step per tree depth level in pickers.
pub const PICKER_INDENT_STEP: f32 = 12.0;
const CHEVRON_SLOT_W: f32 = 16.0;

/// One active project entry in flattened tree order for dropdowns and popovers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectOption {
    pub id: Id,
    pub name: String,
    /// Full path from root to this project (`"Parent / Child"`).
    pub path: String,
    pub depth: usize,
    pub has_children: bool,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub completed: bool,
}

/// Returns active (non-archived, transitively filtered) projects in DFS tree order.
/// When `exclude_subtree` is `Some(root_id)`, `root_id` and all of its descendants are omitted
/// (used when choosing a new parent project to prevent cycles).
pub fn active_project_options(lists: &[List], exclude_subtree: Option<Id>) -> Vec<ProjectOption> {
    active_project_options_with_collapsed(lists, exclude_subtree, &HashSet::new())
}

/// Variant of [`active_project_options`] that omits descendants of projects in `collapsed`.
pub fn active_project_options_with_collapsed(
    lists: &[List],
    exclude_subtree: Option<Id>,
    collapsed: &HashSet<Id>,
) -> Vec<ProjectOption> {
    let tree = ListTree::build(lists);
    let excluded: HashSet<Id> = exclude_subtree
        .map(|id| tree.subtree_ids(id))
        .unwrap_or_default();
    tree.flatten_active_with_depth(|id| !collapsed.contains(&id))
        .into_iter()
        .filter(|(list, _)| !excluded.contains(&list.id))
        .map(|(list, depth)| {
            let has_children = tree
                .active_children(list.id)
                .any(|child| !excluded.contains(&child.id));
            ProjectOption {
                id: list.id,
                name: list.name.clone(),
                path: tree.path_label(list.id, " / "),
                depth,
                has_children,
                color: list.color.clone(),
                icon: list.icon.clone(),
                completed: list.completed_at.is_some(),
            }
        })
        .collect()
}

/// Filters flattened project options by matching either the project name or its full ancestor path.
pub fn filter_project_options<'a>(options: &'a [ProjectOption], query: &str) -> Vec<&'a ProjectOption> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return options.iter().collect();
    }
    options
        .iter()
        .filter(|opt| opt.name.to_lowercase().contains(&q) || opt.path.to_lowercase().contains(&q))
        .collect()
}

/// Visual left padding for a project at `depth` in pickers and menus.
pub fn indent_px(depth: usize) -> Pixels {
    px(depth.min(MAX_PICKER_INDENT_DEPTH) as f32 * PICKER_INDENT_STEP)
}

/// Optional compact depth indicator (`·7`, `·8`, …) for projects deeper than the indent cap.
pub fn depth_badge(depth: usize) -> Option<SharedString> {
    (depth > MAX_PICKER_INDENT_DEPTH).then(|| SharedString::from(format!("·{depth}")))
}

/// Compact project ring (or emoji) icon for picker rows.
pub fn project_option_icon(opt: &ProjectOption, size: Pixels, cx: &App) -> AnyElement {
    let ring_color = parse_color(opt.color.as_deref()).unwrap_or(cx.theme().colors().accent);
    ProjectRing::new(ring_color)
        .icon(opt.icon.clone())
        .completed(opt.completed)
        .size(size)
        .into_any_element()
}

/// Label content for a project option row: clamped indentation + optional deep-branch badge + name.
pub fn project_option_label(
    opt: &ProjectOption,
    selected: bool,
    show_path_on_filter: bool,
    cx: &App,
) -> AnyElement {
    project_option_tree_label(opt, selected, false, false, show_path_on_filter, None, cx)
}

/// Callback invoked when a parent project's collapse chevron is clicked.
pub type ToggleCollapseFn = Box<dyn Fn(&mut Window, &mut App)>;

/// Collapsible tree project row content for interactive project pickers.
#[allow(clippy::too_many_arguments)]
pub fn project_option_tree_label(
    opt: &ProjectOption,
    selected: bool,
    any_nested: bool,
    collapsed: bool,
    show_path_on_filter: bool,
    on_toggle: Option<ToggleCollapseFn>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let color = if selected { Color::Accent } else { Color::Default };
    let text: SharedString = if show_path_on_filter && opt.depth > 0 {
        opt.path.clone().into()
    } else {
        opt.name.clone().into()
    };
    let indent = if show_path_on_filter { px(0.) } else { indent_px(opt.depth) };
    let badge = if show_path_on_filter { None } else { depth_badge(opt.depth) };
    let show_chevron_gutter = any_nested && !show_path_on_filter;
    let fold_id = SharedString::from(format!("project-picker-fold-{}", opt.id));
    let fold_selector = fold_id.to_string();
    h_flex()
        .min_w_0()
        .flex_1()
        .items_center()
        .gap_1p5()
        .pl(indent)
        .when(show_chevron_gutter, |el| {
            el.child(if opt.has_children {
                if let Some(toggle) = on_toggle {
                    div()
                        .id(fold_id.clone())
                        .debug_selector(move || fold_selector)
                        .group(fold_id.clone())
                        .flex_none()
                        .size(px(CHEVRON_SLOT_W))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(colors.element_hover))
                        .child(
                            Icon::new(if collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Muted)
                            .group_hover_color(fold_id, colors.text),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            toggle(window, cx);
                        })
                        .into_any_element()
                } else {
                    div().flex_none().size(px(CHEVRON_SLOT_W)).into_any_element()
                }
            } else {
                div().flex_none().size(px(CHEVRON_SLOT_W)).into_any_element()
            })
        })
        .child(project_option_icon(opt, px(13.), cx))
        .when_some(badge, |el, b| {
            el.child(Label::new(b).size(LabelSize::XSmall).color(Color::Muted))
        })
        .child(div().min_w_0().flex_1().child(Label::new(text).color(color).truncate()))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fern_core::{Kind, List};
    use uuid::Uuid;

    fn mk(name: &str, parent_id: Option<Id>, archived: bool) -> List {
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
            archived,
            notes: String::new(),
            deadline: None,
            completed_at: None,
        }
    }

    #[test]
    fn active_options_exclude_archived_subtrees_and_self_descendants() {
        let root = mk("Work", None, false);
        let child = mk("Q4", Some(root.id), false);
        let grand = mk("Launch", Some(child.id), false);
        let arch = mk("Old", Some(root.id), true);
        let arch_child = mk("OldSub", Some(arch.id), false);

        let child_id = child.id;
        let lists = vec![root, child, grand, arch, arch_child];
        let all = active_project_options(&lists, None);
        assert_eq!(all.iter().map(|o| (o.name.as_str(), o.depth)).collect::<Vec<_>>(), vec![
            ("Work", 0),
            ("Q4", 1),
            ("Launch", 2),
        ]);
        assert_eq!(all[2].path, "Work / Q4 / Launch");

        // Excluding `child` omits both `Q4` and its descendant `Launch`.
        let excl = active_project_options(&lists, Some(child_id));
        assert_eq!(excl.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), vec!["Work"]);

        // Filtering matches ancestor path too.
        let filtered = filter_project_options(&all, "work / q4");
        assert_eq!(filtered.len(), 2);
        assert_eq!(depth_badge(6), None);
        assert_eq!(depth_badge(7), Some(SharedString::from("·7")));
    }
}
