use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
}

fn click(cx: &mut VisualTestContext, name: &str) {
    let pt = cx.debug_bounds(name.to_owned().leak()).unwrap_or_else(|| panic!("missing {name}")).center();
    cx.simulate_click(pt, Modifiers::default());
    cx.run_until_parked();
}

fn context(cx: &mut VisualTestContext, name: &str) {
    let pt = cx.debug_bounds(name.to_owned().leak()).unwrap_or_else(|| panic!("missing {name}")).center();
    cx.simulate_mouse_down(pt, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(pt, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn project_tabs_sidebar_previews_replace_one_slot_then_promote_from_draft_or_modifier(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [a, b, c] = ["A", "B", "C"].map(|name| db.create_list(name).unwrap().id);
    let cursor = db.changes_since(0).unwrap().1;
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    cx.simulate_resize(size(px(1400.), px(860.)));
    cx.run_until_parked();
    click(cx, &format!("lists-item-list-{a}"));
    click(cx, &format!("lists-item-list-{b}"));
    cx.update(|_, cx| view.update(cx, |v, cx| {
        assert_eq!(v.projects.tabs, [b]);
        assert_eq!(v.projects.saved.preview_id(), Some(b));
        assert!(ProjectTabs::load(&db).unwrap().strip(&v.lists, &v.archived_list_ids).0.is_empty());
        v.quick_add.input.update(cx, |input, cx| input.set_text("Do not submit", cx));
    }));
    cx.run_until_parked();
    click(cx, &format!("lists-item-list-{c}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.projects.tabs, [b, c]);
        assert_eq!(v.projects.saved.preview_id(), Some(c));
        assert!(v.has_tab_draft(&View::List(b), cx));
        assert!(v.quick_add.input.read(cx).text().is_empty());
    });
    let button = cx.debug_bounds(format!("lists-item-list-{c}").leak()).unwrap().center();
    let keep = Modifiers { control: !cfg!(target_os = "macos"), platform: cfg!(target_os = "macos"), ..Default::default() };
    cx.simulate_click(button, keep);
    cx.run_until_parked();
    click(cx, &format!("lists-item-list-{a}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.projects.tabs, [b, c, a]);
        assert_eq!(v.projects.saved.preview_id(), Some(a));
        assert_eq!(ProjectTabs::load(&db).unwrap().strip(&v.lists, &v.archived_list_ids).0, [b, c]);
    });
    context(cx, &format!("project-tab-{a}"));
    click(cx, "tab-keep");
    click(cx, &format!("project-tab-{b}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.projects.saved.preview_id(), None);
        assert_eq!(v.quick_add.input.read(cx).text(), "Do not submit");
    });
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_smart_pins_stay_in_header_and_isolate_inbox_today_drafts(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let a = db.create_list("Shared name").unwrap().id;
    let cursor = db.changes_since(0).unwrap().1;
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(db.clone(), window, cx);
        v.toggle_lists(cx);
        v.select_view(View::List(a), window, cx);
        v
    });
    cx.simulate_resize(size(px(1250.), px(740.)));
    cx.run_until_parked();
    click(cx, "project-tabs-add");
    click(cx, "project-pin-inbox");
    click(cx, "project-pin-today");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click(cx, "tab-inbox");
    cx.update(|_, cx| view.update(cx, |v, cx| {
        assert_eq!(v.view, View::Inbox);
        v.quick_add.input.update(cx, |input, cx| input.set_text("Inbox only", cx));
    }));
    cx.run_until_parked();
    click(cx, "tab-today");
    cx.update(|_, cx| view.update(cx, |v, cx| {
        assert!(v.quick_add.input.read(cx).text().is_empty());
        assert_eq!(v.view, View::Today);
        v.quick_add.input.update(cx, |input, cx| input.set_text("Today only", cx));
    }));
    cx.run_until_parked();
    click(cx, "tab-inbox");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.quick_add.input.read(cx).text(), "Inbox only");
        assert!(!v.show_lists);
    });
    click(cx, &format!("project-tab-{a}"));
    cx.simulate_keystrokes("ctrl-shift-tab");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::Today);
        assert_eq!(v.quick_add.input.read(cx).text(), "Today only");
    });
    context(cx, "tab-today");
    click(cx, "tab-left");
    assert_eq!(Route::load_pins(&db), [Route::Today, Route::Inbox]);
    for target in [View::All, View::Tomorrow, View::Next7Days, View::Inbox, View::Today] {
        cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(target, window, cx)));
        cx.run_until_parked();
        assert!(cx.debug_bounds(format!("project-tab-{a}").leak()).is_some());
        assert!(cx.debug_bounds("tab-today").is_some());
    }
    context(cx, "tab-inbox");
    click(cx, "tab-smart-pin");
    assert_eq!(Route::load_pins(&db), [Route::Today]);
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_close_groups_keep_pins_and_drafts_then_undo_as_one(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [pin, a, b, draft, c] = ["Pin", "A", "B", "Draft", "C"].map(|name| db.create_list(name).unwrap().id);
    let cursor = db.changes_since(0).unwrap().1;
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(db.clone(), window, cx);
        v.toggle_lists(cx);
        for id in [pin, a, b, draft] {
            v.select_tab_destination(View::List(id), window, cx);
        }
        v.toggle_project_pin(pin, window, cx);
        v.quick_add.input.update(cx, |input, cx| input.set_text("Never submit", cx));
        v.select_view(View::List(c), window, cx);
        v
    });
    cx.simulate_resize(size(px(1410.), px(760.)));
    cx.run_until_parked();
    let check = |cx: &mut VisualTestContext, focus, expected: &[Id]| cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::List(focus));
        assert_eq!(v.projects.tabs, expected);
    });
    context(cx, &format!("project-tab-{b}"));
    click(cx, "tab-close-right");
    check(cx, b, &[pin, a, b, draft]);
    click(cx, "tab-undo");
    check(cx, c, &[pin, a, b, draft, c]);
    context(cx, &format!("project-tab-{b}"));
    click(cx, "tab-close-others");
    check(cx, b, &[pin, b, draft]);
    click(cx, "tab-undo");
    check(cx, c, &[pin, a, b, draft, c]);
    click(cx, &format!("project-tab-{draft}"));
    cx.update(|_, cx| assert_eq!(view.read(cx).quick_add.input.read(cx).text(), "Never submit"));
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_search_miss_offers_a_prefilled_dialog_and_never_creates_on_cancel(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let root = db.create_list("Home").unwrap().id;
    let work = db.create_list("Work").unwrap().id;
    let [x, y] = [root, work].map(|parent| {
        let id = db.create_list("Launch").unwrap().id;
        db.set_list_parent(id, Some(parent)).unwrap();
        id
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(db.clone(), window, cx);
        v.toggle_lists(cx);
        v.select_view(View::List(x), window, cx);
        v.select_tab_destination(View::List(y), window, cx);
        v
    });
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let nav = &view.read(cx).projects;
        assert_eq!(nav.labels[&x], "Home / Launch");
        assert_eq!(nav.labels[&y], "Work / Launch");
    });
    let cursor = db.changes_since(0).unwrap().1;
    click(cx, "project-tabs-add");
    cx.simulate_input("Coral");
    cx.simulate_keystrokes("space");
    cx.simulate_input("studio");
    cx.run_until_parked();
    click(cx, "create-from-tab");
    cx.update(|_, cx| assert!(view.read(cx).overlays.list_dialog.is_some()));
    assert_eq!(db.lists().unwrap().len(), 4);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
    click(cx, "project-tabs-add");
    cx.simulate_input("Coral studio");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(db.lists().unwrap().len(), 4);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let lists = db.lists().unwrap();
    assert_eq!(lists.len(), 5);
    let id = lists.iter().find(|l| l.name == "Coral studio").unwrap().id;
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).view, View::List(id));
        assert!(!view.read(cx).show_lists);
    });
}

