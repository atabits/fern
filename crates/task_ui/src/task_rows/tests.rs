use super::*;
use crate::due_picker::row_timezone_badge;
use crate::i18n::{EN, RU};
use uuid::Uuid;

#[test]
fn task_bar_fill_preserves_tint_and_matches_calendar_style() {
    for theme in [Theme::light(), Theme::dark()] {
        for tint in [theme.colors().accent, theme.status().error, theme.status().info] {
            assert_eq!(task_bar_fill(tint, false, false), tint.opacity(0.28));
            assert_eq!(task_bar_fill(tint, false, true), tint.opacity(0.16));
            for modern in [false, true] {
                assert_eq!(task_bar_fill(tint, true, modern), tint.opacity(0.12));
            }
        }
    }
}

fn task(title: &str) -> Task {
    Task {
        id: Uuid::now_v7(),
        list_id: None,
        parent_id: None,
        kind: Kind::Task,
        title: title.into(),
        notes: String::new(),
        priority: Priority::None,
        due_date: None,
        due_time: None,
        deadline: None,
        repeat: None,
        tags: Vec::new(),
        checklist: None,
        completed_at: None,
        deleted_at: None,
        wont_do_at: None,
        in_progress_at: None,
        end_date: None,
        end_time: None,
        location: None,
        timezone: None,
        is_floating: false,
        snoozed_until: None,
        constant_reminder: false,
        modified_at: None,
        pinned_at: None,
        section_id: None,
        reminders: Vec::new(),
        estimate: None,
        start_date: None,
        schedule_bucket: fern_core::ScheduleBucket::None,
        horizon: None,
        created_at: 0,
    }
}

fn shape(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            Row::Section { section, count, .. } => format!("# {} {count}", section.title(&EN)),
            Row::Subproject { list, depth, task_count, .. } => format!("@({depth}) {} {task_count}", list.name),
            Row::Day { label, count, .. } => format!("## {label} {count}"),
            Row::Task { task, depth, .. } => format!("{}{}", "  ".repeat(*depth), task.title),
        })
        .collect()
}

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn single_section_has_no_header_and_nests_children() {
    let parent = task("parent");
    let mut child = task("child");
    child.parent_id = Some(parent.id);
    let mut grandchild = task("grandchild");
    grandchild.parent_id = Some(child.id);
    let rows = build_rows(&[grandchild, parent.clone(), child.clone()], &HashSet::new(), &HashSet::new(), true);
    assert_eq!(shape(&rows), ["parent", "  child", "    grandchild"]);

    let rows = build_rows(
        &[parent.clone(), child],
        &HashSet::from([parent.id]),
        &HashSet::new(),
        true,
    );
    assert_eq!(shape(&rows), ["parent"]);
    assert!(matches!(rows[0], Row::Task { has_children: true, collapsed: true, .. }));
}

#[test]
fn sections_split_by_kind_and_completion() {
    let a = task("a task");
    let mut note = task("a note");
    note.kind = Kind::Note;
    let mut done = task("done");
    done.completed_at = Some(1);
    let rows = build_rows(&[a, note, done], &HashSet::new(), &HashSet::from([Section::Completed]), true);
    assert_eq!(shape(&rows), ["# Tasks 1", "a task", "# Notes 1", "a note", "# Completed 1"]);
}

#[test]
fn match_ranges_ignore_case_and_handle_unicode() {
    assert_eq!(match_ranges("Buy Milk and milk", "MILK"), [4..8, 13..17]);
    let text = "Купить хлеб";
    let ranges = match_ranges(text, "ХЛЕБ");
    assert_eq!(&text[ranges[0].clone()], "хлеб");
    assert!(match_ranges("abc", "  ").is_empty());
}

#[test]
fn snippets_cut_around_the_match() {
    assert_eq!(snippet("one two three four", "three", 4).as_deref(), Some("…two three fou…"));
    assert_eq!(snippet("short", "sho", 10).as_deref(), Some("short"));
    assert_eq!(snippet("line one\nline two", "two", 20).as_deref(), Some("line one line two"));
    assert_eq!(snippet("nothing", "zzz", 5), None);
}

#[test]
fn rows_by_list_section() {
    let list = Uuid::now_v7();
    let kitchen = ListSection { id: Uuid::now_v7(), list_id: Some(list), name: "Kitchen".into() };
    let garden = ListSection { id: Uuid::now_v7(), list_id: Some(list), name: "Garden".into() };
    let mut tap = task("fix the tap");
    tap.section_id = Some(kitchen.id);
    let mut done = task("done");
    done.completed_at = Some(1);
    let rows = section_rows(&[task("loose"), tap, done], &[kitchen, garden], &HashSet::new(), &EN);
    assert_eq!(shape(&rows), [
        "## Not Sectioned 1", "loose", "## Kitchen 1", "fix the tap", "## Garden 0", "## Completed 1", "done"
    ]);
}

#[test]
fn kanban_columns_follow_the_groups() {
    let mut child = task("child");
    child.parent_id = Some(Uuid::now_v7());
    let rows = vec![
        Row::Section { section: Section::Tasks, count: 2, collapsed: false },
        Row::Task { task: task("parent"), depth: 0, has_children: true, collapsed: false },
        Row::Task { task: child, depth: 1, has_children: false, collapsed: false },
        Row::Task { task: task("solo"), depth: 0, has_children: false, collapsed: false },
        Row::Section { section: Section::Notes, count: 0, collapsed: true },
    ];
    let columns = kanban_columns(rows, &EN);
    let shape: Vec<(String, Vec<(String, usize)>)> = columns
        .into_iter()
        .map(|(title, _, cards)| (title, cards.into_iter().map(|(t, subs)| (t.title, subs.len())).collect()))
        .collect();
    assert_eq!(shape, [
        ("Tasks".to_owned(), vec![("parent".to_owned(), 1), ("solo".to_owned(), 0)]),
        ("Notes".to_owned(), vec![]),
    ]);
    assert_eq!(kanban_columns(vec![Row::Task { task: task("a"), depth: 0, has_children: false, collapsed: false }], &EN)[0].0, "");
}

