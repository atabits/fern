use super::*;
use super::week_grid::{LanePlacement, TimedInterval, assign_timed_lanes, dual_tz_reference_day};
use crate::drag::DraggedEvent;
use chrono::TimeZone as _;
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, point, size};

#[gpui::test]
fn subscribed_event_bars_use_each_occurrences_local_time(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    store.add_subscription_with_feed("Synthetic meetings", "https://example.com/test.ics", None, concat!(
        "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:weekly-ny\nSUMMARY:Weekly meeting\n",
        "DTSTART;TZID=America/New_York:20261025T090000\n",
        "DTEND;TZID=America/New_York:20261025T100000\n",
        "RRULE:FREQ=WEEKLY;BYDAY=SU;COUNT=3\nEND:VEVENT\nEND:VCALENDAR",
    )).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store, window, cx));
    let expected = [(10, 25, 13), (11, 1, 14), (11, 8, 14)].map(|(month, day, hour)| {
        chrono::Utc.with_ymd_and_hms(2026, month, day, hour, 0, 0).unwrap().with_timezone(&Local)
    });
    cx.update(|_, cx| {
        let mut events = view.read(cx).events_between(expected[0].date_naive(), expected[2].date_naive(), cx);
        events.sort_by_key(|event| (event.start, event.start_time));
        assert_eq!(events.len(), expected.len());
        for (event, start) in events.iter().zip(expected) {
            let end = start + chrono::Duration::hours(1);
            assert_eq!((event.start, event.start_time), (start.date_naive(), Some(start.time())));
            assert_eq!((event.end, event.end_time), (end.date_naive(), Some(end.time())));
        }
    });
}

#[gpui::test]
fn the_whole_calendar_year_fits_and_scrolls_by_month_rows(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store, window, cx);
        view.sidebar_open = true;
        view.arrange = Some(0);
        view.set_mode(CalendarMode::Year, cx);
        window.focus(&view.focus_handle, cx);
        view
    });
    cx.simulate_resize(size(px(850.), px(368.)));
    cx.run_until_parked();
    let grid = cx.debug_bounds("calendar-year").unwrap();
    let year = cx.update(|_, cx| view.read(cx).month.year());
    let months: Vec<_> = (1..=12).map(|month| {
        let selector = format!("year-month-{year}-{month}").leak();
        let bounds = cx.debug_bounds(selector).unwrap();
        assert!(bounds.left() >= grid.left() && bounds.right() <= grid.right());
        assert!(bounds.top() >= grid.top() && bounds.bottom() <= grid.bottom());
        bounds
    }).collect();
    assert_eq!(months[0].top(), months[3].top());
    assert!(months[4].top() > months[0].top());
    let position = grid.center();
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Lines(point(0., -1.)),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
    });
    cx.update(|_, cx| assert_eq!(view.read(cx).month, NaiveDate::from_ymd_opt(year, 5, 1).unwrap()));
    assert_eq!(cx.debug_bounds("calendar-year"), Some(grid));
    cx.simulate_keystrokes("right");
    cx.update(|_, cx| assert_eq!(view.read(cx).month, NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()));
    cx.simulate_keystrokes("left");
    cx.update(|_, cx| assert_eq!(view.read(cx).month.year(), year));

    cx.simulate_resize(size(px(850.), px(900.)));
    cx.run_until_parked();
    let grid = cx.debug_bounds("calendar-year").unwrap();
    let january = cx.debug_bounds(format!("year-month-{year}-1").leak()).unwrap();
    let april = cx.debug_bounds(format!("year-month-{year}-4").leak()).unwrap();
    let december = cx.debug_bounds(format!("year-month-{year}-12").leak()).unwrap();
    assert_eq!(january.left(), april.left());
    assert!(april.top() > january.top());
    assert!(december.bottom() <= grid.bottom());
}

#[gpui::test]
fn a_task_dropped_on_the_year_grid_keeps_its_duration(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let start = NaiveDate::from_ymd_opt(2032, 1, 12).unwrap();
    let target = NaiveDate::from_ymd_opt(2032, 12, 10).unwrap();
    let time = chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap();
    let task = store.add_task("A two-day trip").unwrap();
    store.set_due(task.id, Some(start), Some(time)).unwrap();
    store.set_due_end(task.id, Some((start.succ_opt().unwrap(), Some(time)))).unwrap();
    cx.update(theme::init);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.month = calendar::month_start(start);
        view.set_mode(CalendarMode::Year, cx);
        view
    });
    let start = format!("year-date-{}-{start}", calendar::month_start(start)).leak();
    let end = format!("year-date-{}-{target}", calendar::month_start(target)).leak();
    let date = cx.debug_bounds(start).unwrap().center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(date, None, modifiers);
    cx.simulate_click(date, modifiers);
    let selector = format!("calendar-task-{}", task.id).leak();
    let bar = cx.debug_bounds(selector).unwrap().center();
    let end = cx.debug_bounds(end).unwrap().center();
    cx.simulate_mouse_move(bar, None, modifiers);
    cx.simulate_mouse_down(bar, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(bar.x + px(5.), bar.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(end, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(end, MouseButton::Left, modifiers);
    let task = store.task(task.id).unwrap().unwrap();
    assert_eq!((task.due_date, task.due_time), (Some(target), Some(time)));
    assert_eq!((task.end_date, task.end_time), (target.succ_opt(), Some(time)));
}

#[gpui::test]
fn calendar_year_day_card_and_jumps_use_the_clicked_date(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2032, 4, 13).unwrap();
    let month = calendar::month_start(day);
    let task = store.add_task("Prepare the report").unwrap();
    store.set_due(task.id, Some(day), None).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store, window, cx);
        window.focus(&view.focus_handle, cx);
        view.set_mode(CalendarMode::Year, cx);
        view.open_year_jump(window, cx);
        view
    });
    cx.simulate_input("2032-04-13");
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("calendar-year-jump").is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).new_task_day(Local::now().date_naive(), cx), day));

    let selector = format!("year-date-{month}-{day}").leak();
    let modifiers = Modifiers::default();
    let date = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_mouse_move(date, None, modifiers);
    cx.simulate_click(date, modifiers);
    assert!(cx.debug_bounds("year-day-card").is_some());
    let task_selector = format!("calendar-task-{}", task.id).leak();
    assert!(cx.debug_bounds(task_selector).is_some());
    let task_position = cx.debug_bounds(task_selector).unwrap().center();
    cx.simulate_mouse_move(task_position, None, modifiers);
    cx.simulate_click(task_position, modifiers);
    cx.update(|_, cx| assert_eq!(view.read(cx).card, Some(OpenCard { anchor: task.id, task: task.id, day })));
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("year-day-card").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("year-day-card").is_none());

    cx.simulate_mouse_move(date, None, modifiers);
    cx.simulate_event(MouseDownEvent { position: date, button: MouseButton::Left, modifiers, click_count: 2, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: date, button: MouseButton::Left, modifiers, click_count: 2 });
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.mode, CalendarMode::Week);
        assert!(view.shown_days(cx).contains(&day));
    });
    cx.simulate_keystrokes("y");
    let october = cx.debug_bounds("year-heading-2032-10").unwrap().center();
    cx.simulate_mouse_move(october, None, modifiers);
    cx.simulate_click(october, modifiers);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.mode, CalendarMode::Month);
        assert_eq!(view.month, NaiveDate::from_ymd_opt(2032, 10, 1).unwrap());
    });
}

#[gpui::test]
fn tag_submenu_edits_calendar_task_without_opening_a_card(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Plan meeting").unwrap();
    store.set_due(task.id, Some(Local::now().date_naive()), None).unwrap();
    let (calendar, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.open_context(task.id, point(px(580.), px(50.)), cx);
        view
    });
    cx.simulate_resize(size(px(960.), px(800.)));
    let trigger = cx.debug_bounds("submenu-task-menu-tags").unwrap().center();
    cx.simulate_click(trigger, Modifiers::default());
    cx.simulate_input("Review");
    cx.simulate_keystrokes("enter");
    assert_eq!(store.task(task.id).unwrap().unwrap().tags, ["Review"]);
    let option = cx.debug_bounds("tag-menu-option-Review").unwrap().center();
    cx.simulate_click(option, Modifiers::default());
    assert!(store.task(task.id).unwrap().unwrap().tags.is_empty());
    cx.update(|_, cx| {
        assert!(calendar.read(cx).context_menu.is_some());
        assert!(calendar.read(cx).card.is_none());
    });
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        assert!(calendar.read(cx).context_menu.is_none());
        assert!(calendar.read(cx).focus_handle.is_focused(window));
    });
}

#[gpui::test]
fn escape_dismisses_calendar_overlays_in_order(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        let errors = crate::keymap::load_default(&assets::Assets, cx).unwrap();
        assert!(errors.is_empty(), "keymap errors: {errors:?}");
    });

    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Calendar task").unwrap();
    let today = Local::now().date_naive();
    store.set_due(task.id, Some(today), None).unwrap();
    let (calendar, cx) = cx.add_window_view(|window, cx| {
        let mut calendar = CalendarView::new(store, window, cx);
        window.focus(&calendar.focus_handle, cx);
        calendar.open_card(task.id, today, cx);
        calendar.detail.update(cx, |detail, cx| detail.open_due(cx));
        calendar.open_options(Page::Main, cx);
        calendar
    });

    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        let calendar = calendar.read(cx);
        assert!(calendar.options_dialog.is_none());
        assert!(calendar.detail.read(cx).has_popup());
        assert!(calendar.card.is_some());
    });

    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        let calendar = calendar.read(cx);
        assert!(!calendar.detail.read(cx).has_popup());
        assert!(calendar.card.is_some());
    });

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        let calendar = calendar.read(cx);
        assert!(calendar.card.is_none());
        assert!(calendar.focus_handle.is_focused(window));
    });

    let modifiers = Modifiers::default();
    let more = cx.debug_bounds("calendar-more-button").unwrap().center();
    cx.simulate_click(more, modifiers);
    cx.update(|_, cx| assert!(calendar.read(cx).more_menu));
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert!(!calendar.read(cx).more_menu));

    let task_bar = cx.debug_bounds(format!("calendar-task-{}", task.id).leak()).unwrap().center();
    cx.simulate_mouse_move(task_bar, None, modifiers);
    cx.simulate_mouse_down(task_bar, MouseButton::Right, modifiers);
    cx.simulate_mouse_up(task_bar, MouseButton::Right, modifiers);
    cx.update(|_, cx| assert!(calendar.read(cx).context_menu.is_some()));
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert!(calendar.read(cx).context_menu.is_none()));
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(calendar.read(cx).focus_handle.is_focused(window)));
}

#[gpui::test]
fn calendar_mode_menu_keeps_its_bounds_while_adjusting_days_and_weeks(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store, window, cx);
        view.multi_days = 9;
        view
    });
    let modifiers = Modifiers::default();
    let button = cx.debug_bounds("calendar-mode-button").unwrap().center();
    cx.simulate_mouse_move(button, None, modifiers);
    cx.simulate_click(button, modifiers);
    let menu = cx.debug_bounds("calendar-mode-menu").unwrap();

    for (row, more, mode) in [
        ("calendar-multi-day", "calendar-multi-day-more", CalendarMode::MultiDay(10)),
        ("calendar-multi-week", "calendar-multi-week-more", CalendarMode::MultiWeek(6)),
    ] {
        let row = cx.debug_bounds(row).unwrap().center();
        cx.simulate_mouse_move(row, None, modifiers);
        assert_eq!(cx.debug_bounds("calendar-mode-menu"), Some(menu));

        let more = cx.debug_bounds(more).expect("stepper button appears on hover").center();
        cx.simulate_mouse_move(more, None, modifiers);
        cx.simulate_click(more, modifiers);
        cx.update(|_, cx| assert_eq!(view.read(cx).mode, mode));
        assert_eq!(cx.debug_bounds("calendar-mode-menu"), Some(menu));
    }

    let more = cx.debug_bounds("calendar-multi-week-more").unwrap().center();
    cx.simulate_click(more, modifiers);
    cx.update(|_, cx| assert_eq!(view.read(cx).mode, CalendarMode::MultiWeek(6)));
    assert_eq!(cx.debug_bounds("calendar-mode-menu"), Some(menu));

    cx.simulate_mouse_move(button, None, modifiers);
    assert_eq!(cx.debug_bounds("calendar-mode-menu"), Some(menu));
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("calendar-mode-menu").is_none());
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.multi_days, 10);
        assert_eq!(view.multi_weeks, 6);
        assert!(view.focus_handle.is_focused(window));
    });
}

