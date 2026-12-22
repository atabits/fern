//! Session-only inputs. Text, tags, attachments and date choices never enter tab settings.
//! An Inbox draft must never appear in Today or inherit another tab's target.
use super::*;

#[derive(Default)]
struct PendingAdd {
    text: String,
    draft: AddDraft,
    inline: Option<Id>,
}

struct ColumnAdd {
    key: String,
    target: DropTarget,
    input: Entity<TextInput>,
}

#[derive(Default)]
pub(super) struct Drafts {
    owner: Option<View>,
    pub(super) inline: Option<Id>,
    lists: HashMap<View, PendingAdd>,
    columns: HashMap<View, ColumnAdd>,
}

impl TodoView {
    // Called only after a successful snapshot, including a redirect after a remote delete.
    pub(in crate::todo_view) fn sync_project_input(&mut self, cx: &mut Context<Self>) {
        let next = self.view.clone();
        let saved = &mut self.projects.pending;
        if saved.owner.as_ref() == Some(&next) {
            return;
        }
        let text = self.quick_add.input.read(cx).text().to_owned();
        let draft = std::mem::take(&mut self.quick_add.draft);
        let inline = saved.inline.take();
        let editing = !text.is_empty();
        if let Some(previous) = saved.owner.replace(next.clone())
            && (editing || draft != AddDraft::default())
        {
            saved.lists.insert(previous, PendingAdd { text, draft, inline });
        }
        let pending = saved.lists.remove(&next).unwrap_or_default();
        self.quick_add.draft = pending.draft;
        self.quick_add.templates_open = false;
        self.quick_add.menu_open = false;
        self.quick_add.side = None;
        self.quick_add.input_box_open = false;
        self.quick_add.date_month = None;
        self.quick_add.date_row = None;
        self.quick_add.range = None;
        if editing || !pending.text.is_empty() {
            self.quick_add.input.update(cx, |input, cx| input.set_text(pending.text, cx));
            self.update_quick_add_hint(cx);
        }
        if let (View::List(root), Some(child)) = (next, pending.inline)
            && self.preferences.show_subprojects_in_list
            && !self.is_list_archived(root)
            && fern_core::ListTree::build(&self.lists).active_descendants(root).iter().any(|l| l.id == child)
        {
            self.active_inline_project = Some(child);
            self.sync_input_placeholder(cx);
        }
    }

    /// A plugin may finish adding a task after a switch, even when both tabs contain
    /// identical text. Consume only the submitted draft in the originating tab.
    pub(in crate::todo_view) fn finish_background_add(&mut self, view: &View, text: &str, draft: &AddDraft) -> bool {
        let saved = &mut self.projects.pending;
        if saved.owner.as_ref() == Some(view) {
            return false;
        }
        if saved.lists.get(view).is_some_and(|item| item.text == text && &item.draft == draft) {
            saved.lists.remove(view);
        }
        true
    }

    pub(super) fn has_tab_draft(&self, view: &View, cx: &App) -> bool {
        let pending = &self.projects.pending;
        let typed = |input: &Entity<TextInput>| !input.read(cx).text().is_empty();
        let live = self.view == *view && (
            typed(&self.quick_add.input) || self.quick_add.draft != AddDraft::default()
            || self.kanban.column_add.as_ref().is_some_and(|(_, _, input)| typed(input))
            || self.kanban.quick_adds.values().any(|(_, input)| typed(input))
        );
        live || pending.lists.contains_key(view)
            || pending.columns.get(view).is_some_and(|column| typed(&column.input))
            || self.projects.drafts.contains_key(view)
    }

    pub(super) fn stash_column_input(&mut self, cx: &App) {
        if let Some((key, target, input)) = self.kanban.column_add.take()
            && !input.read(cx).text().is_empty()
        {
            self.projects.pending.columns.insert(self.view.clone(), ColumnAdd { key, target, input });
        }
    }

    pub(super) fn restore_column_input(&mut self, cx: &App) {
        if !self.kanban.enabled || self.kanban.quick_add || self.kanban.column_add.is_some() {
            return;
        }
        let Some(pending) = self.projects.pending.columns.get(&self.view) else { return };
        let columns = self.board_columns(i18n::t(cx), cx);
        if columns.iter().any(|c| c.key == pending.key && c.drop.as_ref() == Some(&pending.target))
            && let Some(saved) = self.projects.pending.columns.remove(&self.view)
        {
            self.kanban.column_add = Some((saved.key, saved.target, saved.input));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn project_tabs_park_drafts_without_creating_tasks_or_leaking_input(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let [a, b, c] = ["List A", "List B", "Board"].map(|name| store.create_list(name).unwrap().id);
        let section = store.add_list_section(Some(c), "Doing").unwrap();
        store.set_setting(&format!("kanban:list:{c}"), "1").unwrap();
        store.set_setting("kanban:quick_add", "0").unwrap();
        let (_, cursor) = store.changes_since(0).unwrap();
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let mut v = TodoView::new(store.clone(), window, cx);
            v.toggle_lists(cx);
            v.select_view(View::List(a), window, cx);
            v
        });
        cx.simulate_resize(gpui::size(px(1300.), px(740.)));
        cx.run_until_parked();
        cx.update(|window, cx| view.update(cx, |v, cx| {
            v.quick_add.input.update(cx, |input, cx| input.set_text("A draft", cx));
            v.quick_add.draft.tags = vec!["Design".to_string()];
            v.quick_add.draft.files = vec!["demo.txt".into()];
            let original = v.quick_add.draft.clone();
            v.select_view(View::List(b), window, cx);
            assert_eq!(v.quick_add.input.read(cx).text(), "");
            assert_eq!(v.quick_add.draft, AddDraft::default());
            v.quick_add.input.update(cx, |input, cx| input.set_text("B draft", cx));
            v.select_view(View::List(a), window, cx);
            assert_eq!(v.quick_add.input.read(cx).text(), "A draft");
            assert_eq!(v.quick_add.draft, original);
            assert!(v.finish_background_add(&View::List(b), "B draft", &AddDraft::default()));
            assert_eq!(v.quick_add.input.read(cx).text(), "A draft");
            v.select_view(View::List(b), window, cx);
            assert_eq!(v.quick_add.input.read(cx).text(), "");
            v.select_view(View::List(c), window, cx);
            let key = format!("sec:{}", section.id);
            let columns = v.board_columns(i18n::t(cx), cx);
            let target = columns.iter().find(|col| col.key == key).unwrap().drop.clone().unwrap();
            v.start_column_add(key, target, window, cx);
            v.kanban.column_add.as_ref().unwrap().2.update(cx, |input, cx| input.set_text("Unsent", cx));
        }));
        cx.run_until_parked();
        let click = |cx: &mut gpui::VisualTestContext, id| {
            let pt = cx.debug_bounds(format!("project-tab-{id}").leak()).unwrap().center();
            cx.simulate_click(pt, gpui::Modifiers::default());
            cx.run_until_parked();
        };
        click(cx, a);
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.quick_add.input.read(cx).text(), "A draft");
            assert!(v.kanban.column_add.is_none());
        });
        click(cx, c);
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.kanban.column_add.as_ref().unwrap().2.read(cx).text(), "Unsent");
            assert!(v.tasks.is_empty());
        });
        assert!(store.changes_since(cursor).unwrap().0.is_empty());
    }
}
