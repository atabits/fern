//! A task's right-click menu, as the original's, shared by the task list and the calendar: the
//! Date and Priority rows of icons, then the task's actions. The views decide what the actions
//! that open pickers do; the edits to the task itself are applied here.

use std::cell::Cell;
use std::rc::Rc;

use chrono::{Datelike, Duration, Local, NaiveDate};
use fern_core::{Horizon, Id, Kind, List, Priority, Store, Tag, Task};
use ui::prelude::*;
use ui::{Divider, SubmenuItem, popover};

use crate::i18n::Strings;
use crate::tag_picker::{TagMenuHost, TagSubmenu};
use crate::task_rows;

/// What a choice in the menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// Due in this many days; `None` is "a date of one's own", the date picker.
    Due(Option<i64>),
    /// The original's "Skip the Recurrence" for a repeating task, and "Clear" for a dated one.
    SkipRecurrence,
    /// Completes a repeating task permanently without scheduling a next occurrence.
    CompleteForever,
    ClearDate,
    /// Hard deadline in this many days; `None` opens the task's deadline picker.
    Deadline(Option<i64>),
    ClearDeadline,
    /// Assigns or clears a time horizon bucket (Week, Month, Year, Life).
    SetHorizon(Option<Horizon>),
    Priority(Priority),
    AddSubtask,
    LinkParent,
    UnlinkParent,
    Pin,
    InProgress,
    WontDo,
    Move(Option<Id>),
    /// Start Focus, with the stopwatch or not.
    Focus(bool),
    Duplicate,
    CopyLink,
    OpenInNewWindow,
    /// The original's "Open as Sticky Note".
    StickyNote,
    Convert,
    /// Converts a task (and its subtasks / checklist) into a subproject.
    ConvertToProject,
    Delete,
    /// Brings a trashed task back to its list.
    Restore,
    /// Permanently deletes a trashed task (after confirmation).
    DeleteForever,
    Side(Option<MenuSide>),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuSide {
    Move,
    Focus,
    Deadline,
    Tags,
}

/// The menu's items that the calendar's has not: the original's list menu also has Add Subtask
/// and Pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    List,
    Calendar,
}

/// Tree nesting state of a task, used to gate subtask/parent/note menu items as in the original.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskNesting {
    pub depth: usize,
    pub has_subtasks: bool,
}

impl TaskNesting {
    pub fn of(store: &Store, id: Id) -> Self {
        Self {
            depth: store.task_depth(id).unwrap_or(0),
            has_subtasks: store.subtasks(id).is_ok_and(|s| !s.is_empty()),
        }
    }
}

/// Applies an action that only edits the task; `None` for the ones the view handles.
pub fn apply(store: &Store, task: &Task, action: MenuAction, today: NaiveDate) -> Option<anyhow::Result<()>> {
    let id = task.id;
    Some(match action {
        MenuAction::Due(Some(days)) => store.move_dates(id, today + Duration::days(days)),
        MenuAction::SkipRecurrence => store.skip_recurrence(id),
        MenuAction::CompleteForever => store.complete_forever(id, today),
        MenuAction::ClearDate => store.set_due(id, None, None),
        MenuAction::Deadline(Some(days)) => store.set_deadline(id, Some(today + Duration::days(days))),
        MenuAction::ClearDeadline => store.set_deadline(id, None),
        MenuAction::SetHorizon(horizon) => store.set_horizon(id, horizon),
        MenuAction::Priority(priority) => store.set_priority(id, priority),
        MenuAction::UnlinkParent => store.unlink_parent(id),
        MenuAction::Pin => store.set_pinned(id, task.pinned_at.is_none()),
        MenuAction::InProgress => store.set_in_progress(id, !task.is_in_progress()),
        MenuAction::WontDo => store.set_wont_do(id, !task.is_wont_do()),
        MenuAction::Move(list) => store.set_list(id, list),
        MenuAction::Duplicate => store.duplicate_task(id).map(|_| ()),
        MenuAction::Convert => store.set_kind(id, if task.kind == Kind::Note { Kind::Task } else { Kind::Note }),
        MenuAction::ConvertToProject => store.convert_task_to_project(id).map(|_| ()),
        _ => return None,
    })
}