#[gpui::test]
fn project_tabs_normal_launch_restores_visible_selection_offsets_and_sidebar_without_draft_text(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let list = db.create_list("List").unwrap().id;
    let board = db.create_list("Board").unwrap().id;
    let section = db.add_list_section(Some(board), "One").unwrap().id;
    db.set_setting(&format!("kanban:list:{board}"), "1").unwrap();
    let mut tasks = Vec::new();
    for i in 0..45 {
        let task = db.add_task(&format!("Item {i}")).unwrap().id;
        db.set_list(task, Some(list)).unwrap();
        tasks.push(task);
    }
    let selected = tasks[16];
    let cursor = db.changes_since(0).unwrap().1;
    let col = format!("sec:{section}");
    {
        let (view, app) = cx.add_window_view(|win, cx| TodoView::new(db.clone(), win, cx));
        app.simulate_resize(size(px(1390.), px(760.)));
        app.update(|win, cx| view.update(cx, |v, cx| {
            v.toggle_lists(cx);
            v.select_view(View::List(board), win, cx);
            v.kanban.scroll.set_offset(point(px(-133.), px(0.)));
            v.kanban.col_scrolls[&col].set_offset(point(px(0.), px(-55.)));
            v.select_tab_destination(View::List(list), win, cx);
        }));
        app.run_until_parked();
        app.update(|_, cx| view.update(cx, |v, cx| {
            v.select(selected, cx);
            v.list_state.scroll_to(gpui::ListOffset { item_ix: 11, offset_in_item: px(4.) });
            v.quick_add.input.update(cx, |input, cx| input.set_text("Private pending text", cx));
            v.save_tab_session();
        }));
    }
    let raw = db.setting("project_tabs:session:v1").unwrap().unwrap();
    assert!(!raw.contains("Private pending text") && !raw.contains("Item 16"));
    let (view, app) = cx.add_window_view(|win, cx| TodoView::new(db.clone(), win, cx));
    app.simulate_resize(size(px(1390.), px(760.)));
    app.run_until_parked();
    app.update(|win, cx| view.update(cx, |v, cx| {
        assert_eq!(v.view, View::List(list));
        assert!(!v.show_lists);
        assert_eq!(v.selected, Some(selected));
        assert!(v.quick_add.input.read(cx).text().is_empty());
        assert_eq!(v.list_state.logical_scroll_top().item_ix, 11);
        v.select_view(View::List(board), win, cx);
        assert_eq!(v.kanban.scroll.offset().x, px(-133.));
        assert_eq!(v.kanban.col_scrolls[&col].offset().y, px(-55.));
    }));
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_reopen_after_move_archive_delete_and_invalid_local_state(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let parent = db.create_list("Container").unwrap().id;
    let child = db.create_list("Board").unwrap().id;
    db.set_list_parent(child, Some(parent)).unwrap();
    db.set_setting(&format!("kanban:list:{child}"), "1").unwrap();
    let task = db.add_task("Selected").unwrap().id;
    db.set_list(task, Some(child)).unwrap();
    let _ = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(db.clone(), win, cx);
        v.toggle_lists(cx);
        v.select_view(View::List(child), win, cx);
        v.select(task, cx);
        v.save_tab_session();
        v
    });
    db.set_list(task, Some(parent)).unwrap();
    let check = |cx: &mut TestAppContext, target: View, sidebar: bool| {
        let (view, app) = cx.add_window_view(|win, cx| TodoView::new(db.clone(), win, cx));
        app.run_until_parked();
        app.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.view, target);
            assert_ne!(v.selected, Some(task));
            assert_eq!(v.show_lists, sidebar);
        });
    };
    check(cx, View::List(child), false);
    db.set_list_archived(parent, true).unwrap();
    check(cx, View::Inbox, false);
    db.set_list_archived(parent, false).unwrap();
    check(cx, View::List(child), false);
    db.delete_list(child).unwrap();
    check(cx, View::Inbox, false);
    db.set_setting("project_tabs:session:v1", "not JSON").unwrap();
    db.set_setting("project_tabs:smart:v1", "unknown\ntoday\ntoday\ninvalid").unwrap();
    check(cx, View::Inbox, true);
    assert_eq!(Route::load_pins(&db), [Route::Today]);
}

