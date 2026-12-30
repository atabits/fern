use super::*;
#[cfg(debug_assertions)]
use gpui::{ExternalPaths, FileDropEvent, InputEvent as _, TestAppContext};

#[cfg(debug_assertions)]
#[gpui::test]
fn task_header_drag_space_does_not_wrap_below_the_last_badge(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let task = store.add_task("Draft the proposal").unwrap();
    store.set_due(task.id, Some(today), Some(NaiveTime::from_hms_opt(15, 0, 0).unwrap())).unwrap();
    store.set_deadline(task.id, Some(today + chrono::Duration::days(3))).unwrap();
    store.set_in_progress(task.id, true).unwrap();
    let task = store.task(task.id).unwrap().unwrap();
    cx.update(theme::init);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store, window, cx);
        detail.set_top_inset(true, cx);
        detail.show(Some(task), cx);
        detail
    });

    for locale in [i18n::Locale::En, i18n::Locale::Ru, i18n::Locale::De] {
        cx.update(|_, cx| cx.set_global(CurrentLocale(locale)));
        cx.simulate_resize(gpui::size(px(800.), px(600.)));
        cx.run_until_parked();
        let header = cx.debug_bounds("task-detail-header").unwrap();
        let status = cx.debug_bounds("task-detail-in-progress").unwrap();
        let priority = cx.debug_bounds("task-detail-priority").unwrap();
        // Leave just enough room for the visible controls and their gap, in any font or locale.
        let width = px(800.) - (priority.left() - status.right()) + px(12.);
        cx.simulate_resize(gpui::size(width, px(600.)));
        cx.run_until_parked();
        let compact = cx.debug_bounds("task-detail-header").unwrap();
        let priority = cx.debug_bounds("task-detail-priority").unwrap();
        assert_eq!(compact.size.height, header.size.height, "{locale:?}: no empty second row");
        for id in ["task-detail-completion", "task-detail-due-date", "task-detail-deadline", "task-detail-in-progress"] {
            let badge = cx.debug_bounds(id).unwrap();
            assert!((badge.center().y - priority.center().y).abs() <= px(1.), "{locale:?}: {id} alignment");
            assert!(badge.right() <= priority.left(), "{locale:?}: {id} overlaps priority");
        }
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn narrow_task_header_keeps_actions_on_the_first_line_and_deadline_clickable(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let task = store.add_task("Long date range").unwrap();
    store.set_due(task.id, Some(today), Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap())).unwrap();
    store.set_due_end(task.id, Some((today + chrono::Duration::days(44), None))).unwrap();
    store.set_timezone(task.id, Some("America/New_York"), false).unwrap();
    store.set_deadline(task.id, Some(today + chrono::Duration::days(30))).unwrap();
    store.set_in_progress(task.id, true).unwrap();
    let task = store.task(task.id).unwrap().unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::Ru));
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store, window, cx);
        detail.set_top_inset(true, cx);
        detail.show(Some(task), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(340.), px(720.)));
    cx.run_until_parked();

    let due = cx.debug_bounds("task-detail-due-date").unwrap();
    let deadline = cx.debug_bounds("task-detail-deadline").unwrap();
    let priority = cx.debug_bounds("task-detail-priority").unwrap();
    assert!(deadline.top() >= due.bottom(), "the long date range needs its own row");
    assert!(deadline.right() <= priority.left(), "a long deadline must stay in the middle column");
    let completion = cx.debug_bounds("task-detail-completion").unwrap();
    assert!((completion.center().y - due.center().y).abs() <= px(1.));
    assert!((priority.center().y - due.center().y).abs() <= px(1.));
    cx.simulate_click(deadline.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("deadline-popup-ok").is_some());
}