/// The menu's content (the view places it): 196 px wide with a row every 34 px, as the
/// original's.
#[allow(clippy::too_many_arguments)]
pub fn render<V: TagMenuHost>(
    task: &Task,
    lists: &[List],
    kind: MenuKind,
    nesting: TaskNesting,
    side: Option<MenuSide>,
    tag_menu: &TagSubmenu,
    tags: &[Tag],
    strings: &'static Strings,
    cx: &mut Context<V>,
    act: Act<V>,
) -> AnyElement {
    if task.is_deleted() {
        // As in the original's Trash context menu: only Restore and Delete Forever.
        return popover(cx)
            .w(px(196.))
            .p_1()
            .flex()
            .flex_col()
            .child(
                ListItem::new("task-menu-restore")
                    .height(px(34.))
                    .start_slot(Icon::new(IconName::ArchiveRestore).color(Color::Icon))
                    .child(Label::new(strings.restore))
                    .on_click(on_click(&act, MenuAction::Restore, cx)),
            )
            .child(
                ListItem::new("task-menu-delete-forever")
                    .height(px(34.))
                    .start_slot(Icon::new(IconName::Trash).color(Color::Error))
                    .child(Label::new(strings.delete_forever).color(Color::Error))
                    .on_click(on_click(&act, MenuAction::DeleteForever, cx)),
            )
            .into_any_element();
    }
    let theme = cx.theme().clone();
    let heading = |label: &'static str| div().px_2().pt_1().child(Label::new(label).size(LabelSize::XSmall).color(Color::Muted));
    let icon_button = |id: SharedString, icon: IconName, color: Color, selected: bool| {
        div()
            .id(id)
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |el| el.bg(theme.colors().element_selected))
            .hover(|s| s.bg(theme.colors().element_hover))
            .child(Icon::new(icon).color(color))
    };
    // As the original's: Today, Tomorrow, Next Week, then Skip the Recurrence for a repeating
    // task, Custom (the date popover), and Clear for a dated one; each with its tooltip.
    let dated = task.due_date.is_some();
    let dates = [
        Some((IconName::Sun, strings.today, MenuAction::Due(Some(0)))),
        Some((IconName::Sunrise, strings.tomorrow, MenuAction::Due(Some(1)))),
        Some((IconName::CalendarPlus, strings.next_week, MenuAction::Due(Some(7)))),
        (dated && task.repeat.is_some()).then_some((IconName::SquareArrowRight, strings.skip_recurrence, MenuAction::SkipRecurrence)),
        Some((IconName::CalendarDays, strings.custom_date, MenuAction::Due(None))),
        dated.then_some((IconName::CalendarX, strings.clear, MenuAction::ClearDate)),
    ];
    let date_row = h_flex().px_1().justify_between().children(dates.into_iter().flatten().enumerate().map(|(i, (icon, tip, action))| {
        icon_button(SharedString::from(format!("task-menu-date-{i}")), icon, Color::Icon, false)
            .tooltip(ui::Tooltip::text(tip))
            .on_click(on_click(&act, action, cx))
    }));
    let horizon_section: Option<(AnyElement, AnyElement)> = crate::calendar::horizons_enabled(cx).then(|| {
        let today = Local::now().date_naive();
        let week = Horizon::current_week(today);
        let month = Horizon::current_month(today);
        let year = Horizon::current_year(today);
        let chips = [
            ("week", crate::calendar::format_horizon_badge(week, strings), strings.horizon_this_week, week),
            ("month", crate::calendar::format_horizon_badge(month, strings), strings.horizon_this_month, month),
            ("year", today.year().to_string(), strings.horizon_this_year, year),
            ("life", strings.horizons_life.to_owned(), strings.horizons_life, Horizon::Life),
        ];
        let row = h_flex()
            .px_1()
            .gap(px(3.))
            .children(chips.into_iter().map(|(key, label, tip, horizon)| {
                let selected = task.horizon == Some(horizon);
                div()
                    .id(SharedString::from(format!("task-menu-horizon-{key}")))
                    .debug_selector(move || format!("task-menu-horizon-{key}"))
                    .flex_1()
                    .h(px(24.))
                    .px(px(3.))
                    .rounded(px(5.))
                    .border_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .border_color(if selected {
                        theme.colors().accent.opacity(0.65)
                    } else {
                        theme.colors().border_variant
                    })
                    .bg(if selected {
                        theme.colors().element_selected
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!selected, |el| el.hover(|s| s.bg(theme.colors().element_hover)))
                    .tooltip(ui::Tooltip::text(tip))
                    .on_click(on_click(&act, MenuAction::SetHorizon(Some(horizon)), cx))
                    .child(
                        Label::new(label)
                            .size(LabelSize::XSmall)
                            .color(if selected { Color::Accent } else { Color::Muted })
                            .truncate(),
                    )
            }))
            .when(task.horizon.is_some(), |el| {
                el.child(
                    div()
                        .id("task-menu-horizon-clear")
                        .debug_selector(|| "task-menu-horizon-clear".to_owned())
                        .size(px(24.))
                        .flex_none()
                        .rounded(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.colors().element_hover))
                        .tooltip(ui::Tooltip::text(strings.horizons_clear_horizon))
                        .on_click(on_click(&act, MenuAction::SetHorizon(None), cx))
                        .child(Icon::new(IconName::X).size(IconSize::XSmall).color(Color::Muted)),
                )
            });
        (
            heading(strings.horizons_horizon_label).into_any_element(),
            row.into_any_element(),
        )
    });
    let priority_row = h_flex().px_1().justify_between().children(
        [
            (Priority::High, strings.priority_high),
            (Priority::Medium, strings.priority_medium),
            (Priority::Low, strings.priority_low),
            (Priority::None, strings.priority_none),
        ]
        .map(|(priority, tip)| {
            let color = task_rows::priority_color(priority, &theme).map_or(Color::Muted, Color::Custom);
            icon_button(SharedString::from(format!("task-menu-priority-{}", priority.to_i64())), task_rows::priority_icon(priority), color, task.priority == priority)
                .role(gpui::Role::Button)
                .aria_label(tip)
                .tooltip(ui::Tooltip::text(tip))
                .on_click(on_click(&act, MenuAction::Priority(priority), cx))
        }),
    );
    // While a side menu is open, hovering any other item closes it, as menus do.
    let closes_side = |key: &'static str, el: AnyElement, cx: &mut Context<V>| -> AnyElement {
        match side {
            Some(_) => div().id(SharedString::from(format!("{key}-closes-side"))).on_hover(close_side(&act, cx)).child(el).into_any_element(),
            None => el,
        }
    };
    let item = |key: &'static str, icon: IconName, label: &'static str, action: MenuAction, cx: &mut Context<V>| {
        let el = ListItem::new(key).height(px(34.)).start_slot(Icon::new(icon).color(Color::Icon)).child(Label::new(label)).on_click(on_click(&act, action, cx));
        closes_side(key, el.into_any_element(), cx)
    };
    let pinned = task.pinned_at.is_some();
    let note = task.kind == Kind::Note;
    let can_add_subtask = kind == MenuKind::List && !note;
    let can_convert = note || (task.parent_id.is_none() && !nesting.has_subtasks);
    let project_options = crate::project_picker::active_project_options(lists, None);
    let move_items: Vec<ListItem> = std::iter::once(
        ListItem::new("task-menu-move-inbox")
            .start_slot(Icon::new(IconName::Inbox).size(IconSize::Small).color(if task.list_id.is_none() { Color::Accent } else { Color::Muted }))
            .child(Label::new(strings.inbox).color(if task.list_id.is_none() { Color::Accent } else { Color::Default }))
            .when(task.list_id.is_none(), |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent)))
            .on_click(on_click(&act, MenuAction::Move(None), cx)),
    )
    .chain(project_options.iter().map(|opt| {
        let list = Some(opt.id);
        let current = task.list_id == list;
        ListItem::new(SharedString::from(format!("task-menu-move-{}", opt.id)))
            .child(crate::project_picker::project_option_label(opt, current, false, cx))
            .when(current, |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent)))
            .on_click(on_click(&act, MenuAction::Move(list), cx))
    }))
    .collect();
    let focus_items: Vec<ListItem> = [(false, strings.start_pomo), (true, strings.start_stopwatch)]
        .into_iter()
        .map(|(stopwatch, label)| {
            ListItem::new(SharedString::from(format!("task-menu-focus-{stopwatch}"))).child(Label::new(label)).on_click(on_click(&act, MenuAction::Focus(stopwatch), cx))
        })
        .collect();
    let mut deadline_items: Vec<ListItem> = [
        ("today", strings.today, MenuAction::Deadline(Some(0))),
        ("tomorrow", strings.tomorrow, MenuAction::Deadline(Some(1))),
        ("week", strings.next_week, MenuAction::Deadline(Some(7))),
        ("month", strings.next_month, MenuAction::Deadline(Some(30))),
        ("custom", strings.custom_date, MenuAction::Deadline(None)),
    ]
    .into_iter()
    .map(|(key, label, action)| {
        ListItem::new(SharedString::from(format!("task-menu-deadline-{key}")))
            .child(Label::new(label))
            .on_click(on_click(&act, action, cx))
    })
    .collect();
    if task.deadline.is_some() {
        deadline_items.push(
            ListItem::new("task-menu-deadline-clear")
                .child(Label::new(strings.clear_deadline).color(Color::Muted))
                .on_click(on_click(&act, MenuAction::ClearDeadline, cx)),
        );
    }
    let submenu_bounds = Rc::new(Cell::new(None::<gpui::Bounds<Pixels>>));
    let outside_submenu = submenu_bounds.clone();
    let close = {
        let act = act.clone();
        cx.listener(move |this: &mut V, event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<V>| {
            if !outside_submenu.get().is_some_and(|bounds| bounds.contains(&event.position)) {
                act(this, MenuAction::Close, window, cx);
            }
        })
    };
    let items = v_flex()
        .child(heading(strings.filter_date))
        .child(closes_side("task-menu-dates", date_row.into_any_element(), cx))
        .when_some(horizon_section, |el, (hdr, row)| {
            el.child(hdr)
                .child(closes_side("task-menu-horizons", row, cx))
        })
        .child(heading(strings.filter_priority))
        .child(closes_side("task-menu-priorities", priority_row.into_any_element(), cx))
        .child(div().py_1().child(Divider::horizontal()))
        .when(can_add_subtask, |el| el.child(item("task-menu-subtask", IconName::CornerDownRight, strings.add_subtask_item, MenuAction::AddSubtask, cx)))
        .when(!note, |el| el.child(item("task-menu-parent", IconName::ListTree, strings.link_parent, MenuAction::LinkParent, cx)))
        .when(!note && task.parent_id.is_some(), |el| el.child(item("task-menu-unlink-parent", IconName::X, strings.unlink_parent, MenuAction::UnlinkParent, cx)))
        .when(kind == MenuKind::List, |el| {
            el.child(item(
                "task-menu-pin",
                if pinned { IconName::PinOff } else { IconName::Pin },
                if pinned { strings.unpin } else { strings.pin },
                MenuAction::Pin,
                cx,
            ))
        })
        .when(!note, |el| {
            let active = task.is_in_progress();
            el.child(item(
                "task-menu-in-progress",
                IconName::Hourglass,
                if active { strings.clear_in_progress } else { strings.mark_in_progress },
                MenuAction::InProgress,
                cx,
            ))
        })
        .when(!note && task.repeat.is_some() && !task.is_completed(), |el| {
            el.child(item("task-menu-complete-forever", IconName::SquareCheckBig, strings.complete_forever, MenuAction::CompleteForever, cx))
        })
        .child(item("task-menu-wont-do", IconName::SquareX, strings.mark_wont_do, MenuAction::WontDo, cx))
        .child(
            SubmenuItem::new("task-menu-move", strings.move_to)
                .icon(IconName::Inbox)
                .height(px(34.))
                .open(side == Some(MenuSide::Move))
                .track_bounds(submenu_bounds.clone())
                .on_hover(on_hover(&act, MenuSide::Move, side, cx))
                .items(move_items),
        )
        .when(!note, |el| {
            el.child(
                SubmenuItem::new("task-menu-deadline", strings.deadline)
                    .icon(IconName::Target)
                    .height(px(34.))
                    .open(side == Some(MenuSide::Deadline))
                    .track_bounds(submenu_bounds.clone())
                    .on_hover(on_hover(&act, MenuSide::Deadline, side, cx))
                    .items(deadline_items),
            )
        })
        .child(
            tag_menu.item("task-menu-tags", side == Some(MenuSide::Tags), tags, &task.tags, cx)
                .track_bounds(submenu_bounds.clone())
                .on_hover(on_hover(&act, MenuSide::Tags, side, cx)),
        )
        .child(div().py_1().child(Divider::horizontal()))
        .child(
            SubmenuItem::new("task-menu-focus", strings.start_focus)
                .icon(IconName::CircleDot)
                .height(px(34.))
                .open(side == Some(MenuSide::Focus))
                .track_bounds(submenu_bounds)
                .on_hover(on_hover(&act, MenuSide::Focus, side, cx))
                .items(focus_items),
        )
        .child(div().py_1().child(Divider::horizontal()))
        .child(item("task-menu-duplicate", IconName::Copy, strings.duplicate, MenuAction::Duplicate, cx))
        .child(item("task-menu-link", IconName::Link, strings.copy_link, MenuAction::CopyLink, cx))
        .child(div().py_1().child(Divider::horizontal()))
        .child(div().debug_selector(|| "task-menu-new-window".to_owned()).child(
            item("task-menu-new-window", IconName::SquareArrowOutUpRight, strings.open_in_new_window, MenuAction::OpenInNewWindow, cx),
        ))
        .child(item("task-menu-sticky", IconName::StickyNote, strings.open_sticky_note, MenuAction::StickyNote, cx))
        .when(can_convert, |el| {
            let label = if note { strings.convert_to_task } else { strings.convert_to_note };
            el.child(item("task-menu-convert", IconName::FileText, label, MenuAction::Convert, cx))
        })
        .when(kind == MenuKind::List && !note, |el| {
            el.child(item("task-menu-convert-project", IconName::Folder, strings.convert_to_project, MenuAction::ConvertToProject, cx))
        })
        .child(div().my_1().child(Divider::horizontal()))
        .child(closes_side(
            "task-menu-delete",
            ListItem::new("task-menu-delete")
                .height(px(34.))
                .start_slot(Icon::new(IconName::Trash).color(Color::Error))
                .child(Label::new(strings.delete).color(Color::Error))
                .on_click(on_click(&act, MenuAction::Delete, cx))
                .into_any_element(),
            cx,
        ));
    ui::scrollable_popover("task-context-items", items, None, cx)
        .min_w(px(196.))
        .on_mouse_down_out(close)
        .into_any_element()
}

