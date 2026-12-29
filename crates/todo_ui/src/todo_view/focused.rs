//! A focused task mounts the same editor that will occupy the detail pane
//! after expansion. Its inputs, subscriptions and pending text stay in place.
use super::*;

impl TodoView {
    pub fn for_focused_window(
        store: Rc<Store>,
        target: FocusedTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new_with_active(store, window, false, false, None, cx);
        this.view = match target {
            FocusedTarget::Task(id) => {
                this.selected = Some(id);
                View::All
            }
            FocusedTarget::Project(id) => View::List(id),
            FocusedTarget::Today => View::Today,
            FocusedTarget::Calendar | FocusedTarget::Focus => return this,
        };
        this.focused = Some(target);
        this.show_lists = false;
        this.sync_viewport(window, cx);
        this.set_active(true, cx);
        if matches!(target, FocusedTarget::Task(_)) && !this.target_unavailable {
            this.detail.update(cx, |detail, cx| detail.resume_editing(window, cx));
        } else {
            this.note_project_visit(cx);
            window.focus(&this.list_focus, cx);
        }
        this
    }

    pub fn expand_to_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused.take().is_none() {
            return;
        }
        self.show_lists = true;
        self.sync_viewport(window, cx);
        self.sync_detail_inset(cx);
        if std::mem::take(&mut self.target_unavailable) {
            self.stash_project_drafts(cx);
            self.reload_inner(false, false, cx);
            window.focus(&self.list_focus, cx);
        }
        cx.notify();
    }

    pub fn window_title(&self, cx: &App) -> SharedString {
        if self.target_unavailable {
            return i18n::t(cx).window_item_unavailable.into();
        }
        if matches!(self.focused, Some(FocusedTarget::Task(_))) {
            return self.detail.read(cx).task_title().unwrap_or_default().to_owned().into();
        }
        self.view_title(i18n::t(cx), cx)
    }

    /// The content already shows the title. Use the caption for context,
    /// while keeping the full item name in the operating system's switcher.
    pub fn focused_caption(&self, cx: &App) -> Option<(IconName, SharedString)> {
        let strings = i18n::t(cx);
        match self.focused? {
            FocusedTarget::Today => Some((IconName::CalendarCheck, crate::calendar::format_date(Self::today(), strings, cx).into())),
            FocusedTarget::Project(_) => Some((IconName::Folder, strings.lists.into())),
            FocusedTarget::Task(_) if self.detail.read(cx).task_kind() == Some(Kind::Note) => {
                Some((IconName::FileText, strings.group_notes.into()))
            }
            FocusedTarget::Task(_) => Some((IconName::FernTasks, strings.section_tasks.into())),
            _ => None,
        }
    }

    pub fn selected_window_target(&self, window: &Window, cx: &App) -> Option<FocusedTarget> {
        if self.target_unavailable || self.is_multi_selecting() || self.view == View::Trash {
            return None;
        }
        if let Some(id) = self.card {
            return Some(FocusedTarget::Task(id));
        }
        // Opening a project may preview its first task automatically. Until
        // the user selects a row or edits it, the project is the selection.
        let route = FocusedTarget::for_view(&self.view);
        if let Some(id) = self.selected
            && (route.is_none() || self.selection_anchor == Some(id) || self.detail.read(cx).has_focused_input(window, cx))
        {
            return Some(FocusedTarget::Task(id));
        }
        route
    }

    pub(super) fn render_focused_detail(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let mut body = v_flex().relative().size_full().min_h_0()
            .debug_selector(|| "focused-task-surface".to_owned())
            .track_focus(&self.list_focus);
        if let Some(error) = &self.load_error {
            body = body.child(desktop_common::task_snapshot::retry_banner(error, Self::reload_external, cx));
        }
        if self.target_unavailable {
            body = body.child(div().debug_selector(|| "focused-unavailable".to_owned())
                .flex_1().flex().items_center().justify_center().p_4()
                .child(Label::new(strings.window_item_unavailable).color(Color::Muted)));
        } else {
            body = body.child(div().flex_1().min_h_0().w_full().child(self.detail.clone()));
        }
        body.when_some(self.undo.as_ref(), |el, (_, label, _)| {
            el.child(self.render_undo_toast(label.clone(), 1., strings, &theme, cx))
        }).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
    }

    #[gpui::test]
    fn focused_retry_opens_the_requested_subtask_instead_of_the_first_row(cx: &mut TestAppContext) {
        init(cx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks.db");
        let store = Rc::new(Store::open(&path).unwrap());
        let parent = store.add_task("Parent").unwrap().id;
        let id = store.add_subtask(parent, "Target").unwrap().id;
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute("UPDATE tasks SET title=CAST(title AS BLOB) WHERE title='Parent'", []).unwrap();
        let editor = cx.add_window(|win, cx| {
            TodoView::for_focused_window(store.clone(), FocusedTarget::Task(id), win, cx)
        });
        editor.update(cx, |v, _, _| assert!(v.load_error.is_some())).unwrap();
        db.execute("UPDATE tasks SET title='Parent' WHERE typeof(title)='blob'", []).unwrap();
        editor.update(cx, |v, _, cx| {
            v.reload_external(cx);
            assert!(v.load_error.is_none());
            assert!(!v.target_unavailable);
            assert_eq!(v.selected, Some(id));
            assert_eq!(v.detail.read(cx).task_id(), Some(id));
            assert_eq!(v.window_title(cx).as_ref(), "Target");
        }).unwrap();
    }

    #[gpui::test]
    fn focused_board_keeps_unsent_text_when_a_peer_moves_its_column(cx: &mut TestAppContext) {
        init(cx);
        for permanent in [false, true] {
            let store = Rc::new(Store::open_in_memory().unwrap());
            let project = store.create_list("Plans").unwrap().id;
            let section = store.add_list_section(Some(project), "Sketches").unwrap().id;
            let key = format!("sec:{section}");
            store.set_setting(&format!("kanban:list:{project}"), "1").unwrap();
            store.set_setting("kanban:quick_add", if permanent { "1" } else { "0" }).unwrap();
            let board = cx.add_window(|win, cx| {
                TodoView::for_focused_window(store.clone(), FocusedTarget::Project(project), win, cx)
            });
            board.update(cx, |v, win, cx| {
                let input = if permanent {
                    v.kanban.quick_adds[&key].1.clone()
                } else {
                    let target = DropTarget::Section { list: Some(project), section: Some(section) };
                    v.start_column_add(key.clone(), target, win, cx);
                    v.kanban.column_add.as_ref().unwrap().2.clone()
                };
                input.update(cx, |field, cx| field.set_text("Work in progress", cx));
                let draft = v.draft_snapshot(cx);
                store.move_list_section(section, None).unwrap();
                v.reload_external(cx);
                assert!(v.begin_draft_exit(cx));
                assert!(!v.resume_task_draft(win, cx));
                assert_eq!(v.unavailable_task_text(cx), "Work in progress");
                assert!(draft == v.draft_snapshot(cx));
                v.cancel_draft_exit();
                store.move_list_section(section, Some(project)).unwrap();
                v.reload_external(cx);
                assert!(v.resume_task_draft(win, cx));
                assert!(draft == v.draft_snapshot(cx));
                assert!(store.tasks().unwrap().is_empty());
            }).unwrap();
        }
    }
}