#[gpui::test]
fn project_tabs_typing_in_a_temporary_kanban_column_keeps_it_without_sidebar_autosubmit(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let board = db.create_list("Kanban").unwrap().id;
    let other = db.create_list("Other").unwrap().id;
    db.set_setting(&format!("kanban:list:{board}"), "1").unwrap();
    db.set_setting(&format!("kanban_workflow:list:{board}"), "1").unwrap();
    db.set_setting("kanban:quick_add", "0").unwrap();
    let cursor = db.changes_since(0).unwrap().1;
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    cx.simulate_resize(size(px(1460.), px(850.)));
    cx.run_until_parked();
    click(cx, &format!("lists-item-list-{board}"));
    cx.update(|window, cx| view.update(cx, |v, cx| {
        assert_eq!(v.projects.saved.preview_id(), Some(board));
        v.focus_new_task(window, cx);
    }));
    cx.run_until_parked();
    cx.simulate_input("Send only on Enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.projects.saved.preview_id(), None);
        assert!(v.has_tab_draft(&View::List(board), cx));
    });
    click(cx, &format!("lists-item-list-{other}"));
    assert!(cx.debug_bounds(format!("tab-status-{board}").leak()).is_some());
    click(cx, &format!("project-tab-{board}"));
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.kanban.column_add.as_ref().unwrap().2.read(cx).text(), "Send only on Enter");
        assert!(v.tasks.is_empty());
    });
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_header_covers_the_caption_without_moving_the_board(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    db.update_preferences(|p| p.tab_bar = TabBarMode::Always).unwrap();
    let work = db.create_list("Work").unwrap().id;
    db.set_setting(&format!("kanban:list:{work}"), "1").unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    cx.simulate_resize(size(px(1320.), px(800.)));
    cx.run_until_parked();

    for (target, actions, sidebar) in [
        (View::All, false, true),
        (View::List(work), true, true),
        (View::List(work), false, false),
        (View::All, true, false),
    ] {
        cx.update(|window, cx| {
            desktop_common::layout::set_title_bar_has_actions(actions, cx);
            view.update(cx, |v, cx| {
                if v.show_lists != sidebar {
                    v.toggle_lists(cx);
                }
                v.select_view(target, window, cx);
                cx.notify();
            });
        });
        cx.run_until_parked();
        let caption = cx.update(|window, cx| desktop_common::layout::title_bar_height(window, cx));
        let header = cx.debug_bounds("todo-task-header").unwrap();
        let strip = cx.debug_bounds("project-tabs").unwrap();
        assert_eq!(header.top(), px(0.), "the tab background must reach the top edge");
        assert_eq!(strip.top(), caption, "keep all tabs clear of caption controls");
        assert_eq!(strip.bottom(), header.bottom(), "the active tab meets the workspace");
        assert_eq!(header.bottom(), caption + px(42.));
        for id in ["todo-header-toggle-sidebar", "project-tabs-add", "project-tabs-more", "project-layout-switch", "task-sort-menu-trigger", "todo-header-more"] {
            let button = cx.debug_bounds(id).unwrap_or_else(|| panic!("missing {id}"));
            assert!((button.center().y - strip.center().y).abs() <= px(0.5), "off axis: {id}");
        }
    }
}

