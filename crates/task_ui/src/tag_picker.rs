//! Unified hierarchical tag picker model and rendering helpers shared across all views.
//!
//! Flattens tags into cycle-safe DFS tree order matching the sidebar (`lists_panel`),
//! supporting optional collapse/expand chevrons in popovers and `Parent / Child` path
//! matching while filtering.

use std::collections::{HashMap, HashSet};

use fern_core::Tag;
use gpui::{AnyElement, App, MouseButton, Pixels, SharedString, Styled, Window, div, px};
use ui::prelude::*;

use crate::lists_panel;

mod submenu;
pub use submenu::{TagChange, TagMenuHost, TagSubmenu};

/// Maximum visual indent level before clamping (`6 * 14 px = 84 px`).
pub const MAX_TAG_PICKER_INDENT_DEPTH: usize = 6;
/// Horizontal indentation step per tree depth level in tag pickers.
pub const TAG_PICKER_INDENT_STEP: f32 = 14.0;
const CHEVRON_SLOT_W: f32 = 16.0;

/// One tag entry in flattened tree order for dropdowns, filters, and popovers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagOption {
    pub name: String,
    /// Full path from root to this tag (`"Parent / Child"`).
    pub path: String,
    pub depth: usize,
    pub has_children: bool,
    pub color: Option<String>,
    pub pinned: bool,
}

/// Returns whether any tag in `tags` currently has a valid parent present in `tags`.
pub fn has_tag_hierarchy(tags: &[Tag]) -> bool {
    let known: HashSet<String> = tags.iter().map(|t| t.name.to_lowercase()).collect();
    tags.iter().any(|t| {
        t.parent
            .as_deref()
            .map(str::to_lowercase)
            .is_some_and(|p| p != t.name.to_lowercase() && known.contains(&p))
    })
}

/// Flattens `tags` in sidebar tree order (pinned roots first, children under their parent),
/// respecting `collapsed` (lowercased parent names whose descendants are folded) and appending
/// any `extra_names` not already present in `tags` at depth 0.
pub fn ordered_tag_options(
    tags: &[Tag],
    extra_names: &[String],
    collapsed: &HashSet<String>,
) -> Vec<TagOption> {
    let mut lower_to_idx: HashMap<String, usize> = HashMap::with_capacity(tags.len());
    for (idx, tag) in tags.iter().enumerate() {
        lower_to_idx.entry(tag.name.to_lowercase()).or_insert(idx);
    }

    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut roots: Vec<usize> = Vec::new();
    for (idx, tag) in tags.iter().enumerate() {
        let parent_idx = tag
            .parent
            .as_deref()
            .and_then(|p| lower_to_idx.get(&p.to_lowercase()).copied())
            .filter(|&p| p != idx);
        match parent_idx {
            Some(p) => children.entry(p).or_default().push(idx),
            None => roots.push(idx),
        }
    }
    roots.sort_by_key(|&idx| !tags[idx].pinned);

    let mut visited = vec![false; tags.len()];
    let mut out = Vec::with_capacity(tags.len() + extra_names.len());

    #[allow(clippy::too_many_arguments)]
    fn walk(
        idx: usize,
        depth: usize,
        prefix: &str,
        tags: &[Tag],
        children: &HashMap<usize, Vec<usize>>,
        collapsed: &HashSet<String>,
        visited: &mut [bool],
        out: &mut Vec<TagOption>,
    ) {
        if visited[idx] {
            return;
        }
        visited[idx] = true;
        let tag = &tags[idx];
        let path = if prefix.is_empty() {
            tag.name.clone()
        } else {
            format!("{prefix} / {}", tag.name)
        };
        let child_indices = children.get(&idx).map(Vec::as_slice).unwrap_or(&[]);
        let has_children = child_indices.iter().any(|&c| !visited[c]);
        let is_collapsed = collapsed.contains(&tag.name.to_lowercase());
        out.push(TagOption {
            name: tag.name.clone(),
            path: path.clone(),
            depth,
            has_children,
            color: tag.color.clone(),
            pinned: tag.pinned,
        });
        fn mark_subtree_visited(
            idx: usize,
            children: &HashMap<usize, Vec<usize>>,
            visited: &mut [bool],
        ) {
            if visited[idx] {
                return;
            }
            visited[idx] = true;
            if let Some(child_indices) = children.get(&idx) {
                for &child in child_indices {
                    mark_subtree_visited(child, children, visited);
                }
            }
        }

        if is_collapsed {
            for &child in child_indices {
                mark_subtree_visited(child, children, visited);
            }
        } else {
            for &child in child_indices {
                walk(child, depth + 1, &path, tags, children, collapsed, visited, out);
            }
        }
    }

    for root in roots {
        walk(root, 0, "", tags, &children, collapsed, &mut visited, &mut out);
    }
    // Cycle fallback: visit any remaining tags participating in a parent cycle as depth-0 roots.
    for idx in 0..tags.len() {
        if !visited[idx] {
            walk(idx, 0, "", tags, &children, collapsed, &mut visited, &mut out);
        }
    }

    let mut seen: HashSet<String> = tags.iter().map(|t| t.name.to_lowercase()).collect();
    for extra in extra_names {
        let lower = extra.to_lowercase();
        if seen.insert(lower) {
            out.push(TagOption {
                name: extra.clone(),
                path: extra.clone(),
                depth: 0,
                has_children: false,
                color: None,
                pinned: false,
            });
        }
    }

    out
}

