//! Session-only inputs. Text, tags, attachments and date choices never enter tab settings.
//! An Inbox draft must never appear in Today or inherit another tab's target.
use super::*;
use crate::task_detail::CommentDrafts;

// The list detail and the board card are independent editors, even when
// they happen to show the same task.
type TabComments = [CommentDrafts; 2];

#[derive(Clone, Default, PartialEq, Eq)]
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
    exit_prompt: bool,
    pub(super) inline: Option<Id>,
    lists: HashMap<View, PendingAdd>,
    comments: HashMap<View, TabComments>,
    columns: HashMap<View, Vec<ColumnAdd>>,
}

/// An exit decision covers only the inputs the user actually reviewed. This
/// value is kept in memory until all workspaces agree to quit or restart.
#[derive(PartialEq, Eq)]
pub struct TaskDraftSnapshot {
    lists: HashMap<View, PendingAdd>,
    comments: HashMap<View, TabComments>,
    other_comments: Vec<(gpui::EntityId, CommentDrafts)>,
    columns: HashMap<View, Vec<(String, DropTarget, String)>>,
    boards: HashMap<View, BoardDrafts>,
}

/// The transferable part of one tab. A temporary column gets a fresh input
/// and subscriptions in its destination, just like the permanent fields.
#[derive(Default, PartialEq, Eq)]
pub(super) struct TabDraft {
    list: Option<PendingAdd>,
    comments: TabComments,
    columns: Vec<(String, DropTarget, String)>,
    boards: BoardDrafts,
}

impl TaskDraftSnapshot {
    fn take_tab(&mut self, view: &View) -> TabDraft {
        TabDraft {
            list: self.lists.remove(view),
            comments: self.comments.remove(view).unwrap_or_default(),
            columns: self.columns.remove(view).unwrap_or_default(),
            boards: self.boards.remove(view).unwrap_or_default(),
        }
    }
}

impl TodoView {
    fn other_comment_drafts(&self, cx: &App) -> Vec<(Entity<TaskDetail>, CommentDrafts)> {
        crate::task_detail::window_comment_editors(self.window_handle, cx)
            .filter(|editor| editor != &self.detail && editor != &self.card_detail)
            .filter(|editor| editor.read(cx).has_comment_drafts(cx))
            .map(|editor| {
                let drafts = editor.read(cx).comment_drafts(cx);
                (editor, drafts)
            })
            .collect()
    }

    fn tab_comments(&self, cx: &App) -> TabComments {
        [&self.detail, &self.card_detail].map(|editor| editor.read(cx).comment_drafts(cx))
    }

    fn replace_tab_comments(&self, [list, card]: TabComments, cx: &mut App) -> TabComments {
        [
            self.detail.update(cx, |editor, cx| editor.replace_comment_drafts(list, cx)),
            self.card_detail.update(cx, |editor, cx| editor.replace_comment_drafts(card, cx)),
        ]
    }

    pub fn draft_snapshot(&self, cx: &App) -> TaskDraftSnapshot {
        let pending = &self.projects.pending;
        let mut comments = pending.comments.clone();
        let live = self.tab_comments(cx);
        if live.iter().any(|drafts| !drafts.is_empty()) {
            comments.insert(self.view.clone(), live);
        }
        let mut lists = pending.lists.clone();
        lists.insert(self.view.clone(), PendingAdd {
            text: self.quick_add.input.read(cx).text().to_owned(),
            draft: self.quick_add.draft.clone(),
            inline: self.active_inline_project,
        });
        lists.retain(|_, draft| !draft.text.trim().is_empty() || draft.draft != AddDraft::default());
        let mut columns: HashMap<_, Vec<_>> = HashMap::new();
        for (view, parked) in &pending.columns {
            for column in parked {
                columns.entry(view.clone()).or_default().push((
                    column.key.clone(), column.target.clone(), column.input.read(cx).text().to_owned(),
                ));
            }
        }
        if let Some((key, target, input)) = &self.kanban.column_add {
            columns.entry(self.view.clone()).or_default().push((key.clone(), target.clone(), input.read(cx).text().to_owned()));
        }
        columns.retain(|_, entries| {
            entries.retain(|(_, _, text)| !text.trim().is_empty());
            !entries.is_empty()
        });
        let mut boards = self.projects.drafts.clone();
        for (key, (target, field)) in &self.kanban.quick_adds {
            let text = field.read(cx).text();
            if !text.trim().is_empty() {
                boards.entry(self.view.clone()).or_default()
                    .insert((key.clone(), target.clone()), text.to_owned());
            }
        }
        boards.retain(|_, entries| {
            entries.retain(|_, text| !text.trim().is_empty());
            !entries.is_empty()
        });
        let other_comments = self.other_comment_drafts(cx).into_iter()
            .map(|(editor, drafts)| (editor.entity_id(), drafts)).collect();
        TaskDraftSnapshot { lists, comments, other_comments, columns, boards }
    }