#[gpui::test]
fn project_tabs_return_to_last_section_across_projects_filters_and_restart(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let a = db.create_list("Tomorrow").unwrap().id;
    let mut filter = fern_core::SmartFilter { name: "My saved view".into(), ..Default::default() };
    db.save_filter(&filter).unwrap();
    let cursor = db.changes_since(0).unwrap().1;
    {
        let (view, app) = cx.add_window_view(|window, cx| {
            let mut v = TodoView::new(db.clone(), window, cx);
            v.toggle_lists(cx);
            v.select_view(View::List(a), window, cx);
            v
        });
        app.simulate_resize(size(px(1280.), px(760.)));
        app.run_until_parked();
        for route in [Route::All, Route::Tomorrow, Route::Week, Route::Filter(filter.id)] {
            // Ordinary navigation replaces the remembered section. The picker
            // must then select the same open tab without creating duplicates.
            if route != Route::All {
                app.update(|win, cx| view.update(cx, |v, cx| {
                    v.select_view(route.view().unwrap(), win, cx);
                    assert_eq!(v.tab_routes(), [route, Route::Project(a)]);
                    v.select_view(View::List(a), win, cx);
                }));
                app.run_until_parked();
            }
            click(app, "project-tabs-add");
            let label = app.update(|_, cx| route.name(i18n::t(cx), &view.read(cx).filters));
            app.simulate_input(&label);
            app.run_until_parked();
            assert!(app.debug_bounds("create-from-tab").is_none());
            app.update(|_, cx| assert_eq!(view.read(cx).projects.selected_route(), Some(route)));
            app.simulate_keystrokes("enter");
            app.run_until_parked();
            click(app, &format!("project-tab-{a}"));
            let tab = format!("tab-{}", route.slug());
            click(app, &tab);
            app.update(|_, cx| {
                let v = view.read(cx);
                assert_eq!(v.view, route.view().unwrap());
                assert_eq!(v.tab_routes(), [route, Route::Project(a)]);
                assert!(!v.show_lists);
            });
            app.simulate_keystrokes("ctrl-tab ctrl-shift-tab");
            app.run_until_parked();
            app.update(|_, cx| assert_eq!(view.read(cx).view, route.view().unwrap()));
        }
        click(app, &format!("project-tab-{a}"));
        click(app, "project-tabs-more");
        click(app, &format!("project-choice-filter:{}", filter.id));
        click(app, &format!("project-tab-{a}"));
        app.update(|_, cx| view.read(cx).save_tab_session());
    }
    let saved = db.setting("project_tabs:session:v1").unwrap().unwrap();
    assert!(!saved.contains("My saved view"));
    let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    app.simulate_resize(size(px(1250.), px(720.)));
    app.run_until_parked();
    let route = Route::Filter(filter.id);
    app.update(|_, cx| {
        assert_eq!(view.read(cx).view, View::List(a));
        assert_eq!(view.read(cx).tab_routes(), [route, Route::Project(a)]);
    });
    assert!(db.changes_since(cursor).unwrap().0.is_empty(), "navigation changed synced data");
    filter.name = "Renamed".into();
    db.save_filter(&filter).unwrap();
    let cursor = db.changes_since(cursor).unwrap().1;
    app.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
    click(app, "project-tabs-more");
    app.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.projects.entries.iter().any(|e| e.route == route && e.label == "Renamed"));
    });
    app.simulate_keystrokes("escape");
    context(app, &format!("tab-{}", route.slug()));
    click(app, "tab-smart-pin");
    assert_eq!(Route::load_pins(&db), [route]);
    assert!(db.changes_since(cursor).unwrap().0.is_empty(), "pinning changed synced data");
    db.delete_filter(filter.id).unwrap();
    let cursor = db.changes_since(cursor).unwrap().1;
    app.update(|_, cx| view.update(cx, |v, cx| {
        v.reload(cx);
        assert_eq!(v.tab_routes(), [Route::Project(a)]);
    }));
    assert_eq!(db.lists().unwrap().len(), 1);
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_old_session_unknown_section_and_duplicate_pins(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let a = db.create_list("Existing").unwrap().id;
    db.set_setting("project_tabs:open:v1", &a.to_string()).unwrap();
    db.set_setting("project_tabs:smart:v1", "inbox\ntoday\nbad\nfilter:bad\ntoday").unwrap();
    for section in [serde_json::Value::Null, serde_json::json!("future"), serde_json::json!(format!("filter:{a}"))] {
        let mut saved = serde_json::json!({"active":format!("list:{a}"), "sidebar":false});
        if !section.is_null() { saved["section"] = section; }
        db.set_setting("project_tabs:session:v1", &saved.to_string()).unwrap();
        let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
        app.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.tab_routes(), [Route::Inbox, Route::Today, Route::Project(a)]);
            assert!(!v.show_lists);
        });
    }
}

