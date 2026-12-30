use super::*;
use crate::column::PANORAMIC_MIN_WIDTH;
use fern_core::{ListDraft, TaskDraft};
use gpui::{Modifiers, TestAppContext, size};

fn setup_app(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .expect("load default keymap")
                .is_empty()
        );
    });
}

fn bounds_of(
    cx: &mut gpui::VisualTestContext,
    selector: impl Into<String>,
) -> Option<gpui::Bounds<Pixels>> {
    let key: &'static str = Box::leak(selector.into().into_boxed_str());
    cx.debug_bounds(key)
}

fn click(cx: &mut gpui::VisualTestContext, selector: impl Into<String>) {
    let selector = selector.into();
    let bounds = bounds_of(cx, &selector).unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

#[test]
fn overview_period_steps_respect_calendar_and_iso_boundaries() {
    let date = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
    let today = date(2026, 12, 31);
    for (slot, next) in [
        (HorizonSlot::Today, ColumnTarget::Day(date(2027, 1, 1))),
        (
            HorizonSlot::Week,
            ColumnTarget::Horizon(Horizon::Week { year: 2027, week: 1 }),
        ),
        (
            HorizonSlot::Month,
            ColumnTarget::Horizon(Horizon::Month { year: 2027, month: 1 }),
        ),
        (
            HorizonSlot::Quarter,
            ColumnTarget::Horizon(Horizon::Quarter {
                year: 2027,
                quarter: 1,
            }),
        ),
        (HorizonSlot::Year, ColumnTarget::Horizon(Horizon::Year(2027))),
        (HorizonSlot::Decade, ColumnTarget::Horizon(Horizon::Decade(2030))),
    ] {
        let current = slot.target(today);
        assert_eq!(current.shift(1), next);
        assert_eq!(next.shift(-1), current);
    }
    assert_eq!(
        HorizonSlot::Week.target(date(2021, 1, 1)),
        ColumnTarget::Horizon(Horizon::Week { year: 2020, week: 53 }),
    );
    let february = HorizonSlot::Today.target(date(2024, 2, 28));
    assert_eq!(february.shift(1), ColumnTarget::Day(date(2024, 2, 29)));
    assert_eq!(february.shift(2), ColumnTarget::Day(date(2024, 3, 1)));
}

#[gpui::test]
fn overview_pagers_change_only_their_own_period_and_never_reschedule_tasks(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = HorizonsView::today();
    let week = Horizon::current_week(today);
    let month = Horizon::current_month(today);
    let add = |horizon: Horizon| {
        let task = store
            .create_task(
                TaskDraft {
                    title: horizon.as_code(),
                    horizon: Some(horizon),
                    ..Default::default()
                },
                false,
            )
            .unwrap();
        format!("horizons-task-{}", task.id)
    };
    let current = add(week);
    let previous = add(week.shift(-1));
    let next = add(week.shift(1));
    let next_month = add(month.shift(1));
    let before = store.tasks().unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1400.), px(720.)));
    cx.run_until_parked();

    let week_col = bounds_of(cx, format!("horizons-col-horizon-{}", week.as_code())).unwrap();
    let task = bounds_of(cx, &current).unwrap();
    cx.simulate_mouse_move(week_col.center(), None, Modifiers::default());
    let panel = cx.debug_bounds("horizons-week-pager").unwrap();
    assert!((panel.center().x - week_col.center().x).abs() <= px(1.));
    assert!(panel.bottom() <= week_col.bottom() && panel.top() > task.bottom());
    cx.simulate_mouse_move(panel.center(), None, Modifiers::default());
    assert_eq!(bounds_of(cx, &current), Some(task));
    click(cx, "horizons-week-reset");
    assert_eq!(bounds_of(cx, &current), Some(task));
    assert!(bounds_of(cx, &next).is_none());
    assert!(bounds_of(cx, &previous).is_none());

    click(cx, "horizons-month-next");
    let month_row = bounds_of(cx, &next_month).unwrap();
    for (action, delta, visible) in [("previous", -1, &previous), ("next", 1, &next)] {
        click(cx, format!("horizons-week-{action}"));
        let code = week.shift(delta).as_code();
        assert!(bounds_of(cx, format!("horizons-col-title-horizon-{code}")).is_some());
        assert!(bounds_of(cx, visible).is_some());
        assert!(bounds_of(cx, &current).is_none());
        assert_eq!(bounds_of(cx, &next_month), Some(month_row));
        click(cx, "horizons-week-reset");
        assert_eq!(bounds_of(cx, &current), Some(task));
        assert_eq!(bounds_of(cx, &next_month), Some(month_row));
        assert_eq!(cx.debug_bounds("horizons-week-pager"), Some(panel));
    }
    assert!(view.read_with(cx, |view, _| view.undo_stack.is_empty()));
    assert_eq!(store.tasks().unwrap(), before);
}