#[gpui::test]
fn month_cell_creates_a_task_for_its_date_and_list_without_intercepting_task_clicks(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Work").unwrap();
    let day = NaiveDate::from_ymd_opt(2028, 7, 6).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.month = calendar::month_start(day);
        view.set_list_filter(Some(Some(list.id)), cx);
        view
    });
    cx.simulate_resize(size(px(1200.), px(600.)));
    let cell = cx.debug_bounds("calendar-day-2028-07-06").unwrap();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(cell.center(), None, modifiers);
    cx.simulate_click(cell.center(), modifiers);
    assert!(store.tasks().unwrap().is_empty());
    let editor = cx.debug_bounds("calendar-task-editor").unwrap();
    assert!(editor.right() < cell.left() || editor.left() > cell.right());
    assert!(editor.top() >= px(8.) && editor.bottom() <= px(592.));
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.mode, CalendarMode::Month);
        assert_eq!(view.task_editor.as_ref().unwrap().day, Some(day));
        assert!(view.focus_handle(cx).is_focused(window));
    });
    cx.simulate_input("Plan 9am #work");
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    let task = &tasks[0];
    assert_eq!(task.title, "Plan");
    assert_eq!(task.due_date, Some(day));
    assert_eq!(task.list_id, Some(list.id));
    assert_eq!(task.due_time, chrono::NaiveTime::from_hms_opt(9, 0, 0));
    let bar = cx.debug_bounds(format!("calendar-task-{}", task.id).leak()).unwrap().center();
    cx.simulate_mouse_move(bar, None, modifiers);
    cx.simulate_click(bar, modifiers);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.card, Some(OpenCard { anchor: task.id, task: task.id, day }));
        assert!(view.task_editor.is_none());
    });
    cx.simulate_keystrokes("escape");
    store.set_due_end(task.id, Some((day.succ_opt().unwrap(), None))).unwrap();
    cx.update(|_, cx| view.update(cx, |view, cx| view.reload(cx)));
    let target = cx.debug_bounds("calendar-day-2028-07-13").unwrap().center();
    cx.simulate_mouse_move(bar, None, modifiers);
    cx.simulate_mouse_down(bar, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(bar.x + px(5.), bar.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(target, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(target, MouseButton::Left, modifiers);
    assert_eq!(store.tasks().unwrap().len(), 1);
    let moved = store.task(task.id).unwrap().unwrap();
    assert_eq!(moved.due_date, NaiveDate::from_ymd_opt(2028, 7, 13));
    assert_eq!(moved.end_date, NaiveDate::from_ymd_opt(2028, 7, 14));
    assert_eq!(moved.due_time, task.due_time);
    cx.update(|_, cx| assert!(view.read(cx).task_editor.is_none()));
}

#[gpui::test]
fn calendar_navigation_saves_cell_draft_with_a_date_picker_open(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2028, 7, 6).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.month = calendar::month_start(day);
        view.reload(cx);
        view
    });
    cx.simulate_resize(size(px(1200.), px(650.)));
    let modifiers = Modifiers::default();
    let cell = cx.debug_bounds("calendar-day-2028-07-06").unwrap().center();
    cx.simulate_click(cell, modifiers);
    cx.simulate_input("Save before navigating");
    let due = cx.debug_bounds("task-detail-due-date").unwrap().center();
    cx.simulate_click(due, modifiers);
    assert!(cx.debug_bounds("due-popup-ok").is_some());
    let next = cx.debug_bounds("calendar-next").unwrap().center();
    cx.simulate_click(next, modifiers);
    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.month, NaiveDate::from_ymd_opt(2028, 8, 1).unwrap());
        assert!(view.task_editor.is_none());
        assert!(view.focus_handle.is_focused(window));
    });
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].due_date, Some(day));
    let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
    cx.simulate_click(add, modifiers);
    assert!(cx.debug_bounds("calendar-task-editor").is_some());
}

#[gpui::test]
fn month_draft_keeps_adjacent_month_dates_and_saves_once_when_another_day_is_clicked(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let month = NaiveDate::from_ymd_opt(2028, 7, 1).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.month = month;
        view.reload(cx);
        view
    });
    let modifiers = Modifiers::default();
    let first = cx.debug_bounds("calendar-day-2028-06-26").unwrap().center();
    cx.simulate_mouse_move(first, None, modifiers);
    cx.simulate_click(first, modifiers);
    cx.simulate_input("June draft");
    let second = cx.debug_bounds("calendar-day-2028-07-17").unwrap().center();
    cx.simulate_mouse_move(second, None, modifiers);
    cx.simulate_click(second, modifiers);
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].due_date, Some(NaiveDate::from_ymd_opt(2028, 6, 26).unwrap()));
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.month, month);
        assert_eq!(view.task_editor.as_ref().unwrap().day, Some(NaiveDate::from_ymd_opt(2028, 7, 17).unwrap()));
        assert!(view.focus_handle(cx).is_focused(window));
    });
    cx.simulate_input("Save when closed");
    cx.simulate_keystrokes("escape");
    assert_eq!(store.tasks().unwrap().len(), 2);
    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    cx.update(|window, cx| assert!(view.read(cx).focus_handle.is_focused(window)));
}

#[gpui::test]
fn month_draft_uses_the_shared_card_and_keeps_notes_without_a_title(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.month = NaiveDate::from_ymd_opt(2028, 7, 1).unwrap();
        view.reload(cx);
        view
    });
    cx.simulate_resize(size(px(850.), px(368.)));
    let modifiers = Modifiers::default();
    let cell = cx.debug_bounds("calendar-day-2028-07-30").unwrap().center();
    cx.simulate_mouse_move(cell, None, modifiers);
    cx.simulate_click(cell, modifiers);
    let original = cx.update(|_, cx| view.read(cx).task_editor.as_ref().unwrap().view.clone());
    let editor = cx.debug_bounds("calendar-task-editor").unwrap();
    assert!(editor.left() >= px(8.) && editor.right() <= px(842.));
    assert!(editor.top() >= px(8.) && editor.bottom() <= px(360.));
    assert!(cx.debug_bounds("task-detail-header").is_some());
    assert!(cx.debug_bounds("task-detail-priority").is_some());
    assert!(cx.debug_bounds("task-detail-checklist-toggle").is_some());
    assert!(cx.debug_bounds("task-detail-list").is_some());
    let date = cx.debug_bounds("task-detail-due-date").unwrap().center();
    cx.simulate_mouse_move(date, None, modifiers);
    cx.simulate_click(date, modifiers);
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert_eq!(view.read(cx).task_editor.as_ref().unwrap().view, original));
    let notes = cx.debug_bounds("task-notes-editor").unwrap().center();
    cx.simulate_mouse_move(notes, None, modifiers);
    cx.simulate_click(notes, modifiers);
    cx.simulate_input("Keep these notes");
    let outside = cx.debug_bounds("calendar-day-2028-07-03").unwrap().center();
    cx.simulate_mouse_move(outside, None, modifiers);
    cx.simulate_click(outside, modifiers);
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert!(tasks[0].title.is_empty());
    assert_eq!(tasks[0].notes, "Keep these notes");
    assert_eq!(tasks[0].due_date, Some(NaiveDate::from_ymd_opt(2028, 7, 30).unwrap()));
    cx.update(|_, cx| assert_ne!(view.read(cx).task_editor.as_ref().unwrap().view, original));
    cx.simulate_keystrokes("escape");
    assert_eq!(store.tasks().unwrap().len(), 1, "closing an empty draft creates no task");
}

#[gpui::test]
fn calendar_plus_opens_an_editor_with_the_selected_day_and_list(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let list = store.create_list("Work").unwrap();
    let hidden_list = store.create_list("Personal").unwrap();
    let today = Local::now().date_naive();
    let day = today.succ_opt().unwrap();
    let inbox_task = store.add_task("Inbox").unwrap();
    store.set_due(inbox_task.id, Some(day), None).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut calendar = CalendarView::new(store.clone(), window, cx);
        calendar.set_list_filter(Some(Some(list.id)), cx);
        calendar.month = calendar::month_start(day);
        calendar.reload(cx);
        window.focus(&calendar.focus_handle, cx);
        calendar
    });
    let selector = format!("calendar-select-day-{day}").leak();
    let modifiers = Modifiers::default();
    let date = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_mouse_move(date, None, modifiers);
    cx.simulate_click(date, modifiers);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.selected_day, Some(day));
        assert!(view.tasks_on(day, cx).is_empty(), "Inbox is filtered out");
    });
    let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
    cx.simulate_mouse_move(add, None, modifiers);
    cx.simulate_click(add, modifiers);
    assert!(cx.debug_bounds("calendar-task-editor").is_some());
    cx.simulate_click(add, modifiers);
    assert!(cx.debug_bounds("calendar-task-editor").is_none(), "clicking the add button again closes the editor");
    cx.simulate_click(add, modifiers);
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    assert_eq!(store.tasks().unwrap().len(), 1);
    cx.update(|window, cx| assert!(view.read(cx).focus_handle.is_focused(window)));

    cx.simulate_mouse_move(add, None, modifiers);
    cx.simulate_click(add, modifiers);
    cx.simulate_input("Review 9am #work");
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2);
    let task = tasks.iter().find(|task| task.id != inbox_task.id).unwrap();
    assert_eq!(task.title, "Review");
    assert_eq!(task.list_id, Some(list.id));
    assert_eq!(task.due_date, Some(day));
    assert_eq!(task.due_time, chrono::NaiveTime::from_hms_opt(9, 0, 0));
    assert_eq!(task.tags, ["work"]);
    cx.update(|_, cx| assert_eq!(view.read(cx).tasks_on(day, cx)[0].id, task.id));
    cx.simulate_click(add, modifiers);
    cx.simulate_input("Save elsewhere ^Personal");
    cx.simulate_keystrokes("enter");
    let elsewhere = store.tasks().unwrap().into_iter().find(|task| task.title == "Save elsewhere").unwrap();
    assert_eq!(elsewhere.list_id, Some(hidden_list.id));
    assert!(cx.debug_bounds("calendar-saved-hint").is_some());
}

#[gpui::test]
fn unchecking_a_calendar_card_reopens_the_task(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Reopen in calendar").unwrap();
    let today = Local::now().date_naive();
    store.set_due(task.id, Some(today), None).unwrap();
    store.set_completed(task.id, true).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    let selector = format!("calendar-task-{}", task.id).leak();
    let position = cx.debug_bounds(selector).expect("completed task is rendered in the calendar").center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(position, None, modifiers);
    cx.simulate_click(position, modifiers);
    cx.update(|_, cx| assert_eq!(view.read(cx).card, Some(OpenCard { anchor: task.id, task: task.id, day: today })));
    let header = cx.debug_bounds("task-detail-header").expect("calendar task card is rendered");
    let position = point(header.left() + px(27.), header.center().y);
    cx.simulate_mouse_move(position, None, modifiers);
    cx.simulate_click(position, modifiers);
    let reopened = store.task(task.id).unwrap().unwrap();
    assert!(!reopened.is_closed());
    assert_eq!(reopened.due_date, Some(today));
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.card, Some(OpenCard { anchor: task.id, task: task.id, day: today }));
        assert!(view.tasks_on(today, cx).iter().any(|task| !task.is_closed()));
    });
}

#[gpui::test]
#[cfg(debug_assertions)]
fn calendar_row_checkbox_toggles_completion_without_opening_card_and_notes_skip_checkbox(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let task = store.add_task("Bar task").unwrap();
    store.set_due(task.id, Some(today), None).unwrap();
    store.add_checklist_item(task.id, "Step 1", None).unwrap();
    let note = store.add_task("Calendar note").unwrap();
    store.set_due(note.id, Some(today), None).unwrap();
    store.set_kind(note.id, fern_core::Kind::Note).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    let note_task: &'static str = format!("calendar-task-{}", note.id).leak();
    let note_checkbox: &'static str = format!("calendar-task-checkbox-{}", note.id).leak();
    assert!(cx.debug_bounds(note_task).is_some());
    assert!(cx.debug_bounds(note_checkbox).is_none(), "notes render a page icon rather than a checkbox");

    let box_selector: &'static str = format!("calendar-task-checkbox-{}", task.id).leak();
    let modifiers = Modifiers::default();
    let box_pos = cx.debug_bounds(box_selector).expect("task checkbox is rendered").center();
    cx.simulate_mouse_move(box_pos, None, modifiers);
    cx.simulate_click(box_pos, modifiers);
    assert!(store.task(task.id).unwrap().unwrap().is_completed());
    cx.update(|_, cx| assert_eq!(view.read(cx).card, None, "clicking the checkbox must not open the task card"));

    let box_pos = cx.debug_bounds(box_selector).expect("completed task checkbox remains rendered").center();
    cx.simulate_click(box_pos, modifiers);
    assert!(!store.task(task.id).unwrap().unwrap().is_closed());
}

#[gpui::test]
#[cfg(debug_assertions)]
fn calendar_sidebar_is_full_height_and_header_month_picker_navigates(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2026, 11, 19).unwrap();
    let work = store.create_list("Work").unwrap();
    let t1 = store.add_task("Tagged task").unwrap();
    store.set_due(t1.id, Some(day), None).unwrap();
    store.set_tags(t1.id, &["health".to_owned()]).unwrap();
    let t2 = store.add_task("Work task").unwrap();
    store.set_due(t2.id, Some(day), None).unwrap();
    store.set_list(t2.id, Some(work.id)).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut calendar = CalendarView::new(store.clone(), window, cx);
        calendar.sidebar_open = true;
        calendar.month = calendar::month_start(day);
        calendar.anchor = day;
        calendar.reload(cx);
        calendar
    });
    let sidebar = cx.debug_bounds("calendar-sidebar").expect("calendar sidebar is rendered");
    let toolbar = cx.debug_bounds("calendar-toolbar").expect("calendar toolbar is rendered");
    assert_eq!(sidebar.top(), px(0.), "sidebar extends to the top edge of the calendar view");
    assert!(toolbar.left() >= sidebar.right() - px(1.), "header sits beside the full-height sidebar");

    // Tag filter checkbox narrows tasks to matching tags; All resets.
    let modifiers = Modifiers::default();
    let tag_row = cx.debug_bounds("calendar-filter-tag-health").expect("tag filter row").center();
    cx.simulate_click(tag_row, modifiers);
    cx.update(|_, cx| {
        let ids: Vec<_> = view
            .read(cx)
            .tasks_on(day, cx)
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(ids, vec![t1.id]);
    });
    let all_row = cx.debug_bounds("calendar-filter-all").expect("all filter row").center();
    cx.simulate_click(all_row, modifiers);
    cx.update(|_, cx| assert_eq!(view.read(cx).tasks_on(day, cx).len(), 2));

    // Clicking the header month title opens the 4x3 month picker and jumps to the picked month.
    let title = cx.debug_bounds("calendar-month-title").expect("clickable month title").center();
    cx.simulate_click(title, modifiers);
    assert!(cx.debug_bounds("calendar-month-picker").is_some());
    let march = cx.debug_bounds("calendar-month-pick-2026-3").expect("March cell").center();
    cx.simulate_click(march, modifiers);
    assert!(cx.debug_bounds("calendar-month-picker").is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).month, NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()));
}