#[gpui::test]
fn project_tabs_first_visit_keep_button_and_conditional_pin_label(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    db.update_preferences(|p| p.tab_bar = TabBarMode::Always).unwrap();
    let [a, b] = ["First", "Second"].map(|name| db.create_list(name).unwrap().id);
    let cursor = db.changes_since(0).unwrap().1;
    let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    app.simulate_resize(size(px(1280.), px(770.)));
    app.run_until_parked();
    click(app, &format!("lists-item-list-{a}"));
    assert!(app.debug_bounds("project-tab-keep").unwrap().size.width > px(30.));
    click(app, "project-tab-keep");
    assert!(app.debug_bounds("project-tab-keep").is_none());
    click(app, &format!("lists-item-list-{b}"));
    app.update(|_, cx| {
        assert_eq!(view.read(cx).projects.tabs, [a, b]);
        assert_eq!(view.read(cx).projects.saved.preview_id(), Some(b));
    });
    app.update(|win, cx| {
        let tab = view.read(cx).projects.tab_focus.clone();
        win.focus(&tab, cx);
        win.focus_next(cx);
    });
    app.simulate_keystrokes("space");
    app.run_until_parked();
    assert!(app.debug_bounds("project-tab-keep").is_none());
    app.update(|win, cx| assert!(view.read(cx).projects.tab_focus.is_focused(win)));
    click(app, "todo-header-toggle-sidebar");
    click(app, &format!("project-tab-{a}"));
    context(app, &format!("project-tab-{a}"));
    click(app, "tab-pin");
    let name = format!("project-tab-{a}").leak();
    assert!(app.debug_bounds(name).unwrap().size.width >= px(120.));
    assert!(app.debug_bounds("tab-overflow-count").is_none());
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
    app.update(|win, cx| view.update(cx, |v, cx| {
        for n in 0..4 {
            let id = db.create_list(&format!("More {n}")).unwrap().id;
            v.select_view(View::List(id), win, cx);
        }
        v.select_view(View::List(a), win, cx);
    }));
    app.simulate_resize(size(px(640.), px(650.)));
    app.run_until_parked();
    assert_eq!(app.debug_bounds(name).unwrap().size.width, px(50.));
    assert!(app.debug_bounds("tab-overflow-count").is_some());
    click(app, "project-tabs-more");
    assert!(app.debug_bounds("project-switcher").is_some());
    assert_eq!(db.lists().unwrap().len(), 6);
}

#[gpui::test]
fn project_tabs_late_filter_survives_unrelated_pin_changes_and_locale_switch(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let filter = fern_core::SmartFilter { name: "Long saved filter name".into(), ..Default::default() };
    let route = Route::Filter(filter.id);
    db.set_setting("project_tabs:smart:v1", &format!("inbox\n{}\ntoday", route.slug())).unwrap();
    let (view, app) = cx.add_window_view(|win, cx| TodoView::new(db.clone(), win, cx));
    app.simulate_resize(size(px(1280.), px(720.)));
    app.run_until_parked();
    app.update(|_, cx| view.update(cx, |v, cx| {
        assert_eq!(v.projects.smart, [Route::Inbox, Route::Today]);
        v.change_smart_pin(Route::Today, Some(-1), cx);
        assert_eq!(Route::load_pins(&db), [Route::Today, route, Route::Inbox]);
        v.change_smart_pin(Route::Week, None, cx);
        v.change_smart_pin(Route::Week, Some(-2), cx);
        assert_eq!(Route::load_pins(&db), [Route::Week, route, Route::Today, Route::Inbox]);
        v.change_smart_pin(Route::Week, Some(2), cx);
        assert_eq!(Route::load_pins(&db), [Route::Today, route, Route::Inbox, Route::Week]);
        v.change_smart_pin(Route::Week, None, cx);
        assert_eq!(Route::load_pins(&db), [Route::Today, route, Route::Inbox]);
        db.save_filter(&filter).unwrap();
        v.reload(cx);
        assert_eq!(v.projects.smart, [Route::Today, route, Route::Inbox]);
        v.toggle_lists(cx);
    }));
    app.run_until_parked();
    click(app, &format!("tab-{}", route.slug()));
    for locale in [i18n::Locale::Ru, i18n::Locale::De, i18n::Locale::En] {
        app.update(|_, cx| cx.set_global(i18n::CurrentLocale(locale)));
        for width in [640., 740., 1130.] {
            app.simulate_resize(size(px(width), px(680.)));
            app.run_until_parked();
            let bar = app.debug_bounds("project-tabs").unwrap();
            let selected = app.debug_bounds(format!("tab-{}", route.slug()).leak()).unwrap();
            assert!(selected.left() >= bar.left() && selected.right() <= bar.right());
            assert!(bar.right() <= app.debug_bounds("project-tabs-add").unwrap().left());
        }
        click(app, "project-tabs-add");
        let q = app.update(|_, cx| i18n::t(cx).next_7_days_short.to_owned());
        app.simulate_input(&q);
        app.run_until_parked();
        app.update(|_, cx| assert_eq!(view.read(cx).projects.selected_route(), Some(Route::Week)));
        app.simulate_keystrokes("escape");
        app.run_until_parked();
    }
}

