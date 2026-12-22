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

fn bounds(app: &mut VisualTestContext, name: &str) -> gpui::Bounds<Pixels> {
    app.debug_bounds(name.to_owned().leak()).unwrap_or_else(|| panic!("missing {name}"))
}

fn begin(app: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let mods = Modifiers::default();
    app.simulate_mouse_move(from, None, mods);
    app.simulate_mouse_down(from, MouseButton::Left, mods);
    app.simulate_mouse_move(point(from.x + px(8.), from.y), Some(MouseButton::Left), mods);
    app.simulate_mouse_move(to, Some(MouseButton::Left), mods);
    app.run_until_parked();
}

fn release(app: &mut VisualTestContext, to: Point<Pixels>) {
    app.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    app.run_until_parked();
}

#[gpui::test]
fn project_tabs_cross_has_one_anchor_and_does_not_jump_during_repeated_close(cx: &mut TestAppContext) {
    init(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let ids = ["A", "A long project name that cannot fit", "C", "D"].map(|n| store.create_list(n).unwrap().id);
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(store.clone(), win, cx);
        v.toggle_lists(cx);
        v.select_tab_destination(View::Today, win, cx);
        for id in ids {
            v.select_tab_destination(View::List(id), win, cx);
        }
        v
    });
    app.simulate_resize(size(px(1130.), px(720.)));
    app.run_until_parked();
    let check = |app: &mut VisualTestContext, tab: &str, cross: &str| {
        let rect = bounds(app, tab);
        let close = bounds(app, cross);
        assert_eq!(close.size, size(px(24.), px(24.)));
        assert_eq!(rect.right() - close.right(), px(8.), "{tab}");
        assert_eq!(rect.center().y, close.center().y, "{tab}");
        close.center()
    };
    let cross = |app: &mut VisualTestContext, id| check(app, &format!("project-tab-{id}"), &format!("project-close-{id}"));
    for width in [1510., 736., 1130.] {
        app.simulate_resize(size(px(width), px(720.)));
        app.run_until_parked();
        check(app, "tab-inbox", "section-close-inbox");
        check(app, "tab-today", "section-close-today");
        for id in ids { cross(app, id); }
    }
    let target = cross(app, ids[0]);
    app.simulate_mouse_move(target, None, Modifiers::default());
    for id in &ids[1..3] {
        app.simulate_click(target, Modifiers::default());
        app.run_until_parked();
        assert_eq!(cross(app, *id), target);
    }
    app.update(|_, cx| assert_eq!(view.read(cx).projects.tabs, ids[2..]));
    app.simulate_mouse_move(point(px(770.), px(450.)), None, Modifiers::default());
    app.run_until_parked();
    assert!(cross(app, ids[2]).x > target.x);
}

#[gpui::test]
fn project_tabs_close_anchor_survives_today_toolbar_appearing_and_disappearing(cx: &mut TestAppContext) {
    init(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let ids = ["A", "B", "C", "D"].map(|s| store.create_list(s).unwrap().id);
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(store, win, cx);
        v.toggle_lists(cx);
        v.select_tab_destination(View::Today, win, cx);
        for id in ids { v.select_tab_destination(View::List(id), win, cx); }
        v.select_route(Route::Inbox, win, cx);
        v
    });
    app.simulate_resize(size(px(1130.), px(720.)));
    app.run_until_parked();
    let target = bounds(app, "section-close-inbox").center();
    app.simulate_mouse_move(target, None, Modifiers::default());
    app.simulate_click(target, Modifiers::default());
    app.run_until_parked();
    app.update(|_, cx| assert_eq!(view.read(cx).view, View::Today));
    assert_eq!(bounds(app, "section-close-today").center(), target);
    app.simulate_click(target, Modifiers::default());
    app.run_until_parked();
    app.update(|_, cx| assert_eq!(view.read(cx).view, View::List(ids[0])));
    assert_eq!(bounds(app, &format!("project-close-{}", ids[0])).center(), target);
}

