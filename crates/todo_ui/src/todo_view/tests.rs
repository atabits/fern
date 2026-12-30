use super::*;
use gpui::{EntityInputHandler, Modifiers, TestAppContext, point};

#[gpui::test]
fn tag_submenu_picks_multiple_tags_for_a_draft_then_edits_in_place(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    store.add_tag("Work", Some("#4477ee"), None).unwrap();
    store.add_tag("Review", None, Some("Work")).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.quick_add.menu_open = true;
        view
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    let modifiers = Modifiers::default();
    let lists = cx.debug_bounds("submenu-add-list").unwrap().center();
    let tags = cx.debug_bounds("submenu-add-tags").unwrap().center();
    cx.simulate_mouse_move(lists, None, modifiers);
    assert!(cx.debug_bounds("submenu-content-add-list").is_some());
    cx.simulate_mouse_move(tags, None, modifiers);
    cx.simulate_mouse_move(lists, None, modifiers);
    cx.executor().advance_clock(std::time::Duration::from_millis(120));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tag-menu-search").is_none(), "crossing the row cancels the pending menu");
    cx.simulate_mouse_move(tags, None, modifiers);
    cx.executor().advance_clock(std::time::Duration::from_millis(120));
    cx.run_until_parked();
    assert!(cx.debug_bounds("submenu-content-add-list").is_none());
    let work = cx.debug_bounds("tag-menu-option-Work").unwrap().center();
    cx.simulate_mouse_move(work, None, modifiers);
    cx.simulate_click(work, modifiers);
    let fold = cx.debug_bounds("tag-picker-fold-Work").unwrap().center();
    cx.simulate_click(fold, modifiers);
    assert!(cx.debug_bounds("tag-menu-option-Review").is_none());
    cx.simulate_click(tags, modifiers);
    cx.simulate_input("Work / Rev");
    let child = cx.debug_bounds("tag-menu-option-Review").unwrap().center();
    cx.simulate_click(child, modifiers);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("#Новая");
    let create = cx.debug_bounds("tag-menu-create").unwrap().center();
    cx.simulate_click(create, modifiers);
    assert_eq!(store.tags().unwrap().len(), 2, "draft must not create tags in storage");
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert!(view.quick_add.input.focus_handle(cx).is_focused(window));
        assert!(!view.quick_add.menu_open);
        assert_eq!(view.quick_add.draft.tags, ["Work", "Review", "Новая"]);
    });
    cx.simulate_input("Check draft");
    cx.simulate_keystrokes("enter");
    let task = store.tasks().unwrap().pop().unwrap();
    assert_eq!(task.tags.len(), 3);
    cx.update(|window, cx| view.update(cx, |view, cx| {
        view.open_context_menu(task.id, point(px(14.), px(75.)), false, window, cx);
    }));
    cx.run_until_parked();
    let tags = cx.debug_bounds("submenu-task-menu-tags").unwrap().center();
    cx.simulate_mouse_move(tags, None, modifiers);
    cx.executor().advance_clock(std::time::Duration::from_millis(120));
    cx.run_until_parked();
    let work = cx.debug_bounds("tag-menu-option-Work").unwrap().center();
    let menu = cx.debug_bounds("submenu-content-task-menu-tags").unwrap();
    assert!(menu.left() > tags.x, "a menu near the left edge should open to the right");
    let mut latest = task.tags;
    latest.push("Synced".into());
    store.set_tags(task.id, &latest).unwrap();
    cx.simulate_mouse_move(work, None, modifiers);
    cx.simulate_click(work, modifiers);
    let saved = store.task(task.id).unwrap().unwrap().tags;
    assert!(!saved.iter().any(|name| name == "Work"));
    assert!(saved.iter().any(|name| name == "Synced"));
    let search = cx.debug_bounds("tag-menu-search").unwrap().center();
    cx.simulate_click(search, modifiers);
    cx.simulate_input("#новая");
    assert!(cx.debug_bounds("tag-menu-create").is_none());
    cx.simulate_keystrokes("enter escape");
    assert_eq!(store.task(task.id).unwrap().unwrap().tags, saved);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert!(view.overlays.context_menu.is_none());
        assert!(view.list_focus.is_focused(window));
        assert!(!view.detail.read(cx).has_popup());
    });
}

#[gpui::test]
fn long_quick_add_keeps_the_caret_inside_both_input_layouts(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let title = format!("{}конец", "Длинное название 日本語 🧑‍💻 ".repeat(80));
    for detailed in [false, true] {
        cx.update(|window, cx| view.update(cx, |view, cx| {
            view.preferences.detailed_input = detailed;
            window.focus(&view.quick_add.input.focus_handle(cx), cx);
            cx.notify();
        }));
        cx.simulate_resize(gpui::size(px(540.), px(480.)));
        let empty_bounds = cx.debug_bounds("quick-add-input").unwrap();
        cx.simulate_input(&title);
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("quick-add-input").unwrap(), empty_bounds);
        for width in [540., 340.] {
            cx.simulate_resize(gpui::size(px(width), px(480.)));
            let field = cx.debug_bounds("quick-add-input").unwrap();
            let end = title.encode_utf16().count();
            for (key, offset) in [("home", 0), ("end", end)] {
                cx.simulate_keystrokes(key);
                cx.run_until_parked();
                cx.update(|window, cx| {
                    let input = view.read(cx).quick_add.input.clone();
                    let caret = input.update(cx, |input, cx| {
                        input.bounds_for_range(offset..offset, gpui::Bounds::default(), window, cx).unwrap()
                    });
                    assert!(caret.left() >= field.left() && caret.right() <= field.right(), "{detailed}: {caret:?} outside {field:?}");
                });
            }
        }
        cx.simulate_keystrokes("enter");
        cx.update(|_, cx| assert!(view.read(cx).quick_add.input.read(cx).text().is_empty()));
    }
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().all(|task| task.title == title));
}

#[gpui::test]
fn quick_add_date_picker_actions_stay_inside_short_windows(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
    let month = crate::calendar::month_start(TodoView::today());
    cx.simulate_resize(gpui::size(px(900.), px(400.)));
    for (duration, selector) in [(false, "add-date-ok"), (true, "add-range-ok")] {
        cx.update(|_, cx| view.update(cx, |view, cx| {
            view.quick_add.date_month = Some(month);
            view.quick_add.draft.date = Some(TodoView::today());
            if duration {
                let mut range = crate::due_picker::DueDraft { month, ..Default::default() };
                range.start_duration(Local::now().naive_local(), view.preferences.task_defaults.duration);
                range.range_field = Some(crate::due_picker::RangeField::EndDate);
                view.quick_add.range = Some(range);
            }
            cx.notify();
        }));
        cx.run_until_parked();
        let ok = cx.debug_bounds(selector).expect("picker has an OK button");
        assert!(ok.top() >= px(8.) && ok.bottom() <= px(392.), "{selector}: {ok:?}");
        assert!(ok.size.height >= px(28.));
        cx.simulate_click(ok.center(), Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let add = &view.read(cx).quick_add;
            assert!(add.date_month.is_none() && add.range.is_none());
            assert!(add.draft.date.is_some());
        });
    }
}

#[gpui::test]
fn long_inline_title_stays_inside_its_column_and_saves_in_full(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let title = "Long task title 日本語 🧑‍💻 ".repeat(80).trim().to_owned();
    let task = store.add_task(&title).unwrap();
    store.set_completed(task.id, true).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::Completed, cx);
        view
    });
    cx.simulate_resize(gpui::size(px(900.), px(480.)));
    let selector = format!("task-title-field-{}", task.id).leak();
    let original_field = cx.debug_bounds(selector).unwrap();
    assert!(original_field.size.width > px(50.));
    cx.update(|window, cx| view.update(cx, |view, cx| view.start_title_edit(task.id, None, window, cx)));
    cx.run_until_parked();
    let field = cx.debug_bounds(selector).unwrap();
    assert_eq!(field.left(), original_field.left());
    assert_eq!(field.right(), original_field.right());
    cx.simulate_input("!");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let (_, input, _) = view.read(cx).title_edit.as_ref().unwrap();
        let input = input.clone();
        let end = title.encode_utf16().count() + 1;
        let caret = input.update(cx, |input, cx| {
            input.bounds_for_range(end..end, gpui::Bounds::default(), window, cx).unwrap()
        });
        assert!(caret.left() >= original_field.left() && caret.right() <= original_field.right(), "{caret:?} outside {original_field:?}");
    });
    cx.simulate_keystrokes("enter");
    assert_eq!(store.task(task.id).unwrap().unwrap().title, format!("{title}!"));
}

#[gpui::test]
fn completion_stays_in_place_until_the_check_settles(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let second = store.add_task("Finish two").unwrap();
    let first = store.add_task("Finish one").unwrap();
    store.set_setting("show_completed:today", "0").unwrap();
    for task in [&first, &second] {
        store.set_due(task.id, Some(TodoView::today()), None).unwrap();
    }
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    // Exercise the virtual list and the board, also with completed tasks filtered out.
    for kanban in [false, true] {
        for task in [&first, &second] { store.set_completed(task.id, false).unwrap(); }
        cx.update(|_, cx| view.update(cx, |view, cx| {
            view.set_view(View::Today, cx);
            view.set_layout(kanban, false, cx);
            view.reload(cx);
        }));
        cx.run_until_parked();
        let selector = |id| -> &'static str {
            format!("{}-{id}", if kanban { "kanban-checkbox" } else { "task-title" }).leak()
        };
        let first_selector = selector(first.id);
        let second_selector = selector(second.id);
        let first_bounds = cx.debug_bounds(first_selector).unwrap();
        let second_bounds = cx.debug_bounds(second_selector).unwrap();
        assert!(first_bounds.top() < second_bounds.top());
        let at = |bounds: gpui::Bounds<Pixels>| {
            if kanban { bounds.center() } else { point(bounds.left() - px(18.), bounds.center().y) }
        };
        cx.simulate_click(at(first_bounds), Modifiers::default());
        assert!(store.task(first.id).unwrap().unwrap().is_completed());
        assert_eq!(cx.debug_bounds(first_selector), Some(first_bounds));
        assert_eq!(cx.debug_bounds(second_selector), Some(second_bounds));
        cx.simulate_click(at(second_bounds), Modifiers::default());
        assert!(store.task(second.id).unwrap().unwrap().is_completed());
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert!(view.completing[&first.id].index < view.completing[&second.id].index);
            assert!(crate::completion_mark::started(first.id, cx).is_some());
            assert!(crate::completion_mark::started(second.id, cx).is_some());
        });
        cx.executor().advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds(first_selector), Some(first_bounds));
        assert_eq!(cx.debug_bounds(second_selector), Some(second_bounds));
        cx.executor().advance_clock(std::time::Duration::from_millis(80));
        cx.run_until_parked();
        assert!(cx.debug_bounds(first_selector).is_none());
        assert!(cx.debug_bounds(second_selector).is_none());
    }
}

#[gpui::test]
fn a_second_click_reverts_a_repeating_completion_during_the_animation(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Daily task").unwrap();
    let today = TodoView::today();
    store.set_repeat(task.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), today).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let selector = format!("task-title-{}", task.id).leak();
    let bounds = cx.debug_bounds(selector).unwrap();
    let position = point(bounds.left() - px(18.), bounds.center().y);
    cx.simulate_click(position, Modifiers::default());
    assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(today + Duration::days(1)));
    cx.executor().advance_clock(std::time::Duration::from_millis(100));
    cx.simulate_click(position, Modifiers::default());
    assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(today));
    assert_eq!(store.tasks().unwrap().len(), 1);
    cx.update(|_, cx| assert!(view.read(cx).completing.is_empty()));
    // Completing again must survive the cancelled transition's original deadline.
    cx.simulate_click(position, Modifiers::default());
    cx.executor().advance_clock(std::time::Duration::from_millis(180));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).completing.contains_key(&task.id)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.apply_undo(cx)));
    cx.executor().advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(today));
    assert_eq!(store.tasks().unwrap().len(), 1);
}

#[gpui::test]
fn stale_repeat_undo_warns_in_its_window_without_offering_redo(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let id = store.add_task("Daily task").unwrap().id;
    store.set_repeat(id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), TodoView::today()).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| {
        v.toggle(id, true, cx);
        let Some((crate::undo::UndoAction::ReopenRepeat { copy, .. }, _, _)) = &v.undo else {
            panic!("expected repeating completion");
        };
        let copy = *copy;
        store.add_comment(copy, "Peer edit").unwrap();
        let cursor = store.sync_position().unwrap();
        v.apply_undo(cx);
        assert!(v.redo.is_none());
        assert!(v.completing.is_empty());
        assert!(store.task(copy).unwrap().is_some());
        assert_eq!(store.sync_position().unwrap(), cursor);
        let toast = desktop_common::plugin_bus::PluginBus::global(cx).unwrap().toasts.last().unwrap();
        assert_eq!(toast.origin, Some(window.window_handle().window_id()));
        assert_eq!(toast.level, desktop_common::plugin_bus::ToastLevel::Warning);
        assert_eq!(toast.message, i18n::t(cx).undo_changed);
    }));
}

#[gpui::test]
fn completion_respects_navigation_and_reduced_motion(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Complete immediately").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.update(|_, cx| view.update(cx, |view, cx| {
        view.toggle(task.id, true, cx);
        assert!(view.completing.contains_key(&task.id));
        view.set_view(View::Completed, cx);
        assert!(view.completing.is_empty());
        view.toggle(task.id, false, cx);
        view.set_view(View::Inbox, cx);
        cx.set_reduce_motion(true);
        view.toggle(task.id, true, cx);
        assert!(view.completing.is_empty());
        assert!(view.tasks[0].is_completed());
    }));
}

#[gpui::test]
fn unchecking_a_kanban_card_reopens_the_task(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Reopen on board").unwrap();
    store.set_completed(task.id, true).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_layout(true, false, cx);
        view
    });
    let selector = format!("kanban-checkbox-{}", task.id).leak();
    let position = cx.debug_bounds(selector).expect("completed kanban card is rendered").center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(position, None, modifiers);
    cx.simulate_click(position, modifiers);
    assert!(!store.task(task.id).unwrap().unwrap().is_closed());
    cx.update(|_, cx| {
        assert!(view.read(cx).tasks.iter().any(|task| !task.is_closed()));
    });
}

#[gpui::test]
fn unchecking_a_completed_row_reopens_the_task(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Reopen me").unwrap();
    let today = TodoView::today();
    store.set_due(task.id, Some(today), None).unwrap();
    store.set_completed(task.id, true).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::Completed, cx);
        view
    });
    let selector = format!("task-marker-{}", task.id).leak();
    let click_checkbox = |cx: &mut gpui::VisualTestContext| {
        let position = cx.debug_bounds(selector).expect("completed task checkbox is rendered").center();
        let modifiers = Modifiers::default();
        cx.simulate_mouse_move(position, None, modifiers);
        cx.simulate_click(position, modifiers);
    };
    click_checkbox(cx);
    assert!(!store.task(task.id).unwrap().unwrap().is_closed());
    cx.update(|_, cx| assert!(view.read(cx).tasks.is_empty()));
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_view(View::Today, cx)));
    cx.update(|_, cx| {
        let tasks = &view.read(cx).tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, task.id);
        assert_eq!(tasks[0].due_date, Some(today));
        assert!(!tasks[0].is_closed());
    });

    store.set_completed(task.id, true).unwrap();
    cx.update(|_, cx| view.update(cx, |view, cx| {
        view.toggle_view_flag("show_completed", true, cx);
        assert!(view.tasks.is_empty());
        view.toggle_view_flag("show_completed", true, cx);
        assert!(view.tasks[0].is_completed());
    }));
    cx.run_until_parked();
    click_checkbox(cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.tasks[0].id, task.id);
        assert!(!view.tasks[0].is_closed());
        assert!(!view.rows(i18n::t(cx), cx).iter().any(|row| {
            matches!(row, Row::Section { section: Section::Completed, .. })
        }));
    });

    let list = store.create_list("Reopen test").unwrap();
    for (page, list_id) in [
        (View::Inbox, None),
        (View::All, None),
        (View::Search("Reopen me".into()), None),
        (View::List(list.id), Some(list.id)),
    ] {
        store.set_list(task.id, list_id).unwrap();
        store.set_completed(task.id, true).unwrap();
        cx.update(|_, cx| view.update(cx, |view, cx| view.set_view(page.clone(), cx)));
        cx.run_until_parked();
        click_checkbox(cx);
        cx.update(|_, cx| {
            let tasks = &view.read(cx).tasks;
            assert_eq!(tasks.len(), 1, "{page:?}");
            assert_eq!(tasks[0].id, task.id, "{page:?}");
            assert!(!tasks[0].is_closed(), "{page:?}");
            assert_eq!(tasks[0].list_id, list_id, "{page:?}");
        });
    }
}

#[gpui::test]
fn clicking_the_selected_title_edits_and_saves_it_in_the_list(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Original").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let selector = format!("task-title-{}", task.id).leak();
    let bounds = cx.debug_bounds(selector).expect("task title is rendered");
    // Single click in the middle of the title immediately starts editing at the clicked offset.
    let position = bounds.center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(position, None, modifiers);
    cx.simulate_click(position, modifiers);
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(view.read(cx).selected, Some(task.id));
        let (_, input, _) = view.read(cx).title_edit.as_ref().expect("inline editor opens on first click");
        assert!(input.focus_handle(cx).is_focused(window));
        let selection = input.read(cx).selection();
        assert!(selection.is_empty());
        assert!(
            selection.start > 0 && selection.start < "Original".len(),
            "caret should land inside the clicked word, got {selection:?}"
        );
    });
    cx.simulate_input("!");
    cx.simulate_keystrokes("enter");
    let saved = store.task(task.id).unwrap().unwrap().title;
    assert!(saved.contains('!') && !saved.starts_with('!') && !saved.ends_with('!'), "saved title: {saved}");
    cx.update(|_, cx| assert!(view.read(cx).title_edit.is_none()));
}

#[gpui::test]
fn clicking_empty_space_in_title_field_starts_inline_title_edit(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Original").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let selector = format!("task-title-{}", task.id).leak();
    let bounds = cx.debug_bounds(selector).expect("task title is rendered");
    let empty_space = point(bounds.right() + px(24.), bounds.center().y);
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(empty_space, None, modifiers);
    cx.simulate_click(empty_space, modifiers);
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(view.read(cx).selected, Some(task.id));
        let (_, input, _) = view
            .read(cx)
            .title_edit
            .as_ref()
            .expect("inline editor opens when clicking empty space in the title field");
        assert!(input.focus_handle(cx).is_focused(window));
        let selection = input.read(cx).selection();
        assert!(selection.is_empty());
        assert_eq!(selection.start, "Original".len());
    });
}

#[gpui::test]
fn escape_closes_the_sort_menu_and_restores_focus(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let sort = cx.debug_bounds("task-sort-menu-trigger").unwrap().center();
    let modifiers = Modifiers::default();

    let previous = cx.update(|window, cx| window.focused(cx).expect("quick-add field has focus"));
    cx.simulate_mouse_move(sort, None, modifiers);
    cx.simulate_click(sort, modifiers);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.overlays.sort_menu, Some(None));
        assert!(view.overlays.sort_menu_focus.is_focused(window));
    });

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        assert!(view.read(cx).overlays.sort_menu.is_none());
        assert!(previous.is_focused(window));
    });
}

#[gpui::test]
fn clicking_link_title_blank_space_edits_visible_label_without_revealing_markdown(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let source = "[Example](https://example.test/?a=1&b=2)";
    let task = store.add_task(source).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let bounds = cx.debug_bounds(format!("task-title-{}", task.id).leak()).unwrap();
    let empty_space = point(bounds.right() + px(24.), bounds.center().y);
    cx.simulate_mouse_move(empty_space, None, Modifiers::default());
    cx.simulate_click(empty_space, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        let (_, input, _) = view.read(cx).title_edit.as_ref().expect("rich inline editor opens");
        assert!(input.focus_handle(cx).is_focused(window));
        assert_eq!(input.read(cx).text(), source);
        assert_eq!(input.read(cx).selection(), "Example".len().."Example".len());
        assert!(!window.painted_underlines().is_empty());
    });
    cx.simulate_input("!");
    cx.simulate_keystrokes("enter");
    assert_eq!(store.task(task.id).unwrap().unwrap().title, format!("{source}!"));
}

#[gpui::test]
fn escape_returns_focus_to_the_board_when_it_closes_a_card(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Board task").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_layout(true, false, cx);
        view.open_card(task.id, cx);
        view
    });
    let body = cx.debug_bounds("task-detail-body").expect("board card is rendered").center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(body, None, modifiers);
    cx.simulate_click(body, modifiers);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.card, Some(task.id));
        assert!(view.list_focus.contains_focused(window, cx));
        assert!(!view.list_focus.is_focused(window));
    });

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert!(view.card.is_none());
        assert!(view.list_focus.is_focused(window));
    });
}

#[gpui::test]
fn a_rejected_quick_add_attachment_does_not_repeat_the_saved_task(cx: &mut TestAppContext) {
    use fern_core::attachment::MAX_ATTACHMENT_BYTES;

    let store = Rc::new(Store::open_in_memory().unwrap());
    let file = std::env::temp_dir().join(format!("fern-oversized-{}.bin", Id::now_v7()));
    std::fs::File::create(&file).unwrap().set_len(MAX_ATTACHMENT_BYTES + 1).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.quick_add.draft.files.push(file.clone());
        window.focus(&view.quick_add.input.focus_handle(cx), cx);
        view
    });
    cx.simulate_input("One task");
    cx.simulate_keystrokes("enter enter");
    std::fs::remove_file(file).unwrap();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert!(store.attachments(tasks[0].id).unwrap().is_empty());
    cx.update(|_, cx| {
        assert!(view.read(cx).quick_add.input.read(cx).text().is_empty());
        assert!(view.read(cx).quick_add.attachment_error.as_deref().is_some_and(|error| error.contains("32 MiB")));
    });
}

#[gpui::test]
fn a_task_without_tags_can_open_the_picker_and_save_its_first_tag(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("No tags yet").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.update(|window, cx| view.update(cx, |view, cx| {
        window.focus(&view.list_focus, cx);
        view.start_detail(task.id, "tags", window, cx);
    }));
    assert!(cx.debug_bounds("task-tag-picker").is_some());
    cx.simulate_input("work");
    cx.simulate_keystrokes("enter");
    assert!(store.task(task.id).unwrap().unwrap().tags.is_empty());
    assert!(cx.debug_bounds("task-tag-picker").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("task-tag-picker").is_none());
    assert!(store.tags().unwrap().is_empty(), "Esc discards new tags too");
    cx.update(|window, cx| {
        assert!(view.read(cx).list_focus.is_focused(window));
        view.update(cx, |view, cx| view.start_detail(task.id, "tags", window, cx));
    });
    cx.simulate_input("work");
    cx.simulate_keystrokes("enter");
    let ok = cx.debug_bounds("task-tags-ok").unwrap().center();
    cx.simulate_mouse_move(ok, None, Modifiers::default());
    cx.simulate_click(ok, Modifiers::default());
    assert_eq!(store.task(task.id).unwrap().unwrap().tags, ["work"]);
    assert!(cx.debug_bounds("task-tag-picker").is_none());
    cx.update(|window, cx| assert!(view.read(cx).list_focus.is_focused(window)));
}

#[gpui::test]
fn backspace_edits_text_and_modified_delete_trashes_the_selected_task(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Original").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        let errors = crate::keymap::load_default(&assets::Assets, cx).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let selector = format!("task-title-{}", task.id).leak();
    let field_selector = format!("task-title-field-{}", task.id).leak();
    let bounds = cx.debug_bounds(selector).expect("task title is rendered");
    let field_bounds = cx.debug_bounds(field_selector).expect("task title field is rendered");
    let row_outside_title = point(field_bounds.right() + px(12.), bounds.center().y);
    let title_click = point(bounds.left() + px(8.), bounds.center().y);
    let modifiers = Modifiers::default();

    cx.simulate_mouse_move(row_outside_title, None, modifiers);
    cx.simulate_click(row_outside_title, modifiers);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.selected, Some(task.id));
        assert!(view.title_edit.is_none());
        assert!(view.list_focus.is_focused(window));
    });
    cx.simulate_keystrokes("backspace");
    assert!(!store.task(task.id).unwrap().unwrap().is_deleted());
    // Bare Delete does not accidentally trash tasks.
    cx.simulate_keystrokes("delete");
    assert!(!store.task(task.id).unwrap().unwrap().is_deleted());

    cx.simulate_mouse_move(title_click, None, modifiers);
    cx.simulate_click(title_click, modifiers);
    cx.simulate_keystrokes("end backspace enter");
    let edited = store.task(task.id).unwrap().unwrap();
    assert_eq!(edited.title, "Origina");
    assert!(!edited.is_deleted());

    cx.simulate_keystrokes("secondary-backspace");
    assert!(store.task(task.id).unwrap().unwrap().is_deleted());
    cx.update(|_, cx| {
        assert!(view.read(cx).tasks.is_empty());
        assert_eq!(view.read(cx).selected, None);
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.set_view(View::Trash, cx);
            view.select(task.id, cx);
            view.reload(cx);
            assert_eq!(view.selected, Some(task.id), "Trash still shows the selected deleted task");
            window.focus(&view.list_focus, cx);
        });
    });
    // In Trash, keyboard delete shortcut is a no-op.
    cx.simulate_keystrokes("secondary-backspace");
    cx.run_until_parked();
    assert!(store.task(task.id).unwrap().is_some(), "Trash shortcut must not purge");
    cx.update(|_, cx| assert!(view.read(cx).overlays.confirm_delete.is_none()));
}

#[gpui::test]
fn switching_views_selects_the_first_visible_row_and_syncs_details(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let l1 = store.create_list("L1").unwrap();
    let l2 = store.create_list("L2").unwrap();
    let empty_list = store.create_list("EmptyList").unwrap();
    let kanban_list = store.create_list("BoardList").unwrap();
    store.set_setting(&format!("kanban:list:{}", kanban_list.id), "1").unwrap();

    let a2 = store.add_task("A2").unwrap();
    let a1 = store.add_task("A1").unwrap();
    for task in [&a1, &a2] {
        store.set_list(task.id, Some(l1.id)).unwrap();
        store.set_tags(task.id, &["AAA".to_owned()]).unwrap();
    }
    let b2 = store.add_task("B2").unwrap();
    let b1 = store.add_task("B1").unwrap();
    for task in [&b1, &b2] {
        store.set_list(task.id, Some(l2.id)).unwrap();
        store.set_tags(task.id, &["BBB".to_owned()]).unwrap();
    }
    let board_task = store.add_task("Board1").unwrap();
    store.set_list(board_task.id, Some(kanban_list.id)).unwrap();
    store.add_tag("EmptyTag", None, None).unwrap();

    let filter_aaa = fern_core::SmartFilter {
        name: "FilterAAA".to_owned(),
        rules: fern_core::FilterRules {
            conditions: vec![fern_core::Condition::new(fern_core::ConditionValue::Tags {
                names: vec!["AAA".to_owned()],
                untagged: false,
            })],
            ..Default::default()
        },
        ..fern_core::SmartFilter::new()
    };
    store.save_filter(&filter_aaa).unwrap();
    let empty_filter = fern_core::SmartFilter {
        name: "EmptyFilter".to_owned(),
        rules: fern_core::FilterRules {
            conditions: vec![fern_core::Condition::new(fern_core::ConditionValue::Tags {
                names: vec!["EmptyTag".to_owned()],
                untagged: false,
            })],
            ..Default::default()
        },
        ..fern_core::SmartFilter::new()
    };
    store.save_filter(&empty_filter).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        let errors = crate::keymap::load_default(&assets::Assets, cx).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1280.), px(960.)));
    cx.run_until_parked();

    let click_panel = |selector: &str, cx: &mut gpui::VisualTestContext| {
        let selector: &'static str = selector.to_owned().leak();
        let center = cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center();
        let modifiers = Modifiers::default();
        cx.simulate_mouse_move(center, None, modifiers);
        cx.simulate_click(center, modifiers);
        cx.run_until_parked();
    };
    let detail_state = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            let view = view.read(cx);
            let detail = view.detail.read(cx);
            (view.selected, detail.task_id(), detail.task_title().map(str::to_owned))
        })
    };

    // Switch to tag BBB, then manually select the second row B2 (matching issue #17).
    click_panel("lists-item-tag-BBB", cx);
    assert_eq!(detail_state(cx), (Some(b1.id), Some(b1.id), Some("B1".to_owned())));
    assert!(cx.debug_bounds("task-detail-header").is_some());

    cx.update(|_, cx| view.update(cx, |view, cx| view.select(b2.id, cx)));
    cx.run_until_parked();
    assert_eq!(detail_state(cx), (Some(b2.id), Some(b2.id), Some("B2".to_owned())));

    // Switch to list L1: first visible row A1 is selected and Region C updates to A1.
    click_panel(&format!("lists-item-list-{}", l1.id), cx);
    assert_eq!(detail_state(cx), (Some(a1.id), Some(a1.id), Some("A1".to_owned())));
    cx.update(|window, cx| assert!(view.read(cx).list_focus.is_focused(window)));

    // Keyboard navigation immediately advances from the auto-selected first row to A2.
    cx.simulate_keystrokes("down");
    assert_eq!(detail_state(cx), (Some(a2.id), Some(a2.id), Some("A2".to_owned())));

    // Switch to an empty list: selection and Region C are cleared.
    click_panel(&format!("lists-item-list-{}", empty_list.id), cx);
    assert_eq!(detail_state(cx), (None, None, None));
    assert!(cx.debug_bounds("task-detail-header").is_none());

    // Switch to a saved filter with records, then an empty filter, then an empty tag.
    click_panel(&format!("lists-item-filter-{}", filter_aaa.id), cx);
    assert_eq!(detail_state(cx), (Some(a1.id), Some(a1.id), Some("A1".to_owned())));

    click_panel(&format!("lists-item-filter-{}", empty_filter.id), cx);
    assert_eq!(detail_state(cx), (None, None, None));
    assert!(cx.debug_bounds("task-detail-header").is_none());

    click_panel("lists-item-tag-AAA", cx);
    assert_eq!(detail_state(cx), (Some(a1.id), Some(a1.id), Some("A1".to_owned())));

    click_panel("lists-item-tag-EmptyTag", cx);
    assert_eq!(detail_state(cx), (None, None, None));

    // Pinned/sorted order determines the first row in Region B.
    store.set_pinned(b2.id, true).unwrap();
    click_panel(&format!("lists-item-list-{}", l2.id), cx);
    assert_eq!(detail_state(cx), (Some(b2.id), Some(b2.id), Some("B2".to_owned())));

    // Switching to a kanban list clears the side-panel selection so the board takes full width.
    click_panel(&format!("lists-item-list-{}", kanban_list.id), cx);
    assert_eq!(detail_state(cx), (None, None, None));
    assert!(cx.debug_bounds("task-detail-header").is_none());

    // Narrow window with pop-up detail layout does not cover the list with a modal on view switch.
    cx.update(|_, cx| view.update(cx, |view, cx| view.save_preferences(|p| p.popup_details = true, cx)));
    cx.simulate_resize(gpui::size(px(900.), px(960.)));
    cx.run_until_parked();
    click_panel(&format!("lists-item-list-{}", l1.id), cx);
    assert_eq!(detail_state(cx), (None, None, None));
    assert!(cx.debug_bounds("detail-popup").is_none());
}