#[gpui::test]
fn project_tabs_automatic_navigation_only_opens_a_second_tab_on_request(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [a, b] = ["Research", "Planning"].map(|s| db.create_list(s).unwrap().id);
    let cursor = db.changes_since(0).unwrap().1;
    let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    app.simulate_resize(size(px(1220.), px(740.)));
    app.run_until_parked();
    let header = app.debug_bounds("todo-task-header").unwrap();
    let check = |app: &mut VisualTestContext, current: View, visible: bool, expected: &[Route]| {
        assert_eq!(app.debug_bounds("project-tabs").is_some(), visible);
        assert_eq!(app.debug_bounds("project-tabs-more").is_some(), visible);
        assert_eq!(app.debug_bounds("task-single-title").is_some(), !visible);
        assert!(app.debug_bounds("project-tabs-add").is_some());
        assert_eq!(app.debug_bounds("todo-task-header").unwrap().bottom(), header.bottom());
        app.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.preferences.tab_bar, TabBarMode::Automatic);
            assert_eq!(v.view, current);
            assert_eq!(v.tab_routes(), expected);
        });
    };
    check(app, View::Inbox, false, &[Route::Inbox]);
    for id in [a, b] {
        click(app, &format!("lists-item-list-{id}"));
        check(app, View::List(id), false, &[Route::Project(id)]);
    }
    click(app, "lists-item-view-Inbox");
    check(app, View::Inbox, false, &[Route::Inbox]);
    click(app, &format!("lists-item-list-{a}"));
    let b_row = app.debug_bounds(format!("lists-item-list-{b}").leak()).unwrap().center();
    app.simulate_mouse_down(b_row, MouseButton::Middle, Modifiers::default());
    app.simulate_mouse_up(b_row, MouseButton::Middle, Modifiers::default());
    app.run_until_parked();
    let pair = [Route::Project(a), Route::Project(b)];
    check(app, View::List(b), true, &pair);
    click(app, &format!("project-close-{b}"));
    check(app, View::List(a), false, &[Route::Project(a)]);
    click(app, "tab-undo");
    check(app, View::List(b), true, &pair);
    click(app, &format!("project-close-{b}"));
    let modifier = Modifiers {
        control: !cfg!(target_os = "macos"), platform: cfg!(target_os = "macos"), ..Default::default()
    };
    app.simulate_click(b_row, modifier);
    app.run_until_parked();
    check(app, View::List(b), true, &pair);
    app.simulate_click(b_row, modifier);
    app.run_until_parked();
    check(app, View::List(b), true, &pair);
    click(app, &format!("project-close-{a}"));
    check(app, View::List(b), false, &[Route::Project(b)]);
    click(app, "lists-item-view-Inbox");
    check(app, View::Inbox, false, &[Route::Inbox]);
    click(app, "project-tabs-add");
    click(app, &format!("project-choice-{a}"));
    check(app, View::List(a), true, &[Route::Inbox, Route::Project(a)]);
    click(app, &format!("project-close-{a}"));
    check(app, View::Inbox, false, &[Route::Inbox]);
    click(app, "project-tabs-add");
    click(app, "project-pin-inbox");
    app.simulate_keystrokes("escape");
    app.run_until_parked();
    check(app, View::Inbox, true, &[Route::Inbox]);
    context(app, "tab-inbox");
    click(app, "tab-smart-pin");
    check(app, View::Inbox, false, &[Route::Inbox]);
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_never_keeps_order_and_pins_across_navigation_and_restart(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|s| db.create_list(s).unwrap().id);
    let cursor = db.changes_since(0).unwrap().1;
    {
        let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
        app.simulate_resize(size(px(1240.), px(780.)));
        app.run_until_parked();
        click(app, &format!("lists-item-list-{a}"));
        click(app, "project-tabs-add");
        click(app, &format!("project-pin-{a}"));
        app.simulate_keystrokes("escape");
        app.run_until_parked();
        assert!(app.debug_bounds("project-tabs").is_some());
        for id in [b, c] {
            click(app, "project-tabs-add");
            click(app, &format!("project-choice-{id}"));
        }
        db.update_preferences(|p| p.tab_bar = TabBarMode::Never).unwrap();
        app.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
        app.run_until_parked();
        for id in [a, d] {
            click(app, &format!("lists-item-list-{id}"));
            assert!(app.debug_bounds("task-single-title").is_some());
            assert!(app.debug_bounds("project-tabs").is_none());
            assert!(app.debug_bounds("project-tabs-add").is_none());
        }
        app.simulate_keystrokes("ctrl-t ctrl-tab");
        app.run_until_parked();
        app.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.view, View::List(d));
            assert!(v.projects.menu.is_none());
            v.save_tab_session();
        });
    }
    let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    app.simulate_resize(size(px(1150.), px(740.)));
    app.run_until_parked();
    assert!(app.debug_bounds("project-tabs").is_none());
    app.update(|_, cx| assert_eq!(view.read(cx).view, View::List(d)));
    db.update_preferences(|p| p.tab_bar = TabBarMode::Automatic).unwrap();
    app.update(|_, cx| view.update(cx, |v, cx| {
        v.reload(cx);
        assert_eq!(v.projects.tabs, [a, b, c, d]);
        assert_eq!(v.projects.pins, [a]);
        assert_eq!(v.projects.saved.preview_id(), Some(d));
    }));
    app.run_until_parked();
    assert!(app.debug_bounds("project-tabs").is_some());
    assert_eq!(db.setting("project_tabs:open:v1").unwrap().unwrap(), format!("{b}\n{c}"));
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_breadcrumb_aligns_with_list_column(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    db.update_preferences(|p| p.tab_bar = TabBarMode::Never).unwrap();
    let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    for progress in [false, true] {
        let root = db.create_list(if progress { "Active" } else { "Empty" }).unwrap().id;
        let child = db.add_list(&fern_core::ListDraft {
            name: "Child".into(), parent_id: Some(root), ..Default::default()
        }).unwrap().id;
        if progress {
            // The root includes its child's progress.
            for done in [false, true] {
                let task = db.add_task("Work").unwrap();
                db.set_list(task.id, Some(child)).unwrap();
                db.set_completed(task.id, done).unwrap();
            }
        }
        app.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
        let crumb: &str = format!("breadcrumb-{root}").leak();
        for id in [root, child] {
            app.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::List(id), window, cx)));
            for scale in [1., 1.5] {
                app.simulate_resize(size(px(1200. / scale), px(900. / scale)));
                app.simulate_scale_factor_change(scale);
                for theme in [theme::Theme::light(), theme::Theme::dark()] {
                    app.update(|_, cx| {
                        theme::set(theme, cx);
                        cx.refresh_windows();
                    });
                    app.run_until_parked();
                    let title = app.debug_bounds("task-title-text").unwrap();
                    let toggle = app.debug_bounds("todo-header-toggle-sidebar").unwrap();
                    assert_eq!(toggle.size, size(px(26.), px(26.)));
                    assert!((toggle.center().y - title.center().y).abs() <= px(0.5));
                    let ring = app.debug_bounds("task-title-ring");
                    assert_eq!(ring.is_some(), progress);
                    if let Some(ring) = ring {
                        assert!((ring.center().y - title.center().y).abs() <= px(0.5));
                        assert!(toggle.right() < ring.left() && ring.right() < title.left());
                    }
                    if id == child {
                        let link = app.debug_bounds(crumb).unwrap();
                        let add = app.debug_bounds("quick-add-box").expect("quick-add field");
                        // The breadcrumb sits on the list column, flush with the quick-add field,
                        // not indented under the title. The link keeps a 3px hover inset.
                        // GPUI snaps the link edge to device pixels.
                        let delta = (link.left() + px(3.) - add.left()).abs();
                        assert!(delta <= px(1.5 / scale), "breadcrumb offset {delta:?} from quick-add at {scale}x");
                        assert!(link.left() < title.left(), "breadcrumb must stay left of the indented title");
                    } else {
                        assert!(app.debug_bounds("project-breadcrumbs").is_none());
                    }
                }
            }
        }
    }
}