    pub(super) fn tab_draft(&self, view: &View, cx: &App) -> TabDraft {
        self.draft_snapshot(cx).take_tab(view)
    }

    pub(super) fn remove_parked_draft(&mut self, view: &View) {
        self.projects.pending.lists.remove(view);
        self.projects.pending.comments.remove(view);
        self.projects.pending.columns.remove(view);
        self.projects.drafts.remove(view);
    }

    pub(super) fn receive_tab_draft(&mut self, draft: TabDraft, window: &mut Window, cx: &mut Context<Self>) {
        if draft.comments.iter().any(|drafts| !drafts.is_empty()) {
            self.replace_tab_comments(draft.comments, cx);
        }
        if let Some(list) = draft.list {
            self.active_inline_project = None;
            self.apply_pending_add(list, true, cx);
        }
        if !draft.columns.is_empty() {
            self.kanban.column_add = None;
        }
        for (key, target, text) in draft.columns {
            let input = self.new_column_input(window, cx);
            input.update(cx, |input, cx| input.set_text(text, cx));
            self.projects.pending.columns.entry(self.view.clone()).or_default().push(ColumnAdd { key, target, input });
        }
        if !draft.boards.is_empty() {
            self.projects.drafts.insert(self.view.clone(), draft.boards);
        }
        self.restore_project_drafts(cx);
    }

    // Called only after a successful snapshot, including a redirect after a remote delete.
    pub(in crate::todo_view) fn sync_project_input(&mut self, cx: &mut Context<Self>) {
        let next = self.view.clone();
        if self.projects.pending.owner.as_ref() == Some(&next) {
            return;
        }
        let incoming = self.projects.pending.comments.remove(&next).unwrap_or_default();
        let comments = self.replace_tab_comments(incoming, cx);
        let saved = &mut self.projects.pending;
        let text = self.quick_add.input.read(cx).text().to_owned();
        let draft = std::mem::take(&mut self.quick_add.draft);
        let inline = saved.inline.take();
        let editing = !text.is_empty();
        if let Some(previous) = saved.owner.replace(next.clone()) {
            if comments.iter().any(|drafts| !drafts.is_empty()) {
                saved.comments.insert(previous.clone(), comments);
            }
            if editing || draft != AddDraft::default() {
                saved.lists.insert(previous, PendingAdd { text, draft, inline });
            }
        }
        let pending = saved.lists.remove(&next).unwrap_or_default();
        self.apply_pending_add(pending, editing, cx);
    }