#[gpui::test]
fn drag_resize_span_and_timed_range_and_dual_tz_options(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let t_span = store.add_task("Multi-day sprint").unwrap();
    store.set_due(t_span.id, Some(day), None).unwrap();

    let t_timed = store.add_task("Deep block").unwrap();
    let t_start = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    let t_end = NaiveTime::from_hms_opt(11, 0, 0).unwrap();
    store.set_due(t_timed.id, Some(day), Some(t_start)).unwrap();
    store.set_due_end(t_timed.id, Some((day, Some(t_end)))).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut calendar = CalendarView::new(store.clone(), window, cx);
        calendar.mode = CalendarMode::Week;
        calendar.anchor = day;
        calendar.options.secondary_timezone = Some("UTC".into());
        store.save_calendar_options(&calendar.options).unwrap();
        calendar.reload(cx);
        calendar
    });

    // Horizontal date-span resize from end edge and start edge.
    let end_day = day + chrono::Duration::days(2);
    let earlier_day = day - chrono::Duration::days(1);
    view.update(cx, |cal, cx| {
        let r_end = ResizedTask {
            id: t_span.id,
            title: "Multi-day sprint".into(),
            start: day,
            end: day,
            edge: ResizeEdge::End,
        };
        cal.resize_task_to_day(&r_end, end_day, cx);
        let after_end = store.task(t_span.id).unwrap().unwrap();
        assert_eq!((after_end.due_date, after_end.end_date), (Some(day), Some(end_day)));

        let r_start = ResizedTask {
            id: t_span.id,
            title: "Multi-day sprint".into(),
            start: day,
            end: end_day,
            edge: ResizeEdge::Start,
        };
        cal.resize_task_to_day(&r_start, earlier_day, cx);
        let after_start = store.task(t_span.id).unwrap().unwrap();
        assert_eq!((after_start.due_date, after_start.end_date), (Some(earlier_day), Some(end_day)));
    });

    // Vertical timed resize: drag bottom +60px (1h) and commit, then Escape cancels a second drag.
    view.update(cx, |cal, cx| {
        cal.start_timed_resize(t_timed.id, day, ResizeEdge::End, t_start, t_end, None, px(100.), cx);
        cal.update_timed_resize(px(100. + week_axis::HOUR_HEIGHT), cx);
        cal.finish_timed_resize(cx);
        let saved = store.task(t_timed.id).unwrap().unwrap();
        assert_eq!(saved.due_time, Some(NaiveTime::from_hms_opt(10, 0, 0).unwrap()));
        assert_eq!(saved.end_time, Some(NaiveTime::from_hms_opt(12, 0, 0).unwrap()));
    });
    cx.update(|window, cx| {
        view.update(cx, |cal, cx| {
            cal.start_timed_resize(t_timed.id, day, ResizeEdge::End, t_start, NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None, px(100.), cx);
            cal.update_timed_resize(px(220.), cx);
            assert!(cal.try_dismiss_transient(window, cx));
            assert!(cal.timed_resize.is_none());
        });
        let unchanged = store.task(t_timed.id).unwrap().unwrap();
        assert_eq!(unchanged.end_time, Some(NaiveTime::from_hms_opt(12, 0, 0).unwrap()));
    });
}

#[gpui::test]
fn writable_caldav_event_crud_and_drag_move(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let sub_id = store
        .add_caldav_subscription(
            "Team",
            "http://127.0.0.1:9/dav/cal/",
            Some("#3B82F6"),
            fern_core::ical::CalendarProvider::CalDav,
            "alice",
            "pw",
            true,
        )
        .unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:cal-ev-1\r\nSUMMARY:Design Sync\r\nDTSTART:20261118T100000\r\nDTEND:20261118T110000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    store.upsert_local_calendar_event(sub_id, "cal-ev-1", "http://127.0.0.1:9/dav/cal/cal-ev-1.ics", ics).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();
    let next_day = day + chrono::Duration::days(1);
    cx.update(|_, cx| {
        let bars = view.read(cx).events_on(day, cx);
        assert_eq!(bars.len(), 1);
        assert!(bars[0].writable);
        assert_eq!(bars[0].subscription_id, sub_id);

        view.update(cx, |cal, cx| {
            // Navigate two years forward in Month without changing the timed view's anchor.
            cal.select_month(day.year() - 2, day.month(), cx);
            cal.shift(24, cx);
            assert_eq!(cal.anchor.year(), day.year() - 2);
        });
    });
    cx.run_until_parked();
    let bar = cx
        .debug_bounds("calendar-event-cal-ev-1-2026-11-18")
        .unwrap()
        .center();
    let target = cx.debug_bounds("calendar-day-2026-11-19").unwrap().center();
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(bar, None, modifiers);
    cx.simulate_mouse_down(bar, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(
        point(bar.x + px(5.), bar.y),
        Some(MouseButton::Left),
        modifiers,
    );
    cx.simulate_mouse_move(target, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(target, MouseButton::Left, modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).events_on(next_day, cx).len(), 1);
        assert!(view.read(cx).events_on(day, cx).is_empty());

        view.update(cx, |cal, cx| {
            cal.move_event_to_datetime(
                &DraggedEvent {
                    subscription_id: sub_id,
                    start: next_day,
                    uid: "cal-ev-1".into(),
                    title: "Design Sync".into(),
                },
                next_day,
                NaiveTime::from_hms_opt(15, 0, 0).unwrap(),
                cx,
            );
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let moved = view.read(cx).events_on(next_day, cx);
        assert_eq!(moved[0].start_time, NaiveTime::from_hms_opt(15, 0, 0));
        assert_eq!(moved[0].end_time, NaiveTime::from_hms_opt(16, 0, 0));
        view.update(cx, |cal, cx| {
            cal.request_delete_caldav_event(
                sub_id,
                "cal-ev-1".into(),
                "Design Sync".into(),
                "Team".into(),
                cx,
            );
        });
    });
    cx.run_until_parked();
    // Cancelling via backdrop dismiss keeps the remote event intact.
    let modal_bounds = cx
        .debug_bounds("calendar-delete-event-modal")
        .expect("delete event confirmation modal");
    assert_eq!(view.read_with(cx, |cal, cx| cal.events_on(next_day, cx).len()), 1);
    cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |cal, cx| cal.events_on(next_day, cx).len()), 1);
    assert!(cx.debug_bounds("calendar-delete-event-modal").is_none());

    // Confirming the dialog deletes the CalDAV event.
    view.update(cx, |cal, cx| {
        cal.request_delete_caldav_event(
            sub_id,
            "cal-ev-1".into(),
            "Design Sync".into(),
            "Team".into(),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-delete-event-modal").is_some());
    let confirm_pos = point(modal_bounds.center().x + px(125.), modal_bounds.center().y + px(34.));
    cx.simulate_click(confirm_pos, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-delete-event-modal").is_none());
    cx.update(|_, cx| {
        assert!(view.read(cx).events_on(next_day, cx).is_empty());
    });
}

#[test]
fn timed_lane_layout_splits_overlapping_clusters_and_keeps_adjacent_full_width() {
    assert!(assign_timed_lanes(&[]).is_empty());

    // Back-to-back intervals (touching at end == next.start) stay full width.
    let back_to_back = assign_timed_lanes(&[
        TimedInterval { start: 0., end: 60. },
        TimedInterval { start: 60., end: 120. },
    ]);
    assert_eq!(
        back_to_back,
        vec![
            LanePlacement { lane: 0, lane_count: 1 },
            LanePlacement { lane: 0, lane_count: 1 },
        ]
    );

    // Connected staircase cluster: A=[0, 120], B=[30, 90], C=[90, 150] -> 2 lanes (C reuses B's lane).
    // Independent D=[200, 260] -> full width (1 lane).
    let mixed = assign_timed_lanes(&[
        TimedInterval { start: 0., end: 120. },
        TimedInterval { start: 30., end: 90. },
        TimedInterval { start: 90., end: 150. },
        TimedInterval { start: 200., end: 260. },
    ]);
    assert_eq!(mixed[0], LanePlacement { lane: 0, lane_count: 2 });
    assert_eq!(mixed[1], LanePlacement { lane: 1, lane_count: 2 });
    assert_eq!(mixed[2], LanePlacement { lane: 1, lane_count: 2 });
    assert_eq!(mixed[3], LanePlacement { lane: 0, lane_count: 1 });

    // Three mutually overlapping intervals get 3 distinct lanes.
    let triple = assign_timed_lanes(&[
        TimedInterval { start: 100., end: 160. },
        TimedInterval { start: 100., end: 220. },
        TimedInterval { start: 110., end: 170. },
    ]);
    assert_eq!(triple.iter().map(|p| p.lane_count).collect::<Vec<_>>(), vec![3, 3, 3]);
    let lanes: HashSet<usize> = triple.iter().map(|p| p.lane).collect();
    assert_eq!(lanes.len(), 3);
    // Longest starting at 100 gets lane 0.
    assert_eq!(triple[1].lane, 0);
}

#[test]
fn timed_resize_clamps_near_midnight_without_wrapping() {
    let day = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let t = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();

    // Resizing Start when orig_end is 00:10 must clamp to 00:00, never wrap to 23:55.
    let near_midnight_start = TimedResize {
        id: Id::now_v7(),
        date: day,
        edge: ResizeEdge::Start,
        orig_start: t(0, 0),
        orig_end: t(0, 10),
        end_date: None,
        start_y: px(0.),
        current_time: t(23, 0),
    };
    let (s, e) = near_midnight_start.snapped_range();
    assert_eq!((s, e), (t(0, 0), t(0, 10)));
    assert!(s <= e);

    // Resizing End when orig_start is 23:50 must clamp to 23:59, never wrap to 00:05.
    let near_midnight_end = TimedResize {
        id: Id::now_v7(),
        date: day,
        edge: ResizeEdge::End,
        orig_start: t(23, 50),
        orig_end: t(23, 59),
        end_date: None,
        start_y: px(0.),
        current_time: t(0, 15),
    };
    let (s, e) = near_midnight_end.snapped_range();
    assert_eq!((s, e), (t(23, 50), t(23, 59)));
    assert!(s <= e);

    // Mid-day shrink enforces 15-minute minimum span.
    let shrink_end = TimedResize {
        id: Id::now_v7(),
        date: day,
        edge: ResizeEdge::End,
        orig_start: t(10, 0),
        orig_end: t(11, 0),
        end_date: None,
        start_y: px(0.),
        current_time: t(9, 0),
    };
    assert_eq!(shrink_end.snapped_range(), (t(10, 0), t(10, 15)));

    let shrink_start = TimedResize {
        id: Id::now_v7(),
        date: day,
        edge: ResizeEdge::Start,
        orig_start: t(10, 0),
        orig_end: t(11, 0),
        end_date: None,
        start_y: px(0.),
        current_time: t(12, 0),
    };
    assert_eq!(shrink_start.snapped_range(), (t(10, 45), t(11, 0)));
}

#[gpui::test]
fn multi_day_timed_resize_only_allows_real_start_and_end_edges(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let mon = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
    let tue = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
    let wed = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let t = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();

    let task = store.add_task("Multi-day deploy").unwrap();
    store.set_due(task.id, Some(mon), Some(t(14, 0))).unwrap();
    store.set_due_end(task.id, Some((wed, Some(t(11, 0))))).unwrap();

    cx.update(theme::init);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.mode = CalendarMode::Week;
        cal.anchor = mon;
        cal.reload(cx);
        cal
    });

    view.update(cx, |cal, cx| {
        // Invalid edges are rejected cleanly without starting a misleading preview.
        cal.start_timed_resize(task.id, mon, ResizeEdge::End, t(14, 0), t(23, 59), Some(wed), px(100.), cx);
        assert!(cal.timed_resize.is_none());
        cal.start_timed_resize(task.id, tue, ResizeEdge::Start, t(0, 0), t(23, 59), Some(wed), px(100.), cx);
        assert!(cal.timed_resize.is_none());
        cal.start_timed_resize(task.id, tue, ResizeEdge::End, t(0, 0), t(23, 59), Some(wed), px(100.), cx);
        assert!(cal.timed_resize.is_none());
        cal.start_timed_resize(task.id, wed, ResizeEdge::Start, t(0, 0), t(11, 0), Some(wed), px(100.), cx);
        assert!(cal.timed_resize.is_none());

        // Valid Start resize on start day (Mon) moves due_time +1h and keeps Wed 11:00.
        cal.start_timed_resize(task.id, mon, ResizeEdge::Start, t(14, 0), t(23, 59), Some(wed), px(100.), cx);
        assert!(cal.timed_resize.is_some());
        cal.update_timed_resize(px(100. + week_axis::HOUR_HEIGHT), cx);
        cal.finish_timed_resize(cx);
        let saved = store.task(task.id).unwrap().unwrap();
        assert_eq!((saved.due_date, saved.due_time), (Some(mon), Some(t(15, 0))));
        assert_eq!((saved.end_date, saved.end_time), (Some(wed), Some(t(11, 0))));

        // Valid End resize on end day (Wed) moves end_time +1h and keeps Mon 15:00.
        cal.start_timed_resize(task.id, wed, ResizeEdge::End, t(0, 0), t(11, 0), Some(wed), px(100.), cx);
        assert!(cal.timed_resize.is_some());
        cal.update_timed_resize(px(100. + week_axis::HOUR_HEIGHT), cx);
        cal.finish_timed_resize(cx);
        let saved = store.task(task.id).unwrap().unwrap();
        assert_eq!((saved.due_date, saved.due_time), (Some(mon), Some(t(15, 0))));
        assert_eq!((saved.end_date, saved.end_time), (Some(wed), Some(t(12, 0))));
    });
}

#[gpui::test]
fn calendar_motion_tracks_resize_then_restores_overlapping_lanes_on_escape(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let t = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();
    let first = store.add_task("Writing").unwrap().id;
    let second = store.add_task("Meeting").unwrap().id;
    for (id, from, to) in [(first, t(10, 0), t(11, 0)), (second, t(11, 0), t(12, 0))] {
        store.set_due(id, Some(day), Some(from)).unwrap();
        store.set_due_end(id, Some((day, Some(to)))).unwrap();
    }
    cx.update(theme::init);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.mode = CalendarMode::Day;
        cal.anchor = day;
        cal.reload(cx);
        cal
    });
    cx.simulate_resize(size(px(820.), px(720.)));
    let a: &'static str = format!("calendar-task-{first}").leak();
    let b: &'static str = format!("calendar-task-{second}").leak();
    let height = cx.debug_bounds(a).unwrap().size.height;
    let width = cx.debug_bounds(b).unwrap().size.width;
    view.update(cx, |cal, cx| {
        cal.start_timed_resize(first, day, ResizeEdge::End, t(10, 0), t(11, 0), Some(day), px(0.), cx);
        cal.update_timed_resize(px(week_axis::HOUR_HEIGHT / 2.), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(a).unwrap().size.height > height);
    assert_eq!(cx.debug_bounds(b).unwrap().size.width, width);
    cx.executor().advance_clock(ui::motion::NORMAL / 2);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let midway = cx.debug_bounds(b).unwrap().size.width;
    assert!(midway > width / 2. && midway < width);
    cx.update(|window, cx| view.update(cx, |cal, cx| assert!(cal.try_dismiss_transient(window, cx))));
    cx.run_until_parked();
    cx.executor().advance_clock(ui::motion::PANEL);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds(a).unwrap().size.height, height);
    assert_eq!(cx.debug_bounds(b).unwrap().size.width, width);
    assert_eq!(store.task(first).unwrap().unwrap().end_time, Some(t(11, 0)));
    assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0);
}

