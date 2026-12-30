use super::*;
use super::stats::summary_parts;

#[cfg(debug_assertions)]
#[gpui::test]
fn statistics_scrolls_below_its_header_and_resets_on_tab_change(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton, ScrollDelta, ScrollWheelEvent, TouchPhase, point, size};

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = cx.add_window_view(|_, cx| {
        let mut view = FocusView::new(store, cx);
        view.open_stats_overview(cx);
        view
    });
    let viewport = cx.debug_bounds("statistics-scroll").unwrap();
    let header = cx.debug_bounds("statistics-header").unwrap();
    let content = cx.debug_bounds("statistics-content").unwrap();
    assert!(content.size.height > viewport.size.height);

    let position = point(viewport.right() - px(9.), viewport.center().y);
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(position, None, modifiers);
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-180.))),
        modifiers,
        touch_phase: TouchPhase::Moved,
    });

    assert!(cx.debug_bounds("statistics-content").unwrap().top() < content.top());
    assert_eq!(cx.debug_bounds("statistics-header"), Some(header));

    let scrollbar_end = point(viewport.right() - px(9.), viewport.bottom() - px(6.));
    cx.simulate_mouse_move(scrollbar_end, None, modifiers);
    cx.simulate_click(scrollbar_end, modifiers);
    assert!((cx.debug_bounds("statistics-content").unwrap().bottom() - viewport.bottom()).abs() < px(1.));

    let drag_end = point(scrollbar_end.x, viewport.top() - px(8.));
    cx.simulate_mouse_down(scrollbar_end, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(drag_end, MouseButton::Left, modifiers);
    cx.simulate_mouse_up(drag_end, MouseButton::Left, modifiers);
    assert_eq!(cx.debug_bounds("statistics-content").unwrap().top(), content.top());
    cx.simulate_click(scrollbar_end, modifiers);

    let task_tab = cx.debug_bounds("statistics-tab-1").unwrap().center();
    cx.simulate_mouse_move(task_tab, None, modifiers);
    cx.simulate_click(task_tab, modifiers);
    assert_eq!(cx.debug_bounds("statistics-content").unwrap().top(), content.top());

    cx.simulate_resize(size(px(1280.), px(1800.)));
    let viewport = cx.debug_bounds("statistics-scroll").unwrap();
    let content = cx.debug_bounds("statistics-content").unwrap();
    assert!(content.size.height < viewport.size.height);
    cx.simulate_click(point(viewport.right() - px(9.), viewport.bottom() - px(6.)), modifiers);
    assert_eq!(cx.debug_bounds("statistics-content"), Some(content));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn statistics_tabs_switch_on_a_narrow_window(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::Ru));
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = FocusView::new(store, cx);
        view.open_stats_overview(cx);
        view
    });
    cx.simulate_resize(gpui::size(px(740.), px(700.)));
    assert!(cx.debug_bounds("statistics-tab-3").is_none());
    for (tab, id) in [(1, "statistics-tab-1"), (2, "statistics-tab-2"), (0, "statistics-tab-0")] {
        let button = cx.debug_bounds(id).unwrap();
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        cx.update(|_, cx| assert_eq!(view.read(cx).stats.unwrap().tab, tab));
    }
}

#[test]
fn summary_counts_stand_apart() {
    let counts = [("{tasks}", "14".to_owned()), ("{days}", "3".to_owned())];
    let parts = summary_parts("{tasks} Tasks   {days} Days", &counts);
    assert_eq!(parts, [("14".into(), true), (" Tasks   ".into(), false), ("3".into(), true), (" Days".into(), false)]);
    let ru = summary_parts("Задач: {tasks}", &counts);
    assert_eq!(ru, [("Задач: ".into(), false), ("14".into(), true)]);
}