#[test]
fn pinned_tasks_go_first() {
    let mut tasks = vec![task("a"), task("b"), task("c"), task("d")];
    tasks[2].pinned_at = Some(1);
    tasks[3].pinned_at = Some(2);
    pinned_first(&mut tasks);
    let titles: Vec<&str> = tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["d", "c", "a", "b"]);
}

#[test]
fn sorting_and_grouping() {
    let today = d(2026, 10, 18);
    let mut a = task("banana");
    a.due_date = Some(d(2026, 10, 17));
    a.priority = Priority::Low;
    let mut b = task("Apple");
    b.due_date = Some(today);
    b.priority = Priority::High;
    b.tags = vec!["work".into()];
    let mut c = task("cherry");
    c.tags = vec!["home".into()];
    let mut done = task("done");
    done.completed_at = Some(1);
    let tasks = vec![a, b, c, done];

    let titles = |tasks: &[Task]| tasks.iter().map(|t| t.title.clone()).collect::<Vec<_>>();
    let mut sorted = tasks.clone();
    order_tasks(&mut sorted, SortBy::Title, true);
    assert!(sorted.windows(2).all(|w| w[0].title.to_lowercase() >= w[1].title.to_lowercase()), "Descending turns the sort around");
    sort_tasks(&mut sorted, SortBy::Title);
    assert_eq!(titles(&sorted), ["Apple", "banana", "cherry", "done"]);
    sort_tasks(&mut sorted, SortBy::Priority);
    assert_eq!(titles(&sorted)[..2], ["Apple", "banana"]);
    sort_tasks(&mut sorted, SortBy::Date);
    assert_eq!(titles(&sorted)[..2], ["banana", "Apple"]);
    sort_tasks(&mut sorted, SortBy::Tag);
    assert_eq!(titles(&sorted)[..2], ["cherry", "Apple"]);
    sorted[3].modified_at = Some(10);
    sort_tasks(&mut sorted, SortBy::Modified);
    assert_eq!(sorted[0].modified_at, Some(10));

    assert_eq!(shape(&grouped_rows_with(&tasks, GroupBy::Date, today, false, true, &EN)), [
        "## Overdue 1", "banana", "## Today 1", "Apple", "## No Date 1", "cherry", "## Completed 1", "done"
    ]);
    assert_eq!(shape(&grouped_rows_with(&tasks, GroupBy::Tag, today, false, true, &EN)), [
        "## home 1", "cherry", "## work 1", "Apple", "## No Tags 1", "banana", "## Completed 1", "done"
    ]);
    assert_eq!(shape(&grouped_rows_with(&tasks, GroupBy::None, today, false, true, &EN)), ["banana", "Apple", "cherry", "done"]);
    let work = fern_core::Id::now_v7();
    let mut in_work = tasks.clone();
    in_work[0].list_id = Some(work);
    let by_list = shape(&grouped_rows_in_with(&in_work, GroupBy::List, today, false, true, &[(work, "Work".into())], &EN));
    assert!(by_list[0].starts_with("## Inbox"), "the Inbox first, then the lists in their order");
    assert!(by_list.iter().any(|l| l == "## Work 1"));
    // "Overdue Section shows at: Bottom of List".
    assert_eq!(shape(&grouped_rows_with(&tasks, GroupBy::Date, today, true, true, &EN)), [
        "## Today 1", "Apple", "## No Date 1", "cherry", "## Overdue 1", "banana", "## Completed 1", "done"
    ]);
    let drops = |rows: Vec<Row>| -> Vec<Option<DropTarget>> {
        rows.into_iter().filter_map(|r| match r { Row::Day { drop, .. } => Some(drop), _ => None }).collect()
    };
    let targets = drops(grouped_rows_in_with(&in_work, GroupBy::List, today, false, true, &[(work, "Work".into())], &EN));
    assert!(targets.contains(&Some(DropTarget::List(Some(work)))) && targets.contains(&Some(DropTarget::List(None))), "a list column takes cards into its list");
    assert_eq!(drops(grouped_rows_with(&tasks, GroupBy::Date, today, false, true, &EN)), [
        None,
        Some(DropTarget::Due(Some(today))),
        Some(DropTarget::Due(None)),
        Some(DropTarget::Complete),
    ]);
    assert_eq!(drops(grouped_rows_with(&tasks, GroupBy::Tag, today, false, true, &EN))[..2], [
        Some(DropTarget::Tag(Some("home".into()))),
        Some(DropTarget::Tag(Some("work".into()))),
    ]);
    assert_eq!(SortBy::from_key(SortBy::Tag.key()), SortBy::Tag);
    assert_eq!(GroupBy::from_key("nonsense"), GroupBy::Custom);
}

#[test]
fn closed_ranges() {
    let today = d(2026, 10, 18); // a Sunday
    let r = |range: ClosedRange, day| range.contains(day, today, chrono::Weekday::Mon);
    assert!(r(ClosedRange::ThisWeek, d(2026, 10, 12)) && !r(ClosedRange::ThisWeek, d(2026, 10, 11)));
    assert!(r(ClosedRange::LastWeek, d(2026, 10, 5)) && r(ClosedRange::LastWeek, d(2026, 10, 11)));
    assert!(!r(ClosedRange::LastWeek, d(2026, 10, 12)) && !r(ClosedRange::LastWeek, d(2026, 10, 4)));
    assert!(r(ClosedRange::ThisMonth, d(2026, 10, 1)) && !r(ClosedRange::ThisMonth, d(2025, 10, 1)));
    assert!(r(ClosedRange::All, d(2000, 1, 1)));
    let custom = ClosedRange::custom(d(2026, 10, 9), d(2026, 9, 28));
    assert_eq!(custom, ClosedRange::Custom(d(2026, 9, 28), d(2026, 10, 9)));
    assert!(r(custom, d(2026, 9, 28)) && r(custom, d(2026, 10, 9)) && !r(custom, d(2026, 10, 10)));
    assert_eq!(custom.label(&EN), "Sep 28 - Oct 9");
}