#[gpui::test]
fn overview_pagers_follow_expanded_time_slots_and_zoom_the_viewed_period(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1500.), px(720.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-inbox-pager").is_none());
    assert!(cx.debug_bounds("horizons-life-pager").is_none());
    assert!(cx.debug_bounds("horizons-quarter-pager").is_none());
    click(cx, "horizons-strip-quarter");
    click(cx, "horizons-strip-decade");
    let today = HorizonsView::today();
    for slot in [
        HorizonSlot::Today,
        HorizonSlot::Week,
        HorizonSlot::Month,
        HorizonSlot::Quarter,
        HorizonSlot::Year,
        HorizonSlot::Decade,
    ] {
        click(cx, format!("horizons-{}-next", slot.key()));
        let target = slot.target(today).shift(1);
        assert!(bounds_of(cx, format!("inline-add-{}", target.debug_key())).is_some());
    }
    let quarter = HorizonSlot::Quarter.target(today).shift(1);
    click(cx, "horizons-collapse-quarter");
    assert!(cx.debug_bounds("horizons-quarter-pager").is_none());
    click(cx, "horizons-strip-quarter");
    click(cx, format!("horizons-col-title-{}", quarter.debug_key()));
    assert_eq!(
        view.read_with(cx, |v, _| (v.mode, v.period_offset)),
        (HorizonsMode::Quarters, 1)
    );
    assert!(cx.debug_bounds("horizons-quarter-pager").is_none());
    click(cx, "horizons-tab-horizons");
    cx.update(|_, cx| view.update(cx, |v, cx| v.focus_horizon(Horizon::current_week(today), cx)));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.column_offset(HorizonSlot::Week)), 0);
    assert_eq!(
        view.read_with(cx, |v, _| v.column_offset(HorizonSlot::Quarter)),
        1
    );
}

#[gpui::test]
fn navigation_preserves_other_drafts_and_creation_uses_the_displayed_period(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1400.), px(720.)));
    cx.run_until_parked();

    let today = HorizonsView::today();
    let week = Horizon::current_week(today).shift(1);
    click(cx, "horizons-week-next");
    click(cx, format!("inline-add-horizon-{}", week.as_code()));
    cx.simulate_input("Draft");
    click(cx, "horizons-today-previous");
    view.read_with(cx, |v, cx| {
        let (target, input, _) = v.inline_add.as_ref().unwrap();
        assert_eq!(*target, ColumnTarget::Horizon(week));
        assert_eq!(input.read(cx).text(), "Draft");
    });
    assert!(store.tasks().unwrap().is_empty());
    click(cx, format!("inline-add-active-horizon-{}", week.as_code()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    click(cx, "horizons-week-reset");
    assert!(view.read_with(cx, |v, _| v.inline_add.is_none()));
    let yesterday = today - Duration::days(1);
    click(cx, format!("inline-add-day-{yesterday}"));
    cx.simulate_input("Dated");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let tasks = store.tasks().unwrap();
    let weekly = tasks.iter().find(|t| t.title == "Draft").unwrap();
    assert_eq!((weekly.horizon, weekly.due_date), (Some(week), None));
    let dated = tasks.iter().find(|t| t.title == "Dated").unwrap();
    assert_eq!((dated.horizon, dated.due_date), (None, Some(yesterday)));
}

#[gpui::test]
fn keyboard_skips_current_reset_and_retains_focus_after_reset(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1000.), px(720.)));
    cx.update(|window, cx| window.focus(&view.read(cx).focus_handle.clone(), cx));
    cx.run_until_parked();
    let press = |cx: &mut gpui::VisualTestContext, key: &str| {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    };
    let focused = |cx: &mut gpui::VisualTestContext, slot| {
        cx.update(|window, cx| {
            view.read(cx).column_pagers[&slot]
                .focus
                .contains_focused(window, cx)
        })
    };
    // Two tab stops on the current day. The disabled reset is skipped.
    press(cx, "tab");
    assert!(focused(cx, HorizonSlot::Today));
    press(cx, "tab");
    press(cx, "tab");
    assert!(focused(cx, HorizonSlot::Week));
    press(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.column_offset(HorizonSlot::Week)), -1);
    press(cx, "tab");
    press(cx, "space");
    assert_eq!(view.read_with(cx, |v, _| v.column_offset(HorizonSlot::Week)), 0);
    assert!(focused(cx, HorizonSlot::Week));
    press(cx, "tab");
    assert!(focused(cx, HorizonSlot::Month));
    press(cx, "shift-tab");
    press(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.column_offset(HorizonSlot::Week)), 1);
    click(cx, "horizons-week-reset");
    press(cx, "tab");
    assert!(focused(cx, HorizonSlot::Month));
}