#[test]
fn resolve_local_datetime_handles_single_ambiguous_and_none() {
    use chrono::{FixedOffset, LocalResult, TimeZone};
    let tz_early = FixedOffset::east_opt(2 * 3600).unwrap();
    let tz_late = FixedOffset::east_opt(3600).unwrap();
    let early = tz_early.with_ymd_and_hms(2026, 10, 25, 2, 30, 0).single().unwrap();
    let late = tz_late.with_ymd_and_hms(2026, 10, 25, 2, 30, 0).single().unwrap();

    assert_eq!(resolve_local_datetime(LocalResult::Single(early)), Some(early.timestamp_millis()));
    assert_eq!(
        resolve_local_datetime(LocalResult::Ambiguous(early, late)),
        Some(early.timestamp_millis())
    );
    assert_eq!(resolve_local_datetime::<FixedOffset>(LocalResult::None), None);
}

#[gpui::test]
fn clock_progress_is_none_for_stopwatch_and_bounded_for_pomo(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext;
    cx.update(|cx| {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let view = cx.new(|cx| FocusController::new(store.clone(), cx));
        view.update(cx, |view, cx| {
            // Idle -> None
            assert_eq!(view.clock_progress(now_ms()), None);

            // Stopwatch -> None (never renders a dead 0% progress bar)
            view.start_mode(true, cx);
            let start = view.running.as_ref().unwrap().timer.started_at;
            assert_eq!(view.clock_progress(start + 60_000), None);
            assert_eq!(view.clock_state(start + 500, i18n::t(cx)).0, "00:00");

            // Pomodoro -> Some(0.0..=1.0)
            view.finish(cx);
            view.start_mode(false, cx);
            let timer = view.running.as_ref().unwrap().timer;
            let progress = view.clock_progress(timer.started_at + timer.length_ms / 2).unwrap();
            assert!((progress - 0.5).abs() < 0.01, "expected ~0.5, got {progress}");
        });
    });
}

#[gpui::test]
fn white_noise_is_cached_and_refreshed_on_cycle_and_data_version(cx: &mut gpui::TestAppContext) {
    use desktop_common::sound::{WhiteNoise, set_white_noise};
    use gpui::AppContext;
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, other) = cx.update(|cx| {
        let view = cx.new(|cx| FocusController::new(store.clone(), cx));
        let other = cx.new(|_| ());
        view.update(cx, |view, cx| {
            assert_eq!(view.white_noise(), WhiteNoise::Off);
            view.cycle_white_noise(cx);
            assert_eq!(view.white_noise(), WhiteNoise::Ticking);
        });
        // Direct DB write without DataVersion leaves cache untouched (proving render/getter
        // does not query SQLite).
        set_white_noise(&store, WhiteNoise::Off).unwrap();
        assert_eq!(view.read(cx).white_noise(), WhiteNoise::Ticking);
        // Emitting DataVersion from another entity refreshes the cached white noise preset
        // once GPUI flushes global observer effects.
        desktop_common::data_version::data_changed(other.entity_id(), cx);
        (view, other)
    });
    let _ = other;
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(view.read(cx).white_noise(), WhiteNoise::Off);
    });
}