#[gpui::test]
fn overlapping_timed_tasks_render_side_by_side_in_week_view(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let t = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();

    let first = store.add_task("Overlap A").unwrap();
    store.set_due(first.id, Some(day), Some(t(10, 0))).unwrap();
    store.set_due_end(first.id, Some((day, Some(t(11, 0))))).unwrap();

    let second = store.add_task("Overlap B").unwrap();
    store.set_due(second.id, Some(day), Some(t(10, 30))).unwrap();
    store.set_due_end(second.id, Some((day, Some(t(11, 30))))).unwrap();

    cx.update(theme::init);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.mode = CalendarMode::Day;
        cal.anchor = day;
        cal.reload(cx);
        cal
    });
    cx.simulate_resize(size(px(800.), px(700.)));
    cx.run_until_parked();

    let a = cx.debug_bounds(format!("calendar-task-{}", first.id).leak()).expect("first task bounds");
    let b = cx.debug_bounds(format!("calendar-task-{}", second.id).leak()).expect("second task bounds");
    assert!(
        a.right() <= b.left() + px(1.) || b.right() <= a.left() + px(1.),
        "overlapping timed tasks should sit side-by-side: a={a:?}, b={b:?}"
    );
}

#[gpui::test]
fn caldav_event_editor_preserves_draft_on_error_and_preserves_tzid(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let sub_id = store
        .add_caldav_subscription(
            "Team",
            "http://127.0.0.1:9/dav/cal/",
            Some("#3B82F6"),
            fern_core::ical::CalendarProvider::CalDav,
            "alice",
            "pw",
            true,
        )
        .unwrap();
    let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:tz-ev-1\r\nSUMMARY:NY Sync\r\nLOCATION:Room 1\r\nDTSTART;TZID=America/New_York:20261118T090000\r\nDTEND;TZID=America/New_York:20261118T100000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    store
        .upsert_local_calendar_event(sub_id, "tz-ev-1", "http://127.0.0.1:9/dav/cal/tz-ev-1.ics", ics)
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.run_until_parked();

    let search_from = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
    let search_to = NaiveDate::from_ymd_opt(2026, 11, 19).unwrap();

    cx.update(|window, cx| {
        let bars = view.read(cx).events_between(search_from, search_to, cx);
        assert_eq!(bars.len(), 1);
        let event = bars[0].clone();

        view.update(cx, |cal, cx| {
            cal.open_edit_event_editor(&event, window, cx);
            let ed = cal.event_editor.as_ref().expect("editor opened");
            assert_eq!(ed.title.read(cx).text(), "NY Sync");
            assert_eq!(ed.location.read(cx).text(), "Room 1");
            assert_eq!(ed.timezone.as_deref(), Some("America/New_York"));

            // Invalid date must keep the draft open with an error message.
            ed.title.update(cx, |input, cx| input.set_text("Updated NY Sync", cx));
            ed.date.update(cx, |input, cx| input.set_text("not-a-date", cx));
            cal.save_event_editor(window, cx);
            let ed = cal.event_editor.as_ref().expect("draft preserved on invalid date");
            assert!(ed.error.is_some());
            assert_eq!(ed.title.read(cx).text(), "Updated NY Sync");

            // Backend save failure (unknown subscription) must also preserve the draft.
            let valid_date = event.start.format("%Y-%m-%d").to_string();
            ed.date.update(cx, |input, cx| input.set_text(valid_date, cx));
            if let Some(ed_mut) = cal.event_editor.as_mut() {
                ed_mut.subscription_id = Id::now_v7();
            }
            cal.save_event_editor(window, cx);
            let ed = cal.event_editor.as_ref().expect("draft preserved on save failure");
            assert!(ed.error.is_some());
            assert_eq!(ed.title.read(cx).text(), "Updated NY Sync");

            // Restore valid subscription and save -> closes editor and preserves TZID.
            if let Some(ed_mut) = cal.event_editor.as_mut() {
                ed_mut.subscription_id = sub_id;
            }
            cal.save_event_editor(window, cx);
            assert!(cal.event_editor.is_none());
        });
    });

    let saved = store
        .calendar_events(sub_id)
        .unwrap()
        .into_iter()
        .find(|ev| ev.uid == "tz-ev-1")
        .expect("stored event");
    assert!(saved.ics.contains("SUMMARY:Updated NY Sync"), "ics: {}", saved.ics);
    assert!(saved.ics.contains("TZID=America/New_York"), "TZID must be preserved: {}", saved.ics);
}

#[gpui::test]
fn caldav_recurring_event_is_protected_from_clobbering_rrule(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let sub_id = store
        .add_caldav_subscription(
            "Team",
            "http://127.0.0.1:9/dav/cal/",
            Some("#3B82F6"),
            fern_core::ical::CalendarProvider::CalDav,
            "alice",
            "pw",
            true,
        )
        .unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
    let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:recur-1\r\nSUMMARY:Weekly Standup\r\nDTSTART:20261118T090000\r\nDTEND:20261118T093000\r\nRRULE:FREQ=WEEKLY;BYDAY=WE;COUNT=4\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    store
        .upsert_local_calendar_event(sub_id, "recur-1", "http://127.0.0.1:9/dav/cal/recur-1.ics", ics)
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.run_until_parked();

    cx.update(|window, cx| {
        let bars = view.read(cx).events_on(day, cx);
        assert_eq!(bars.len(), 1);
        assert!(bars[0].recurring);
        let event = bars[0].clone();

        view.update(cx, |cal, cx| {
            cal.open_edit_event_editor(&event, window, cx);
            assert!(cal.event_editor.is_none(), "recurring master must not open destructive editor");

            cal.move_event_to_day(
                &DraggedEvent {
                    subscription_id: sub_id,
                    start: day,
                    uid: "recur-1".into(),
                    title: "Weekly Standup".into(),
                },
                day + chrono::Duration::days(1),
                cx,
            );
        });
    });

    let stored = store
        .calendar_events(sub_id)
        .unwrap()
        .into_iter()
        .find(|ev| ev.uid == "recur-1")
        .expect("recurring event still stored");
    assert!(stored.ics.contains("RRULE:FREQ=WEEKLY;BYDAY=WE;COUNT=4"));
}

#[test]
fn dual_tz_reference_day_and_dst_offset_shift_detection() {
    let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
    let week = vec![
        d(2026, 10, 26),
        d(2026, 10, 27),
        d(2026, 10, 28),
        d(2026, 10, 29),
        d(2026, 10, 30),
        d(2026, 10, 31),
        d(2026, 11, 1),
    ];

    // Priority: selected_day > today > anchor > first visible day.
    assert_eq!(dual_tz_reference_day(&week, Some(d(2026, 11, 1)), d(2026, 10, 26), d(2026, 10, 28)), d(2026, 11, 1));
    assert_eq!(dual_tz_reference_day(&week, Some(d(2026, 12, 1)), d(2026, 10, 26), d(2026, 10, 28)), d(2026, 10, 28));
    assert_eq!(dual_tz_reference_day(&week, None, d(2026, 10, 30), d(2026, 12, 1)), d(2026, 10, 30));
    assert_eq!(dual_tz_reference_day(&week, None, d(2026, 12, 1), d(2026, 12, 2)), d(2026, 10, 26));

    // US DST fall-back on 2026-11-01 shifts America/New_York vs UTC from -240m (EDT) to -300m (EST).
    let ny = "America/New_York";
    assert_eq!(calendar::timezone_offset_diff_minutes(d(2026, 10, 31), &chrono::Utc, ny), Some(-240));
    assert_eq!(calendar::timezone_offset_diff_minutes(d(2026, 11, 1), &chrono::Utc, ny), Some(-300));
    assert_eq!(calendar::timezone_offset_label_on(d(2026, 10, 31), ny), "UTC-4");
    assert_eq!(calendar::timezone_offset_label_on(d(2026, 11, 1), ny), "UTC-5");
    assert_eq!(calendar::timezone_offset_label_on(d(2026, 11, 1), "Asia/Kolkata"), "UTC+5:30");
}