#[test]
fn day_headers() {
    let today = d(2026, 10, 18);
    assert_eq!(day_header(d(2026, 9, 27), today, &EN), "Sunday, September 27");
    assert_eq!(day_header(d(2025, 9, 26), today, &EN), "Friday, September 26, 2025");
    assert_eq!(day_header(d(2026, 9, 27), today, &RU), "воскресенье, 27 сентября");
}

#[test]
fn next_days_groups() {
    let today = d(2026, 10, 18);
    let mon = chrono::Weekday::Mon;
    assert_eq!(next_days_header(today, today, mon, &EN), "Sunday, Today");
    assert_eq!(next_days_header(d(2026, 10, 19), today, mon, &EN), "Monday, Tomorrow");
    assert_eq!(next_days_header(d(2026, 10, 24), today, mon, &EN), "Next Saturday, October 24");
    let mut late = task("late");
    late.due_date = Some(d(2026, 10, 17));
    let mut sat = task("sat");
    sat.due_date = Some(d(2026, 10, 24));
    assert_eq!(shape(&next_days_rows_with(&[sat, late], today, mon, true, &EN)), ["## Overdue 1", "late", "## Next Saturday, October 24 1", "sat"]);
}

#[test]
fn ungrouped_lists_have_no_headers() {
    let a = task("open");
    let mut done = task("done");
    done.completed_at = Some(1);
    let rows = build_rows(&[a, done], &HashSet::new(), &HashSet::new(), false);
    assert_eq!(shape(&rows), ["open", "done"]);
}

#[test]
fn child_in_other_section_goes_top_level() {
    // Open child whose root parent is completed stays top-level in Tasks (never hidden in Completed).
    let mut completed_parent = task("completed parent");
    completed_parent.completed_at = Some(1);
    let mut open_child = task("open child");
    open_child.parent_id = Some(completed_parent.id);
    let rows = build_rows(&[completed_parent, open_child], &HashSet::new(), &HashSet::new(), true);
    assert_eq!(shape(&rows), ["# Tasks 1", "open child", "# Completed 1", "completed parent"]);
}

#[test]
fn due_labels_english() {
    let today = d(2026, 10, 18); // a Sunday
    let label = |date| due_label_with(date, None, today, &EN, false);
    assert_eq!(label(today), ("Today".into(), false));
    assert_eq!(label(d(2026, 10, 19)), ("Tomorrow".into(), false));
    assert_eq!(label(d(2026, 10, 17)), ("Yesterday".into(), true));
    assert_eq!(label(d(2026, 10, 24)), ("Sat".into(), false));
    assert_eq!(label(d(2026, 11, 13)), ("Nov 13".into(), false));
    assert_eq!(label(d(2026, 10, 1)), ("Oct 1".into(), true));
    assert_eq!(label(d(2027, 1, 5)), ("Jan 5 2027".into(), false));
    assert_eq!(
        due_label_with(today, NaiveTime::from_hms_opt(18, 30, 0), today, &EN, false),
        ("Today 18:30".into(), false)
    );
}

#[test]
fn detail_due_labels() {
    let today = d(2026, 10, 18);
    assert_eq!(detail_due_label("Nov 13".into(), d(2026, 11, 13), today, &EN), "Nov 13, 26d left");
    assert_eq!(detail_due_label("Tomorrow".into(), d(2026, 10, 19), today, &EN), "Tomorrow");
    assert_eq!(detail_due_label("Yesterday".into(), d(2026, 10, 17), today, &EN), "Yesterday");
    assert_eq!(detail_due_label("Oct 13".into(), d(2026, 10, 13), today, &EN), "Oct 13, 5d overdue");
}

#[test]
fn card_due_labels() {
    let today = d(2026, 10, 18);
    assert_eq!(card_due_label_with(d(2026, 10, 24), None, today, &EN, false), "Sat, Oct 24");
    assert_eq!(card_due_label_with(d(2027, 1, 4), None, today, &EN, false), "Mon, Jan 4, 2027");
}

#[test]
fn due_labels_russian() {
    let today = d(2026, 10, 18);
    assert_eq!(row_due_label_with(today + chrono::Duration::days(3), None, today, &EN, true, false).0, "in 3 days");
    assert_eq!(row_due_label_with(today - chrono::Duration::days(2), None, today, &EN, true, false), ("2 days ago".to_owned(), true));
    assert_eq!(row_due_label_with(today, None, today, &EN, true, false).0, "Today");
    assert_eq!(closed_due_label(today, today, &EN), "Oct 18", "a closed task shows the date itself");
    assert_eq!(closed_due_label(d(2025, 9, 26), today, &EN), "Sep 26, 2025");
    assert_eq!(closed_due_label(d(2025, 9, 24), today, &RU), "24.09.2025", "as the Russian original");
    assert_eq!(closed_day(d(2026, 10, 17), today, &RU), "17 окт Сб");
    let label = |date| due_label_with(date, None, today, &RU, false).0;
    assert_eq!(label(today), "Сегодня");
    assert_eq!(label(d(2026, 10, 24)), "Сб");
    assert_eq!(label(d(2026, 11, 13)), "13 ноя");
    assert_eq!(label(d(2027, 1, 5)), "5 янв 2027");
}

#[test]
fn plan_task_drop_unnests_in_two_task_list_by_all_gestures() {
    let parent = task("parent");
    let mut child = task("child");
    child.parent_id = Some(parent.id);
    let rows = build_rows(&[parent.clone(), child.clone()], &HashSet::new(), &HashSet::new(), true);

    // 1) Drag child left on its own row -> top-level right after parent.
    let plan = plan_task_drop(&rows, child.id, child.id, false, -24.0, 60.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);
    assert_eq!(plan.order_target, Some((parent.id, true)));
    assert_eq!(plan.target_id, child.id);
    assert!(plan.after);

    // 2) Drag child slightly left near the left gutter -> snaps to root.
    let plan = plan_task_drop(&rows, child.id, child.id, false, -8.0, 30.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);

    // 3) Drag child above parent -> top-level right before parent regardless of X.
    let plan = plan_task_drop(&rows, child.id, parent.id, false, 0.0, 120.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);
    assert_eq!(plan.order_target, Some((parent.id, false)));
    assert_eq!(plan.target_id, parent.id);
    assert!(!plan.after);

    // 4) Drag child onto parent's bottom half without moving right -> top-level right after parent.
    let plan = plan_task_drop(&rows, child.id, parent.id, true, 0.0, 120.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);
    assert_eq!(plan.order_target, Some((parent.id, true)));

    // 5) Drag child into empty space below the list -> top-level right after parent.
    let plan = plan_task_drop_at_end(&rows, child.id).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);
    assert_eq!(plan.order_target, Some((parent.id, true)));

    // Staying put on own row with no horizontal movement is a no-op.
    assert!(plan_task_drop(&rows, child.id, child.id, false, 0.0, 120.0, 24.0, 20.0, true).is_none());
}