fn assert_list_selection(view: &Entity<TodoView>, expected: Option<Id>, cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.selected, expected);
        assert_eq!(view.selection_anchor, expected);
        assert_eq!(view.detail.read(cx).task_id(), expected);
        if let Some(id) = expected {
            assert!(view.visible_task_ids(i18n::t(cx), cx).contains(&id));
        }
    });
    assert_eq!(cx.debug_bounds("task-detail-header").is_some(), expected.is_some());
}

#[gpui::test]
fn saved_filter_completion_moves_selection_and_details_in_display_order(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let filter = fern_core::SmartFilter {
        name: "Medium".into(),
        rules: fern_core::FilterRules {
            conditions: vec![fern_core::Condition::new(fern_core::ConditionValue::Priority(vec![Priority::Medium]))],
            ..Default::default()
        },
        ..fern_core::SmartFilter::new()
    };
    store.save_filter(&filter).unwrap();
    for title in ["One", "Two", "Three", "Four"] {
        let task = store.add_task(title).unwrap();
        store.set_priority(task.id, Priority::Medium).unwrap();
    }
    store.add_task("Outside filter").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1343.), px(883.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::Filter(filter.id), window, cx)));
    cx.run_until_parked();
    let order = cx.update(|_, cx| view.read(cx).visible_task_ids(i18n::t(cx), cx));
    let [first, second, third, fourth] = <[Id; 4]>::try_from(order).unwrap();
    cx.update(|_, cx| assert_eq!(view.read(cx).selected, Some(first)));

    // Click the checkbox in the detail header. Keep the row until the check settles.
    let header = cx.debug_bounds("task-detail-header").unwrap();
    cx.simulate_click(point(header.left() + px(27.), header.center().y), Modifiers::default());
    assert!(store.task(first).unwrap().unwrap().is_completed());
    cx.update(|_, cx| assert_eq!(view.read(cx).selected, Some(first)));
    cx.executor().advance_clock(crate::completion_mark::SETTLE_DURATION);
    cx.run_until_parked();
    assert_list_selection(&view, Some(second), cx);
    assert!(cx.debug_bounds("task-detail-completed-bar").is_none());

    // With animations disabled the same transition happens directly during reload.
    cx.update(|_, cx| view.update(cx, |v, cx| {
        cx.set_reduce_motion(true);
        v.select(third, cx);
    }));
    cx.run_until_parked();
    let marker = cx.debug_bounds(format!("task-marker-{third}").leak()).unwrap();
    cx.simulate_click(marker.center(), Modifiers::default());
    assert!(store.task(third).unwrap().unwrap().is_completed());
    assert_list_selection(&view, Some(fourth), cx);
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle(fourth, true, cx)));
    cx.run_until_parked();
    assert_list_selection(&view, Some(second), cx);
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle(second, true, cx)));
    cx.run_until_parked();
    assert_list_selection(&view, None, cx);
}

#[gpui::test]
fn saved_filter_skips_other_rows_still_animating_completion(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let filter = fern_core::SmartFilter { name: "Open".into(), ..fern_core::SmartFilter::new() };
    store.save_filter(&filter).unwrap();
    for title in ["One", "Two", "Three"] {
        store.add_task(title).unwrap();
    }
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store, window, cx);
        view.set_view(View::Filter(filter.id), cx);
        view
    });
    let order = cx.update(|_, cx| view.read(cx).visible_task_ids(i18n::t(cx), cx));
    let [first, second, third] = <[Id; 3]>::try_from(order).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle(first, true, cx)));
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(100));
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle(second, true, cx)));
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(180));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).completing.contains_key(&second)));
    assert_list_selection(&view, Some(third), cx);
    cx.executor().advance_clock(crate::completion_mark::SETTLE_DURATION);
    cx.run_until_parked();
    assert_list_selection(&view, Some(third), cx);
}

#[gpui::test]
fn folding_completed_dates_moves_only_a_hidden_selection(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = store.add_task("Today").unwrap();
    let first = store.add_task("Yesterday afternoon").unwrap();
    let second = store.add_task("Yesterday morning").unwrap();
    let noon = TodoView::today().and_hms_opt(12, 0, 0).unwrap();
    for (task, hours) in [(&today, 0), (&first, 22), (&second, 26)] {
        store.set_completed(task.id, true).unwrap();
        let at = Local.from_local_datetime(&(noon - Duration::hours(hours))).earliest().unwrap();
        store.set_completed_at(task.id, at.timestamp_millis()).unwrap();
    }
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
    cx.simulate_resize(gpui::size(px(1280.), px(800.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::Completed, window, cx)));
    cx.run_until_parked();

    let click_day = |index: usize, cx: &mut gpui::VisualTestContext| {
        let point = cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(matches!(v.list_entries[index], ListEntry::Row(Row::Day { .. })));
            v.list_entry_bounds.borrow()[&index].center()
        });
        cx.simulate_click(point, Modifiers::default());
        cx.run_until_parked();
    };
    click_day(0, cx); // Hide today and advance to yesterday's newest task.
    assert_list_selection(&view, Some(first.id), cx);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_list_selection(&view, Some(second.id), cx);
    click_day(0, cx); // Expanding another day keeps the user's selection.
    assert_list_selection(&view, Some(second.id), cx);
    click_day(2, cx); // No following day, so fall back to the preceding task.
    assert_list_selection(&view, Some(today.id), cx);
    click_day(0, cx);
    assert_list_selection(&view, None, cx);
    click_day(1, cx);
    assert_list_selection(&view, Some(first.id), cx);
}

#[gpui::test]
fn folding_inbox_sections_selects_newly_visible_tasks_and_keeps_edits(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let open = store.add_task("Open").unwrap();
    let done = store.add_task("Done").unwrap();
    store.set_completed(done.id, true).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1280.), px(800.)));
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Modifiers::default());
        cx.run_until_parked();
    };
    // The open task is already visible. Expanding Completed must select the newly revealed row.
    assert_list_selection(&view, None, cx);
    click("section-title-Completed", cx);
    assert_list_selection(&view, Some(done.id), cx);
    click("section-title-Completed", cx);
    assert_list_selection(&view, Some(open.id), cx);
    click("task-detail-title", cx);
    cx.simulate_keystrokes("end");
    cx.simulate_input("!");
    click("section-title-Completed", cx);
    assert_list_selection(&view, Some(open.id), cx);
    click("section-title-Tasks", cx);
    assert_list_selection(&view, Some(done.id), cx);
    assert_eq!(store.task(open.id).unwrap().unwrap().title, "Open!");
    assert_eq!(store.task(done.id).unwrap().unwrap().title, "Done");
    cx.update(|window, cx| assert!(view.read(cx).list_focus.is_focused(window)));

    // The keyboard command uses the same visibility rules as clicking a single header.
    for expected in [None, Some(open.id)] {
        cx.update(|window, cx| window.dispatch_action(Box::new(crate::actions::ToggleAllGroups), cx));
        cx.run_until_parked();
        assert_list_selection(&view, expected, cx);
    }
}

#[gpui::test]
fn folding_groups_respects_batch_selection_and_popup_layout(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let parent = store.add_task("Parent").unwrap();
    let child = store.add_subtask(parent.id, "Child").unwrap();
    let done = store.add_task("Done").unwrap();
    store.set_completed(done.id, true).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
    cx.simulate_resize(gpui::size(px(1280.), px(800.)));
    cx.update(|_, cx| view.update(cx, |v, cx| {
        v.select(child.id, cx);
        v.toggle_task_collapsed(parent.id, cx);
    }));
    cx.run_until_parked();
    assert_list_selection(&view, Some(parent.id), cx);
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.toggle_all_subtasks_now(cx);
            window.focus(&v.list_focus, cx);
        });
        window.dispatch_action(Box::new(SelectAllTasks), cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |v, cx| {
        v.toggle_section(Section::Completed, cx);
        assert_eq!(v.multi_selected, HashSet::from([parent.id, child.id]));
        v.clear_multi_selection(cx);
        v.save_preferences(|p| p.popup_details = true, cx);
    }));
    cx.simulate_resize(gpui::size(px(900.), px(800.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::All, window, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |v, cx| {
        assert!(v.uses_popup_details());
        v.toggle_section(Section::Completed, cx);
        v.toggle_section(Section::Completed, cx);
        assert!(v.visible_task_ids(i18n::t(cx), cx).contains(&done.id));
        assert!(v.selected.is_none());
    }));
    cx.run_until_parked();
    assert!(cx.debug_bounds("detail-popup").is_none());
}

#[gpui::test]
fn kanban_keeps_pinned_completed_and_subtasks_inside_their_own_columns(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Project").unwrap();
    let t_open = store.add_task("Open card").unwrap();
    let t_pinned = store.add_task("Pinned card").unwrap();
    let t_done = store.add_task("Completed card").unwrap();
    let sub_done = store.add_task("Completed subtask").unwrap();
    for t in [&t_open, &t_pinned, &t_done, &sub_done] {
        store.set_list(t.id, Some(list.id)).unwrap();
    }
    store.link_parent(sub_done.id, t_open.id).unwrap();
    store.set_priority(t_open.id, Priority::High).unwrap();
    store.set_priority(sub_done.id, Priority::Low).unwrap();
    store.set_completed(sub_done.id, true).unwrap();
    store.set_pinned(t_pinned.id, true).unwrap();
    store.set_completed(t_done.id, true).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(list.id), cx);
        view.set_layout(true, false, cx);
        view
    });
    cx.run_until_parked();

    // Switching to Kanban keeps unsectioned tasks virtual (`section_id == None`) and never
    // auto-creates a real "Not Sectioned" ListSection row in SQLite.
    let sections = store.list_sections(Some(list.id)).unwrap();
    assert!(sections.is_empty(), "switching to Kanban must not auto-create a real section");
    assert_eq!(store.task(t_open.id).unwrap().unwrap().section_id, None);
    assert_eq!(store.task(t_done.id).unwrap().unwrap().section_id, None);

    // Add a real section and move t_done into it: unsectioned tasks stay in the virtual
    // "Not Sectioned" column, and no separate rightmost Completed column is created.
    let sec2 = store.add_list_section(Some(list.id), "Review").unwrap();
    store.set_section(t_done.id, Some(sec2.id)).unwrap();
    cx.update(|_, cx| view.update(cx, |view, cx| view.reload(cx)));
    cx.run_until_parked();

    cx.update(|_, cx| {
        let v = view.read(cx);
        let cols = v.board_columns(i18n::t(cx), cx);
        assert_eq!(cols.len(), 2, "virtual Not Sectioned + real Review, no separate Completed column");
        assert_eq!(cols[0].key, "sec:none");
        assert_eq!(cols[0].title, "Not Sectioned");
        assert_eq!(cols[0].open_count(), 2);
        assert_eq!(cols[0].pinned_cards.len(), 1);
        assert_eq!(cols[0].open_cards.len(), 1);
        assert_eq!(cols[0].open_cards[0].1.len(), 1, "completed subtask stays nested inside its open parent card");
        assert!(cols[0].completed_cards.is_empty());

        assert_eq!(cols[1].title, "Review");
        assert_eq!(cols[1].open_count(), 0);
        assert_eq!(cols[1].completed_cards.len(), 1, "completed task stays inside its own section column");
        assert_eq!(cols[1].completed_cards[0].0.id, t_done.id);
    });
    assert!(cx.debug_bounds("kanban-header-1-count-0").is_some(), "section headers count only open cards");

    // Switching back to List view renders "Not Sectioned" at most once (never duplicated).
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_layout(false, false, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        let rows = v.rows(i18n::t(cx), cx);
        let not_sectioned_headers = rows
            .iter()
            .filter(|r| matches!(r, Row::Day { label, .. } if label == "Not Sectioned"))
            .count();
        assert_eq!(not_sectioned_headers, 1, "List view must show Not Sectioned once, never duplicated");
    });

    // Moving all remaining open tasks into the real section hides the virtual Not Sectioned column in Kanban.
    store.set_section(t_open.id, Some(sec2.id)).unwrap();
    store.set_section(t_pinned.id, Some(sec2.id)).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.set_layout(true, false, cx);
            view.reload(cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        let cols = v.board_columns(i18n::t(cx), cx);
        assert_eq!(cols.len(), 1);
        assert_eq!(cols[0].title, "Review");
    });

    // Grouping by Priority keeps subtasks nested under their root task's priority column.
    cx.update(|window, cx| view.update(cx, |view, cx| view.set_sort(None, Some(GroupBy::Priority), window, cx)));
    cx.update(|_, cx| {
        let v = view.read(cx);
        let cols = v.board_columns(i18n::t(cx), cx);
        let high = cols.iter().find(|c| c.title == "High").expect("High priority column");
        assert_eq!(high.open_cards.len(), 1);
        assert_eq!(high.open_cards[0].0.id, t_open.id);
        assert_eq!(high.open_cards[0].1.len(), 1, "Low-priority subtask stays inside High-priority root card");
        assert!(!cols.iter().any(|c| c.title == "Low"), "subtask does not split into its own Low column");
    });
}

#[gpui::test]
fn workflow_completed_header_counts_and_folds_cards_without_a_second_heading(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let open = store.add_task("Open").unwrap();
    let first = store.add_task("Team planning").unwrap();
    let second = store.add_task("Send the invoice").unwrap();
    let child = store.add_task("Agenda").unwrap();
    store.link_parent(child.id, first.id).unwrap();
    for task in [&child, &first, &second] {
        store.set_completed(task.id, true).unwrap();
    }

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store, window, cx);
        view.set_view(View::Inbox, cx);
        view.set_layout(true, false, cx);
        view.toggle_kanban_workflow(cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    cx.run_until_parked();

    let header = cx.debug_bounds("kanban-header-2-count-2").expect("two completed cards, excluding subtasks");
    let [open_card, first_card, second_card] = [open.id, first.id, second.id]
        .map(|id| -> &'static str { format!("kanban-card-{id}").leak() });
    let open_top = cx.debug_bounds(open_card).unwrap().top();
    let first_top = cx.debug_bounds(first_card).unwrap().top();
    let second_top = cx.debug_bounds(second_card).unwrap().top();
    assert_eq!(first_top.min(second_top), open_top, "no extra Completed row above the cards");

    cx.simulate_click(header.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("kanban-header-2-count-2").is_some());
    assert!(cx.debug_bounds(first_card).is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).visible_task_ids(i18n::t(cx), cx), vec![open.id]));
    cx.simulate_click(header.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds(first_card).is_some());

    cx.update(|_, cx| view.update(cx, |v, cx| v.drop_on_column(second.id, DropTarget::Todo, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("kanban-header-0-count-2").is_some());
    assert!(cx.debug_bounds("kanban-header-2-count-1").is_some());
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle_view_flag("show_completed", true, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("kanban-header-2-count-0").is_some());
    assert!(cx.debug_bounds(first_card).is_none());
}

#[gpui::test]
fn tags_heading_centers_the_chevron_on_the_label(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    store.add_tag("work", None, None).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(960.)));
    let heading = cx.debug_bounds("tags-heading").unwrap();
    cx.simulate_mouse_move(heading.center(), None, Modifiers::default());
    for collapsed in [false, true] {
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).tags_collapsed, collapsed));
        let arrow = cx.debug_bounds("tags-fold").unwrap();
        let label = cx.debug_bounds("tags-label").unwrap();
        assert!((arrow.center().y - label.center().y).abs() <= px(0.5), "{arrow:?} vs {label:?}");
        assert!(arrow.right() <= label.left());
        cx.simulate_click(arrow.center(), Modifiers::default());
    }
}

#[gpui::test]
fn sidebar_drag_and_drop_reorders_smart_lists_sections_lists_folders_tags_and_filters(
    cx: &mut TestAppContext,
) {
    use fern_core::{
        FilterRules, SidebarSection, SmartFilter, SmartList,
    };
    use gpui::{Modifiers, MouseButton, point, size};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let l1 = store.create_list("Alpha").unwrap();
    let l2 = store.create_list("Beta").unwrap();
    let l3 = store.create_list("Gamma").unwrap();
    let task = store.add_task("Draggable task").unwrap();
    store.add_tag("work", None, None).unwrap();
    store.add_tag("home", None, None).unwrap();
    store.add_tag("errands", None, None).unwrap();
    let f1 = SmartFilter { id: Id::now_v7(), name: "Filter One".into(), rules: FilterRules::default() };
    let f2 = SmartFilter { id: Id::now_v7(), name: "Filter Two".into(), rules: FilterRules::default() };
    store.save_filter(&f1).unwrap();
    store.save_filter(&f2).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    // Tall window so smart lists, lists, tags, and filters are all visible without scrolling.
    cx.simulate_resize(size(px(1200.), px(1400.)));
    cx.run_until_parked();

    let drag = |cx: &mut gpui::VisualTestContext, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>| {
        let modifiers = Modifiers::default();
        cx.simulate_mouse_move(from, None, modifiers);
        cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
        cx.simulate_mouse_move(point(from.x + px(6.), from.y), Some(MouseButton::Left), modifiers);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), modifiers);
        cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
        cx.run_until_parked();
    };

    let bounds = |cx: &mut gpui::VisualTestContext, selector: String| {
        let selector: &'static str = selector.leak();
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}"))
    };

    // 1. Reorder top smart lists with live-sliding BEFORE MouseUp + monotonic 2px sweep.
    let today_b = bounds(cx, "lists-item-view-Today".into());
    let inbox_b = bounds(cx, "lists-item-view-Inbox".into());
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(today_b.center(), None, modifiers);
    cx.simulate_mouse_down(today_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(today_b.center().x + px(6.), today_b.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    let mut prev_pos = 2usize;
    let mut y = f32::from(today_b.center().y);
    let target_y = f32::from(inbox_b.top()) + 5.;
    while y > target_y {
        y = (y - 2.).max(target_y);
        cx.simulate_mouse_move(point(inbox_b.center().x, px(y)), Some(MouseButton::Left), modifiers);
        cx.run_until_parked();
        let cur_pos = cx.update(|_, cx| {
            view.read(cx).preferences.smart_list_order.iter().position(|&s| s == SmartList::Today).unwrap_or(2)
        });
        assert!(cur_pos <= prev_pos, "smart list drag must never oscillate: {cur_pos} > {prev_pos}");
        prev_pos = cur_pos;
    }
    // Assert Inbox physically slid down BEFORE MouseUp!
    let inbox_live = bounds(cx, "lists-item-view-Inbox".into());
    assert!(inbox_live.top() > inbox_b.top() + px(20.), "Inbox slid down live before MouseUp");
    cx.simulate_mouse_up(point(inbox_b.center().x, px(target_y)), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(store.preferences().unwrap().smart_list_order[0], SmartList::Today);
    assert_eq!(store.preferences().unwrap().smart_list_order[1], SmartList::Inbox);

    // 2. Reorder variable-height middle sections with 2px incremental sweep (zero jitter!).
    let filters_h = bounds(cx, "filters-heading".into());
    let lists_h = bounds(cx, "lists-heading".into());
    cx.simulate_mouse_move(filters_h.center(), None, modifiers);
    cx.simulate_mouse_down(filters_h.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(filters_h.center().x + px(6.), filters_h.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    let mut prev_sec_pos = 2usize;
    let mut y = f32::from(filters_h.center().y);
    let sec_target_y = f32::from(lists_h.top()) + 5.;
    while y > sec_target_y {
        y = (y - 4.).max(sec_target_y);
        cx.simulate_mouse_move(point(lists_h.center().x, px(y)), Some(MouseButton::Left), modifiers);
        cx.run_until_parked();
        let cur_pos = cx.update(|_, cx| {
            view.read(cx).preferences.sidebar_section_order.iter().position(|&s| s == SidebarSection::Filters).unwrap_or(2)
        });
        assert!(cur_pos <= prev_sec_pos, "section block drag must never oscillate: {cur_pos} > {prev_sec_pos}");
        prev_sec_pos = cur_pos;
    }
    let lists_h_live = bounds(cx, "lists-heading".into());
    assert!(lists_h_live.top() > lists_h.top() + px(20.), "Lists section slid down live before MouseUp");
    cx.simulate_mouse_up(point(lists_h.center().x, px(sec_target_y)), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(
        store.preferences().unwrap().sidebar_section_order,
        vec![SidebarSection::Filters, SidebarSection::Lists, SidebarSection::Tags]
    );

    // 3. Reorder filters (live-sliding before MouseUp).
    let f2_b = bounds(cx, format!("lists-item-filter-{}", f2.id));
    let f1_b = bounds(cx, format!("lists-item-filter-{}", f1.id));
    cx.simulate_mouse_move(f2_b.center(), None, modifiers);
    cx.simulate_mouse_down(f2_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(f2_b.center().x + px(6.), f2_b.center().y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(point(f1_b.center().x, f1_b.top() + px(5.)), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    assert!(bounds(cx, format!("lists-item-filter-{}", f1.id)).top() > f1_b.top() + px(20.));
    cx.simulate_mouse_up(point(f1_b.center().x, f1_b.top() + px(5.)), MouseButton::Left, modifiers);
    cx.run_until_parked();
    let filter_names: Vec<String> = store.filters().unwrap().into_iter().map(|f| f.name).collect();
    assert_eq!(filter_names, vec!["Filter Two", "Filter One"]);

    // 4a. Escape cancels an in-progress list drag and restores pre-drag order cleanly.
    let list_names = |s: &Store| -> Vec<String> { s.lists().unwrap().into_iter().map(|l| l.name).collect() };
    let l3_b = bounds(cx, format!("lists-item-list-{}", l3.id));
    let l1_b = bounds(cx, format!("lists-item-list-{}", l1.id));
    cx.simulate_mouse_move(l3_b.center(), None, modifiers);
    cx.simulate_mouse_down(l3_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(l3_b.center().x + px(6.), l3_b.center().y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(point(l1_b.center().x, l1_b.top() + px(4.)), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    assert!(bounds(cx, format!("lists-item-list-{}", l1.id)).top() > l1_b.top() + px(20.));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_mouse_up(point(l1_b.center().x, l1_b.top() + px(4.)), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(list_names(&store), vec!["Alpha", "Beta", "Gamma"]);

    // 4b. List 3-zone drag with 2px sweep: reorder Gamma before Alpha (zero oscillation!).
    let l3_b = bounds(cx, format!("lists-item-list-{}", l3.id));
    let l1_b = bounds(cx, format!("lists-item-list-{}", l1.id));
    cx.simulate_mouse_move(l3_b.center(), None, modifiers);
    cx.simulate_mouse_down(l3_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(l3_b.center().x + px(6.), l3_b.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    let mut prev_idx = 2usize;
    let mut y = f32::from(l3_b.center().y);
    let list_target_y = f32::from(l1_b.top()) + 4.;
    while y > list_target_y {
        y = (y - 2.).max(list_target_y);
        cx.simulate_mouse_move(point(l1_b.center().x, px(y)), Some(MouseButton::Left), modifiers);
        cx.run_until_parked();
        let cur_idx = cx.update(|_, cx| {
            view.read(cx).lists.iter().position(|l| l.id == l3.id).unwrap_or(2)
        });
        assert!(cur_idx <= prev_idx, "list drag must never oscillate: {cur_idx} > {prev_idx}");
        prev_idx = cur_idx;
    }
    cx.simulate_mouse_up(point(l1_b.center().x, px(list_target_y)), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(list_names(&store), vec!["Gamma", "Alpha", "Beta"]);

    // 5. Project middle-zone drag: hovering center of Alpha shifts Alpha by 0.0 px, highlights it,
    //    and releasing nests Beta directly under Alpha as a subproject.
    let l2_b = bounds(cx, format!("lists-item-list-{}", l2.id));
    let l1_b = bounds(cx, format!("lists-item-list-{}", l1.id));
    cx.simulate_mouse_move(l2_b.center(), None, modifiers);
    cx.simulate_mouse_down(l2_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(l2_b.center().x + px(6.), l2_b.center().y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(l1_b.center(), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    assert_eq!(bounds(cx, format!("lists-item-list-{}", l1.id)).top(), l1_b.top(), "highlighted row does not jump");
    cx.simulate_mouse_up(l1_b.center(), MouseButton::Left, modifiers);
    cx.run_until_parked();
    let nested: Vec<(String, Option<Id>)> = store.lists().unwrap().into_iter().map(|l| (l.name, l.parent_id)).collect();
    assert_eq!(
        nested,
        vec![
            ("Gamma".into(), None),
            ("Alpha".into(), None),
            ("Beta".into(), Some(l1.id)),
        ]
    );

    // 6. Parent project drag-reorder: drag Alpha (carrying its child Beta) above Gamma,
    //    and verify Alpha's own subtree cannot be targeted (tucked during drag + cycle-rejected in memory).
    let l1_b = bounds(cx, format!("lists-item-list-{}", l1.id));
    let l3_b = bounds(cx, format!("lists-item-list-{}", l3.id));
    drag(cx, l1_b.center(), point(l3_b.center().x, l3_b.top() + px(5.)));
    assert_eq!(list_names(&store), vec!["Alpha", "Beta", "Gamma"]);
    assert_eq!(store.lists().unwrap().iter().find(|l| l.id == l2.id).unwrap().parent_id, Some(l1.id));

    let mut lists_copy = store.lists().unwrap();
    assert!(
        !panel_dnd::move_project_relative_in_memory(&mut lists_copy, l1.id, l2.id, false, Some(l2.id)),
        "cycle move into own descendant must be rejected"
    );

    // 7. Collapse Alpha, hover dragged Gamma over its middle zone -> auto-expands,
    //    drop Gamma into Alpha, then nest Gamma deeper under Beta (depth 2).
    cx.update(|window, cx| {
        view.update(cx, |v, cx| v.panel_event(lists_panel::PanelEvent::ToggleFolder(l1.id), window, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).collapsed_folders.contains(&l1.id)));
    let l3_b = bounds(cx, format!("lists-item-list-{}", l3.id));
    let l1_b = bounds(cx, format!("lists-item-list-{}", l1.id));
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(l3_b.center(), None, modifiers);
    cx.simulate_mouse_down(l3_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(l3_b.center().x + px(6.), l3_b.center().y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(l1_b.center(), Some(MouseButton::Left), modifiers);
    cx.background_executor.advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!view.read(cx).collapsed_folders.contains(&l1.id), "project auto-expanded on drag hover"));
    let l1_b = bounds(cx, format!("lists-item-list-{}", l1.id));
    cx.simulate_mouse_up(l1_b.center(), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(store.lists().unwrap().iter().find(|l| l.id == l3.id).unwrap().parent_id, Some(l1.id));

    let l3_b = bounds(cx, format!("lists-item-list-{}", l3.id));
    let l2_b = bounds(cx, format!("lists-item-list-{}", l2.id));
    drag(cx, l3_b.center(), l2_b.center());
    assert_eq!(store.lists().unwrap().iter().find(|l| l.id == l3.id).unwrap().parent_id, Some(l2.id));

    // 8. Tag drag: nest `errands` into `work` (middle zone), then drag parent `work` after `home`.
    let errands_b = bounds(cx, "lists-item-tag-errands".into());
    let work_b = bounds(cx, "lists-item-tag-work".into());
    drag(cx, errands_b.center(), work_b.center());
    assert_eq!(
        store.tags().unwrap().into_iter().find(|t| t.name == "errands").unwrap().parent.as_deref(),
        Some("work")
    );

    let work_b = bounds(cx, "lists-item-tag-work".into());
    let home_b = bounds(cx, "lists-item-tag-home".into());
    drag(cx, work_b.center(), point(home_b.center().x, home_b.bottom() - px(5.)));
    let top_tags: Vec<String> = store.tags().unwrap().into_iter().filter(|t| t.parent.is_none()).map(|t| t.name).collect();
    assert_eq!(top_tags, vec!["home", "work"]);

    // 9. Promote sub-tag `errands` to top-level by dropping on Tags heading.
    let errands_b = bounds(cx, "lists-item-tag-errands".into());
    let tags_h = bounds(cx, "tags-heading".into());
    drag(cx, errands_b.center(), tags_h.center());
    let top_tags: Vec<String> = store.tags().unwrap().into_iter().filter(|t| t.parent.is_none()).map(|t| t.name).collect();
    assert_eq!(top_tags, vec!["errands", "home", "work"]);

    // 10. Existing task drop onto a list still works cleanly.
    assert_eq!(store.task(task.id).unwrap().unwrap().list_id, None);
    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.drop_on_view(View::List(l1.id), task.id, cx));
    });
    assert_eq!(store.task(task.id).unwrap().unwrap().list_id, Some(l1.id));
}

#[gpui::test]
fn nested_tasks_drag_unnest_unlink_and_toggle_all(cx: &mut TestAppContext) {
    use gpui::{Modifiers, point, size};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let parent = store.add_task("Parent").unwrap();
    let child = store.add_subtask(parent.id, "Child").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1100.), px(700.)));
    cx.run_until_parked();

    let bounds = |cx: &mut gpui::VisualTestContext, selector: String| {
        let selector: &'static str = selector.leak();
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}"))
    };
    let drag = |cx: &mut gpui::VisualTestContext, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>| {
        let modifiers = Modifiers::default();
        cx.simulate_mouse_move(from, None, modifiers);
        cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
        let step = if to.x < from.x { -6. } else { 6. };
        cx.simulate_mouse_move(point(from.x + px(step), from.y), Some(MouseButton::Left), modifiers);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), modifiers);
        cx.run_until_parked();
        cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
        cx.run_until_parked();
    };
    let visible_ids = |cx: &mut gpui::VisualTestContext| -> Vec<Id> {
        cx.update(|_, cx| view.read(cx).visible_task_ids(i18n::t(cx), cx))
    };

    // 1. Two-task list: drag Child left by grabbing directly on its title text -> unnested without opening title edit.
    let child_title_b = bounds(cx, format!("task-title-{}", child.id));
    let grab_title = child_title_b.center();
    drag(cx, grab_title, point(grab_title.x - px(48.), grab_title.y));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "drag left from title unnests child");
    cx.update(|_, cx| assert!(view.read(cx).title_edit.is_none(), "dragging title does not enter inline edit"));
    assert_eq!(visible_ids(cx), vec![parent.id, child.id]);

    // 2. Drag Child right on its own row -> nests back under Parent.
    let child_b = bounds(cx, format!("task-row-{}", child.id));
    let grab = point(child_b.left() + px(160.), child_b.center().y);
    drag(cx, grab, point(grab.x + px(48.), grab.y));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, Some(parent.id), "drag right nests child");

    // 3. Drag Child down into empty whitespace below the list -> unnested at bottom.
    let child_b = bounds(cx, format!("task-row-{}", child.id));
    let grab = point(child_b.left() + px(160.), child_b.center().y);
    drag(cx, grab, point(grab.x, child_b.bottom() + px(80.)));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "drag below list unnests child");

    // 4. Drag Child onto bottom half of Parent moved right -> nests; then above Parent -> unnested first.
    let child_b = bounds(cx, format!("task-row-{}", child.id));
    let parent_b = bounds(cx, format!("task-row-{}", parent.id));
    let grab = point(child_b.left() + px(160.), child_b.center().y);
    drag(cx, grab, point(grab.x + px(48.), parent_b.bottom() - px(6.)));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, Some(parent.id));

    let child_b = bounds(cx, format!("task-row-{}", child.id));
    let parent_b = bounds(cx, format!("task-row-{}", parent.id));
    let grab = point(child_b.left() + px(160.), child_b.center().y);
    drag(cx, grab, point(grab.x, parent_b.top() + px(6.)));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "drag above parent unnests");
    assert_eq!(visible_ids(cx), vec![child.id, parent.id], "moved before parent");

    // 5. Unlink parent via TaskDetail parent breadcrumb X button.
    store.link_parent(child.id, parent.id).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| { v.reload(cx); v.select(child.id, cx); }));
    cx.run_until_parked();
    let unlink_b = bounds(cx, "detail-unlink-parent".into());
    cx.simulate_click(unlink_b.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "breadcrumb unlink clears parent");

    // 6. Unlink parent via Link Parent popover X button.
    store.link_parent(child.id, parent.id).unwrap();
    cx.update(|window, cx| view.update(cx, |v, cx| {
        v.reload(cx);
        v.start_detail(child.id, "link-parent", window, cx);
    }));
    cx.run_until_parked();
    let pop_unlink_b = bounds(cx, "link-parent-unlink".into());
    cx.simulate_click(pop_unlink_b.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "popover unlink clears parent");

    // 7. Unlink subtask from Parent's subtask list in TaskDetail.
    store.link_parent(child.id, parent.id).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| { v.reload(cx); v.select(parent.id, cx); }));
    cx.run_until_parked();
    let sub_unlink_b = bounds(cx, format!("subtask-unlink-{}", child.id));
    cx.simulate_click(sub_unlink_b.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "subtask list unlink clears parent");

    // 8. ToggleAllSubtasks collapses and re-expands all parents.
    store.link_parent(child.id, parent.id).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    cx.run_until_parked();
    assert_eq!(visible_ids(cx), vec![parent.id, child.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle_all_subtasks_now(cx)));
    cx.run_until_parked();
    assert_eq!(visible_ids(cx), vec![parent.id], "all subtasks collapsed");
    cx.update(|_, cx| view.update(cx, |v, cx| v.toggle_all_subtasks_now(cx)));
    cx.run_until_parked();
    assert_eq!(visible_ids(cx), vec![parent.id, child.id], "all subtasks expanded again");

    // 9. Kanban: dragging a subtask row out of its parent card unnests it.
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_layout(true, false, cx)));
    cx.run_until_parked();
    let sub_card_b = bounds(cx, format!("card-sub-{}", child.id));
    // Drag the subtask above its own parent card to unnest it.
    drag(cx, sub_card_b.center(), point(sub_card_b.left() + px(24.), sub_card_b.top() - px(24.)));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "kanban subtask drag unnests child");
}