#[gpui::test]
fn project_tabs_live_drag_uses_the_original_tab_and_cancels_without_side_effects(cx: &mut TestAppContext) {
    init(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let [a, b, c] = ["Design", "Inbox cleanup", "Reading"].map(|n| store.create_list(n).unwrap().id);
    let cursor = store.changes_since(0).unwrap().1;
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(store.clone(), win, cx);
        v.toggle_lists(cx);
        for id in [a, b, c] { v.select_tab_destination(View::List(id), win, cx); }
        v
    });
    app.simulate_resize(size(px(1360.), px(760.)));
    app.run_until_parked();
    let tab = |app: &mut VisualTestContext, id| bounds(app, &format!("project-tab-{id}"));
    let from = tab(app, a);
    let over = tab(app, c).center();
    let saved = || store.setting("project_tabs:open:v1").unwrap().unwrap();
    let original = saved();
    begin(app, from.center(), over);
    let moving = bounds(app, "moving-tab");
    assert_eq!(moving.size, from.size);
    assert_eq!(moving.center(), over);
    assert_eq!(tab(app, b).left(), from.left());
    assert_eq!(saved(), original);
    app.simulate_keystrokes("escape");
    app.run_until_parked();
    assert!(app.debug_bounds("moving-tab").is_none());
    release(app, over);
    assert_eq!(tab(app, a), from);
    assert_eq!(saved(), original);
    begin(app, from.center(), over);
    release(app, point(over.x, over.y + px(135.)));
    assert_eq!(saved(), original);
    begin(app, from.center(), over);
    release(app, over);
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.projects.tabs, [b, c, a]);
        assert_eq!(v.view, View::List(c));
    });
    assert_ne!(saved(), original);
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
}

#[gpui::test]
fn project_tabs_drag_sections_between_projects_and_restore_only_local_order(cx: &mut TestAppContext) {
    init(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let [a, b] = ["Alpha", "Beta"].map(|n| store.create_list(n).unwrap().id);
    let cursor = store.changes_since(0).unwrap().1;
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(store.clone(), win, cx);
        v.toggle_lists(cx);
        v.select_tab_destination(View::Today, win, cx);
        for id in [a, b] { v.select_tab_destination(View::List(id), win, cx); }
        v
    });
    app.simulate_resize(size(px(1360.), px(760.)));
    app.run_until_parked();
    let from = bounds(app, "tab-today").center();
    let to = bounds(app, &format!("project-tab-{a}")).center();
    begin(app, from, to);
    release(app, to);
    let mixed = [Route::Inbox, Route::Project(a), Route::Today, Route::Project(b)];
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.tab_routes(), mixed);
        v.save_tab_session();
    });
    let (restored, other) = cx.add_window_view(|win, cx| TodoView::new(store.clone(), win, cx));
    other.run_until_parked();
    other.update(|_, cx| restored.update(cx, |v, cx| {
        assert_eq!(v.tab_routes(), mixed);
        assert_eq!(v.adjacent_tab(Route::Today, 1), Some(Route::Project(b)));
        assert!(v.reorder_tab(Route::Project(b), Route::Inbox, cx));
        assert_eq!(v.tab_routes(), [Route::Project(b), Route::Inbox, Route::Project(a), Route::Today]);
        assert_eq!(v.projects.tabs, [b, a]);
    }));
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
}

fn advance_frame(app: &mut VisualTestContext, ms: u64) {
    app.executor().advance_clock(std::time::Duration::from_millis(ms));
    app.update(|window, cx| window.simulate_next_frame(cx));
    app.run_until_parked();
}

#[gpui::test]
fn project_tabs_motion_tracks_pointer_and_interpolates_neighbours_until_release(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [a, b, c] = ["A", "B", "C"].map(|n| db.create_list(n).unwrap().id);
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(db, win, cx);
        for id in [a, b, c] { v.select_tab_destination(View::List(id), win, cx); }
        v
    });
    app.simulate_resize(size(px(1420.), px(700.)));
    app.run_until_parked();
    app.update(|_, cx| cx.set_reduce_motion(false));
    let tab = |app: &mut VisualTestContext, id| bounds(app, &format!("project-tab-{id}"));
    let from = tab(app, a);
    let neighbour = tab(app, b);
    let grab = point(from.left() + px(20.), from.center().y);
    let over = point(grab.x + neighbour.size.width - px(18.), grab.y + px(6.));
    begin(app, grab, over);
    let lifted = bounds(app, "moving-tab");
    assert_eq!(lifted.left(), over.x - px(20.));
    assert_eq!(lifted.top(), from.top());
    advance_frame(app, 45);
    let between = tab(app, b).left();
    assert!(between < neighbour.left() && between > from.left(), "{between:?}");
    advance_frame(app, 130);
    assert_eq!(tab(app, b).left(), from.left());
    release(app, over);
    advance_frame(app, 160);
    assert_eq!(tab(app, a), neighbour);
    assert!(app.debug_bounds("moving-tab").is_none());
    app.update(|_, cx| assert_eq!(view.read(cx).projects.tabs, [b, a, c]));
}