#[gpui::test]
fn live_markdown_toolbar_edit_survives_focus_change_and_task_switch(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let first = store.add_task("First").unwrap();
    let second = store.add_task("Second").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        desktop_common::ActivePreferences::update(cx, |p| p.live_markdown = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(first.clone()), cx);
        window.focus(&detail.notes.focus_handle(cx), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(402.), px(760.)));
    cx.simulate_input("Fern");
    cx.simulate_keystrokes("secondary-a");
    cx.update(|window, cx| view.update(cx, |detail, cx| {
        detail.toolbar_action(ToolbarAction::Format(Some(fern_core::markdown::Format::Bold)), window, cx);
        assert_eq!(detail.notes.read(cx).text(), "**Fern**");
    }));
    cx.simulate_keystrokes("end");
    cx.simulate_input("\n- [ ] Отправить\n[文档](https://example.test)");
    cx.run_until_parked();
    let expected = "**Fern**\n- [ ] Отправить\n[文档](https://example.test)";
    cx.update(|window, cx| {
        let detail = view.read(cx);
        assert_eq!(detail.notes.read(cx).text(), expected);
        assert!(detail.notes.focus_handle(cx).is_focused(window));
        assert!(!window.painted_underlines().is_empty());
        window.focus(&detail.title.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-notes-preview").is_some());
    cx.update(|_, cx| view.update(cx, |detail, cx| {
        detail.show(Some(second), cx);
        assert!(detail.notes.read(cx).text().is_empty());
        let saved = store.task(first.id).unwrap().unwrap();
        assert_eq!(saved.notes, expected);
        detail.show(Some(saved), cx);
        assert_eq!(detail.notes.read(cx).text(), expected);
    }));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn blank_lines_keep_their_height_when_task_notes_lose_focus(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Task").unwrap();
    store.set_notes(task.id, "First.\n\nSecond.\n\n\nThird.").unwrap();
    let task = store.task(task.id).unwrap().unwrap();
    cx.update(theme::init);
    let (detail, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store, window, cx);
        detail.show(Some(task), cx);
        window.focus(&detail.notes.focus_handle(cx), cx);
        detail
    });
    let editor = cx.debug_bounds("task-notes-editor").expect("notes editor is visible");

    cx.update(|window, cx| window.focus(&detail.read(cx).title.focus_handle(cx), cx));
    cx.run_until_parked();
    let preview = cx.debug_bounds("task-notes-preview").expect("notes preview is visible");

    assert_eq!(preview.size.height, editor.size.height);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn escape_in_task_detail_closes_the_picker_and_preserves_editor_focus(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Task").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store, window, cx);
        detail.show(Some(task), cx);
        window.focus(&detail.title.focus_handle(cx), cx);
        detail
    });

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(view.read(cx).title.focus_handle(cx).is_focused(window)));

    cx.update(|window, cx| view.update(cx, |detail, cx| {
        window.focus(&detail.notes.focus_handle(cx), cx);
        detail.open_tags(Popup::Tags, window, cx);
    }));
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let detail = view.read(cx);
        assert!(!detail.has_popup());
        assert!(detail.notes.focus_handle(cx).is_focused(window));
    });

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(view.read(cx).notes.focus_handle(cx).is_focused(window)));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn dropped_paths_stay_with_the_task_that_received_them(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("fern-drop-{}", uuid::Uuid::now_v7()));
    let file = dir.join("receipt.txt");
    let folder = dir.join("plans");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&file, "paid").unwrap();
    std::fs::write(folder.join("next.txt"), "tomorrow").unwrap();

    let attachments_dir = dir.join("attachments");
    let store = Rc::new(Store::open_in_memory().unwrap());
    let first = store.add_task("First task").unwrap();
    let second = store.add_task("Second task").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(attachments_dir.clone());
        detail.show(Some(first.clone()), cx);
        detail
    });

    let position = cx.debug_bounds("task-detail-body").unwrap().center();
    cx.simulate_event(FileDropEvent::Entered { position, paths: ExternalPaths([file.clone(), folder].into_iter().collect()) });
    cx.update(|window, cx| {
        window.dispatch_event(FileDropEvent::Submit { position }.to_platform_input(), cx);
        assert!(store.attachments(first.id).unwrap().is_empty());
        view.update(cx, |detail, cx| detail.show(Some(second.clone()), cx));
    });
    cx.run_until_parked();

    let attached = store.attachments(first.id).unwrap();
    assert_eq!(attached.iter().map(|attachment| attachment.name.as_str()).collect::<Vec<_>>(), ["receipt.txt", "plans.zip"]);
    assert_eq!(std::fs::read_to_string(attached[0].path(&attachments_dir)).unwrap(), "paid");
    assert!(store.attachments(second.id).unwrap().is_empty());
    assert!(cx.debug_bounds("task-attachment").is_none());
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(first), cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-attachment").is_some());

    store.delete_task(second.id).unwrap();
    let deleted = store.task(second.id).unwrap();
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(deleted, cx)));
    cx.run_until_parked();
    let position = cx.debug_bounds("task-detail-body").unwrap().center();
    cx.simulate_event(FileDropEvent::Entered { position, paths: ExternalPaths([file].into_iter().collect()) });
    cx.simulate_event(FileDropEvent::Submit { position });
    assert!(store.attachments(second.id).unwrap().is_empty());
    assert!(cx.debug_bounds("task-attachment").is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn archived_list_and_trashed_tasks_are_read_only_and_delete_forever_requests_confirmation(
    cx: &mut TestAppContext,
) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("ArchiveList").unwrap();
    let task = store.add_task("Archived task").unwrap();
    store.set_list(task.id, Some(list.id)).unwrap();
    store.set_notes(task.id, "- [ ] check me").unwrap();
    let check_item = store.add_checklist_item(task.id, "item 1", None).unwrap();
    store.add_comment(task.id, "read-only note").unwrap();
    store.set_list_archived(list.id, true).unwrap();

    let task = store.task(task.id).unwrap().unwrap();
    let task_id = task.id;
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });
    let requested_purge = Rc::new(std::cell::RefCell::new(Vec::<Id>::new()));
    let requested_purge_sub = requested_purge.clone();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        // Mirror TodoView: only active (non-archived) lists are passed into TaskDetail::set_lists.
        detail.set_lists(Vec::new());
        detail.show(Some(task), cx);
        detail
    });
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, RequestDeleteForever(id), _| {
            requested_purge_sub.borrow_mut().push(*id);
        })
        .detach();
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        let detail = view.read(cx);
        assert!(detail.is_read_only(), "archived-list task must be read-only");
        assert_eq!(detail.session.archived_list_name.as_deref(), Some("ArchiveList"));
        assert!(detail.title.read(cx).is_read_only());
        assert!(detail.notes.read(cx).is_read_only());
        assert!(detail.location_input.read(cx).is_read_only());
        assert!(
            detail.checklist.iter().all(|row| row.input.read(cx).is_read_only()),
            "checklist inputs must be read-only in archived list"
        );

        view.update(cx, |detail, cx| {
            detail.toggle_completed(cx);
            detail.open_popup(Popup::More, cx);
            detail.open_popup_from_ui(Popup::Due, window, cx);
            detail.start_checklist(cx);
            detail.toggle_markdown_check(0, cx);
            detail.toggle_checklist_item(check_item.id, true, cx);
            assert!(!detail.has_popup(), "read-only task must not open edit popups");
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-detail-more").is_none(), "read-only detail hides more menu");
    assert!(
        cx.debug_bounds("task-detail-checklist-toggle").is_none(),
        "read-only detail hides checklist mode toggle"
    );
    let stored = store.task(task_id).unwrap().unwrap();
    assert!(!stored.is_completed(), "read-only toggle_completed must be a no-op");
    assert_eq!(stored.notes, "- [ ] check me", "read-only markdown check toggle must be a no-op");
    assert!(!store.checklist(task_id).unwrap()[0].completed);

    // Unarchiving the list restores editability on refresh.
    store.set_list_archived(list.id, false).unwrap();
    let unarchived_lists = store.lists().unwrap();
    let refreshed = store.task(task_id).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.set_lists(unarchived_lists);
            detail.refresh(refreshed, cx);
            assert!(!detail.is_read_only());
            assert!(!detail.title.read(cx).is_read_only());
            assert!(!detail.notes.read(cx).is_read_only());
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-detail-more").is_some());

    // Moving to Trash makes the task read-only again, and delete_forever requests confirmation
    // instead of purging immediately.
    store.delete_task(task_id).unwrap();
    let deleted = store.task(task_id).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.refresh(deleted, cx);
            assert!(detail.is_read_only(), "trashed task must be read-only");
            assert!(detail.title.read(cx).is_read_only());
            detail.toggle_completed(cx);
            detail.delete_forever(cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(*requested_purge.borrow(), vec![task_id]);
    assert!(
        store.task(task_id).unwrap().is_some(),
        "delete_forever must wait for host confirmation before purging"
    );
}

#[cfg(debug_assertions)]
#[gpui::test]
fn cross_polarity_sticky_inputs_and_tokens_use_sticky_ink(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Cross-polarity note").unwrap();
    let item = store.add_checklist_item(task.id, "Open item", None).unwrap();
    store.add_subtask(task.id, "Child subtask").unwrap();
    store.add_comment(task.id, "A comment").unwrap();
    let task = store.task(task.id).unwrap().unwrap();

    // Dark app theme + light pastel yellow sticky (color 0 -> fg 0x24262b).
    cx.update(|cx| {
        theme::init(cx);
        theme::set(theme::Theme::dark(), cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(task.clone()), cx);
        detail.set_sticky_style(crate::sticky_settings::StickySettings { color: 0, ..Default::default() }, cx);
        detail
    });
    cx.run_until_parked();

    let light_fg: Hsla = gpui::rgb(0x24262b).into();
    let light_bg: Hsla = gpui::rgb(crate::sticky_settings::PALETTE[0].0).into();
    cx.update(|window, cx| {
        let detail = view.read(cx);
        let tokens = detail.sticky_tokens().expect("sticky tokens set");
        assert_eq!(tokens.bg, light_bg);
        assert_eq!(tokens.ink, light_fg);
        assert_eq!(tokens.muted, light_fg.opacity(0.65));
        assert_eq!(tokens.border, light_fg.opacity(0.20));
        assert_eq!(tokens.checkbox_border, light_fg.opacity(0.58));
        assert_eq!(tokens.surface, light_fg.opacity(0.08));

        for focus_input in [
            detail.title.clone(),
            detail.notes.clone(),
            detail.new_item.clone(),
            detail.subtask_input.clone(),
            detail.checklist[0].input.clone(),
        ] {
            window.focus(&focus_input.focus_handle(cx), cx);
            window.refresh();
            window.draw(cx).clear(cx);
            assert!(
                window.painted_quads().iter().any(|quad| quad.background == gpui::Background::from(light_fg)),
                "sticky caret must paint in light_fg instead of dark-theme accent"
            );
        }
    });

    // Adding a new checklist item inherits the active sticky ink override, and toggling
    // completion switches its text override to muted sticky ink.
    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.add_checklist_item("Second item", Some(item.id), cx);
            detail.sync_checklist(cx);
            detail.toggle_checklist_item(item.id, true, cx);
        });
    });
    cx.run_until_parked();

    // Light app theme + dark charcoal sticky (color 11 -> fg 0xf5f5f5).
    let dark_fg: Hsla = gpui::rgb(0xf5f5f5).into();
    cx.update(|window, cx| {
        theme::set(theme::Theme::light(), cx);
        view.update(cx, |detail, cx| {
            detail.set_sticky_style(crate::sticky_settings::StickySettings { color: 11, ..Default::default() }, cx);
            detail.comment_open = true;
            window.focus(&detail.comment_input.focus_handle(cx), cx);
        });
        window.refresh();
        window.draw(cx).clear(cx);
        assert!(
            window.painted_quads().iter().any(|quad| quad.background == gpui::Background::from(dark_fg)),
            "comment input caret on dark sticky must paint in dark_fg"
        );
        let title = view.read(cx).title.clone();
        window.focus(&title.focus_handle(cx), cx);
        window.refresh();
        window.draw(cx).clear(cx);
        assert!(
            window.painted_quads().iter().any(|quad| quad.background == gpui::Background::from(dark_fg)),
            "title caret on dark sticky must paint in dark_fg"
        );
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn persisted_attachment_delete_requires_confirmation_and_supports_escape_cancel(
    cx: &mut TestAppContext,
) {
    let dir = std::env::temp_dir().join(format!("fern-att-confirm-{}", uuid::Uuid::now_v7()));
    let source = dir.join("spec.txt");
    let attachments_dir = dir.join("attachments");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&source, "keep me").unwrap();

    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Task with attachment").unwrap();
    let task_id = task.id;
    let prepared = PreparedAttachment::copy(task_id, &source, &attachments_dir).unwrap();
    let att = store.save_attachment(prepared, &attachments_dir).unwrap();
    let att_path = att.path(&attachments_dir);
    assert!(att_path.exists());

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let updated = Rc::new(std::cell::Cell::new(0usize));
    let updated_sub = updated.clone();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(attachments_dir.clone());
        detail.show(Some(task), cx);
        detail
    });
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &TaskUpdated, _| {
            updated_sub.set(updated_sub.get() + 1);
        })
        .detach();
    });
    cx.run_until_parked();

    let delete_bounds = cx
        .debug_bounds("task-attachment-delete")
        .expect("delete button visible");
    cx.simulate_click(delete_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert!(matches!(
            &view.read(cx).pending_delete,
            Some(PendingDelete::Attachment(pending)) if pending.id == att.id
        ));
    });
    assert!(cx.debug_bounds("task-attachment-delete-modal").is_some());
    assert_eq!(store.attachments(task_id).unwrap().len(), 1);
    assert!(att_path.exists());
    assert_eq!(updated.get(), 0);

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).pending_delete.is_none()));
    assert!(cx.debug_bounds("task-attachment-delete-modal").is_none());
    assert_eq!(store.attachments(task_id).unwrap().len(), 1);
    assert!(att_path.exists());
    assert_eq!(updated.get(), 0);

    let delete_bounds = cx
        .debug_bounds("task-attachment-delete")
        .expect("delete button still visible");
    cx.simulate_click(delete_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let modal_bounds = cx
        .debug_bounds("task-attachment-delete-modal")
        .expect("delete confirmation modal bounds");
    let confirm_btn = gpui::point(
        modal_bounds.center().x + px(120.),
        modal_bounds.center().y + px(38.),
    );
    cx.simulate_click(confirm_btn, gpui::Modifiers::default());
    cx.run_until_parked();

    cx.update(|_, cx| assert!(view.read(cx).pending_delete.is_none()));
    assert!(cx.debug_bounds("task-attachment-delete-modal").is_none());
    assert!(store.attachments(task_id).unwrap().is_empty());
    assert!(!att_path.exists());
    assert_eq!(updated.get(), 1);

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn persisted_comment_delete_requires_confirmation_and_supports_escape_cancel(
    cx: &mut TestAppContext,
) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Task with comment").unwrap();
    let other = store.add_task("Other task").unwrap();
    let task_id = task.id;
    let comment = store
        .add_comment(task_id, &"Комментарий ".repeat(10))
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let updated = Rc::new(std::cell::Cell::new(0usize));
    let updated_sub = updated.clone();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(task.clone()), cx);
        window.focus(&detail.title.focus_handle(cx), cx);
        detail
    });
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &TaskUpdated, _| {
            updated_sub.set(updated_sub.get() + 1);
        })
        .detach();
    });
    cx.run_until_parked();

    let click_comment_delete = |cx: &mut gpui::VisualTestContext| {
        let row_bounds = cx
            .debug_bounds("task-comment-row")
            .expect("comment row visible");
        cx.simulate_mouse_move(row_bounds.center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        let delete_bounds = cx
            .debug_bounds("task-comment-delete")
            .expect("comment delete button visible");
        cx.simulate_click(delete_bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    };

    click_comment_delete(cx);
    cx.update(|_, cx| {
        assert!(matches!(
            &view.read(cx).pending_delete,
            Some(PendingDelete::Comment { id, preview })
                if *id == comment.id && preview.ends_with('…') && preview.chars().count() <= 81
        ));
    });
    assert!(cx.debug_bounds("task-comment-delete-modal").is_some());
    assert_eq!(store.comments(task_id).unwrap().len(), 1);
    assert_eq!(updated.get(), 0);

    // Escape cancels pending deletion and restores prior focus.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let detail = view.read(cx);
        assert!(detail.pending_delete.is_none());
        assert!(detail.title.focus_handle(cx).is_focused(window));
    });
    assert!(cx.debug_bounds("task-comment-delete-modal").is_none());
    assert_eq!(store.comments(task_id).unwrap().len(), 1);

    // Switching tasks clears any stale pending deletion.
    click_comment_delete(cx);
    assert!(cx.debug_bounds("task-comment-delete-modal").is_some());
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(other), cx)));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).pending_delete.is_none()));

    // Reopen task, trigger delete, and confirm via ConfirmDialog.
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(task), cx)));
    cx.run_until_parked();
    click_comment_delete(cx);
    let modal_bounds = cx
        .debug_bounds("task-comment-delete-modal")
        .expect("comment delete confirmation modal bounds");
    let confirm_btn = gpui::point(
        modal_bounds.center().x + px(120.),
        modal_bounds.center().y + px(38.),
    );
    cx.simulate_click(confirm_btn, gpui::Modifiers::default());
    cx.run_until_parked();

    cx.update(|_, cx| assert!(view.read(cx).pending_delete.is_none()));
    assert!(cx.debug_bounds("task-comment-delete-modal").is_none());
    assert!(store.comments(task_id).unwrap().is_empty());
    assert_eq!(updated.get(), 1);
}

