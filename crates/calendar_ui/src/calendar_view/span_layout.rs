//! Pure lane-packing layout for continuous multi-day task & event bars across calendar rows
//! (Month view week rows and Week / Multi-Day view all-day strips).

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use fern_core::{Id, Task};

use super::EventBar;

#[derive(Clone)]
pub(super) enum SpanKind<'a> {
    Task(&'a Task),
    Event(EventBar),
}

/// One continuous horizontal bar spanning `start_col..=end_col` (inclusive) within `visible_days`.
#[derive(Clone)]
pub(super) struct SpanningSegment<'a> {
    pub(super) kind: SpanKind<'a>,
    pub(super) lane: usize,
    pub(super) start_col: usize,
    pub(super) end_col: usize,
    /// `visible_days[start_col]` — anchor date for opening cards/popovers on this segment.
    pub(super) start_date: NaiveDate,
    /// True if the underlying item begins before `visible_days[start_col]`.
    pub(super) continues_left: bool,
    /// True if the underlying item ends after `visible_days[end_col]`.
    pub(super) continues_right: bool,
    /// True if `visible_days[start_col]` is the item's true start date (enables Start resize).
    pub(super) is_true_start: bool,
    /// True if `visible_days[end_col]` is the item's true end date (enables End resize).
    pub(super) is_true_end: bool,
}

#[derive(Clone)]
pub(super) enum CellItem<'a> {
    Task(&'a Task),
    Deadline(&'a Task),
    Event(EventBar),
    /// Index into the caller's per-day extras slice (habits, focus records, countdowns).
    Extra(usize),
}

#[derive(Clone)]
pub(super) enum CellSlot<'a> {
    /// Blank lane spacer reserving vertical height under a spanning bar (or gap above a lower item).
    Spacer,
    /// Single-day item painted directly inside this day cell.
    Item(CellItem<'a>),
}

/// Packed lane layout for one horizontal calendar row (`visible_days`).
pub(super) struct RowLayout<'a> {
    /// Visible spanning bars to render on the row overlay.
    pub(super) spanning: Vec<SpanningSegment<'a>>,
    /// Per-column slots in lane order (`0..columns[col].len()`).
    pub(super) columns: Vec<Vec<CellSlot<'a>>>,
    /// Per-column count of hidden items (`> 0` renders `"+N"`).
    pub(super) hidden: Vec<usize>,
    /// Maximum visible lane count across all columns (used by uncapped Week all-day strips).
    pub(super) visible_lanes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct EventKey {
    subscription_id: Id,
    key: String,
    start: NaiveDate,
}

struct PendingSpan<'a> {
    kind: SpanKind<'a>,
    kind_rank: u8,
    start_col: usize,
    end_col: usize,
    true_start: NaiveDate,
    true_end: NaiveDate,
    timed: bool,
    start_time: Option<chrono::NaiveTime>,
    order: usize,
}