#[gpui::test]
fn horizon_goal_banners_render_in_week_month_year_and_respect_horizons_enabled(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let cur_week = fern_core::Horizon::current_week(today);
    let past_week = cur_week.shift(-1);
    let next_week = cur_week.shift(1);
    let cur_month = fern_core::Horizon::current_month(today);
    let past_month = cur_month.shift(-1);
    let cur_year = fern_core::Horizon::current_year(today);

    let week_goal = store.add_task("Ship week milestone").unwrap();
    store.set_horizon(week_goal.id, Some(cur_week)).unwrap();

    let past_week_goal = store.add_task("Carryover week goal").unwrap();
    store.set_horizon(past_week_goal.id, Some(past_week)).unwrap();

    let next_week_goal = store.add_task("Future week goal").unwrap();
    store.set_horizon(next_week_goal.id, Some(next_week)).unwrap();

    let done_week_goal = store.add_task("Finished week goal").unwrap();
    store.set_horizon(done_week_goal.id, Some(cur_week)).unwrap();
    store.set_completed(done_week_goal.id, true).unwrap();

    let month_goal = store.add_task("Close month target").unwrap();
    store.set_horizon(month_goal.id, Some(cur_month)).unwrap();

    let past_month_goal = store.add_task("Carryover month goal").unwrap();
    store.set_horizon(past_month_goal.id, Some(past_month)).unwrap();

    let year_goal = store.add_task("Annual objective").unwrap();
    store.set_horizon(year_goal.id, Some(cur_year)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(720.)));
    cx.run_until_parked();

    let opened: Rc<std::cell::RefCell<Vec<Id>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    let opened_sub = opened.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, OpenTask(id), _| {
            opened_sub.borrow_mut().push(*id);
        })
        .detach();
    });

    let month_chip: &'static str = format!("calendar-horizon-chip-{}", month_goal.id).leak();
    let past_month_chip: &'static str = format!("calendar-horizon-chip-{}", past_month_goal.id).leak();
    let week_chip: &'static str = format!("calendar-horizon-chip-{}", week_goal.id).leak();
    let past_week_chip: &'static str = format!("calendar-horizon-chip-{}", past_week_goal.id).leak();
    let past_week_check: &'static str = format!("calendar-horizon-check-{}", past_week_goal.id).leak();
    let next_week_chip: &'static str = format!("calendar-horizon-chip-{}", next_week_goal.id).leak();
    let done_week_chip: &'static str = format!("calendar-horizon-chip-{}", done_week_goal.id).leak();
    let year_chip: &'static str = format!("calendar-horizon-chip-{}", year_goal.id).leak();

    // Month view: shows current month + past unfinished month goals only.
    let month_banner = cx
        .debug_bounds("calendar-month-goals-banner")
        .expect("month goals banner renders when horizons enabled");
    assert!(month_banner.size.height > px(0.));
    assert!(cx.debug_bounds(month_chip).is_some());
    assert!(cx.debug_bounds(past_month_chip).is_some());
    assert!(cx.debug_bounds(week_chip).is_none());

    // Navigating to next month hides past-month rollovers when no goals exist for that month.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.shift(1, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-month-goals-banner").is_none());
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.go_to_today(cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-month-goals-banner").is_some());

    // Week view: shows current week + past unfinished week goals, excludes future & completed.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Week, cx)));
    cx.run_until_parked();
    let week_banner = cx
        .debug_bounds("calendar-week-goals-banner")
        .expect("week goals banner renders when horizons enabled");
    assert!(week_banner.size.height > px(0.));
    assert!(cx.debug_bounds(week_chip).is_some());
    assert!(cx.debug_bounds(past_week_chip).is_some());
    assert!(cx.debug_bounds(next_week_chip).is_none());
    assert!(cx.debug_bounds(done_week_chip).is_none());

    // Clicking mini checkbox completes task and removes it from the banner.
    let check_pos = cx.debug_bounds(past_week_check).expect("week goal checkbox").center();
    cx.simulate_click(check_pos, Modifiers::default());
    cx.run_until_parked();
    assert!(store.task(past_week_goal.id).unwrap().unwrap().is_completed());
    assert!(cx.debug_bounds(past_week_chip).is_none());

    // Clicking the goal chip emits OpenTask.
    let chip_pos = cx.debug_bounds(week_chip).expect("week goal chip").center();
    cx.simulate_click(chip_pos, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), vec![week_goal.id]);

    // Year view: shows displayed year's goals cleanly in the Year header strip.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Year, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-year-goals-banner").is_some());
    assert!(cx.debug_bounds(year_chip).is_some());

    // Disabling Horizons hides banners completely across Year, Month, and Week views.
    cx.update(|_, cx| {
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = false);
        view.update(cx, |cal, cx| cal.reload(cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-year-goals-banner").is_none());

    cx.update(|_, cx| view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Month, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-month-goals-banner").is_none());

    cx.update(|_, cx| view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Week, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-week-goals-banner").is_none());
}

#[gpui::test]
fn dragging_horizon_goal_chip_onto_calendar_day_schedules_and_clears_horizon(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let cur_month = fern_core::Horizon::current_month(today);
    let cur_week = fern_core::Horizon::current_week(today);

    let month_goal = store.add_task("Drag month goal").unwrap();
    store.set_horizon(month_goal.id, Some(cur_month)).unwrap();

    let week_goal = store.add_task("Drag week goal").unwrap();
    store.set_horizon(week_goal.id, Some(cur_week)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(720.)));
    cx.run_until_parked();

    // Drag month goal chip onto today's day cell in Month view.
    let modifiers = Modifiers::default();
    let month_chip_sel: &'static str = format!("calendar-horizon-chip-{}", month_goal.id).leak();
    let day_cell_sel: &'static str = format!("calendar-day-{today}").leak();
    let chip_pos = cx.debug_bounds(month_chip_sel).expect("month goal chip").center();
    let cell_pos = cx.debug_bounds(day_cell_sel).expect("today day cell").center();
    cx.simulate_mouse_move(chip_pos, None, modifiers);
    cx.simulate_mouse_down(chip_pos, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(chip_pos.x + px(6.), chip_pos.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(cell_pos, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(cell_pos, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let scheduled_month = store.task(month_goal.id).unwrap().unwrap();
    assert_eq!(scheduled_month.due_date, Some(today));
    assert_eq!(scheduled_month.horizon, None);
    assert!(cx.debug_bounds("calendar-month-goals-banner").is_none());
    let scheduled_bar: &'static str = format!("calendar-task-{}", month_goal.id).leak();
    assert!(cx.debug_bounds(scheduled_bar).is_some());

    // Drag week goal chip onto a day column in Week view.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Week, cx)));
    cx.run_until_parked();
    let week_chip_sel: &'static str = format!("calendar-horizon-chip-{}", week_goal.id).leak();
    let week_day_sel: &'static str = format!("week-allday-{today}").leak();
    let chip_pos = cx.debug_bounds(week_chip_sel).expect("week goal chip").center();
    let col_pos = cx.debug_bounds(week_day_sel).expect("week day column").center();
    cx.simulate_mouse_move(chip_pos, None, modifiers);
    cx.simulate_mouse_down(chip_pos, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(chip_pos.x + px(6.), chip_pos.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(col_pos, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(col_pos, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let scheduled_week = store.task(week_goal.id).unwrap().unwrap();
    assert_eq!(scheduled_week.due_date, Some(today));
    assert_eq!(scheduled_week.horizon, None);
    assert!(cx.debug_bounds("calendar-week-goals-banner").is_none());
}

#[gpui::test]
fn caldav_event_editor_validates_empty_title_and_invalid_times(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let sub_id = store
        .add_caldav_subscription(
            "Work",
            "http://127.0.0.1:9/dav/work/",
            Some("#3B82F6"),
            fern_core::ical::CalendarProvider::CalDav,
            "alice",
            "pw",
            true,
        )
        .unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.run_until_parked();

    let day = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
    cx.update(|window, cx| {
        view.update(cx, |cal, cx| {
            cal.open_new_event_editor(day, window, cx);

            // Empty title must set ed.error and keep editor open.
            cal.save_event_editor(window, cx);
            let ed = cal.event_editor.as_ref().expect("editor stays open on empty title");
            assert!(ed.error.is_some());

            // Invalid start time must set ed.error instead of converting to all-day.
            ed.title.update(cx, |inp, cx| inp.set_text("Late sync", cx));
            ed.start_time.update(cx, |inp, cx| inp.set_text("25:99", cx));
            cal.save_event_editor(window, cx);
            let ed = cal.event_editor.as_ref().expect("editor stays open on bad start time");
            assert!(ed.error.is_some());

            // Empty start time when !all_day must also set ed.error.
            ed.start_time.update(cx, |inp, cx| inp.set_text("", cx));
            cal.save_event_editor(window, cx);
            let ed = cal.event_editor.as_ref().expect("editor stays open on empty start time");
            assert!(ed.error.is_some());

            // Invalid end time must set ed.error instead of silently falling back.
            ed.start_time.update(cx, |inp, cx| inp.set_text("10:30 PM", cx));
            ed.end_time.update(cx, |inp, cx| inp.set_text("not-a-time", cx));
            cal.save_event_editor(window, cx);
            let ed = cal.event_editor.as_ref().expect("editor stays open on bad end time");
            assert!(ed.error.is_some());
            assert!(store.calendar_events(sub_id).unwrap().is_empty());

            // Valid 12h start/end strings save cleanly as a timed event.
            ed.end_time.update(cx, |inp, cx| inp.set_text("11:15 PM", cx));
            cal.save_event_editor(window, cx);
            assert!(cal.event_editor.is_none());
        });
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let bars = view.read(cx).events_on(day, cx);
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].title, "Late sync");
        assert_eq!(bars[0].start_time, NaiveTime::from_hms_opt(22, 30, 0));
        assert_eq!(bars[0].end_time, NaiveTime::from_hms_opt(23, 15, 0));
    });
}

#[gpui::test]
fn calendar_modal_blocks_view_and_navigation_shortcuts(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    store
        .add_caldav_subscription(
            "Team",
            "http://127.0.0.1:9/dav/cal/",
            None,
            fern_core::ical::CalendarProvider::CalDav,
            "alice",
            "pw",
            true,
        )
        .unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        cal.anchor = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        cal.reload(cx);
        window.focus(&cal.focus_handle, cx);
        cal
    });
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();

    // 1. Options modal blocks view/navigation actions.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.open_options(Page::Main, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(DayView), cx);
        window.dispatch_action(Box::new(WeekView), cx);
        window.dispatch_action(Box::new(NextPeriod), cx);
        window.dispatch_action(Box::new(CalendarToday), cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.mode, CalendarMode::Month);
        assert_eq!(cal.month, NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).options_dialog.is_none()));

    // 2. Event editor modal blocks view/navigation actions even when focus leaves TextInput.
    cx.update(|window, cx| {
        view.update(cx, |cal, cx| {
            cal.open_new_event_editor(NaiveDate::from_ymd_opt(2026, 11, 18).unwrap(), window, cx);
            window.focus(&cal.focus_handle, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(AgendaView), cx);
        window.dispatch_action(Box::new(PreviousPeriod), cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.mode, CalendarMode::Month);
        assert_eq!(cal.month, NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).event_editor.is_none()));
}

#[gpui::test]
fn calendar_options_subpages_have_working_back_buttons(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(theme::init);
    let (view, cx) = cx.add_window_view(|_, cx| CalendarOptionsDialog::new(store, Page::Color, cx));
    cx.simulate_resize(size(px(700.), px(600.)));
    cx.run_until_parked();

    let back_pos = cx
        .debug_bounds("calendar-options-back")
        .expect("back button on Color page")
        .center();
    cx.simulate_click(back_pos, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-options-back").is_none());

    let style_pos = cx.debug_bounds("calendar-style").expect("style row on Main page").center();
    cx.simulate_click(style_pos, Modifiers::default());
    cx.run_until_parked();
    let back_pos = cx
        .debug_bounds("calendar-options-back")
        .expect("back button on Style page")
        .center();
    cx.simulate_click(back_pos, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-options-back").is_none());
    let _ = view;
}

#[gpui::test]
fn bucket_range_matches_per_day_queries_across_repeats_spans_and_events(cx: &mut TestAppContext) {
    use fern_core::{Frequency, Recurrence};
    let store = Rc::new(Store::open_in_memory().unwrap());
    let month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let d = |day| NaiveDate::from_ymd_opt(2026, 11, day).unwrap();

    let single = store.add_task("Single").unwrap();
    store.set_due(single.id, Some(d(5)), None).unwrap();

    let span = store.add_task("Multi-day").unwrap();
    store.set_due(span.id, Some(d(10)), None).unwrap();
    store.set_due_end(span.id, Some((d(12), None))).unwrap();

    let repeat = store.add_task("Every 3 days").unwrap();
    let rep_start = NaiveDate::from_ymd_opt(2026, 10, 20).unwrap();
    store.set_due(repeat.id, Some(rep_start), None).unwrap();
    store
        .set_repeat(repeat.id, Some(Recurrence::new(Frequency::Daily, 3)), rep_start)
        .unwrap();

    store
        .add_subscription_with_feed(
            "Meetings",
            "https://example.com/cal.ics",
            None,
            concat!(
                "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:wk-1\nSUMMARY:Standup\n",
                "DTSTART:20261102T090000\nDTEND:20261102T093000\n",
                "RRULE:FREQ=WEEKLY;COUNT=4\nEND:VEVENT\nEND:VCALENDAR"
            ),
        )
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.month = month;
        cal.reload(cx);
        cal
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let cal = view.read(cx);
        let weeks = cal.month_grid_weeks(cx);
        let first = weeks[0][0];
        let last = weeks[weeks.len() - 1][6];
        let today = d(15);
        let buckets = cal.bucket_range(first, last, today, cx);

        for week in weeks {
            for day in week {
                let expected_tasks: Vec<_> =
                    cal.tasks_on(day, cx).into_iter().map(|t| t.id).collect();
                let actual_tasks: Vec<_> = buckets
                    .tasks
                    .get(&day)
                    .map(|list| list.iter().map(|t| t.id).collect())
                    .unwrap_or_default();
                assert_eq!(actual_tasks, expected_tasks, "tasks mismatch on {day}");

                let expected_events: Vec<_> =
                    cal.events_on(day, cx).into_iter().map(|e| (e.key, e.start)).collect();
                let actual_events: Vec<_> = buckets
                    .events
                    .get(&day)
                    .map(|list| list.iter().map(|e| (e.key.clone(), e.start)).collect())
                    .unwrap_or_default();
                assert_eq!(actual_events, expected_events, "events mismatch on {day}");
            }
        }
    });
}

#[gpui::test]
fn year_to_agenda_restores_anchor_month_and_shift_advances_agenda(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let future_year = today.year() + 1;
    let nov_day = NaiveDate::from_ymd_opt(future_year, 11, 18).unwrap();
    let nov_month = NaiveDate::from_ymd_opt(future_year, 11, 1).unwrap();
    let jan_day = NaiveDate::from_ymd_opt(future_year, 1, 10).unwrap();
    let jan_task = store.add_task("Jan item").unwrap();
    store.set_due(jan_task.id, Some(jan_day), None).unwrap();
    let nov_task = store.add_task("Nov item").unwrap();
    store.set_due(nov_task.id, Some(nov_day), None).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.anchor = nov_day;
        cal.month = nov_month;
        cal.set_mode(CalendarMode::Year, cx);
        cal
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.month, NaiveDate::from_ymd_opt(future_year, 1, 1).unwrap());
    });

    cx.update(|_, cx| {
        view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Agenda, cx));
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.month, nov_month);
        assert_eq!(cal.toolbar_month(cx), nov_month);
        assert_eq!(calendar::month_start(cal.agenda_start()), nov_month);
        assert_eq!(cal.agenda.first().map(|(d, _)| *d), Some(nov_day));
    });

    // When `month` sits before `today`, `toolbar_month` matches `agenda_start()` and `shift(1)` advances from it.
    let current_month = calendar::month_start(today);
    let next_month = calendar::add_months(current_month, 1);
    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            cal.month = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap();
            cal.selected_day = None;
            cal.reload(cx);
            assert_eq!(cal.toolbar_month(cx), current_month);
            cal.shift(1, cx);
            assert_eq!(cal.month, next_month);
            assert_eq!(cal.agenda_start(), next_month);
            assert_eq!(cal.toolbar_month(cx), next_month);

            cal.go_to_today(cx);
        });
    });
    cx.simulate_resize(size(px(1200.), px(700.)));
    for (button, delta) in [
        ("calendar-prev", -1),
        ("calendar-prev", -2),
        ("calendar-next", -1),
        ("calendar-next", 0),
    ] {
        let position = cx.debug_bounds(button).unwrap().center();
        cx.simulate_click(position, Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let cal = view.read(cx);
            let expected = calendar::add_months(current_month, delta);
            assert_eq!(
                cal.agenda_start(),
                if delta == 0 { today } else { expected }
            );
            assert_eq!(cal.toolbar_month(cx), expected);
        });
    }
    let past = calendar::add_months(current_month, -4);
    view.update(cx, |cal, cx| {
        cal.select_month(past.year(), past.month(), cx);
        assert_eq!(cal.agenda_start(), past);
        cal.shift(-1, cx);
        assert_eq!(cal.agenda_start(), calendar::add_months(past, -1));
        cal.go_to_today(cx);
        assert_eq!(cal.agenda_start(), today);
    });
}