#[gpui::test]
fn failed_read_preserves_horizon_tasks_and_counts_until_retry(cx: &mut TestAppContext) {
    setup_app(cx);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tasks.db");
    let store = Rc::new(Store::open(&path).unwrap());
    store.add_task("Keep me").unwrap();
    let connection = rusqlite::Connection::open(path).unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    let counts = cx.update(|_, cx| view.read(cx).slot_open_counts);
    connection.execute("UPDATE tasks SET title = CAST(title AS BLOB)", []).unwrap();
    cx.update(|_, cx| view.update(cx, |view, cx| {
        view.sync_external(cx);
        assert!(view.load_error.is_some() && view.dirty);
        assert_eq!(view.tasks[0].title, "Keep me");
        assert_eq!(view.slot_open_counts, counts);
    }));
    connection.execute("UPDATE tasks SET title = 'Repaired'", []).unwrap();
    cx.update(|_, cx| view.update(cx, |view, cx| {
        view.reload(cx);
        assert!(view.load_error.is_none() && !view.dirty);
        assert_eq!(view.tasks[0].title, "Repaired");
    }));
}

#[gpui::test]
fn horizons_fits_six_columns_edge_to_edge_at_1000px_and_persists_collapsed_strips(
    cx: &mut TestAppContext,
) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let week_code = Horizon::current_week(today).as_code();
    let month_code = Horizon::current_month(today).as_code();
    let quarter_code = Horizon::current_quarter(today).as_code();
    let year_code = Horizon::current_year(today).as_code();
    let decade_code = Horizon::current_decade(today).as_code();
    let today_key = format!("day-{}", today.format("%Y-%m-%d"));

    let (_view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    // Simulates 1920px @ 150% DPI inside TodoView (1280 logical - 50 rail - 230 sidebar = 1000px).
    cx.simulate_resize(size(px(1000.), px(720.)));
    cx.run_until_parked();

    // No duplicate inner sidebar exists; top strip bar is rendered cleanly.
    assert!(cx.debug_bounds("horizons-top-strip").is_some());

    let cols = [
        "horizons-col-inbox".to_owned(),
        format!("horizons-col-{today_key}"),
        format!("horizons-col-horizon-{week_code}"),
        format!("horizons-col-horizon-{month_code}"),
        format!("horizons-col-horizon-{year_code}"),
        "horizons-col-horizon-LIFE".to_owned(),
    ];
    for col in &cols {
        let bounds = bounds_of(cx, col.clone()).unwrap_or_else(|| panic!("missing column {col}"));
        assert!(
            bounds.size.width >= px(PANORAMIC_MIN_WIDTH),
            "column {col} width {:?} < {PANORAMIC_MIN_WIDTH}px",
            bounds.size.width
        );
    }
    let life_bounds = bounds_of(cx, "horizons-col-horizon-LIFE").expect("life bounds");
    assert!(
        life_bounds.right() <= px(1001.),
        "all 6 open columns + 2x28px strips must fit edge-to-edge inside 1000px (life right = {:?})",
        life_bounds.right()
    );

    let q_strip = cx.debug_bounds("horizons-strip-quarter").expect("quarter strip");
    let d_strip = cx.debug_bounds("horizons-strip-decade").expect("decade strip");
    assert!((q_strip.size.width - px(28.)).abs() < px(1.));
    assert!((d_strip.size.width - px(28.)).abs() < px(1.));
    assert!(bounds_of(cx, format!("horizons-col-horizon-{quarter_code}")).is_none());
    assert!(bounds_of(cx, format!("horizons-col-horizon-{decade_code}")).is_none());

    // Expand Quarter and Decade -> persists "" so a fresh view keeps all 8 open.
    cx.simulate_click(q_strip.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(bounds_of(cx, format!("horizons-col-horizon-{quarter_code}")).is_some());
    assert_eq!(store.setting(SETTING_COLLAPSED_COLS).unwrap().as_deref(), Some("decade"));

    cx.simulate_resize(size(px(1400.), px(720.)));
    cx.run_until_parked();
    let d_center = cx.debug_bounds("horizons-strip-decade").expect("d strip").center();
    cx.simulate_click(d_center, Modifiers::default());
    cx.run_until_parked();
    assert!(bounds_of(cx, format!("horizons-col-horizon-{decade_code}")).is_some());
    assert_eq!(store.setting(SETTING_COLLAPSED_COLS).unwrap().as_deref(), Some(""));

    let persisted_open = cx.update(|window, cx| {
        let fresh = cx.new(|cx| HorizonsView::new(store.clone(), window, cx));
        fresh.read(cx).collapsed_cols.is_empty()
    });
    assert!(persisted_open, "empty collapsed setting must keep all 8 columns expanded");
}

#[gpui::test]
fn inline_add_creates_tasks_in_each_column_with_mutual_exclusion(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let week = Horizon::current_week(today);
    let month = Horizon::current_month(today);
    let year = Horizon::current_year(today);

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    let cases = [
        ("inbox".to_owned(), "Inbox capture"),
        (format!("day-{}", today.format("%Y-%m-%d")), "Today standup"),
        (format!("horizon-{}", week.as_code()), "Weekly release"),
        (format!("horizon-{}", month.as_code()), "Monthly reading"),
        (format!("horizon-{}", year.as_code()), "Yearly marathon"),
        ("horizon-LIFE".to_owned(), "Life dream"),
    ];

    for (col_key, title) in cases {
        let btn = bounds_of(cx, format!("inline-add-{col_key}"))
            .unwrap_or_else(|| panic!("missing inline-add-{col_key}"));
        cx.simulate_click(btn.center(), Modifiers::default());
        cx.run_until_parked();
        cx.simulate_input(title);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    assert!(view.read_with(cx, |v, _| v.inline_add.is_some()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| v.inline_add.is_none()));

    let all = store.tasks().expect("tasks");
    let by_title = |name: &str| all.iter().find(|t| t.title == name).expect(name).clone();

    assert!(is_horizons_inbox(&by_title("Inbox capture")));
    assert_eq!(by_title("Today standup").due_date, Some(today));
    assert_eq!(by_title("Today standup").horizon, None);
    assert_eq!(by_title("Weekly release").horizon, Some(week));
    assert_eq!(by_title("Weekly release").due_date, None);
    assert_eq!(by_title("Monthly reading").horizon, Some(month));
    assert_eq!(by_title("Yearly marathon").horizon, Some(year));
    assert_eq!(by_title("Life dream").horizon, Some(Horizon::Life));
}

#[gpui::test]
fn stale_repeat_undo_does_not_enter_the_horizons_redo_stack(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let id = store.add_task("Daily task").unwrap().id;
    let today = HorizonsView::today();
    store.set_repeat(id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), today).unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| {
        v.toggle_task_done(id, cx);
        assert_eq!(v.undo_stack.len(), 1);
        store.set_due(id, Some(today + Duration::days(3)), None).unwrap();
        let cursor = store.sync_position().unwrap();
        assert!(!v.perform_undo(window, cx));
        assert!(v.redo_stack.is_empty());
        assert_eq!(store.sync_position().unwrap(), cursor);
        let toast = desktop_common::plugin_bus::PluginBus::global(cx).unwrap().toasts.last().unwrap();
        assert_eq!(toast.origin, Some(window.window_handle().window_id()));
        assert_eq!(toast.message, i18n::t(cx).undo_changed);
    }));
}