#[test]
fn plan_task_drop_nests_outdents_multi_level_and_guards_cycles_and_notes() {
    let a = task("a");
    let mut b = task("b");
    b.parent_id = Some(a.id);
    let mut c = task("c");
    c.parent_id = Some(b.id);
    let solo = task("solo");
    let rows = build_rows(&[a.clone(), b.clone(), c.clone(), solo.clone()], &HashSet::new(), &HashSet::new(), true);

    // Cannot drop parent onto its own descendant.
    assert!(plan_task_drop(&rows, a.id, b.id, true, 0.0, 100.0, 24.0, 20.0, true).is_none());
    assert!(plan_task_drop(&rows, a.id, c.id, false, 0.0, 100.0, 24.0, 20.0, true).is_none());

    // Drag solo right onto its own row after c (depth 2) -> nests under c (depth 3)?
    // Wait: solo is depth 0; prev is c (depth 2), so on solo's own row base_level = 0, dx = +24 -> depth 1 (under a!).
    let plan = plan_task_drop(&rows, solo.id, solo.id, false, 24.0, 120.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 1);
    assert_eq!(plan.new_parent, Some(a.id));
    assert_eq!(plan.order_target, Some((b.id, true)));

    // Drag solo onto bottom half of c with dx = +24 -> nests under c (depth 3).
    let plan = plan_task_drop(&rows, solo.id, c.id, true, 24.0, 140.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 3);
    assert_eq!(plan.new_parent, Some(c.id));

    // Drag solo onto bottom half of a (expanded, next is b at depth 1) -> forced to depth 1 before b.
    let plan = plan_task_drop(&rows, solo.id, a.id, true, 0.0, 100.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 1);
    assert_eq!(plan.new_parent, Some(a.id));
    assert_eq!(plan.order_target, Some((b.id, false)));

    // Drag c left by 1 step on own row -> becomes sibling of b under a, right after b.
    let plan = plan_task_drop(&rows, c.id, c.id, false, -24.0, 100.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 1);
    assert_eq!(plan.new_parent, Some(a.id));
    assert_eq!(plan.order_target, Some((b.id, true)));

    // Drag c left by 2 steps on own row -> becomes root right before solo.
    let plan = plan_task_drop(&rows, c.id, c.id, false, -48.0, 40.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);
    assert_eq!(plan.order_target, Some((solo.id, false)));

    // Dragging onto a collapsed parent requests auto-expanding it.
    let collapsed_rows = build_rows(&[a.clone(), b.clone(), solo.clone()], &HashSet::from([a.id]), &HashSet::new(), true);
    let plan = plan_task_drop(&collapsed_rows, solo.id, a.id, true, 24.0, 120.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.new_parent, Some(a.id));
    assert_eq!(plan.expand_parent, Some(a.id));

    // Notes cannot nest or be dropped inside an expanded subtask tree.
    let mut note = task("note");
    note.kind = Kind::Note;
    let note_rows = build_rows(&[a.clone(), b, note.clone()], &HashSet::new(), &HashSet::new(), false);
    assert!(plan_task_drop(&note_rows, note.id, a.id, true, 24.0, 120.0, 24.0, 20.0, true).is_none());
    let plan = plan_task_drop(&note_rows, a.id, note.id, true, 24.0, 120.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 0);
    assert_eq!(plan.new_parent, None);
}

#[test]
fn plan_task_drop_allows_unlimited_subtask_depth() {
    let mut chain: Vec<Task> = Vec::new();
    for i in 0..=6 {
        let mut t = task(&format!("L{i}"));
        if let Some(prev) = chain.last() {
            t.parent_id = Some(prev.id);
        }
        chain.push(t);
    }
    let extra = task("extra");
    let mut all = chain.clone();
    all.push(extra.clone());
    let rows = build_rows(&all, &HashSet::new(), &HashSet::new(), true);
    let deepest = chain.last().unwrap();

    // Dragging right under a depth-6 task nests it at depth 7 under deepest (no artificial cap).
    let plan = plan_task_drop(&rows, extra.id, deepest.id, true, 48.0, 260.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.target_level, 7);
    assert_eq!(plan.new_parent, Some(deepest.id));
}