    fn apply_pending_add(&mut self, pending: PendingAdd, editing: bool, cx: &mut Context<Self>) {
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
        if let (View::List(root), Some(child)) = (&self.view, pending.inline)
            && self.preferences.show_subprojects_in_list
            && !self.is_list_archived(*root)
            && fern_core::ListTree::build(&self.lists).active_descendants(*root).iter().any(|l| l.id == child)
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

    /// Enter keeps a live editor open for the next task. If the user left
    /// before the hook returned, discard the submitted editor by identity.
    pub(in crate::todo_view) fn finish_column_add(
        &mut self,
        input: &Entity<TextInput>,
        close_after_save: bool,
    ) {
        if self
            .kanban
            .column_add
            .as_ref()
            .is_some_and(|(_, _, field)| field == input)
        {
            if close_after_save {
                self.kanban.column_add = None;
            }
        } else {
            self.projects.pending.columns.retain(|_, columns| {
                columns.retain(|saved| &saved.input != input);
                !columns.is_empty()
            });
        }
    }

    /// A permanent column is either a parked text snapshot or a live field.
    /// The same column key can be reused by a different project or drop target.
    pub(in crate::todo_view) fn finish_board_add(
        &mut self,
        view: &View,
        key: String,
        target: &DropTarget,
        text: &str,
    ) -> Option<Entity<TextInput>> {
        if view == &self.view
            && let Some((current, input)) = self.kanban.quick_adds.get(&key)
            && current == target
        {
            return Some(input.clone());
        }
        let drafts = self.projects.drafts.get_mut(view)?;
        let slot = (key, target.clone());
        if drafts.get(&slot).is_some_and(|saved| saved == text) {
            drafts.remove(&slot);
            if drafts.is_empty() {
                self.projects.drafts.remove(view);
            }
        }
        None
    }

    pub(super) fn has_tab_draft(&self, view: &View, cx: &App) -> bool {
        let pending = &self.projects.pending;
        let typed = |input: &Entity<TextInput>| !input.read(cx).text().trim().is_empty();
        let live = self.view == *view && (
            typed(&self.quick_add.input) || self.quick_add.draft != AddDraft::default()
            || self.detail.read(cx).has_comment_drafts(cx) || self.card_detail.read(cx).has_comment_drafts(cx)
            || self.kanban.column_add.as_ref().is_some_and(|(_, _, input)| typed(input))
            || self.kanban.quick_adds.values().any(|(_, input)| typed(input))
        );
        live || pending.comments.contains_key(view)
            || pending.lists.get(view).is_some_and(|p| !p.text.trim().is_empty() || p.draft != AddDraft::default())
            || pending.columns.get(view).is_some_and(|columns| columns.iter().any(|column| typed(&column.input)))
            || self.projects.drafts.get(view).is_some_and(|items| items.values().any(|text| !text.trim().is_empty()))
    }

    fn draft_views(&self) -> impl Iterator<Item = &View> {
        let pending = &self.projects.pending;
        // Prefer what's on screen, then the last visited tab. Closed tabs and
        // drafts beyond the bounded scroll history still need protection.
        std::iter::once(&self.view)
            .chain(self.projects.positions.iter().map(|p| &p.view))
            .chain(pending.lists.keys()).chain(pending.comments.keys()).chain(pending.columns.keys()).chain(self.projects.drafts.keys())
    }

    fn unsent_task_target(&self, cx: &App) -> Option<View> {
        self.draft_views().find(|v| self.has_tab_draft(v, cx)).cloned()
    }

    /// When a draft cannot be reopened, offer all draft text in this window.
    /// Consume each tab once from the snapshot, leaving the editors untouched.
    pub fn unavailable_task_text(&self, cx: &App) -> String {
        let mut snapshot = self.draft_snapshot(cx);
        let mut lines = Vec::new();
        for view in self.draft_views() {
            let tab = snapshot.take_tab(view);
            for comments in tab.comments {
                lines.extend(comments.values().map(|draft| draft.recovery_text()));
            }
            if let Some(list) = tab.list {
                lines.push(list.text);
            }
            lines.extend(tab.columns.into_iter().map(|(_, _, text)| text));
            lines.extend(tab.boards.into_values());
        }
        for (_, comments) in snapshot.other_comments {
            lines.extend(comments.values().map(|draft| draft.recovery_text()));
        }
        lines.retain(|s| !s.trim().is_empty());
        lines.join("\n")
    }

    pub fn begin_draft_exit(&mut self, cx: &mut Context<Self>) -> bool {
        self.projects.pending.exit_prompt = self.unsent_task_target(cx).is_some()
            || !self.other_comment_drafts(cx).is_empty();
        self.projects.pending.exit_prompt
    }

    pub fn cancel_draft_exit(&mut self) {
        self.projects.pending.exit_prompt = false;
    }

    pub(in crate::todo_view) fn draft_exit_open(&self) -> bool {
        self.projects.pending.exit_prompt
    }

    /// Return to the originating field. Never synthesize a task, assign a
    /// different project or use the first column as a substitute.
    pub fn resume_task_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.target_unavailable {
            return false;
        }
        let Some(target) = self.unsent_task_target(cx) else {
            // An inactive section's card may no longer have an anchor. Move
            // only the reviewed draft, after opening its task successfully.
            let Some((source, mut drafts)) = self.other_comment_drafts(cx).into_iter().next() else { return true };
            let Some((id, draft)) = drafts.pop_first() else { return false };
            self.open_task_in_all(id, cx);
            self.select(id, cx);
            let detail = self.detail.read(cx);
            if detail.task_id() != Some(id) || detail.is_read_only() || detail.has_comment_drafts(cx) {
                return false;
            }
            source.update(cx, |editor, cx| editor.replace_comment_drafts(drafts, cx));
            self.detail.update(cx, |editor, cx| editor.replace_comment_drafts(CommentDrafts::from([(id, draft)]), cx));
            return self.detail.update(cx, |editor, cx| editor.focus_comment_draft(window, cx));
        };
        if matches!(target, View::List(id) if self.is_list_archived(id) || !self.lists.iter().any(|l| l.id == id))
            || matches!(target, View::Filter(id) if !self.filters.iter().any(|(f, _)| f.id == id))
        {
            return false;
        }
        self.close_project_menu(window, cx);
        self.select_view(target, window, cx);
        if self.load_error.is_some() || self.is_read_only_view() {
            return false;
        }
        self.close_card(cx);
        let [list, mut card] = self.tab_comments(cx);
        if let Some(&id) = list.keys().next().or_else(|| card.keys().next()) {
            if !matches!(self.store.task(id), Ok(Some(task)) if !task.is_deleted()) {
                return false;
            }
            // A transferred card may have no anchor in this window's layout.
            // Open its task in the detail panel without changing the draft.
            if list.is_empty() && let Some(draft) = card.remove(&id) {
                self.replace_tab_comments([CommentDrafts::from([(id, draft)]), card], cx);
            }
            self.list_activity = None;
            self.select(id, cx);
            return self.detail.update(cx, |detail, cx| {
                detail.task_id() == Some(id) && detail.focus_comment_draft(window, cx)
            });
        }
        let list_draft = !self.quick_add.input.read(cx).text().trim().is_empty() || self.quick_add.draft != AddDraft::default();
        let board_draft = self.projects.pending.columns.contains_key(&self.view)
            || self.projects.drafts.contains_key(&self.view);
        // A layout switch can hide an editor without switching tabs. Restore
        // its normal layout only when the user explicitly asks to resume it.
        if !list_draft && board_draft && !self.kanban.enabled {
            self.set_layout(true, false, cx);
        }
        if board_draft && self.kanban.column_add.as_ref().is_some_and(|(_, _, input)| input.read(cx).text().trim().is_empty()) {
            self.kanban.column_add = None;
        }
        // A tab moved into an existing workspace can inherit a different
        // column input mode. Change it only on an explicit return to a draft.
        if !list_draft && self.kanban.enabled
            && self.kanban.column_add.is_none()
            && self.kanban.quick_adds.values().all(|(_, input)| input.read(cx).text().trim().is_empty())
            && ((self.kanban.quick_add && self.projects.pending.columns.contains_key(&self.view))
                || (!self.kanban.quick_add && self.projects.drafts.contains_key(&self.view)))
        {
            self.toggle_kanban_quick_add(cx);
        }
        if self.kanban.enabled && !self.timeline.enabled {
            self.restore_column_input(cx);
            let columns = self.board_columns(i18n::t(cx), cx);
            for (index, col) in columns.iter().enumerate() {
                let input = self.kanban.column_add.as_ref().filter(|(key, _, _)| *key == col.key)
                    .map(|(_, _, input)| input)
                    .or_else(|| self.kanban.quick_adds.get(&col.key).map(|(_, input)| input));
                if let Some(input) = input.filter(|input| !input.read(cx).text().trim().is_empty()) {
                    let stride = self.kanban_column_width() + if self.kanban.column_color { 12. } else { 0. };
                    self.kanban.scroll.set_offset(gpui::point(px(-stride * index as f32), px(0.)));
                    window.focus(&input.focus_handle(cx), cx);
                    cx.notify();
                    return true;
                }
            }
        }
        if list_draft {
            if self.uses_board_layout() {
                self.set_layout(false, false, cx);
            }
            window.focus(&self.quick_add.input.focus_handle(cx), cx);
            cx.notify();
            return true;
        }
        false
    }