#[gpui::test]
fn new_inactive_preserves_settings_and_reloads_lazily(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext;
    let store = Rc::new(Store::open_in_memory().unwrap());
    store.set_setting("focus_pomo_minutes", "40").unwrap();
    let task = store.add_task("Deep work").unwrap();
    store.set_due(task.id, Some(Local::now().date_naive()), None).unwrap();
    let habit = store.add_habit("Meditate").unwrap();
    let now = now_ms();
    store
        .add_focus_session_as(Some(task.id), "Deep work", now - 600_000, now, false)
        .unwrap();

    cx.update(|cx| {
        let controller = cx.new(|cx| FocusController::new(store.clone(), cx));
        let view = cx.new(|cx| FocusView::with_controller(controller.clone(), false, cx));
        {
            let v = view.read(cx);
            assert!(!v.refresh.is_active());
            assert!(v.refresh.is_dirty());
            assert!(v.tasks.is_empty());
            assert!(v.sessions.is_empty());
            assert!(v.stats_data.tasks.is_empty());
            assert!(v.stats_data_dirty);
            assert_eq!(v.controller.read(cx).clock_state(now, i18n::t(cx)).0, "40:00");
        }

        // Activating FocusView without opening Stats or Picker avoids full-DB stats_data scans.
        view.update(cx, |v, cx| v.set_active(true, cx));
        {
            let v = view.read(cx);
            assert!(v.refresh.is_active());
            assert!(!v.refresh.is_dirty());
            assert_eq!(v.tasks.len(), 1);
            assert_eq!(v.sessions.len(), 1);
            assert!(v.stats_data.tasks.is_empty());
            assert!(v.stats_data_dirty);
        }

        let view_task = cx.new(|cx| FocusView::with_controller(controller.clone(), false, cx));
        assert!(view_task.read(cx).refresh.is_dirty());
        view_task.read(cx).controller.clone().update(cx, |v, cx| {
            v.start_for(Some(task.id), task.title.clone(), false, cx);
        });
        assert!(view_task.read(cx).refresh.is_dirty());
        assert!(controller.read(cx).running.is_some());

        let view_habit = cx.new(|cx| FocusView::with_controller(controller.clone(), false, cx));
        assert!(view_habit.read(cx).refresh.is_dirty());
        view_habit.read(cx).controller.clone().update(cx, |v, cx| {
            v.start_for_habit(Some(habit.id), habit.name.clone(), true, cx);
        });
        assert!(view_habit.read(cx).refresh.is_dirty());
        assert!(controller.read(cx).running.is_some());

        let view_stats = cx.new(|cx| FocusView::with_controller(controller.clone(), false, cx));
        assert!(view_stats.read(cx).refresh.is_dirty());
        view_stats.update(cx, |v, cx| v.open_stats_overview(cx));
        assert!(!view_stats.read(cx).refresh.is_dirty());
        assert!(!view_stats.read(cx).stats_data_dirty);
        assert!(view_stats.read(cx).stats.is_some());
        assert_eq!(view_stats.read(cx).stats_data.tasks.len(), 1);
    });
}

#[gpui::test]
fn timer_delete_requires_confirmation_and_supports_escape_and_confirm(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, size};

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let timer = fern_core::focus::FocusTimer::new("Deep Reading");
    store.save_focus_timer(&timer).unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| FocusView::new(store.clone(), cx));
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.update(|window, cx| window.focus(&view.read(cx).focus_handle(cx), cx));
    cx.run_until_parked();

    let more_selector: &'static str =
        Box::leak(format!("focus-timer-more-{}", timer.id).into_boxed_str());
    let more_pos = cx.debug_bounds(more_selector).unwrap().center();
    cx.simulate_mouse_move(more_pos, None, Modifiers::default());
    cx.simulate_click(more_pos, Modifiers::default());
    cx.run_until_parked();

    let delete_pos = cx.debug_bounds("focus-timer-delete-item").unwrap().center();
    cx.simulate_click(delete_pos, Modifiers::default());
    cx.run_until_parked();

    assert_eq!(
        view.read_with(cx, |v, _| v.confirm_delete_timer.clone()),
        Some((timer.id, "Deep Reading".to_owned()))
    );
    assert_eq!(store.focus_timers(false).unwrap().len(), 1);
    let modal_bounds = cx
        .debug_bounds("focus-timer-delete-modal")
        .expect("timer delete confirmation modal");

    // Space hotkey must not start a timer while confirmation dialog is open.
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, cx| !v.controller.read(cx).is_running()));

    // Escape / DismissTransient cancels without deleting from SQLite.
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(crate::actions::DismissTransient), cx);
    });
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.confirm_delete_timer.clone()), None);
    assert!(cx.debug_bounds("focus-timer-delete-modal").is_none());
    assert_eq!(store.focus_timers(false).unwrap().len(), 1);

    // Re-trigger timer delete and confirm.
    cx.simulate_click(more_pos, Modifiers::default());
    cx.run_until_parked();
    let delete_pos = cx.debug_bounds("focus-timer-delete-item").unwrap().center();
    cx.simulate_click(delete_pos, Modifiers::default());
    cx.run_until_parked();

    let confirm_pos = point(modal_bounds.center().x + px(120.), modal_bounds.center().y + px(34.));
    cx.simulate_click(confirm_pos, Modifiers::default());
    cx.run_until_parked();

    assert_eq!(view.read_with(cx, |v, _| v.confirm_delete_timer.clone()), None);
    assert!(cx.debug_bounds("focus-timer-delete-modal").is_none());
    assert!(store.focus_timers(false).unwrap().is_empty());
    assert!(view.read_with(cx, |v, _| v.timers.is_empty()));
}