#[gpui::test]
fn kanban_folds_survive_reopen_without_leaking_to_lists_boards_or_sync(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("folds.db");
    let store = Rc::new(Store::open(&path).unwrap());
    let list = store.create_list("Board").unwrap().id;
    let parent = store.add_task("Parent").unwrap().id;
    store.set_list(parent, Some(list)).unwrap();
    let child = store.add_subtask(parent, "Child").unwrap().id;
    let other = store.add_task("Other").unwrap().id;
    store.set_list(other, Some(list)).unwrap();
    let sibling = store.add_subtask(other, "Visible").unwrap().id;
    let (_, cursor) = store.changes_since(0).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, window) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(list), cx);
        view.set_layout(true, false, cx);
        view
    });
    window.simulate_resize(gpui::size(px(1240.), px(860.)));
    window.run_until_parked();
    let chevron = window.debug_bounds(format!("card-fold-{parent}").leak()).unwrap();
    window.simulate_click(chevron.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| view.update(cx, |v, cx| {
        assert!(!v.visible_task_ids(i18n::t(cx), cx).contains(&child));
        assert!(v.visible_task_ids(i18n::t(cx), cx).contains(&sibling));
        v.toggle_kanban_subsection("sec:none:completed", cx);
        v.set_layout(false, false, cx);
        assert!(!v.task_is_folded(parent));
        v.set_view(View::All, cx);
        v.set_layout(true, false, cx);
        assert!(!v.task_is_folded(parent));
        assert!(v.kanban.folded_sub.is_empty());
        v.set_view(View::List(list), cx);
        v.set_layout(true, false, cx);
        assert!(v.task_is_folded(parent));
        // An automatic reveal during drag must not be persisted on the next manual fold.
        v.kanban.revealed.insert(parent);
        v.toggle_task_collapsed(other, cx);
        v.toggle_task_collapsed(other, cx);
        assert!(!v.task_is_folded(parent));
    }));
    let reopened = Rc::new(Store::open(&path).unwrap());
    let (fresh, window) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(reopened.clone(), window, cx);
        v.set_view(View::List(list), cx);
        v
    });
    window.update(|_, cx| fresh.update(cx, |v, cx| {
        assert!(v.task_is_folded(parent));
        assert!(!v.task_is_folded(other));
        assert!(v.kanban.folded_sub.contains("sec:none:completed"));
        v.toggle_all_subtasks_now(cx);
        assert!(v.task_is_folded(parent) && v.task_is_folded(other));
        v.toggle_all_subtasks_now(cx);
        assert!(!v.task_is_folded(parent) && !v.task_is_folded(other));
        v.toggle_kanban_subsection("sec:none:completed", cx);
        assert!(reopened.setting(&format!("kanban:folds:list:{list}")).unwrap().is_none());
    }));
    assert!(reopened.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn kanban_nested_tasks_drag_nest_outdent_reorder_and_cross_column(cx: &mut TestAppContext) {
    use gpui::{Modifiers, point, size};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Board").unwrap();
    let sec1 = store.add_list_section(Some(list.id), "Todo").unwrap();
    let sec2 = store.add_list_section(Some(list.id), "Doing").unwrap();
    let parent = store.add_task("Parent").unwrap();
    let child = store.add_subtask(parent.id, "Child").unwrap();
    let sibling = store.add_task("Sibling").unwrap();
    let other = store.add_task("Other").unwrap();
    for t in [&parent, &child, &sibling, &other] {
        store.set_list(t.id, Some(list.id)).unwrap();
    }
    store.set_section(parent.id, Some(sec1.id)).unwrap();
    store.set_section(sibling.id, Some(sec1.id)).unwrap();
    store.set_section(other.id, Some(sec2.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(list.id), cx);
        view.set_layout(true, false, cx);
        view
    });
    cx.simulate_resize(size(px(1100.), px(700.)));
    cx.run_until_parked();

    let bounds = |cx: &mut gpui::VisualTestContext, selector: String| {
        let selector: &'static str = selector.leak();
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}"))
    };
    let drag = |cx: &mut gpui::VisualTestContext, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>| {
        let modifiers = Modifiers::default();
        cx.simulate_mouse_move(from, None, modifiers);
        cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
        let step = if to.x < from.x { -6. } else { 6. };
        cx.simulate_mouse_move(point(from.x + px(step), from.y), Some(MouseButton::Left), modifiers);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), modifiers);
        cx.run_until_parked();
        cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
        cx.run_until_parked();
    };
    let visible_ids = |cx: &mut gpui::VisualTestContext| -> Vec<Id> {
        cx.update(|_, cx| view.read(cx).visible_task_ids(i18n::t(cx), cx))
    };

    // 1. Nest Sibling under Child (depth 2) by dragging right onto Child's bottom half.
    let sib_b = bounds(cx, format!("kanban-card-{}", sibling.id));
    let child_b = bounds(cx, format!("card-sub-{}", child.id));
    drag(cx, sib_b.center(), point(sib_b.center().x + px(56.), child_b.bottom() - px(6.)));
    assert_eq!(store.task(sibling.id).unwrap().unwrap().parent_id, Some(child.id), "nests at depth 2 under child");
    assert_eq!(visible_ids(cx), vec![parent.id, child.id, sibling.id, other.id]);

    // 2. Per-level collapse: collapsing Child hides Sibling while keeping Child visible.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle_task_collapsed(child.id, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(visible_ids(cx), vec![parent.id, child.id, other.id], "collapsing depth-1 parent hides depth-2 child");
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle_task_collapsed(child.id, cx);
        });
    });
    cx.run_until_parked();

    // 3. Outdent Sibling from depth 2 -> depth 1 (sibling of Child under Parent) by dragging left 24 px.
    let sib_b = bounds(cx, format!("card-sub-{}", sibling.id));
    drag(cx, sib_b.center(), point(sib_b.center().x - px(24.), sib_b.center().y));
    assert_eq!(store.task(sibling.id).unwrap().unwrap().parent_id, Some(parent.id), "outdents depth 2 -> depth 1");

    // 4. Reorder subtasks within Parent: drag Sibling onto top half of Child -> [Parent, Sibling, Child].
    let sib_b = bounds(cx, format!("card-sub-{}", sibling.id));
    let child_b = bounds(cx, format!("card-sub-{}", child.id));
    drag(cx, sib_b.center(), point(sib_b.center().x, child_b.top() + px(6.)));
    assert_eq!(store.task(sibling.id).unwrap().unwrap().parent_id, Some(parent.id), "stays under same parent");
    assert_eq!(visible_ids(cx), vec![parent.id, sibling.id, child.id, other.id], "reordered subtasks within card");

    // 5. Drag Child into empty space below column 0 -> unnests to root at bottom of column 0.
    let child_b = bounds(cx, format!("card-sub-{}", child.id));
    drag(cx, child_b.center(), point(child_b.center().x, child_b.bottom() + px(90.)));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, None, "drag below column unnests child");
    assert_eq!(store.task(child.id).unwrap().unwrap().section_id, Some(sec1.id), "stays in same section");

    // 6. Cross-column drag of a subtask (Sibling) onto column 1: unlinks from Parent and moves to sec2.
    let sib_b = bounds(cx, format!("card-sub-{}", sibling.id));
    let col1_b = bounds(cx, "kanban-column-1".into());
    drag(cx, sib_b.center(), point(col1_b.center().x, col1_b.top() + px(80.)));
    let sib_after = store.task(sibling.id).unwrap().unwrap();
    assert_eq!(sib_after.parent_id, None, "cross-column subtask drag unlinks from old parent");
    assert_eq!(sib_after.section_id, Some(sec2.id), "cross-column subtask drag moves to target section");

    // 7. Re-nest Child under Parent, then drag Parent across to column 1 -> Parent AND Child move together!
    store.link_parent(child.id, parent.id).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    cx.run_until_parked();
    let parent_b = bounds(cx, format!("kanban-card-{}", parent.id));
    let col1_b = bounds(cx, "kanban-column-1".into());
    drag(cx, parent_b.center(), point(col1_b.center().x, col1_b.top() + px(80.)));
    assert_eq!(store.task(parent.id).unwrap().unwrap().section_id, Some(sec2.id));
    assert_eq!(store.task(child.id).unwrap().unwrap().parent_id, Some(parent.id), "subtree stays attached");
    assert_eq!(store.task(child.id).unwrap().unwrap().section_id, Some(sec2.id), "subtask moves with parent");
}

fn scrollable_task_list(
    cx: &mut TestAppContext,
    store: Rc<Store>,
) -> (Entity<TodoView>, &mut gpui::VisualTestContext, Vec<Id>) {
    let ids = (0..32).map(|i| store.add_task_at(&format!("Task {i}"), false).unwrap().id).collect();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
    cx.simulate_resize(gpui::size(px(1280.), px(520.)));
    (view, cx, ids)
}

#[gpui::test]
fn wheel_lines_ease_once_while_precise_pixels_and_reduced_motion_are_immediate(cx: &mut TestAppContext) {
    let (view, cx, ids) = scrollable_task_list(cx, Rc::new(Store::open_in_memory().unwrap()));
    let row: &'static str = format!("task-row-{}", ids[3]).leak();
    let bounds = cx.debug_bounds(row).unwrap();
    let position = bounds.center();
    let event = |delta| gpui::ScrollWheelEvent {
        position,
        delta,
        modifiers: Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
    };
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.simulate_event(event(gpui::ScrollDelta::Lines(point(0., -3.))));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds(row).unwrap().top(), bounds.top());
    cx.executor().advance_clock(ui::motion::FAST / 2);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let halfway = bounds.top() - cx.debug_bounds(row).unwrap().top();
    assert!(halfway > px(0.) && halfway < px(60.), "halfway {halfway:?}");
    cx.executor().advance_clock(ui::motion::FAST);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert_eq!(bounds.top() - cx.debug_bounds(row).unwrap().top(), px(60.));
    cx.simulate_event(event(gpui::ScrollDelta::Pixels(point(px(0.), px(-7.)))));
    cx.run_until_parked();
    assert_eq!(bounds.top() - cx.debug_bounds(row).unwrap().top(), px(67.));
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.simulate_event(event(gpui::ScrollDelta::Lines(point(0., -1.))));
    cx.run_until_parked();
    assert!(bounds.top() - cx.debug_bounds(row).unwrap().top() > px(67.));
    cx.update(|_, cx| assert!(view.read(cx).list_state.logical_scroll_top().item_ix > 0));
}

#[gpui::test]
fn task_list_scroll_stays_at_the_bottom_after_context_menu_delete(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    // Inbox shows a Tasks count when there's a second section. All uses a list header.
    let note = store.add_task("Note").unwrap();
    store.set_kind(note.id, Kind::Note).unwrap();
    store.set_setting("group:all", GroupBy::List.key()).unwrap();
    let (view, cx, mut ids) = scrollable_task_list(cx, store.clone());
    for target in [View::Inbox, View::All] {
        let id = ids.pop().unwrap();
        cx.update(|_, cx| view.update(cx, |v, cx| v.set_view(target.clone(), cx)));
        cx.run_until_parked();
        cx.update(|_, cx| view.update(cx, |v, cx| {
            v.list_state.scroll_to_end();
            cx.notify();
        }));
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| view.read(cx).list_state.is_scrolled_to_end()), Some(true));
        let row = cx.debug_bounds(format!("task-row-{id}").leak()).unwrap();
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::default());
        cx.update(|window, cx| view.update(cx, |v, cx| {
            v.context_action(task_menu::MenuAction::Delete, window, cx);
        }));
        cx.run_until_parked();
        assert!(store.task(id).unwrap().unwrap().is_deleted());
        assert_eq!(cx.update(|_, cx| view.read(cx).list_state.is_scrolled_to_end()), Some(true), "{target:?}");
    }
}

#[gpui::test]
fn task_list_scroll_keeps_a_partial_row_across_batch_delete(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx, ids) = scrollable_task_list(cx, store.clone());
    cx.update(|_, cx| view.update(cx, |v, cx| {
        v.list_state.scroll_to(gpui::ListOffset { item_ix: 12, offset_in_item: px(13.) });
        cx.notify();
    }));
    cx.run_until_parked();
    let selector: &'static str = format!("task-row-{}", ids[12]).leak();
    let before = cx.debug_bounds(selector).unwrap().top();
    cx.update(|_, cx| view.update(cx, |v, cx| {
        v.multi_selected.extend([ids[3], ids[16]]);
        v.run_batch(true, cx, |store, ids| store.batch_delete(ids));
    }));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds(selector).unwrap().top(), before);
    assert!(store.task(ids[3]).unwrap().unwrap().is_deleted());
    assert!(store.task(ids[16]).unwrap().unwrap().is_deleted());

    // Removing the partially visible row itself should expose its successor.
    cx.update(|_, cx| view.update(cx, |v, cx| v.delete(ids[12], cx)));
    cx.run_until_parked();
    let next = cx.debug_bounds(format!("task-row-{}", ids[13]).leak()).unwrap();
    assert_eq!(next.top(), cx.update(|_, cx| view.read(cx).list_state.viewport_bounds().top()));
}

#[gpui::test]
fn task_list_scroll_survives_section_headers_disappearing_and_returning(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let note = store.add_task("Only note").unwrap();
    store.set_kind(note.id, Kind::Note).unwrap();
    let (view, cx, ids) = scrollable_task_list(cx, store.clone());
    cx.update(|_, cx| view.update(cx, |v, cx| {
        // The Tasks header occupies the first row.
        v.list_state.scroll_to(gpui::ListOffset { item_ix: 13, offset_in_item: px(13.) });
        cx.notify();
    }));
    cx.run_until_parked();
    let selector: &'static str = format!("task-row-{}", ids[12]).leak();
    let before = cx.debug_bounds(selector).unwrap().top();
    cx.update(|_, cx| view.update(cx, |v, cx| v.delete(note.id, cx)));
    cx.run_until_parked();
    assert!(store.task(note.id).unwrap().unwrap().is_deleted());
    assert_eq!(cx.debug_bounds(selector).unwrap().top(), before);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_undo(cx)));
    cx.run_until_parked();
    assert!(!store.task(note.id).unwrap().unwrap().is_deleted());
    assert_eq!(cx.debug_bounds(selector).unwrap().top(), before);
}

#[gpui::test]
fn task_list_scrollbar_scrolls_and_lists_resize_edge_stays_unobstructed(cx: &mut TestAppContext) {
    use gpui::{Modifiers, point, size};

    let store = Rc::new(Store::open_in_memory().unwrap());
    for i in 0..30 {
        store.add_task(&format!("Task {i:02}")).unwrap();
    }
    for i in 0..25 {
        store.create_list(&format!("List {i:02}")).unwrap();
    }

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1100.), px(520.)));
    cx.run_until_parked();

    let (first_id, last_id) = cx.update(|_, cx| {
        let entries = &view.read(cx).list_entries;
        let mut ids = entries.iter().filter_map(|e| match e {
            ListEntry::Row(Row::Task { task, .. }) => Some(task.id),
            _ => None,
        });
        let first = ids.next().expect("at least one task row");
        let last = ids.next_back().expect("multiple task rows");
        (first, last)
    });
    let first_sel: &'static str = format!("task-row-{first_id}").leak();
    let last_sel: &'static str = format!("task-row-{last_id}").leak();
    assert!(cx.debug_bounds(first_sel).is_some());
    assert!(cx.debug_bounds(last_sel).is_none());

    let viewport = cx.update(|_, cx| view.read(cx).list_state.viewport_bounds());
    let bar_bottom = point(viewport.right() - px(6.), viewport.bottom() - px(8.));
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(bar_bottom, None, modifiers);
    cx.simulate_click(bar_bottom, modifiers);
    assert!(
        cx.debug_bounds(last_sel).is_some(),
        "last task row should become visible after clicking task list scrollbar bottom"
    );

    let bar_top = point(bar_bottom.x, viewport.top() - px(10.));
    cx.simulate_mouse_down(bar_bottom, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(bar_top, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(bar_top, MouseButton::Left, modifiers);
    assert!(
        cx.debug_bounds(first_sel).is_some(),
        "first task row should be visible again after dragging scrollbar to top"
    );

    // Verify lists_panel rows stay clear of the inset scrollbar thumb (8..14 px from the inner right edge)
    // and lists-resize at the right 6 px edge stays unobstructed.
    let initial_lists_y = cx.update(|_, cx| view.read(cx).panel_dnd.lists_scroll.offset().y);
    let lists_bounds = cx.debug_bounds("lists-column").unwrap();
    let inbox_bounds = cx.debug_bounds("lists-item-view-Inbox").unwrap();
    assert!(
        inbox_bounds.right() <= lists_bounds.right() - px(16.),
        "sidebar rows must not extend under the inset scrollbar thumb: row right {:?}, panel right {:?}",
        inbox_bounds.right(),
        lists_bounds.right()
    );
    let lists_bar = point(lists_bounds.right() - px(10.), lists_bounds.top() + px(240.));
    cx.simulate_mouse_move(lists_bar, None, modifiers);
    cx.simulate_click(lists_bar, modifiers);
    let scrolled_lists_y = cx.update(|_, cx| view.read(cx).panel_dnd.lists_scroll.offset().y);
    assert!(
        scrolled_lists_y < initial_lists_y,
        "lists-panel scrollbar should scroll when clicked inside inset track: {initial_lists_y:?} -> {scrolled_lists_y:?}"
    );

    let initial_width = cx.update(|_, cx| view.read(cx).lists_width);
    let resize_start = point(lists_bounds.right() - px(3.), lists_bounds.top() + px(140.));
    cx.simulate_mouse_move(resize_start, None, modifiers);
    cx.simulate_mouse_down(resize_start, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(
        point(resize_start.x + px(6.), resize_start.y),
        Some(MouseButton::Left),
        modifiers,
    );
    cx.simulate_mouse_move(
        point(resize_start.x + px(40.), resize_start.y),
        Some(MouseButton::Left),
        modifiers,
    );
    cx.simulate_mouse_up(
        point(resize_start.x + px(40.), resize_start.y),
        MouseButton::Left,
        modifiers,
    );
    cx.run_until_parked();
    let resized_width = cx.update(|_, cx| view.read(cx).lists_width);
    assert!(
        resized_width > initial_width + 20.,
        "lists-resize should remain unobstructed at the right 6 px edge: {initial_width:?} -> {resized_width:?}"
    );
}

#[gpui::test]
fn multi_select_and_batch_edit_actions(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let t1 = store.add_task("First task").unwrap();
    let t2 = store.add_task("Second task").unwrap();
    let t3 = store.add_task("Third task").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1300.), px(720.)));
    cx.run_until_parked();

    // Select all visible tasks via SelectAllTasks action -> opens batch edit panel.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| window.focus(&v.list_focus, cx));
        window.dispatch_action(Box::new(SelectAllTasks), cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).selected_task_ids().len(), 3));
    assert!(cx.debug_bounds("batch-edit-panel").is_some());

    // Escape clears multi-selection.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!view.read(cx).is_multi_selecting()));
    assert!(cx.debug_bounds("batch-edit-panel").is_none());

    // Shift+Click from first row to second row selects only those two tasks.
    let s1: &'static str = Box::leak(format!("task-row-{}", t1.id).into_boxed_str());
    let s2: &'static str = Box::leak(format!("task-row-{}", t2.id).into_boxed_str());
    let r1 = cx.debug_bounds(s1).unwrap();
    let r2 = cx.debug_bounds(s2).unwrap();
    let no_mod = Modifiers::default();
    let shift = Modifiers { shift: true, ..Default::default() };
    cx.simulate_click(point(r1.right() - px(60.), r1.center().y), no_mod);
    cx.simulate_click(point(r2.right() - px(60.), r2.center().y), shift);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ids = view.read(cx).selected_task_ids();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&t1.id) && ids.contains(&t2.id));
    });
    assert!(cx.debug_bounds("batch-edit-panel").is_some());

    // Batch set high priority, in-progress, and complete on the two selected tasks.
    let prio_high = cx.debug_bounds("batch-prio-high").unwrap().center();
    cx.simulate_click(prio_high, no_mod);
    cx.run_until_parked();
    let in_prog = cx.debug_bounds("batch-in-progress").unwrap().center();
    cx.simulate_click(in_prog, no_mod);
    cx.run_until_parked();

    assert_eq!(store.task(t1.id).unwrap().unwrap().priority, Priority::High);
    assert_eq!(store.task(t2.id).unwrap().unwrap().priority, Priority::High);
    assert_eq!(store.task(t3.id).unwrap().unwrap().priority, Priority::None);
    assert!(store.task(t1.id).unwrap().unwrap().is_in_progress());
    assert!(store.task(t2.id).unwrap().unwrap().is_in_progress());
    assert!(!store.task(t3.id).unwrap().unwrap().is_in_progress());

    let batch_done = cx.debug_bounds("batch-complete").unwrap().center();
    cx.simulate_click(batch_done, no_mod);
    cx.run_until_parked();
    assert!(store.task(t1.id).unwrap().unwrap().is_completed());
    assert!(store.task(t2.id).unwrap().unwrap().is_completed());
    assert!(!store.task(t3.id).unwrap().unwrap().is_completed());

    // Clear selection restores single-task detail view.
    let clear = cx.debug_bounds("batch-clear").unwrap().center();
    cx.simulate_click(clear, no_mod);
    cx.run_until_parked();
    assert!(cx.debug_bounds("batch-edit-panel").is_none());
}

#[gpui::test]
fn workflow_kanban_partitions_and_transitions_task_status(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let t_todo = store.add_task("Backlog task").unwrap();
    let t_prog = store.add_task("Active work").unwrap();
    store.set_in_progress(t_prog.id, true).unwrap();
    let t_done = store.add_task("Finished").unwrap();
    store.set_completed(t_done.id, true).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    view.update(cx, |v, cx| {
        v.set_layout(true, false, cx);
        v.toggle_kanban_workflow(cx);
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let cols = view.read(cx).board_columns(&i18n::EN, cx);
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].key, "workflow:todo");
        assert_eq!(cols[0].open_cards.iter().map(|(t, _)| t.id).collect::<Vec<_>>(), vec![t_todo.id]);
        assert_eq!(cols[1].key, "workflow:in_progress");
        assert_eq!(cols[1].open_cards.iter().map(|(t, _)| t.id).collect::<Vec<_>>(), vec![t_prog.id]);
        assert_eq!(cols[2].key, "workflow:completed");
        assert_eq!(cols[2].completed_cards.iter().map(|(t, _)| t.id).collect::<Vec<_>>(), vec![t_done.id]);
    });

    // Drop Backlog task onto In Progress, then Completed, then back to To Do.
    view.update(cx, |v, cx| v.drop_on_column(t_todo.id, DropTarget::InProgress, cx));
    assert!(store.task(t_todo.id).unwrap().unwrap().is_in_progress());
    view.update(cx, |v, cx| v.drop_on_column(t_todo.id, DropTarget::Complete, cx));
    assert!(store.task(t_todo.id).unwrap().unwrap().is_completed());
    view.update(cx, |v, cx| v.drop_on_column(t_todo.id, DropTarget::Todo, cx));
    let reopened = store.task(t_todo.id).unwrap().unwrap();
    assert!(!reopened.is_completed() && !reopened.is_in_progress());
}

#[gpui::test]
fn timeline_resize_weekends_and_secondary_timezone(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = TodoView::today();
    let t = store.add_task("Timeline Bar").unwrap();
    store.set_due(t.id, Some(day), chrono::NaiveTime::from_hms_opt(10, 0, 0)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    view.update(cx, |v, cx| {
        v.set_layout(false, true, cx);
        v.set_timeline_color_by(ColorBy::Priority, cx);
        v.set_timeline_secondary_tz(Some("UTC".into()), cx);
        v.toggle_timeline_weekends(cx);
    });
    cx.run_until_parked();

    let target_end = day + Duration::days(3);
    let target_start = day - Duration::days(1);
    view.update(cx, |v, cx| {
        assert!(!v.timeline.show_weekends);
        assert_eq!(v.timeline.color_by, ColorBy::Priority);
        assert_eq!(v.timeline.secondary_tz.as_deref(), Some("UTC"));
        v.resize_timeline_task(
            &ResizedTask { id: t.id, title: "Timeline Bar".into(), start: day, end: day, edge: ResizeEdge::End },
            target_end,
            cx,
        );
        v.resize_timeline_task(
            &ResizedTask { id: t.id, title: "Timeline Bar".into(), start: day, end: target_end, edge: ResizeEdge::Start },
            target_start,
            cx,
        );
    });
    let updated = store.task(t.id).unwrap().unwrap();
    assert_eq!(updated.due_date, Some(target_start));
    assert_eq!(updated.end_date, Some(target_end));
}

#[gpui::test]
fn empty_trash_requires_confirmation_before_purging(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Deleted item").unwrap();
    store.delete_task(task.id).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::Trash, window, cx)));
    cx.run_until_parked();

    let btn = cx.debug_bounds("empty-trash-button").unwrap().center();
    cx.simulate_click(btn, Modifiers::default());
    cx.run_until_parked();
    let modal_bounds = cx.debug_bounds("confirm-empty-trash-modal").unwrap();
    assert!(store.task(task.id).unwrap().is_some(), "trash must not purge before confirmation");

    // Click backdrop to dismiss (triggers ConfirmDialog::on_cancel).
    cx.simulate_click(gpui::point(px(10.), px(10.)), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-empty-trash-modal").is_none());
    assert!(store.task(task.id).unwrap().is_some());

    // Re-open and click the destructive confirm button at bottom-right of the 340px centered dialog.
    cx.simulate_click(btn, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-empty-trash-modal").is_some());
    let confirm = gpui::point(modal_bounds.center().x + px(110.), modal_bounds.center().y + px(42.));
    cx.simulate_click(confirm, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-empty-trash-modal").is_none());
    assert!(store.task(task.id).unwrap().is_none(), "confirming permanently purges trash");
}

#[gpui::test]
fn batch_add_multiline_paste_creates_multiple_tasks(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("Buy milk\nCall dentist\n\nSend report".into()));
        let input = view.read(cx).quick_add.input.clone();
        window.focus(&input.focus_handle(cx), cx);
        window.dispatch_action(Box::new(crate::text_input::Paste), cx);
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("batch-add-confirm").is_some(), "multi-line paste opens batch add modal");
    let confirm = cx.debug_bounds("batch-add-confirm").unwrap().center();
    cx.simulate_click(confirm, Modifiers::default());
    cx.run_until_parked();

    assert!(cx.debug_bounds("batch-add-confirm").is_none());
    let titles: Vec<String> = store.tasks().unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(titles.len(), 3);
    assert!(titles.contains(&"Buy milk".to_owned()));
    assert!(titles.contains(&"Call dentist".to_owned()));
    assert!(titles.contains(&"Send report".to_owned()));
}

#[gpui::test]
fn dismiss_transient_clears_timeline_tz_column_add_and_new_section(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            // 1. Timeline secondary timezone menu
            v.timeline.tz_menu = true;
            assert!(v.dismiss_transient(window, cx));
            assert!(!v.timeline.tz_menu);

            // 2. Kanban column quick-add input
            let col_input = cx.new(|cx| TextInput::new(crate::text_input::Mode::SingleLine, "Add", cx));
            window.focus(&col_input.focus_handle(cx), cx);
            v.kanban.column_add = Some(("sec:none".to_owned(), DropTarget::Section { list: None, section: None }, col_input));
            assert!(v.dismiss_transient(window, cx));
            assert!(v.kanban.column_add.is_none());
            assert!(v.list_focus.is_focused(window));

            // 3. Inline "Add Section" input
            let sec_input = cx.new(|cx| TextInput::new(crate::text_input::Mode::SingleLine, "Section", cx));
            window.focus(&sec_input.focus_handle(cx), cx);
            v.new_section = Some(sec_input);
            v.new_section_index = Some(1);
            assert!(v.dismiss_transient(window, cx));
            assert!(v.new_section.is_none());
            assert!(v.new_section_index.is_none());
            assert!(v.list_focus.is_focused(window));

            // 4. Clean state returns false
            assert!(!v.dismiss_transient(window, cx));
        });
    });
}

#[gpui::test]
fn kanban_scroll_handles_keyed_by_column_key_and_synced_outside_render(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Board").unwrap();
    let sec_a = store.add_list_section(Some(list.id), "Backlog").unwrap();
    let sec_b = store.add_list_section(Some(list.id), "Doing").unwrap();
    let t1 = store.add_task("Alpha").unwrap();
    store.set_list(t1.id, Some(list.id)).unwrap();
    store.set_section(t1.id, Some(sec_a.id)).unwrap();
    let t2 = store.add_task("Beta").unwrap();
    store.set_list(t2.id, Some(list.id)).unwrap();
    store.set_section(t2.id, Some(sec_b.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));

    let key_a = format!("sec:{}", sec_a.id);
    let key_b = format!("sec:{}", sec_b.id);

    // Enable kanban quick add and switch to kanban without rendering first —
    // reload() must eagerly populate both scroll handles and quick-add inputs by col.key.
    let handle_b_before = cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.select_view(View::List(list.id), window, cx);
            v.toggle_kanban_quick_add(cx);
            v.set_layout(true, false, cx);
            assert!(v.kanban.col_scrolls.contains_key(&key_a));
            assert!(v.kanban.col_scrolls.contains_key(&key_b));
            assert!(v.kanban.quick_adds.contains_key(&key_a));
            assert!(v.kanban.quick_adds.contains_key(&key_b));
            v.kanban.col_scrolls.get(&key_b).unwrap().clone()
        })
    });

    // Reorder sections so sec_b moves from index 1 to index 0.
    // Its scroll handle must stay bound to key_b rather than positional index.
    store.reorder_list_sections(Some(list.id), sec_b.id, sec_a.id).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            handle_b_before.set_offset(gpui::point(px(0.), px(-42.)));
            let handle_b_after = v.kanban.col_scrolls.get(&key_b).unwrap();
            assert_eq!(handle_b_after.offset(), gpui::point(px(0.), px(-42.)));
            assert_eq!(v.kanban.col_scrolls.get(&key_a).unwrap().offset(), gpui::point(px(0.), px(0.)));
        });
    });

    // Deleting sec_a prunes its scroll handle and quick-add input on reload.
    store.delete_list_section(sec_a.id).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            assert!(!v.kanban.col_scrolls.contains_key(&key_a));
            assert!(!v.kanban.quick_adds.contains_key(&key_a));
            assert!(v.kanban.col_scrolls.contains_key(&key_b));
        });
    });
}