#[gpui::test]
fn reload_skips_countdowns_when_disabled_and_loads_when_enabled(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let countdown = store
        .add_countdown("Launch", today, fern_core::CountdownKind::Countdown)
        .unwrap();
    let mut options = CalendarOptions {
        show_countdowns: false,
        ..CalendarOptions::default()
    };
    store.save_calendar_options(&options).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = true);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));

    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            assert!(cal.countdowns.is_empty());

            cal.set_mode(CalendarMode::Agenda, cx);
            assert!(cal.countdowns.is_empty());

            options.show_countdowns = true;
            store.save_calendar_options(&options).unwrap();
            cal.reload(cx);
            assert_eq!(cal.countdowns.len(), 1);
            assert_eq!(cal.countdowns[0].id, countdown.id);

            cal.set_mode(CalendarMode::Month, cx);
            assert_eq!(cal.countdowns.len(), 1);
            assert_eq!(cal.countdowns[0].id, countdown.id);

            options.show_countdowns = false;
            store.save_calendar_options(&options).unwrap();
            cal.reload(cx);
            assert!(cal.countdowns.is_empty());
        });
    });
}

#[gpui::test]
fn calendar_deadlines_bucket_toggle_and_drag_independently(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    // Fixed mid-month dates keep every deadline inside the displayed month grid,
    // which relative dates such as today + 5 days leave near the end of a month.
    let today = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
    let do_day = today + chrono::Duration::days(1);
    let dl_day = today + chrono::Duration::days(4);
    let moved_do = today + chrono::Duration::days(2);
    let moved_dl = today + chrono::Duration::days(5);

    let split = store.add_task("Split task").unwrap();
    store.set_due(split.id, Some(do_day), None).unwrap();
    store.set_deadline(split.id, Some(dl_day)).unwrap();

    let same = store.add_task("Same day task").unwrap();
    store.set_due(same.id, Some(do_day), None).unwrap();
    store.set_deadline(same.id, Some(do_day)).unwrap();

    let dl_only = store.add_task("Deadline only").unwrap();
    store.set_deadline(dl_only.id, Some(dl_day)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = CalendarView::new(store.clone(), window, cx);
        view.month = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        view.reload(cx);
        view
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            let buckets = cal.bucket_range(today, moved_dl, today, cx);
            let dl_ids: Vec<Id> = buckets
                .deadlines
                .get(&dl_day)
                .map(|v| v.iter().map(|t| t.id).collect())
                .unwrap_or_default();
            assert!(dl_ids.contains(&split.id), "distinct deadline appears in deadline bucket");
            assert!(dl_ids.contains(&dl_only.id), "deadline-only task appears in deadline bucket");
            assert!(
                !buckets.deadlines.contains_key(&do_day),
                "same-day due_date == deadline is not duplicated as a separate deadline bar"
            );

            // Dragging task bar moves due_date only, preserving deadline.
            cal.drop_on_day(split.id, moved_do, cx);
            let after_do = store.task(split.id).unwrap().unwrap();
            assert_eq!(after_do.due_date, Some(moved_do));
            assert_eq!(after_do.deadline, Some(dl_day));

            // Dragging deadline marker moves deadline only, preserving due_date.
            cal.drop_deadline_on_day(split.id, moved_dl, cx);
            let after_dl = store.task(split.id).unwrap().unwrap();
            assert_eq!(after_dl.due_date, Some(moved_do));
            assert_eq!(after_dl.deadline, Some(moved_dl));

            // Disabling show_deadlines hides deadline markers.
            let opts = CalendarOptions {
                show_deadlines: false,
                ..CalendarOptions::default()
            };
            store.save_calendar_options(&opts).unwrap();
            cal.reload(cx);
            let hidden = cal.bucket_range(today, moved_dl, today, cx);
            assert!(hidden.deadlines.is_empty());
        });
    });
}

#[gpui::test]
fn calendar_hides_transitively_archived_subprojects_and_filters_subtrees(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let parent = store.create_list("Parent").unwrap();
    let child = store.create_list("Child").unwrap();
    store.set_list_parent(child.id, Some(parent.id)).unwrap();

    let task = store.add_task("Subproject event").unwrap();
    store.set_list(task.id, Some(child.id)).unwrap();
    store.set_due(task.id, Some(today), None).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.run_until_parked();

    // Filtering by parent project includes its child subproject's tasks.
    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            cal.filter = CalendarFilter {
                all: false,
                lists: std::collections::HashSet::from([Some(parent.id)]),
                tags: std::collections::HashSet::new(),
            };
            let buckets = cal.bucket_range(today, today, today, cx);
            let ids: Vec<Id> = buckets
                .tasks
                .get(&today)
                .map(|v| v.iter().map(|t| t.id).collect())
                .unwrap_or_default();
            assert!(ids.contains(&task.id), "filtering calendar by parent project must include subproject tasks");
        });
    });

    // Archiving parent transitively hides child's tasks from calendar buckets & list_names.
    store.set_list_archived(parent.id, true).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            cal.filter = CalendarFilter::default();
            cal.reload(cx);
            assert!(!cal.list_names.iter().any(|(id, _)| *id == parent.id || *id == child.id));
            let buckets = cal.bucket_range(today, today, today, cx);
            assert!(buckets.tasks.get(&today).is_none_or(|v| !v.iter().any(|t| t.id == task.id)));
        });
    });
}

#[gpui::test]
fn multi_day_task_deduplicates_deadline_within_span(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day1 = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
    let day3 = NaiveDate::from_ymd_opt(2026, 6, 12).unwrap();
    let day4 = NaiveDate::from_ymd_opt(2026, 6, 13).unwrap();

    // Deadline falls on end_date (inside multi-day span): must not emit duplicate deadline_bar or double-count.
    let inside = store.add_task("Span with end deadline").unwrap();
    store.set_due(inside.id, Some(day1), None).unwrap();
    store.set_due_end(inside.id, Some((day3, None))).unwrap();
    store.set_deadline(inside.id, Some(day3)).unwrap();

    // Deadline falls after end_date: must still emit deadline_bar on day4.
    let outside = store.add_task("Span with later deadline").unwrap();
    store.set_due(outside.id, Some(day1), None).unwrap();
    store.set_due_end(outside.id, Some((day3, None))).unwrap();
    store.set_deadline(outside.id, Some(day4)).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.month = calendar::month_start(day1);
        cal.anchor = day1;
        cal.reload(cx);
        cal
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            let buckets = cal.bucket_range(day1, day4, day1, cx);
            assert!(
                buckets.deadlines.get(&day3).is_none_or(|v| !v.iter().any(|t| t.id == inside.id)),
                "deadline inside multi-day span must not duplicate into deadlines bucket"
            );
            assert!(
                buckets.deadlines.get(&day4).is_some_and(|v| v.iter().any(|t| t.id == outside.id)),
                "deadline outside multi-day span must appear in deadlines bucket"
            );

            let counts = cal.year_counts(2026, day1, cx);
            // day3 has both multi-day spans (2 tasks) and 0 separate deadlines.
            assert_eq!(counts.get(&day3).copied(), Some(2));
            // day4 has only the outside deadline (1).
            assert_eq!(counts.get(&day4).copied(), Some(1));
        });
    });
}

#[gpui::test]
fn calendar_reload_precomputes_expanded_lists_for_subproject_filter(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let parent = store.create_list("Parent").unwrap();
    let child = store.create_list("Child").unwrap();
    let other = store.create_list("Other").unwrap();
    store.set_list_parent(child.id, Some(parent.id)).unwrap();

    let child_task = store.add_task("Child task").unwrap();
    store.set_list(child_task.id, Some(child.id)).unwrap();
    store.set_due(child_task.id, Some(today), None).unwrap();

    let other_task = store.add_task("Other task").unwrap();
    store.set_list(other_task.id, Some(other.id)).unwrap();
    store.set_due(other_task.id, Some(today), None).unwrap();

    store.set_setting("calendar_list_filter", &parent.id.to_string()).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.run_until_parked();

    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert!(cal.tasks.iter().any(|t| t.id == child_task.id), "parent filter must keep child subproject task");
        assert!(!cal.tasks.iter().any(|t| t.id == other_task.id), "parent filter must exclude unrelated list task");
    });
}