#[test]
fn project_rows_and_collapse_keys_handle_duplicate_subproject_names_and_cross_project_drops() {
    let root_id = Uuid::now_v7();
    let sub_a_id = Uuid::now_v7();
    let sub_b_id = Uuid::now_v7();
    let sub_a1_id = Uuid::now_v7();
    let mk_list = |id: Id, name: &str, parent_id: Option<Id>| fern_core::List {
        id,
        name: name.to_owned(),
        color: None,
        open_count: 0,
        icon: None,
        folder: None,
        parent_id,
        kind: Kind::Task,
        in_smart_lists: true,
        archived: false,
        notes: String::new(),
        deadline: None,
        completed_at: None,
    };
    let lists = vec![
        mk_list(root_id, "Root", None),
        mk_list(sub_a_id, "Новый проект", Some(root_id)),
        mk_list(sub_a1_id, "Deep", Some(sub_a_id)),
        mk_list(sub_b_id, "Новый проект", Some(root_id)),
    ];
    let mut t_root = task("Root task");
    t_root.list_id = Some(root_id);
    let mut t_a = task("Task A");
    t_a.list_id = Some(sub_a_id);
    let mut t_a1 = task("Task A1");
    t_a1.list_id = Some(sub_a1_id);
    let mut t_b = task("Task B");
    t_b.list_id = Some(sub_b_id);
    let tasks = vec![t_root.clone(), t_a.clone(), t_a1, t_b.clone()];

    // Collapsing Sub A (by ID) hides Sub A's tasks AND Sub A1, without collapsing identically-named Sub B.
    let collapsed = HashSet::from([CollapseKey::Subproject(sub_a_id)]);
    let rows = project_rows(
        root_id,
        &tasks,
        &lists,
        &HashMap::new(),
        &HashMap::new(),
        true,
        false,
        &HashSet::new(),
        &HashSet::new(),
        &collapsed,
        &EN,
    );
    let folded = fold_groups(rows, &collapsed);
    assert!(folded.iter().any(|r| matches!(r, Row::Subproject { list, collapsed: true, .. } if list.id == sub_a_id)));
    assert!(!folded.iter().any(|r| matches!(r, Row::Subproject { list, .. } if list.id == sub_a1_id)));
    assert!(!folded.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == t_a.id)));
    assert!(folded.iter().any(|r| matches!(r, Row::Subproject { list, collapsed: false, .. } if list.id == sub_b_id)));
    assert!(folded.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == t_b.id)));

    // Dropping Root task onto Task B carries DropTarget::List(Some(sub_b_id)) via Row::Subproject header.
    let plan = plan_task_drop(&folded, t_root.id, t_b.id, true, 0.0, 40.0, 24.0, 20.0, true).unwrap();
    assert_eq!(plan.group_drop, Some(DropTarget::List(Some(sub_b_id))));
}

#[test]
fn horizon_badge_label_shows_only_when_undated_with_horizon() {
    let mut t = task("Quarterly roadmap");
    assert_eq!(horizon_badge_label(&t, &EN), None);

    t.horizon = Some(fern_core::Horizon::Week { year: 2026, week: 48 });
    assert_eq!(horizon_badge_label(&t, &EN).as_deref(), Some("W48"));
    assert_eq!(horizon_badge_label(&t, &RU).as_deref(), Some("Н48"));

    t.horizon = Some(fern_core::Horizon::Life);
    assert_eq!(horizon_badge_label(&t, &RU).as_deref(), Some("Жизнь"));

    // Exact due date takes precedence over horizon badge.
    t.due_date = Some(d(2026, 11, 23));
    assert_eq!(horizon_badge_label(&t, &EN), None);
}

#[test]
fn date_grouping_and_next_days_group_horizons_chronologically() {
    let today = d(2026, 11, 23); // Mon of 2026-W48
    let mut t_today = task("Today item");
    t_today.due_date = Some(today);
    let mut t_week = task("Week item");
    t_week.horizon = Some(fern_core::Horizon::current_week(today));
    let mut t_month = task("Month item");
    t_month.horizon = Some(fern_core::Horizon::current_month(today));
    let mut t_quarter = task("Quarter item");
    t_quarter.horizon = Some(fern_core::Horizon::current_quarter(today));
    let mut t_year = task("Year item");
    t_year.horizon = Some(fern_core::Horizon::current_year(today));
    let mut t_future = task("Next month item");
    t_future.horizon = Some(fern_core::Horizon::current_month(today).shift(1));
    let mut t_life = task("Life item");
    t_life.horizon = Some(fern_core::Horizon::Life);
    let t_nodate = task("Undated item");

    let rows = grouped_rows_with(
        &[
            t_nodate,
            t_life,
            t_future,
            t_year,
            t_quarter,
            t_month,
            t_week.clone(),
            t_today.clone(),
        ],
        GroupBy::Date,
        today,
        false,
        true,
        &EN,
    );
    assert_eq!(
        shape(&rows),
        [
            "## Today 1",
            "Today item",
            "## This week · W48 1",
            "Week item",
            "## This month 1",
            "Month item",
            "## This quarter 1",
            "Quarter item",
            "## This year 1",
            "Year item",
            "## Later horizons 1",
            "Next month item",
            "## Life 1",
            "Life item",
            "## No Date 1",
            "Undated item",
        ]
    );

    let next7 = next_days_rows_with(&[t_today, t_week], today, chrono::Weekday::Mon, true, &EN);
    assert_eq!(
        shape(&next7),
        [
            "## Monday, Today 1",
            "Today item",
            "## This week · W48 1",
            "Week item",
        ]
    );
}

#[test]
fn deadline_tones_badges_buffer_labels_sorting_and_grouping() {
    let today = d(2026, 11, 23); // Monday W48

    // Overdue Do Date is calm amber (Warning) when deadline is still >= today, red (Error) otherwise.
    let mut safe_overdue = task("Overdue do date, safe deadline");
    safe_overdue.due_date = Some(d(2026, 11, 21));
    safe_overdue.deadline = Some(d(2026, 11, 26));
    assert_eq!(overdue_due_tone(&safe_overdue, today), DeadlineTone::Warning);

    let mut hard_overdue = task("Overdue without deadline");
    hard_overdue.due_date = Some(d(2026, 11, 21));
    assert_eq!(overdue_due_tone(&hard_overdue, today), DeadlineTone::Error);

    let mut missed_dl = task("Missed deadline");
    missed_dl.due_date = Some(d(2026, 11, 21));
    missed_dl.deadline = Some(d(2026, 11, 22));
    assert_eq!(overdue_due_tone(&missed_dl, today), DeadlineTone::Error);

    // Deadline badge warns on due_date > deadline and on horizon ending after deadline.
    let mut conflict = task("Planned after deadline");
    conflict.due_date = Some(d(2026, 11, 27));
    conflict.deadline = Some(d(2026, 11, 25));
    let (_, tone, warn) = deadline_badge_with(&conflict, today, false, false, &EN).unwrap();
    assert_eq!(tone, DeadlineTone::Warning);
    assert_eq!(warn, Some(EN.deadline_after_warning));
    assert!(detail_deadline_label(&conflict, d(2026, 11, 25), today, false, &EN).contains("2d past deadline"));

    let mut horizon_conflict = task("Horizon after deadline");
    horizon_conflict.horizon = Some(fern_core::Horizon::Month { year: 2026, month: 12 });
    horizon_conflict.deadline = Some(d(2026, 11, 26));
    let (_, h_tone, h_warn) = deadline_badge_with(&horizon_conflict, today, false, false, &EN).unwrap();
    assert_eq!(h_tone, DeadlineTone::Warning);
    assert_eq!(h_warn, Some(EN.deadline_horizon_conflict));

    // Buffer readout in TaskDetail header.
    let mut buffered = task("Buffered");
    buffered.due_date = Some(d(2026, 11, 24));
    buffered.deadline = Some(d(2026, 11, 28));
    assert!(detail_deadline_label(&buffered, d(2026, 11, 28), today, false, &EN).contains("4d buffer"));

    // SortBy::Deadline orders earliest deadline first and None last.
    let mut items = vec![hard_overdue.clone(), buffered.clone(), conflict.clone()];
    sort_tasks(&mut items, SortBy::Deadline);
    assert_eq!(
        items.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["Planned after deadline", "Buffered", "Overdue without deadline"]
    );

    // GroupBy::Deadline groups into Overdue / Next 7 Days / No Deadline.
    let grouped = grouped_rows_with(
        &[missed_dl, buffered, hard_overdue],
        GroupBy::Deadline,
        today,
        false,
        false,
        &EN,
    );
    assert_eq!(
        shape(&grouped),
        [
            "## Overdue 1",
            "Missed deadline",
            "## Next 7 Days 1",
            "Buffered",
            "## No Deadline 1",
            "Overdue without deadline",
        ]
    );
}