#[test]
fn sizes() {
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(12 * 1024 + 5), "12 KB");
    assert_eq!(format_size(3_565_158), "3.4 MB");
}

#[test]
fn list_menu_search() {
    assert!(list_matches("Work", ""));
    assert!(list_matches("Work", " wo"));
    assert!(list_matches("Входящие", "вх"));
    assert!(!list_matches("Work", "home"));
}

#[gpui::test]
fn text_edits_debounce_coalesce_and_flush_on_task_switch(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let first = store.add_task("Original").unwrap();
    let second = store.add_task("Second").unwrap();
    let edited_count = Rc::new(std::cell::Cell::new(0usize));
    let flushed_ids = Rc::new(std::cell::RefCell::new(Vec::new()));

    let (view, cx) = cx.add_window_view(|window, cx| TaskDetail::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(800.), px(600.)));
    cx.update(|_, cx| {
        let edited_count = edited_count.clone();
        let flushed_ids = flushed_ids.clone();
        cx.subscribe(&view, move |_, _: &TaskTextEdited, _| {
            edited_count.set(edited_count.get() + 1);
        })
        .detach();
        cx.subscribe(&view, move |_, event: &TaskTextFlushed, _| {
            flushed_ids.borrow_mut().push(event.0);
        })
        .detach();
        view.update(cx, |detail, cx| detail.show(Some(first.clone()), cx));
    });
    cx.run_until_parked();

    let title_bounds = cx.debug_bounds("task-detail-title").expect("detail title bounds");
    cx.simulate_click(title_bounds.center(), gpui::Modifiers::default());
    cx.simulate_input("!");
    cx.simulate_input("?");
    cx.run_until_parked();

    assert_eq!(edited_count.get(), 2, "keystrokes emit immediate in-memory updates");
    assert!(flushed_ids.borrow().is_empty(), "SQLite write is debounced within 250ms");
    assert!(cx.debug_bounds("task-saved").is_none());
    assert_eq!(store.task(first.id).unwrap().unwrap().title, "Original");

    // Switching tasks flushes the coalesced edit synchronously without waiting 250ms.
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(second.clone()), cx)));
    cx.run_until_parked();
    assert_eq!(store.task(first.id).unwrap().unwrap().title, "Original!?");
    assert_eq!(flushed_ids.borrow().as_slice(), &[first.id]);
    assert!(cx.debug_bounds("task-saved").is_none(), "feedback cannot transfer to another task");

    // Waiting past the 250ms window flushes notes edits normally.
    cx.update(|window, cx| window.focus(&view.read(cx).notes.focus_handle(cx), cx));
    cx.simulate_input("hello");
    cx.executor().advance_clock(std::time::Duration::from_millis(260));
    cx.run_until_parked();
    assert_eq!(store.task(second.id).unwrap().unwrap().notes, "hello");
    assert_eq!(flushed_ids.borrow().as_slice(), &[first.id, second.id]);
    assert!(cx.debug_bounds("task-saved").is_some());
    cx.executor().advance_clock(std::time::Duration::from_millis(1500));
    cx.run_until_parked();
    cx.executor().advance_clock(ui::motion::FAST);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-saved").is_none());
}