/// Packs multi-day spanning tasks/events and single-day items into non-overlapping horizontal lanes.
///
/// - When `max_lanes` is `Some(cap)`, columns that overflow reserve their final slot (`cap - 1`)
///   for a `"+N"` overflow indicator and clip spanning bars cleanly around overflowing columns.
/// - When `max_lanes` is `None` (e.g. Week / Multi-Day all-day strip), all items are visible.
pub(super) fn layout_row<'a>(
    visible_days: &[NaiveDate],
    tasks_per_day: &[Vec<&'a Task>],
    deadlines_per_day: &[&[&'a Task]],
    events_per_day: &[Vec<EventBar>],
    extras_counts: &[usize],
    max_lanes: Option<usize>,
) -> RowLayout<'a> {
    let n = visible_days.len();
    if n == 0 {
        return RowLayout {
            spanning: Vec::new(),
            columns: Vec::new(),
            hidden: Vec::new(),
            visible_lanes: 0,
        };
    }

    let mut pending: Vec<PendingSpan<'a>> = Vec::new();
    let mut covered_tasks: Vec<HashSet<Id>> = vec![HashSet::new(); n];
    let mut covered_events: Vec<HashSet<EventKey>> = vec![HashSet::new(); n];
    let mut seen_span_tasks: HashSet<Id> = HashSet::new();
    let mut seen_span_events: HashSet<EventKey> = HashSet::new();
    let mut order_counter: usize = 0;

    // 1. Collect multi-day tasks (true end > true start) whose primary span intersects this row.
    for col in 0..n {
        let col_date = visible_days[col];
        for &task in &tasks_per_day[col] {
            let Some(start) = task.due_date else { continue };
            let end = task.end_date.unwrap_or(start).max(start);
            if end <= start || col_date < start || col_date > end {
                continue;
            }
            if !seen_span_tasks.insert(task.id) {
                continue;
            }
            // Find the full contiguous column range of visible_days covered by [start, end].
            let mut start_col = col;
            let mut end_col = col;
            while start_col > 0 && visible_days[start_col - 1] >= start {
                start_col -= 1;
            }
            while end_col + 1 < n && visible_days[end_col + 1] <= end {
                end_col += 1;
            }
            for covered in &mut covered_tasks[start_col..=end_col] {
                covered.insert(task.id);
            }
            pending.push(PendingSpan {
                kind: SpanKind::Task(task),
                kind_rank: 0,
                start_col,
                end_col,
                true_start: start,
                true_end: end,
                timed: task.due_time.is_some(),
                start_time: task.due_time,
                order: order_counter,
            });
            order_counter += 1;
        }
    }

    // 2. Collect multi-day events (event.end > event.start) intersecting this row.
    for col in 0..n {
        let col_date = visible_days[col];
        for event in &events_per_day[col] {
            if event.end <= event.start || col_date < event.start || col_date > event.end {
                continue;
            }
            let key = EventKey {
                subscription_id: event.subscription_id,
                key: event.key.clone(),
                start: event.start,
            };
            if !seen_span_events.insert(key.clone()) {
                continue;
            }
            let mut start_col = col;
            let mut end_col = col;
            while start_col > 0 && visible_days[start_col - 1] >= event.start {
                start_col -= 1;
            }
            while end_col + 1 < n && visible_days[end_col + 1] <= event.end {
                end_col += 1;
            }
            for covered in &mut covered_events[start_col..=end_col] {
                covered.insert(key.clone());
            }
            pending.push(PendingSpan {
                kind: SpanKind::Event(event.clone()),
                kind_rank: 1,
                start_col,
                end_col,
                true_start: event.start,
                true_end: event.end,
                timed: event.start_time.is_some(),
                start_time: event.start_time,
                order: order_counter,
            });
            order_counter += 1;
        }
    }

    // 3. Deterministic sort: Tasks before Events, earlier start column first, longer span first.
    pending.sort_by(|a, b| {
        let span_a = a.end_col - a.start_col;
        let span_b = b.end_col - b.start_col;
        a.kind_rank
            .cmp(&b.kind_rank)
            .then_with(|| a.start_col.cmp(&b.start_col))
            .then_with(|| span_b.cmp(&span_a))
            .then_with(|| a.true_start.cmp(&b.true_start))
            .then_with(|| a.timed.cmp(&b.timed))
            .then_with(|| a.start_time.cmp(&b.start_time))
            .then_with(|| a.order.cmp(&b.order))
    });

    // 4. Collect non-spanning single-day items per column before lane assignment so exact
    //    per-column totals and overflow caps are known up front.
    let mut span_count_per_col = vec![0usize; n];
    for seg in &pending {
        for count in &mut span_count_per_col[seg.start_col..=seg.end_col] {
            *count += 1;
        }
    }

    let mut singles_per_col: Vec<Vec<CellItem<'a>>> = Vec::with_capacity(n);
    let mut total_items_per_col = span_count_per_col;

    for col in 0..n {
        let mut items: Vec<CellItem<'a>> = Vec::new();
        for &task in &tasks_per_day[col] {
            if !covered_tasks[col].contains(&task.id) {
                items.push(CellItem::Task(task));
            }
        }
        for &dl in deadlines_per_day[col] {
            items.push(CellItem::Deadline(dl));
        }
        for event in &events_per_day[col] {
            let key = EventKey {
                subscription_id: event.subscription_id,
                key: event.key.clone(),
                start: event.start,
            };
            if !covered_events[col].contains(&key) {
                items.push(CellItem::Event(event.clone()));
            }
        }
        for extra_idx in 0..extras_counts[col] {
            items.push(CellItem::Extra(extra_idx));
        }
        total_items_per_col[col] += items.len();
        singles_per_col.push(items);
    }

    // 5. Pack spanning bars and single-day items into lanes.
    //    When uncapped (`max_lanes == None`), every item is placed in the lowest available lane.
    //    When capped (`max_lanes == Some(cap)`), columns that overflow reserve their final slot
    //    (`cap - 1`) for "+N", and spanning segments split around blocked/overflowing columns so
    //    their unblocked continuations can still pack cleanly into open lower lanes.
    let make_segment = |seg: &PendingSpan<'a>, lane: usize, sub_start: usize, sub_end: usize| {
        let start_date = visible_days[sub_start];
        let end_date = visible_days[sub_end];
        SpanningSegment {
            kind: seg.kind.clone(),
            lane,
            start_col: sub_start,
            end_col: sub_end,
            start_date,
            continues_left: seg.true_start < start_date,
            continues_right: seg.true_end > end_date,
            is_true_start: seg.true_start == start_date,
            is_true_end: seg.true_end == end_date,
        }
    };

    let (visible_spanning, mut single_by_col, visible_span_lanes, rendered_count, visible_cap) =
        match max_lanes {
            None => {
                let mut occupied: Vec<Vec<bool>> = Vec::new();
                let mut visible_spanning: Vec<SpanningSegment<'a>> = Vec::new();
                let mut visible_span_lanes: Vec<HashSet<usize>> = (0..n).map(|_| HashSet::new()).collect();
                let mut rendered_count = vec![0usize; n];
                let mut single_by_col: Vec<HashMap<usize, CellItem<'a>>> =
                    (0..n).map(|_| HashMap::new()).collect();

                for seg in &pending {
                    let lane = occupied
                        .iter()
                        .position(|row| !(seg.start_col..=seg.end_col).any(|c| row[c]))
                        .unwrap_or_else(|| {
                            occupied.push(vec![false; n]);
                            occupied.len() - 1
                        });
                    for c in seg.start_col..=seg.end_col {
                        occupied[lane][c] = true;
                        rendered_count[c] += 1;
                        visible_span_lanes[c].insert(lane);
                    }
                    visible_spanning.push(make_segment(seg, lane, seg.start_col, seg.end_col));
                }

                for (col, items) in singles_per_col.into_iter().enumerate() {
                    for item in items {
                        let lane = occupied
                            .iter()
                            .position(|row| !row[col])
                            .unwrap_or_else(|| {
                                occupied.push(vec![false; n]);
                                occupied.len() - 1
                            });
                        occupied[lane][col] = true;
                        single_by_col[col].insert(lane, item);
                    }
                }

                let total_lanes = occupied.len();
                (
                    visible_spanning,
                    single_by_col,
                    visible_span_lanes,
                    rendered_count,
                    vec![total_lanes; n],
                )
            }
            Some(0) => (
                Vec::new(),
                (0..n).map(|_| HashMap::new()).collect(),
                (0..n).map(|_| HashSet::new()).collect(),
                vec![0usize; n],
                vec![0usize; n],
            ),
            Some(cap) => {
                let mut col_cap: Vec<usize> = (0..n)
                    .map(|col| {
                        if total_items_per_col[col] > cap {
                            cap.saturating_sub(1)
                        } else {
                            cap
                        }
                    })
                    .collect();

                /// Places `seg` into at most ONE lane within this row so a single task/event never
                /// stair-steps between different lanes across adjacent days.
                ///
                /// - If a lane fits the entire `seg.start_col..=seg.end_col`, picks the lowest such lane.
                /// - Otherwise chooses the single lane that maximizes visible columns (breaking ties by
                ///   longest contiguous run, earliest visible start column, then lowest lane) and emits
                ///   every maximal contiguous open run in that lane.
                #[allow(clippy::too_many_arguments)]
                fn place_capped_span<'a>(
                    seg: &PendingSpan<'a>,
                    cap: usize,
                    col_cap: &[usize],
                    occupied: &mut [Vec<bool>],
                    visible_span_lanes: &mut [HashSet<usize>],
                    rendered_count: &mut [usize],
                    visible_spanning: &mut Vec<SpanningSegment<'a>>,
                    make_segment: &dyn Fn(&PendingSpan<'a>, usize, usize, usize) -> SpanningSegment<'a>,
                ) {
                    let range_start = seg.start_col;
                    let range_end = seg.end_col;
                    if range_start > range_end {
                        return;
                    }
                    // Fast path: keep the entire span continuous in the lowest completely open lane.
                    if let Some(lane) = (0..cap).find(|&l| {
                        (range_start..=range_end).all(|c| l < col_cap[c] && !occupied[l][c])
                    }) {
                        for c in range_start..=range_end {
                            occupied[lane][c] = true;
                            rendered_count[c] += 1;
                            visible_span_lanes[c].insert(lane);
                        }
                        visible_spanning.push(make_segment(seg, lane, range_start, range_end));
                        return;
                    }
                    // Otherwise pick the single best lane for this span (never splitting across lanes).
                    // Score key: (total_visible_cols, longest_run, Reverse(first_col), Reverse(lane)).
                    let mut best: Option<(usize, usize, usize, usize)> = None;
                    for (lane, lane_occ) in occupied.iter().enumerate().take(cap) {
                        let mut total_cols = 0usize;
                        let mut longest_run = 0usize;
                        let mut first_col: Option<usize> = None;
                        let mut c = range_start;
                        while c <= range_end {
                            if lane >= col_cap[c] || lane_occ[c] {
                                c += 1;
                                continue;
                            }
                            let run_start = c;
                            if first_col.is_none() {
                                first_col = Some(run_start);
                            }
                            while c < range_end && lane < col_cap[c + 1] && !lane_occ[c + 1] {
                                c += 1;
                            }
                            let run_len = c - run_start + 1;
                            total_cols += run_len;
                            longest_run = longest_run.max(run_len);
                            c += 1;
                        }
                        let Some(first) = first_col else {
                            continue;
                        };
                        let better = match best {
                            None => true,
                            Some((b_total, b_longest, b_first, b_lane)) => {
                                (total_cols, longest_run, std::cmp::Reverse(first), std::cmp::Reverse(lane))
                                    > (b_total, b_longest, std::cmp::Reverse(b_first), std::cmp::Reverse(b_lane))
                            }
                        };
                        if better {
                            best = Some((total_cols, longest_run, first, lane));
                        }
                    }
                    let Some((_, _, _, lane)) = best else {
                        return;
                    };
                    let mut c = range_start;
                    while c <= range_end {
                        if lane >= col_cap[c] || occupied[lane][c] {
                            c += 1;
                            continue;
                        }
                        let sub_start = c;
                        while c < range_end && lane < col_cap[c + 1] && !occupied[lane][c + 1] {
                            c += 1;
                        }
                        let sub_end = c;
                        for col in sub_start..=sub_end {
                            occupied[lane][col] = true;
                            rendered_count[col] += 1;
                            visible_span_lanes[col].insert(lane);
                        }
                        visible_spanning.push(make_segment(seg, lane, sub_start, sub_end));
                        c += 1;
                    }
                }

                loop {
                    let mut occupied = vec![vec![false; n]; cap];
                    let mut visible_spanning: Vec<SpanningSegment<'a>> = Vec::new();
                    let mut visible_span_lanes: Vec<HashSet<usize>> =
                        (0..n).map(|_| HashSet::new()).collect();
                    let mut rendered_count = vec![0usize; n];
                    let mut single_by_col: Vec<HashMap<usize, CellItem<'a>>> =
                        (0..n).map(|_| HashMap::new()).collect();

                    for seg in &pending {
                        place_capped_span(
                            seg,
                            cap,
                            &col_cap,
                            &mut occupied,
                            &mut visible_span_lanes,
                            &mut rendered_count,
                            &mut visible_spanning,
                            &make_segment,
                        );
                    }

                    let mut packed_count = rendered_count.clone();
                    for col in 0..n {
                        for item in &singles_per_col[col] {
                            let Some(lane) = (0..col_cap[col]).find(|&l| !occupied[l][col]) else {
                                break;
                            };
                            occupied[lane][col] = true;
                            packed_count[col] += 1;
                            single_by_col[col].insert(lane, item.clone());
                        }
                    }

                    // If any unclipped column still had to drop an item (e.g. staggered span lanes),
                    // reserve its final slot for "+N" and re-pack cleanly.
                    let mut lowered = false;
                    for col in 0..n {
                        if col_cap[col] == cap && packed_count[col] < total_items_per_col[col] {
                            col_cap[col] = cap.saturating_sub(1);
                            lowered = true;
                        }
                    }
                    if !lowered {
                        break (
                            visible_spanning,
                            single_by_col,
                            visible_span_lanes,
                            rendered_count,
                            col_cap,
                        );
                    }
                }
            }
        };

    // 6. Build per-column cell slot lists and exact "+N" hidden counts.
    let mut rendered_count = rendered_count;
    let mut columns: Vec<Vec<CellSlot<'a>>> = Vec::with_capacity(n);
    let mut hidden: Vec<usize> = vec![0; n];
    let mut max_visible_lane_count = 0usize;

    for col in 0..n {
        let cap = visible_cap[col];
        let mut slots: Vec<CellSlot<'a>> = Vec::with_capacity(cap);
        let mut last_non_empty: Option<usize> = None;
        for lane in 0..cap {
            if visible_span_lanes[col].contains(&lane) {
                slots.push(CellSlot::Spacer);
                last_non_empty = Some(lane);
            } else if let Some(item) = single_by_col[col].remove(&lane) {
                rendered_count[col] += 1;
                slots.push(CellSlot::Item(item));
                last_non_empty = Some(lane);
            } else {
                slots.push(CellSlot::Spacer);
            }
        }
        let col_hidden = total_items_per_col[col].saturating_sub(rendered_count[col]);
        hidden[col] = col_hidden;
        if col_hidden > 0 {
            // Keep all `cap` lanes padded so "+N" sits cleanly in lane `cap` below any spanning bars.
            max_visible_lane_count = max_visible_lane_count.max(slots.len() + 1);
        } else {
            let trimmed_len = last_non_empty.map_or(0, |l| l + 1);
            slots.truncate(trimmed_len);
            max_visible_lane_count = max_visible_lane_count.max(trimmed_len);
        }
        columns.push(slots);
    }

    RowLayout {
        spanning: visible_spanning,
        columns,
        hidden,
        visible_lanes: max_visible_lane_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fern_core::{Store, TaskDraft};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn task(store: &Store, title: &str, start: NaiveDate, end: Option<NaiveDate>) -> Task {
        store
            .create_task(
                TaskDraft {
                    title: title.to_owned(),
                    due_date: Some(start),
                    end_date: end,
                    ..Default::default()
                },
                true,
            )
            .unwrap()
    }

    fn week_from(mon: NaiveDate) -> Vec<NaiveDate> {
        (0..7).map(|i| mon + chrono::Duration::days(i)).collect()
    }

    #[test]
    fn spanning_bar_occupies_single_lane_and_single_day_tasks_pack_around_it() {
        let store = Store::open_in_memory().unwrap();
        // Matches TickTick screenshot 27_ticktick.png:
        // Mon Nov 30: single-day task A -> packs into lane 0 on Mon!
        // Tue Dec 1 .. Sun Dec 6: multi-day task B -> single continuous bar in lane 0 across cols 1..=6!
        // Fri Dec 4: single-day task C -> packs into lane 1 on Fri!
        let days = week_from(d(2026, 11, 30));
        let t_mon = task(&store, "Mon task", d(2026, 11, 30), None);
        let t_span = task(&store, "Multi-day", d(2026, 12, 1), Some(d(2026, 12, 6)));
        let t_fri = task(&store, "Fri task", d(2026, 12, 4), None);

        let tasks_per_day: Vec<Vec<&Task>> = days
            .iter()
            .map(|&day| {
                [&t_mon, &t_span, &t_fri]
                    .into_iter()
                    .filter(|t| t.occurs_on(day))
                    .collect()
            })
            .collect();
        let deadlines = vec![&[][..]; 7];
        let events = vec![Vec::new(); 7];
        let extras = vec![0; 7];

        let layout = layout_row(&days, &tasks_per_day, &deadlines, &events, &extras, Some(5));
        assert_eq!(layout.spanning.len(), 1);
        let seg = &layout.spanning[0];
        assert_eq!((seg.lane, seg.start_col, seg.end_col), (0, 1, 6));
        assert!(!seg.continues_left);
        assert!(!seg.continues_right);
        assert!(seg.is_true_start);
        assert!(seg.is_true_end);

        // Monday has single-day item at lane 0 (no wasted blank lane).
        assert!(matches!(layout.columns[0].as_slice(), [CellSlot::Item(CellItem::Task(t))] if t.id == t_mon.id));
        // Friday has Spacer at lane 0 (for spanning bar) and single-day item at lane 1.
        assert!(matches!(layout.columns[4].as_slice(), [CellSlot::Spacer, CellSlot::Item(CellItem::Task(t))] if t.id == t_fri.id));
        assert_eq!(layout.hidden, vec![0; 7]);
    }

    #[test]
    fn multi_week_span_sets_continuation_edges_and_hidden_weekends() {
        let store = Store::open_in_memory().unwrap();
        // Task runs Fri Dec 4 .. Tue Dec 8.
        let t_wrap = task(&store, "Across weeks", d(2026, 12, 4), Some(d(2026, 12, 8)));
        let week1 = week_from(d(2026, 11, 30));
        let week2 = week_from(d(2026, 12, 7));

        let build = |days: &[NaiveDate]| {
            let tpd: Vec<Vec<&Task>> = days
                .iter()
                .map(|&day| if t_wrap.occurs_on(day) { vec![&t_wrap] } else { vec![] })
                .collect();
            let dl = vec![&[][..]; days.len()];
            let ev = vec![Vec::new(); days.len()];
            let ex = vec![0; days.len()];
            layout_row(days, &tpd, &dl, &ev, &ex, Some(5))
        };

        let l1 = build(&week1);
        assert_eq!(l1.spanning.len(), 1);
        assert_eq!((l1.spanning[0].start_col, l1.spanning[0].end_col), (4, 6));
        assert!(!l1.spanning[0].continues_left);
        assert!(l1.spanning[0].continues_right);
        assert!(l1.spanning[0].is_true_start);
        assert!(!l1.spanning[0].is_true_end);

        let l2 = build(&week2);
        assert_eq!(l2.spanning.len(), 1);
        assert_eq!((l2.spanning[0].start_col, l2.spanning[0].end_col), (0, 1));
        assert!(l2.spanning[0].continues_left);
        assert!(!l2.spanning[0].continues_right);
        assert!(!l2.spanning[0].is_true_start);
        assert!(l2.spanning[0].is_true_end);

        // Hidden weekends (Mon..Fri only in week1): Fri is col 4, still continues_right!
        let weekdays_only = week1[0..5].to_vec();
        let l_wk = build(&weekdays_only);
        assert_eq!(l_wk.spanning.len(), 1);
        assert_eq!((l_wk.spanning[0].start_col, l_wk.spanning[0].end_col), (4, 4));
        assert!(l_wk.spanning[0].continues_right);
        assert!(l_wk.spanning[0].is_true_start);
        assert!(!l_wk.spanning[0].is_true_end);
    }

    #[test]
    fn overflow_clips_spanning_bars_and_counts_hidden_accurately() {
        let store = Store::open_in_memory().unwrap();
        let days = week_from(d(2026, 12, 7));
        // 3 spanning tasks on Mon..Wed + 1 extra single-day task on Tue; cap = 3 lanes!
        // On Mon & Wed: 3 items <= cap 3 -> all 3 spanning bars visible, hidden = 0.
        // On Tue: 4 items > cap 3 -> visible_cap = 2 (lanes 0, 1); lane 2 spanning bar splits around Tue; hidden = 2!
        let s1 = task(&store, "S1", d(2026, 12, 7), Some(d(2026, 12, 9)));
        let s2 = task(&store, "S2", d(2026, 12, 7), Some(d(2026, 12, 9)));
        let s3 = task(&store, "S3", d(2026, 12, 7), Some(d(2026, 12, 9)));
        let t_tue = task(&store, "Tue extra", d(2026, 12, 8), None);

        let all = [&s1, &s2, &s3, &t_tue];
        let tpd: Vec<Vec<&Task>> = days
            .iter()
            .map(|&day| all.iter().copied().filter(|t| t.occurs_on(day)).collect())
            .collect();
        let dl = vec![&[][..]; 7];
        let ev = vec![Vec::new(); 7];
        let ex = vec![0; 7];

        let layout = layout_row(&days, &tpd, &dl, &ev, &ex, Some(3));
        assert_eq!(layout.hidden[0], 0);
        assert_eq!(layout.hidden[1], 2, "Tue hides S3 (lane 2) and Tue extra (lane 3)");
        assert_eq!(layout.hidden[2], 0);
        // S3 at lane 2 splits into Mon (col 0..=0) and Wed (col 2..=2).
        let lane2: Vec<(usize, usize)> = layout
            .spanning
            .iter()
            .filter(|s| s.lane == 2)
            .map(|s| (s.start_col, s.end_col))
            .collect();
        assert_eq!(lane2, vec![(0, 0), (2, 2)]);
        // Tue has exactly 2 visible lane slots (lanes 0 & 1) before "+2".
        assert_eq!(layout.columns[1].len(), 2);
    }

    #[test]
    fn overflowing_start_day_still_packs_continuation_into_open_lanes_on_later_days() {
        let store = Store::open_in_memory().unwrap();
        let days = week_from(d(2026, 12, 7));
        // S1..S3 span Mon..Tue (filling lanes 0..2); S4 spans Tue..Fri while Wed..Fri are empty.
        // With cap = 3:
        // - Mon has 3 items <= 3 -> S1..S3 visible, hidden = 0.
        // - Tue has 4 items > 3 -> S1, S2 visible + "+2" (S3, S4 hidden on Tue).
        // - Wed..Fri only have S4 -> S4 MUST pack into lane 0 continuously across Wed..Fri with hidden = 0!
        let s1 = task(&store, "S1", d(2026, 12, 7), Some(d(2026, 12, 8)));
        let s2 = task(&store, "S2", d(2026, 12, 7), Some(d(2026, 12, 8)));
        let s3 = task(&store, "S3", d(2026, 12, 7), Some(d(2026, 12, 8)));
        let s4 = task(&store, "S4", d(2026, 12, 8), Some(d(2026, 12, 11)));

        let all = [&s1, &s2, &s3, &s4];
        let tpd: Vec<Vec<&Task>> = days
            .iter()
            .map(|&day| all.iter().copied().filter(|t| t.occurs_on(day)).collect())
            .collect();
        let dl = vec![&[][..]; 7];
        let ev = vec![Vec::new(); 7];
        let ex = vec![0; 7];

        let layout = layout_row(&days, &tpd, &dl, &ev, &ex, Some(3));
        assert_eq!(layout.hidden, vec![0, 2, 0, 0, 0, 0, 0]);
        let s4_segs: Vec<&SpanningSegment<'_>> = layout
            .spanning
            .iter()
            .filter(|seg| matches!(seg.kind, SpanKind::Task(t) if t.id == s4.id))
            .collect();
        assert_eq!(s4_segs.len(), 1, "S4 must remain a single continuous bar across Wed..Fri");
        assert_eq!((s4_segs[0].lane, s4_segs[0].start_col, s4_segs[0].end_col), (0, 2, 4));
        assert!(s4_segs[0].continues_left, "S4 started on Tue before Wed");
        assert!(!s4_segs[0].continues_right);
        assert!(!s4_segs[0].is_true_start);
        assert!(s4_segs[0].is_true_end);
        // Wed..Fri must not have empty blank spacers above S4.
        assert_eq!(layout.columns[2].len(), 1);
        assert_eq!(layout.columns[3].len(), 1);
        assert_eq!(layout.columns[4].len(), 1);
    }

    #[test]
    fn capped_spanning_bar_never_stair_steps_across_lanes() {
        let store = Store::open_in_memory().unwrap();
        let days = week_from(d(2026, 11, 30));
        // Reproduces Week 1 at cap = 2:
        // - Ended: Mon..Wed (lane 0)
        // - Active: Wed..Sat
        // - Wrap: Thu..Sun
        // - Sat single: Sat (causes Sat to overflow -> col_cap[Sat] = 1)
        // Each spanning task MUST occupy at most one lane in the week (no stair-stepping!).
        let ended = task(&store, "Ended", d(2026, 11, 30), Some(d(2026, 12, 2)));
        let active = task(&store, "Active", d(2026, 12, 2), Some(d(2026, 12, 5)));
        let wrap = task(&store, "Wrap", d(2026, 12, 3), Some(d(2026, 12, 6)));
        let sat_single = task(&store, "Sat single", d(2026, 12, 5), None);

        let all = [&ended, &active, &wrap, &sat_single];
        let tpd: Vec<Vec<&Task>> = days
            .iter()
            .map(|&day| all.iter().copied().filter(|t| t.occurs_on(day)).collect())
            .collect();
        let dl = vec![&[][..]; 7];
        let ev = vec![Vec::new(); 7];
        let ex = vec![0; 7];

        let layout = layout_row(&days, &tpd, &dl, &ev, &ex, Some(2));
        for target in [&ended, &active, &wrap] {
            let lanes: HashSet<usize> = layout
                .spanning
                .iter()
                .filter(|seg| matches!(seg.kind, SpanKind::Task(t) if t.id == target.id))
                .map(|seg| seg.lane)
                .collect();
            assert!(
                lanes.len() <= 1,
                "task {} must never stair-step across multiple lanes: {lanes:?}",
                target.title
            );
        }
        let active_segs: Vec<(usize, usize, usize)> = layout
            .spanning
            .iter()
            .filter(|seg| matches!(seg.kind, SpanKind::Task(t) if t.id == active.id))
            .map(|seg| (seg.lane, seg.start_col, seg.end_col))
            .collect();
        assert_eq!(active_segs, vec![(1, 2, 4)], "Active renders continuously on Wed..Fri in lane 1");
        let wrap_segs: Vec<(usize, usize, usize)> = layout
            .spanning
            .iter()
            .filter(|seg| matches!(seg.kind, SpanKind::Task(t) if t.id == wrap.id))
            .map(|seg| (seg.lane, seg.start_col, seg.end_col))
            .collect();
        assert_eq!(wrap_segs, vec![(0, 3, 6)], "Wrap spans continuously across Thu..Sun in lane 0");
        assert_eq!(layout.hidden, vec![0, 0, 0, 0, 0, 2, 0]);
    }
}