    pub(in crate::todo_view) fn retain_board_inputs(&mut self, active: &HashMap<&str, &DropTarget>, cx: &App) {
        self.kanban.quick_adds.retain(|key, (target, input)| {
            if active.get(key.as_str()).copied() == Some(target) {
                return true;
            }
            let text = input.read(cx).text();
            if !text.is_empty() {
                self.projects.drafts.entry(self.view.clone()).or_default()
                    .insert((key.clone(), target.clone()), text.to_owned());
            }
            false
        });
        self.kanban.quick_add_subs.retain(|key, _| self.kanban.quick_adds.contains_key(key));
    }

    pub(in crate::todo_view) fn stash_column_input(&mut self, cx: &App) {
        if let Some((key, target, input)) = self.kanban.column_add.take()
            && !input.read(cx).text().is_empty()
        {
            self.projects.pending.columns.entry(self.view.clone()).or_default().push(ColumnAdd { key, target, input });
        }
    }

    pub(super) fn restore_column_input(&mut self, cx: &App) {
        if !self.kanban.enabled || self.kanban.quick_add || self.kanban.column_add.is_some() {
            return;
        }
        if !self.projects.pending.columns.contains_key(&self.view) {
            return;
        }
        let columns = self.board_columns(i18n::t(cx), cx);
        // Prefer the most recently active input. Other columns may have
        // disappeared, but their drafts must remain available for recovery.
        if let Some(saved) = self.take_column_input(|draft| {
            columns.iter().any(|c| c.key == draft.key && c.drop.as_ref() == Some(&draft.target))
        }) {
            self.kanban.column_add = Some((saved.key, saved.target, saved.input));
        }
    }

