//! Searchable side menu shared by quick add and task context menus.

use std::collections::HashSet;

use fern_core::{Id, Store, Tag};
use gpui::{Entity, FocusHandle, Focusable};
use ui::{SubmenuItem, prelude::*};

use super::{ToggleCollapseFn, filter_tag_options, has_tag_hierarchy, ordered_tag_options, tag_option_tree_label};
use crate::i18n;
use crate::text_input::{Cancelled, Changed, Mode, Submitted, TextInput};

pub struct TagSubmenu {
    input: Entity<TextInput>,
    collapsed: HashSet<String>,
}

pub trait TagMenuHost: Sized + 'static {
    fn tag_menu(&mut self) -> &mut TagSubmenu;
    fn change_tag(&mut self, choice: TagChange, cx: &mut Context<Self>);
    fn dismiss_tags(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// Carry the requested state, not a snapshot of all tags. Another window may have
/// edited the task since the user opened the menu.
pub struct TagChange {
    name: String,
    selected: bool,
}

impl TagChange {
    pub fn apply(&self, tags: &mut Vec<String>) -> bool {
        let lower = self.name.to_lowercase();
        match (self.selected, tags.iter().position(|name| name.to_lowercase() == lower)) {
            (true, None) => tags.push(self.name.clone()),
            (false, Some(index)) => {
                tags.remove(index);
            }
            _ => return false,
        }
        true
    }

    pub fn save(&self, store: &Store, id: Id) -> anyhow::Result<bool> {
        store.set_task_tag(id, &self.name, self.selected)
    }
}

fn tag_name(text: &str) -> &str {
    text.trim().trim_start_matches('#').trim()
}

impl TagSubmenu {
    pub fn new<V: TagMenuHost>(window: &mut Window, cx: &mut Context<V>) -> Self {
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, i18n::t(cx).type_in_tag, cx));
        cx.observe_global::<i18n::CurrentLocale>(|view, cx| {
            view.tag_menu().input.update(cx, |input, cx| input.set_placeholder(i18n::t(cx).type_in_tag, cx));
        })
        .detach();
        cx.subscribe(&input, |_, _, _: &Changed, cx| cx.notify()).detach();
        cx.subscribe_in(&input, window, |view, _, _: &Cancelled, window, cx| {
            view.dismiss_tags(window, cx);
        })
        .detach();
        cx.subscribe_in(&input, window, |view, input, Submitted(text), window, cx| {
            let name = tag_name(text);
            if !name.is_empty() {
                view.change_tag(TagChange { name: name.to_owned(), selected: true }, cx);
                input.update(cx, |input, cx| input.clear(window, cx));
                cx.notify();
            }
        })
        .detach();
        Self { input, collapsed: HashSet::new() }
    }

    pub fn focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn dismiss(&self, return_to: &FocusHandle, window: &mut Window, cx: &mut App) {
        if self.focused(window, cx) {
            window.focus(return_to, cx);
        }
        self.input.update(cx, |input, cx| input.clear(window, cx));
    }

    pub fn item<V: TagMenuHost>(
        &self,
        id: &'static str,
        open: bool,
        tags: &[Tag],
        picked: &[String],
        cx: &Context<V>,
    ) -> SubmenuItem {
        let strings = i18n::t(cx);
        let item = SubmenuItem::new(id, strings.tags)
            .icon(IconName::Tag)
            .height(px(34.))
            .open(open)
            .hover_delay(std::time::Duration::from_millis(100))
            .focus_on_click(self.input.focus_handle(cx))
            .when(!picked.is_empty(), |item| {
                item.badge(Label::new(picked.len().to_string()).size(LabelSize::XSmall).color(Color::Accent))
            });
        if !open {
            return item;
        }
        let query = tag_name(self.input.read(cx).text()).to_owned();
        let filtering = !query.is_empty();
        let nested = !filtering && has_tag_hierarchy(tags);
        let options = if filtering {
            filter_tag_options(tags, picked, &query)
        } else {
            ordered_tag_options(tags, picked, &self.collapsed)
        };
        let lower_query = query.to_lowercase();
        let offer_new = filtering && !options.iter().any(|opt| opt.name.to_lowercase() == lower_query);
        let selected: HashSet<_> = picked.iter().map(|name| name.to_lowercase()).collect();
        let rows = options.into_iter().map(|opt| {
            let key = opt.name.to_lowercase();
            let checked = selected.contains(&key);
            let folded = self.collapsed.contains(&key);
            let fold = (nested && opt.has_children).then(|| {
                let owner = cx.entity().downgrade();
                Box::new(move |_: &mut Window, cx: &mut App| {
                    owner
                        .update(cx, |view, cx| {
                            let collapsed = &mut view.tag_menu().collapsed;
                            if !collapsed.remove(&key) {
                                collapsed.insert(key.clone());
                            }
                            cx.notify();
                        })
                        .ok();
                }) as ToggleCollapseFn
            });
            let label = tag_option_tree_label(
                &opt,
                checked,
                nested,
                folded,
                filtering,
                IconSize::Small,
                LabelSize::Default,
                fold,
                cx,
            );
            let name = opt.name;
            let selector = format!("tag-menu-option-{name}");
            div().debug_selector(move || selector).child(
                ListItem::new(SharedString::from(format!("tag-menu-{name}")))
                    .child(label)
                    .when(checked, |item| {
                        item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent))
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.change_tag(TagChange { name: name.clone(), selected: !checked }, cx);
                    })),
            )
        });
        let options = v_flex().id("tag-menu-options").p_1().children(rows).when(offer_new, |el| {
            el.child(
                div().debug_selector(|| "tag-menu-create".to_owned()).child(
                    ListItem::new("tag-menu-create")
                        .start_slot(Icon::new(IconName::Plus).size(IconSize::Small).color(Color::Accent))
                        .child(Label::new(format!("{}: {query}", strings.new_tag)).truncate())
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.change_tag(TagChange { name: query.clone(), selected: true }, cx);
                            view.tag_menu().input.update(cx, |input, cx| input.clear(window, cx));
                            cx.notify();
                        })),
                ),
            )
        });
        item.panel(
            px(240.),
            v_flex()
                .w_full()
                .child(
                    h_flex()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .border_b_1()
                        .border_color(cx.theme().colors().border_variant)
                        .child(Icon::new(IconName::Search).size(IconSize::Small).color(Color::Muted))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .debug_selector(|| "tag-menu-search".to_owned())
                                .child(self.input.clone()),
                        ),
                )
                .child(v_scroll("tag-menu-scroll", options).max_h(px(240.)).compact()),
        )
    }
}