#[gpui::test]
fn project_tabs_reorder_pins_only_within_their_lane_and_reject_a_stale_drop(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let [a, b, c, d] = ["Pin", "B", "C", "D"].map(|n| db.create_list(n).unwrap().id);
    db.set_setting("project_tabs:smart:v1", "inbox").unwrap();
    db.set_setting("project_tabs:pins:v1", &a.to_string()).unwrap();
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(db.clone(), win, cx);
        for id in [b, c, d] { v.select_tab_destination(View::List(id), win, cx); }
        v
    });
    app.simulate_resize(size(px(1440.), px(710.)));
    app.run_until_parked();
    let tab = |app: &mut VisualTestContext, id| bounds(app, &format!("project-tab-{id}")).center();
    let inbox = bounds(app, "tab-inbox").center();
    let pin = tab(app, a);
    begin(app, inbox, pin);
    release(app, pin);
    let ordered = [Route::Project(a), Route::Inbox, Route::Project(b), Route::Project(c), Route::Project(d)];
    app.update(|_, cx| assert_eq!(view.read(cx).tab_routes(), ordered));
    let first = tab(app, b);
    let last = tab(app, d);
    begin(app, last, pin);
    release(app, pin);
    app.update(|_, cx| assert_eq!(view.read(cx).tab_routes(), ordered));
    let saved = db.setting("project_tabs:open:v1").unwrap();
    begin(app, last, first);
    db.set_list_archived(c, true).unwrap();
    app.update(|_, cx| view.update(cx, |v, cx| v.reload_inner(false, false, cx)));
    app.run_until_parked();
    release(app, first);
    assert_eq!(db.setting("project_tabs:open:v1").unwrap(), saved);
    db.set_list_archived(c, false).unwrap();
    app.update(|_, cx| view.update(cx, |v, cx| v.reload_inner(false, false, cx)));
    app.run_until_parked();
    app.update(|_, cx| assert_eq!(view.read(cx).tab_routes(), ordered));
}

#[gpui::test]
fn project_tabs_drag_active_expanded_pin_across_two_short_pins_and_back(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let a = db.create_list("Work").unwrap().id;
    let b = db.create_list("Personal").unwrap().id;
    db.set_setting("project_tabs:smart:v1", "inbox\ntoday").unwrap();
    db.set_setting("project_tabs:pins:v1", &a.to_string()).unwrap();
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(db, win, cx);
        v.select_tab_destination(View::List(b), win, cx);
        v.select_tab_destination(View::List(a), win, cx);
        v
    });
    app.simulate_resize(size(px(1460.), px(710.)));
    app.run_until_parked();
    let project = format!("project-tab-{a}");
    let expanded = bounds(app, &project);
    let first = bounds(app, "tab-inbox");
    assert!(expanded.size.width > first.size.width * 2.);
    begin(app, expanded.center(), first.center());
    release(app, first.center());
    assert_eq!(bounds(app, &project).left(), first.left());
    app.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.view, View::List(a));
        assert_eq!(v.tab_routes(), [Route::Project(a), Route::Inbox, Route::Today, Route::Project(b)]);
    });
    let from = bounds(app, &project).center();
    let to = bounds(app, "tab-today").center();
    begin(app, from, to);
    release(app, to);
    assert_eq!(bounds(app, &project), expanded);
    app.update(|_, cx| assert_eq!(
        view.read(cx).tab_routes(), [Route::Inbox, Route::Today, Route::Project(a), Route::Project(b)]
    ));
}

#[gpui::test]
fn project_tabs_edge_scroll_reaches_hidden_items_and_escape_restores_offset(cx: &mut TestAppContext) {
    init(cx);
    let db = Rc::new(Store::open_in_memory().unwrap());
    let ids = (0..9).map(|i| db.create_list(&format!("Project {i}")).unwrap().id).collect::<Vec<_>>();
    let (view, app) = cx.add_window_view(|win, cx| {
        let mut v = TodoView::new(db.clone(), win, cx);
        v.toggle_lists(cx);
        for id in ids.iter().chain(ids.first()) { v.select_tab_destination(View::List(*id), win, cx); }
        v
    });
    app.simulate_resize(size(px(755.), px(700.)));
    app.run_until_parked();
    let handle = app.update(|_, cx| view.read(cx).projects.strip_scroll.clone());
    let track = handle.bounds();
    let start = handle.offset();
    let from = bounds(app, &format!("project-tab-{}", ids[0])).center();
    let edge = point(track.right() - px(4.), from.y);
    begin(app, from, edge);
    for _ in 0..12 { advance_frame(app, 45); }
    assert!(handle.offset().x < start.x - px(100.));
    app.simulate_keystrokes("escape");
    app.run_until_parked();
    release(app, edge);
    assert_eq!(handle.offset(), start);
    app.update(|_, cx| assert_eq!(view.read(cx).projects.tabs, ids));
    begin(app, from, edge);
    for _ in 0..65 { advance_frame(app, 45); }
    release(app, edge);
    app.update(|_, cx| {
        let mut expected = ids;
        expected.rotate_left(1);
        assert_eq!(view.read(cx).projects.tabs, expected);
    });
}