#[test]
fn inline_subproject_omits_tasks_header_and_scopes_completed_collapse_independently() {
    let root_id = Uuid::now_v7();
    let sub_a = Uuid::now_v7();
    let sub_b = Uuid::now_v7();
    let mk_list = |id: Id, name: &str, parent_id: Option<Id>| fern_core::List {
        id,
        name: name.to_owned(),
        color: None,
        open_count: 0,
        icon: None,
        folder: None,
        parent_id,
        kind: Kind::Task,
        in_smart_lists: true,
        archived: false,
        notes: String::new(),
        deadline: None,
        completed_at: None,
    };
    let lists = vec![
        mk_list(root_id, "Comagic", None),
        mk_list(sub_a, "Sub A", Some(root_id)),
        mk_list(sub_b, "Sub B", Some(root_id)),
    ];
    let mut a_open = task("Open A");
    a_open.list_id = Some(sub_a);
    let mut a_done = task("Done A");
    a_done.list_id = Some(sub_a);
    a_done.completed_at = Some(1);
    let mut b_open = task("Open B");
    b_open.list_id = Some(sub_b);
    let mut b_done = task("Done B");
    b_done.list_id = Some(sub_b);
    b_done.completed_at = Some(1);

    let tasks = vec![a_open.clone(), a_done.clone(), b_open, b_done.clone()];
    let rows = project_rows(
        root_id,
        &tasks,
        &lists,
        &HashMap::new(),
        &HashMap::new(),
        true,
        false,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &EN,
    );
    assert!(
        !rows.iter().any(|r| matches!(r, Row::Section { section: Section::Tasks, .. })),
        "inline subproject without custom sections must not render a redundant Tasks header"
    );

    // Collapsing Completed inside Sub A hides Done A while keeping Done B visible.
    let collapsed = HashSet::from([CollapseKey::SubprojectGroup {
        list: sub_a,
        label: EN.group_completed.to_owned(),
    }]);
    let folded = fold_groups(rows, &collapsed);
    assert!(folded.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == a_open.id)));
    assert!(!folded.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == a_done.id)));
    assert!(folded.iter().any(|r| matches!(r, Row::Task { task, .. } if task.id == b_done.id)));
}

#[test]
fn row_timezone_requires_a_time_even_for_floating_tasks() {
    let today = d(2026, 1, 15);
    let mut task = task("All day");
    task.due_date = Some(today);
    task.timezone = Some("Europe/Moscow".into());
    assert!(row_timezone_badge(&task, today, &chrono::Utc, &EN).is_none());
    task.is_floating = true;
    assert!(row_timezone_badge(&task, today, &chrono::Utc, &EN).is_none());

    task.due_time = NaiveTime::from_hms_opt(9, 0, 0);
    let badge = row_timezone_badge(&task, today, &chrono::Utc, &RU).unwrap();
    assert_eq!(badge.label, RU.timezone_floating);
    assert_eq!(badge.tooltip, RU.timezone_floating_hint);
}

#[test]
fn row_timezone_compares_offsets_at_noon_on_the_due_date() {
    let today = d(2026, 1, 15);
    let local = chrono::FixedOffset::west_opt(4 * 3600).unwrap();
    let mut task = task("Call");
    task.due_time = NaiveTime::from_hms_opt(0, 30, 0);
    // New York switches from UTC-5 to UTC-4 between this task's time and noon.
    task.due_date = Some(d(2026, 3, 8));
    task.timezone = Some("America/New_York".into());
    assert!(row_timezone_badge(&task, today, &local, &EN).is_none());

    let badge = row_timezone_badge(&task, today, &chrono::Utc, &EN).unwrap();
    assert_eq!(badge.label, "UTC-4");
    assert_eq!(badge.tooltip, "New York (UTC-4)");
    task.due_date = None;
    let badge = row_timezone_badge(&task, today, &local, &EN).unwrap();
    assert_eq!(badge.label, "UTC-5");
    assert_eq!(badge.tooltip, "New York (UTC-5)");
}

#[test]
fn row_timezone_handles_default_fractional_and_unknown_zones() {
    let today = d(2026, 1, 15);
    let mut task = task("Call");
    task.due_date = Some(today);
    task.due_time = NaiveTime::from_hms_opt(9, 0, 0);
    assert!(row_timezone_badge(&task, today, &chrono::Utc, &EN).is_none());

    task.timezone = Some("Asia/Kolkata".into());
    let badge = row_timezone_badge(&task, today, &chrono::Utc, &EN).unwrap();
    assert_eq!(badge.label, "UTC+5:30");
    assert_eq!(badge.tooltip, "Kolkata (UTC+5:30)");

    task.timezone = Some("Invalid/Unknown_City".into());
    let badge = row_timezone_badge(&task, today, &chrono::Utc, &EN).unwrap();
    assert_eq!(badge.label, "Unknown City");
    assert_eq!(badge.tooltip, "Unknown City");
}