    fn take_column_input(&mut self, matches: impl Fn(&ColumnAdd) -> bool) -> Option<ColumnAdd> {
        let columns = self.projects.pending.columns.get_mut(&self.view)?;
        let index = columns.iter().rposition(matches)?;
        let saved = columns.remove(index);
        if columns.is_empty() {
            self.projects.pending.columns.remove(&self.view);
        }
        Some(saved)
    }

    pub(in crate::todo_view) fn resume_column_input(&mut self, key: &str, target: &DropTarget) -> Option<Entity<TextInput>> {
        self.take_column_input(|c| c.key == key && &c.target == target).map(|draft| draft.input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn project_tabs_exit_finds_closed_layout_and_orphaned_drafts(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let a = store.create_list("Origin").unwrap().id;
        let b = store.create_list("Next").unwrap().id;
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let (view, app) = cx.add_window_view(|win, cx| TodoView::new(store.clone(), win, cx));
        app.simulate_resize(gpui::size(px(1280.), px(720.)));
        app.update(|win, cx| view.update(cx, |v, cx| {
            assert!(!v.begin_draft_exit(cx));
            v.select_view(View::List(a), win, cx);
            v.quick_add.input.update(cx, |input, cx| input.set_text("  ", cx));
            assert!(!v.has_tab_draft(&v.view, cx));
            assert!(!v.begin_draft_exit(cx));
            v.quick_add.input.update(cx, |input, cx| input.set_text("Retain only in memory", cx));
            v.set_layout(true, false, cx);
            v.select_view(View::List(b), win, cx);
            v.close_project_tab(a, win, cx);
            v.projects.positions.clear();
            assert!(!v.projects.tabs.contains(&a));
            assert!(v.begin_draft_exit(cx));
            assert!(v.resume_task_draft(win, cx));
            v.cancel_draft_exit();
            assert_eq!(v.view, View::List(a));
            assert!(!v.kanban.enabled);
            assert!(v.quick_add.input.focus_handle(cx).is_focused(win));
            assert_eq!(v.quick_add.input.read(cx).text(), "Retain only in memory");
            v.select_view(View::List(b), win, cx);
            store.delete_list(a).unwrap();
            v.reload(cx);
            let cursor = store.changes_since(0).unwrap().1;
            assert!(v.begin_draft_exit(cx));
            assert!(!v.resume_task_draft(win, cx));
            assert_eq!(v.view, View::List(b));
            assert!(v.quick_add.input.read(cx).text().is_empty());
            assert_eq!(v.unavailable_task_text(cx), "Retain only in memory");
            v.cancel_draft_exit();
            v.save_tab_session();
            assert!(!store.setting("project_tabs:session:v1").unwrap().unwrap().contains("Retain only"));
            assert!(store.changes_since(cursor).unwrap().0.is_empty());
            assert!(store.tasks().unwrap().is_empty());
        }));
    }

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