#[gpui::test]
fn drag_to_completed_in_list_and_kanban_advances_repeating_task_with_undo(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = TodoView::today();
    let list = store.create_list("Recurring").unwrap();

    // Task 1: completed via sidebar drag to View::Completed
    let t1 = store.add_task("Daily standup").unwrap();
    store.set_list(t1.id, Some(list.id)).unwrap();
    store.set_due(t1.id, Some(today), None).unwrap();
    store.set_repeat(t1.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), today).unwrap();

    // Task 2: completed via Kanban drop onto DropTarget::Complete
    let t2 = store.add_task("Daily review").unwrap();
    store.set_list(t2.id, Some(list.id)).unwrap();
    store.set_due(t2.id, Some(today), None).unwrap();
    store.set_repeat(t2.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), today).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    // 1. Drag to sidebar Completed smart list
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.drop_on_view(View::Completed, t1.id, cx);
            assert!(
                matches!(v.undo, Some((crate::undo::UndoAction::ReopenRepeat { id, .. }, _, _)) if id == t1.id),
                "drop_on_view(Completed) must advance repeating task and offer ReopenRepeat undo"
            );
        });
    });
    let t1_after = store.task(t1.id).unwrap().unwrap();
    assert!(!t1_after.is_completed(), "repeating task should advance to next occurrence rather than stay completed");
    assert_eq!(t1_after.due_date, Some(today + Duration::days(1)));
    let completed_t1_copies: Vec<_> = store
        .tasks()
        .unwrap()
        .into_iter()
        .filter(|t| t.title == "Daily standup" && t.is_completed())
        .collect();
    assert_eq!(completed_t1_copies.len(), 1, "should spawn one completed copy for today's occurrence");

    // 2. Drag onto Kanban Completed column (DropTarget::Complete)
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.drop_on_column(t2.id, DropTarget::Complete, cx);
            assert!(
                matches!(v.undo, Some((crate::undo::UndoAction::ReopenRepeat { id, .. }, _, _)) if id == t2.id),
                "kanban drop onto Complete must advance repeating task and offer ReopenRepeat undo"
            );
        });
    });
    let t2_after = store.task(t2.id).unwrap().unwrap();
    assert!(!t2_after.is_completed(), "repeating task dropped on kanban Complete must advance");
    assert_eq!(t2_after.due_date, Some(today + Duration::days(1)));
    let completed_t2_copies: Vec<_> = store
        .tasks()
        .unwrap()
        .into_iter()
        .filter(|t| t.title == "Daily review" && t.is_completed())
        .collect();
    assert_eq!(completed_t2_copies.len(), 1, "kanban Complete drop should spawn one completed copy");
}

#[gpui::test]
fn kanban_section_rename_keeps_focus_on_click_and_submits(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Board").unwrap();
    let section = store.add_list_section(Some(list.id), "йцукук3").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(list.id), cx);
        view.set_layout(true, false, cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        view.update(cx, |v, cx| v.start_kanban_section_rename(section.id, window, cx));
    });
    cx.run_until_parked();

    let rename_bounds = cx.debug_bounds("kanban-section-rename").expect("kanban section rename input rendered");
    let pos = rename_bounds.center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(pos, None, modifiers);
    cx.simulate_click(pos, modifiers);
    cx.simulate_click(pos, modifiers);
    cx.run_until_parked();

    cx.update(|window, cx| {
        let v = view.read(cx);
        let (_, input) = v.section_rename.as_ref().expect("section rename stays open after clicking input");
        assert!(input.focus_handle(cx).is_focused(window), "section rename input must keep keyboard focus");
        assert!(v.kanban.pan.is_none(), "clicking section rename input must not start kanban panning");
        window.dispatch_action(Box::new(crate::text_input::SelectAll), cx);
    });
    cx.simulate_input("Renamed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert!(view.read(cx).section_rename.is_none(), "Enter submits and closes rename");
    });
    let sections = store.list_sections(Some(list.id)).unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].name, "Renamed");
}

#[gpui::test]
fn archived_list_is_read_only_and_restores_editability_when_unarchived(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("ArchiveMe").unwrap();
    let section = store
        .add_list_section(Some(list.id), "Frozen section")
        .unwrap();
    let archived_task = store.add_task("Frozen item").unwrap();
    store.set_list(archived_task.id, Some(list.id)).unwrap();
    let inbox_task = store.add_task("Inbox item").unwrap();
    store.set_list_archived(list.id, true).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::List(list.id), window, cx)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("quick-add-input").is_none(), "archived list must hide quick-add");
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert!(v.is_current_view_archived_list());
        assert!(v.is_read_only_view());
        assert!(v.detail.read(cx).is_read_only());

        view.update(cx, |v, cx| {
            v.toggle(archived_task.id, true, cx);
            v.delete(archived_task.id, cx);
            v.start_title_edit(archived_task.id, None, window, cx);
            assert!(v.title_edit.is_none(), "cannot inline-edit archived task");
            v.open_context_menu(archived_task.id, gpui::point(px(200.), px(200.)), false, window, cx);
            assert!(v.overlays.context_menu.is_none(), "archived task must not open context menu");
            v.start_new_section(window, cx);
            assert!(v.new_section.is_none(), "cannot add section to archived list");
            v.start_kanban_section_rename(section.id, window, cx);
            assert!(
                v.section_rename.is_none(),
                "cannot edit an archived section"
            );
            v.drop_on_view(View::List(list.id), inbox_task.id, cx);
        });
    });
    cx.run_until_parked();

    let after = store.task(archived_task.id).unwrap().unwrap();
    assert!(!after.is_completed(), "archived task completion must stay unchanged");
    assert!(!after.is_deleted(), "archived task must not be deleted");
    assert_eq!(
        store.task(inbox_task.id).unwrap().unwrap().list_id,
        None,
        "dropping onto archived list must be rejected"
    );

    // Unarchiving restores full editability.
    store.set_list_archived(list.id, false).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("quick-add-input").is_some(), "unarchived list shows quick-add");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(!v.is_current_view_archived_list());
        assert!(!v.is_read_only_view());
        assert!(!v.detail.read(cx).is_read_only());
    });
}

#[gpui::test]
fn trash_delete_forever_requires_confirmation_and_supports_restore(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let to_purge = store.add_task("Purge me").unwrap();
    let to_restore = store.add_task("Restore me").unwrap();
    store.delete_task(to_purge.id).unwrap();
    store.delete_task(to_restore.id).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::Trash, window, cx)));
    cx.run_until_parked();

    // Detail "Delete forever" / row delete in Trash opens confirmation modal instead of purging.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.select(to_purge.id, cx);
            v.delete(to_purge.id, cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-modal").is_some());
    assert!(store.task(to_purge.id).unwrap().is_some(), "single delete forever must not purge before confirm");

    // Cancel leaves task intact.
    cx.simulate_click(gpui::point(px(10.), px(10.)), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-modal").is_none());
    assert!(store.task(to_purge.id).unwrap().is_some());

    // Trash context menu Restore brings task back without deletion.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.open_context_menu(to_restore.id, gpui::point(px(200.), px(200.)), false, window, cx);
            assert!(v.overlays.context_menu.is_some(), "Trash allows Restore / Delete Forever context menu");
            v.context_action(crate::task_menu::MenuAction::Restore, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(!store.task(to_restore.id).unwrap().unwrap().is_deleted());

    // Trash context menu DeleteForever opens confirmation, and confirming purges permanently.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.open_context_menu(to_purge.id, gpui::point(px(200.), px(200.)), false, window, cx);
            v.context_action(crate::task_menu::MenuAction::DeleteForever, window, cx);
        });
    });
    cx.run_until_parked();
    let modal_bounds = cx.debug_bounds("confirm-delete-modal").unwrap();
    assert!(store.task(to_purge.id).unwrap().is_some());
    let confirm = gpui::point(modal_bounds.center().x + px(110.), modal_bounds.center().y + px(42.));
    cx.simulate_click(confirm, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-modal").is_none());
    assert!(store.task(to_purge.id).unwrap().is_none(), "confirming single delete forever purges task");
}

#[gpui::test]
fn horizons_embedded_view_quick_add_due_picker_and_feature_toggle(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let today = TodoView::today();
    let cur_week = fern_core::Horizon::current_week(today);
    let cur_month = fern_core::Horizon::current_month(today);

    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1280.), px(780.)));
    cx.run_until_parked();

    // 1. Quick Add parses natural-language horizon when Horizons are enabled.
    let parsed_task = cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            let task = v
                .add_task_as("Read 2 books this month", &View::Inbox, &AddDraft::default(), cx)
                .unwrap();
            v.reload(cx);
            task
        })
    });
    let saved = store.task(parsed_task.id).unwrap().unwrap();
    assert_eq!(saved.title, "Read 2 books");
    assert_eq!(saved.horizon, Some(cur_month));
    assert_eq!(saved.due_date, None);

    // 2. Horizons lives in the left rail rather than the Tasks sidebar.
    assert!(cx.debug_bounds("lists-item-view-Horizons").is_none());

    // 3. Right-click menu SetHorizon updates task horizon cleanly.
    let menu_task = store.add_task("Menu horizon task").unwrap();
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.set_view(View::Inbox, cx);
            v.open_context_menu(menu_task.id, gpui::point(px(240.), px(240.)), false, window, cx);
            v.context_action(
                crate::task_menu::MenuAction::SetHorizon(Some(fern_core::Horizon::Life)),
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert_eq!(
        store.task(menu_task.id).unwrap().unwrap().horizon,
        Some(fern_core::Horizon::Life)
    );

    // 5. TaskDetail DuePicker shows horizon chips when enabled and persists selected horizon on OK.
    let picker_task = store.add_task("Picker horizon task").unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            v.select(picker_task.id, cx);
            v.detail.update(cx, |d, cx| d.open_due(cx));
        });
    });
    cx.run_until_parked();
    let week_chip = cx
        .debug_bounds("due-horizon-week")
        .expect("DuePicker must show horizon chips when horizons_enabled");
    cx.simulate_click(week_chip.center(), Modifiers::default());
    cx.run_until_parked();
    let ok_btn = cx.debug_bounds("due-popup-ok").expect("due popup OK");
    cx.simulate_click(ok_btn.center(), Modifiers::default());
    cx.run_until_parked();
    let after_picker = store.task(picker_task.id).unwrap().unwrap();
    assert_eq!(after_picker.horizon, Some(cur_week));
    assert_eq!(after_picker.due_date, None);

    // 5. Disabling horizons_enabled hides DuePicker chips
    //    and makes Quick Add treat horizon words as plain text.
    cx.update(|_, cx| {
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = false);
        view.update(cx, |v, cx| v.reload(cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("lists-item-view-Horizons").is_none());

    let plain_task = cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.add_task_as("Read 2 books this month", &View::Inbox, &AddDraft::default(), cx)
                .unwrap()
        })
    });
    let saved_plain = store.task(plain_task.id).unwrap().unwrap();
    assert_eq!(saved_plain.title, "Read 2 books this month");
    assert_eq!(saved_plain.horizon, None);

    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_view(View::Inbox, cx);
            v.select(picker_task.id, cx);
            v.detail.update(cx, |d, cx| d.open_due(cx));
        });
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("due-horizon-week").is_none(),
        "DuePicker must hide horizon chips when horizons_enabled is false"
    );
}

#[gpui::test]
fn lazy_inactive_text_edit_in_place_and_kanban_cache(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Work").unwrap();
    store
        .update_list(
            list.id,
            &fern_core::ListDraft { color: Some("#6387F7".into()), ..fern_core::ListDraft::of(&list) },
        )
        .unwrap();
    let task = store.add_task("Initial title").unwrap();
    store.set_notes(task.id, "Initial note").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });

    // 1. new_inactive skips initial reload and marks dirty until set_active(true).
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new_inactive(store.clone(), window, cx));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(!v.refresh.is_active());
        assert!(v.refresh.is_dirty());
        assert!(v.tasks.is_empty());
        assert!(v.lists.is_empty());
    });
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_active(true, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.refresh.is_active());
        assert!(!v.refresh.is_dirty());
        assert_eq!(v.tasks.len(), 1);
        assert!(v.list_colors.contains_key(&list.id));
    });

    // 2. Typing in TaskDetail updates `tasks` in-place via TaskTextEdited without resetting
    //    `detail` or triggering a full reload.
    cx.update(|_, cx| view.update(cx, |v, cx| v.select(task.id, cx)));
    cx.run_until_parked();
    let title_bounds = cx.debug_bounds("task-detail-title").expect("detail title visible");
    cx.simulate_click(title_bounds.center(), Modifiers::default());
    cx.simulate_keystrokes("end");
    cx.simulate_input("!");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.tasks[0].title, "Initial title!");
        assert_eq!(v.detail.read(cx).task_title(), Some("Initial title!"));
    });
    cx.executor().advance_clock(std::time::Duration::from_millis(260));
    cx.run_until_parked();
    assert_eq!(store.task(task.id).unwrap().unwrap().title, "Initial title!");

    // 3. board_columns returns cached Rc across repeated calls at the same rows_version.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_layout(true, false, cx);
            let a = v.board_columns(&i18n::EN, cx);
            let b = v.board_columns(&i18n::EN, cx);
            assert!(Rc::ptr_eq(&a, &b));
        });
    });
}

#[gpui::test]
fn list_section_and_template_delete_require_confirmation_and_summary_focus(cx: &mut TestAppContext) {
    use gpui::AppContext;

    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Work").unwrap();
    let section = store.add_list_section(Some(list.id), "Backlog").unwrap();
    let tpl_task = store.add_task("Standup").unwrap();
    let template = store.save_template(tpl_task.id).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(780.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::List(list.id), window, cx)));
    cx.run_until_parked();

    // 1. List view section delete arms ConfirmDeleteTarget::Section without deleting in SQLite.
    let more_sel: &'static str = Box::leak(format!("section-more-{}", section.id).into_boxed_str());
    let more_pos = cx.debug_bounds(more_sel).unwrap().center();
    cx.simulate_mouse_move(more_pos, None, Modifiers::default());
    cx.simulate_click(more_pos, Modifiers::default());
    cx.run_until_parked();
    let del_sec_pos = cx.debug_bounds("delete-section").unwrap().center();
    cx.simulate_click(del_sec_pos, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.overlays.section_menu, None);
        assert_eq!(v.overlays.confirm_delete, Some(ConfirmDeleteTarget::Section(section.id, "Backlog".to_owned())));
    });
    assert!(cx.debug_bounds("confirm-delete-modal").is_some());
    assert_eq!(store.list_sections(Some(list.id)).unwrap().len(), 1);

    // Escape cancels section delete without touching SQLite; confirming deletes it.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(v.overlays.confirm_delete.is_none()));
    assert_eq!(store.list_sections(Some(list.id)).unwrap().len(), 1);

    cx.simulate_mouse_move(more_pos, None, Modifiers::default());
    cx.simulate_click(more_pos, Modifiers::default());
    cx.run_until_parked();
    let del_sec_pos = cx.debug_bounds("delete-section").unwrap().center();
    cx.simulate_click(del_sec_pos, Modifiers::default());
    cx.run_until_parked();
    let modal_bounds = cx.debug_bounds("confirm-delete-modal").unwrap();
    let confirm_pos = point(modal_bounds.center().x + px(120.), modal_bounds.center().y + px(38.));
    cx.simulate_click(confirm_pos, Modifiers::default());
    cx.run_until_parked();
    assert!(store.list_sections(Some(list.id)).unwrap().is_empty());

    // 2. Task template delete closes template popover, arms ConfirmDeleteTarget::Template,
    //    supports Escape cancel, and deletes + bumps DataVersion on confirm.
    let tpl_row_sel: &'static str = Box::leak(format!("template-{}", template.id).into_boxed_str());
    let tpl_del_sel: &'static str = Box::leak(format!("delete-template-{}", template.id).into_boxed_str());
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.cached_templates = v.store.templates().unwrap_or_default();
            v.quick_add.templates_open = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    let tpl_center = cx.debug_bounds(tpl_row_sel).unwrap().center();
    cx.simulate_mouse_move(tpl_center, None, Modifiers::default());
    cx.run_until_parked();
    let tpl_del_pos = cx.debug_bounds(tpl_del_sel).unwrap().center();
    cx.simulate_click(tpl_del_pos, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(!v.quick_add.templates_open);
        assert_eq!(v.overlays.confirm_delete, Some(ConfirmDeleteTarget::Template(template.id, "Standup".to_owned())));
    });
    assert_eq!(store.templates().unwrap().len(), 1);

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(v.overlays.confirm_delete.is_none()));
    assert_eq!(store.templates().unwrap().len(), 1);

    let other = cx.update(|_, cx| {
        let other = cx.new(|_| ());
        crate::data_version::data_changed(other.entity_id(), cx);
        other
    });
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.quick_add.templates_open = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(tpl_center, None, Modifiers::default());
    cx.run_until_parked();
    let tpl_del_pos = cx.debug_bounds(tpl_del_sel).unwrap().center();
    cx.simulate_click(tpl_del_pos, Modifiers::default());
    cx.run_until_parked();
    let modal_bounds = cx.debug_bounds("confirm-delete-modal").unwrap();
    let confirm_pos = point(modal_bounds.center().x + px(120.), modal_bounds.center().y + px(38.));
    cx.simulate_click(confirm_pos, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert!(v.overlays.confirm_delete.is_none());
        assert!(v.cached_templates.is_empty());
        assert!(crate::data_version::changed_elsewhere(other.entity_id(), cx));
    });
    assert!(store.templates().unwrap().is_empty());

    // 3. Switching to View::Summary focuses SummaryView's focus_handle.
    cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::Summary, window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(view.read(cx).summary.read(cx).focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
fn escape_in_filter_modal_and_kanban_quick_add_clears_or_restores_focus(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Work").unwrap();
    let sec = store.add_list_section(Some(list.id), "Todo").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    // 1. Smart Filter modal: first Escape dismisses nested popup; second Escape from name input
    //    closes the modal and restores previous focus.
    let previous = cx.update(|window, cx| window.focused(cx).expect("quick-add field is focused"));
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.open_filter_edit(None, window, cx);
            v.set_filter_advanced(true, window, cx);
            let edit = v.overlays.filter_edit.as_mut().expect("filter dialog opens");
            edit.examples_open = true;
            assert!(edit.name_focus(cx).is_focused(window));
        });
    });
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let edit = view.read(cx).overlays.filter_edit.as_ref().expect("filter dialog remains open");
        assert!(!edit.examples_open, "first Escape dismisses nested examples popup");
        assert!(edit.name_focus(cx).is_focused(window));
    });

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        assert!(view.read(cx).overlays.filter_edit.is_none(), "second Escape closes filter modal");
        assert!(previous.is_focused(window), "focus restores to prior owner");
    });

    // Condition input inside Smart Filter modal (e.g. Include keywords) also closes on Escape.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            window.focus(&v.list_focus, cx);
            v.open_filter_edit(None, window, cx);
            let edit = v.overlays.filter_edit.as_ref().expect("filter dialog opens");
            let include_ix = edit
                .draft
                .rules
                .conditions
                .iter()
                .position(|c| matches!(c.value, fern_core::ConditionValue::Include(_)))
                .expect("normal filter includes Keywords condition");
            window.focus(&edit.inputs[include_ix].keywords.focus_handle(cx), cx);
        });
    });
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert!(v.overlays.filter_edit.is_none());
        assert!(v.list_focus.is_focused(window));
    });

    // 2. Kanban inline quick-add boxes: Escape clears non-empty text, then unfocuses to list_focus.
    let col_key = format!("sec:{}", sec.id);
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.select_view(View::List(list.id), window, cx);
            v.toggle_kanban_quick_add(cx);
            v.set_layout(true, false, cx);
            let (_, input) = v.kanban.quick_adds.get(&col_key).expect("column quick-add exists");
            window.focus(&input.focus_handle(cx), cx);
        });
    });
    cx.run_until_parked();
    cx.simulate_input("Draft kanban task");
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let v = view.read(cx);
        let (_, input) = v.kanban.quick_adds.get(&col_key).expect("column quick-add exists");
        assert!(input.read(cx).text().is_empty(), "first Escape clears non-empty quick-add text");
        assert!(input.focus_handle(cx).is_focused(window));
    });
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert!(v.list_focus.is_focused(window), "second Escape unfocuses back to kanban board");
    });

    // Inline column_add ("+") also closes and focuses list_focus on Escape.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.toggle_kanban_quick_add(cx);
            v.start_column_add(col_key.clone(), DropTarget::Section { list: Some(list.id), section: Some(sec.id) }, window, cx);
            assert!(v.kanban.column_add.is_some());
        });
    });
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert!(v.kanban.column_add.is_none());
        assert!(v.list_focus.is_focused(window));
    });
}

#[gpui::test]
fn postpone_overdue_quick_add_and_column_drops_keep_do_date_and_deadline_separate(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = TodoView::today();
    let yesterday = today - Duration::days(1);
    let tomorrow = today + Duration::days(1);
    let in_5_days = today + Duration::days(5);

    let overdue = store.add_task("Overdue with safe deadline").unwrap();
    store.set_due(overdue.id, Some(yesterday), None).unwrap();
    store.set_deadline(overdue.id, Some(in_5_days)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::Today, cx);
        view
    });
    cx.run_until_parked();

    // 1. Postpone Overdue moves due_date to today and NEVER touches deadline.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.postpone_overdue(Some(today), cx));
    });
    let after_postpone = store.task(overdue.id).unwrap().unwrap();
    assert_eq!(after_postpone.due_date, Some(today));
    assert_eq!(after_postpone.deadline, Some(in_5_days), "postpone_overdue must preserve deadline");

    // 2. Quick-add with `{YYYY-MM-DD}` sets both due_date and deadline.
    let dl_str = in_5_days.format("%Y-%m-%d").to_string();
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.set_view(View::Inbox, cx);
            v.submit_new_task(&format!("Ship release tomorrow {{{dl_str}}}"), window, cx);
        });
    });
    cx.run_until_parked();
    let created = store
        .tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Ship release")
        .expect("quick-added task exists");
    assert_eq!(created.due_date, Some(tomorrow));
    assert_eq!(created.deadline, Some(in_5_days));

    // 3. Dropping on Due column moves due_date only; dropping on Deadline column moves deadline only.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.drop_on_column(created.id, DropTarget::Due(Some(today)), cx);
        });
    });
    let after_due_drop = store.task(created.id).unwrap().unwrap();
    assert_eq!(after_due_drop.due_date, Some(today));
    assert_eq!(after_due_drop.deadline, Some(in_5_days));

    let new_dl = today + Duration::days(10);
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.drop_on_column(created.id, DropTarget::Deadline(Some(new_dl)), cx);
        });
    });
    let after_dl_drop = store.task(created.id).unwrap().unwrap();
    assert_eq!(after_dl_drop.due_date, Some(today));
    assert_eq!(after_dl_drop.deadline, Some(new_dl));
}

#[gpui::test]
fn nested_projects_inline_canvas_collapse_quick_add_and_cross_project_dnd(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Root").unwrap();
    let sub_a = store.create_list("Sprint").unwrap();
    let sub_b = store.create_list("Sprint").unwrap();
    let grand = store.create_list("Deep").unwrap();
    store.set_list_parent(sub_a.id, Some(root.id)).unwrap();
    store.set_list_parent(sub_b.id, Some(root.id)).unwrap();
    store.set_list_parent(grand.id, Some(sub_a.id)).unwrap();

    let sec_a = store.add_list_section(Some(sub_a.id), "Doing").unwrap();
    let sec_b = store.add_list_section(Some(sub_b.id), "Doing").unwrap();

    let t_root = store.add_task("Root task").unwrap();
    store.set_list(t_root.id, Some(root.id)).unwrap();
    let t_a = store.add_task("Task in A").unwrap();
    store.set_list(t_a.id, Some(sub_a.id)).unwrap();
    store.set_section(t_a.id, Some(sec_a.id)).unwrap();
    let t_b = store.add_task("Task in B").unwrap();
    store.set_list(t_b.id, Some(sub_b.id)).unwrap();
    store.set_section(t_b.id, Some(sec_b.id)).unwrap();
    let t_grand = store.add_task("Task in Deep").unwrap();
    store.set_list(t_grand.id, Some(grand.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(root.id), cx);
        view
    });
    cx.run_until_parked();

    // 1. All subprojects & tasks appear inline.
    cx.update(|_, cx| {
        let v = view.read(cx);
        let rows = v.rows(i18n::t(cx), cx);
        let sub_ids: Vec<Id> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Subproject { list, .. } => Some(list.id),
                _ => None,
            })
            .collect();
        assert_eq!(sub_ids, vec![sub_a.id, grand.id, sub_b.id]);
        let visible_task_ids: Vec<Id> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Task { task, .. } => Some(task.id),
                _ => None,
            })
            .collect();
        assert!(visible_task_ids.contains(&t_root.id));
        assert!(visible_task_ids.contains(&t_a.id));
        assert!(visible_task_ids.contains(&t_b.id));
        assert!(visible_task_ids.contains(&t_grand.id));
    });

    // 2. Collapsing sub_a's "Doing" section does NOT collapse sub_b's identically named "Doing" section.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle_group(
                task_rows::CollapseKey::Section { list: Some(sub_a.id), section: Some(sec_a.id) },
                cx,
            );
            let rows = v.rows(i18n::t(cx), cx);
            let task_ids: Vec<Id> = rows
                .iter()
                .filter_map(|r| match r {
                    Row::Task { task, .. } => Some(task.id),
                    _ => None,
                })
                .collect();
            assert!(!task_ids.contains(&t_a.id), "sub_a section task should fold");
            assert!(task_ids.contains(&t_b.id), "sub_b same-named section task must stay visible");
        });
    });

    // 3. Collapsing sub_a hides its grandchild Deep too, while sub_b (same name "Sprint") stays open.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle_group(task_rows::CollapseKey::Subproject(sub_a.id), cx);
            let rows = v.rows(i18n::t(cx), cx);
            let has_grand = rows.iter().any(|r| matches!(r, Row::Subproject { list, .. } if list.id == grand.id));
            let has_t_grand = rows.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == t_grand.id));
            let has_t_b = rows.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == t_b.id));
            assert!(!has_grand && !has_t_grand, "collapsed subproject must hide nested subprojects");
            assert!(has_t_b, "sibling subproject with identical name must stay expanded");
            // Re-expand sub_a for subsequent checks.
            v.toggle_group(task_rows::CollapseKey::Subproject(sub_a.id), cx);
            v.toggle_group(
                task_rows::CollapseKey::Section { list: Some(sub_a.id), section: Some(sec_a.id) },
                cx,
            );
        });
    });

    // 4. Selecting an inline subproject routes quick-add directly into that subproject.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.active_inline_project = Some(sub_b.id);
            v.submit_new_task("Quick task for B", window, cx);
        });
    });
    cx.run_until_parked();
    let quick_b = store
        .tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Quick task for B")
        .expect("quick task created");
    assert_eq!(quick_b.list_id, Some(sub_b.id));

    // 5. Cross-project task drop into sub_a's section sets list_id FIRST, then section_id;
    //    and dropping back onto t_root (group_drop: None) moves it back to Root and clears section_id.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.apply_task_drop(
                t_root.id,
                task_rows::TaskDropPlan {
                    target_id: t_a.id,
                    after: true,
                    new_parent: None,
                    target_level: 0,
                    order_target: Some((t_a.id, true)),
                    expand_parent: None,
                    group_drop: Some(DropTarget::Section { list: Some(sub_a.id), section: Some(sec_a.id) }),
                },
                cx,
            );
        });
    });
    let moved_into_a = store.task(t_root.id).unwrap().unwrap();
    assert_eq!(moved_into_a.list_id, Some(sub_a.id));
    assert_eq!(moved_into_a.section_id, Some(sec_a.id));

    // Put another root task so we can drop back onto it with group_drop: None.
    let anchor_root = store.add_task("Anchor root").unwrap();
    store.set_list(anchor_root.id, Some(root.id)).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            v.apply_task_drop(
                t_root.id,
                task_rows::TaskDropPlan {
                    target_id: anchor_root.id,
                    after: true,
                    new_parent: None,
                    target_level: 0,
                    order_target: Some((anchor_root.id, true)),
                    expand_parent: None,
                    group_drop: None,
                },
                cx,
            );
        });
    });
    let moved_back_root = store.task(t_root.id).unwrap().unwrap();
    assert_eq!(moved_back_root.list_id, Some(root.id));
    assert_eq!(moved_back_root.section_id, None);

    // 6. Disabling show_subprojects_in_list hides subproject rows and tasks.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.save_preferences(|p| p.show_subprojects_in_list = false, cx);
            v.reload(cx);
            let rows = v.rows(i18n::t(cx), cx);
            assert!(!rows.iter().any(|r| matches!(r, Row::Subproject { .. })));
            assert!(!rows.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == t_b.id)));
        });
    });
}

#[gpui::test]
fn project_indent_outdent_undo_notes_delete_strategies_and_kanban_guard(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let p1 = store.create_list("Alpha").unwrap();
    let p2 = store.create_list("Beta").unwrap();
    let p3 = store.create_list("Gamma").unwrap();
    store.set_list_parent(p3.id, Some(p2.id)).unwrap();

    let t_p2 = store.add_task("Beta direct").unwrap();
    store.set_list(t_p2.id, Some(p2.id)).unwrap();
    let t_p3 = store.add_task("Gamma task").unwrap();
    store.set_list(t_p3.id, Some(p3.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(p2.id), cx);
        view
    });
    cx.run_until_parked();

    // 1. Indent p2 under p1, then Undo restores root, then Redo re-nests, then Outdent returns to root.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.indent_project(p2.id, cx));
    });
    let p2_after_indent = store.lists().unwrap().into_iter().find(|l| l.id == p2.id).unwrap();
    assert_eq!(p2_after_indent.parent_id, Some(p1.id));

    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.apply_undo(cx));
    });
    let p2_after_undo = store.lists().unwrap().into_iter().find(|l| l.id == p2.id).unwrap();
    assert_eq!(p2_after_undo.parent_id, None);

    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.indent_project(p2.id, cx));
        view.update(cx, |v, cx| v.outdent_project(p2.id, cx));
    });
    let p2_after_outdent = store.lists().unwrap().into_iter().find(|l| l.id == p2.id).unwrap();
    assert_eq!(p2_after_outdent.parent_id, None);

    // 2. Kanban board splits root's sections from subproject's own column; archived parent blocks kanban subsection drop.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_layout(true, false, cx);
            let cols = v.board_columns(i18n::t(cx), cx);
            let sub_col = cols.iter().find(|c| c.drop == Some(DropTarget::List(Some(p3.id))));
            assert!(sub_col.is_some(), "subproject with tasks gets its own kanban column");
            assert_eq!(sub_col.unwrap().open_count(), 1);
        });
    });
    store.set_list_archived(p2.id, true).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_view(View::List(p3.id), cx);
            assert!(v.is_current_view_archived_list(), "child of archived parent is transitively read-only");
            v.drop_on_kanban_subsection(t_p3.id, None, kanban::KanbanSub::Pinned, cx);
        });
    });
    assert!(
        store.task(t_p3.id).unwrap().unwrap().pinned_at.is_none(),
        "drop_on_kanban_subsection must block mutations on transitively archived tasks"
    );
    store.set_list_archived(p2.id, false).unwrap();

    // 4. Delete confirmation distinguishes leaf vs parent-with-children, and deleting parent while viewing child redirects to Inbox.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            v.request_delete_list(p3.id, cx);
            assert!(matches!(v.overlays.confirm_delete, Some(ConfirmDeleteTarget::List(id, _)) if id == p3.id));
            v.request_delete_list(p2.id, cx);
            assert!(matches!(v.overlays.confirm_delete, Some(ConfirmDeleteTarget::ListWithChildren(id, _, 1)) if id == p2.id));
            // Promote children strategy keeps p3 alive at root.
            v.execute_delete_list_promoting(p2.id, cx);
        });
    });
    assert!(store.lists().unwrap().iter().any(|l| l.id == p3.id && l.parent_id.is_none()));
    assert!(!store.lists().unwrap().iter().any(|l| l.id == p2.id));

    // Re-nest p3 under p1, view p3, delete p1 recursively -> redirects cleanly to Inbox.
    store.set_list_parent(p3.id, Some(p1.id)).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            v.set_view(View::List(p3.id), cx);
            v.execute_confirmed_delete(ConfirmDeleteTarget::ListWithChildren(p1.id, "Alpha".into(), 1), cx);
            assert_eq!(v.view, View::Inbox);
        });
    });
    assert!(!store.lists().unwrap().iter().any(|l| l.id == p1.id || l.id == p3.id));
}