#[gpui::test]
fn rollover_strip_moves_past_month_and_overdue_tasks_and_undoes(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let cur_month = Horizon::current_month(today);
    let prev_month = cur_month.shift(-1);

    let past_month_task = store
        .create_task(
            TaskDraft {
                title: "Carryover goal".into(),
                horizon: Some(prev_month),
                ..Default::default()
            },
            false,
        )
        .expect("past month task");
    let overdue_task = store
        .create_task(
            TaskDraft {
                title: "Overdue invoice".into(),
                due_date: Some(today - Duration::days(2)),
                ..Default::default()
            },
            false,
        )
        .expect("overdue task");

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1000.), px(720.)));
    cx.run_until_parked();

    let month_btn_id = format!("rollover-move-all-horizon-{}", cur_month.as_code());
    let today_btn_id = format!("rollover-move-all-day-{}", today.format("%Y-%m-%d"));
    let month_btn = bounds_of(cx, month_btn_id.clone()).expect("month rollover move-all button");
    assert!(bounds_of(cx, today_btn_id.clone()).is_some());

    cx.simulate_click(month_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        store.task(past_month_task.id).unwrap().unwrap().horizon,
        Some(cur_month)
    );
    assert!(bounds_of(cx, month_btn_id).is_none());

    cx.update(|window, cx| view.update(cx, |v, cx| { v.perform_undo(window, cx); }));
    cx.run_until_parked();
    assert_eq!(
        store.task(past_month_task.id).unwrap().unwrap().horizon,
        Some(prev_month)
    );
    cx.update(|_, cx| view.update(cx, |v, cx| { v.perform_redo(cx); }));
    cx.run_until_parked();
    assert_eq!(
        store.task(past_month_task.id).unwrap().unwrap().horizon,
        Some(cur_month)
    );

    let today_btn = bounds_of(cx, today_btn_id).expect("today move-all button");
    cx.simulate_click(today_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        store.task(overdue_task.id).unwrap().unwrap().due_date,
        Some(today)
    );
}