#[test]
fn multi_day_range_labels_tones_and_grouping_not_overdue_while_in_range() {
    let today = d(2026, 12, 3);

    // Issue #23 exact case: Dec 1 - Dec 4 on Dec 3 -> NOT overdue.
    let mut in_range = task("In range");
    in_range.due_date = Some(d(2026, 12, 1));
    in_range.end_date = Some(d(2026, 12, 4));
    assert_eq!(
        detail_due_label_for_range("Dec 1 - Dec 4".into(), d(2026, 12, 1), Some(d(2026, 12, 4)), today, &EN),
        "Dec 1 - Dec 4"
    );
    assert_eq!(overdue_due_tone(&in_range, today), DeadlineTone::Muted);
    assert_eq!(
        task_row_due_label_with(&in_range, today, &EN, false, false),
        Some(("Dec 1 - Dec 4".to_owned(), false))
    );

    // Past end date: Dec 1 - Dec 2 on Dec 3 -> 1d overdue; on Dec 5 -> 3d overdue.
    let mut ended = task("Ended range");
    ended.due_date = Some(d(2026, 12, 1));
    ended.end_date = Some(d(2026, 12, 2));
    assert_eq!(
        detail_due_label_for_range("Dec 1 - Dec 2".into(), d(2026, 12, 1), Some(d(2026, 12, 2)), today, &EN),
        "Dec 1 - Dec 2, 1d overdue"
    );
    assert_eq!(
        detail_due_label_for_range("Dec 1 - Dec 2".into(), d(2026, 12, 1), Some(d(2026, 12, 2)), d(2026, 12, 5), &EN),
        "Dec 1 - Dec 2, 3d overdue"
    );
    assert_eq!(overdue_due_tone(&ended, today), DeadlineTone::Error);
    assert_eq!(
        task_row_due_label_with(&ended, today, &EN, false, false),
        Some(("Dec 1 - Dec 2".to_owned(), true))
    );

    // Future range: Dec 6 - Dec 9 on Dec 3 -> 3d left.
    assert_eq!(
        detail_due_label_for_range("Dec 6 - Dec 9".into(), d(2026, 12, 6), Some(d(2026, 12, 9)), today, &EN),
        "Dec 6 - Dec 9, 3d left"
    );

    // Grouping by Date and Next 7 Days places in-range task under Today, NOT Overdue.
    let grouped = grouped_rows_with(&[in_range.clone(), ended.clone()], GroupBy::Date, today, false, false, &EN);
    assert_eq!(shape(&grouped), ["## Overdue 1", "Ended range", "## Today 1", "In range"]);

    let next7 = next_days_rows_with(&[in_range, ended], today, chrono::Weekday::Mon, false, &EN);
    assert_eq!(shape(&next7), ["## Overdue 1", "Ended range", "## Thursday, Today 1", "In range"]);
}

#[test]
fn completed_subtasks_stay_under_open_parent_with_open_only_counts_in_tree_views() {
    // 1. build_rows: completed subtasks stay nested under an open parent, standalone completed
    //    tasks stay in Completed, and open group header counts ONLY open tasks.
    let parent = task("Parent");
    let mut done_child = task("Done child");
    done_child.parent_id = Some(parent.id);
    done_child.completed_at = Some(10);
    let mut done_grandchild = task("Done grandchild");
    done_grandchild.parent_id = Some(done_child.id);
    done_grandchild.completed_at = Some(11);
    let mut open_child = task("Open child");
    open_child.parent_id = Some(parent.id);
    let mut standalone_done = task("Standalone done");
    standalone_done.completed_at = Some(12);

    let rows = build_rows(
        &[parent.clone(), done_child.clone(), done_grandchild, open_child, standalone_done],
        &HashSet::new(),
        &HashSet::new(),
        true,
    );
    assert_eq!(
        shape(&rows),
        [
            "# Tasks 2",
            "Parent",
            "  Done child",
            "    Done grandchild",
            "  Open child",
            "# Completed 1",
            "Standalone done",
        ]
    );

    // Without any standalone completed task or note, no redundant section headers appear.
    let single_group = build_rows(&[parent, done_child], &HashSet::new(), &HashSet::new(), true);
    assert_eq!(shape(&single_group), ["Parent", "  Done child"]);

    // 2. section_rows_in: completed subtasks stay inside their open ancestor's section even if
    //    their own section_id was unset, and section counts count only open tasks.
    let list_id = Uuid::now_v7();
    let sec_a = ListSection { id: Uuid::now_v7(), list_id: Some(list_id), name: "Backlog".into() };
    let mut s_parent = task("Section parent");
    s_parent.list_id = Some(list_id);
    s_parent.section_id = Some(sec_a.id);
    let mut s_done_child = task("Section done child");
    s_done_child.list_id = Some(list_id);
    s_done_child.parent_id = Some(s_parent.id);
    s_done_child.completed_at = Some(20);
    let mut s_done_root = task("Section done root");
    s_done_root.list_id = Some(list_id);
    s_done_root.section_id = Some(sec_a.id);
    s_done_root.completed_at = Some(21);

    let sec_rows = section_rows_in(
        Some(list_id),
        &[s_parent, s_done_child, s_done_root],
        &[sec_a],
        &HashSet::new(),
        &EN,
    );
    assert_eq!(
        shape(&sec_rows),
        [
            "## Backlog 1",
            "Section parent",
            "  Section done child",
            "## Completed 1",
            "Section done root",
        ]
    );

    // 3. project_rows (inline subproject without sections): completed subtasks stay under their
    //    open parent, and Subproject.task_count reflects only open tasks.
    let root_id = Uuid::now_v7();
    let sub_id = Uuid::now_v7();
    let mk_list = |id: Id, name: &str, parent_id: Option<Id>| fern_core::List {
        id,
        name: name.to_owned(),
        color: None,
        open_count: 0,
        icon: None,
        folder: None,
        parent_id,
        kind: Kind::Task,
        in_smart_lists: true,
        archived: false,
        notes: String::new(),
        deadline: None,
        completed_at: None,
    };
    let lists = vec![mk_list(root_id, "Root", None), mk_list(sub_id, "Sub", Some(root_id))];
    let mut sub_parent = task("Sub parent");
    sub_parent.list_id = Some(sub_id);
    let mut sub_done_child = task("Sub done child");
    sub_done_child.list_id = Some(sub_id);
    sub_done_child.parent_id = Some(sub_parent.id);
    sub_done_child.completed_at = Some(30);
    let mut sub_done_root = task("Sub done root");
    sub_done_root.list_id = Some(sub_id);
    sub_done_root.completed_at = Some(31);

    let proj_rows = project_rows(
        root_id,
        &[sub_parent, sub_done_child, sub_done_root],
        &lists,
        &HashMap::new(),
        &HashMap::new(),
        true,
        false,
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &EN,
    );
    assert_eq!(
        shape(&proj_rows),
        [
            "@(1) Sub 1",
            "Sub parent",
            "  Sub done child",
            "## Completed 1",
            "Sub done root",
        ]
    );
}