#[gpui::test]
fn project_breadcrumbs_cover_depth_1_2_and_8_on_a_single_line(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let mut chain = Vec::new();
    for depth in 0..=8 {
        let name = if depth == 0 { "Root".to_owned() } else { format!("Level {depth}") };
        let parent_id = chain.last().map(|l: &List| l.id);
        let list = store
            .add_list(&fern_core::ListDraft { name, parent_id, ..Default::default() })
            .unwrap();
        chain.push(list);
    }

    let all_lists = store.lists().unwrap();
    // Depth 0: no breadcrumbs.
    assert!(list_render::project_breadcrumb_segments(&all_lists, chain[0].id).is_empty());
    // Depth 1: immediate parent (Root) is preserved.
    assert_eq!(
        list_render::project_breadcrumb_segments(&all_lists, chain[1].id),
        vec![list_render::BreadcrumbSegment::Project(chain[0].id, "Root".into())]
    );
    // Depth 2: Root / Level 1.
    assert_eq!(
        list_render::project_breadcrumb_segments(&all_lists, chain[2].id),
        vec![
            list_render::BreadcrumbSegment::Project(chain[0].id, "Root".into()),
            list_render::BreadcrumbSegment::Project(chain[1].id, "Level 1".into()),
        ]
    );
    // Depth 8: Root / … / Level 6 / Level 7 (never drops immediate parent Level 7).
    let expected_full = "Root / Level 1 / Level 2 / Level 3 / Level 4 / Level 5 / Level 6 / Level 7 / Level 8";
    assert_eq!(
        list_render::project_breadcrumb_segments(&all_lists, chain[8].id),
        vec![
            list_render::BreadcrumbSegment::Project(chain[0].id, "Root".into()),
            list_render::BreadcrumbSegment::Ellipsis { full_path: expected_full.into() },
            list_render::BreadcrumbSegment::Project(chain[6].id, "Level 6".into()),
            list_render::BreadcrumbSegment::Project(chain[7].id, "Level 7".into()),
        ]
    );

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(chain[0].id), cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1100.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-breadcrumbs").is_none());

    // Depth 1 renders Root breadcrumb and clicking it navigates to Root.
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_view(View::List(chain[1].id), cx)));
    cx.run_until_parked();
    let root_sel = format!("breadcrumb-{}", chain[0].id).leak();
    let root_crumb = cx.debug_bounds(root_sel).expect("depth-1 must show immediate parent breadcrumb");
    cx.simulate_click(root_crumb.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).view, View::List(chain[0].id)));

    // Depth 2 renders Root and Level 1 on the same single line.
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_view(View::List(chain[2].id), cx)));
    cx.run_until_parked();
    let l1_sel = format!("breadcrumb-{}", chain[1].id).leak();
    let b0 = cx.debug_bounds(root_sel).expect("Root breadcrumb");
    let b1 = cx.debug_bounds(l1_sel).expect("Level 1 breadcrumb");
    assert_eq!(b0.top(), b1.top(), "depth-2 breadcrumbs stay on one line");
    assert!(b0.right() < b1.left());

    // Depth 8 collapses middle levels to Root / … / Level 6 / Level 7 on one single line.
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_view(View::List(chain[8].id), cx)));
    cx.run_until_parked();
    let row_b = cx.debug_bounds("project-breadcrumbs").expect("depth-8 breadcrumb bar");
    assert!(row_b.size.height <= px(24.), "depth-8 breadcrumbs must not wrap: {row_b:?}");
    let ell_b = cx.debug_bounds("breadcrumb-ellipsis").expect("ellipsis rendered for >4 ancestors");
    let l6_sel = format!("breadcrumb-{}", chain[6].id).leak();
    let l7_sel = format!("breadcrumb-{}", chain[7].id).leak();
    let b_root = cx.debug_bounds(root_sel).expect("Root rendered");
    let b_l6 = cx.debug_bounds(l6_sel).expect("Grandparent Level 6 rendered");
    let b_l7 = cx.debug_bounds(l7_sel).expect("Immediate parent Level 7 rendered");
    assert!(cx.debug_bounds(l1_sel).is_none(), "collapsed middle ancestor must not render");
    assert_eq!(b_root.top(), ell_b.top());
    assert_eq!(ell_b.top(), b_l6.top());
    assert_eq!(b_l6.top(), b_l7.top());
    assert!(b_root.right() < ell_b.left() && ell_b.right() < b_l6.left() && b_l6.right() < b_l7.left());
    cx.simulate_click(b_l7.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).view, View::List(chain[7].id)));
}

#[gpui::test]
fn active_inline_project_revalidates_on_delete_archive_reparent_and_hide(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Root").unwrap();
    let sub_a = store
        .add_list(&fern_core::ListDraft { name: "Sub A".into(), parent_id: Some(root.id), ..Default::default() })
        .unwrap();
    let grand = store
        .add_list(&fern_core::ListDraft { name: "Grand".into(), parent_id: Some(sub_a.id), ..Default::default() })
        .unwrap();
    let sub_b = store
        .add_list(&fern_core::ListDraft { name: "Sub B".into(), parent_id: Some(root.id), ..Default::default() })
        .unwrap();
    let other = store.create_list("Other").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(root.id), cx);
        view
    });
    cx.run_until_parked();

    let select_inline = |cx: &mut gpui::VisualTestContext, sub_id: Id, expected_name: &str| {
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.active_inline_project = Some(sub_id);
                v.sync_input_placeholder(cx);
                assert!(
                    v.quick_add.input.read(cx).placeholder().contains(expected_name),
                    "placeholder should reference selected subproject {expected_name}"
                );
            });
        });
    };
    let assert_cleared = |cx: &mut gpui::VisualTestContext, reason: &str| {
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.active_inline_project, None, "{reason}: active_inline_project must clear");
            assert_eq!(
                v.quick_add.input.read(cx).placeholder(),
                i18n::t(cx).add_task,
                "{reason}: placeholder must reset to default"
            );
        });
    };

    // 1. Reparenting selected inline subproject outside the open root clears selection & placeholder.
    select_inline(cx, grand.id, "Grand");
    store.set_list_parent(grand.id, Some(other.id)).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    assert_cleared(cx, "reparented outside root");

    // 2. Archiving intermediate ancestor clears selection of descendant.
    store.set_list_parent(grand.id, Some(sub_a.id)).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    select_inline(cx, grand.id, "Grand");
    store.set_list_archived(sub_a.id, true).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    assert_cleared(cx, "intermediate ancestor archived");

    // 3. Archiving the open root itself clears inline selection.
    store.set_list_archived(sub_a.id, false).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    select_inline(cx, sub_a.id, "Sub A");
    store.set_list_archived(root.id, true).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    assert_cleared(cx, "open root archived");

    // 4. Deleting selected inline subproject clears selection & placeholder.
    store.set_list_archived(root.id, false).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    select_inline(cx, sub_b.id, "Sub B");
    store.delete_list(sub_b.id).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    assert_cleared(cx, "subproject deleted");

    // 5. Turning off show_subprojects_in_list clears inline selection & placeholder.
    select_inline(cx, sub_a.id, "Sub A");
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.save_preferences(|p| p.show_subprojects_in_list = false, cx);
            v.reload(cx);
        });
    });
    assert_cleared(cx, "inline subprojects disabled");
}

#[gpui::test]
fn sidebar_project_chevrons_stay_inside_rows_with_breathing_room_across_depths_0_to_8(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let mut chain = Vec::new();
    for depth in 0..=8 {
        let parent_id = chain.last().map(|l: &List| l.id);
        let list = store
            .add_list(&fern_core::ListDraft {
                name: format!("Node {depth}"),
                parent_id,
                ..Default::default()
            })
            .unwrap();
        chain.push(list);
    }
    let root_leaf = store.create_list("Root Leaf").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(chain[0].id), cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1100.), px(900.)));
    cx.run_until_parked();

    for (depth, node) in chain.iter().enumerate().take(8) {
        let id = node.id;
        let row_sel = format!("lists-item-list-{id}").leak();
        let fold_sel = format!("project-fold-{id}").leak();
        let ring_sel = format!("project-ring-{id}").leak();
        let row = cx.debug_bounds(row_sel).unwrap_or_else(|| panic!("row missing at depth {depth}"));
        let fold = cx.debug_bounds(fold_sel).unwrap_or_else(|| panic!("chevron missing at depth {depth}"));
        let ring = cx.debug_bounds(ring_sel).unwrap_or_else(|| panic!("ring missing at depth {depth}"));
        assert!(
            fold.left() >= row.left() + px(4.) && fold.right() <= row.right(),
            "depth {depth}: chevron {fold:?} must sit cleanly inside row pill {row:?}"
        );
        assert!(
            fold.right() + px(3.) <= ring.left(),
            "depth {depth}: chevron {fold:?} must have visible breathing room from ring {ring:?}"
        );
    }
    // Root parent and root leaf align their ProjectRings in the same vertical column.
    let root_ring = cx.debug_bounds(format!("project-ring-{}", chain[0].id).leak()).unwrap();
    let leaf_ring = cx.debug_bounds(format!("project-ring-{}", root_leaf.id).leak()).unwrap();
    assert_eq!(root_ring.left(), leaf_ring.left(), "sibling rings must align vertically");

    // Clicking the depth-0 chevron folds and unfolds without switching away from the open view.
    let fold0 = cx.debug_bounds(format!("project-fold-{}", chain[0].id).leak()).unwrap();
    cx.simulate_click(fold0.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.collapsed_folders.contains(&chain[0].id));
        assert_eq!(v.view, View::List(chain[0].id));
    });
    assert!(cx.debug_bounds(format!("lists-item-list-{}", chain[1].id).leak()).is_none());
    cx.simulate_click(fold0.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!view.read(cx).collapsed_folders.contains(&chain[0].id)));
    assert!(cx.debug_bounds(format!("lists-item-list-{}", chain[1].id).leak()).is_some());

    // Even the deepest label needs space between the glyph and the trailing progress ring.
    store.update_preferences(|p| p.folder_list_icons = true).unwrap();
    let glyph: &str = format!("project-icon-list-{}", chain[8].id).leak();
    let progress: &str = format!("project-ring-{}", chain[8].id).leak();
    let depth_hint: &str = format!("project-depth-{}", chain[7].id).leak();
    let fold: &str = format!("project-fold-{}", chain[7].id).leak();
    cx.simulate_resize(gpui::size(px(1190.), px(900.)));
    for width in [lists_panel::MIN_WIDTH, lists_panel::WIDTH, lists_panel::MAX_WIDTH] {
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.lists_width = width;
                v.reload_external(cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("lists-column").unwrap().size.width, px(width));
        let icon = cx.debug_bounds(glyph).unwrap();
        let ring = cx.debug_bounds(progress).unwrap();
        assert!(cx.debug_bounds(depth_hint).unwrap().right() <= cx.debug_bounds(fold).unwrap().left());
        assert!(icon.right() + px(48.) <= ring.left(), "no room for label at width {width}: {icon:?} {ring:?}");
    }
}

#[gpui::test]
fn project_indent_outdent_order_and_expand_collapse_all_subprojects(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let a = store.create_list("A").unwrap();
    let b = store.create_list("B").unwrap();
    let c = store.create_list("C").unwrap();
    let a1 = store
        .add_list(&fern_core::ListDraft { name: "A1".into(), parent_id: Some(a.id), ..Default::default() })
        .unwrap();
    let a2 = store
        .add_list(&fern_core::ListDraft { name: "A2".into(), parent_id: Some(a.id), ..Default::default() })
        .unwrap();
    let a1_deep = store
        .add_list(&fern_core::ListDraft { name: "A1 Deep".into(), parent_id: Some(a1.id), ..Default::default() })
        .unwrap();

    let siblings = |parent: Option<Id>| -> Vec<Id> {
        store
            .lists()
            .unwrap()
            .into_iter()
            .filter(|l| !l.archived && l.parent_id == parent)
            .map(|l| l.id)
            .collect()
    };

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(a.id), cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1100.), px(700.)));
    cx.run_until_parked();

    // 1. Indent middle root B under A -> Undo restores exact root order [A, B, C] -> Redo puts B back under A.
    cx.update(|_, cx| view.update(cx, |v, cx| v.indent_project(b.id, cx)));
    assert_eq!(siblings(None), vec![a.id, c.id]);
    assert_eq!(siblings(Some(a.id)), vec![a1.id, a2.id, b.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_undo(cx)));
    assert_eq!(siblings(None), vec![a.id, b.id, c.id]);
    assert_eq!(siblings(Some(a.id)), vec![a1.id, a2.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_redo(cx)));
    assert_eq!(siblings(None), vec![a.id, c.id]);
    assert_eq!(siblings(Some(a.id)), vec![a1.id, a2.id, b.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_undo(cx)));
    assert_eq!(siblings(None), vec![a.id, b.id, c.id]);

    // 2. Outdent first child A1 -> Undo restores A1 BEFORE A2 ([A1, A2]), Redo restores [A, A1, B, C].
    cx.update(|_, cx| view.update(cx, |v, cx| v.outdent_project(a1.id, cx)));
    assert_eq!(siblings(None), vec![a.id, a1.id, b.id, c.id]);
    assert_eq!(siblings(Some(a.id)), vec![a2.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_undo(cx)));
    assert_eq!(siblings(Some(a.id)), vec![a1.id, a2.id]);
    assert_eq!(siblings(None), vec![a.id, b.id, c.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_redo(cx)));
    assert_eq!(siblings(None), vec![a.id, a1.id, b.id, c.id]);
    cx.update(|_, cx| view.update(cx, |v, cx| v.apply_undo(cx)));
    assert_eq!(siblings(Some(a.id)), vec![a1.id, a2.id]);

    // 3. Header/context menu "Collapse all subprojects" / "Expand all subprojects".
    // Leaf project B shows neither action.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.overlays.list_menu = Some((ListMenuTarget::List(b.id), point(px(120.), px(120.))));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("list-menu-collapse-all").is_none());
    assert!(cx.debug_bounds("list-menu-expand-all").is_none());

    // Parent project A (currently all expanded) shows Collapse all only.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.overlays.list_menu = None;
            v.overlays.header_menu_open = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    let collapse_btn = cx.debug_bounds("list-menu-collapse-all").expect("collapse all shown when expanded");
    assert!(cx.debug_bounds("list-menu-expand-all").is_none());
    cx.simulate_click(collapse_btn.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.collapsed_folders.contains(&a.id));
        assert!(v.collapsed_folders.contains(&a1.id));
        assert!(v.collapsed_days.contains(&task_rows::CollapseKey::Subproject(a1.id)));
        assert!(v.collapsed_days.contains(&task_rows::CollapseKey::Subproject(a1_deep.id)));
        assert!(v.collapsed_days.contains(&task_rows::CollapseKey::Subproject(a2.id)));
    });
    let persisted = store.setting("collapsed_folders").unwrap().unwrap_or_default();
    assert!(persisted.contains(&a.id.to_string()) && persisted.contains(&a1.id.to_string()));

    // Now all collapsed -> header menu shows Expand all only.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.overlays.header_menu_open = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    let expand_btn = cx.debug_bounds("list-menu-expand-all").expect("expand all shown when collapsed");
    assert!(cx.debug_bounds("list-menu-collapse-all").is_none());
    cx.simulate_click(expand_btn.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(!v.collapsed_folders.contains(&a.id));
        assert!(!v.collapsed_folders.contains(&a1.id));
        assert!(!v.collapsed_days.contains(&task_rows::CollapseKey::Subproject(a1.id)));
        assert!(!v.collapsed_days.contains(&task_rows::CollapseKey::Subproject(a1_deep.id)));
        assert!(!v.collapsed_days.contains(&task_rows::CollapseKey::Subproject(a2.id)));
    });

    // Mixed state (A expanded, A1 collapsed) -> shows BOTH Expand all and Collapse all.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.collapsed_folders.insert(a1.id);
            v.overlays.header_menu_open = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("list-menu-expand-all").is_some());
    assert!(cx.debug_bounds("list-menu-collapse-all").is_some());
}

#[gpui::test]
fn inline_subproject_hierarchy_indents_nested_levels_and_sidebar_horizontal_drag_nests(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Root").unwrap();
    let sub1 = store
        .add_list(&fern_core::ListDraft {
            name: "Sub 1".into(),
            parent_id: Some(root.id),
            ..Default::default()
        })
        .unwrap();
    let sub2 = store
        .add_list(&fern_core::ListDraft {
            name: "Sub 2".into(),
            parent_id: Some(sub1.id),
            ..Default::default()
        })
        .unwrap();
    let sibling = store.create_list("Sibling").unwrap();

    let add_in = |title: &str, list_id: Id| {
        let t = store.add_task(title).unwrap();
        store.set_list(t.id, Some(list_id)).unwrap();
        t
    };
    let t_root = add_in("Root task", root.id);
    let t_sub1 = add_in("Sub1 task", sub1.id);
    let t_sub1_done = add_in("Sub1 done", sub1.id);
    store.set_completed(t_sub1_done.id, true).unwrap();
    let t_sub2 = add_in("Sub2 task", sub2.id);

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(root.id), cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1100.), px(760.)));
    cx.run_until_parked();

    // 1. SingularityApp inline layout: all subproject headers share one left edge,
    //    while tasks inside any subproject sit indented cleanly under their subproject title.
    let root_task_b = cx.debug_bounds(format!("task-row-{}", t_root.id).leak()).unwrap();
    let sub1_hdr_b = cx.debug_bounds(format!("subproject-row-{}", sub1.id).leak()).unwrap();
    let sub1_task_b = cx.debug_bounds(format!("task-row-{}", t_sub1.id).leak()).unwrap();
    let sub2_hdr_b = cx.debug_bounds(format!("subproject-row-{}", sub2.id).leak()).unwrap();
    let sub2_task_b = cx.debug_bounds(format!("task-row-{}", t_sub2.id).leak()).unwrap();

    assert_eq!(
        sub1_hdr_b.left(),
        sub2_hdr_b.left(),
        "nested and deeply nested subproject headers align on the same left edge: {sub1_hdr_b:?} vs {sub2_hdr_b:?}"
    );
    assert!(
        sub1_task_b.left() >= root_task_b.left() + px(10.),
        "subproject tasks sit visibly indented relative to root tasks: {sub1_task_b:?} vs {root_task_b:?}"
    );
    assert_eq!(
        sub2_task_b.left(),
        sub1_task_b.left(),
        "all subproject task blocks share one consistent indent: {sub2_task_b:?} vs {sub1_task_b:?}"
    );

    // 2. Horizontal sidebar drag inside vacant slot: drag Sibling right to nest under Root, then left to outdent.
    // Collapse Root first so Sibling sits directly below Root at depth 0.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| v.panel_event(lists_panel::PanelEvent::ToggleFolder(root.id), window, cx));
    });
    cx.run_until_parked();

    let modifiers = Modifiers::default();
    let sib_b = cx.debug_bounds(format!("lists-item-list-{}", sibling.id).leak()).unwrap();
    cx.simulate_mouse_move(sib_b.center(), None, modifiers);
    cx.simulate_mouse_down(sib_b.center(), MouseButton::Left, modifiers);
    // Start drag (+6 px) then slide right (+28 px) while staying vertically inside the vacant slot.
    cx.simulate_mouse_move(point(sib_b.center().x + px(6.), sib_b.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.simulate_mouse_move(point(sib_b.center().x + px(30.), sib_b.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let sib = view.read(cx).lists.iter().find(|l| l.id == sibling.id).unwrap();
        assert_eq!(sib.parent_id, Some(root.id), "horizontal right drag should nest Sibling under Root");
    });

    // Release -> persisted under Root.
    cx.simulate_mouse_up(point(sib_b.center().x + px(30.), sib_b.center().y), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(
        store.lists().unwrap().iter().find(|l| l.id == sibling.id).unwrap().parent_id,
        Some(root.id)
    );

    // Drag Sibling left (-30 px) inside its own row -> outdents back to root.
    let sib_nested_b = cx.debug_bounds(format!("lists-item-list-{}", sibling.id).leak()).unwrap();
    cx.simulate_mouse_move(sib_nested_b.center(), None, modifiers);
    cx.simulate_mouse_down(sib_nested_b.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(sib_nested_b.center().x - px(6.), sib_nested_b.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.simulate_mouse_move(point(sib_nested_b.center().x - px(30.), sib_nested_b.center().y), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.simulate_mouse_up(point(sib_nested_b.center().x - px(30.), sib_nested_b.center().y), MouseButton::Left, modifiers);
    cx.run_until_parked();
    assert_eq!(
        store.lists().unwrap().iter().find(|l| l.id == sibling.id).unwrap().parent_id,
        None,
        "horizontal left drag should outdent Sibling back to root"
    );
}

#[gpui::test]
fn cross_project_task_drop_syncs_list_id_for_kind_and_complete_groups(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Root").unwrap();
    let sub = store.create_list("Sub").unwrap();
    store.set_list_parent(sub.id, Some(root.id)).unwrap();

    let root_task = store.add_task("Root task").unwrap();
    store.set_list(root_task.id, Some(root.id)).unwrap();
    let root_done = store.add_task("Root done").unwrap();
    store.set_list(root_done.id, Some(root.id)).unwrap();
    store.set_completed(root_done.id, true).unwrap();

    let sub_task = store.add_task("Sub task").unwrap();
    store.set_list(sub_task.id, Some(sub.id)).unwrap();
    let sub_task_2 = store.add_task("Sub task 2").unwrap();
    store.set_list(sub_task_2.id, Some(sub.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(root.id), cx);
        view
    });
    cx.run_until_parked();

    // Drop sub_task as a child of root_task with DropTarget::Kind(Kind::Task).
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.apply_task_drop(
                sub_task.id,
                task_rows::TaskDropPlan {
                    target_id: root_task.id,
                    after: false,
                    target_level: 1,
                    group_drop: Some(DropTarget::Kind(fern_core::Kind::Task)),
                    new_parent: Some(root_task.id),
                    order_target: None,
                    expand_parent: Some(root_task.id),
                },
                cx,
            );
        });
    });
    let moved = store.task(sub_task.id).unwrap().unwrap();
    assert_eq!(moved.list_id, Some(root.id), "Kind group drop must sync list_id to target task's list");
    assert_eq!(moved.parent_id, Some(root_task.id));

    // Drop sub_task_2 onto root_done with DropTarget::Complete.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.apply_task_drop(
                sub_task_2.id,
                task_rows::TaskDropPlan {
                    target_id: root_done.id,
                    after: false,
                    target_level: 0,
                    group_drop: Some(DropTarget::Complete),
                    new_parent: None,
                    order_target: Some((root_done.id, false)),
                    expand_parent: None,
                },
                cx,
            );
        });
    });
    let completed = store.task(sub_task_2.id).unwrap().unwrap();
    assert!(completed.is_completed());
    assert_eq!(completed.list_id, Some(root.id), "Complete group drop must sync list_id to target task's list");
}

#[gpui::test]
fn cached_archived_list_ids_tracks_transitive_archive_changes(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let parent = store.create_list("Parent").unwrap();
    let child = store.create_list("Child").unwrap();
    store.set_list_parent(child.id, Some(parent.id)).unwrap();
    let task = store.add_task("Nested task").unwrap();
    store.set_list(task.id, Some(child.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.run_until_parked();

    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(!v.is_list_archived(parent.id));
        assert!(!v.is_list_archived(child.id));
        assert!(!v.is_task_read_only(&store.task(task.id).unwrap().unwrap()));
    });

    store.set_list_archived(parent.id, true).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            assert!(v.is_list_archived(parent.id));
            assert!(v.is_list_archived(child.id), "child of archived parent must be cached as archived");
            assert!(v.is_task_read_only(&store.task(task.id).unwrap().unwrap()));
        });
    });

    store.set_list_archived(parent.id, false).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.reload(cx);
            assert!(!v.is_list_archived(parent.id));
            assert!(!v.is_list_archived(child.id));
        });
    });
}

#[gpui::test]
fn sidebar_project_icons_follow_active_children_and_keep_progress_aligned(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let parent = store.create_list("Work").unwrap();
    let child = store.add_list(&fern_core::ListDraft {
        name: "Design".into(),
        parent_id: Some(parent.id),
        ..Default::default()
    }).unwrap();
    let task = store.add_task("Sketch").unwrap();
    store.set_list(task.id, Some(child.id)).unwrap();
    let emoji = store.add_list(&fern_core::ListDraft {
        name: "Ideas".into(),
        icon: Some("⭐".into()),
        color: Some("#F97316".into()),
        ..Default::default()
    }).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1100.), px(900.)));
    cx.run_until_parked();
    let parent_ring: &str = format!("project-ring-{}", parent.id).leak();
    let parent_folder: &str = format!("project-icon-folder-{}", parent.id).leak();
    let child_list: &str = format!("project-icon-list-{}", child.id).leak();
    let emoji_icon: &str = format!("project-ring-{}", emoji.id).leak();
    let initial = cx.debug_bounds(parent_ring).unwrap();
    let star = cx.debug_bounds(emoji_icon).unwrap();
    assert!(cx.debug_bounds(parent_folder).is_none());

    store.update_preferences(|p| p.folder_list_icons = true).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload_external(cx)));
    cx.run_until_parked();
    let folder = cx.debug_bounds(parent_folder).unwrap();
    let list = cx.debug_bounds(child_list).unwrap();
    let progress = cx.debug_bounds(parent_ring).unwrap();
    let nested_progress = cx.debug_bounds(format!("project-ring-{}", child.id).leak()).unwrap();
    let dot = cx.debug_bounds(format!("lists-dot-list-{}", emoji.id).leak()).unwrap();
    assert_eq!(folder.left(), initial.left());
    assert_eq!(list.left() - folder.left(), px(12.));
    assert!(progress.left() > list.right());
    assert_eq!(progress.center().x, nested_progress.center().x);
    assert!((progress.center().x - dot.center().x).abs() <= px(1.));
    assert_eq!(cx.debug_bounds(emoji_icon).unwrap(), star);
    assert!(cx.debug_bounds(format!("project-icon-list-{}", emoji.id).leak()).is_none());

    let fold = cx.debug_bounds(format!("project-fold-{}", parent.id).leak()).unwrap();
    cx.simulate_click(fold.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds(child_list).is_none());
    assert!(cx.debug_bounds(parent_folder).is_some());
    assert_eq!(cx.debug_bounds(parent_ring).unwrap().center().x, progress.center().x);

    store.set_list_archived(child.id, true).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload_external(cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds(parent_folder).is_none());
    assert!(cx.debug_bounds(format!("project-icon-list-{}", parent.id).leak()).is_some());
}

#[gpui::test]
fn sidebar_color_dots_align_across_zero_and_nonzero_counts(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let emoji_proj = store
        .add_list(&fern_core::ListDraft {
            name: "Rocket".into(),
            icon: Some("🚀".into()),
            color: Some("#2ecc71".into()),
            ..Default::default()
        })
        .unwrap();
    store.add_tag("Urgent", Some("#e15b64"), None).unwrap();
    store.add_tag("SubQuiet", Some("#f59e0b"), Some("Urgent")).unwrap();
    store.add_tag("Quiet", Some("#4a90e2"), None).unwrap();
    store.add_tag("Plain", None, None).unwrap();
    let t = store.add_task("Tagged task").unwrap();
    store.set_tags(t.id, &["Urgent".to_owned()]).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (_view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    let urgent_dot = cx.debug_bounds("lists-dot-tag-Urgent").expect("colored tag with count 1 has dot");
    let sub_dot = cx.debug_bounds("lists-dot-tag-SubQuiet").expect("indented colored sub-tag with count 0 has dot");
    let quiet_dot = cx.debug_bounds("lists-dot-tag-Quiet").expect("colored tag with count 0 has dot");
    let proj_dot = cx
        .debug_bounds(format!("lists-dot-list-{}", emoji_proj.id).leak())
        .expect("emoji project with color has dot");
    assert!(
        cx.debug_bounds("lists-dot-tag-Plain").is_none(),
        "uncolored tag must not render a stray gray dot"
    );
    assert!(
        (urgent_dot.left() - quiet_dot.left()).abs() <= px(1.),
        "color dots must stay vertically aligned whether count is 0 or > 0: urgent={urgent_dot:?}, quiet={quiet_dot:?}"
    );
    assert!(
        (urgent_dot.left() - sub_dot.left()).abs() <= px(1.),
        "indented sub-tag dot must align in the exact same column: urgent={urgent_dot:?}, sub={sub_dot:?}"
    );
    assert!(
        (urgent_dot.left() - proj_dot.left()).abs() <= px(1.),
        "project and tag color dots must align in the same column: urgent={urgent_dot:?}, proj={proj_dot:?}"
    );
}

#[gpui::test]
fn postpone_overdue_preserves_multi_day_span_and_skips_active_ranges(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = chrono::Local::now().date_naive();
    let ended = store
        .create_task(
            fern_core::TaskDraft {
                title: "Ended 3-day range".into(),
                due_date: Some(today - Duration::days(4)),
                end_date: Some(today - Duration::days(2)),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let active = store
        .create_task(
            fern_core::TaskDraft {
                title: "Active range".into(),
                due_date: Some(today - Duration::days(1)),
                end_date: Some(today + Duration::days(2)),
                ..Default::default()
            },
            true,
        )
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut tv = TodoView::new(store.clone(), window, cx);
        tv.select_view(View::Today, window, cx);
        tv
    });
    cx.run_until_parked();

    // Postponing overdue tasks to today moves `ended` while preserving its 3-day duration,
    // and leaves `active` (still in range) completely untouched.
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.postpone_overdue(Some(today), cx)));
    cx.run_until_parked();

    let after_ended = store.task(ended.id).unwrap().unwrap();
    assert_eq!(after_ended.due_date, Some(today));
    assert_eq!(after_ended.end_date, Some(today + Duration::days(2)));
    let after_active = store.task(active.id).unwrap().unwrap();
    assert_eq!(after_active.due_date, Some(today - Duration::days(1)));
    assert_eq!(after_active.end_date, Some(today + Duration::days(2)));

    // Clearing overdue dates on an ended multi-day task clears BOTH due_date and end_date.
    store.move_dates(ended.id, today - Duration::days(5)).unwrap();
    cx.update(|_, cx| view.update(cx, |tv, cx| {
        tv.reload(cx);
        tv.postpone_overdue(None, cx);
    }));
    cx.run_until_parked();
    let cleared = store.task(ended.id).unwrap().unwrap();
    assert_eq!(cleared.due_date, None);
    assert_eq!(cleared.end_date, None);
}