#[gpui::test]
fn delete_all_requires_confirmation_and_record_delete_bumps_data_version(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext, Modifiers, size};

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let now = now_ms();
    let s1 = store.add_focus_session(None, "First session", now - 900_000, now - 600_000).unwrap();
    store.add_focus_session(None, "Second session", now - 300_000, now).unwrap();

    let (view, cx) = cx.add_window_view(|_, cx| FocusView::new(store.clone(), cx));
    cx.simulate_resize(size(px(1000.), px(700.)));
    let other = cx.update(|window, cx| {
        window.focus(&view.read(cx).focus_handle(cx), cx);
        let other = cx.new(|_| ());
        desktop_common::data_version::data_changed(other.entity_id(), cx);
        other
    });
    cx.run_until_parked();

    // Deleting a single record bumps DataVersion.
    view.update(cx, |v, cx| v.delete_record(s1.id, cx));
    cx.run_until_parked();
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
    assert!(cx.update(|_, cx| desktop_common::data_version::changed_elsewhere(other.entity_id(), cx)));

    // Reset DataVersion marker, then open records "More" menu -> "Delete All".
    cx.update(|_, cx| desktop_common::data_version::data_changed(other.entity_id(), cx));
    let more_pos = cx.debug_bounds("focus-record-more").unwrap().center();
    cx.simulate_click(more_pos, Modifiers::default());
    cx.run_until_parked();
    let delete_all_pos = cx.debug_bounds("focus-delete-all-item").unwrap().center();
    cx.simulate_click(delete_all_pos, Modifiers::default());
    cx.run_until_parked();

    view.read_with(cx, |v, _| {
        assert!(v.record_menu.is_none());
        assert!(v.confirm_delete_all);
    });
    assert!(cx.debug_bounds("focus-delete-all-modal").is_some());
    assert_eq!(store.focus_sessions().unwrap().len(), 1, "sessions must remain before confirmation");

    // Space hotkey must not start a timer while confirmation dialog is open.
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, cx| !v.controller.read(cx).is_running()));

    // Escape / DismissTransient cancels without deleting.
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(crate::actions::DismissTransient), cx);
    });
    cx.run_until_parked();
    assert!(!view.read_with(cx, |v, _| v.confirm_delete_all));
    assert!(cx.debug_bounds("focus-delete-all-modal").is_none());
    assert_eq!(store.focus_sessions().unwrap().len(), 1);

    // Re-trigger Delete All and confirm -> deletes all sessions and bumps DataVersion.
    cx.simulate_click(more_pos, Modifiers::default());
    cx.run_until_parked();
    let delete_all_pos = cx.debug_bounds("focus-delete-all-item").unwrap().center();
    cx.simulate_click(delete_all_pos, Modifiers::default());
    cx.run_until_parked();
    let modal_bounds = cx.debug_bounds("focus-delete-all-modal").unwrap();
    let confirm_pos = gpui::point(modal_bounds.center().x + px(125.), modal_bounds.center().y + px(38.));
    cx.simulate_click(confirm_pos, Modifiers::default());
    cx.run_until_parked();

    assert!(!view.read_with(cx, |v, _| v.confirm_delete_all));
    assert!(cx.debug_bounds("focus-delete-all-modal").is_none());
    assert!(store.focus_sessions().unwrap().is_empty());
    assert!(view.read_with(cx, |v, _| v.sessions.is_empty()));
    assert!(cx.update(|_, cx| desktop_common::data_version::changed_elsewhere(other.entity_id(), cx)));
}