type Act<V> = Rc<dyn Fn(&mut V, MenuAction, &mut Window, &mut Context<V>)>;

fn on_click<V: 'static>(act: &Act<V>, action: MenuAction, cx: &Context<V>) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static + use<V> {
    let (act, view) = (act.clone(), cx.entity().downgrade());
    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
        view.update(cx, |this, cx| act(this, action, window, cx)).ok();
    }
}

/// Closes the open side menu when the pointer comes onto another item.
fn close_side<V: 'static>(act: &Act<V>, cx: &Context<V>) -> impl Fn(&bool, &mut Window, &mut App) + 'static + use<V> {
    let (act, view) = (act.clone(), cx.entity().downgrade());
    move |hovered: &bool, window: &mut Window, cx: &mut App| {
        if *hovered {
            view.update(cx, |this, cx| act(this, MenuAction::Side(None), window, cx)).ok();
        }
    }
}

fn on_hover<V: 'static>(act: &Act<V>, index: MenuSide, side: Option<MenuSide>, cx: &Context<V>) -> impl Fn(&bool, &mut Window, &mut App) + 'static + use<V> {
    let (act, view) = (act.clone(), cx.entity().downgrade());
    move |hovered: &bool, window: &mut Window, cx: &mut App| {
        if *hovered && side != Some(index) {
            view.update(cx, |this, cx| act(this, MenuAction::Side(Some(index)), window, cx)).ok();
        }
    }
}