#[gpui::test]
fn single_select_due_shortcuts_and_sidebar_drops_preserve_multiday_span(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let start_time = chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap();
    let end_time = chrono::NaiveTime::from_hms_opt(17, 30, 0).unwrap();
    let snooze_at = (today - Duration::days(3)).and_hms_opt(10, 0, 0).unwrap();

    let shortcut_span = store
        .create_task(
            fern_core::TaskDraft {
                title: "Shortcut range".into(),
                due_date: Some(today - Duration::days(5)),
                due_time: Some(start_time),
                end_date: Some(today - Duration::days(3)),
                end_time: Some(end_time),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    store.snooze_task(shortcut_span.id, snooze_at).unwrap();

    let drop_span = store
        .create_task(
            fern_core::TaskDraft {
                title: "Drop range".into(),
                due_date: Some(today - Duration::days(4)),
                due_time: Some(start_time),
                end_date: Some(today - Duration::days(2)),
                end_time: Some(end_time),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    store.snooze_task(drop_span.id, snooze_at).unwrap();

    let single_block = store.add_task("Timed single block").unwrap();
    store
        .resize_timed_range(single_block.id, today - Duration::days(2), start_time, end_time, None)
        .unwrap();
    store.snooze_task(single_block.id, snooze_at).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut tv = TodoView::new(store.clone(), window, cx);
        tv.select_view(View::All, window, cx);
        tv
    });
    cx.run_until_parked();

    // 1. Single-selected keyboard shortcuts (SetToday, SetTomorrow, SetNextWeek, ClearDate)
    // must shift multi-day spans together and clear stale snoozes.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.select(shortcut_span.id, cx);
            window.focus(&tv.list_focus, cx);
        });
        window.dispatch_action(Box::new(crate::actions::SetToday), cx);
    });
    cx.run_until_parked();
    let after_today = store.task(shortcut_span.id).unwrap().unwrap();
    assert_eq!(after_today.due_date, Some(today));
    assert_eq!(after_today.end_date, Some(today + Duration::days(2)));
    assert_eq!(after_today.due_time, Some(start_time));
    assert_eq!(after_today.end_time, Some(end_time));
    assert_eq!(after_today.snoozed_until, None);

    cx.update(|window, cx| {
        view.update(cx, |tv, cx| window.focus(&tv.list_focus, cx));
        window.dispatch_action(Box::new(crate::actions::SetTomorrow), cx);
    });
    cx.run_until_parked();
    let after_tomorrow = store.task(shortcut_span.id).unwrap().unwrap();
    assert_eq!(after_tomorrow.due_date, Some(today + Duration::days(1)));
    assert_eq!(after_tomorrow.end_date, Some(today + Duration::days(3)));
    assert_eq!(after_tomorrow.due_time, Some(start_time));
    assert_eq!(after_tomorrow.end_time, Some(end_time));

    cx.update(|window, cx| {
        view.update(cx, |tv, cx| window.focus(&tv.list_focus, cx));
        window.dispatch_action(Box::new(crate::actions::SetNextWeek), cx);
    });
    cx.run_until_parked();
    let after_next_week = store.task(shortcut_span.id).unwrap().unwrap();
    assert_eq!(after_next_week.due_date, Some(today + Duration::days(7)));
    assert_eq!(after_next_week.end_date, Some(today + Duration::days(9)));

    cx.update(|window, cx| {
        view.update(cx, |tv, cx| window.focus(&tv.list_focus, cx));
        window.dispatch_action(Box::new(crate::actions::ClearDate), cx);
    });
    cx.run_until_parked();
    let after_clear = store.task(shortcut_span.id).unwrap().unwrap();
    assert_eq!(after_clear.due_date, None);
    assert_eq!(after_clear.due_time, None);
    assert_eq!(after_clear.end_date, None);
    assert_eq!(after_clear.end_time, None);

    // 2. Sidebar drops onto Today / Tomorrow / Next7Days / Day(d) preserve multi-day span & clear snooze.
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Today, drop_span.id, cx)));
    cx.run_until_parked();
    let dropped_today = store.task(drop_span.id).unwrap().unwrap();
    assert_eq!(dropped_today.due_date, Some(today));
    assert_eq!(dropped_today.end_date, Some(today + Duration::days(2)));
    assert_eq!(dropped_today.due_time, Some(start_time));
    assert_eq!(dropped_today.end_time, Some(end_time));
    assert_eq!(dropped_today.snoozed_until, None);

    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Tomorrow, drop_span.id, cx)));
    cx.run_until_parked();
    let dropped_tomorrow = store.task(drop_span.id).unwrap().unwrap();
    assert_eq!(dropped_tomorrow.due_date, Some(today + Duration::days(1)));
    assert_eq!(dropped_tomorrow.end_date, Some(today + Duration::days(3)));

    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Next7Days, drop_span.id, cx)));
    cx.run_until_parked();
    let dropped_next7 = store.task(drop_span.id).unwrap().unwrap();
    assert_eq!(dropped_next7.due_date, Some(today));
    assert_eq!(dropped_next7.end_date, Some(today + Duration::days(2)));

    let target_day = today + Duration::days(10);
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Day(target_day), drop_span.id, cx)));
    cx.run_until_parked();
    let dropped_day = store.task(drop_span.id).unwrap().unwrap();
    assert_eq!(dropped_day.due_date, Some(target_day));
    assert_eq!(dropped_day.end_date, Some(target_day + Duration::days(2)));
    assert_eq!(dropped_day.due_time, Some(start_time));
    assert_eq!(dropped_day.end_time, Some(end_time));

    // 3. Single-day timed block keeps its end_time across both keyboard shortcut and sidebar drop.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.select(single_block.id, cx);
            window.focus(&tv.list_focus, cx);
        });
        window.dispatch_action(Box::new(crate::actions::SetTomorrow), cx);
    });
    cx.run_until_parked();
    let block_after_shortcut = store.task(single_block.id).unwrap().unwrap();
    assert_eq!(block_after_shortcut.due_date, Some(today + Duration::days(1)));
    assert_eq!(block_after_shortcut.end_date, None);
    assert_eq!(block_after_shortcut.due_time, Some(start_time));
    assert_eq!(block_after_shortcut.end_time, Some(end_time));
    assert_eq!(block_after_shortcut.snoozed_until, None);

    cx.update(|_, cx| {
        view.update(cx, |tv, cx| tv.drop_on_view(View::Day(today + Duration::days(4)), single_block.id, cx));
    });
    cx.run_until_parked();
    let block_after_drop = store.task(single_block.id).unwrap().unwrap();
    assert_eq!(block_after_drop.due_date, Some(today + Duration::days(4)));
    assert_eq!(block_after_drop.end_date, None);
    assert_eq!(block_after_drop.due_time, Some(start_time));
    assert_eq!(block_after_drop.end_time, Some(end_time));
}

#[gpui::test]
fn kanban_card_due_shortcuts_and_sidebar_drops_sync_card_detail(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let start_time = chrono::NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    let end_time = chrono::NaiveTime::from_hms_opt(16, 0, 0).unwrap();
    let snooze_at = (today - Duration::days(2)).and_hms_opt(9, 0, 0).unwrap();

    let span = store
        .create_task(
            fern_core::TaskDraft {
                title: "Kanban multi-day".into(),
                due_date: Some(today - Duration::days(4)),
                due_time: Some(start_time),
                end_date: Some(today - Duration::days(2)),
                end_time: Some(end_time),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    store.snooze_task(span.id, snooze_at).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let observer = cx.update(|cx| cx.new(|_| ()));
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut tv = TodoView::new(store.clone(), window, cx);
        tv.select_view(View::All, window, cx);
        tv.set_layout(true, false, cx);
        tv.open_card(span.id, cx);
        tv
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            assert_eq!(tv.selected, None);
            assert_eq!(tv.card, Some(span.id));
            window.focus(&tv.list_focus, cx);
        });
        window.dispatch_action(Box::new(crate::actions::SetToday), cx);
    });
    cx.run_until_parked();
    let after_today = store.task(span.id).unwrap().unwrap();
    assert_eq!(after_today.due_date, Some(today));
    assert_eq!(after_today.end_date, Some(today + Duration::days(2)));
    assert_eq!(after_today.due_time, Some(start_time));
    assert_eq!(after_today.end_time, Some(end_time));
    assert_eq!(after_today.snoozed_until, None);
    cx.update(|_, cx| {
        assert!(
            crate::data_version::changed_elsewhere(observer.entity_id(), cx),
            "single-select shortcut must emit DataVersion notification for secondary windows"
        );
    });

    // Dropping the open Kanban card onto a sidebar date view updates the span and keeps card open.
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Tomorrow, span.id, cx)));
    cx.run_until_parked();
    let after_drop = store.task(span.id).unwrap().unwrap();
    assert_eq!(after_drop.due_date, Some(today + Duration::days(1)));
    assert_eq!(after_drop.end_date, Some(today + Duration::days(3)));
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.card, Some(span.id));
        assert_eq!(tv.card_detail.read(cx).task_id(), Some(span.id));
    });

    // Dropping the open Kanban card onto Trash closes the open card popover cleanly.
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Trash, span.id, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.card, None, "trashing open Kanban card must close card popover");
        assert_eq!(tv.card_detail.read(cx).task_id(), None);
        assert!(tv.error.is_none());
    });

    // Dropping a deleted/missing task ID onto a date view exits cleanly without an error banner.
    let ghost_id = fern_core::Id::now_v7();
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Today, ghost_id, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            view.read(cx).error.is_none(),
            "dropping a missing task ID on a sidebar date view must not show an error banner"
        );
    });
}

#[gpui::test]
fn rescheduling_selected_task_out_of_today_advances_or_clears_detail_panel(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = TodoView::today();
    let future = today + Duration::days(2);
    store.set_setting("show_completed:today", "0").unwrap();

    let t3 = store.add_task("Third today").unwrap();
    let t2 = store.add_task("Second today").unwrap();
    let t1 = store.add_task("First today").unwrap();
    for task in [&t1, &t2, &t3] {
        store.set_due(task.id, Some(today), None).unwrap();
    }
    // Subtask without a due date (not in Today) under t3.
    let sub = store.add_subtask(t3.id, "Unscheduled subtask").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut tv = TodoView::new(store.clone(), window, cx);
        tv.select_view(View::Today, window, cx);
        tv
    });
    cx.simulate_resize(gpui::size(px(1280.), px(960.)));
    cx.run_until_parked();

    let order = cx.update(|_, cx| view.read(cx).visible_task_ids(i18n::t(cx), cx));
    assert_eq!(order.len(), 3);
    let [first, second, third] = [order[0], order[1], order[2]];

    // 1. Reschedule the first visible task to a future day via TaskDetail update (store + reload):
    // it must leave both the list and the right-hand detail panel, advancing to its neighbor.
    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.select(first, cx);
        });
    });
    cx.run_until_parked();
    store.set_due(first, Some(future), None).unwrap();
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.reload(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert!(!tv.tasks.iter().any(|t| t.id == first));
        assert_eq!(tv.selected, Some(second));
        assert_eq!(tv.detail.read(cx).task_id(), Some(second));
    });

    // 2. Reschedule via keyboard shortcut (SetNextWeek) in Today:
    // must advance to the remaining visible task instead of re-selecting the moved task.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| window.focus(&tv.list_focus, cx));
        window.dispatch_action(Box::new(crate::actions::SetNextWeek), cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert!(!tv.tasks.iter().any(|t| t.id == second));
        assert_eq!(tv.selected, Some(third));
        assert_eq!(tv.detail.read(cx).task_id(), Some(third));
    });

    // 3. Opening an out-of-view subtask from the detail panel and editing it keeps it open.
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.select(sub.id, cx)));
    cx.run_until_parked();
    store.set_priority(sub.id, Priority::High).unwrap();
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.reload(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.selected, Some(sub.id));
        assert_eq!(tv.detail.read(cx).task_id(), Some(sub.id));
    });

    // 4. Clearing the due date of the last remaining Today task clears the detail panel to None.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.select(third, cx);
            window.focus(&tv.list_focus, cx);
        });
        window.dispatch_action(Box::new(crate::actions::ClearDate), cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert!(tv.tasks.is_empty());
        assert_eq!(tv.selected, None);
        assert_eq!(tv.detail.read(cx).task_id(), None);
    });

    // 5. Completing a non-repeating task in Today (with show_completed=false) keeps it open in detail.
    let done_task = store.add_task("Finish me").unwrap();
    store.set_due(done_task.id, Some(today), None).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.reload(cx);
            tv.select(done_task.id, cx);
        });
    });
    cx.run_until_parked();
    store.set_completed(done_task.id, true).unwrap();
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.reload(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.selected, Some(done_task.id));
        assert_eq!(tv.detail.read(cx).task_id(), Some(done_task.id));
    });

    // 6. Rescheduling an open Kanban card out of Today closes the card popover.
    let board_task = store.add_task("Board today").unwrap();
    store.set_due(board_task.id, Some(today), None).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.set_layout(true, false, cx);
            tv.reload(cx);
            tv.open_card(board_task.id, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.drop_on_view(View::Day(future), board_task.id, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.card, None);
        assert_eq!(tv.card_detail.read(cx).task_id(), None);
    });
}

#[gpui::test]
fn mini_calendar_today_button_navigates_to_today_and_this_month(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = TodoView::today();
    let this_month = crate::calendar::month_start(today);
    let prev_month = crate::calendar::add_months(this_month, -1);

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.run_until_parked();

    // Shift the mini calendar to the previous month and select a day in that month.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.mini_action(lists_panel::MiniAction::Shift(-1), window, cx);
            tv.select_view(View::Day(prev_month), window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.mini_month, prev_month);
        assert_eq!(tv.view, View::Day(prev_month));
    });

    // Clicking "Today" resets the mini calendar to this month AND navigates to View::Today.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| tv.mini_action(lists_panel::MiniAction::Today, window, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.mini_month, this_month);
        assert_eq!(tv.view, View::Today);
    });
}

#[gpui::test]
fn kanban_typing_never_shifts_focus_or_drops_space_across_all_inputs(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Board").unwrap();
    let sec_a = store.add_list_section(Some(list.id), "Todo").unwrap();
    let t1 = store.add_task("First card").unwrap();
    store.set_list(t1.id, Some(list.id)).unwrap();
    store.set_section(t1.id, Some(sec_a.id)).unwrap();
    let t2 = store.add_task("Second card").unwrap();
    store.set_list(t2.id, Some(list.id)).unwrap();
    store.set_section(t2.id, Some(sec_a.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        let errors = crate::keymap::load_default(&assets::Assets, cx).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut tv = TodoView::new(store.clone(), window, cx);
        tv.select_view(View::List(list.id), window, cx);
        tv.set_layout(true, false, cx);
        tv
    });
    cx.simulate_resize(gpui::size(px(1200.), px(760.)));
    cx.run_until_parked();

    let assert_typing_unintercepted = |cx: &mut gpui::VisualTestContext, label: &str| {
        let key_down = |keystroke: gpui::Keystroke| {
            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke,
                is_held: false,
                prefer_character_input: false,
            })
        };
        let os_space = gpui::Keystroke {
            key: "space".into(),
            key_char: Some(" ".into()),
            modifiers: Modifiers::none(),
        };
        let shift_space = gpui::Keystroke {
            key: "space".into(),
            key_char: Some(" ".into()),
            modifiers: Modifiers { shift: true, ..Modifiers::none() },
        };
        let key_j = gpui::Keystroke {
            key: "j".into(),
            key_char: Some("j".into()),
            modifiers: Modifiers::none(),
        };
        let key_ru_o = gpui::Keystroke {
            key: "j".into(),
            key_char: Some("о".into()),
            modifiers: Modifiers::none(),
        };
        let key_k = gpui::Keystroke {
            key: "k".into(),
            key_char: Some("k".into()),
            modifiers: Modifiers::none(),
        };
        let shift_enter = gpui::Keystroke::parse("shift-enter").unwrap();
        let alt_1 = gpui::Keystroke::parse("alt-1").unwrap();
        cx.update(|window, cx| {
            assert!(window.dispatch_event(key_down(os_space), cx).propagate, "{label}: OS space must not be consumed by TaskList");
            assert!(window.dispatch_event(key_down(shift_space), cx).propagate, "{label}: Shift+Space must not be consumed");
            assert!(window.dispatch_event(key_down(key_j), cx).propagate, "{label}: 'j' must not trigger SelectNext");
            assert!(window.dispatch_event(key_down(key_ru_o), cx).propagate, "{label}: Russian 'о' on physical J must not trigger SelectNext");
            assert!(window.dispatch_event(key_down(key_k), cx).propagate, "{label}: 'k' must not trigger SelectPrevious");
            assert!(window.dispatch_event(key_down(shift_enter), cx).propagate, "{label}: Shift+Enter must not trigger AddSubtask");
            assert!(window.dispatch_event(key_down(alt_1), cx).propagate, "{label}: Alt+1 must not alter task priority");
        });
    };

    let type_real_os_chars = |cx: &mut gpui::VisualTestContext, text: &str| {
        cx.update(|window, cx| {
            for ch in text.chars() {
                let ks = if ch == ' ' {
                    gpui::Keystroke {
                        key: "space".into(),
                        key_char: Some(" ".into()),
                        modifiers: Modifiers::none(),
                    }
                } else {
                    let s = ch.to_string();
                    gpui::Keystroke {
                        key: s.to_lowercase(),
                        key_char: Some(s),
                        modifiers: Modifiers::none(),
                    }
                };
                window.dispatch_keystroke(ks, cx);
            }
        });
    };

    // 1. Kanban board-task-card (title + notes + non-input click isolation).
    cx.update(|_, cx| view.update(cx, |tv, cx| tv.open_card(t1.id, cx)));
    cx.run_until_parked();
    let title_pos = cx.debug_bounds("task-detail-title").expect("card title").center();
    cx.simulate_mouse_move(title_pos, None, Modifiers::default());
    cx.simulate_click(title_pos, Modifiers::default());
    cx.run_until_parked();
    assert_typing_unintercepted(cx, "board-task-card title");
    type_real_os_chars(cx, " just works");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.card, Some(t1.id), "typing 'j' and space in card title must not jump to next card");
        assert_eq!(tv.card_detail.read(cx).task_title(), Some("First card just works"));
        assert!(!store.task(t1.id).unwrap().unwrap().is_completed());
        assert!(!store.task(t1.id).unwrap().unwrap().is_deleted());
    });
    // Empty-stack Undo while focused in card title must not undo unrelated TaskList actions.
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).card, Some(t1.id)));

    // Clicking card header/non-input area keeps focus in card_focus and blocks SelectNext/ToggleComplete.
    let header_pos = cx.debug_bounds("task-detail-header").expect("card header").center();
    cx.simulate_mouse_move(header_pos, None, Modifiers::default());
    cx.simulate_click(header_pos, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("j space");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).card, Some(t1.id), "clicking card header must not let j jump tasks");
        assert!(!store.task(t1.id).unwrap().unwrap().is_completed(), "clicking card header must not let space complete task");
    });

    // Escape closes the card and restores focus to the Kanban board.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let tv = view.read(cx);
        assert_eq!(tv.card, None);
        assert!(tv.list_focus.is_focused(window));
    });

    // 2. Inline card title editing (`title_edit`).
    cx.update(|window, cx| view.update(cx, |tv, cx| tv.start_title_edit(t1.id, None, window, cx)));
    cx.run_until_parked();
    assert_typing_unintercepted(cx, "kanban title_edit");
    type_real_os_chars(cx, " j k");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.task(t1.id).unwrap().unwrap().title.ends_with(" j k"));
    assert!(!store.task(t1.id).unwrap().unwrap().is_completed());
    cx.update(|_, cx| assert_eq!(view.read(cx).card, None));

    // 3. Column quick-add (`kanban.quick_adds`).
    let col_key = format!("sec:{}", sec_a.id);
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.toggle_kanban_quick_add(cx);
            let (_, input) = tv.kanban.quick_adds.get(&col_key).expect("quick add exists");
            window.focus(&input.focus_handle(cx), cx);
        });
    });
    cx.run_until_parked();
    assert_typing_unintercepted(cx, "kanban quick_adds");
    type_real_os_chars(cx, "buy jam and juice");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.tasks().unwrap().iter().any(|t| t.title == "buy jam and juice"));
    cx.update(|_, cx| assert_eq!(view.read(cx).card, None));

    // 4. Temporary column add (`kanban.column_add`).
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.toggle_kanban_quick_add(cx);
            tv.start_column_add(
                col_key.clone(),
                DropTarget::Section { list: Some(list.id), section: Some(sec_a.id) },
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert_typing_unintercepted(cx, "kanban column_add");
    type_real_os_chars(cx, "jump rope");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.tasks().unwrap().iter().any(|t| t.title == "jump rope"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    // 5. Section rename and new section inputs.
    cx.update(|window, cx| view.update(cx, |tv, cx| tv.start_kanban_section_rename(sec_a.id, window, cx)));
    cx.run_until_parked();
    assert_typing_unintercepted(cx, "kanban section_rename");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| assert!(view.read(cx).list_focus.is_focused(window)));

    cx.update(|window, cx| view.update(cx, |tv, cx| tv.start_new_section(window, cx)));
    cx.run_until_parked();
    assert_typing_unintercepted(cx, "kanban new_section");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| assert!(view.read(cx).list_focus.is_focused(window)));
}

#[gpui::test]
fn kanban_subprojects_show_empty_nested_dnd_quick_add_navigation_menu_and_grouping(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Product").unwrap();
    let sec_a = store.add_list_section(Some(root.id), "Backlog").unwrap();
    let sub_empty = store.create_list("Frontend").unwrap();
    store.set_list_parent(sub_empty.id, Some(root.id)).unwrap();
    let sub_parent = store.create_list("Backend").unwrap();
    store.set_list_parent(sub_parent.id, Some(root.id)).unwrap();
    let sub_nested = store.create_list("Auth").unwrap();
    store.set_list_parent(sub_nested.id, Some(sub_parent.id)).unwrap();
    let sub_archived = store.create_list("Legacy").unwrap();
    store.set_list_parent(sub_archived.id, Some(root.id)).unwrap();
    store.set_list_archived(sub_archived.id, true).unwrap();

    let t_root = store.add_task("Spec").unwrap();
    store.set_list(t_root.id, Some(root.id)).unwrap();
    store.set_section(t_root.id, Some(sec_a.id)).unwrap();

    let t_nested = store.add_task("OAuth flow").unwrap();
    store.set_list(t_nested.id, Some(sub_nested.id)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut tv = TodoView::new(store.clone(), window, cx);
        tv.select_view(View::List(root.id), window, cx);
        tv.set_layout(true, false, cx);
        tv
    });
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();

    // 1. All active subprojects (including empty Frontend) appear in tree order; archived Legacy is omitted;
    //    nested Auth shows relative parent hint "Backend" without duplicating root "Product".
    cx.update(|_, cx| {
        let tv = view.read(cx);
        let cols = tv.board_columns(i18n::t(cx), cx);
        let keys: Vec<&str> = cols.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                format!("sec:{}", sec_a.id),
                format!("sub:{}", sub_empty.id),
                format!("sub:{}", sub_parent.id),
                format!("sub:{}", sub_nested.id),
            ],
            "Kanban must render root sections followed by all active subprojects including empty ones"
        );
        let nested_col = cols.iter().find(|c| c.key == format!("sub:{}", sub_nested.id)).unwrap();
        assert_eq!(nested_col.title, "Auth");
        assert_eq!(
            nested_col.subproject.as_ref().and_then(|m| m.parent_hint.as_deref()),
            Some("Backend"),
            "nested subproject hint must be relative to current project, not repeating Product"
        );
        assert_eq!(nested_col.open_count(), 1);
    });

    // 2. Quick-add in an empty subproject column creates a task directly inside that subproject.
    let empty_sub_key = format!("sub:{}", sub_empty.id);
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.toggle_kanban_quick_add(cx);
            let (_, input) = tv
                .kanban
                .quick_adds
                .get(&empty_sub_key)
                .expect("empty subproject column must have its own quick-add input");
            window.focus(&input.focus_handle(cx), cx);
        });
    });
    cx.run_until_parked();
    cx.simulate_input("Build header");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let created = store
        .tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Build header")
        .expect("task created via empty subproject quick-add");
    assert_eq!(created.list_id, Some(sub_empty.id));
    assert_eq!(created.section_id, None);

    // 3. Dragging / dropping a root task into a subproject column moves it and clears root section_id,
    //    and moving a subproject task back into a root section restores root list_id + section_id.
    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.drop_on_column(t_root.id, DropTarget::List(Some(sub_parent.id)), cx);
        });
    });
    let moved_to_sub = store.task(t_root.id).unwrap().unwrap();
    assert_eq!(moved_to_sub.list_id, Some(sub_parent.id));
    assert_eq!(moved_to_sub.section_id, None);

    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.drop_on_column(
                t_root.id,
                DropTarget::Section { list: Some(root.id), section: Some(sec_a.id) },
                cx,
            );
        });
    });
    let moved_back = store.task(t_root.id).unwrap().unwrap();
    assert_eq!(moved_back.list_id, Some(root.id));
    assert_eq!(moved_back.section_id, Some(sec_a.id));

    // Dropping onto an archived subproject target is blocked.
    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.drop_on_column(t_root.id, DropTarget::List(Some(sub_archived.id)), cx);
        });
    });
    assert_eq!(store.task(t_root.id).unwrap().unwrap().list_id, Some(root.id));

    // 4. Toggling show_subprojects_in_list invalidates the Kanban cache and hides subproject columns immediately.
    cx.update(|_, cx| {
        view.update(cx, |tv, cx| {
            tv.save_preferences(|p| p.show_subprojects_in_list = false, cx);
            let cols = tv.board_columns(i18n::t(cx), cx);
            assert_eq!(cols.len(), 1);
            assert_eq!(cols[0].key, format!("sec:{}", sec_a.id));
            assert!(!tv.kanban.quick_adds.contains_key(&empty_sub_key));

            tv.save_preferences(|p| p.show_subprojects_in_list = true, cx);
            let cols_restored = tv.board_columns(i18n::t(cx), cx);
            assert_eq!(cols_restored.len(), 4);
        });
    });
    cx.run_until_parked();

    // 5. GroupBy::List in Kanban orders projects hierarchically with disambiguated path labels.
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.select_view(View::All, window, cx);
            tv.set_layout(true, false, cx);
            tv.set_sort(None, Some(GroupBy::List), window, cx);
            let cols = tv.board_columns(i18n::t(cx), cx);
            let titles: Vec<&str> = cols.iter().map(|c| c.title.as_str()).collect();
            assert_eq!(
                titles,
                vec!["Product", "Product / Frontend", "Product / Backend / Auth"],
                "GroupBy::List in Kanban must use hierarchical ListTree order and path labels"
            );
        });
    });

    // 6. Clicking a subproject column's menu button opens its ListMenuTarget::List menu,
    //    and clicking the subproject header navigates into View::List(sub_id).
    cx.update(|window, cx| {
        view.update(cx, |tv, cx| {
            tv.select_view(View::List(root.id), window, cx);
            tv.set_layout(true, false, cx);
            tv.set_sort(None, Some(GroupBy::Custom), window, cx);
        });
    });
    cx.run_until_parked();
    let menu_sel: &'static str = format!("kanban-subproject-menu-{}", sub_empty.id).leak();
    let menu_pos = cx.debug_bounds(menu_sel).expect("subproject column menu button").center();
    cx.simulate_mouse_move(menu_pos, None, Modifiers::default());
    cx.simulate_mouse_down(menu_pos, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(menu_pos, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(matches!(
            view.read(cx).overlays.list_menu,
            Some((ListMenuTarget::List(id), _)) if id == sub_empty.id
        ));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    let header_sel: &'static str = format!("kanban-subproject-{}", sub_empty.id).leak();
    let header_pos = cx.debug_bounds(header_sel).expect("subproject column header").center();
    cx.simulate_mouse_move(header_pos, None, Modifiers::default());
    cx.simulate_click(header_pos, Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).view, View::List(sub_empty.id));
    });
}

#[gpui::test]
fn kanban_roundtrip_and_adding_task_in_list_view_never_duplicates_not_sectioned(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Root").unwrap();
    let _sub = store
        .add_list(&fern_core::ListDraft {
            name: "Trovies".into(),
            parent_id: Some(root.id),
            ..Default::default()
        })
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(root.id), cx);
        view.set_layout(true, false, cx);
        view.set_layout(false, false, cx);
        view
    });
    cx.run_until_parked();

    // Add a task in List view after visiting Kanban.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            let added = v.add_task("Заканчивается домен", cx).expect("task added");
            let saved = store.task(added.id).unwrap().unwrap();
            assert_eq!(saved.list_id, Some(root.id));
            assert_eq!(saved.section_id, None);
            v.reload(cx);
        });
    });
    cx.run_until_parked();

    // No real sections were created, so List view shows no "Без раздела" header at all.
    assert!(store.list_sections(Some(root.id)).unwrap().is_empty());
    cx.update(|_, cx| {
        let v = view.read(cx);
        let strings = i18n::t(cx);
        let rows = v.rows(strings, cx);
        let not_sec_count = rows
            .iter()
            .filter(|r| matches!(r, Row::Day { label, .. } if label == strings.not_sectioned))
            .count();
        assert_eq!(not_sec_count, 0, "flat list with no real sections must not show any 'Без раздела' header");
    });

    // Adding a real section shows "Без раздела" exactly once (for the unsectioned task), plus the real section.
    store.add_list_section(Some(root.id), "В работе").unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        let strings = i18n::t(cx);
        let rows = v.rows(strings, cx);
        let not_sec_count = rows
            .iter()
            .filter(|r| matches!(r, Row::Day { label, .. } if label == strings.not_sectioned))
            .count();
        assert_eq!(not_sec_count, 1, "list with real section + unsectioned task must show 'Без раздела' exactly once");
    });
}