#[gpui::test]
fn escape_inside_record_note_and_add_inputs_closes_modal_and_restores_focus(cx: &mut gpui::TestAppContext) {
    use gpui::{KeyBinding, size};

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.bind_keys([
            KeyBinding::new("escape", crate::text_input::Cancel, Some("TextInput")),
            KeyBinding::new("escape", crate::actions::DismissTransient, None),
        ]);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let now = now_ms();
    let session = store.add_focus_session(None, "Review notes", now - 600_000, now).unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| FocusView::new(store.clone(), cx));
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();

    // Opening a record focuses record_note; Escape (Cancel) saves/closes and restores FocusView focus.
    cx.update(|window, cx| view.update(cx, |v, cx| v.open_record(session.id, window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert_eq!(v.open_record, Some(session.id));
        assert!(v.record_note.focus_handle(cx).is_focused(window));
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert_eq!(v.open_record, None);
        assert!(v.focus_handle(cx).is_focused(window));
    });

    // Opening Add Record and focusing add_title or add_start: Escape closes popover and restores focus.
    for target_start in [false, true] {
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.set_record_menu(Some(RecordMenu::Add), cx);
                let input = if target_start { &v.add_start } else { &v.add_title };
                window.focus(&input.focus_handle(cx), cx);
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let v = view.read(cx);
            assert!(v.record_menu.is_none());
            assert!(v.focus_handle(cx).is_focused(window));
        });
    }

    // DismissTransient from FocusView also closes RecordMenu::Add cleanly without losing focus.
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_record_menu(Some(RecordMenu::Add), cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert!(v.record_menu.is_none());
        assert!(v.focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
fn single_record_delete_requires_confirmation_and_batch_custom_closes_on_escape(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{KeyBinding, Modifiers, point, size};

    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.bind_keys([
            KeyBinding::new("escape", crate::text_input::Cancel, Some("TextInput")),
            KeyBinding::new("escape", crate::actions::DismissTransient, None),
        ]);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let now = now_ms();
    let session = store
        .add_focus_session(None, "Deep writing", now - 1_500_000, now)
        .unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| FocusView::new(store.clone(), cx));
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();

    // Open record, click trash button -> ConfirmDialog overlays while keeping open_record intact.
    cx.update(|window, cx| view.update(cx, |v, cx| v.open_record(session.id, window, cx)));
    cx.run_until_parked();
    let trash_pos = cx.debug_bounds("delete-open-record").unwrap().center();
    cx.simulate_click(trash_pos, Modifiers::default());
    cx.run_until_parked();

    cx.update(|window, cx| {
        let v = view.read(cx);
        assert_eq!(
            v.confirm_delete_record.clone(),
            Some((session.id, "Deep writing · 25m".to_owned()))
        );
        assert_eq!(v.open_record, Some(session.id));
        assert!(v.focus_handle(cx).is_focused(window));
    });
    assert!(cx.debug_bounds("focus-record-delete-modal").is_some());
    assert_eq!(store.focus_sessions().unwrap().len(), 1);

    // Space hotkey must not start a timer while record delete confirmation is open.
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, cx| !v.controller.read(cx).is_running()));

    // First Escape cancels only the ConfirmDialog, preserving open_record and restoring note focus.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let v = view.read(cx);
        assert_eq!(v.confirm_delete_record, None);
        assert_eq!(v.open_record, Some(session.id));
        assert!(v.record_note.focus_handle(cx).is_focused(window));
    });
    assert!(cx.debug_bounds("focus-record-delete-modal").is_none());
    assert_eq!(store.focus_sessions().unwrap().len(), 1);

    // Re-trigger delete and confirm -> deletes record, closes open_record, restores view focus.
    let trash_pos = cx.debug_bounds("delete-open-record").unwrap().center();
    cx.simulate_click(trash_pos, Modifiers::default());
    cx.run_until_parked();
    let modal_bounds = cx.debug_bounds("focus-record-delete-modal").unwrap();
    let confirm_pos = point(modal_bounds.center().x + px(126.), modal_bounds.center().y + px(34.));
    cx.simulate_click(confirm_pos, Modifiers::default());
    cx.run_until_parked();

    cx.update(|window, cx| {
        let v = view.read(cx);
        assert_eq!(v.confirm_delete_record, None);
        assert_eq!(v.open_record, None);
        assert!(v.sessions.is_empty());
        assert!(v.focus_handle(cx).is_focused(window));
    });
    assert!(cx.debug_bounds("focus-record-delete-modal").is_none());
    assert!(store.focus_sessions().unwrap().is_empty());

    // Escape inside either batch_custom TextInput closes the popover and restores FocusView focus.
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_record_menu(Some(RecordMenu::Batch), cx)));
    cx.run_until_parked();
    for (which, focus_second) in [(0, false), (1, true)] {
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.open_batch_custom(which, window, cx);
                if focus_second && let Some((_, _, second)) = &v.batch_custom {
                    window.focus(&second.focus_handle(cx), cx);
                }
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let v = view.read(cx);
            assert!(v.batch_custom.is_none());
            assert_eq!(v.record_menu, Some(RecordMenu::Batch));
            assert!(v.focus_handle(cx).is_focused(window));
        });
    }
}