#[gpui::test]
fn project_tabs_plain_heading_stays_usable_at_small_widths(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let id = db.create_list("Project name that exceeds the available space in a small window").unwrap().id;
    let (view, app) = cx.add_window_view(|window, cx| {
        let mut v = TodoView::new(db.clone(), window, cx);
        v.toggle_lists(cx);
        v.select_view(View::List(id), window, cx);
        v
    });
    for mode in [TabBarMode::Automatic, TabBarMode::Never, TabBarMode::Always, TabBarMode::Automatic] {
        db.update_preferences(|p| p.tab_bar = mode).unwrap();
        app.update(|_, cx| view.update(cx, |v, cx| v.reload(cx)));
        for width in [402., 640., 1150.] {
            app.simulate_resize(size(px(width), px(700.)));
            app.run_until_parked();
            let visible = mode == TabBarMode::Always;
            let header = app.debug_bounds("todo-task-header").unwrap();
            let layout = app.debug_bounds("project-layout-switch").unwrap();
            let more = app.debug_bounds("todo-header-more").unwrap();
            let heading = app.debug_bounds(if visible { "project-tabs" } else { "task-single-title" }).unwrap();
            assert!(heading.size.width >= px(65.) && heading.right() <= layout.left());
            assert!(layout.right() <= more.left() && more.right() <= px(width));
            assert_eq!(header.top(), px(0.));
            assert_eq!(app.debug_bounds("project-tabs-add").is_some(), mode != TabBarMode::Never);
            assert_eq!(app.debug_bounds("project-tabs-more").is_some(), visible);
            app.update(|_, cx| assert_eq!(view.read(cx).view, View::List(id)));
        }
        click(app, "project-layout-switch");
        assert!(app.debug_bounds("tab-board").is_some());
        app.simulate_keystrokes("escape");
        app.run_until_parked();
    }
}