#[test]
fn mixed_synced_subtrees_preserve_open_descendants_and_flat_views_stay_unchanged() {
    let today = d(2026, 12, 12);

    // Mixed synced subtree: open -> closed -> open stays intact under the open root,
    // with open count = 2 (open_root + open_grandchild).
    let mut open_root = task("Open root");
    open_root.due_date = Some(today);
    let mut closed_mid = task("Closed mid");
    closed_mid.parent_id = Some(open_root.id);
    closed_mid.completed_at = Some(10);
    closed_mid.due_date = Some(today);
    let mut open_grandchild = task("Open grandchild");
    open_grandchild.parent_id = Some(closed_mid.id);
    open_grandchild.due_date = Some(today);

    // Closed root -> open child: open child must NOT be buried inside Completed.
    let mut closed_root = task("Closed root");
    closed_root.completed_at = Some(20);
    let mut open_under_closed_root = task("Open under closed root");
    open_under_closed_root.parent_id = Some(closed_root.id);

    let rows = build_rows(
        &[
            open_root.clone(),
            closed_mid.clone(),
            open_grandchild.clone(),
            closed_root,
            open_under_closed_root,
        ],
        &HashSet::new(),
        &HashSet::new(),
        true,
    );
    assert_eq!(
        shape(&rows),
        [
            "# Tasks 3",
            "Open root",
            "  Closed mid",
            "    Open grandchild",
            "Open under closed root",
            "# Completed 1",
            "Closed root",
        ]
    );

    // Flat views (Next 7 Days and grouped_rows_with) keep completed subtasks in Completed.
    let flat_input = vec![open_root, closed_mid, open_grandchild];
    let next7 = next_days_rows_with(&flat_input, today, chrono::Weekday::Mon, false, &EN);
    assert_eq!(
        shape(&next7),
        [
            "## Saturday, Today 2",
            "Open root",
            "Open grandchild",
            "# Completed 1",
            "Closed mid",
        ]
    );
    let grouped = grouped_rows_with(&flat_input, GroupBy::Date, today, false, false, &EN);
    assert_eq!(
        shape(&grouped),
        [
            "## Today 2",
            "Open root",
            "Open grandchild",
            "## Completed 1",
            "Closed mid",
        ]
    );
}

#[test]
fn plan_task_drop_forbids_nesting_open_task_under_completed_subtask() {
    let parent = task("Parent");
    let mut done_child = task("Done child");
    done_child.parent_id = Some(parent.id);
    done_child.completed_at = Some(10);
    let mut done_grandchild = task("Done grandchild");
    done_grandchild.parent_id = Some(done_child.id);
    done_grandchild.completed_at = Some(11);
    let mut open_child = task("Open child");
    open_child.parent_id = Some(parent.id);
    let solo_open = task("Solo open");

    let rows = build_rows(
        &[
            parent.clone(),
            done_child.clone(),
            done_grandchild.clone(),
            open_child.clone(),
            solo_open.clone(),
        ],
        &HashSet::new(),
        &HashSet::new(),
        true,
    );

    // Dragging an open task right after `done_grandchild` (depth 2) with strong rightward dx
    // must NOT nest under `done_grandchild` or `done_child`; it clamps to depth 1 under `parent`.
    let plan = plan_task_drop(&rows, solo_open.id, done_grandchild.id, true, 80.0, 200.0, 24.0, 20.0, true)
        .expect("drop after done_grandchild should clamp to open ancestor");
    assert_eq!(plan.target_level, 1);
    assert_eq!(plan.new_parent, Some(parent.id));

    // Dragging an open task between `done_child` and `done_grandchild` has min_level=2 > max_level=1 -> rejected.
    assert!(
        plan_task_drop(&rows, solo_open.id, done_child.id, true, 40.0, 120.0, 24.0, 20.0, true).is_none(),
        "must not insert an open task inside a completed subtask's children"
    );

    // Dragging a completed subtask to reorder after `open_child` under `parent` remains allowed.
    let reorder_done = plan_task_drop(&rows, done_child.id, open_child.id, true, 0.0, 44.0, 24.0, 20.0, true)
        .expect("reordering completed subtask under open parent should succeed");
    assert_eq!(reorder_done.target_level, 1);
    assert_eq!(reorder_done.new_parent, Some(parent.id));
}

#[test]
fn priority_choices_use_bars_or_dash_and_unset_buttons_use_a_flag() {
    use icons::IconName;
    let levels = [
        Priority::None,
        Priority::Low,
        Priority::Medium,
        Priority::High,
    ];
    assert_eq!(
        levels.map(priority_icon),
        [
            IconName::PriorityNone,
            IconName::PriorityLow,
            IconName::PriorityMedium,
            IconName::PriorityHigh,
        ]
    );
    assert_eq!(priority_button_icon(Priority::None), IconName::Flag);
    for p in &levels[1..] {
        assert_eq!(priority_button_icon(*p), priority_icon(*p));
    }
}