#[gpui::test]
fn project_and_tag_pickers_display_collapsible_hierarchy_and_search_paths(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let work = store.create_list("Work").unwrap();
    let backend = store
        .add_list(&fern_core::ListDraft {
            name: "Backend".into(),
            parent_id: Some(work.id),
            ..Default::default()
        })
        .unwrap();
    store.add_tag("1", Some("#e15b64"), None).unwrap();
    store.add_tag("11", Some("#4a90e2"), Some("1")).unwrap();
    let task = store.add_task("Hierarchy task").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.set_lists(store.lists().unwrap());
        detail.show(Some(task.clone()), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(460.), px(760.)));
    cx.run_until_parked();

    // 1. Project picker shows Work -> Backend, folds Backend via chevron, and search still finds it.
    cx.update(|window, cx| {
        view.update(cx, |detail, cx| detail.open_popup_from_ui(Popup::List, window, cx));
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let backend_sel: &'static str = format!("move-to-{}", backend.id).leak();
    let fold_proj_sel: &'static str = format!("project-picker-fold-{}", work.id).leak();
    assert!(cx.debug_bounds(backend_sel).is_some(), "subproject visible before fold");
    let fold_btn = cx.debug_bounds(fold_proj_sel).expect("parent project fold chevron").center();
    cx.simulate_click(fold_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds(backend_sel).is_none(), "subproject hidden when parent folded");

    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            if let Some(search) = detail.list_search.as_ref() {
                search.update(cx, |input, cx| input.set_text("Work / Back", cx));
            }
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(backend_sel).is_some(), "filtering by Parent / Child finds folded subproject");

    // 2. Tag picker shows 1 -> 11, folds 11 via chevron, search finds 11, and OK saves tag.
    cx.update(|window, cx| {
        view.update(cx, |detail, cx| detail.open_tags(Popup::Tags, window, cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tag-option-1").is_some());
    assert!(cx.debug_bounds("tag-option-11").is_some());
    let fold_tag = cx.debug_bounds("tag-picker-fold-1").expect("parent tag fold chevron").center();
    cx.simulate_click(fold_tag, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("tag-option-11").is_none(), "child tag hidden when parent tag folded");

    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.tag_input.update(cx, |input, cx| input.set_text("1 / 11", cx));
        });
    });
    cx.run_until_parked();
    let child_tag_row = cx.debug_bounds("tag-option-11").expect("search finds folded child tag").center();
    cx.simulate_click(child_tag_row, gpui::Modifiers::default());
    cx.run_until_parked();
    let ok_btn = cx.debug_bounds("task-tags-ok").expect("tag picker OK button").center();
    cx.simulate_click(ok_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(task.id).unwrap().unwrap().tags, vec!["11".to_owned()]);
}

#[gpui::test]
fn multi_day_due_badge_not_overdue_when_today_is_within_range(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
    let active = store
        .create_task(
            fern_core::TaskDraft {
                title: "In range".into(),
                due_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
                end_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let ended = store
        .create_task(
            fern_core::TaskDraft {
                title: "Past range".into(),
                due_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
                end_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()),
                ..Default::default()
            },
            true,
        )
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TaskDetail::new(store.clone(), window, cx));
    cx.update(|_, cx| {
        let detail = view.read(cx);
        let active_badge = detail.due_badge(&active, active.kind, false, today, Color::Muted, cx);
        assert_eq!(active_badge.text.as_ref(), "Dec 1 - Dec 4");
        assert_eq!(active_badge.color, Color::Accent);

        let ended_badge = detail.due_badge(&ended, ended.kind, false, today, Color::Muted, cx);
        assert_eq!(ended_badge.text.as_ref(), "Dec 1 - Dec 2, 1d overdue");
        assert_eq!(ended_badge.color, Color::Error);
    });
}