#[gpui::test]
fn ensure_stats_data_caches_habits_checkins_and_tag_colors_and_refreshes_on_reload(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext;
    let store = Rc::new(Store::open_in_memory().unwrap());
    let today = Local::now().date_naive();
    let h1 = store.add_habit("Meditate").unwrap();
    store.set_checkin_amount(h1.id, today, 1.0).unwrap();
    store.add_tag("deep", Some("#EF4444"), None).unwrap();

    cx.update(|cx| {
        let view = cx.new(|cx| FocusView::new(store.clone(), cx));
        view.update(cx, |v, cx| {
            assert!(v.stats_data_dirty);
            v.ensure_stats_data();
            assert!(!v.stats_data_dirty);
            assert_eq!(v.stats_data.all_habits.len(), 1);
            assert_eq!(v.stats_data.all_habits[0].id, h1.id);
            assert_eq!(v.stats_data.all_habit_checkins, vec![today]);
            assert_eq!(
                v.stats_data.tag_colors.get("deep").copied(),
                crate::lists_panel::parse_color(Some("#EF4444"))
            );

            // Mutate DB while stats & picker are closed, then reload() -> clears cache & marks dirty.
            let h2 = store.add_habit("Read").unwrap();
            let yesterday = today - chrono::Duration::days(1);
            store.set_checkin_amount(h2.id, yesterday, 1.0).unwrap();
            store.add_tag("study", Some("#3B82F6"), None).unwrap();

            v.reload(cx);
            assert!(v.stats_data_dirty);
            assert!(v.stats_data.all_habits.is_empty());
            assert!(v.stats_data.all_habit_checkins.is_empty());
            assert!(v.stats_data.tag_colors.is_empty());

            // Next ensure_stats_data() rebuilds everything cleanly.
            v.ensure_stats_data();
            assert!(!v.stats_data_dirty);
            assert_eq!(v.stats_data.all_habits.len(), 2);
            assert_eq!(v.stats_data.all_habit_checkins.len(), 2);
            assert!(v.stats_data.all_habit_checkins.contains(&today));
            assert!(v.stats_data.all_habit_checkins.contains(&yesterday));
            assert_eq!(
                v.stats_data.tag_colors.get("study").copied(),
                crate::lists_panel::parse_color(Some("#3B82F6"))
            );
        });
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn mini_window_toggles_from_both_views_without_changing_the_session(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, window) = cx.add_window_view(|_, cx| FocusView::new(store, cx));
    window.simulate_resize(gpui::size(px(1040.), px(820.)));
    window.run_until_parked();
    let bar = window.debug_bounds("focus-bar-mini").unwrap();
    window.simulate_click(bar.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(crate::focus_mini::current(cx).is_some());
        let controller = view.read(cx).controller.clone();
        assert!(!controller.read(cx).is_running());
        controller.update(cx, |timer, cx| {
            timer.start_mode(true, cx);
            timer.toggle_pause(cx);
        });
        view.update(cx, |v, cx| v.set_expanded(true, cx));
    });
    window.run_until_parked();
    let started = window.update(|_, cx| view.read(cx).controller.read(cx).running.as_ref().unwrap().timer.started_at);
    let page = window.debug_bounds("focus-page-mini").unwrap();
    window.simulate_click(page.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(crate::focus_mini::current(cx).is_none());
        let timer = view.read(cx).controller.read(cx).running.as_ref().unwrap().timer;
        assert_eq!(timer.started_at, started);
        assert!(timer.is_paused());
    });
    // OS close (no button or Escape), then reopen with the global shortcut's action.
    window.simulate_click(page.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        crate::focus_mini::current(cx).unwrap().update(cx, |_, mini, _| mini.remove_window()).unwrap();
    });
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(crate::focus_mini::current(cx).is_none());
        crate::focus_mini::toggle(view.read(cx).controller.clone(), cx);
        assert!(crate::focus_mini::current(cx).is_some());
        crate::focus_mini::toggle(view.read(cx).controller.clone(), cx);
        let timer = view.read(cx).controller.read(cx).running.as_ref().unwrap().timer;
        assert!(timer.is_paused());
        assert_eq!(timer.started_at, started);
    });
}

