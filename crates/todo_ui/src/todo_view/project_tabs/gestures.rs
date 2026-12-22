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