#[gpui::test]
fn top_strip_scale_tabs_pagers_and_header_zoom(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let inbox_item = store.add_task("Triage me").expect("inbox task");

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(760.)));
    cx.run_until_parked();

    // Click Week header in panoramic view -> zooms into Weeks scale.
    let week_title = bounds_of(
        cx,
        format!("horizons-col-title-horizon-{}", Horizon::current_week(today).as_code()),
    )
    .expect("week title");
    cx.simulate_click(week_title.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.mode), HorizonsMode::Weeks);

    // Switch through all 6 scale tabs via top strip bar and verify period stepper.
    let scale_checks = [
        ("horizons-tab-days", HorizonsMode::Days, format!("horizons-col-day-{}", (today + Duration::days(1)).format("%Y-%m-%d"))),
        ("horizons-tab-weeks", HorizonsMode::Weeks, format!("horizons-col-horizon-{}", Horizon::current_week(today).shift(1).as_code())),
        ("horizons-tab-months", HorizonsMode::Months, format!("horizons-col-horizon-{}", Horizon::current_month(today).shift(1).as_code())),
        ("horizons-tab-quarters", HorizonsMode::Quarters, format!("horizons-col-horizon-{}", Horizon::current_quarter(today).shift(1).as_code())),
        ("horizons-tab-years", HorizonsMode::Years, format!("horizons-col-horizon-{}", Horizon::current_year(today).shift(1).as_code())),
        ("horizons-tab-decades", HorizonsMode::Decades, format!("horizons-col-horizon-{}", Horizon::current_decade(today).shift(1).as_code())),
    ];
    for (tab_id, expected_mode, next_col_id) in scale_checks {
        let tab = cx.debug_bounds(tab_id).unwrap_or_else(|| panic!("missing {tab_id}"));
        cx.simulate_click(tab.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.mode), expected_mode);
        assert!(bounds_of(cx, next_col_id.clone()).is_some(), "missing {next_col_id}");

        let next_btn = cx.debug_bounds("horizons-pager-next").expect("next pager");
        cx.simulate_click(next_btn.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.period_offset), 1);

        let cur_btn = cx.debug_bounds("horizons-pager-today").expect("current pager");
        cx.simulate_click(cur_btn.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.period_offset), 0);
    }

    // Return to Horizons tab, click Inbox column header -> Inbox triage mode.
    let h_tab = cx.debug_bounds("horizons-tab-horizons").expect("horizons tab");
    cx.simulate_click(h_tab.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.mode), HorizonsMode::Horizons);

    let inbox_title = cx.debug_bounds("horizons-col-title-inbox").expect("inbox title");
    cx.simulate_click(inbox_title.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.mode), HorizonsMode::Inbox);

    let triage_week = bounds_of(cx, format!("triage-{}-week", inbox_item.id))
        .expect("triage week chip");
    cx.simulate_click(triage_week.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        store.task(inbox_item.id).unwrap().unwrap().horizon,
        Some(Horizon::current_week(today))
    );
}