#[gpui::test]
fn one_session_survives_its_originating_window_and_records_once(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let timer = cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.new(|cx| FocusController::new(store.clone(), cx))
    });
    let first = cx.add_window(|_, cx| FocusView::with_controller(timer.clone(), true, cx));
    let second = cx.add_window(|_, cx| FocusView::with_controller(timer.clone(), true, cx));
    update_timer(first, cx, |timer, _, cx| {
        timer.start_mode(true, cx);
        timer.running.as_mut().unwrap().timer = FocusTimer::stopwatch(now_ms() - 600_000);
    }).unwrap();
    cx.update(|cx| crate::focus_mini::open(timer.clone(), cx));
    first.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    update_timer(second, cx, |timer, _, cx| {
        assert!(timer.is_running());
        timer.toggle_pause(cx);
        assert!(timer.running_clock().unwrap().1);
        timer.finish(cx);
        timer.finish(cx);
    }).unwrap();
    cx.run_until_parked();
    second.update(cx, |view, _, cx| {
        assert_eq!(view.sessions.len(), 1);
        assert_eq!(view.controller.entity_id(), timer.entity_id());
        assert!(!view.controller.read(cx).is_running());
        assert!(crate::focus_mini::current(cx).is_some());
    }).unwrap();
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
}

#[gpui::test]
fn stale_record_note_survives_peer_save_and_deletion(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let id = store.add_focus_session(None, "Review", 0, 60_000).unwrap().id;
    let timer = cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.new(|cx| FocusController::new(store.clone(), cx))
    });
    let first = cx.add_window(|_, cx| FocusView::with_controller(timer.clone(), true, cx));
    let second = cx.add_window(|_, cx| FocusView::with_controller(timer.clone(), true, cx));
    for (window, text) in [(first, "First"), (second, "Second")] {
        window.update(cx, |view, window, cx| {
            view.open_record(id, window, cx);
            view.record_note.update(cx, |input, cx| input.set_text(text, cx));
        }).unwrap();
    }
    first.update(cx, |view, _, cx| assert!(view.flush_record_note(cx))).unwrap();
    cx.run_until_parked();
    second.update(cx, |view, window, cx| {
        assert!(!view.flush_record_note(cx));
        view.close_record(cx);
        assert_eq!(view.open_record, Some(id));
        assert_eq!(view.record_note.read(cx).text(), "Second");
        assert_eq!(store.focus_session(id).unwrap().unwrap().note, "First");
        store.set_focus_note(id, "Third").unwrap();
        view.keep_record_note(cx);
        assert_eq!(store.focus_session(id).unwrap().unwrap().note, "Third");
        assert_eq!(view.open_record, Some(id));
        view.keep_record_note(cx);
        assert_eq!(store.focus_session(id).unwrap().unwrap().note, "Second");
        assert!(view.open_record.is_none());
        view.open_record(id, window, cx);
        view.record_note.update(cx, |input, cx| input.set_text("Last edit", cx));
        store.delete_focus_session(id).unwrap();
        view.reload(cx);
        assert!(!view.flush_record_note(cx));
        assert!(view.render_record_dialog(cx).is_some());
        assert_eq!(view.record_note.read(cx).text(), "Last edit");
    }).unwrap();
}