#[gpui::test]
fn project_tabs_explicit_sections_can_close_on_either_side_and_reopen(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let project = db.create_list("Project").unwrap().id;
    let filter = fern_core::SmartFilter { name: "Saved view".into(), ..Default::default() };
    db.save_filter(&filter).unwrap();
    let cursor = db.changes_since(0).unwrap().1;
    {
        let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
        app.simulate_resize(size(px(1240.), px(760.)));
        app.run_until_parked();
        click(app, "project-tabs-add");
        click(app, "project-choice-today");
        app.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.view, View::Today);
            assert_eq!(v.tab_routes(), [Route::Inbox, Route::Today]);
        });
        click(app, "section-close-today");
        assert!(app.debug_bounds("task-single-title").is_some());
        app.update(|_, cx| assert_eq!(view.read(cx).view, View::Inbox));
        click(app, "tab-undo");
        click(app, "section-close-inbox");
        assert!(app.debug_bounds("project-tabs").is_none());
        app.update(|_, cx| assert_eq!(view.read(cx).view, View::Today));
        click(app, "tab-undo");
        app.update(|_, cx| assert_eq!(view.read(cx).tab_routes(), [Route::Inbox, Route::Today]));
        click(app, "section-close-inbox");
        click(app, "lists-item-view-Inbox");
        assert!(app.debug_bounds("project-tabs").is_none());
        let row = app.debug_bounds("lists-item-view-Today").unwrap().center();
        app.simulate_mouse_down(row, MouseButton::Middle, Modifiers::default());
        app.simulate_mouse_up(row, MouseButton::Middle, Modifiers::default());
        app.run_until_parked();
        click(app, "project-tabs-add");
        click(app, &format!("project-choice-filter:{}", filter.id));
        app.update(|_, cx| {
            let v = view.read(cx);
            assert_eq!(v.tab_routes(), [Route::Inbox, Route::Today, Route::Filter(filter.id)]);
            v.save_tab_session();
        });
    }
    let (view, app) = cx.add_window_view(|window, cx| TodoView::new(db.clone(), window, cx));
    app.simulate_resize(size(px(1240.), px(760.)));
    app.run_until_parked();
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::Filter(filter.id));
        assert_eq!(v.tab_routes(), [Route::Inbox, Route::Today, Route::Filter(filter.id)]);
    });
    context(app, "tab-today");
    click(app, "tab-close");
    click(app, &format!("section-close-filter:{}", filter.id));
    assert!(app.debug_bounds("project-tabs").is_none());
    click(app, "project-tabs-add");
    click(app, &format!("project-choice-{project}"));
    click(app, "section-close-inbox");
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::List(project));
        assert_eq!(v.tab_routes(), [Route::Project(project)]);
    });
    assert!(app.debug_bounds("task-single-title").is_some());
    click(app, "project-tabs-add");
    click(app, "project-choice-inbox");
    click(app, &format!("project-tab-{project}"));
    click(app, "project-tabs-add");
    click(app, "project-choice-today");
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.tab_routes(), [Route::Inbox, Route::Today, Route::Project(project)]);
        assert_eq!(v.view, View::Today);
    });
    click(app, "lists-item-view-Tomorrow");
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.tab_routes(), [Route::Inbox, Route::Tomorrow, Route::Project(project)]);
        assert_eq!(v.view, View::Tomorrow);
    });
    assert!(!db.setting("project_tabs:session:v1").unwrap().unwrap().contains("Saved view"));
    assert!(db.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn workspaces_share_pins_and_history_but_keep_their_strip_layout_and_drafts(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [a, b, c] = ["Alpha", "Beta", "Pinned"].map(|name| db.create_list(name).unwrap().id);
    let left = cx.add_window(|window, cx| TodoView::for_workspace(db.clone(), window, true, cx));
    left.update(cx, |v, window, cx| v.select_sidebar_project(a, true, window, cx)).unwrap();
    let right = cx.add_window(|window, cx| TodoView::for_workspace(db.clone(), window, false, cx));
    right.update(cx, |v, window, cx| {
        assert!(v.projects.tabs.is_empty());
        v.select_sidebar_project(b, true, window, cx);
        v.toggle_project_pin(c, window, cx);
        v.change_smart_pin(Route::Today, None, cx);
        v.toggle_lists(cx);
        v.quick_add.input.update(cx, |input, cx| input.set_text("Local draft", cx));
        v.save_tab_session();
    }).unwrap();
    cx.run_until_parked();
    left.update(cx, |v, window, cx| {
        assert_eq!(v.view, View::List(a));
        assert_eq!(v.projects.tabs, [c, a]);
        assert_eq!(v.projects.smart, [Route::Today]);
        assert_eq!(v.projects.saved.visible(&v.lists, &v.archived_list_ids).1, [b, a]);
        assert!(v.quick_add.input.read(cx).text().is_empty());
        assert!(v.show_lists);
        v.save_tab_session();
        v.select_sidebar_project(b, true, window, cx);
        v.set_layout(true, false, cx);
        v.panel_event(lists_panel::PanelEvent::ToggleTags, window, cx);
        v.reload(cx);
    }).unwrap();
    cx.run_until_parked();
    right.update(cx, |v, window, cx| {
        assert_eq!(v.view, View::List(b));
        assert_eq!(v.projects.tabs, [c, b]);
        assert!(!v.show_lists);
        assert!(!v.kanban.enabled);
        assert!(!v.tags_collapsed);
        assert_eq!(v.quick_add.input.read(cx).text(), "Local draft");
        v.set_layout(false, true, cx);
        v.select_sidebar_project(a, true, window, cx);
        v.close_project_tab(a, window, cx);
        assert_eq!(v.projects.tabs, [c, b]);
        assert!(v.timeline.enabled);
        v.save_tab_session();
    }).unwrap();
    cx.run_until_parked();
    left.update(cx, |v, _, cx| {
        v.reload_inner(false, false, cx);
        assert_eq!(v.projects.tabs, [c, a, b]);
        assert!(v.projects.closed.is_empty());
        assert!(v.kanban.enabled && !v.timeline.enabled);
        assert!(v.tags_collapsed);
        assert_eq!(ProjectTabs::load(&db).unwrap().strip(&v.lists, &v.archived_list_ids).0, [c, a, b]);
    }).unwrap();
    let restored = cx.add_window(|window, cx| TodoView::new(db, window, cx));
    restored.update(cx, |v, _, _| {
        assert_eq!(v.view, View::List(a));
        assert!(v.show_lists);
    }).unwrap();
}