#[gpui::test]
fn drawer_quick_horizon_reassign_escape_cascade_and_filters(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let week = Horizon::current_week(today);

    let work_list = store
        .add_list(&ListDraft {
            name: "Work".into(),
            ..Default::default()
        })
        .expect("work list");
    let task = store
        .create_task(
            TaskDraft {
                title: "Plan architecture".into(),
                list_id: Some(work_list.id),
                horizon: Some(week),
                tags: vec!["urgent".into()],
                priority: Priority::High,
                ..Default::default()
            },
            false,
        )
        .expect("task");
    let other = store
        .create_task(
            TaskDraft {
                title: "Water plants".into(),
                horizon: Some(week),
                tags: vec!["home".into()],
                ..Default::default()
            },
            false,
        )
        .expect("other task");
    let done_task = store
        .create_task(
            TaskDraft {
                title: "Done goal".into(),
                horizon: Some(week),
                ..Default::default()
            },
            false,
        )
        .expect("done task");
    store.set_completed(done_task.id, true).expect("complete");

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    // Filter popover opens from top strip bar and filters by tag & show-completed.
    let filter_btn = cx.debug_bounds("horizons-btn-filter").expect("filter btn");
    cx.simulate_click(filter_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-filter-popover").is_some());

    let tag_chip = cx.debug_bounds("horizons-filter-tag-urgent").expect("urgent chip");
    cx.simulate_click(tag_chip.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(bounds_of(cx, format!("horizons-task-{}", task.id)).is_some());
    assert!(bounds_of(cx, format!("horizons-task-{}", other.id)).is_none());

    let reset = cx.debug_bounds("horizons-filter-reset").expect("reset");
    cx.simulate_click(reset.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(bounds_of(cx, format!("horizons-task-{}", other.id)).is_some());

    let toggle_done = cx.debug_bounds("horizons-toggle-completed").expect("completed toggle");
    cx.simulate_click(toggle_done.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(bounds_of(cx, format!("horizons-task-{}", done_task.id)).is_some());

    // Dismiss popover first.
    assert!(cx.update(|window, cx| view.update(cx, |v, cx| v.dismiss_transient(window, cx))));
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-filter-popover").is_none());

    // Click task -> opens TaskDetail drawer, quick chips reassign cleanly.
    let task_row = bounds_of(cx, format!("horizons-task-{}", task.id)).expect("task row");
    cx.simulate_click(task_row.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-drawer").is_some());

    let chip_year = cx.debug_bounds("horizons-chip-year").expect("year chip");
    cx.simulate_click(chip_year.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(task.id).unwrap().unwrap().horizon, Some(Horizon::current_year(today)));

    let chip_today = cx.debug_bounds("horizons-chip-today").expect("today chip");
    cx.simulate_click(chip_today.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(task.id).unwrap().unwrap().due_date, Some(today));
    assert_eq!(store.task(task.id).unwrap().unwrap().horizon, None);

    // Dismiss drawer.
    assert!(cx.update(|window, cx| view.update(cx, |v, cx| v.dismiss_transient(window, cx))));
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-drawer").is_none());
    assert!(!cx.update(|window, cx| view.update(cx, |v, cx| v.dismiss_transient(window, cx))));

    // Options popover hides reflection prompt and persists.
    let opt_btn = cx.debug_bounds("horizons-btn-options").expect("options btn");
    cx.simulate_click(opt_btn.center(), Modifiers::default());
    cx.run_until_parked();
    let prompt_toggle = cx.debug_bounds("horizons-opt-prompt").expect("prompt toggle");
    cx.simulate_click(prompt_toggle.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-prompt").is_none());
    assert_eq!(store.setting(SETTING_SHOW_PROMPT).unwrap().as_deref(), Some("0"));
}

#[gpui::test]
fn typing_in_detail_drawer_updates_card_title_via_task_text_edited(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let task = store
        .create_task(
            TaskDraft {
                title: "Initial horizon".into(),
                due_date: Some(today),
                ..Default::default()
            },
            false,
        )
        .expect("task");

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    let task_row = bounds_of(cx, format!("horizons-task-{}", task.id)).expect("task row");
    cx.simulate_click(task_row.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-drawer").is_some());

    let title_bounds = cx.debug_bounds("task-detail-title").expect("detail title visible");
    cx.simulate_click(title_bounds.center(), Modifiers::default());
    cx.simulate_keystrokes("end");
    cx.simulate_input("!");
    cx.run_until_parked();

    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.tasks[0].title, "Initial horizon!");
        assert_eq!(v.detail.read(cx).task_title(), Some("Initial horizon!"));
        assert!(cx.try_global::<DataVersion>().is_none());
    });
    cx.executor().advance_clock(std::time::Duration::from_millis(260));
    cx.run_until_parked();
    assert_eq!(store.task(task.id).unwrap().unwrap().title, "Initial horizon!");

    let observer = cx.update(|_, cx| cx.new(|_| ()));
    let close_btn = cx.debug_bounds("horizons-drawer-close").expect("drawer close button");
    cx.simulate_click(close_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-drawer").is_none());
    cx.update(|_, cx| assert!(changed_elsewhere(observer.entity_id(), cx)));
}

#[gpui::test]
fn inline_add_open_task_escape_and_undo_focus_guards(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let week = Horizon::current_week(today);
    let prev_week = week.shift(-1);
    let rolled = store
        .create_task(
            TaskDraft {
                title: "Past week item".into(),
                horizon: Some(prev_week),
                ..Default::default()
            },
            false,
        )
        .expect("past week task");
    let today_task = store
        .create_task(
            TaskDraft {
                title: "Open me".into(),
                due_date: Some(today),
                ..Default::default()
            },
            false,
        )
        .expect("today task");

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    // Perform a rollover so the undo stack is non-empty, then open inline add and press Ctrl+Z:
    // empty TextInput undo must not silently revert the background rollover.
    let move_btn = bounds_of(cx, format!("rollover-move-all-horizon-{}", week.as_code()))
        .expect("week rollover button");
    cx.simulate_click(move_btn.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(store.task(rolled.id).unwrap().unwrap().horizon, Some(week));

    let add_btn = bounds_of(cx, "inline-add-inbox").expect("inbox inline add");
    cx.simulate_click(add_btn.center(), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-z");
    cx.run_until_parked();
    assert_eq!(
        store.task(rolled.id).unwrap().unwrap().horizon,
        Some(week),
        "Ctrl+Z inside focused inline_add must not undo background Horizons entries"
    );

    // Clicking a task while inline_add is open closes inline_add, restores focus, and lets Escape dismiss the drawer.
    let row = bounds_of(cx, format!("horizons-task-{}", today_task.id)).expect("today task row");
    cx.simulate_click(row.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| v.inline_add.is_none() && v.detail_task == Some(today_task.id)));
    assert!(cx.update(|window, cx| view.read(cx).focus_handle.is_focused(window)));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("horizons-drawer").is_none());
    assert!(cx.update(|window, cx| view.read(cx).focus_handle.is_focused(window)));
}

#[gpui::test]
fn before_task_complete_hook_blocks_horizons_completion_and_toasts(cx: &mut TestAppContext) {
    use desktop_common::plugin_bus::{PluginBus, PluginHookDecision, PluginHooksGlobal};
    use std::sync::Arc;

    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    let task = store
        .create_task(
            fern_core::TaskDraft {
                title: "Blocked horizon task".into(),
                due_date: Some(today),
                ..Default::default()
            },
            false,
        )
        .expect("task");

    cx.update(|cx| {
        PluginHooksGlobal::set_global(
            PluginHooksGlobal::new(
                Arc::new(|_| Ok(PluginHookDecision::Allow)),
                Arc::new(|_| Ok(PluginHookDecision::Cancel("blocked by rule".into()))),
                Arc::new(|_| Ok(PluginHookDecision::Allow)),
            ),
            cx,
        );
    });

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.run_until_parked();

    view.update(cx, |this, cx| this.toggle_task_done(task.id, cx));
    cx.run_until_parked();

    assert!(
        !store.task(task.id).unwrap().unwrap().is_completed(),
        "beforeTaskComplete Cancel hook must block Horizons completion"
    );
    let has_toast = cx.update(|_window, cx| {
        PluginBus::global(cx)
            .is_some_and(|bus| bus.toasts.iter().any(|t| t.message == "blocked by rule"))
    });
    assert!(has_toast, "cancelled Horizons completion must push warning toast");
}

#[gpui::test]
fn horizons_drag_preserves_deadline_across_buckets(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().expect("in-memory store"));
    let today = HorizonsView::today();
    // Keep the deadline distinct from the drop date and before next year even on December 31.
    let dl = today - Duration::days(1);
    let week = Horizon::current_week(today);
    let next_year = Horizon::current_year(today).shift(1);

    let task = store
        .create_task(
            TaskDraft {
                title: "Deadline in horizon".into(),
                horizon: Some(week),
                deadline: Some(dl),
                ..Default::default()
            },
            false,
        )
        .expect("task");

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    // Dragging to Today sets due_date, clears horizon, and keeps deadline intact.
    view.update(cx, |this, cx| this.handle_drop_on_column(task.id, ColumnTarget::Day(today), cx));
    let on_today = store.task(task.id).unwrap().unwrap();
    assert_eq!(on_today.due_date, Some(today));
    assert_eq!(on_today.horizon, None);
    assert_eq!(on_today.deadline, Some(dl));

    // Dragging to Next Year sets horizon (conflicting with deadline) and still preserves deadline.
    view.update(cx, |this, cx| {
        this.handle_drop_on_column(task.id, ColumnTarget::Horizon(next_year), cx)
    });
    let on_year = store.task(task.id).unwrap().unwrap();
    assert_eq!(on_year.due_date, None);
    assert_eq!(on_year.horizon, Some(next_year));
    assert_eq!(on_year.deadline, Some(dl));
    assert!(next_year.conflicts_with_deadline(dl));

    // Dropping a multi-day task onto a Day column in Horizons preserves its span duration.
    let span = store
        .create_task(
            TaskDraft {
                title: "Multi-day horizon drop".into(),
                due_date: Some(today - Duration::days(3)),
                end_date: Some(today - Duration::days(1)),
                ..Default::default()
            },
            false,
        )
        .expect("span task");
    view.update(cx, |this, cx| {
        this.reload(cx);
        this.handle_drop_on_column(span.id, ColumnTarget::Day(today), cx);
    });
    let moved_span = store.task(span.id).unwrap().unwrap();
    assert_eq!(moved_span.due_date, Some(today));
    assert_eq!(moved_span.end_date, Some(today + Duration::days(2)));
}

fn drag_to(
    cx: &mut gpui::VisualTestContext,
    task: Id,
    destination: impl Into<String>,
) {
    let start = bounds_of(cx, format!("horizons-task-{task}")).unwrap().center();
    let end = bounds_of(cx, destination).unwrap().center();
    let mods = Modifiers::default();
    cx.simulate_mouse_move(start, None, mods);
    cx.simulate_mouse_down(start, MouseButton::Left, mods);
    cx.simulate_mouse_move(gpui::point(start.x + px(9.), start.y), Some(MouseButton::Left), mods);
    cx.simulate_mouse_move(end, Some(MouseButton::Left), mods);
    cx.simulate_mouse_up(end, MouseButton::Left, mods);
    cx.run_until_parked();
}

fn select_project(cx: &mut gpui::VisualTestContext, project: Id) {
    click(cx, "horizons-btn-filter");
    click(cx, format!("horizons-filter-board-{project}"));
    click(cx, "horizons-btn-filter");
}

#[gpui::test]
fn project_filter_scopes_unscheduled_tasks_creation_and_collapsed_count(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let project = store.create_list("Trip").unwrap().id;
    let nested = store.add_list(&ListDraft {
        name: "Travel".into(),
        parent_id: Some(project),
        ..Default::default()
    }).unwrap().id;
    let other = store.create_list("Home").unwrap().id;
    let add = |title: &str, list_id| store.create_task(TaskDraft {
        title: title.into(), list_id, ..Default::default()
    }, false).unwrap().id;
    let global = add("Inbox", None);
    let work = add("Trip task", Some(project));
    let child = add("Travel task", Some(nested));
    let unrelated = add("Unrelated", Some(other));
    let done = add("Done", Some(project));
    store.set_completed(done, true).unwrap();

    let (view, cx) = cx.add_window_view(|window, cx| HorizonsView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let ids = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| {
        v.inbox_tasks().iter().map(|task| task.id).collect::<Vec<_>>()
    });
    assert_eq!(ids(cx), [global]);
    click(cx, "horizons-collapse-inbox");
    select_project(cx, project);
    assert_eq!(view.read_with(cx, |v, _| v.open_inbox_count()), 2);
    click(cx, "horizons-strip-inbox");
    assert_eq!(ids(cx), [work, child]);
    for id in [global, unrelated, done] {
        assert!(bounds_of(cx, format!("horizons-task-{id}")).is_none());
    }
    click(cx, "inline-add-inbox");
    cx.simulate_input("Pack");
    cx.simulate_keystrokes("enter escape");
    cx.run_until_parked();
    let added = store.tasks().unwrap().into_iter().find(|t| t.title == "Pack").unwrap();
    assert_eq!(added.list_id, Some(project));
    assert!(bounds_of(cx, format!("horizons-task-{}", added.id)).is_some());
    click(cx, "horizons-btn-filter");
    click(cx, "horizons-filter-reset");
    assert_eq!(ids(cx), [global]);
}

#[gpui::test]
fn filtered_drops_and_undo_preserve_tree_on_both_replicas(cx: &mut TestAppContext) {
    setup_app(cx);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let peer = Store::open_in_memory().unwrap();
    let project = store.create_list("Trip").unwrap().id;
    let nested = store.add_list(&ListDraft {
        name: "Travel".into(), parent_id: Some(project), ..Default::default()
    }).unwrap().id;
    let section = store.add_list_section(Some(nested), "Next").unwrap().id;
    let today = HorizonsView::today();
    let tomorrow = today.succ_opt().unwrap();
    let start = chrono::NaiveTime::from_hms_opt(9, 15, 0).unwrap();
    let end = chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap();
    let parent = store.create_task(TaskDraft {
        title: "Tickets".into(), list_id: Some(nested), section_id: Some(section),
        due_date: Some(today), due_time: Some(start), end_date: Some(tomorrow),
        end_time: Some(end), deadline: Some(tomorrow), ..Default::default()
    }, false).unwrap().id;
    let child = store.add_subtask(parent, "Compare fares").unwrap().id;
    let week = Horizon::current_week(today);
    let month = Horizon::current_month(today);
    store.set_horizon(child, Some(week)).unwrap();
    let mut cursor = 0;
    let mut verify = |planned: bool, child_horizon| {
        let (changes, next) = store.changes_since(cursor).unwrap();
        peer.apply_changes(&changes).unwrap();
        cursor = next;
        for db in [store.as_ref(), &peer] {
            let p = db.task(parent).unwrap().unwrap();
            let c = db.task(child).unwrap().unwrap();
            for t in [&p, &c] {
                assert_eq!((t.list_id, t.section_id), (Some(nested), Some(section)));
            }
            assert_eq!(c.parent_id, Some(parent));
            assert_eq!(c.horizon, child_horizon);
            assert_eq!(p.deadline, Some(tomorrow));
            assert_eq!((p.due_date, p.due_time), (planned.then_some(today), planned.then_some(start)));
            assert_eq!((p.end_date, p.end_time), (planned.then_some(tomorrow), planned.then_some(end)));
        }
    };
    verify(true, Some(week));

    let (_, cx) = cx.add_window_view(|window, cx| {
        let v = HorizonsView::new(store.clone(), window, cx);
        window.focus(&v.focus_handle(cx), cx);
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    select_project(cx, project);
    drag_to(cx, child, format!("horizons-col-horizon-{}", month.as_code()));
    verify(true, Some(month));
    click(cx, "horizons-collapse-inbox");
    drag_to(cx, parent, "horizons-strip-inbox");
    verify(false, Some(month));
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    verify(true, Some(month));
    cx.simulate_keystrokes("secondary-shift-z");
    cx.run_until_parked();
    verify(false, Some(month));

    click(cx, "horizons-strip-inbox");
    assert!(bounds_of(cx, format!("horizons-task-{parent}")).is_some());
    drag_to(cx, child, "horizons-col-inbox");
    verify(false, None);
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    verify(false, Some(month));
}