#[gpui::test]
fn record_edits_and_timer_presets_reach_peers_without_replacing_drafts(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let now = now_ms();
    let id = store.add_focus_session(None, "Review", now - 600_000, now).unwrap().id;
    let timer = cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.new(|cx| FocusController::new(store.clone(), cx))
    });
    let first = cx.add_window(|_, cx| FocusView::with_controller(timer.clone(), true, cx));
    let second = cx.add_window(|_, cx| FocusView::with_controller(timer.clone(), true, cx));
    for view in [first, second] {
        view.update(cx, |view, window, cx| view.open_record(id, window, cx)).unwrap();
    }
    first.update(cx, |view, _, cx| {
        view.record_note.update(cx, |input, cx| input.set_text("Saved here", cx));
        assert!(view.flush_record_note(cx));
        view.close_record(cx);
    }).unwrap();
    cx.run_until_parked();
    second.update(cx, |view, _, cx| {
        assert_eq!(view.sessions[0].note, "Saved here");
        assert_eq!(view.record_note.read(cx).text(), "Saved here");
        view.record_note.update(cx, |input, cx| input.set_text("Still typing", cx));
    }).unwrap();
    first.update(cx, |view, window, cx| {
        view.open_timer(None, window, cx);
        let name = view.timer_draft.as_ref().unwrap().name.clone();
        name.update(cx, |input, cx| {
            input.set_text("Planning", cx);
            cx.emit(crate::text_input::Submitted("Planning".into()));
        });
    }).unwrap();
    cx.run_until_parked();
    second.update(cx, |view, _, cx| {
        assert_eq!(view.timers.len(), 1);
        assert_eq!(view.timers[0].name, "Planning");
        assert_eq!(view.record_note.read(cx).text(), "Still typing");
        assert!(view.flush_record_note(cx));
    }).unwrap();
    cx.run_until_parked();
    first.update(cx, |view, _, _| assert_eq!(view.sessions[0].note, "Still typing")).unwrap();
}

#[cfg(debug_assertions)]
#[gpui::test]
fn stats_shows_batch_management(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let now = now_ms();
    store
        .add_focus_session(None, "Session", now - 300_000, now)
        .unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = FocusView::new(store.clone(), cx);
        view.open_stats_overview(cx);
        view
    });
    cx.simulate_resize(gpui::size(px(1100.), px(900.)));
    for id in ["statistics-tab-2", "focus-record-more", "focus-batch-item"] {
        let pos = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(pos, gpui::Modifiers::default());
        cx.run_until_parked();
    }
    assert_eq!(
        view.read_with(cx, |v, _| v.record_menu),
        Some(RecordMenu::Batch)
    );
    assert!(cx.debug_bounds("batch-select-all").is_some());
    for id in ["batch-select-all", "batch-delete"] {
        let pos = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(pos, gpui::Modifiers::default());
        cx.run_until_parked();
    }
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
    assert!(view.read_with(cx, |v, _| v.confirm_batch_delete));
    let center = gpui::point(px(550.), px(450.));
    cx.simulate_click(
        center + gpui::point(px(125.), px(38.)),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    assert!(store.focus_sessions().unwrap().is_empty());
    assert!(cx.debug_bounds("batch-select-all").is_none());
}