/// Filters flattened tags (ignoring collapsed state so folded children remain searchable)
/// matching either the tag's own name or its full ancestor path (`"Parent / Child"`).
pub fn filter_tag_options(tags: &[Tag], extra_names: &[String], query: &str) -> Vec<TagOption> {
    let all = ordered_tag_options(tags, extra_names, &HashSet::new());
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|opt| opt.name.to_lowercase().contains(&q) || opt.path.to_lowercase().contains(&q))
        .collect()
}

/// Visual left padding for a tag at `depth` in pickers and menus.
pub fn indent_px(depth: usize) -> Pixels {
    px(depth.min(MAX_TAG_PICKER_INDENT_DEPTH) as f32 * TAG_PICKER_INDENT_STEP)
}

/// Optional compact depth indicator (`·7`, `·8`, …) for tags deeper than the indent cap.
pub fn depth_badge(depth: usize) -> Option<SharedString> {
    (depth > MAX_TAG_PICKER_INDENT_DEPTH).then(|| SharedString::from(format!("·{depth}")))
}

/// Compact indented tag row content (icon + label) for dropdowns and filters.
pub fn tag_option_label(
    opt: &TagOption,
    selected: bool,
    show_path_on_filter: bool,
    icon_size: IconSize,
    label_size: LabelSize,
    cx: &App,
) -> AnyElement {
    tag_option_tree_label(
        opt,
        selected,
        false,
        false,
        show_path_on_filter,
        icon_size,
        label_size,
        None,
        cx,
    )
}

/// Callback invoked when a parent tag's collapse chevron is clicked.
pub type ToggleCollapseFn = Box<dyn Fn(&mut Window, &mut App)>;

/// Collapsible tree tag row content for interactive tag pickers.
#[allow(clippy::too_many_arguments)]
pub fn tag_option_tree_label(
    opt: &TagOption,
    selected: bool,
    any_nested: bool,
    collapsed: bool,
    show_path_on_filter: bool,
    icon_size: IconSize,
    label_size: LabelSize,
    on_toggle: Option<ToggleCollapseFn>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let text_color = if selected { Color::Accent } else { Color::Default };
    let icon_color = lists_panel::color(opt.color.as_deref(), cx);
    let text: SharedString = if show_path_on_filter && opt.depth > 0 {
        opt.path.clone().into()
    } else {
        opt.name.clone().into()
    };
    let indent = if show_path_on_filter { px(0.) } else { indent_px(opt.depth) };
    let badge = if show_path_on_filter { None } else { depth_badge(opt.depth) };
    let show_chevron_gutter = any_nested && !show_path_on_filter;
    let fold_id = SharedString::from(format!("tag-picker-fold-{}", opt.name));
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
        .child(Icon::new(IconName::Tag).size(icon_size).color(icon_color))
        .when_some(badge, |el, b| {
            el.child(Label::new(b).size(LabelSize::XSmall).color(Color::Muted))
        })
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(Label::new(text).size(label_size).color(text_color).truncate()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str, parent: Option<&str>, pinned: bool, color: Option<&str>) -> Tag {
        Tag {
            name: name.to_owned(),
            open_count: 0,
            color: color.map(str::to_owned),
            parent: parent.map(str::to_owned),
            pinned,
        }
    }

    #[test]
    fn ordered_tags_preserve_hierarchy_pinning_folding_and_cycles() {
        let tags = vec![
            tag("1", None, false, Some("#e15b64")),
            tag("11", Some("1"), false, Some("#4a90e2")),
            tag("111", Some("11"), false, None),
            tag("Pinned", None, true, None),
            tag("Orphan", Some("Missing"), false, None),
        ];
        assert!(has_tag_hierarchy(&tags));

        let full = ordered_tag_options(&tags, &["Draft".to_owned()], &HashSet::new());
        assert_eq!(
            full.iter()
                .map(|o| (o.name.as_str(), o.depth, o.has_children, o.path.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("Pinned", 0, false, "Pinned"),
                ("1", 0, true, "1"),
                ("11", 1, true, "1 / 11"),
                ("111", 2, false, "1 / 11 / 111"),
                ("Orphan", 0, false, "Orphan"),
                ("Draft", 0, false, "Draft"),
            ]
        );

        // Collapsing "1" hides its descendants ("11" and "111").
        let collapsed = HashSet::from(["1".to_owned()]);
        let folded = ordered_tag_options(&tags, &[], &collapsed);
        assert_eq!(
            folded.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
            vec!["Pinned", "1", "Orphan"]
        );

        // Filtering ignores collapsed state and matches ancestor paths.
        let filtered = filter_tag_options(&tags, &[], "1 / 11");
        assert_eq!(
            filtered.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
            vec!["11", "111"]
        );

        // Cycles never infinite-loop and every tag still appears once.
        let cyclic = vec![tag("A", Some("B"), false, None), tag("B", Some("A"), false, None)];
        let cyc = ordered_tag_options(&cyclic, &[], &HashSet::new());
        assert_eq!(cyc.len(), 2);
    }
}