/// Places the menu at a point of the window, kept inside it.
pub fn place(position: gpui::Point<Pixels>, menu: AnyElement) -> AnyElement {
    let panel = ui::motion::appear("context-menu", div().relative()
        .child(ui::motion::panel_edge(0., -3.)).child(menu), 0., -3.);
    gpui::deferred(gpui::anchored().position(position).snap_to_window_with_margin(px(8.)).child(panel))
        .with_priority(1)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_apply_to_the_task() -> anyhow::Result<()> {
        let store = Store::open_in_memory()?;
        let today = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        let task = store.add_task("Water the plants")?;
        let reload = |store: &Store| store.task(task.id).unwrap().unwrap();

        apply(&store, &task, MenuAction::Due(Some(7)), today).unwrap()?;
        assert_eq!(reload(&store).due_date, Some(today + Duration::days(7)), "next week");
        let two_pm = chrono::NaiveTime::from_hms_opt(14, 0, 0).unwrap();
        store.set_due(task.id, Some(today), Some(two_pm))?;
        apply(&store, &reload(&store), MenuAction::Due(Some(1)), today).unwrap()?;
        assert_eq!(reload(&store).due_date, Some(today + Duration::days(1)), "tomorrow");
        assert_eq!(reload(&store).due_time, Some(two_pm), "quick reschedule keeps due time");
        apply(&store, &task, MenuAction::Priority(Priority::High), today).unwrap()?;
        assert_eq!(reload(&store).priority, Priority::High);
        apply(&store, &reload(&store), MenuAction::Pin, today).unwrap()?;
        assert!(reload(&store).pinned_at.is_some());
        apply(&store, &reload(&store), MenuAction::InProgress, today).unwrap()?;
        assert!(reload(&store).is_in_progress());
        apply(&store, &reload(&store), MenuAction::InProgress, today).unwrap()?;
        assert!(!reload(&store).is_in_progress());
        apply(&store, &reload(&store), MenuAction::Convert, today).unwrap()?;
        assert_eq!(reload(&store).kind, Kind::Note);
        apply(&store, &reload(&store), MenuAction::Duplicate, today).unwrap()?;
        assert_eq!(store.tasks()?.iter().filter(|t| t.title == "Water the plants").count(), 2);
        assert!(apply(&store, &task, MenuAction::Due(None), today).is_none(), "the date picker is the view's");
        apply(&store, &reload(&store), MenuAction::ClearDate, today).unwrap()?;
        assert_eq!(reload(&store).due_date, None, "Clear");
        assert!(apply(&store, &task, MenuAction::Delete, today).is_none(), "deleting is the view's, with its Undo");

        let parent = store.add_task("Parent")?;
        let child = store.add_subtask(parent.id, "Child")?;
        assert_eq!(child.parent_id, Some(parent.id));
        apply(&store, &child, MenuAction::UnlinkParent, today).unwrap()?;
        assert_eq!(store.task(child.id)?.unwrap().parent_id, None);

        let repeating = store.add_task("Pay rent")?;
        store.set_due(repeating.id, Some(today), None)?;
        store.set_repeat(repeating.id, Some(fern_core::Recurrence::new(fern_core::Frequency::Daily, 1)), today)?;
        let before_count = store.tasks()?.len();
        apply(&store, &store.task(repeating.id)?.unwrap(), MenuAction::CompleteForever, today).unwrap()?;
        let done = store.task(repeating.id)?.unwrap();
        assert!(done.is_completed());
        assert!(done.repeat.is_none());
        assert_eq!(store.tasks()?.len(), before_count, "no next occurrence is spawned");

        let goal = store.add_task("Horizon menu goal")?;
        let week = Horizon::current_week(today);
        apply(&store, &goal, MenuAction::SetHorizon(Some(week)), today).unwrap()?;
        assert_eq!(store.task(goal.id)?.unwrap().horizon, Some(week));
        assert_eq!(store.task(goal.id)?.unwrap().due_date, None);
        apply(&store, &store.task(goal.id)?.unwrap(), MenuAction::SetHorizon(None), today).unwrap()?;
        assert_eq!(store.task(goal.id)?.unwrap().horizon, None);
        Ok(())
    }
}