#[gpui::test]
fn workflow_kanban_list_badge_wraps_cleanly_without_truncating_or_overflowing(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let list = store.create_list("Product Roadmap").unwrap();
    store.set_list_color(list.id, Some("#4772fa")).unwrap();

    // Crowded card: multi-day date range + deadline + reminder + checklist + list name.
    let crowded = store.add_task("Crowded workflow card").unwrap();
    store.set_list(crowded.id, Some(list.id)).unwrap();
    store.set_in_progress(crowded.id, true).unwrap();
    store.set_due(crowded.id, Some(today), None).unwrap();
    store.set_due_end(crowded.id, Some((today + chrono::Duration::days(11), None))).unwrap();
    store.set_deadline(crowded.id, Some(today + chrono::Duration::days(8))).unwrap();
    store.set_reminders(crowded.id, &[0]).unwrap();
    store.add_checklist_item(crowded.id, "Item 1", None).unwrap();
    store.add_checklist_item(crowded.id, "Item 2", None).unwrap();
    store.add_checklist_item(crowded.id, "Item 3", None).unwrap();

    // Sparse card: only deadline + list name (should fit on one line).
    let sparse = store.add_task("Sparse workflow card").unwrap();
    store.set_list(sparse.id, Some(list.id)).unwrap();
    store.set_deadline(sparse.id, Some(today + chrono::Duration::days(21))).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::All, cx);
        view.set_layout(true, false, cx);
        view.toggle_kanban_workflow(cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1200.), px(720.)));
    cx.run_until_parked();

    let crowded_card_sel: &'static str = format!("kanban-card-{}", crowded.id).leak();
    let crowded_badge_sel: &'static str = format!("kanban-list-badge-{}", crowded.id).leak();
    let crowded_card = cx.debug_bounds(crowded_card_sel).expect("crowded card bounds");
    let crowded_badge = cx.debug_bounds(crowded_badge_sel).expect("crowded list badge bounds");
    assert!(
        crowded_badge.right() <= crowded_card.right(),
        "list badge must not overflow card right edge: badge={crowded_badge:?}, card={crowded_card:?}"
    );
    assert!(
        crowded_badge.left() >= crowded_card.left(),
        "list badge must stay inside card left edge: badge={crowded_badge:?}, card={crowded_card:?}"
    );
    assert!(
        crowded_badge.size.width >= px(75.),
        "wrapped list badge must keep full width to display list name instead of truncating to ellipsis: {crowded_badge:?}"
    );

    let sparse_card_sel: &'static str = format!("kanban-card-{}", sparse.id).leak();
    let sparse_badge_sel: &'static str = format!("kanban-list-badge-{}", sparse.id).leak();
    let sparse_card = cx.debug_bounds(sparse_card_sel).expect("sparse card bounds");
    let sparse_badge = cx.debug_bounds(sparse_badge_sel).expect("sparse list badge bounds");
    assert!(sparse_badge.right() <= sparse_card.right());
    assert!(
        (sparse_badge.size.width - crowded_badge.size.width).abs() <= px(2.),
        "crowded badge should display the same full list name width as sparse badge: sparse={sparse_badge:?}, crowded={crowded_badge:?}"
    );
}

#[cfg(debug_assertions)]
#[gpui::test]
fn project_completed_menu_keeps_manual_positions_local_and_reversible(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Project").unwrap();
    let legacy_key = format!("show_completed:list:{}", list.id);
    store.set_setting(&legacy_key, "0").unwrap();
    let add = |title| {
        let task = store.add_task(title).unwrap();
        store.set_list(task.id, Some(list.id)).unwrap();
        task.id
    };
    let first = add("C");
    let middle = add("A");
    let last = add("B");
    store.move_task(middle, first, true).unwrap();
    store.move_task(last, middle, true).unwrap();
    store.set_completed(middle, true).unwrap();
    let (_, cursor) = store.changes_since(0).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(store.clone(), window, cx);
        v.set_view(View::List(list.id), cx);
        v.overlays.header_menu_open = true;
        v
    });
    cx.simulate_resize(gpui::size(px(1400.), px(1400.)));
    cx.run_until_parked();
    let ids = |v: &TodoView, cx: &App| v.visible_task_ids(i18n::t(cx), cx);
    cx.update(|_, cx| assert_eq!(ids(view.read(cx), cx), [first, last]));
    let button = cx.debug_bounds("completed-in-place").expect("manual project menu");
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            assert!(!v.overlays.header_menu_open);
            assert_eq!(ids(v, cx), [first, middle, last]);
            v.reload_inner(false, false, cx);
            assert_eq!(ids(v, cx), [first, middle, last]);
            v.set_sort(Some(SortBy::Title), None, window, cx);
            assert_eq!(ids(v, cx), [last, first]);
            v.set_sort(Some(SortBy::Custom), None, window, cx);
            v.set_layout(true, false, cx);
            assert_eq!(v.completed_display(), CompletedDisplay::Hidden);
            v.set_layout(false, true, cx);
            assert_eq!(v.completed_display(), CompletedDisplay::Hidden);
            v.set_layout(false, false, cx);
            assert_eq!(ids(v, cx), [first, middle, last]);
            v.set_completed_display(CompletedDisplay::Bottom, cx);
            assert_eq!(ids(v, cx), [first, last, middle]);
            v.select(middle, cx);
            v.set_completed_display(CompletedDisplay::Hidden, cx);
            assert_eq!(ids(v, cx), [first, last]);
            assert_ne!(v.selected, Some(middle));
            v.set_completed_display(CompletedDisplay::InPlace, cx);
            v.multi_selected = HashSet::from([first, middle, last]);
            v.set_completed_display(CompletedDisplay::Hidden, cx);
            assert_eq!(v.multi_selected, HashSet::from([first, last]));
            v.clear_multi_selection(cx);
            v.set_completed_display(CompletedDisplay::InPlace, cx);
        });
    });
    assert_eq!(store.setting(&legacy_key).unwrap().as_deref(), Some("0"));
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle(middle, false, cx);
            assert_eq!(ids(v, cx), [first, middle, last]);
            v.toggle(middle, true, cx);
            assert_eq!(ids(v, cx), [first, middle, last]);
            v.apply_undo(cx);
            assert_eq!(ids(v, cx), [first, middle, last]);
        });
    });
    assert!(!store.task(middle).unwrap().unwrap().is_completed());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn large_zoom_keeps_selected_task_and_restores_saved_panel_widths(cx: &mut TestAppContext) {
    use desktop_common::zoom::UiZoom;

    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Read the proposal").unwrap();
    store.set_setting("lists_width", "320").unwrap();
    store.set_setting("detail_width", "445").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        UiZoom::load(&store).install(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(900.), px(720.)));
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.save_preferences(|p| p.popup_details = false, cx);
            v.select(task.id, cx);
        });
        UiZoom::choose(&store, 150, cx);
    });
    // A GPUI TestWindow has no desktop backend. Supply its corresponding
    // logical viewport and monitor factor, then exercise the real list view.
    cx.simulate_resize(gpui::size(px(600.), px(480.)));
    cx.simulate_scale_factor_change(1.5);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.uses_popup_details());
        assert_eq!(v.detail.read(cx).task_id(), Some(task.id));
        assert!(!v.preferences.popup_details);
    });
    let row = cx.debug_bounds(format!("task-row-{}", task.id).leak()).unwrap();
    assert!(row.size.width > px(240.));
    cx.update(|_, cx| UiZoom::choose(&store, 100, cx));
    cx.simulate_resize(gpui::size(px(900.), px(720.)));
    cx.simulate_scale_factor_change(1.);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(!v.uses_popup_details());
        assert_eq!(v.selected, Some(task.id));
        assert_eq!((v.lists_width, v.detail_width), (320., 445.));
    });
    assert_eq!(store.setting("lists_width").unwrap().as_deref(), Some("320"));
    assert_eq!(store.setting("detail_width").unwrap().as_deref(), Some("445"));
}

#[gpui::test]
fn completion_and_order_replicate_but_display_and_zoom_stay_on_each_device(cx: &mut TestAppContext) {
    use desktop_common::zoom::UiZoom;
    use fern_core::sync::Change;

    // Round-trip the same JSON records the sync server relays. Neither profile
    // needs a server, credentials, or an existing on-disk database.
    fn relay(from: &Store, cursor: i64, to: &Store) -> i64 {
        let (updates, next) = from.changes_since(cursor).unwrap();
        let wire: Vec<_> = updates.iter().map(|c| Change::from_json(&c.to_json()).unwrap()).collect();
        to.apply_changes(&wire).unwrap();
        next
    }

    let mut peer = cx.new_app();
    let a = Rc::new(Store::open_in_memory().unwrap());
    let b = Rc::new(Store::open_in_memory().unwrap());
    let list = a.create_list("Migrating a project").unwrap().id;
    let first = a.add_task("First").unwrap().id;
    let second = a.add_task("Second").unwrap().id;
    a.set_list(first, Some(list)).unwrap();
    a.set_list(second, Some(list)).unwrap();
    a.move_task(second, first, true).unwrap();
    let a_cursor = relay(&a, 0, &b);
    b.set_setting(&format!("show_completed:list:{list}"), "0").unwrap();
    for app in [&mut *cx, &mut peer] {
        app.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            cx.set_reduce_motion(true);
        });
    }
    let (left, left_cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(a.clone(), window, cx);
        v.set_view(View::List(list), cx);
        v
    });
    let (right, right_cx) = peer.add_window_view(|window, cx| {
        let mut v = TodoView::new(b.clone(), window, cx);
        v.set_view(View::List(list), cx);
        v
    });
    left_cx.update(|_, cx| {
        UiZoom::choose(&a, 125, cx);
        left.update(cx, |v, cx| {
            v.set_completed_display(CompletedDisplay::InPlace, cx);
            assert!(a.changes_since(a_cursor).unwrap().0.is_empty());
            v.toggle(first, true, cx);
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), [first, second]);
        });
    });
    let a_cursor = relay(&a, a_cursor, &b);
    assert!(b.changes_since(0).unwrap().0.is_empty());
    assert!(b.task(first).unwrap().unwrap().is_completed());
    right_cx.update(|_, cx| {
        assert_eq!(UiZoom::current(cx), 100);
        assert_eq!(UiZoom::load(&b).factor(), 1.);
        right.update(cx, |v, cx| {
            v.reload_inner(false, false, cx);
            assert_eq!(v.completed_display(), CompletedDisplay::Hidden);
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), [second]);
            v.toggle(first, false, cx);
            b.move_task(second, first, false).unwrap();
            v.reload_inner(false, false, cx);
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), [second, first]);
        });
    });
    relay(&b, 0, &a);
    left_cx.update(|_, cx| {
        left.update(cx, |v, cx| {
            v.reload_inner(false, false, cx);
            assert_eq!(v.completed_display(), CompletedDisplay::InPlace);
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), [second, first]);
            assert_eq!(UiZoom::current(cx), 125);
        });
    });
    assert!(!a.task(first).unwrap().unwrap().is_completed());
    assert!(a.changes_since(a_cursor).unwrap().0.is_empty());
    peer.quit();
}

#[gpui::test]
fn completed_in_place_keeps_sections_subprojects_counts_and_drop_status(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let root = store.create_list("Root").unwrap();
    let sub = store.create_list("Sub").unwrap();
    store.set_list_parent(sub.id, Some(root.id)).unwrap();
    let sec = store.add_list_section(Some(sub.id), "Sprint").unwrap();
    let open = store.add_task("Open").unwrap().id;
    let done = store.add_task("Done").unwrap().id;
    let child = store.add_task("Child").unwrap().id;
    for id in [open, done] {
        store.set_list(id, Some(sub.id)).unwrap();
        store.set_section(id, Some(sec.id)).unwrap();
    }
    // As during a partial sync, the child still has no section of its own.
    store.set_list(child, Some(sub.id)).unwrap();
    store.set_parent(child, Some(done)).unwrap();
    store.set_completed(child, true).unwrap();
    store.set_completed(done, true).unwrap();
    store.move_task(done, open, false).unwrap();
    let finished = store.task(done).unwrap().unwrap().completed_at.unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(store.clone(), window, cx);
        v.set_view(View::List(root.id), cx);
        v
    });
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_completed_display(CompletedDisplay::InPlace, cx);
            let rows = v.rows(i18n::t(cx), cx);
            assert!(rows.iter().any(|row| matches!(row, Row::Subproject { task_count: 1, .. })));
            assert!(rows.iter().any(|row| matches!(row, Row::Day { label, count: 1, .. } if label == "Sprint")));
            assert!(rows.iter().any(|row| matches!(row, Row::Task { task, depth: 1, .. } if task.id == child)));
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), [done, child, open]);
            v.apply_task_drop(done, task_rows::TaskDropPlan {
                target_id: open,
                after: true,
                target_level: 0,
                new_parent: None,
                order_target: Some((open, true)),
                expand_parent: None,
                group_drop: Some(DropTarget::Section { list: Some(sub.id), section: Some(sec.id) }),
            }, cx);
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), [open, done, child]);
        });
    });
    let after = store.task(done).unwrap().unwrap();
    assert_eq!(after.completed_at, Some(finished));
    assert_eq!(after.section_id, Some(sec.id));
    let nested = store.task(child).unwrap().unwrap();
    assert_eq!(nested.parent_id, Some(done));
    assert_eq!(nested.section_id, None, "rendering should not write inferred sections");
}

#[gpui::test]
fn completed_subtasks_hide_completed_and_dnd_preserve_status(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Project").unwrap();
    let sec_a = store.add_list_section(Some(list.id), "Section A").unwrap();
    let sec_b = store.add_list_section(Some(list.id), "Section B").unwrap();

    // Parent A in Section A with:
    // - done_sub (completed subtask)
    // - open_grandchild (mixed synced tree: open -> closed -> open)
    // - open_sub (open sibling)
    let parent_a = store.add_task("Parent A").unwrap();
    store.set_list(parent_a.id, Some(list.id)).unwrap();
    store.set_section(parent_a.id, Some(sec_a.id)).unwrap();

    let done_sub = store.add_task("Done sub").unwrap();
    store.set_list(done_sub.id, Some(list.id)).unwrap();
    store.set_section(done_sub.id, Some(sec_a.id)).unwrap();
    store.link_parent(done_sub.id, parent_a.id).unwrap();
    store.set_completed(done_sub.id, true).unwrap();
    let original_done_at = store.task(done_sub.id).unwrap().unwrap().completed_at.expect("completed");

    // Set `parent_id` directly (as E2EE sync can produce) to simulate a synced `open -> closed -> open` subtree.
    let open_grandchild = store.add_task("Open grandchild").unwrap();
    store.set_list(open_grandchild.id, Some(list.id)).unwrap();
    store.set_section(open_grandchild.id, Some(sec_a.id)).unwrap();
    store.set_parent(open_grandchild.id, Some(done_sub.id)).unwrap();

    let open_sub = store.add_task("Open sub").unwrap();
    store.set_list(open_sub.id, Some(list.id)).unwrap();
    store.set_section(open_sub.id, Some(sec_a.id)).unwrap();
    store.link_parent(open_sub.id, parent_a.id).unwrap();

    let parent_b = store.add_task("Parent B").unwrap();
    store.set_list(parent_b.id, Some(list.id)).unwrap();
    store.set_section(parent_b.id, Some(sec_b.id)).unwrap();

    let done_root = store.add_task("Done root").unwrap();
    store.set_list(done_root.id, Some(list.id)).unwrap();
    store.set_section(done_root.id, Some(sec_a.id)).unwrap();
    store.set_completed(done_root.id, true).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(list.id), cx);
        view
    });
    cx.run_until_parked();

    // 1. Default view (show_completed = true): `done_sub` stays under `parent_a` in Section A,
    //    `open_grandchild` stays under `done_sub`, Section A count = 3 open tasks (not 4).
    cx.update(|_, cx| {
        view.read_with(cx, |v, cx| {
            let rows = v.rows(i18n::t(cx), cx);
            let sec_a_row = rows.iter().find_map(|r| match r {
                Row::Day { label, count, .. } if label == "Section A" => Some(*count),
                _ => None,
            });
            assert_eq!(sec_a_row, Some(3), "Section A count must count only open tasks");
            let task_depths: Vec<(Id, usize)> = rows
                .iter()
                .filter_map(|r| match r {
                    Row::Task { task, depth, .. } => Some((task.id, *depth)),
                    _ => None,
                })
                .collect();
            assert!(task_depths.contains(&(parent_a.id, 0)));
            assert!(task_depths.contains(&(done_sub.id, 1)));
            assert!(task_depths.contains(&(open_grandchild.id, 2)));
        });
    });

    // 2. Hide Completed (show_completed = false): hides `done_sub` and `done_root`, while
    //    keeping `open_grandchild` visible (never lost when its closed parent is hidden).
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle_view_flag("show_completed", true, cx);
            assert!(!v.view_flag("show_completed", true));
            let rows = v.rows(i18n::t(cx), cx);
            let visible_ids: Vec<Id> = rows
                .iter()
                .filter_map(|r| match r {
                    Row::Task { task, .. } => Some(task.id),
                    _ => None,
                })
                .collect();
            assert!(!visible_ids.contains(&done_sub.id), "Hide Completed must hide completed subtasks");
            assert!(!visible_ids.contains(&done_root.id), "Hide Completed must hide standalone completed tasks");
            assert!(visible_ids.contains(&parent_a.id));
            assert!(
                visible_ids.contains(&open_grandchild.id),
                "Hide Completed must not lose open descendants under a hidden completed parent"
            );
            v.toggle_view_flag("show_completed", true, cx);
            assert!(v.view_flag("show_completed", true));
        });
    });

    // 3. apply_task_drop: moving/reordering `done_sub` under `parent_b` in Section B must
    //    preserve its completion status and timestamp (not unconditionally reopen it).
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.apply_task_drop(
                done_sub.id,
                task_rows::TaskDropPlan {
                    target_id: parent_b.id,
                    after: true,
                    target_level: 1,
                    new_parent: Some(parent_b.id),
                    order_target: Some((parent_b.id, true)),
                    expand_parent: None,
                    group_drop: Some(DropTarget::Section {
                        list: Some(list.id),
                        section: Some(sec_b.id),
                    }),
                },
                cx,
            );
        });
    });
    let moved_done_sub = store.task(done_sub.id).unwrap().unwrap();
    assert_eq!(moved_done_sub.parent_id, Some(parent_b.id));
    assert_eq!(moved_done_sub.section_id, Some(sec_b.id));
    assert_eq!(
        moved_done_sub.completed_at,
        Some(original_done_at),
        "dropping a completed subtask under an open parent must preserve its completed state"
    );

    // 4. apply_task_drop: dropping a completed root task at top level (`new_parent: None`)
    //    in an open section still reopens it as expected.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.apply_task_drop(
                done_root.id,
                task_rows::TaskDropPlan {
                    target_id: parent_b.id,
                    after: true,
                    target_level: 0,
                    new_parent: None,
                    order_target: Some((parent_b.id, true)),
                    expand_parent: None,
                    group_drop: Some(DropTarget::Section {
                        list: Some(list.id),
                        section: Some(sec_b.id),
                    }),
                },
                cx,
            );
        });
    });
    let reopened_root = store.task(done_root.id).unwrap().unwrap();
    assert!(!reopened_root.is_completed(), "dropping a completed root at top level in an open section must reopen it");
    assert_eq!(reopened_root.section_id, Some(sec_b.id));
}

#[gpui::test]
fn row_timezone_hover_and_merged_deadline(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Call").unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
    store.set_due(task.id, Some(date), chrono::NaiveTime::from_hms_opt(9, 0, 0)).unwrap();
    store.set_deadline(task.id, Some(date)).unwrap();
    store.set_timezone(task.id, None, true).unwrap();

    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    view.update(cx, |view, cx| view.save_preferences(|p| p.popup_details = true, cx));
    cx.simulate_resize(gpui::size(px(lists_panel::WIDTH + 402.), px(640.)));
    cx.run_until_parked();
    let selector: &'static str = format!("task-timezone-{}", task.id).leak();
    let badge = cx.debug_bounds(selector).expect("floating time badge");
    cx.simulate_mouse_move(badge.center(), None, Modifiers::default());
    cx.executor().advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip").is_some());

    store.set_due(task.id, Some(date), None).unwrap();
    view.update(cx, |view, cx| view.reload(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(format!("task-row-{}", task.id).leak()).is_some());
    assert!(cx.debug_bounds(selector).is_none());
    assert!(cx.debug_bounds("tooltip").is_none());
}

#[gpui::test]
fn all_view_preserves_readable_title_width_with_dense_metadata(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = chrono::Local::now().date_naive();
    let long_list = store
        .create_list("Product Architecture & Platform Engineering Operations")
        .unwrap();
    let task = store
        .add_task("Review Q4 Release Architecture & Rollout Checklist")
        .unwrap();
    store.set_list(task.id, Some(long_list.id)).unwrap();
    store
        .set_due(task.id, Some(today), Some(chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap()))
        .unwrap();
    store
        .set_due_end(
            task.id,
            Some((today + chrono::Duration::days(44), Some(chrono::NaiveTime::from_hms_opt(18, 45, 0).unwrap()))),
        )
        .unwrap();
    store.set_timezone(task.id, Some("America/New_York"), false).unwrap();
    store.set_tags(task.id, &["architecture".into(), "release-ops".into(), "priority-p1".into()]).unwrap();
    store.set_location(task.id, Some("San Francisco HQ Building 4")).unwrap();

    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_view(View::All, cx);
            v.select(task.id, cx);
        });
    });
    cx.run_until_parked();

    let row_sel: &'static str = format!("task-row-{}", task.id).leak();
    let title_sel: &'static str = format!("task-title-field-{}", task.id).leak();
    let due_sel: &'static str = format!("task-due-{}", task.id).leak();
    for width in [1200., 900.] {
        cx.simulate_resize(gpui::size(px(width), px(700.)));
        cx.run_until_parked();
        let row = cx.debug_bounds(row_sel).expect("task row rendered in All view");
        let title = cx.debug_bounds(title_sel).expect("task title field rendered in All view");
        let due = cx.debug_bounds(due_sel).expect("due toggle rendered in All view");
        assert!(title.size.width >= px(100.), "dense badges must not crush the title: {title:?}, {row:?}");
        assert!(title.left() >= row.left() && title.right() <= row.right());
        assert!(due.size.width >= px(80.), "the date should remain readable: {due:?}, {row:?}");
        assert!(due.right() <= row.right() && due.bottom() <= row.bottom());
        if width == 900. {
            assert!(due.top() >= title.bottom(), "the date should move below the title: {due:?}, {title:?}");
        }
    }

    let due = cx.debug_bounds(due_sel).unwrap();
    cx.simulate_click(due.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.preferences().unwrap().countdown_dates);
}

#[gpui::test]
fn reload_inner_batches_view_kanban_timeline_and_section_color_settings(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let folder = store.add_list_folder("Work").unwrap();
    let list = store.create_list("Roadmap").unwrap();
    let sec_a = store.add_list_section(Some(list.id), "Backlog").unwrap();
    let sec_b = store.add_list_section(Some(list.id), "EmptyColor").unwrap();
    let view_key = format!("list:{}", list.id);

    store.set_setting(&format!("show_details:{view_key}"), "1").unwrap();
    store.set_setting(&format!("kanban:{view_key}"), "1").unwrap();
    store.set_setting(&format!("kanban_workflow:{view_key}"), "1").unwrap();
    store.set_setting(&format!("show_completed:{view_key}"), "0").unwrap();
    store.set_setting(&format!("descending:{view_key}"), "1").unwrap();
    store.set_setting(&format!("kanban:hide_new_section:{view_key}"), "1").unwrap();
    store.set_setting(&format!("sort:{view_key}"), "priority").unwrap();
    store.set_setting(&format!("timeline_scale:{view_key}"), "2").unwrap();
    store.set_setting("kanban:column_size", "l").unwrap();
    store.set_setting("kanban:column_color", "1").unwrap();
    store.set_setting("kanban:quick_add", "1").unwrap();
    store.set_setting("timeline_secondary_tz", "America/New_York").unwrap();
    store.set_setting("timeline_color_by", "priority").unwrap();
    store.set_setting("timeline_show_weekends", "0").unwrap();
    store.set_setting("calendar_modern", "1").unwrap();
    store.set_setting(&format!("kanban:section_color:{}", sec_a.id), "#ff5500").unwrap();
    store.set_setting(&format!("kanban:section_color:{}", sec_b.id), "").unwrap();
    store.set_setting("collapsed_folders", &folder.id.to_string()).unwrap();
    store.set_setting("collapsed_tags", "alpha\nbeta").unwrap();
    store.set_setting("tags_collapsed", "1").unwrap();

    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.run_until_parked();

    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.set_view(View::List(list.id), cx));
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.show_details);
        assert!(v.kanban.enabled);
        assert!(v.kanban.workflow);
        assert!(!v.show_completed);
        assert!(v.sort_descending);
        assert!(v.hide_new_section);
        assert_eq!(v.sort_by, SortBy::Priority);
        assert_eq!(v.kanban.column_size, 2);
        assert!(v.kanban.column_color);
        assert!(v.kanban.quick_add);
        assert_eq!(v.timeline.secondary_tz.as_deref(), Some("America/New_York"));
        assert_eq!(v.timeline.color_by, ColorBy::Priority);
        assert!(!v.timeline.show_weekends);
        assert!(v.timeline.modern);
        assert_eq!(v.timeline.scale, 2);
        assert_eq!(v.kanban.section_colors.get(&sec_a.id).map(String::as_str), Some("#ff5500"));
        assert!(!v.kanban.section_colors.contains_key(&sec_b.id));
        assert!(v.collapsed_folders.contains(&folder.id));
        assert!(v.collapsed_tags.contains("alpha"));
        assert!(v.collapsed_tags.contains("beta"));
        assert!(v.tags_collapsed);
    });
}

#[test]
fn quick_add_plus_stays_upright_during_focus_changes() {
    // The alignment test sees the slot's bounds, which don't change when the SVG rotates.
    let (_, after_slot) = include_str!("list_render.rs").split_once("\"quick-add-plus\"").unwrap();
    let (icon, _) = after_slot.split_once("self.render_add_input").unwrap();
    assert!(icon.contains("IconName::Plus"));
    assert!(!icon.contains(".rotate"), "focus must not tilt the quick-add plus");
}

#[gpui::test]
fn list_pane_header_quick_add_and_rows_share_vertical_alignment(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let notes_list = store
        .add_list(&fern_core::ListDraft {
            name: "Notes".into(),
            color: Some("#d96236".into()),
            kind: Kind::Note,
            in_smart_lists: true,
            ..Default::default()
        })
        .unwrap();
    let note = store.add_task("Build budget").unwrap();
    store.set_list(note.id, Some(notes_list.id)).unwrap();
    store.set_kind(note.id, Kind::Note).unwrap();

    let tasks_list = store.create_list("Work").unwrap();
    let open_task = store.add_task("Ship layout fix").unwrap();
    store.set_list(open_task.id, Some(tasks_list.id)).unwrap();
    let done_task = store.add_task("Earlier item").unwrap();
    store.set_list(done_task.id, Some(tasks_list.id)).unwrap();
    store.set_completed(done_task.id, true).unwrap();

    let inbox_task = store.add_task("Inbox item").unwrap();
    let today_task = store.add_task("Today item").unwrap();
    store.set_due(today_task.id, Some(Local::now().date_naive()), None).unwrap();

    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(760.)));
    cx.run_until_parked();

    let assert_compact_alignment = |cx: &mut gpui::VisualTestContext, task_id: Id, label: &str| {
        let pane = cx.debug_bounds("todo-list-pane").expect("list pane rendered");
        let toggle = cx.debug_bounds("todo-header-toggle-sidebar").expect("toggle-sidebar rendered");
        let more = cx.debug_bounds("todo-header-more").expect("header more button rendered");
        let qa_box = cx.debug_bounds("quick-add-box").expect("quick-add box rendered");
        let qa_plus = cx.debug_bounds("quick-add-plus").expect("quick-add plus rendered");
        let qa_input = cx.debug_bounds("quick-add-input").expect("quick-add input rendered");
        let row_sel: &'static str = format!("task-row-{task_id}").leak();
        let content_sel: &'static str = format!("task-row-content-{task_id}").leak();
        let marker_sel: &'static str = format!("task-marker-{task_id}").leak();
        let title_sel: &'static str = format!("task-title-field-{task_id}").leak();
        let row = cx.debug_bounds(row_sel).expect("task row rendered");
        let row_content = cx.debug_bounds(content_sel).expect("task row content rendered");
        let marker = cx.debug_bounds(marker_sel).expect("task marker rendered");
        let title = cx.debug_bounds(title_sel).expect("task title field rendered");

        // 1. Outer column edges (20 px left and right): quick-add box, task/note row highlight,
        //    and the 18 px visual icon inside the 26 px header IconButtons (4 px internal padding).
        let expected_left = pane.left() + px(LIST_COLUMN_INSET);
        let expected_right = pane.right() - px(LIST_COLUMN_INSET);
        assert_eq!(qa_box.left(), expected_left, "{label}: quick-add left edge");
        assert_eq!(row.left(), expected_left, "{label}: row left edge must match quick-add");
        assert_eq!(toggle.left() + px(4.), expected_left, "{label}: header sidebar icon aligns with column edge");
        assert_eq!(qa_box.right(), expected_right, "{label}: quick-add right edge");
        assert_eq!(row.right(), expected_right, "{label}: row right edge must match quick-add");
        // The tab strip spans both panes, including smart views with open projects.
        let header = cx.debug_bounds("todo-task-header").expect("header rendered");
        let header_right = cx.update(|window, cx| {
            if view.read(cx).uses_task_header() {
                window.viewport_size().width
            } else {
                pane.right()
            }
        });
        assert_eq!(header.left(), pane.left(), "{label}: header starts at the list");
        assert_eq!(header.right(), header_right, "{label}: header covers its full surface");
        assert_eq!(more.right() - px(4.), header_right - px(LIST_COLUMN_INSET), "{label}: trailing icon inset");

        // 2. Leading icon & separator vertical axis (36 px): quick-add `+`, task/note marker, and hairline divider.
        let expected_icon_left = expected_left + px(GUTTER);
        assert_eq!(qa_plus.left(), expected_icon_left, "{label}: quick-add '+' icon axis");
        assert_eq!(marker.left(), expected_icon_left, "{label}: row marker axis matches '+'");
        assert_eq!(row_content.left(), expected_icon_left, "{label}: row divider starts under marker");

        // 3. Text vertical axis (62 px): quick-add text and row title start on the same column.
        assert_eq!(qa_input.left(), title.left(), "{label}: quick-add input and row title align");
    };

    // Note list with sidebar open.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.set_view(View::List(notes_list.id), cx);
            v.select(note.id, cx);
        });
    });
    cx.run_until_parked();
    assert_compact_alignment(cx, note.id, "note list (sidebar visible)");

    // Note list with sidebar hidden.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.toggle_lists(cx));
    });
    cx.run_until_parked();
    assert_compact_alignment(cx, note.id, "note list (sidebar hidden)");

    // Restore sidebar and verify a regular task list + its Completed section header.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.toggle_lists(cx);
            v.set_view(View::List(tasks_list.id), cx);
        });
    });
    cx.run_until_parked();
    assert_compact_alignment(cx, open_task.id, "task list");
    let marker_sel: &'static str = format!("task-marker-{}", open_task.id).leak();
    let marker = cx.debug_bounds(marker_sel).expect("task marker rendered");
    let completed_hdr = cx.debug_bounds("section-title-Completed").expect("Completed section rendered");
    assert_eq!(completed_hdr.left(), marker.left(), "section title aligns with task marker axis");

    // Inbox and Today smart views.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.set_view(View::Inbox, cx));
    });
    cx.run_until_parked();
    assert_compact_alignment(cx, inbox_task.id, "Inbox");

    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.set_view(View::Today, cx));
    });
    cx.run_until_parked();
    assert_compact_alignment(cx, today_task.id, "Today");

    // Detailed quick-add mode keeps the same outer box edges and content axis.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.save_preferences(|p| p.detailed_input = true, cx);
            v.set_view(View::List(notes_list.id), cx);
        });
    });
    cx.run_until_parked();
    let qa_box = cx.debug_bounds("quick-add-box").expect("detailed quick-add box rendered");
    let qa_input = cx.debug_bounds("quick-add-input").expect("detailed quick-add input rendered");
    let note_row_sel: &'static str = format!("task-row-{}", note.id).leak();
    let note_marker_sel: &'static str = format!("task-marker-{}", note.id).leak();
    let note_row = cx.debug_bounds(note_row_sel).expect("note row rendered");
    let note_marker = cx.debug_bounds(note_marker_sel).expect("note marker rendered");
    assert_eq!(qa_box.left(), note_row.left(), "detailed quick-add left matches row");
    assert_eq!(qa_box.right(), note_row.right(), "detailed quick-add right matches row");
    assert_eq!(qa_input.left(), note_marker.left(), "detailed quick-add input aligns with row marker axis");

    // Completed view: closed filter buttons align with the column edge and task rows.
    cx.update(|_, cx| {
        view.update(cx, |v, cx| v.set_view(View::Completed, cx));
    });
    cx.run_until_parked();
    let pane = cx.debug_bounds("todo-list-pane").expect("list pane rendered");
    let closed_dates = cx.debug_bounds("closed-dates-btn").expect("closed filter rendered");
    let done_row_sel: &'static str = format!("task-row-{}", done_task.id).leak();
    let done_row = cx.debug_bounds(done_row_sel).expect("completed row rendered");
    assert_eq!(closed_dates.left(), pane.left() + px(LIST_COLUMN_INSET), "closed filter aligns with column edge");
    assert_eq!(done_row.left(), closed_dates.left(), "completed row left matches filter bar");
}