#[gpui::test]
fn week_toolbar_title_spans_cross_month_and_cross_year_ranges(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        let prefs = fern_core::Preferences {
            week_start: chrono::Weekday::Mon,
            ..Default::default()
        };
        desktop_common::ActivePreferences::sync_from_preferences(&prefs, false, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.run_until_parked();

    cx.update(|_, cx| {
        let strings = i18n::t(cx);
        view.update(cx, |cal, cx| {
            cal.set_mode(CalendarMode::Week, cx);

            // Mon Nov 30 .. Sun Dec 6, 2026: majority month is December, range spans Nov – Dec.
            cal.anchor = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
            assert_eq!(cal.toolbar_month(cx).month(), 12);
            assert_eq!(cal.toolbar_title(strings, cx), "November – December 2026");

            // Mon Dec 28, 2026 .. Sun Jan 3, 2027: spans across year boundary.
            cal.anchor = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
            assert_eq!(cal.toolbar_title(strings, cx), "December 2026 – January 2027");

            // Mon Dec 7 .. Sun Dec 13, 2026: single month.
            cal.anchor = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
            assert_eq!(cal.toolbar_title(strings, cx), "December 2026");
        });
    });
}

#[gpui::test]
fn multi_day_task_renders_as_continuous_spanning_bar_in_month_and_week_views(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let tue = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let wed = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
    let thu = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();

    let sprint = store
        .create_task(
            fern_core::TaskDraft {
                title: "Sprint".into(),
                due_date: Some(tue),
                end_date: Some(thu),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let standup = store
        .create_task(
            fern_core::TaskDraft {
                title: "Standup".into(),
                due_date: Some(wed),
                ..Default::default()
            },
            true,
        )
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        let prefs = fern_core::Preferences {
            week_start: chrono::Weekday::Mon,
            ..Default::default()
        };
        desktop_common::ActivePreferences::sync_from_preferences(&prefs, false, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.anchor = wed;
        cal.month = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        cal.reload(cx);
        cal
    });
    cx.simulate_resize(size(px(1200.), px(760.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    let sprint_sel: &'static str = format!("calendar-task-{}", sprint.id).leak();
    let standup_sel: &'static str = format!("calendar-task-{}", standup.id).leak();

    // 1. Month view: Sprint spans across 3 day columns continuously, Standup sits neatly below it.
    let wed_cell = cx.debug_bounds("calendar-day-2026-12-02").expect("Wed cell");
    let sprint_bar = cx.debug_bounds(sprint_sel).expect("Sprint spanning bar in month view");
    let standup_bar = cx.debug_bounds(standup_sel).expect("Standup single-day bar in month view");
    assert!(
        sprint_bar.size.width > wed_cell.size.width * 2.5,
        "3-day task must render as one continuous bar spanning 3 columns: bar={sprint_bar:?}, cell={wed_cell:?}"
    );
    assert!(
        standup_bar.top() >= sprint_bar.bottom(),
        "single-day task on Wed must sit cleanly below spanning bar without overlap: sprint={sprint_bar:?}, standup={standup_bar:?}"
    );

    // 2. Week view all-day strip: Sprint ALSO renders as one continuous 3-column bar.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.set_mode(CalendarMode::Week, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let week_wed = cx.debug_bounds("week-allday-2026-12-02").expect("Week Wed all-day col");
    let week_sprint = cx.debug_bounds(sprint_sel).expect("Sprint spanning bar in week view");
    let week_standup = cx.debug_bounds(standup_sel).expect("Standup bar in week view");
    assert!(
        week_sprint.size.width > week_wed.size.width * 2.5,
        "3-day all-day task must span continuously in week view: bar={week_sprint:?}, col={week_wed:?}"
    );
    assert!(
        week_standup.top() >= week_sprint.bottom(),
        "single-day all-day task must sit below spanning bar in week view: sprint={week_sprint:?}, standup={week_standup:?}"
    );
}

#[gpui::test]
fn spanning_bar_interactions_click_checkbox_drag_drop_and_resize(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let tue = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let wed = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
    let thu = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
    let fri = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();

    let sprint = store
        .create_task(
            fern_core::TaskDraft {
                title: "Sprint".into(),
                due_date: Some(tue),
                end_date: Some(thu),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let standup = store
        .create_task(
            fern_core::TaskDraft {
                title: "Standup".into(),
                due_date: Some(wed),
                ..Default::default()
            },
            true,
        )
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        let prefs = fern_core::Preferences {
            week_start: chrono::Weekday::Mon,
            ..Default::default()
        };
        desktop_common::ActivePreferences::sync_from_preferences(&prefs, false, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.anchor = wed;
        cal.month = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        cal.reload(cx);
        cal
    });
    cx.simulate_resize(size(px(1200.), px(760.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    let sprint_sel: &'static str = format!("calendar-task-{}", sprint.id).leak();
    let sprint_cb_sel: &'static str = format!("calendar-task-checkbox-{}", sprint.id).leak();
    let standup_sel: &'static str = format!("calendar-task-{}", standup.id).leak();
    let modifiers = Modifiers::default();

    // 1. Clicking the middle of the spanning bar (over Wednesday) must open the task card
    //    and MUST NOT open Wednesday's new-task editor underneath!
    let sprint_bar = cx.debug_bounds(sprint_sel).expect("Sprint bar");
    cx.simulate_mouse_move(sprint_bar.center(), None, modifiers);
    cx.simulate_click(sprint_bar.center(), modifiers);
    cx.run_until_parked();
    view.read_with(cx, |cal, _| {
        assert_eq!(cal.card, Some(OpenCard { anchor: sprint.id, task: sprint.id, day: tue }), "clicking spanning bar should open its task card");
        assert!(cal.task_editor.is_none(), "clicking spanning bar MUST NOT also open day task editor underneath");
    });

    // Close card before next step.
    cx.update(|_, cx| view.update(cx, |cal, cx| cal.close_card(cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    // 2. Dragging Standup (Wed) onto the Thursday third of Sprint's spanning bar must move Standup to Thu
    //    and MUST trigger exactly one drop (no double-drop to underlying day cell)!
    let version_before_drop = cx.update(|_, cx| desktop_common::data_version::DataVersion::snapshot(cx)[0]);
    let standup_bar = cx.debug_bounds(standup_sel).expect("Standup bar");
    let thu_cell = cx.debug_bounds("calendar-day-2026-12-03").expect("Thu cell");
    let sprint_bar = cx.debug_bounds(sprint_sel).expect("Sprint bar");
    let drop_on_sprint_thu = point(thu_cell.center().x, sprint_bar.center().y);
    cx.simulate_mouse_move(standup_bar.center(), None, modifiers);
    cx.simulate_mouse_down(standup_bar.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(standup_bar.center().x + px(8.), standup_bar.center().y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_on_sprint_thu, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_on_sprint_thu, MouseButton::Left, modifiers);
    cx.run_until_parked();
    let version_after_drop = cx.update(|_, cx| desktop_common::data_version::DataVersion::snapshot(cx)[0]);
    assert_eq!(
        store.task(standup.id).unwrap().unwrap().due_date,
        Some(thu),
        "dropping task onto the Thu column of a Tue..Thu spanning bar must schedule it on Thu"
    );
    assert_eq!(
        version_after_drop,
        version_before_drop + 1,
        "dropping onto spanning bar must dispatch drop ONCE, not double-fire into underlying day cell"
    );

    // 3. Dragging the right resize handle of Sprint (Tue..Thu) to Friday must extend end_date to Fri!
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let sprint_bar = cx.debug_bounds(sprint_sel).expect("Sprint bar");
    let fri_cell = cx.debug_bounds("calendar-day-2026-12-04").expect("Fri cell");
    let right_handle = point(sprint_bar.right() - px(2.), sprint_bar.center().y);
    let fri_target = point(fri_cell.center().x, sprint_bar.center().y);
    cx.simulate_mouse_move(right_handle, None, modifiers);
    cx.simulate_mouse_down(right_handle, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(right_handle.x + px(8.), right_handle.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(fri_target, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(fri_target, MouseButton::Left, modifiers);
    cx.run_until_parked();
    let resized = store.task(sprint.id).unwrap().unwrap();
    assert_eq!(resized.due_date, Some(tue), "resizing end edge keeps start date");
    assert_eq!(resized.end_date, Some(fri), "resizing end edge to Fri must set end_date = Fri");

    // 4. Clicking checkbox on the spanning bar must complete Sprint and MUST NOT open card or task_editor!
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let cb = cx.debug_bounds(sprint_cb_sel).expect("Sprint checkbox");
    cx.simulate_mouse_move(cb.center(), None, modifiers);
    cx.simulate_click(cb.center(), modifiers);
    cx.run_until_parked();
    assert!(store.task(sprint.id).unwrap().unwrap().is_completed(), "clicking checkbox completes task");
    view.read_with(cx, |cal, _| {
        assert!(cal.card.is_none(), "clicking checkbox must not open card");
        assert!(cal.task_editor.is_none(), "clicking checkbox must not open day task editor");
    });

    // 5. Week view all-day strip: drag Standup (currently Thu) onto Tuesday third of Sprint's spanning bar!
    store.complete(sprint.id, false).unwrap();
    cx.update(|_, cx| view.update(cx, |cal, cx| {
        cal.reload(cx);
        cal.set_mode(CalendarMode::Week, cx);
    }));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let week_v_before = cx.update(|_, cx| desktop_common::data_version::DataVersion::snapshot(cx)[0]);
    let standup_bar = cx.debug_bounds(standup_sel).expect("Standup bar in week view");
    let week_tue = cx.debug_bounds("week-allday-2026-12-01").expect("Week Tue col");
    let week_sprint = cx.debug_bounds(sprint_sel).expect("Week Sprint bar");
    let drop_on_week_tue = point(week_tue.center().x, week_sprint.center().y);
    cx.simulate_mouse_move(standup_bar.center(), None, modifiers);
    cx.simulate_mouse_down(standup_bar.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(standup_bar.center().x - px(8.), standup_bar.center().y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_on_week_tue, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_on_week_tue, MouseButton::Left, modifiers);
    cx.run_until_parked();
    let week_v_after = cx.update(|_, cx| desktop_common::data_version::DataVersion::snapshot(cx)[0]);
    assert_eq!(
        store.task(standup.id).unwrap().unwrap().due_date,
        Some(tue),
        "dropping task onto Tue column of Week spanning bar must move it to Tue"
    );
    assert_eq!(
        week_v_after,
        week_v_before + 1,
        "dropping onto Week spanning bar must dispatch drop once"
    );

    // 6. Dragging the spanning bar itself (Sprint Tue..Fri) onto Wed shifts the entire 4-day span to Wed..Sat!
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let week_wed = cx.debug_bounds("week-allday-2026-12-02").expect("Week Wed col");
    let week_sprint = cx.debug_bounds(sprint_sel).expect("Week Sprint bar");
    let sat = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
    let grab = week_sprint.center();
    let drop_wed = point(week_wed.center().x, week_wed.bottom() - px(4.));
    cx.simulate_mouse_move(grab, None, modifiers);
    cx.simulate_mouse_down(grab, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(grab.x + px(8.), grab.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_wed, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_wed, MouseButton::Left, modifiers);
    cx.run_until_parked();
    let shifted = store.task(sprint.id).unwrap().unwrap();
    assert_eq!(shifted.due_date, Some(wed));
    assert_eq!(shifted.end_date, Some(sat));
}

#[gpui::test]
fn day_and_week_views_drag_tasks_to_specific_hours_and_back_to_all_day(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
    let next_day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
    let t09 = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
    let t10 = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    let t11_30 = NaiveTime::from_hms_opt(11, 30, 0).unwrap();
    let t14 = NaiveTime::from_hms_opt(14, 0, 0).unwrap();
    let t15_30 = NaiveTime::from_hms_opt(15, 30, 0).unwrap();
    let t16 = NaiveTime::from_hms_opt(16, 0, 0).unwrap();

    let all_day = store
        .create_task(
            fern_core::TaskDraft {
                title: "All-day errand".into(),
                due_date: Some(day),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let timed = store
        .create_task(
            fern_core::TaskDraft {
                title: "Timed block".into(),
                due_date: Some(day),
                due_time: Some(t10),
                end_time: Some(t11_30),
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let undated = store.add_task("Arrange me").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(crate::i18n::CurrentLocale(crate::i18n::Locale::En));
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store.clone(), window, cx);
        cal.anchor = day;
        cal.set_mode(CalendarMode::Day, cx);
        cal.arrange = Some(0);
        cal
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    let modifiers = Modifiers::default();
    let day_col_sel: &'static str = format!("week-day-{day}").leak();
    let all_day_sel: &'static str = format!("week-allday-{day}").leak();
    let all_day_task_sel: &'static str = format!("calendar-task-{}", all_day.id).leak();
    let timed_task_sel: &'static str = format!("calendar-task-{}", timed.id).leak();
    let undated_task_sel: &'static str = format!("calendar-task-{}", undated.id).leak();

    // 1. Day view: drag all-day task onto 09:00 slot.
    let col_bounds = cx.debug_bounds(day_col_sel).expect("Day timed column");
    let grab = cx.debug_bounds(all_day_task_sel).expect("All-day task bar").center();
    let drop_09 = point(col_bounds.center().x, col_bounds.top() + px(week_axis::offset(t09)));
    cx.simulate_mouse_move(grab, None, modifiers);
    cx.simulate_mouse_down(grab, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(grab.x + px(8.), grab.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_09, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_09, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let updated_all_day = store.task(all_day.id).unwrap().unwrap();
    assert_eq!(updated_all_day.due_date, Some(day));
    assert_eq!(updated_all_day.due_time, Some(t09));

    // 2. Day view: drag 90-minute timed block (10:00-11:30) down to 14:00 (preserves 90-min duration -> 15:30).
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let col_bounds = cx.debug_bounds(day_col_sel).expect("Day timed column");
    let grab = cx.debug_bounds(timed_task_sel).expect("Timed task bar").center();
    let drop_14 = point(col_bounds.center().x, col_bounds.top() + px(week_axis::offset(t14)));
    cx.simulate_mouse_move(grab, None, modifiers);
    cx.simulate_mouse_down(grab, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(grab.x, grab.y + px(8.)), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_14, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_14, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let updated_timed = store.task(timed.id).unwrap().unwrap();
    assert_eq!(updated_timed.due_date, Some(day));
    assert_eq!(updated_timed.due_time, Some(t14));
    assert_eq!(updated_timed.end_time, Some(t15_30));

    // 3. Day view: drag undated task from Arrange panel directly onto 16:00 slot.
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let col_bounds = cx.debug_bounds(day_col_sel).expect("Day timed column");
    let grab = cx.debug_bounds(undated_task_sel).expect("Arrange undated task bar").center();
    let drop_16 = point(col_bounds.center().x, col_bounds.top() + px(week_axis::offset(t16)));
    cx.simulate_mouse_move(grab, None, modifiers);
    cx.simulate_mouse_down(grab, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(grab.x - px(8.), grab.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_16, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_16, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let updated_undated = store.task(undated.id).unwrap().unwrap();
    assert_eq!(updated_undated.due_date, Some(day));
    assert_eq!(updated_undated.due_time, Some(t16));

    // 4. Day view: drag a timed task back up to the all-day strip clears its time.
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let all_day_bounds = cx.debug_bounds(all_day_sel).expect("Day all-day strip");
    let grab = cx.debug_bounds(all_day_task_sel).expect("Scheduled task bar at 09:00").center();
    let drop_all_day = all_day_bounds.center();
    cx.simulate_mouse_move(grab, None, modifiers);
    cx.simulate_mouse_down(grab, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(grab.x, grab.y - px(8.)), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_all_day, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_all_day, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let back_to_all_day = store.task(all_day.id).unwrap().unwrap();
    assert_eq!(back_to_all_day.due_date, Some(day));
    assert_eq!(back_to_all_day.due_time, None);

    // 5. Week view: drag the 90-minute timed block to the next day at 10:00 (shifts date + time, preserves 90-min end).
    cx.update(|_, cx| {
        view.update(cx, |cal, cx| {
            cal.arrange = None;
            cal.set_mode(CalendarMode::Week, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let next_col_sel: &'static str = format!("week-day-{next_day}").leak();
    let next_col = cx.debug_bounds(next_col_sel).expect("Next day timed column");
    let grab = cx.debug_bounds(timed_task_sel).expect("Timed task bar in Week view").center();
    let drop_next_10 = point(next_col.center().x, next_col.top() + px(week_axis::offset(t10)));
    cx.simulate_mouse_move(grab, None, modifiers);
    cx.simulate_mouse_down(grab, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(grab.x + px(8.), grab.y), Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_move(drop_next_10, Some(MouseButton::Left), modifiers);
    cx.simulate_mouse_up(drop_next_10, MouseButton::Left, modifiers);
    cx.run_until_parked();

    let week_moved = store.task(timed.id).unwrap().unwrap();
    assert_eq!(week_moved.due_date, Some(next_day));
    assert_eq!(week_moved.due_time, Some(t10));
    assert_eq!(week_moved.end_time, Some(t11_30));
    cx.update(|_, cx| assert_eq!(view.read(cx).timed_drop_hover, None));
}

#[gpui::test]
#[cfg(debug_assertions)]
fn calendar_card_navigating_to_subtask_stays_open_and_editable(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let parent = store.add_task("Parent task").unwrap();
    store.set_due(parent.id, Some(today), None).unwrap();
    let child = store.add_subtask(parent.id, "Child task").unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    let modifiers = Modifiers::default();
    let parent_sel: &'static str = format!("calendar-task-{}", parent.id).leak();
    let parent_pos = cx.debug_bounds(parent_sel).expect("parent bar rendered").center();
    cx.simulate_click(parent_pos, modifiers);
    cx.run_until_parked();

    assert!(cx.debug_bounds("calendar-task-card").is_some(), "parent card must open");
    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.card, Some(OpenCard { anchor: parent.id, task: parent.id, day: today }));
        assert_eq!(cal.detail.read(cx).task_id(), Some(parent.id));
    });

    // Click the undated subtask inside the parent's calendar card.
    let sub_sel: &'static str = format!("subtask-row-{}", child.id).leak();
    let sub_pos = cx.debug_bounds(sub_sel).expect("subtask row rendered inside card").center();
    cx.simulate_click(sub_pos, modifiers);
    cx.run_until_parked();

    // The card must remain rendered (anchored to parent on today) and display the child task.
    assert!(cx.debug_bounds("calendar-task-card").is_some(), "card must stay visible for undated subtask");
    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.card, Some(OpenCard { anchor: parent.id, task: child.id, day: today }));
        assert_eq!(cal.detail.read(cx).task_id(), Some(child.id));
    });

    // Clicking the title input inside the child's card and typing modifies the child (never resets back to parent).
    let title_pos = cx.debug_bounds("task-detail-title").expect("child title rendered").center();
    cx.simulate_click(title_pos, modifiers);
    cx.simulate_input(" edited");
    cx.update(|_, cx| {
        let detail = view.read(cx).detail.clone();
        detail.update(cx, |detail, cx| {
            detail.flush_pending_text_edits(cx);
        });
    });
    cx.run_until_parked();

    assert_eq!(store.task(child.id).unwrap().unwrap().title, "Child task edited");
    assert_eq!(store.task(parent.id).unwrap().unwrap().title, "Parent task");
    assert!(cx.debug_bounds("calendar-task-card").is_some());
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).detail.read(cx).task_id(), Some(child.id));
    });

    // Clicking the parent breadcrumb returns cleanly to the parent inside the same card.
    let back_pos = cx.debug_bounds("detail-parent-open").expect("parent breadcrumb rendered").center();
    cx.simulate_click(back_pos, modifiers);
    cx.run_until_parked();
    assert!(cx.debug_bounds("calendar-task-card").is_some());
    cx.update(|_, cx| {
        let cal = view.read(cx);
        assert_eq!(cal.card, Some(OpenCard { anchor: parent.id, task: parent.id, day: today }));
        assert_eq!(cal.detail.read(cx).task_id(), Some(parent.id));
    });
}

#[gpui::test]
#[cfg(debug_assertions)]
fn calendar_card_header_wraps_metadata_without_clipping_in_progress_or_priority(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let task = store.add_task("Crowded calendar header").unwrap();
    store
        .set_due(task.id, Some(today), Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
        .unwrap();
    store
        .set_due_end(
            task.id,
            Some((today + chrono::Duration::days(11), Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()))),
        )
        .unwrap();
    store.set_deadline(task.id, Some(today + chrono::Duration::days(8))).unwrap();
    store.set_priority(task.id, fern_core::Priority::High).unwrap();
    store.set_in_progress(task.id, true).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    cx.update(|_, cx| {
        view.update(cx, |cal, cx| cal.open_card(task.id, today, cx));
    });
    cx.run_until_parked();

    let card = cx.debug_bounds("calendar-task-card").expect("calendar task card rendered");
    let header = cx.debug_bounds("task-detail-header").expect("task detail header rendered");
    let due = cx.debug_bounds("task-detail-due-date").expect("due date rendered");
    let deadline = cx.debug_bounds("task-detail-deadline").expect("deadline rendered");
    let in_progress = cx.debug_bounds("task-detail-in-progress").expect("in-progress badge rendered");
    let priority = cx.debug_bounds("task-detail-priority").expect("priority button rendered");

    for (name, bounds) in [
        ("due", due),
        ("deadline", deadline),
        ("in_progress", in_progress),
        ("priority", priority),
    ] {
        assert!(
            bounds.left() >= card.left() && bounds.right() <= card.right(),
            "{name} must stay horizontally inside calendar card: {name}={bounds:?}, card={card:?}"
        );
        assert!(
            bounds.top() >= header.top() && bounds.bottom() <= header.bottom(),
            "{name} must stay vertically inside task-detail-header: {name}={bounds:?}, header={header:?}"
        );
    }

    assert!(
        in_progress.right() <= priority.left(),
        "in-progress badge must not collide with priority button: in_progress={in_progress:?}, priority={priority:?}"
    );
    assert!(
        in_progress.size.width >= px(70.),
        "in-progress badge must keep full untruncated width: {in_progress:?}"
    );
    assert!(
        header.size.height > px(48.),
        "crowded calendar card header should wrap cleanly onto a second line instead of clipping: {header:?}"
    );
}

#[gpui::test]
fn narrow_calendar_card_truncates_extreme_due_tz_and_long_list_across_locales(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = chrono::Local::now().date_naive();
    let long_list = store
        .create_list("Product Architecture & Platform Engineering Operations")
        .unwrap();
    let task = store.add_task("Extreme timezone & long footer card").unwrap();
    store.set_list(task.id, Some(long_list.id)).unwrap();
    store
        .set_due(task.id, Some(today), Some(NaiveTime::from_hms_opt(9, 30, 0).unwrap()))
        .unwrap();
    store
        .set_due_end(
            task.id,
            Some((today + chrono::Duration::days(44), Some(NaiveTime::from_hms_opt(18, 45, 0).unwrap()))),
        )
        .unwrap();
    store.set_timezone(task.id, Some("America/New_York"), false).unwrap();
    store
        .set_repeat(task.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), today)
        .unwrap();
    store.set_deadline(task.id, Some(today + chrono::Duration::days(30))).unwrap();
    store.set_priority(task.id, fern_core::Priority::High).unwrap();
    store.set_in_progress(task.id, true).unwrap();
    store
        .set_notes(
            task.id,
            "One two three four five six seven eight nine ten eleven twelve thirteen fourteen",
        )
        .unwrap();

    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (view, cx) = cx.add_window_view(|window, cx| CalendarView::new(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.run_until_parked();

    for locale in [i18n::Locale::En, i18n::Locale::Ru, i18n::Locale::De, i18n::Locale::ZhCn] {
        cx.update(|_, cx| {
            cx.set_global(i18n::CurrentLocale(locale));
            view.update(cx, |cal, cx| cal.open_card(task.id, today, cx));
        });
        cx.run_until_parked();

        let card = cx.debug_bounds("calendar-task-card").expect("calendar task card rendered");
        let header = cx.debug_bounds("task-detail-header").expect("task detail header rendered");
        let due = cx.debug_bounds("task-detail-due-date").expect("due date rendered");
        let priority = cx.debug_bounds("task-detail-priority").expect("priority button rendered");
        let list = cx.debug_bounds("task-detail-list").expect("footer list button rendered");
        let word_count = cx.debug_bounds("task-detail-word-count").expect("footer word count rendered");
        let more = cx.debug_bounds("task-detail-more").expect("footer more button rendered");

        assert!(
            due.left() >= card.left() && due.right() <= priority.left(),
            "{locale:?}: due-date must truncate before priority button: due={due:?}, priority={priority:?}, card={card:?}"
        );
        assert!(
            due.bottom() <= header.bottom() && priority.right() <= card.right(),
            "{locale:?}: header controls must stay inside header/card: due={due:?}, priority={priority:?}, header={header:?}"
        );
        assert!(
            list.left() >= card.left() && list.right() <= word_count.left(),
            "{locale:?}: long list name must truncate before word count: list={list:?}, word_count={word_count:?}"
        );
        assert!(
            word_count.right() <= more.left() && more.right() <= card.right(),
            "{locale:?}: word count and more button must stay inside card footer: word_count={word_count:?}, more={more:?}, card={card:?}"
        );
        assert!(
            word_count.size.width >= px(20.),
            "{locale:?}: word count must stay readable without clipping: {word_count:?}"
        );
    }
}

#[gpui::test]
fn workspace_calendars_keep_independent_filters_after_external_commits(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let a = store.create_list("A").unwrap().id;
    let b = store.create_list("B").unwrap().id;
    cx.update(theme::init);
    let left = cx.add_window(|window, cx| CalendarView::new(store.clone(), window, cx));
    let right = cx.add_window(|window, cx| CalendarView::new(store.clone(), window, cx));
    left.update(cx, |cal, _, cx| cal.set_list_filter(Some(Some(a)), cx)).unwrap();
    right.update(cx, |cal, _, cx| cal.set_list_filter(Some(Some(b)), cx)).unwrap();
    for (label, list) in [("First", a), ("Second", b)] {
        let task = store.add_task(label).unwrap();
        store.set_list(task.id, Some(list)).unwrap();
        store.set_due(task.id, Some(Local::now().date_naive()), None).unwrap();
    }
    cx.update(desktop_common::data_version::data_reloaded);
    cx.run_until_parked();
    for (handle, expected) in [(left, a), (right, b)] {
        handle.update(cx, |cal, _, _| {
            assert_eq!(cal.filter.single_list(), Some(Some(expected)));
            assert_eq!(cal.tasks.len(), 1);
            assert_eq!(cal.tasks[0].list_id, Some(expected));
        }).unwrap();
    }
}

#[gpui::test]
fn all_day_continuations_stay_off_the_hour_axis(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let id = store
        .add_subscription_with_feed(
            "Trips",
            "https://example.com/trips.ics",
            None,
            concat!(
                "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:trip\nSUMMARY:Trip\n",
                "DTSTART;VALUE=DATE:20261102\nDTEND;VALUE=DATE:20261104\nEND:VEVENT\n",
                "BEGIN:VEVENT\nUID:night\nSUMMARY:Night\n",
                "DTSTART:20261102T230000\nDTEND:20261103T020000\nEND:VEVENT\nEND:VCALENDAR",
            ),
        )
        .unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store, window, cx);
        cal.select_day(day, cx);
        cal.set_mode(CalendarMode::Day, cx);
        cal
    });
    cx.simulate_resize(size(px(1100.), px(800.)));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).events_on(day, cx).len(), 2));
    let timed = |uid: &str| format!("timed-e-{id}-{uid}-2026-11-02-{day}").leak() as &'static str;
    assert!(cx.debug_bounds(timed("night")).is_some());
    assert!(cx.debug_bounds(timed("trip")).is_none());
}

#[gpui::test]
fn grid_respects_holidays_even_when_countdown_cards_are_hidden(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
    let task = store.add_task("Weekly").unwrap();
    store.set_due(task.id, Some(day(2)), None).unwrap();
    let mut rule = fern_core::Recurrence::new(fern_core::Frequency::Weekly, 1);
    rule.skip_holidays = true;
    store.set_repeat(task.id, Some(rule), day(2)).unwrap();
    store
        .add_countdown("Holiday", day(9), fern_core::CountdownKind::Holiday)
        .unwrap();
    let archived = store
        .add_countdown("Old holiday", day(10), fern_core::CountdownKind::Holiday)
        .unwrap();
    store.set_countdown_archived(archived.id, true).unwrap();
    store
        .add_subscription_with_feed(
            "Holidays",
            "https://example.com/holidays.ics",
            None,
            concat!(
                "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:break\nSUMMARY:Break\n",
                "DTSTART;VALUE=DATE:20261124\nDTEND;VALUE=DATE:20261125\nEND:VEVENT\nEND:VCALENDAR",
            ),
        )
        .unwrap();
    store
        .save_calendar_options(&CalendarOptions {
            show_countdowns: false,
            ..Default::default()
        })
        .unwrap();
    cx.update(|cx| {
        theme::init(cx);
        crate::subscriptions::init(store.clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store, window, cx);
        cal.month = day(1);
        cal.reload(cx);
        cal
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let cal = view.read(cx);
        let buckets = cal.bucket_range(day(1), day(30), day(2), cx);
        assert!(buckets.countdowns.is_empty());
        assert!(buckets.tasks.contains_key(&day(2)));
        assert!(!buckets.tasks.contains_key(&day(9)));
        assert!(buckets.tasks.contains_key(&day(10)));
        assert!(!buckets.tasks.contains_key(&day(24)));
        assert!(buckets.tasks.contains_key(&day(25)));
        assert!(cal.tasks_on(day(9), cx).is_empty());
        assert_eq!(cal.tasks_on(day(10), cx)[0].id, task.id);
        // Starting the visible range after a holiday must not reset the weekly cadence.
        let week = cal.bucket_range(day(16), day(22), day(2), cx);
        assert!(!week.tasks.contains_key(&day(16)));
        assert!(week.tasks.contains_key(&day(17)));
        let counts = cal.year_counts(2026, day(2), cx);
        assert!(!counts.contains_key(&day(9)));
        assert_eq!(counts.get(&day(10)), Some(&1));
    });
    view.update(cx, |cal, cx| {
        cal.select_day(day(16), cx);
        cal.set_mode(CalendarMode::Agenda, cx);
        assert_eq!(cal.agenda[0].0, day(17));
    });
}

#[gpui::test]
fn month_rows_fit_after_importing_long_titles_and_urls(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let long = "Unbroken".repeat(80);
    store
        .import_ticktick(&format!(
            "List Name,Title,Start Date,Due Date,Is All Day,Is Floating\n\
         Inbox,https://example.com/{long},2026-11-03T12:00:00Z,2026-11-03T12:00:00Z,true,true\n\
         Inbox,{long},2026-11-11T12:00:00Z,2026-11-13T12:00:00Z,true,true"
        ))
        .unwrap();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2);
    cx.update(theme::init);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut cal = CalendarView::new(store, window, cx);
        cal.month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        cal.reload(cx);
        cal
    });
    let weeks = cx.update(|_, cx| view.read(cx).month_grid_weeks(cx));
    for width in [1200., 820., 600.] {
        cx.update(|_, cx| {
            desktop_common::ActivePreferences::update(cx, |p| p.week_numbers = width == 820.)
        });
        cx.simulate_resize(size(px(width), px(920.)));
        cx.run_until_parked();
        for task in &tasks {
            assert!(
                cx.debug_bounds(format!("calendar-task-{}", task.id).leak())
                    .is_some()
            );
        }
        for week in &weeks {
            let last = cx
                .debug_bounds(format!("calendar-day-{}", week[6]).leak())
                .unwrap();
            assert!(last.right() <= px(width + 1.), "{width}: {last:?}");
        }
    }
}