#[cfg(debug_assertions)]
fn write_test_png(path: &std::path::Path, width: u32, height: u32) {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn adler32(bytes: &[u8]) -> u32 {
        const MOD: u32 = 65521;
        let (mut s1, mut s2) = (1u32, 0u32);
        for &byte in bytes {
            s1 = (s1 + u32::from(byte)) % MOD;
            s2 = (s2 + s1) % MOD;
        }
        (s2 << 16) | s1
    }

    fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    // 8-bit grayscale scanlines (1 filter byte + `width` pixel bytes per row).
    let row_len = 1 + width as usize;
    let mut raw = vec![0u8; row_len * height as usize];
    for y in 0..height as usize {
        raw[y * row_len] = 0; // filter type None
        for x in 0..width as usize {
            raw[y * row_len + 1 + x] = 180;
        }
    }

    // Valid zlib stream using uncompressed stored blocks (<= 65535 bytes each).
    let mut zlib = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        zlib.push(u8::from(is_last));
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]); // 8-bit grayscale, deflate, standard filter, no interlace

    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn image_attachment_previews_preserve_aspect_ratio_and_skip_invalid_files(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("fern-img-preview-{}", uuid::Uuid::now_v7()));
    let attachments_dir = dir.join("attachments");
    std::fs::create_dir_all(&dir).unwrap();

    let wide_src = dir.join("wide.png");
    let tall_src = dir.join("tall.png");
    let small_src = dir.join("small.png");
    let svg_src = dir.join("vector.svg");
    let broken_src = dir.join("broken.png");
    let txt_src = dir.join("notes.txt");
    let extless_src = dir.join("png");

    write_test_png(&wide_src, 1200, 300);
    write_test_png(&tall_src, 300, 1200);
    write_test_png(&small_src, 48, 48);
    std::fs::write(
        &svg_src,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120" viewBox="0 0 240 120"><rect width="240" height="120" fill="#4f46e5"/></svg>"##,
    )
    .unwrap();
    std::fs::write(&broken_src, b"not a valid png").unwrap();
    std::fs::write(&txt_src, "plain text").unwrap();
    std::fs::write(&extless_src, "no extension").unwrap();

    let store = Rc::new(Store::open_in_memory().unwrap());
    let attach_task = |title: &str, src: &std::path::Path| -> Task {
        let task = store.add_task(title).unwrap();
        let prepared = PreparedAttachment::copy(task.id, src, &attachments_dir).unwrap();
        store.save_attachment(prepared, &attachments_dir).unwrap();
        store.task(task.id).unwrap().unwrap()
    };

    let wide_task = attach_task("Wide", &wide_src);
    let tall_task = attach_task("Tall", &tall_src);
    let small_task = attach_task("Small", &small_src);
    let svg_task = attach_task("Svg", &svg_src);
    let broken_task = attach_task("Broken", &broken_src);
    let txt_task = attach_task("Txt", &txt_src);
    let extless_task = attach_task("Extless", &extless_src);

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(attachments_dir.clone());
        detail
    });
    cx.simulate_resize(gpui::size(px(420.), px(900.)));

    let show_and_settle = |cx: &mut gpui::VisualTestContext, task: Task| {
        cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(task), cx)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    };

    // 1. Wide 1200x300 (4:1): fills panel width with exact 4:1 height (no 220px letterboxing).
    show_and_settle(cx, wide_task);
    let wide_wrap = cx.debug_bounds("task-attachment-preview").expect("wide preview wrapper");
    let wide_img = cx.debug_bounds("task-attachment-preview-img").expect("wide preview image");
    assert!(wide_img.size.width > px(300.), "wide image should fill panel width, got {:?}", wide_img.size);
    assert!(wide_img.size.height < px(120.), "wide image must not letterbox to 220px, got {:?}", wide_img.size);
    let wide_ratio = wide_img.size.width / wide_img.size.height;
    assert!((wide_ratio - 4.0).abs() < 0.08, "expected ~4:1 aspect ratio, got {wide_ratio}");
    assert!(
        wide_wrap.size.height < wide_img.size.height + px(20.),
        "wrapper must tightly hug wide image: wrap={:?} img={:?}",
        wide_wrap.size,
        wide_img.size
    );

    // 2. Tall 300x1200 (1:4): capped at 220px height and scaled down to 55px width.
    show_and_settle(cx, tall_task);
    let tall_img = cx.debug_bounds("task-attachment-preview-img").expect("tall preview image");
    assert!((tall_img.size.height - px(220.)).abs() < px(1.5), "expected 220px height, got {:?}", tall_img.size);
    assert!((tall_img.size.width - px(55.)).abs() < px(1.5), "expected 55px width, got {:?}", tall_img.size);

    // Sticky note mode uses compact 140px max height.
    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.set_sticky_style(crate::sticky_settings::StickySettings::default(), cx);
        });
    });
    cx.run_until_parked();
    let sticky_tall_img = cx.debug_bounds("task-attachment-preview-img").expect("sticky tall preview image");
    assert!(
        (sticky_tall_img.size.height - px(140.)).abs() < px(1.5),
        "sticky note preview should cap at 140px, got {:?}",
        sticky_tall_img.size
    );
    assert!((sticky_tall_img.size.width - px(35.)).abs() < px(1.5), "expected 35px width, got {:?}", sticky_tall_img.size);
    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.sticky_style = None;
            detail.sticky_surface = None;
            cx.notify();
        });
    });

    // 3. Small 48x48 icon: never upscaled or vertically stretched.
    show_and_settle(cx, small_task);
    let small_img = cx.debug_bounds("task-attachment-preview-img").expect("small preview image");
    assert!((small_img.size.width - px(48.)).abs() < px(1.5), "expected 48px width, got {:?}", small_img.size);
    assert!((small_img.size.height - px(48.)).abs() < px(1.5), "expected 48px height, got {:?}", small_img.size);

    // 4. SVG 240x120: normalized by GPUI's 2x SVG rasterization scale factor, and scales down
    //    proportionally when the panel shrinks narrower than 240px.
    show_and_settle(cx, svg_task);
    let svg_img = cx.debug_bounds("task-attachment-preview-img").expect("svg preview image");
    assert!((svg_img.size.width - px(240.)).abs() < px(2.), "expected 240px SVG width, got {:?}", svg_img.size);
    assert!((svg_img.size.height - px(120.)).abs() < px(2.), "expected 120px SVG height, got {:?}", svg_img.size);

    cx.simulate_resize(gpui::size(px(200.), px(900.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let narrow_svg = cx.debug_bounds("task-attachment-preview-img").expect("narrow svg preview image");
    assert!(narrow_svg.size.width < px(200.), "narrow SVG should shrink with panel: {:?}", narrow_svg.size);
    let narrow_ratio = narrow_svg.size.width / narrow_svg.size.height;
    assert!((narrow_ratio - 2.0).abs() < 0.08, "narrow SVG must keep 2:1 ratio, got {narrow_ratio}");
    cx.simulate_resize(gpui::size(px(420.), px(900.)));

    // 5. Broken PNG, plain text, and extensionless "png" render no preview wrapper at all.
    for (label, task) in [("broken", broken_task), ("txt", txt_task), ("extless", extless_task)] {
        show_and_settle(cx, task);
        assert!(cx.debug_bounds("task-attachment").is_some(), "{label} row should still render");
        assert!(
            cx.debug_bounds("task-attachment-preview").is_none(),
            "{label} must not render an empty preview strip"
        );
    }

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn attachment_preview_click_preserves_notes_focus_and_recovers_after_sync(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("fern-att-click-{}", uuid::Uuid::now_v7()));
    let attachments_dir = dir.join("attachments");
    std::fs::create_dir_all(&dir).unwrap();

    let src = dir.join("sync_photo.png");
    write_test_png(&src, 400, 200);

    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Task with notes and image").unwrap();
    store
        .set_notes(task.id, "Formatted **notes** above the attachment.")
        .unwrap();
    let prepared = PreparedAttachment::copy(task.id, &src, &attachments_dir).unwrap();
    let att = store.save_attachment(prepared, &attachments_dir).unwrap();
    let att_path = att.path(&attachments_dir);
    // Simulate a synced attachment row whose binary blob has not landed on disk yet.
    std::fs::remove_file(&att_path).unwrap();
    let task = store.task(task.id).unwrap().unwrap();

    let opened = Rc::new(std::cell::RefCell::new(Vec::<PathBuf>::new()));
    let opened_global = opened.clone();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        cx.set_global(image_preview::TestOpenedPaths(opened_global));
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(attachments_dir.clone());
        detail.show(Some(task.clone()), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(420.), px(900.)));
    cx.run_until_parked();

    // Missing file produces no empty preview box.
    assert!(cx.debug_bounds("task-attachment-preview").is_none());

    // Once sync downloads the blob and refreshes TaskDetail, the failed cache entry is evicted
    // and the preview appears automatically.
    write_test_png(&att_path, 400, 200);
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.refresh(Some(task), cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    let preview_bounds = cx
        .debug_bounds("task-attachment-preview-img")
        .expect("preview should render after file arrives and detail refreshes");
    assert!(cx.debug_bounds("task-notes-preview").is_some());

    // Clicking the preview opens the file without focusing the notes editor.
    cx.simulate_click(preview_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    assert_eq!(opened.borrow().as_slice(), &[att_path]);
    cx.update(|window, cx| {
        assert!(
            !view.read(cx).notes.focus_handle(cx).is_focused(window),
            "clicking an attachment preview must not throw focus into the notes editor"
        );
    });
    assert!(cx.debug_bounds("task-notes-preview").is_some());

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn markdown_images_fit_aspect_ratio_open_safely_and_fallback_clicks_edit_notes(
    cx: &mut TestAppContext,
) {
    let dir = std::env::temp_dir().join(format!("fern-md-img-{}", uuid::Uuid::now_v7()));
    let attachments_dir = dir.join("attachments");
    std::fs::create_dir_all(&attachments_dir).unwrap();

    let wide_path = attachments_dir.join("wide.png");
    write_test_png(&wide_path, 1200, 300);
    std::fs::write(attachments_dir.join("notes.txt"), "not an image").unwrap();
    // Valid 1x1 GIF bytes stored under a `.html` filename (polyglot test).
    let polyglot_path = attachments_dir.join("polyglot.html");
    std::fs::write(
        &polyglot_path,
        b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;",
    )
    .unwrap();

    let store = Rc::new(Store::open_in_memory().unwrap());
    let valid_task = store.add_task("Valid MD image").unwrap();
    store.set_notes(valid_task.id, "![wide](wide.png)").unwrap();
    let valid_task = store.task(valid_task.id).unwrap().unwrap();

    let broken_task = store.add_task("Broken MD image").unwrap();
    store.set_notes(broken_task.id, "![missing](missing.png)").unwrap();
    let broken_task = store.task(broken_task.id).unwrap().unwrap();

    let polyglot_task = store.add_task("Polyglot MD image").unwrap();
    store.set_notes(polyglot_task.id, "![poly](polyglot.html)").unwrap();
    let polyglot_task = store.task(polyglot_task.id).unwrap().unwrap();

    let opened = Rc::new(std::cell::RefCell::new(Vec::<PathBuf>::new()));
    let opened_global = opened.clone();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        cx.set_global(image_preview::TestOpenedPaths(opened_global));
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(attachments_dir.clone());
        detail.show(Some(valid_task), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(420.), px(900.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    // 1. Valid wide Markdown image fits 4:1 without 360px letterboxing and opens on click without editing notes.
    let md_img = cx.debug_bounds("task-markdown-image").expect("markdown image bounds");
    assert!(md_img.size.width > px(300.), "markdown image should fill width: {:?}", md_img.size);
    assert!(md_img.size.height < px(120.), "markdown image must not letterbox to 360px: {:?}", md_img.size);
    cx.simulate_click(md_img.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(opened.borrow().as_slice(), &[wide_path]);
    cx.update(|window, cx| {
        assert!(!view.read(cx).notes.focus_handle(cx).is_focused(window));
    });

    // 2. Polyglot `.html` file must never trigger open_with_system even if GIF bytes decoded.
    opened.borrow_mut().clear();
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(polyglot_task), cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    if let Some(poly_bounds) = cx.debug_bounds("task-markdown-image") {
        cx.simulate_click(poly_bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    assert!(opened.borrow().is_empty(), "polyglot .html must never call open_with_system");

    // 3. Broken/missing Markdown image shows fallback text, and clicking it switches notes into edit mode.
    cx.update(|window, cx| {
        window.focus(&view.read(cx).title.focus_handle(cx), cx);
        view.update(cx, |detail, cx| detail.show(Some(broken_task), cx));
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("task-markdown-image").is_none());
    let fallback_bounds = cx
        .debug_bounds("task-markdown-image-fallback")
        .expect("fallback alt text bounds");
    cx.simulate_click(fallback_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(opened.borrow().is_empty(), "missing image must not call open_with_system");
    cx.update(|window, cx| {
        assert!(
            view.read(cx).notes.focus_handle(cx).is_focused(window),
            "clicking fallback alt text should enter notes edit mode"
        );
    });

    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn completed_task_shows_completion_bar_and_edits_completion_time_with_undo(cx: &mut TestAppContext) {
    use chrono::{Duration, Local, NaiveTime, TimeZone as _, Timelike as _};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Finished task").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });

    let updated_count = Rc::new(std::cell::Cell::new(0usize));
    let undo_actions = Rc::new(std::cell::RefCell::new(Vec::<crate::undo::UndoAction>::new()));
    let updated_sub = updated_count.clone();
    let undo_sub = undo_actions.clone();

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(task.clone()), cx);
        detail
    });
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &TaskUpdated, _| {
            updated_sub.set(updated_sub.get() + 1);
        })
        .detach();
        cx.subscribe(&view, move |_, event: &Undoable, _| {
            undo_sub.borrow_mut().push(event.0.clone());
        })
        .detach();
    });
    cx.simulate_resize(gpui::size(px(460.), px(900.)));
    cx.run_until_parked();

    // Open tasks do not show the completion bar.
    assert!(cx.debug_bounds("task-detail-completed-bar").is_none());

    // Complete the task and refresh the detail view.
    store.set_completed(task.id, true).unwrap();
    let completed_task = store.task(task.id).unwrap().unwrap();
    let original_completed_at = completed_task.completed_at.expect("completed_at set");
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.refresh(Some(completed_task), cx)));
    cx.run_until_parked();

    let badge = cx
        .debug_bounds("task-detail-completed-at")
        .expect("completed task shows completion bar");
    cx.simulate_click(badge.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("task-detail-completed-at-popover").is_some(),
        "clicking completion badge opens completion time popover"
    );

    // Pick Yesterday, expand time picker, type 14:45, and click OK.
    let yesterday_btn = cx
        .debug_bounds("completed-at-quick-yesterday")
        .expect("yesterday quick pill visible");
    cx.simulate_click(yesterday_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    let time_row = cx
        .debug_bounds("completed-at-time-row")
        .expect("time row visible");
    cx.simulate_click(time_row.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    cx.update(|_, cx| {
        view.update(cx, |detail, cx| {
            detail.time_input.update(cx, |input, cx| input.set_text("14:45", cx));
        });
    });
    cx.run_until_parked();

    let ok_btn = cx
        .debug_bounds("completed-at-popup-ok")
        .expect("OK button visible");
    cx.simulate_click(ok_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    assert!(cx.debug_bounds("task-detail-completed-at-popover").is_none());
    assert_eq!(updated_count.get(), 1);

    let saved = store.task(task.id).unwrap().unwrap();
    let new_ms = saved.completed_at.expect("completed_at persisted");
    let dt = Local.timestamp_millis_opt(new_ms).single().expect("valid local timestamp");
    let expected_day = Local::now().date_naive() - Duration::days(1);
    assert_eq!(dt.date_naive(), expected_day);
    assert_eq!(
        NaiveTime::from_hms_opt(dt.hour(), dt.minute(), 0),
        NaiveTime::from_hms_opt(14, 45, 0)
    );

    // Undo restores the previous completion timestamp.
    let undo_list = undo_actions.borrow();
    assert_eq!(
        undo_list.as_slice(),
        &[crate::undo::UndoAction::RestoreCompletedAt {
            id: task.id,
            before: original_completed_at,
            after: new_ms,
        }]
    );
    undo_list[0].apply(&store).unwrap();
    assert_eq!(store.task(task.id).unwrap().unwrap().completed_at, Some(original_completed_at));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn read_only_and_reopened_tasks_guard_completion_time_popup(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let archived_list = store.create_list("Archived").unwrap();
    store.set_list_archived(archived_list.id, true).unwrap();
    let archived_task = store.add_task("Archived done").unwrap();
    store.set_list(archived_task.id, Some(archived_list.id)).unwrap();
    store.set_completed(archived_task.id, true).unwrap();
    let archived_task = store.task(archived_task.id).unwrap().unwrap();

    let live_task = store.add_task("Live done").unwrap();
    store.set_completed(live_task.id, true).unwrap();
    let live_task = store.task(live_task.id).unwrap().unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(archived_task), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(460.), px(900.)));
    cx.run_until_parked();

    // Archived completed task displays the completion bar read-only and does not open the editor.
    let badge = cx
        .debug_bounds("task-detail-completed-at")
        .expect("read-only completed task still shows when it was completed");
    cx.simulate_click(badge.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-detail-completed-at-popover").is_none());

    // Opening the popover on a live completed task and then reopening it dismisses the popover and bar.
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.show(Some(live_task), cx)));
    cx.run_until_parked();
    let badge = cx.debug_bounds("task-detail-completed-at").unwrap();
    cx.simulate_click(badge.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-detail-completed-at-popover").is_some());

    cx.update(|_, cx| view.update(cx, |detail, cx| detail.toggle_completed(cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-detail-completed-at-popover").is_none());
    assert!(cx.debug_bounds("task-detail-completed-bar").is_none());
}

#[gpui::test]
fn dismissing_task_popups_keeps_the_comment_editor(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Review").unwrap();
    let comment = store.add_comment(task.id, "Original").unwrap();
    cx.update(theme::init);
    let editor = cx.add_window(|window, cx| TaskDetail::new(store.clone(), window, cx));
    editor.update(cx, |detail, window, cx| {
        detail.show(Some(task.clone()), cx);
        detail.start_edit_comment(&comment, false, window, cx);
        let input = detail.editing_comment.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| input.set_text("Unsent edit", cx));
        detail.open_popup_from_ui(Popup::Due, window, cx);
        assert!(detail.dismiss_popup(window, cx));
        assert!(!detail.has_popup());
        // Moving a sticky note also dismisses transients with no popup open.
        assert!(!detail.dismiss_popup(window, cx));
        detail.open_popup_from_ui(Popup::Due, window, cx);
        detail.dismiss_comment_edit_escape(window, cx);
        assert!(!detail.has_popup());
        let edit = detail.editing_comment.as_mut().unwrap();
        assert_eq!(edit.input, input);
        edit.picker_open = true;
        edit.time_open = true;
        edit.time_input.update(cx, |input, cx| input.set_text("12:42", cx));
        let before = detail.comment_drafts(cx);
        detail.open_tags(Popup::Tags, window, cx);
        assert!(detail.dismiss_popup(window, cx));
        assert!(!detail.has_popup());
        assert!(detail.comment_drafts(cx) == before);
        assert!(input.focus_handle(cx).is_focused(window));
        assert_eq!(input.read(cx).text(), "Unsent edit");
        assert_eq!(store.comments(task.id).unwrap()[0], comment);
    }).unwrap();
}

#[gpui::test]
fn parked_comment_edit_keeps_its_original_version_and_timestamp_input(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Review").unwrap();
    let other = store.add_task("Other").unwrap();
    let comment = store.add_comment(task.id, "Original").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });
    let editor = cx.add_window(|window, cx| TaskDetail::new(store.clone(), window, cx));
    editor.update(cx, |detail, window, cx| {
        detail.show(Some(task.clone()), cx);
        detail.start_edit_comment(&comment, true, window, cx);
        assert!(!detail.has_comment_drafts(cx));
        let edit = detail.editing_comment.as_mut().unwrap();
        edit.input.update(cx, |input, cx| input.set_text("Draft edit", cx));
        edit.time_open = true;
        edit.time_input.update(cx, |input, cx| input.set_text("12:42", cx));
        detail.comment_input.update(cx, |input, cx| input.set_text("New comment", cx));
        let before = detail.comment_drafts(cx);
        detail.show(Some(other), cx);
        assert!(detail.comment_input.read(cx).text().is_empty());
        assert!(detail.editing_comment.is_none());
        assert!(detail.has_comment_drafts(cx));
        store.update_comment(comment.id, "Peer change", comment.created_at).unwrap();
        detail.show(Some(task.clone()), cx);
        assert!(detail.comment_drafts(cx) == before);
        assert_eq!(detail.comment_input.read(cx).text(), "New comment");
        detail.save_edit_comment(window, cx);
        assert!(detail.editing_comment.as_ref().unwrap().issue.is_some());
        assert_eq!(store.comments(task.id).unwrap()[0].text, "Peer change");
    }).unwrap();
}

#[gpui::test]
fn stale_comment_editor_merges_time_but_keeps_conflicting_text(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Review").unwrap();
    let comment = store.add_comment(task.id, "Original").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });
    let editor = cx.add_window(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(task.clone()), cx);
        detail
    });
    editor.update(cx, |detail, window, cx| {
        detail.start_edit_comment(&comment, true, window, cx);
        let edit = detail.editing_comment.as_mut().unwrap();
        edit.date -= chrono::Duration::days(1);
        let when = super::popup_actions::local_datetime_to_millis(edit.date, edit.time).unwrap();
        store.update_comment(comment.id, "Peer", comment.created_at).unwrap();
        detail.sync_comments();
        detail.save_edit_comment(window, cx);
        let saved = store.comments(task.id).unwrap().pop().unwrap();
        assert_eq!(saved.text, "Peer");
        assert_eq!(saved.created_at, when);
        assert!(detail.editing_comment.is_none());

        detail.start_edit_comment(&saved, false, window, cx);
        detail.editing_comment.as_ref().unwrap().input.update(cx, |input, cx| input.set_text("Mine", cx));
        store.update_comment(comment.id, "Newer", when).unwrap();
        detail.save_edit_comment(window, cx);
        assert_eq!(store.comments(task.id).unwrap()[0].text, "Newer");
        assert!(detail.editing_comment.as_ref().unwrap().issue.is_some());
        store.update_comment(comment.id, "Third", when + 123).unwrap();
        detail.commit_comment(true, window, cx);
        assert_eq!(store.comments(task.id).unwrap()[0].text, "Third");
        detail.commit_comment(true, window, cx);
        let kept = store.comments(task.id).unwrap().pop().unwrap();
        assert_eq!((kept.text.as_str(), kept.created_at), ("Mine", when + 123));
        detail.start_edit_comment(&kept, false, window, cx);
        detail.editing_comment.as_ref().unwrap().input.update(cx, |input, cx| input.set_text("Last edit", cx));
        store.delete_comment(comment.id).unwrap();
        detail.sync_comments();
        detail.save_edit_comment(window, cx);
        assert_eq!(detail.editing_comment.as_ref().unwrap().input.read(cx).text(), "Last edit");
    }).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn edit_comment_updates_text_and_timestamp_and_reorders(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Task with comments").unwrap();
    let first = store.add_comment(task.id, "Original first").unwrap();
    let second = store.add_comment(task.id, "Original second").unwrap();
    let task = store.task(task.id).unwrap().unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.show(Some(task.clone()), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(460.), px(900.)));
    cx.run_until_parked();

    // Start editing the second comment's text and time (moving it to yesterday 08:30 so it precedes first).
    let target_date = Local::now().date_naive() - chrono::Duration::days(1);
    let target_time = chrono::NaiveTime::from_hms_opt(8, 30, 0).unwrap();
    let expected_ts = super::popup_actions::local_datetime_to_millis(target_date, target_time).unwrap();

    cx.update(|window, cx| {
        view.update(cx, |detail, cx| {
            detail.start_edit_comment(&second, true, window, cx);
            assert!(detail.has_focused_input(window, cx));
            let edit = detail.editing_comment.as_mut().unwrap();
            edit.input.update(cx, |input, cx| input.set_text("Updated second", cx));
            edit.date = target_date;
            edit.time = target_time;
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-comment-editor").is_some());
    assert!(cx.debug_bounds("task-comment-time-picker").is_some());

    // Save via the Save button.
    let save_btn = cx.debug_bounds("task-comment-edit-save").unwrap().center();
    cx.simulate_click(save_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-comment-editor").is_none());

    let comments = store.comments(task.id).unwrap();
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[0].id, second.id);
    assert_eq!(comments[0].text, "Updated second");
    assert_eq!(comments[0].created_at, expected_ts);
    assert_eq!(comments[1].id, first.id);

    // Escape closes the time picker first, then cancels editing without saving.
    cx.update(|window, cx| {
        view.update(cx, |detail, cx| {
            detail.start_edit_comment(&first, true, window, cx);
            detail.dismiss_comment_edit_escape(window, cx);
            assert!(detail.editing_comment.as_ref().is_some_and(|e| !e.picker_open));
            detail.dismiss_comment_edit_escape(window, cx);
            assert!(detail.editing_comment.is_none());
        });
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn pasting_clipboard_image_into_notes_attaches_and_inserts_markdown(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("fern-paste-img-{}", uuid::Uuid::now_v7()));
    let attachments_dir = dir.join("attachments");
    std::fs::create_dir_all(&attachments_dir).unwrap();
    let sample_png_path = dir.join("sample.png");
    write_test_png(&sample_png_path, 32, 16);
    let png_bytes = std::fs::read(&sample_png_path).unwrap();

    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Paste image task").unwrap();
    store.set_notes(task.id, "Before image").unwrap();
    let task = store.task(task.id).unwrap().unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(attachments_dir.clone());
        detail.show(Some(task.clone()), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(460.), px(900.)));
    cx.run_until_parked();

    // Put a PNG image on the clipboard and paste into `notes` via the right-click context menu.
    let img = gpui::Image::from_bytes(gpui::ImageFormat::Png, png_bytes.clone());
    cx.update(|window, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![gpui::ClipboardEntry::Image(img.clone())],
        });
        view.update(cx, |detail, cx| {
            detail.notes.update(cx, |input, cx| {
                input.open_context_menu(gpui::point(px(40.), px(200.)), window, cx);
            });
        });
    });
    cx.run_until_parked();
    let paste_btn = cx
        .debug_bounds("text-input-menu-paste")
        .expect("context menu Paste item should be rendered")
        .center();
    cx.simulate_click(paste_btn, gpui::Modifiers::default());
    cx.run_until_parked();

    let attachments = store.attachments(task.id).unwrap();
    assert_eq!(attachments.len(), 1, "pasting clipboard image must create an attachment");
    assert!(attachments[0].name.ends_with(".png"));
    assert_eq!(std::fs::read(attachments[0].path(&attachments_dir)).unwrap(), png_bytes);

    let storage_name = attachments[0].storage_name();
    cx.update(|_, cx| {
        let notes_text = view.read(cx).notes.read(cx).text().to_owned();
        assert!(
            notes_text.contains(&format!("]({storage_name})")),
            "notes should include inline Markdown image link to {storage_name}, got: {notes_text:?}"
        );
        let blocks = fern_core::markdown::blocks(&notes_text);
        assert!(
            blocks.iter().any(|b| b.kind == fern_core::markdown::BlockKind::Image(storage_name.clone())),
            "pasted image line must parse as BlockKind::Image: {blocks:?}"
        );
    });

    // Pasting an image while focused in `title` attaches it without polluting the title text.
    cx.update(|window, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![gpui::ClipboardEntry::Image(img)],
        });
        view.update(cx, |detail, cx| {
            window.focus(&detail.title.focus_handle(cx), cx);
        });
    });
    cx.dispatch_action(desktop_common::text_input::Paste);
    cx.run_until_parked();
    assert_eq!(store.attachments(task.id).unwrap().len(), 2);
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).title.read(cx).text(), "Paste image task");
    });

    // Windows hands us a BMP for CF_DIB. Paste through the editor action, then
    // verify the actual synced metadata and file, not just the suggested extension.
    let mut bmp = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(64, 32).write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
    let bitmap = gpui::Image::from_bytes(gpui::ImageFormat::Bmp, bmp.into_inner());
    cx.update(|window, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&bitmap));
        window.focus(&view.read(cx).notes.focus_handle(cx), cx);
    });
    cx.dispatch_action(desktop_common::text_input::Paste);
    cx.run_until_parked();
    let files = store.attachments(task.id).unwrap();
    assert_eq!(files.len(), 3);
    let pasted = files.last().unwrap();
    assert!(pasted.name.ends_with(".png"));
    let data = std::fs::read(pasted.path(&attachments_dir)).unwrap();
    assert_eq!(image::guess_format(&data).unwrap(), image::ImageFormat::Png);
    assert_eq!(pasted.size, data.len() as u64);
    cx.update(|_, cx| {
        assert!(view.read(cx).notes.read(cx).text().contains(&pasted.storage_name()));
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn inline_attachment_survives_refresh_source_mode_unlink_undo_and_delete_guard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("attachments");
    let src = dir.path().join("план 1.png");
    write_test_png(&src, 320, 140);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Sketch").unwrap();
    let att = store.add_attachment(task.id, &src, &files).unwrap();
    let path = att.path(&files);
    let source = format!("Before\n![Figure]({})\nAfter", att.storage_name());
    store.set_notes(task.id, &source).unwrap();
    let task = store.task(task.id).unwrap().unwrap();
    std::fs::remove_file(&path).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(i18n::Locale::En));
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(files.clone());
        detail.show(Some(task.clone()), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(402.), px(800.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-markdown-image-fallback").is_some());
    assert!(cx.debug_bounds("task-attachment-preview").is_none());

    // A metadata-only sync followed by a later blob download must recover without re-opening.
    std::fs::copy(&src, &path).unwrap();
    cx.update(|_, cx| view.update(cx, |detail, cx| detail.refresh(Some(task.clone()), cx)));
    cx.run_until_parked();
    let photo = cx.debug_bounds("task-markdown-image").expect("inline preview");
    assert!(cx.debug_bounds("task-attachment-preview").is_none());
    let modifiers = gpui::Modifiers::default();
    cx.simulate_click(photo.center(), modifiers);
    cx.run_until_parked();
    assert!(cx.debug_bounds("note-image-viewer").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("note-image-viewer").is_none());
    cx.simulate_mouse_down(photo.center(), gpui::MouseButton::Right, modifiers);
    cx.simulate_mouse_up(photo.center(), gpui::MouseButton::Right, modifiers);
    cx.run_until_parked();
    assert!(cx.debug_bounds("note-image-menu").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("note-image-menu").is_none());
    for enabled in [true, false] {
        let toggle = cx.debug_bounds("note-markdown-source").unwrap();
        cx.simulate_click(toggle.center(), modifiers);
        cx.run_until_parked();
        cx.update(|_, cx| {
            let notes = view.read(cx).notes.read(cx);
            assert_eq!(notes.source_mode(), enabled);
            assert_eq!(notes.text(), source);
        });
    }
    let editor = cx.debug_bounds("task-notes-editor").unwrap();
    assert!(editor.size.height > px(150.), "editor must reserve space for the image");
    cx.simulate_click(editor.center(), modifiers);
    cx.run_until_parked();
    assert!(cx.debug_bounds("note-image-viewer").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let toggle = cx.debug_bounds("note-image-toggle").unwrap();
    cx.simulate_click(toggle.center(), modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |detail, cx| {
        assert_eq!(detail.notes.read(cx).text(), "Before\nAfter");
        detail.flush_pending_text_edits(cx);
    }));
    assert_eq!(store.task(task.id).unwrap().unwrap().notes, "Before\nAfter");
    assert_eq!(store.attachments(task.id).unwrap().len(), 1);
    assert!(cx.debug_bounds("task-attachment-preview").is_some());
    assert_eq!(std::fs::read(&path).unwrap(), std::fs::read(&src).unwrap());
    cx.dispatch_action(desktop_common::text_input::Undo);
    cx.run_until_parked();
    cx.update(|window, cx| view.update(cx, |detail, cx| {
        assert_eq!(detail.notes.read(cx).text(), source);
        detail.confirm_pending_delete(PendingDelete::Attachment(att.clone()), window, cx);
        detail.flush_pending_text_edits(cx);
    }));
    assert!(path.exists());
    assert_eq!(store.task(task.id).unwrap().unwrap().notes, source);
    assert_eq!(store.attachments(task.id).unwrap().len(), 1);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn inline_paste_in_flight_keeps_its_task_and_respects_intervening_synced_edits(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("attachments");
    let src = dir.path().join("capture.png");
    write_test_png(&src, 64, 16);
    let png = gpui::Image::from_bytes(gpui::ImageFormat::Png, std::fs::read(&src).unwrap());
    let store = Rc::new(Store::open_in_memory().unwrap());
    let first = store.add_task("First").unwrap();
    let other = store.add_task("Other").unwrap();
    let changed = store.add_task("Changed").unwrap();
    let archived = store.create_list("To archive").unwrap().id;
    let read_only = store.add_task("Archived").unwrap();
    store.set_list(read_only.id, Some(archived)).unwrap();
    store.set_notes(first.id, "До").unwrap();
    cx.update(theme::init);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(files.clone());
        detail.show(store.task(first.id).unwrap(), cx);
        detail
    });
    // These transitions happen in the same event tick, before the file worker
    // can publish anything. The last visible task must receive no text or file.
    cx.update(|window, cx| view.update(cx, |detail, cx| {
        detail.attach_pasted_image(png.clone(), true, window, cx);
        detail.attach_pasted_image(png.clone(), true, window, cx);
        detail.show(Some(changed.clone()), cx);
        detail.attach_pasted_image(png.clone(), true, window, cx);
        detail.show(store.task(read_only.id).unwrap(), cx);
        detail.attach_pasted_image(png.clone(), true, window, cx);
        detail.show(Some(other.clone()), cx);
        store.set_notes(changed.id, "Newer version on the other device").unwrap();
        store.set_list_archived(archived, true).unwrap();
    }));
    cx.run_until_parked();
    let saved = store.task(first.id).unwrap().unwrap();
    let images = store.attachments(first.id).unwrap();
    assert_eq!(images.len(), 2);
    assert!(saved.notes.starts_with("До\n!["));
    for file in images {
        assert!(note_images::linked(&saved.notes, &file.storage_name()));
        assert!(file.path(&files).exists());
    }
    assert_eq!(store.task(changed.id).unwrap().unwrap().notes, "Newer version on the other device");
    assert_eq!(store.attachments(changed.id).unwrap().len(), 1);
    assert!(store.attachments(read_only.id).unwrap().is_empty());
    assert!(store.attachments(other.id).unwrap().is_empty());
    assert_eq!(std::fs::read_dir(&files).unwrap().filter(|e| e.as_ref().unwrap().path().is_file()).count(), 3);
    cx.update(|_, cx| {
        let detail = view.read(cx);
        assert_eq!(detail.task_id(), Some(other.id));
        assert!(detail.notes.read(cx).text().is_empty());
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn inline_draft_publishes_one_file_and_one_reference_only_when_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("attachments");
    let src = dir.path().join("draft.png");
    write_test_png(&src, 320, 140);
    let bytes = std::fs::read(&src).unwrap();
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(theme::init);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut detail = TaskDetail::new(store.clone(), window, cx);
        detail.session.attachments_dir = Some(files.clone());
        detail.begin_draft(Local::now().date_naive(), None, false, cx);
        detail.title.update(cx, |input, cx| input.set_text("Draft with photo", cx));
        window.focus(&detail.notes.focus_handle(cx), cx);
        detail
    });
    cx.simulate_resize(gpui::size(px(380.), px(780.)));
    cx.simulate_input("Before");
    cx.update(|window, cx| view.update(cx, |detail, cx| {
        let img = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.clone());
        detail.attach_pasted_image(img, true, window, cx);
        assert!(!detail.finish_draft(cx));
    }));
    cx.run_until_parked();
    cx.simulate_input("After");
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-notes-editor").unwrap().size.height > px(150.));
    assert!(cx.debug_bounds("task-attachment-preview").is_none());
    assert!(store.tasks().unwrap().is_empty());
    cx.update(|_, cx| view.update(cx, |detail, cx| assert!(detail.finish_draft(cx))));
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    let task = &tasks[0];
    let attachments = store.attachments(task.id).unwrap();
    assert_eq!(attachments.len(), 1);
    let file = &attachments[0];
    assert_eq!(std::fs::read(file.path(&files)).unwrap(), bytes);
    assert_eq!(task.notes, format!("Before\n![{}]({})\nAfter", file.name, file.storage_name()));
}