#[gpui::test]
fn quick_add_saves_the_whole_draft_once_or_leaves_no_rows(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Temporary").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.update(|_, cx| {
        let v = view.read(cx);
        let task = v.add_task_as("Audit every day", &View::All, &AddDraft::default(), cx).unwrap();
        assert_eq!(store.task(task.id).unwrap().as_ref(), Some(&task));
        assert!(task.due_date.is_some() && task.repeat.is_some());
        assert!(store.complete(task.id, true).unwrap().is_some());

        let draft = AddDraft { list: Some(Some(list.id)), ..Default::default() };
        store.delete_list(list.id).unwrap();
        let before = store.tasks().unwrap();
        let tags = store.tags().unwrap();
        assert!(v.add_task_as("Release tomorrow #project !1", &View::All, &draft, cx).is_err());
        assert_eq!(store.tasks().unwrap(), before);
        assert_eq!(store.tags().unwrap(), tags);
    });
}

#[gpui::test]
fn plugin_controls_creation_and_every_explicit_completion_path(cx: &mut TestAppContext) {
    use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let parent = store.add_task("Parent").unwrap();
    let task = store.add_task("Entry").unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        PluginHooksGlobal::set_global(PluginHooksGlobal::new(
            Arc::new(move |mut draft| {
                draft["parentId"] = parent.id.to_string().into();
                draft["title"] = "Hooked".into();
                Ok(Decision::Modify(draft))
            }),
            Arc::new(move |_| {
                // In the batch, allow the first task but cancel the second one.
                if count.fetch_add(1, Ordering::Relaxed) == 3 {
                    Ok(Decision::Allow)
                } else {
                    Ok(Decision::Cancel("Leave open".into()))
                }
            }),
            Arc::new(|text| {
                if text == "Pending" {
                    return Err(std::sync::mpsc::RecvTimeoutError::Timeout.into());
                }
                Ok(Decision::Allow)
            }),
        ), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_view(View::Inbox, cx)));
    for (action, expected) in [1, 2, 3, 5].into_iter().enumerate() {
        cx.update(|_, cx| view.update(cx, |v, cx| match action {
            0 => v.toggle(task.id, true, cx),
            1 => v.drop_on_view(View::Completed, task.id, cx),
            2 => v.drop_on_column(task.id, DropTarget::Complete, cx),
            _ => {
                v.multi_selected.extend([task.id, parent.id]);
                v.set_batch_completed(true, cx);
            }
        }));
        cx.run_until_parked();
        assert_eq!(calls.load(Ordering::Relaxed), expected);
        assert_eq!(store.task(task.id).unwrap().as_ref(), Some(&task));
        assert_eq!(store.task(parent.id).unwrap().as_ref(), Some(&parent));
        cx.update(|_, cx| assert!(view.read(cx).pending_complete.is_empty()));
    }

    cx.update(|window, cx| view.update(cx, |v, cx| {
        v.quick_add.input.update(cx, |input, cx| input.set_text("Pending", cx));
        v.submit_new_task("Pending", window, cx);
    }));
    cx.run_until_parked();
    assert_eq!(store.tasks().unwrap().len(), 2);
    cx.update(|window, cx| view.update(cx, |v, cx| {
        assert_eq!(v.quick_add.input.read(cx).text(), "Pending");
        assert!(!v.quick_add.submitting_task);
        v.quick_add.input.update(cx, |input, cx| input.set_text("Initial every day", cx));
        v.submit_new_task("Initial every day", window, cx);
    }));
    cx.run_until_parked();
    let child = store.tasks().unwrap().into_iter().find(|t| t.title == "Hooked").unwrap();
    assert_eq!(child.parent_id, Some(parent.id));
    assert!(child.repeat.is_some() && child.due_date.is_some());
    assert!(store.complete(child.id, true).unwrap().is_some());
}

#[gpui::test]
fn failed_background_read_keeps_last_tasks_and_can_be_retried(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tasks.db");
    let store = Rc::new(Store::open(&path).unwrap());
    store.add_task("Good").unwrap();
    store.add_task("Other").unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        cx.set_global(desktop_common::DbPath(path));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let before = cx.update(|_, cx| view.read(cx).tasks.clone());
    assert_eq!(before.len(), 2);

    conn.execute("UPDATE tasks SET title=CAST('Other' AS BLOB) WHERE title='Other'", []).unwrap();
    assert!(store.tasks().is_err());
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload_external(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.load_error.is_some());
        assert!(v.refresh.is_dirty());
        assert_eq!(v.tasks, before);
    });

    conn.execute("UPDATE tasks SET title='Repaired' WHERE typeof(title)='blob'", []).unwrap();
    cx.update(|_, cx| view.update(cx, |v, cx| v.reload_external(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.load_error.is_none());
        assert!(!v.refresh.is_dirty());
        assert_eq!(v.tasks.len(), 2);
        assert!(v.tasks.iter().any(|t| t.title == "Repaired"));
    });

    // A late disk result must never overwrite a local edit or navigation.
    cx.update(|_, cx| view.update(cx, |v, cx| {
        v.reload_external(cx);
        store.add_task("Local edit").unwrap();
        v.set_view(View::All, cx);
    }));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::All);
        assert_eq!(v.tasks.len(), 3);
    });
}

#[gpui::test]
fn submitting_to_a_deleted_kanban_section_keeps_text_and_publishes_no_change(cx: &mut TestAppContext) {
    use desktop_common::data_version::DataVersion;

    let store = Rc::new(Store::open_in_memory().unwrap());
    let section = store.add_list_section(None, "Sprint").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| {
        let target = DropTarget::Section { list: None, section: Some(section.id) };
        v.start_column_add("section".into(), target, window, cx);
        let input = v.kanban.column_add.as_ref().unwrap().2.clone();
        let text = "Release tomorrow #project";
        input.update(cx, |i, cx| i.set_text(text, cx));
        store.delete_list_section(section.id).unwrap();
        let before = DataVersion::snapshot(cx);
        v.commit_column_add(cx);
        assert_eq!(DataVersion::snapshot(cx), before);
        assert!(v.kanban.column_add.is_some());
        assert_eq!(input.read(cx).text(), text);
        assert!(v.error.is_some());
        assert!(store.tasks().unwrap().is_empty());
        assert!(store.tags().unwrap().is_empty());

        let valid = store.add_list_section(None, "Valid").unwrap();
        v.kanban.column_add.as_mut().unwrap().1 = DropTarget::Section { list: None, section: Some(valid.id) };
        v.commit_column_add(cx);
        assert!(v.kanban.column_add.is_none());
        assert!(input.read(cx).text().is_empty());
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].section_id, Some(valid.id));
        let after = DataVersion::snapshot(cx);
        assert_eq!(after[0], before[0] + 1);
        assert_eq!(after[1], before[1] + 1);
    }));
}

#[gpui::test]
fn kanban_reorder_matches_reopened_task_card(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Board").unwrap().id;
    let parent = store.add_task("Pack").unwrap().id;
    store.set_list(parent, Some(list)).unwrap();
    let first = store.add_subtask(parent, "Passport").unwrap().id;
    let second = store.add_subtask(parent, "Charger").unwrap().id;
    let third = store.add_subtask(parent, "Jacket").unwrap().id;
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });

    let (view, board) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.set_view(View::List(list), cx);
        view.set_layout(true, false, cx);
        view
    });
    board.simulate_resize(gpui::size(px(1280.), px(800.)));
    board.run_until_parked();
    let bounds = |cx: &mut gpui::VisualTestContext, prefix: &str, id: Id| {
        cx.debug_bounds(format!("{prefix}-{id}").leak()).unwrap()
    };
    let from = bounds(board, "card-sub", first).center();
    let target = bounds(board, "card-sub", third);
    let to = point(from.x, target.top() + px(6.));
    let mods = Modifiers::default();
    board.simulate_mouse_move(from, None, mods);
    board.simulate_mouse_down(from, MouseButton::Left, mods);
    board.simulate_mouse_move(point(from.x + px(8.), from.y), Some(MouseButton::Left), mods);
    board.simulate_mouse_move(to, Some(MouseButton::Left), mods);
    board.run_until_parked();
    board.simulate_mouse_up(to, MouseButton::Left, mods);
    board.run_until_parked();
    let visible = board.update(|_, cx| view.read(cx).visible_task_ids(i18n::t(cx), cx));
    assert_eq!(visible, [parent, first, third, second]);

    let (_, panel) = cx.add_window_view(|window, cx| {
        let mut panel = TaskDetail::new(store.clone(), window, cx);
        panel.set_card(false);
        panel.show(store.task(parent).unwrap(), cx);
        panel
    });
    panel.simulate_resize(gpui::size(px(402.), px(800.)));
    panel.run_until_parked();
    let ys = [first, third, second].map(|id| bounds(panel, "subtask-row", id).top());
    assert!(ys[0] < ys[1] && ys[1] < ys[2], "positions={ys:?}");
}

#[gpui::test]
fn subtask_progress_matches_across_views_and_completed_visibility(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Travel").unwrap().id;
    let root = store.add_task("Plan").unwrap().id;
    store.set_list(root, Some(list)).unwrap();
    let a = store.add_subtask(root, "Tickets").unwrap().id;
    let b = store.add_subtask(root, "Hotel").unwrap().id;
    let nested = store.add_subtask(a, "Compare fares").unwrap().id;
    store.set_completed(nested, true).unwrap();
    let cancelled = store.add_subtask(root, "Taxi").unwrap().id;
    store.set_wont_do(cancelled, true).unwrap();
    let deleted = store.add_subtask(root, "Old plan").unwrap().id;
    store.delete_task(deleted).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
    });
    let cases = [(0, true), (1, true), (1, false), (0, false), (2, false)];
    for (index, (done, show_completed)) in cases.into_iter().enumerate() {
        store.set_completed(b, done >= 1).unwrap();
        if done == 2 {
            store.set_completed(a, true).unwrap();
        }
        let (view, window) = cx.add_window_view(|window, cx| {
            let mut v = TodoView::new(store.clone(), window, cx);
            v.set_view(View::List(list), cx);
            v
        });
        window.simulate_resize(gpui::size(px(1440.), px(900.)));
        window.run_until_parked();
        for board in [false, true] {
            window.update(|_, cx| view.update(cx, |v, cx| {
                v.reload(cx);
                v.set_layout(board, false, cx);
                if v.view_flag("show_completed", true) != show_completed {
                    v.toggle_view_flag("show_completed", true, cx);
                }
                // Each new window restores the board fold, independently of the list.
                assert_eq!(v.task_is_folded(root), board && index > 0);
                if !v.task_is_folded(root) {
                    v.toggle_task_collapsed(root, cx);
                }
                assert!(v.task_is_folded(root));
            }));
            window.run_until_parked();
            let layout = if board { "kanban" } else { "list" };
            let selector = format!("{layout}-progress-{root}-{done}-2");
            assert!(window.debug_bounds(selector.clone().leak()).is_some(),
                "missing {selector} (show completed: {show_completed})");
        }

        let (_, card) = cx.add_window_view(|window, cx| {
            let mut panel = TaskDetail::new(store.clone(), window, cx);
            panel.set_card(false);
            panel.show(store.task(root).unwrap(), cx);
            panel
        });
        card.simulate_resize(gpui::size(px(402.), px(800.)));
        card.run_until_parked();
        assert!(card.debug_bounds(format!("detail-progress-{done}-2").leak()).is_some());
    }
}

#[gpui::test]
fn priorities_keep_titles_aligned_and_notes_tinted(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let priorities = [Priority::High, Priority::Medium, Priority::Low, Priority::None];
    let rows = priorities.map(|priority| {
        let task = store.add_task("A task with a priority").unwrap();
        store.set_priority(task.id, priority).unwrap();
        task.id
    });
    let note = store.add_task("Priority note").unwrap();
    store.set_kind(note.id, Kind::Note).unwrap();
    store.set_priority(note.id, Priority::Low).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::De));
        cx.set_reduce_motion(true);
    });
    let (view, window) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(store, window, cx);
        v.set_view(View::Inbox, cx);
        v
    });
    window.simulate_resize(gpui::size(px(980.), px(720.)));
    for board in [false, true] {
        window.update(|_, cx| view.update(cx, |v, cx| v.set_layout(board, false, cx)));
        window.run_until_parked();
        let mut bounds = |s: String| window.debug_bounds(s.leak()).unwrap();
        let mut left = None;
        for id in rows {
            let x = if board {
                bounds(format!("kanban-title-{id}")).left()
                    - bounds(format!("kanban-checkbox-{id}")).left()
            } else {
                bounds(format!("task-title-{id}")).left()
            };
            assert_eq!(*left.get_or_insert(x), x, "board={board}, task={id}");
        }
        if !board {
            let marker = bounds(format!("tinted-note-{}", note.id));
            assert_eq!(marker.size.width, px(16.));
            assert_eq!(
                bounds(format!("task-title-{}", note.id)).left(),
                left.unwrap()
            );
        }
    }
}

#[gpui::test]
fn project_tabs_open_pin_search_and_switch_without_reopening_sidebar(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let work = store.create_list("Work").unwrap().id;
    let home = store.create_list("Home").unwrap().id;
    let nested = store.create_list("Planning").unwrap().id;
    store.set_list_parent(nested, Some(home)).unwrap();
    let archived = store.create_list("Archive").unwrap().id;
    store.set_list_archived(archived, true).unwrap();
    store.set_setting(&format!("kanban:list:{work}"), "1").unwrap();
    let (_, cursor) = store.changes_since(0).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = TodoView::new(store.clone(), window, cx);
        view.toggle_lists(cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1240.), px(780.)));
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, selector: String| {
        let center = cx.debug_bounds(selector.clone().leak()).unwrap_or_else(|| panic!("missing {selector}")).center();
        cx.simulate_click(center, Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, "project-tabs-add".into());
    assert!(cx.debug_bounds("project-switcher").is_some());
    assert!(cx.debug_bounds(format!("project-choice-{archived}").leak()).is_none());
    click(cx, format!("project-pin-{work}"));
    click(cx, format!("project-pin-{home}"));
    cx.update(|_, cx| assert_eq!(view.read(cx).view, View::Inbox, "pinning must not navigate"));
    click(cx, format!("project-choice-{work}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::List(work));
        assert!(v.kanban.enabled && !v.show_lists);
    });
    click(cx, "project-layout-switch".into());
    click(cx, "tab-list".into());
    cx.update(|_, cx| assert!(!view.read(cx).kanban.enabled));
    click(cx, "project-layout-switch".into());
    click(cx, "tab-board".into());
    cx.update(|_, cx| assert!(view.read(cx).kanban.enabled));
    click(cx, format!("project-tab-{home}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::List(home));
        assert!(!v.kanban.enabled && !v.show_lists);
    });
    click(cx, format!("project-tab-{home}"));
    assert!(cx.debug_bounds("project-switcher").is_none(), "the active tab is not a menu trigger");
    click(cx, "project-tabs-add".into());
    cx.simulate_input("home / plan");
    cx.run_until_parked();
    assert!(cx.debug_bounds(format!("project-choice-{nested}").leak()).is_some());
    assert!(cx.debug_bounds(format!("project-choice-{work}").leak()).is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).view, View::List(nested)));
    click(cx, "project-tabs-more".into());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-switcher").is_none());
    cx.update(|window, cx| assert!(view.read(cx).list_focus.is_focused(window)));
    click(cx, format!("project-tab-{work}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.kanban.enabled && !v.show_lists);
        assert_eq!(v.view, View::List(work));
    });
    let (changes, after) = store.changes_since(cursor).unwrap();
    assert!(changes.is_empty());
    assert_eq!(after, cursor);
}

#[gpui::test]
fn project_tabs_keep_board_scroll_and_quick_add_drafts_with_their_project(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let a = store.create_list("Board A").unwrap().id;
    let b = store.create_list("Board B").unwrap().id;
    let section = store.add_list_section(Some(a), "Doing").unwrap();
    for id in [a, b] {
        store.set_setting(&format!("kanban:list:{id}"), "1").unwrap();
    }
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| {
        v.select_view(View::List(a), window, cx);
        if !v.kanban.quick_add {
            v.toggle_kanban_quick_add(cx);
        }
        let key = format!("sec:{}", section.id);
        v.kanban.scroll.set_offset(point(px(-123.), px(0.)));
        v.kanban.col_scrolls[&key].set_offset(point(px(0.), px(-47.)));
        v.kanban.quick_adds[&key].1.update(cx, |input, cx| input.set_text("A draft", cx));
        v.select_view(View::List(b), window, cx);
        assert_eq!(v.kanban.scroll.offset().x, px(0.));
        assert!(v.kanban.quick_adds.values().all(|(_, input)| input.read(cx).text().is_empty()));
        v.select_view(View::List(a), window, cx);
        assert_eq!(v.kanban.scroll.offset().x, px(-123.));
        assert_eq!(v.kanban.col_scrolls[&key].offset().y, px(-47.));
        assert_eq!(v.kanban.quick_adds[&key].1.read(cx).text(), "A draft");
        v.set_layout(false, false, cx);
        v.select_view(View::List(b), window, cx);
        v.select_view(View::List(a), window, cx);
        assert!(!v.kanban.enabled);
        v.set_layout(true, false, cx);
        assert_eq!(v.kanban.quick_adds[&key].1.read(cx).text(), "A draft");
    }));
}

#[gpui::test]
fn project_tabs_narrow_pane_preserves_current_tab_and_header_actions(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let mut tabs = task_ui::project_tabs::ProjectTabs::load(&store).unwrap();
    for name in ["Work", "Personal", "Books", "Studio", "Home", "Meetings"] {
        tabs.toggle_pin(&store, store.create_list(name).unwrap().id).unwrap();
    }
    let current = store.create_list("Projekt mit einem besonders langen Namen für den Test").unwrap().id;
    store.set_setting(&format!("kanban:list:{current}"), "1").unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(store, window, cx);
        v.toggle_lists(cx);
        v.set_view(View::List(current), cx);
        v
    });
    for code in ["en", "ru", "de"] {
        cx.update(|_, cx| cx.set_global(i18n::CurrentLocale(i18n::Locale::from_code(code).unwrap())));
        cx.simulate_resize(gpui::size(px(402.), px(660.)));
        cx.run_until_parked();
        let tab = cx.debug_bounds(format!("project-tab-{current}").leak()).unwrap();
        let strip = cx.debug_bounds("project-tabs").expect("tab strip");
        assert!(tab.left() >= strip.left() && tab.right() <= strip.right(), "{code}: {tab:?} outside {strip:?}");
        let more = cx.debug_bounds("project-tabs-more").unwrap();
        let sort = cx.debug_bounds("task-sort-menu-trigger").unwrap();
        let actions = cx.debug_bounds("todo-header-more").unwrap();
        assert!(tab.size.width >= px(70.) && tab.right() <= more.left(), "{code}: {tab:?}, {more:?}");
        assert!(more.right() <= sort.left() && sort.right() <= actions.left() && actions.right() <= px(402.));
        cx.simulate_click(more.center(), Modifiers::default());
        cx.run_until_parked();
        let menu = cx.debug_bounds("project-switcher").unwrap();
        assert!(menu.left() >= px(0.) && menu.right() <= px(402.) && menu.bottom() <= px(660.));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).view, View::List(current)));
        cx.simulate_resize(gpui::size(px(1320.), px(700.)));
        cx.run_until_parked();
        let wide = cx.debug_bounds("project-tabs").unwrap();
        let current_tab = cx.debug_bounds(format!("project-tab-{current}").leak()).unwrap();
        assert!(current_tab.left() >= wide.left() && current_tab.right() <= wide.right());
    }
}

#[gpui::test]
fn workspace_commit_keeps_peer_scroll_selection_local_undo_and_active_row_draft(cx: &mut TestAppContext) {
    let db = Rc::new(Store::open_in_memory().unwrap());
    let ids: Vec<_> = (0..48).map(|i| db.add_task_at(&format!("Row {i}"), false).unwrap().id).collect();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let left = cx.add_window(|win, cx| TodoView::new(db.clone(), win, cx));
    let right = cx.add_window(|win, cx| TodoView::for_workspace(db.clone(), win, false, cx));
    cx.simulate_window_resize(right.into(), gpui::size(px(1200.), px(520.)));
    right.update(cx, |v, window, cx| {
        v.list_state.scroll_to(gpui::ListOffset { item_ix: 12, offset_in_item: px(13.) });
        v.start_title_edit(ids[14], None, window, cx);
        let (_, input, _) = v.title_edit.as_ref().unwrap();
        input.update(cx, |input, cx| input.edit("My draft".into(), 2..2, window, cx));
        cx.notify();
    }).unwrap();
    cx.run_until_parked();
    let top = right.update(cx, |v, _, _| v.list_state.logical_scroll_top()).unwrap();
    assert!(top.item_ix > 0);
    let mut peer = gpui::VisualTestContext::from_window(right.into(), cx);
    let anchor: &'static str = format!("task-row-{}", ids[12]).leak();
    let before = peer.debug_bounds(anchor).unwrap().top();
    left.update(cx, |v, _, cx| {
        v.toggle(ids[35], true, cx);
        assert!(v.undo.is_some());
        db.set_title(ids[14], "Peer title").unwrap();
        v.reload(cx);
    }).unwrap();
    cx.run_until_parked();
    // The first completion adds a section heading above the visible tasks.
    // The same partially visible row must stay at the same pixel offset.
    assert_eq!(peer.debug_bounds(anchor).unwrap().top(), before);
    right.update(cx, |v, _, cx| {
        assert_eq!(v.view, View::Inbox);
        assert_eq!(v.selected, Some(ids[14]));
        assert!(v.undo.is_none());
        let now = v.list_state.logical_scroll_top();
        assert_eq!(now.offset_in_item, top.offset_in_item);
        assert!(v.tasks.iter().any(|t| t.id == ids[14] && t.title == "Peer title"));
        assert!(v.tasks.iter().any(|t| t.id == ids[35] && t.is_completed()));
        let (_, input, _) = v.title_edit.as_ref().unwrap();
        assert_eq!(input.read(cx).text(), "My draft");
        assert_eq!(input.read(cx).selection(), 2..2);
        v.finish_title_edit(true, cx);
        assert!(!task_ui::task_detail::flush_window_text_edits(v.window_handle, cx));
        assert_eq!(v.detail.read(cx).task_title(), Some("My draft"));
        assert_eq!(db.task(ids[14]).unwrap().unwrap().title, "Peer title");
    }).unwrap();
}

#[gpui::test]
fn workspace_disk_reload_tracks_project_moves_deletions_and_late_selection(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tasks.db");
    let db = Rc::new(Store::open(&path).unwrap());
    let inbox = db.add_task("Inbox task").unwrap().id;
    let project = db.create_list("Client").unwrap().id;
    let parent = db.create_list("Work").unwrap().id;
    let outside = db.add_task("Referenced task").unwrap().id;
    db.set_list(outside, Some(parent)).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_global(desktop_common::DbPath(path));
    });
    let left = cx.add_window(|window, cx| TodoView::new(db.clone(), window, cx));
    let right = cx.add_window(|window, cx| TodoView::for_workspace(db.clone(), window, false, cx));
    right.update(cx, |view, window, cx| view.select_view(View::List(project), window, cx)).unwrap();
    left.update(cx, |view, _, cx| {
        view.drop_on_view(View::List(project), inbox, cx);
        db.set_list_parent(project, Some(parent)).unwrap();
        db.rename_list(project, "New name").unwrap();
        view.reload(cx);
    }).unwrap();
    cx.run_until_parked();
    right.update(cx, |view, _, cx| {
        assert_eq!(view.view, View::List(project));
        assert_eq!(view.tasks[0].id, inbox);
        let current = view.lists.iter().find(|list| list.id == project).unwrap();
        assert_eq!(current.parent_id, Some(parent));
        assert_eq!(current.name, "New name");
        // A task opened from a link may sit outside the selected project.
        view.reload_external(cx);
        view.select(outside, cx);
    }).unwrap();
    cx.run_until_parked();
    right.update(cx, |view, _, cx| {
        assert_eq!(view.selected, Some(outside));
        assert_eq!(view.detail.read(cx).task_id(), Some(outside));
        assert!(!view.refresh.is_dirty());
    }).unwrap();
    left.update(cx, |view, _, cx| {
        view.set_view(View::List(project), cx);
        view.delete(inbox, cx);
    }).unwrap();
    cx.run_until_parked();
    right.update(cx, |view, _, cx| {
        assert!(view.tasks.is_empty());
        assert_eq!(view.view, View::List(project));
        view.quick_add.input.update(cx, |input, cx| input.set_text("Unsent in Client", cx));
    }).unwrap();
    left.update(cx, |view, _, cx| {
        db.delete_list(project).unwrap();
        view.reload(cx);
    }).unwrap();
    cx.run_until_parked();
    right.update(cx, |view, _, cx| {
        assert_eq!(view.view, View::Inbox);
        assert!(!view.lists.iter().any(|list| list.id == project));
        assert_eq!(view.unavailable_task_text(cx), "Unsent in Client");
    }).unwrap();
}

#[gpui::test]
fn batch_merge_cannot_trash_the_selected_target(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let parent = store.add_task("Parent").unwrap().id;
    let child = store.add_subtask(parent, "Child").unwrap().id;
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1300.), px(800.)));
    view.update(cx, |v, cx| v.set_view(View::All, cx));
    cx.run_until_parked();
    for (id, shift) in [(parent, false), (child, true)] {
        let row = cx.debug_bounds(format!("task-row-{id}").leak()).unwrap();
        cx.simulate_click(
            point(row.right() - px(60.), row.center().y),
            Modifiers {
                shift,
                ..Default::default()
            },
        );
        cx.run_until_parked();
    }
    cx.update(|_, cx| assert_eq!(view.read(cx).selected_task_ids(), [child, parent]));
    let merge = cx.debug_bounds("batch-merge").unwrap().center();
    cx.simulate_click(merge, Modifiers::default());
    cx.run_until_parked();
    assert!(!store.task(child).unwrap().unwrap().is_deleted());
    assert!(!store.task(parent).unwrap().unwrap().is_deleted());
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.error.as_deref(),
            Some(i18n::t(cx).batch_merge_into_subtask)
        );
        assert_eq!(view.selected_task_ids(), [child, parent]);
    });
}

fn board_with_creation_hooks(cx: &mut TestAppContext) -> (Rc<Store>, Id, Id) {
    use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
    use std::sync::Arc;

    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Board").unwrap().id;
    let section = store.add_list_section(Some(list), "Doing").unwrap().id;
    store
        .set_setting(&format!("kanban:list:{list}"), "1")
        .unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        PluginHooksGlobal::set_global(
            PluginHooksGlobal::new(
                Arc::new(|_| Ok(Decision::Allow)),
                Arc::new(|_| Ok(Decision::Allow)),
                Arc::new(|_| Ok(Decision::Allow)),
            ),
            cx,
        );
    });
    (store, list, section)
}

#[gpui::test]
fn slow_hook_only_consumes_the_original_board_draft(cx: &mut TestAppContext) {
    let (store, list, section) = board_with_creation_hooks(cx);
    let key = format!("sec:{section}");
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    for (come_back, replacement) in [(false, ""), (true, ""), (true, "Next"), (false, "Next")] {
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.select_view(View::List(list), window, cx);
                if !v.kanban.quick_add {
                    v.toggle_kanban_quick_add(cx);
                }
                let (target, input) = v.kanban.quick_adds[&key].clone();
                input.update(cx, |input, cx| input.set_text("Sent", cx));
                v.submit_column_task("Sent", input, target, false, cx);
                assert!(v.quick_add.submitting_task);
                v.select_view(View::Inbox, window, cx);
                v.quick_add
                    .input
                    .update(cx, |input, cx| input.set_text("Sent", cx));
                if come_back || !replacement.is_empty() {
                    v.select_view(View::List(list), window, cx);
                    if !replacement.is_empty() {
                        v.kanban.quick_adds[&key]
                            .1
                            .update(cx, |input, cx| input.set_text(replacement, cx));
                    }
                    if !come_back {
                        v.select_view(View::Inbox, window, cx);
                    }
                }
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                assert!(!v.quick_add.submitting_task);
                v.select_view(View::Inbox, window, cx);
                assert_eq!(v.quick_add.input.read(cx).text(), "Sent");
                v.select_view(View::List(list), window, cx);
                assert_eq!(v.kanban.quick_adds[&key].1.read(cx).text(), replacement);
            })
        });
    }

    // Temporary inputs are parked as entities. A successful submit should
    // close the original editor, without reviving it when returning to the tab.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            let target = v.kanban.quick_adds[&key].0.clone();
            v.toggle_kanban_quick_add(cx);
            v.start_column_add(key, target, window, cx);
            let input = &v.kanban.column_add.as_ref().unwrap().2;
            input.update(cx, |field, cx| field.set_text("Temporary", cx));
            v.commit_column_add(cx);
            assert!(v.quick_add.submitting_task);
            v.select_view(View::Inbox, window, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.select_view(View::List(list), window, cx);
            assert!(v.kanban.column_add.is_none());
        })
    });
    assert_eq!(store.tasks().unwrap().len(), 5);
}

#[gpui::test]
fn enter_keeps_only_the_active_column_editor_open(cx: &mut TestAppContext) {
    let (store, list, section) = board_with_creation_hooks(cx);
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(750.)));
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.select_view(View::List(list), window, cx);
            if v.kanban.quick_add {
                v.toggle_kanban_quick_add(cx);
            }
            let target = DropTarget::Section {
                list: Some(list),
                section: Some(section),
            };
            v.start_column_add(format!("sec:{section}"), target, window, cx);
        })
    });
    cx.run_until_parked();
    cx.simulate_input("Stay here");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.tasks().unwrap().len(), 1);
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            let input = &v.kanban.column_add.as_ref().unwrap().2;
            assert!(input.read(cx).text().is_empty());
            // Navigate after Enter dispatches the creation hook, before the reply.
            cx.subscribe_in(input, window, move |v, _, _: &Submitted, window, cx| {
                assert!(v.quick_add.submitting_task);
                v.select_view(View::Inbox, window, cx);
            })
            .detach();
        })
    });
    cx.simulate_input("Switch tabs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.tasks().unwrap().len(), 2);
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            assert_eq!(v.view, View::Inbox);
            assert!(!v.quick_add.submitting_task);
            v.select_view(View::List(list), window, cx);
            assert!(v.kanban.column_add.is_none());
        })
    });
}
