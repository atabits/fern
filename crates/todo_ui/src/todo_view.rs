use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fern_core::{ColorBy, Id, Kind, List, ListFolder, Priority, Store, Tag, Task, View, ViewCounts};
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone as _};
use gpui::{ElementId, Entity, FocusHandle, Focusable, FontWeight, ListState, MouseButton, Pixels, Point};
use ui::prelude::*;

use crate::drag::{
    DraggedColumn, DraggedFilter, DraggedList, DraggedParentTag,
    DraggedSidebarSection, DraggedSmartList, DraggedTag, DraggedTask, ResizeEdge, ResizedTask,
};
use ui::{HorizontalScrollbar, Placement, PopoverAttachment, SubmenuItem, popover};

use crate::actions::{DismissTransient, SelectAllTasks, ToggleInProgress};
use crate::i18n::{self, CurrentLocale, Strings};
use crate::list_dialog::{FolderDialog, ListDialog};
use crate::tag_dialog::{MergeDialog, TagDialog};
use crate::lists_panel;
use crate::resize::Panel;
use crate::task_detail::{OpenTask, StartFocus, TaskDetail, TaskTextEdited, TaskTextField, TaskUpdated};
use crate::task_menu;
use desktop_common::window_requests::FocusedTarget;
use crate::task_rows::{self, ClosedRange, DropTarget, GroupBy, Row, Section, SortBy};
use crate::text_input::{Cancelled, Changed, Mode, MultiLinePasted, Submitted, TextInput};

/// The details' width by default and the narrowest its edge drags to; the task list keeps at
/// least `LIST_MIN_WIDTH`, which also bounds how wide the details get.
const DETAIL_WIDTH: f32 = 419.;
const DETAIL_MIN_WIDTH: f32 = 340.;
const LIST_MIN_WIDTH: f32 = 360.;
const ROW_HEIGHT: f32 = 40.;
/// Below this width the window is narrow, for View Options' Task Detail Layout.
const NARROW_WINDOW: f32 = 1200.;
/// Horizontal inset of the list pane's cards and rows (quick-add field, task rows, filter bar).
const LIST_COLUMN_INSET: f32 = 20.;
/// Header horizontal padding: `LIST_COLUMN_INSET - 4` so the 18 px icon inside a 26 px `IconButton`
/// aligns flush with `LIST_COLUMN_INSET` on both left and right edges.
const HEADER_INSET: f32 = LIST_COLUMN_INSET - 4.;
/// Space left of the checkbox/note icon for the subtask chevron (also sets quick-add's leading
/// icon inset so the `+` icon and row markers share one vertical axis).
const GUTTER: f32 = 16.;
/// Horizontal gap between a leading 16 px icon (quick-add `+`, task checkbox, note icon) and text.
const ROW_ICON_GAP: f32 = 10.;
const INDENT: f32 = 24.;
/// Left padding before a root kanban card's checkbox (chevron sits inside this gutter).
const KANBAN_GUTTER: f32 = 16.;


impl gpui::EventEmitter<StartFocus> for TodoView {}

pub struct OpenInNewWindow(pub View);
impl gpui::EventEmitter<OpenInNewWindow> for TodoView {}

/// Emitted when the user opens a habit from Today / Next 7 Days.
pub struct OpenHabit(pub Id);

impl gpui::EventEmitter<OpenHabit> for TodoView {}

/// Emitted when the user starts a focus session directly from a habit row in Today / Next 7 Days.
pub struct StartHabitFocus {
    pub habit_id: Id,
    pub title: String,
    pub stopwatch: bool,
}

impl gpui::EventEmitter<StartHabitFocus> for TodoView {}

mod actions;
mod batch;
#[cfg(debug_assertions)]
mod dev_state;
mod dialogs;
mod filters;
mod focused;
mod kanban;
mod kanban_cards;
mod kanban_dnd;
mod layout_settings;
use layout_settings::CompletedDisplay;
mod list_motion;
mod list_render;
mod menus;
mod panel_dnd;
mod panel_dnd_moves;
mod project_tabs;
pub use project_tabs::{MoveTab, TabTransfer, TaskDraftSnapshot, WindowTabs};
mod quick_add;
mod quick_add_popovers;
mod reload;
mod timeline;
mod today_widgets;
#[cfg(all(test, debug_assertions))]
mod tests;

use batch::BatchMenu;
use filters::FilterEdit;
use kanban::{BoardCard, KanbanColRows};
use list_render::{ListEntry, RowsCacheKey, chevron};
use menus::{ClosedMenu, ListMenuTarget, SortMenu};
use panel_dnd::{DragExpandTarget, PanelDragState};
use quick_add::AddDraft;

/// The saved task stays in its original group briefly while its checkbox settles.
/// Only presentation is held; the store and the details already have the committed state.
struct CompletingTask {
    before: Task,
    index: usize,
    view: View,
    undo: crate::undo::UndoAction,
    _timer: gpui::Task<()>,
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ConfirmDeleteTarget {
    List(Id, String),
    ListWithChildren(Id, String, usize),
    Tag(String),
    Filter(Id, String),
    Section(Id, String),
    Template(Id, String),
    PurgeTask(Id, String),
    BatchPurge(usize),
}

struct KanbanState {
    pub enabled: bool,
    pub cache: RefCell<Option<(kanban::KanbanCacheKey, Rc<Vec<kanban::BoardCol>>)>>,
    pub column_add: Option<(String, DropTarget, Entity<TextInput>)>,
    pub column_menu: Option<(Id, bool)>,
    pub column_size: u8,
    pub column_color: bool,
    pub quick_add: bool,
    pub workflow: bool,
    pub quick_adds: HashMap<String, (DropTarget, Entity<TextInput>)>,
    pub quick_add_subs: HashMap<String, gpui::Subscription>,
    pub col_scrolls: HashMap<String, gpui::ScrollHandle>,
    pub section_colors: HashMap<Id, String>,
    // Per-board choices are device-local. Drag reveals last only until we leave the board.
    folds_view: Option<String>,
    folded_tasks: HashSet<Id>,
    revealed: HashSet<Id>,
    pub folded_sub: HashSet<String>,
    pub scroll: gpui::ScrollHandle,
    pub pan: Option<(Pixels, Pixels)>,
    pub row_bounds: Rc<RefCell<HashMap<Id, gpui::Bounds<Pixels>>>>,
    pub col_bounds: Rc<RefCell<HashMap<String, gpui::Bounds<Pixels>>>>,
    pub drag_rows: Vec<KanbanColRows>,
    pub hover_col: Option<String>,
}

struct TimelineState {
    pub enabled: bool,
    pub scroll: gpui::ScrollHandle,
    pub cache: RefCell<Option<(timeline::TimelineCacheKey, Rc<timeline::TimelineCacheData>)>>,
    pub from: NaiveDate,
    pub scale: usize,
    pub scale_menu_open: bool,
    pub arrange_open: bool,
    pub secondary_tz: Option<String>,
    pub tz_menu: bool,
    pub tz_input: Entity<TextInput>,
    pub color_by: ColorBy,
    pub show_weekends: bool,
    pub modern: bool,
    pub folded: HashSet<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AddSide {
    Lists,
    Tags,
}

struct QuickAddState {
    pub input: Entity<TextInput>,
    pub due: Option<(NaiveDate, Option<chrono::NaiveTime>)>,
    pub deadline: Option<NaiveDate>,
    pub horizon: Option<fern_core::Horizon>,
    pub repeat: bool,
    pub templates_open: bool,
    pub menu_open: bool,
    pub side: Option<AddSide>,
    pub draft: AddDraft,
    pub input_box_open: bool,
    pub date_month: Option<NaiveDate>,
    pub range: Option<crate::due_picker::DueDraft>,
    pub date_row: Option<u8>,
    pub attachment_error: Option<String>,
    pub batch_add_pending: Option<Vec<String>>,
    pub submitting_task: bool,
}

struct PanelDndState {
    pub lists_scroll: gpui::ScrollHandle,
    pub lists_rows: Rc<RefCell<Vec<lists_panel::PanelChild>>>,
    pub lists_index: lists_panel::ListsPanelIndex,
    pub lists_index_dirty: bool,
    pub panel_drag: Option<PanelDragState>,
    pub drag_expand: Option<(DragExpandTarget, gpui::Task<()>)>,
    pub task_drag_origin: Option<(Id, Pixels)>,
    pub task_drop: Option<task_rows::TaskDropPlan>,
}

struct OverlayState {
    pub list_dialog: Option<Entity<ListDialog>>,
    pub folder_dialog: Option<Entity<FolderDialog>>,
    pub tag_dialog: Option<Entity<TagDialog>>,
    pub merge_dialog: Option<Entity<MergeDialog>>,
    pub filter_edit: Option<FilterEdit>,
    pub list_menu: Option<(ListMenuTarget, Point<Pixels>)>,
    pub habit_menu: Option<(Id, gpui::Point<Pixels>)>,
    pub header_menu_open: bool,
    pub confirm_empty_trash: bool,
    pub confirm_delete: Option<ConfirmDeleteTarget>,
    pub closed_menu: Option<ClosedMenu>,
    pub sort_menu: Option<Option<SortMenu>>,
    pub sort_menu_focus: FocusHandle,
    pub sort_menu_return_focus: Option<FocusHandle>,
    pub view_options: Option<bool>,
    pub section_menu: Option<Id>,
    pub postpone_menu: bool,
    pub context_menu: Option<(Task, gpui::Point<Pixels>, task_menu::TaskNesting)>,
    pub context_side: Option<task_menu::MenuSide>,
    pub tag_menu: crate::tag_picker::TagSubmenu,
}

pub struct TodoView {
    window_handle: gpui::AnyWindowHandle,
    focused: Option<FocusedTarget>,
    target_unavailable: bool,
    store: Rc<Store>,
    view: View,
    tasks: Vec<Task>,
    completing: HashMap<Id, CompletingTask>,
    counts: ViewCounts,
    completion_changed: bool,
    completed_day: Option<NaiveDate>,
    lists: Vec<List>,
    tags: Vec<Tag>,
    show_lists: bool,
    lists_width: f32,
    local_layout: Option<layout_settings::WindowLayout>,
    detail_width: f32,
    narrow_viewport: bool,
    compact_viewport: bool,
    resizing: Option<Panel>,
    save_widths: Option<gpui::Task<()>>,
    collapsed_tasks: HashSet<Id>,
    collapsed_sections: HashSet<Section>,
    collapsed_days: HashSet<task_rows::CollapseKey>,
    list_focus: FocusHandle,
    list_state: ListState,
    list_entries: Vec<ListEntry>,
    list_entry_ctx: Vec<list_render::EntryContext>,
    list_rows: Rc<Vec<Row>>,
    rows_version: u64,
    cached_rows: RefCell<Option<(RowsCacheKey, Rc<Vec<Row>>)>>,
    synced_list_key: Option<(RowsCacheKey, bool, bool, Option<Id>)>,
    list_motion: list_motion::ListMotion,
    list_entry_bounds: Rc<RefCell<HashMap<usize, gpui::Bounds<Pixels>>>>,
    list_colors: HashMap<Id, Hsla>,
    archived_list_ids: HashSet<Id>,
    tag_colors: Rc<HashMap<String, Hsla>>,
    tag_colors_ci: HashMap<String, Hsla>,
    folders: Vec<ListFolder>,
    collapsed_folders: HashSet<Id>,
    archived_open: bool,
    collapsed_tags: HashSet<String>,
    tags_collapsed: bool,
    search_input: Entity<TextInput>,
    projects: project_tabs::ProjectNav,
    closed_range: ClosedRange,
    closed_lists: Option<Vec<Option<Id>>>,
    show_details: bool,
    show_completed: bool,
    project_completed: Option<CompletedDisplay>,
    manual_task_ranks: HashMap<Id, usize>,
    sort_descending: bool,
    hide_new_section: bool,
    sort_by: SortBy,
    group_by: GroupBy,
    sections: Vec<fern_core::ListSection>,
    all_sections: HashMap<Option<Id>, Vec<fern_core::ListSection>>,
    project_progress: HashMap<Id, fern_core::things::ProjectProgress>,
    active_inline_project: Option<Id>,
    new_section: Option<Entity<TextInput>>,
    new_section_index: Option<usize>,
    suggestions_open: Option<bool>,
    cached_suggestions: fern_core::suggest::Suggestions,
    section_rename: Option<(Id, Entity<TextInput>)>,
    title_edit: Option<(Box<Task>, Entity<TextInput>, gpui::Subscription)>,
    undo: Option<(crate::undo::UndoAction, String, gpui::Task<()>)>,
    redo: Option<(crate::undo::UndoAction, String)>,
    filters: Vec<(fern_core::SmartFilter, usize)>,
    preferences: fern_core::Preferences,
    mini_expanded: bool,
    mini_month: NaiveDate,
    busy_days: HashSet<NaiveDate>,
    today_habits: Rc<Vec<(fern_core::Habit, bool, f64)>>,
    today_countdowns: Vec<fern_core::Countdown>,
    subtask_progress: HashMap<Id, task_rows::SubtaskProgress>,
    cached_templates: Vec<fern_core::Template>,
    summary: Entity<crate::summary_view::SummaryView>,
    list_activity: Option<Vec<(fern_core::Activity, Id, String)>>,
    detail: Entity<TaskDetail>,
    card_detail: Entity<TaskDetail>,
    card_focus: FocusHandle,
    card: Option<Id>,
    selected: Option<Id>,
    multi_selected: HashSet<Id>,
    selection_anchor: Option<Id>,
    batch_menu: Option<BatchMenu>,
    error: Option<String>,
    load_error: Option<String>,
    loaded_view: Option<View>,
    pending_reload: Option<gpui::Task<()>>,
    pending_complete: HashSet<Id>,
    kanban: KanbanState,
    timeline: TimelineState,
    quick_add: QuickAddState,
    panel_dnd: PanelDndState,
    overlays: OverlayState,
    refresh: crate::data_version::ViewRefreshState,
}

impl TodoView {
    pub fn new(store: Rc<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::for_workspace(store, window, true, cx)
    }

    pub fn new_inactive(store: Rc<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_active(store, window, false, true, None, cx)
    }

    pub fn for_workspace(
        store: Rc<Store>,
        window: &mut Window,
        restore_session: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_with_active(store, window, true, restore_session, None, cx)
    }

    pub fn restored_workspace(
        store: Rc<Store>,
        window: &mut Window,
        saves_fallback: bool,
        tabs: &WindowTabs,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_with_active(store, window, true, saves_fallback, Some(tabs), cx)
    }

    fn new_with_active(
        store: Rc<Store>,
        window: &mut Window,
        initial_active: bool,
        restore_session: bool,
        tabs: Option<&WindowTabs>,
        cx: &mut Context<Self>,
    ) -> Self {
        let strings = i18n::t(cx);
        let summary = cx.new(|cx| crate::summary_view::SummaryView::new(store.clone(), cx));
        let mini_expanded = store.setting("mini_expanded").ok().flatten().as_deref() == Some("1");
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.add_task, cx).intercept_multiline_paste());
        cx.subscribe_in(&input, window, |this, _, Submitted(text), window, cx| this.submit_new_task(text, window, cx))
            .detach();
        cx.subscribe(&input, |this, _, MultiLinePasted(lines), cx| {
            this.quick_add.batch_add_pending = Some(lines.clone());
            cx.notify();
        })
        .detach();
        // As the user types, the recognized date, tags and list are highlighted and the date is
        // shown at the end of the field, as in the original.
        cx.subscribe(&input, |this, _, _: &Changed, cx| {
            this.update_quick_add_hint(cx);
            this.track_tab_input(cx);
        }).detach();
        if initial_active {
            window.focus(&input.focus_handle(cx), cx);
        }
        // Escape in the quick-add field hands the keyboard to the list.
        cx.subscribe_in(&input, window, |this, _, _: &Cancelled, window, cx| {
            if !this.dismiss_transient(window, cx) {
                window.focus(&this.list_focus, cx);
            }
        })
        .detach();

        let search_input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.search_placeholder, cx));
        cx.subscribe(&search_input, |this, input, _: &Changed, cx| {
            let query = input.read(cx).text().to_owned();
            this.update_search_query(query, cx);
        })
        .detach();
        let timeline_tz_input = cx.new(|cx| TextInput::new(Mode::SingleLine, "", cx).without_cancel());
        cx.subscribe(&timeline_tz_input, |_, _, _: &Changed, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_tab_drag(window, cx);
            }
        }).detach();
        cx.observe_window_bounds(window, |this, window, cx| this.sync_viewport(window, cx))
            .detach();

        // A change made in a sticky note or another view shows here without re-broadcasting DataVersion.
        cx.observe_global::<crate::data_version::DataVersion>(|this, cx| {
            if this.refresh.observe_pending(cx.entity_id(), cx) {
                this.reload_external(cx);
            }
        })
        .detach();

        // Placeholders live inside the inputs, so they are updated when the language changes.
        cx.observe_global::<CurrentLocale>(|this, cx| {
            let strings = i18n::t(cx);
            this.sync_input_placeholder(cx);
            this.project_locale_changed(strings, cx);
            this.search_input.update(cx, |input, cx| input.set_placeholder(strings.search_placeholder, cx));
            for (_, input) in this.kanban.quick_adds.values() {
                input.update(cx, |input, cx| input.set_placeholder(strings.add_task, cx));
            }
        })
        .detach();

        cx.observe_keystrokes(|this, event, window, cx| {
            if event.keystroke.key == "escape" {
                let cancelled = this.cancel_tab_drag(window, cx) || this.cancel_panel_drag(window, cx) || this.cancel_task_drag(window, cx);
                if cancelled {
                    cx.notify();
                }
            }
        })
        .detach();

        let detail = cx.new(|cx| TaskDetail::new(store.clone(), window, cx));
        cx.subscribe(&detail, |this, _, _: &TaskUpdated, cx| this.reload(cx)).detach();
        cx.subscribe(&detail, |this, _, edit: &TaskTextEdited, cx| {
            this.apply_task_text_edit(edit, cx);
        })
        .detach();
        cx.subscribe(&detail, |this, _, _: &crate::task_detail::TaskTextFlushed, cx| {
            if this.sort_by == SortBy::Title || matches!(this.view, View::Search(_) | View::Filter(_)) {
                this.reload_inner(false, false, cx);
            }
        })
        .detach();
        cx.subscribe(&detail, |this, _, OpenTask(id), cx| {
            if matches!(this.focused, Some(FocusedTarget::Task(_))) {
                FocusedTarget::Task(*id).open(cx);
            } else {
                this.select(*id, cx);
            }
        }).detach();
        cx.subscribe(&detail, |_, _, StartFocus(id, title, stopwatch), cx| cx.emit(StartFocus(*id, title.clone(), *stopwatch))).detach();
        cx.subscribe(&detail, |this, _, crate::task_detail::Undoable(action, label), cx| {
            this.offer_undo(action.clone(), label.clone(), cx);
        })
        .detach();
        cx.subscribe(&detail, |this, _, crate::task_detail::RequestDeleteForever(id), cx| {
            this.request_purge_task(*id, cx);
        })
        .detach();

        let card_detail = cx.new(|cx| {
            let mut detail = TaskDetail::new(store.clone(), window, cx);
            detail.set_card(false);
            detail
        });
        cx.subscribe(&card_detail, |this, _, _: &TaskUpdated, cx| this.card_updated(cx)).detach();
        cx.subscribe(&card_detail, |this, _, edit: &TaskTextEdited, cx| {
            this.apply_task_text_edit(edit, cx);
        })
        .detach();
        cx.subscribe(&card_detail, |this, _, _: &crate::task_detail::TaskTextFlushed, cx| {
            if this.sort_by == SortBy::Title || matches!(this.view, View::Search(_) | View::Filter(_)) {
                this.reload_inner(false, false, cx);
            }
        })
        .detach();
        // A subtask or parent clicked in the card opens in the card.
        cx.subscribe(&card_detail, |this, _, OpenTask(id), cx| this.open_card(*id, cx)).detach();
        cx.subscribe(&card_detail, |_, _, StartFocus(id, title, stopwatch), cx| cx.emit(StartFocus(*id, title.clone(), *stopwatch))).detach();
        cx.subscribe(&card_detail, |this, _, crate::task_detail::Undoable(action, label), cx| {
            this.offer_undo(action.clone(), label.clone(), cx);
        })
        .detach();
        cx.subscribe(&card_detail, |this, _, crate::task_detail::RequestDeleteForever(id), cx| {
            this.request_purge_task(*id, cx);
        })
        .detach();

        let width = |key: &str, default: f32| store.setting(key).ok().flatten().and_then(|value| value.parse().ok()).unwrap_or(default);
        let lists_width = width("lists_width", lists_panel::WIDTH).clamp(lists_panel::MIN_WIDTH, lists_panel::MAX_WIDTH);
        let detail_width = width("detail_width", DETAIL_WIDTH).max(DETAIL_MIN_WIDTH);
        let narrow_viewport = window.viewport_size().width < px(NARROW_WINDOW);
        let window_handle = window.window_handle();
        let projects = Self::new_project_nav(&store, window, restore_session, cx);
        let mut this = Self {
            window_handle,
            focused: None,
            target_unavailable: false,
            projects,
            local_layout: (!restore_session).then(|| Self::initial_layout(&store)),
            store,
            view: View::Inbox,
            tasks: Vec::new(),
            completing: HashMap::new(),
            counts: ViewCounts::default(),
            completion_changed: false,
            completed_day: None,
            lists: Vec::new(),
            tags: Vec::new(),
            show_lists: true,
            lists_width,
            detail_width,
            narrow_viewport,
            compact_viewport: window.viewport_size().width < px(desktop_common::window_state::MIN_WIDTH),
            resizing: None,
            save_widths: None,
            collapsed_tasks: HashSet::new(),
            // As in TickTick, completed tasks sit collapsed at the bottom of the list.
            collapsed_sections: HashSet::from([Section::Completed]),
            collapsed_days: HashSet::new(),
            list_focus: cx.focus_handle(),
            list_state: Self::new_list_state(),
            list_entries: Vec::new(),
            list_entry_ctx: Vec::new(),
            list_rows: Rc::new(Vec::new()),
            rows_version: 0,
            cached_rows: RefCell::new(None),
            synced_list_key: None,
            list_motion: list_motion::ListMotion::default(),
            list_entry_bounds: Rc::new(RefCell::new(HashMap::new())),
            list_colors: HashMap::new(),
            archived_list_ids: HashSet::new(),
            tag_colors: Rc::new(HashMap::new()),
            tag_colors_ci: HashMap::new(),
            folders: Vec::new(),
            collapsed_folders: HashSet::new(),
            archived_open: false,
            collapsed_tags: HashSet::new(),
            tags_collapsed: false,
            search_input,
            closed_range: ClosedRange::All,
            closed_lists: None,
            show_details: false,
            show_completed: true,
            project_completed: None,
            manual_task_ranks: HashMap::new(),
            sort_descending: false,
            hide_new_section: false,
            sort_by: SortBy::Custom,
            group_by: GroupBy::Custom,
            sections: Vec::new(),
            all_sections: HashMap::new(),
            project_progress: HashMap::new(),
            active_inline_project: None,
            new_section: None,
            new_section_index: None,
            suggestions_open: None,
            cached_suggestions: fern_core::suggest::Suggestions::default(),
            section_rename: None,
            title_edit: None,
            undo: None,
            redo: None,
            filters: Vec::new(),
            preferences: Default::default(),
            mini_expanded,
            mini_month: crate::calendar::month_start(Self::today()),
            busy_days: HashSet::new(),
            today_habits: Rc::new(Vec::new()),
            today_countdowns: Vec::new(),
            subtask_progress: HashMap::new(),
            cached_templates: Vec::new(),
            summary,
            list_activity: None,
            detail,
            card_detail,
            card_focus: cx.focus_handle(),
            card: None,
            selected: None,
            multi_selected: HashSet::new(),
            selection_anchor: None,
            batch_menu: None,
            error: None,
            load_error: None,
            loaded_view: None,
            pending_reload: None,
            pending_complete: HashSet::new(),
            kanban: KanbanState {
                enabled: false,
                cache: RefCell::new(None),
                column_add: None,
                column_menu: None,
                column_size: 1,
                column_color: false,
                quick_add: false,
                workflow: false,
                quick_adds: HashMap::new(),
                quick_add_subs: HashMap::new(),
                col_scrolls: HashMap::new(),
                section_colors: HashMap::new(),
                folds_view: None,
                folded_tasks: HashSet::new(),
                revealed: HashSet::new(),
                folded_sub: HashSet::new(),
                scroll: gpui::ScrollHandle::new(),
                pan: None,
                row_bounds: Rc::new(RefCell::new(HashMap::new())),
                col_bounds: Rc::new(RefCell::new(HashMap::new())),
                drag_rows: Vec::new(),
                hover_col: None,
            },
            timeline: TimelineState {
                enabled: false,
                scroll: gpui::ScrollHandle::new(),
                cache: RefCell::new(None),
                from: Self::today(),
                scale: 0,
                scale_menu_open: false,
                arrange_open: false,
                secondary_tz: None,
                tz_menu: false,
                tz_input: timeline_tz_input,
                color_by: ColorBy::List,
                show_weekends: true,
                modern: false,
                folded: HashSet::new(),
            },
            quick_add: QuickAddState {
                input,
                due: None,
                deadline: None,
                horizon: None,
                repeat: false,
                templates_open: false,
                menu_open: false,
                side: None,
                draft: AddDraft::default(),
                input_box_open: false,
                date_month: None,
                range: None,
                date_row: None,
                attachment_error: None,
                batch_add_pending: None,
                submitting_task: false,
            },
            panel_dnd: PanelDndState {
                lists_scroll: gpui::ScrollHandle::new(),
                lists_rows: Rc::new(RefCell::new(Vec::new())),
                lists_index: lists_panel::ListsPanelIndex::default(),
                lists_index_dirty: true,
                panel_drag: None,
                drag_expand: None,
                task_drag_origin: None,
                task_drop: None,
            },
            overlays: OverlayState {
                list_dialog: None,
                folder_dialog: None,
                tag_dialog: None,
                merge_dialog: None,
                filter_edit: None,
                list_menu: None,
                habit_menu: None,
                header_menu_open: false,
                confirm_empty_trash: false,
                confirm_delete: None,
                closed_menu: None,
                sort_menu: None,
                sort_menu_focus: cx.focus_handle(),
                sort_menu_return_focus: None,
                view_options: None,
                section_menu: None,
                postpone_menu: false,
                context_menu: None,
                context_side: None,
                tag_menu: crate::tag_picker::TagSubmenu::new(window, cx),
            },
            refresh: crate::data_version::ViewRefreshState::new(
                initial_active,
                crate::data_version::DataScope::TASKS
                    | crate::data_version::DataScope::LISTS
                    | crate::data_version::DataScope::HABITS
                    | crate::data_version::DataScope::COUNTDOWN
                    | crate::data_version::DataScope::PREFS,
                cx,
            ),
        };
        if initial_active {
            this.reload_inner(false, false, cx);
            if let Some(tabs) = tabs {
                this.restore_window_tabs(tabs, window, cx);
            } else {
                this.restore_tab_session(window, cx);
            }
            #[cfg(debug_assertions)]
            this.apply_dev_state(window, cx);
        } else {
            this.sync_subview_active(cx);
        }
        this
    }

    fn today() -> NaiveDate {
        Local::now().date_naive()
    }

    /// The mini calendar's tab and arrows; whether it is expanded is remembered.
    fn mini_action(&mut self, action: lists_panel::MiniAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            lists_panel::MiniAction::Toggle => {
                self.mini_expanded = !self.mini_expanded;
                let value = if self.mini_expanded { "1" } else { "0" };
                let result = self.set_layout_setting("mini_expanded", value);
                self.check(result);
            }
            lists_panel::MiniAction::Shift(delta) => self.mini_month = crate::calendar::add_months(self.mini_month, delta),
            lists_panel::MiniAction::Today => {
                self.mini_month = crate::calendar::month_start(Self::today());
                self.select_view(View::Today, window, cx);
            }
        }
        cx.notify();
    }

    fn uses_board_layout(&self) -> bool {
        (self.kanban.enabled || self.timeline.enabled)
            && !matches!(self.view, View::Trash | View::Completed | View::WontDo | View::Search(_))
    }

    fn uses_timeline_layout(&self) -> bool {
        self.uses_board_layout() && self.timeline.enabled && !self.kanban.enabled
    }

    fn uses_popup_details(&self) -> bool {
        if matches!(self.focused, Some(FocusedTarget::Task(_))) {
            return false;
        }
        self.compact_viewport || (self.preferences.popup_details && self.narrow_viewport)
    }

    fn uses_list_detail_panel(&self) -> bool {
        !matches!(self.view, View::Summary) && !self.uses_board_layout() && !self.uses_popup_details()
    }

    // Saved filters only contain open tasks. Their side panel follows the remaining rows
    // both on immediate reload and when a completion animation finishes.
    fn advance_on_filter_completion(&self) -> bool {
        matches!(self.view, View::Filter(_)) && self.uses_list_detail_panel()
    }

    fn sync_detail_inset(&mut self, cx: &mut Context<Self>) {
        let top_inset = self.focused.is_none() && !self.uses_popup_details();
        self.detail.update(cx, |detail, cx| detail.set_top_inset(top_inset, cx));
    }

    fn sync_viewport(&mut self, window: &Window, cx: &mut Context<Self>) {
        let narrow = window.viewport_size().width < px(NARROW_WINDOW);
        // Zoom or a compositor retaining a small window after expansion can
        // leave too little room for side-by-side panes. Keep the saved layout.
        let min_width = if self.focused.is_some() {
            px(LIST_MIN_WIDTH + DETAIL_MIN_WIDTH) + window.client_inset().unwrap_or_default() * 2.
        } else {
            px(desktop_common::window_state::MIN_WIDTH)
        };
        let compact = window.viewport_size().width < min_width;
        if self.narrow_viewport != narrow || self.compact_viewport != compact {
            self.narrow_viewport = narrow;
            self.compact_viewport = compact;
            self.sync_detail_inset(cx);
            cx.notify();
        }
    }

    fn default_task_for_view(&self, cx: &App) -> Option<Task> {
        if !self.uses_list_detail_panel() {
            return None;
        }
        self.rows_rc(i18n::t(cx), cx).iter().find_map(|row| match row {
            Row::Task { task, .. } => Some(task.clone()),
            Row::Section { .. } | Row::Subproject { .. } | Row::Day { .. } => None,
        })
    }

    pub(super) fn fallback_selection_after_leave(
        &self,
        left_id: Id,
        prev_visible_ids: &[Id],
        cx: &App,
    ) -> Option<Task> {
        if !self.uses_list_detail_panel() {
            return None;
        }
        let mut current_visible = self.visible_task_ids(i18n::t(cx), cx);
        // Other checks may still be animating rows that have already left the results.
        if !self.completing.is_empty() {
            current_visible.retain(|id| !self.completing.contains_key(id) || self.tasks.iter().any(|t| t.id == *id));
        }
        let id = Self::visible_neighbor(left_id, prev_visible_ids, &current_visible)?;
        self.tasks.iter().find(|t| t.id == id).cloned()
    }

    /// Prefer the next surviving row, then the previous one, in the original display order.
    fn visible_neighbor(left_id: Id, prev_visible_ids: &[Id], current_visible: &[Id]) -> Option<Id> {
        let visible_set: HashSet<Id> = current_visible.iter().copied().collect();
        prev_visible_ids
            .iter()
            .position(|id| *id == left_id)
            .and_then(|index| {
                prev_visible_ids[index + 1..]
                    .iter()
                    .chain(prev_visible_ids[..index].iter().rev())
                    .copied()
                    .find(|id| visible_set.contains(id))
            })
            .or_else(|| current_visible.first().copied())
    }

    fn sync_layout_selection(&mut self, cx: &mut Context<Self>) {
        let selected = self.default_task_for_view(cx);
        self.selected = selected.as_ref().map(|t| t.id);
        let lists = self.active_lists();
        self.detail.update(cx, |detail, cx| {
            detail.set_lists(lists);
            detail.show(selected, cx);
        });
    }

    fn sync_subview_active(&self, cx: &mut Context<Self>) {
        let active = self.refresh.is_active();
        let summary_active = active && matches!(self.view, View::Summary);
        self.summary.update(cx, |summary, cx| summary.set_active(summary_active, cx));
    }

    pub(super) fn refresh_list_colors(&mut self) {
        self.list_colors = self
            .lists
            .iter()
            .filter_map(|l| lists_panel::parse_color(l.color.as_deref()).map(|c| (l.id, c)))
            .collect();
    }

    pub(super) fn refresh_archived_list_ids(&mut self) {
        self.archived_list_ids = fern_core::ListTree::build(&self.lists).effectively_archived_ids();
    }

    pub(super) fn refresh_tag_colors(&mut self) {
        let mut exact = HashMap::with_capacity(self.tags.len());
        let mut ci = HashMap::with_capacity(self.tags.len());
        for tag in &self.tags {
            if let Some(color) = lists_panel::parse_color(tag.color.as_deref()) {
                exact.insert(tag.name.clone(), color);
                ci.insert(tag.name.to_lowercase(), color);
            }
        }
        self.tag_colors = Rc::new(exact);
        self.tag_colors_ci = ci;
    }

    pub(super) fn tag_color_for(&self, name: &str) -> Option<Hsla> {
        self.tag_colors
            .get(name)
            .or_else(|| self.tag_colors_ci.get(&name.to_lowercase()))
            .copied()
    }

    fn apply_task_text_edit(&mut self, edit: &TaskTextEdited, cx: &mut Context<Self>) {
        // Preview only in this window. The editor publishes after commit.
        let patch = |task: &mut Task| match &edit.field {
            TaskTextField::Title(title) => task.title = title.clone(),
            TaskTextField::Notes(notes) => task.notes = notes.clone(),
            TaskTextField::Location(location) => task.location = location.clone(),
        };
        for task in self.tasks.iter_mut().filter(|t| t.id == edit.id) {
            patch(task);
        }
        if let Some(pending) = self.completing.get_mut(&edit.id) {
            patch(&mut pending.before);
        }
        self.invalidate_rows();
        cx.notify();
    }

    /// The settings key of the current view's sort and grouping: each list keeps its own.
    fn view_key(&self) -> String {
        Self::key_for_view(&self.view)
    }

    fn key_for_view(view: &View) -> String {
        match view {
            View::List(id) => format!("list:{id}"),
            View::Tag(tag) => format!("tag:{tag}"),
            other => format!("{other:?}").to_lowercase(),
        }
    }

    fn view_title(&self, strings: &Strings, cx: &App) -> SharedString {
        let filter = match self.view {
            View::Filter(id) => self.filters.iter().find(|(f, _)| f.id == id).map(|(f, _)| f),
            _ => None,
        };
        lists_panel::title(&self.view, &self.lists, filter.map_or(&[], std::slice::from_ref), strings, cx)
    }


    /// Whose sections the view shows: a list's, the Inbox's (`Some(None)`), or none.
    fn section_owner(&self) -> Option<Option<Id>> {
        match self.view {
            View::List(id) => Some(Some(id)),
            View::Inbox => Some(None),
            _ => None,
        }
    }

    fn save_preferences(&mut self, change: impl FnOnce(&mut fern_core::Preferences), cx: &mut Context<Self>) {
        let prev_show_subs = self.preferences.show_subprojects_in_list;
        let result = self.store.update_preferences(change);
        if let Some(preferences) = self.check(result) {
            let show_subs_changed = preferences.show_subprojects_in_list != prev_show_subs;
            self.preferences = preferences;
            self.sync_detail_inset(cx);
            if show_subs_changed {
                self.sync_kanban_column_state(cx);
            }
            crate::data_version::data_changed(cx.entity_id(), cx);
        }
        cx.notify();
    }


    /// The lists not archived (including transitively via archived ancestors), for choosing a list.
    fn active_lists(&self) -> Vec<List> {
        self.lists.iter().filter(|l| !self.archived_list_ids.contains(&l.id)).cloned().collect()
    }

    /// Database errors are shown in a line at the bottom of the window instead of crashing.
    fn check<T>(&mut self, result: anyhow::Result<T>) -> Option<T> {
        match result {
            Ok(value) => {
                self.error = None;
                Some(value)
            }
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                None
            }
        }
    }

    pub(super) fn is_list_archived(&self, list_id: Id) -> bool {
        self.archived_list_ids.contains(&list_id)
    }

    pub(super) fn is_current_view_archived_list(&self) -> bool {
        matches!(self.view, View::List(id) if self.is_list_archived(id))
    }

    /// Whether a task is read-only (in the trash or in an archived list), matching the original.
    pub(super) fn is_task_read_only(&self, task: &Task) -> bool {
        task.is_deleted() || task.list_id.is_some_and(|id| self.is_list_archived(id))
    }

    pub(super) fn is_task_id_read_only(&self, id: Id) -> bool {
        if let Some(task) = self.tasks.iter().find(|t| t.id == id) {
            return self.is_task_read_only(task);
        }
        self.store.is_task_read_only(id).unwrap_or(false)
    }

    /// Views where new tasks cannot be added.
    fn is_read_only_view(&self) -> bool {
        matches!(self.view, View::Completed | View::WontDo | View::Trash | View::Search(_))
            || self.is_current_view_archived_list()
    }
}

impl Focusable for TodoView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.quick_add.input.focus_handle(cx)
    }
}

impl Render for TodoView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.target_unavailable || matches!(self.focused, Some(FocusedTarget::Task(_))) {
            return self.render_focused_detail(cx);
        }
        if !cx.has_active_drag() {
            self.cancel_tab_drag(window, cx);
            if self.panel_dnd.panel_drag.is_some() {
                self.restore_panel_drag_snapshot();
            }
            self.clear_task_drag_state();
        }
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let closed_header = matches!(self.view, View::Completed | View::WontDo);
        let add_focused = self.quick_add.input.focus_handle(cx).is_focused(window);
        let input_focus = self.quick_add.input.focus_handle(cx);
        let today = Self::today();
        // The original's "too narrow" window: the details then follow View Options' layout.
        let popup_details = self.uses_popup_details();
        let kanban_view = self.uses_board_layout();
        let timeline_view = self.uses_timeline_layout();
        // A focused list uses the entire window until a row is selected.
        let has_detail = self.selected.is_some() || self.list_activity.is_some() || self.is_multi_selecting();
        let detail_open = !popup_details && (self.focused.is_none() || has_detail)
            && (!kanban_view || (self.selected.is_some() && !self.is_multi_selecting()) || self.list_activity.is_some());
        // The dragged width, narrowed while the window leaves the task list too little room.
        let client_width = window.viewport_size().width - window.client_inset().unwrap_or_default() * 2.;
        let view_width = f32::from(client_width) - if self.focused.is_some() { 0. } else { crate::sidebar::WIDTH };
        let detail_width = self.detail_width.min(self.max_detail_width(view_width)).max(DETAIL_MIN_WIDTH);
        // A wide sidebar saved on a larger screen must not squeeze the editor out
        // of a three-column window. Keep the saved width for when it fits again.
        let lists_width = if self.compact_viewport {
            self.lists_width.min((view_width - LIST_MIN_WIDTH).max(lists_panel::MIN_WIDTH))
        } else if detail_open || self.view == View::Summary {
            self.lists_width.min((view_width - DETAIL_MIN_WIDTH - LIST_MIN_WIDTH).max(lists_panel::MIN_WIDTH))
        } else {
            self.lists_width
        };
        // The original's kanban and timeline have no add field on top: a kanban column has its
        // own "+".
        let kanban_only = kanban_view && !timeline_view;
        let (rows_empty, board) = if timeline_view {
            (true, Some(self.render_timeline(strings, cx)))
        } else if kanban_view {
            let tag_colors = Rc::clone(&self.tag_colors);
            (
                true,
                Some(self.render_kanban_board(&tag_colors, today, strings, window, cx)),
            )
        } else {
            let empty = self.sync_list_entries(strings, cx);
            self.tick_list_motion(window, cx);
            (empty, None)
        };

        let header_width = view_width - if self.show_lists { lists_width } else { 0. };
        let project_header = (self.uses_task_header() && self.loaded_view.as_ref() == Some(&self.view))
            .then(|| self.render_task_header(header_width, kanban_only, closed_header, window, cx));
        let list = self.render_list_pane(
            board,
            kanban_view,
            kanban_only,
            closed_header,
            add_focused,
            input_focus,
            rows_empty,
            strings,
            &theme,
            window,
            cx,
        );

        let this = cx.entity().downgrade();
        let on_select = move |view, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.select_view(view, window, cx)).ok();
        };
        let on_add_list = cx.listener(|this, _, window, cx| this.start_new_list(window, cx));
        let this = cx.entity().downgrade();
        let on_drop_task = move |view, id, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.drop_on_view(view, id, cx)).ok();
        };

        self.ensure_lists_index();

        let lists_t = ui::motion::value("lists-open", f32::from(self.show_lists), ui::motion::PANEL, window, cx);
        let mode = if timeline_view { 2 } else if kanban_view { 1 } else { 0 };
        let swap = ui::motion::change("task-display-mode", mode, ui::motion::NORMAL, window, cx);
        let list = if let Some((old, phase)) = swap {
            let t = ui::motion::ease(phase);
            let dir = if old < mode { 1. } else { -1. };
            ui::motion::offset(list.opacity(0.52 + 0.48 * t), dir * (1. - t) * 11., 0.).into_any_element()
        } else {
            list.into_any_element()
        };
        let list = if let Some(error) = &self.load_error {
            v_flex().flex_1().min_w_0().h_full()
                .child(desktop_common::task_snapshot::retry_banner(error, Self::reload_external, cx))
                .when(self.loaded_view.as_ref() == Some(&self.view), |el| el.child(list))
                .into_any_element()
        } else {
            list
        };
        let detail_t = ui::motion::value("detail-open", f32::from(detail_open), ui::motion::PANEL, window, cx);
        let undo_label = self.undo.as_ref().map(|(_, label, _)| label.clone());
        let undo_change = ui::motion::change("undo-label", undo_label.clone(), ui::motion::NORMAL, window, cx);
        let undo_t = undo_change.as_ref().map_or(1., |(_, t)| ui::motion::ease(*t));
        let undo_visible = if undo_label.is_none() { 1. - undo_t } else { undo_t };
        let undo_text = undo_label.or_else(|| undo_change.and_then(|(old, _)| old));

        h_flex()
            .relative()
            .size_full()
            .key_context("Tasks")
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.cancel_tab_drag(window, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::project_shortcuts))
            .items_start()
            .on_action(cx.listener(|this, _: &DismissTransient, window, cx| {
                if !this.dismiss_transient(window, cx) {
                    cx.propagate();
                }
            }))
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .text_size(px(14.))
            .on_drag_move(cx.listener(Self::resize_panel))
            .on_drag_move(cx.listener(Self::move_smart_list_drag))
            .on_drag_move(cx.listener(Self::move_sidebar_section_drag))
            .on_drag_move(cx.listener(Self::move_list_drag))
            .on_drag_move(cx.listener(Self::move_tag_drag))
            .on_drag_move(cx.listener(Self::move_parent_tag_drag))
            .on_drag_move(cx.listener(Self::move_filter_drag))
            .capture_any_mouse_up(cx.listener(Self::finish_panel_drag_up))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.clear_task_drag_state() {
                    cx.notify();
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, event, window, cx| {
                if this.clear_task_drag_state() {
                    cx.notify();
                }
                this.finish_panel_drag_up(event, window, cx);
            }))
            .when(self.show_lists || lists_t > 0., |el| {
                let active_drag = self.panel_dnd.panel_drag.as_ref().map(|d| &d.item);
                let highlight_target = self.panel_dnd.panel_drag.as_ref().and_then(|d| d.highlight.as_ref());
                el.child(div().relative().flex_none().h_full()
                    .ml(px(-lists_width * (1. - lists_t))).opacity(lists_t)
                    .child(lists_panel::render(
                    lists_panel::Props {
                        filters: &self.filters,
                        preferences: &self.preferences,
                        active: &self.view,
                        counts: &self.counts,
                        lists: &self.lists,
                        project_progress: &self.project_progress,
                        tags: &self.tags,
                        strings,
                        folders: &self.folders,
                        index: &self.panel_dnd.lists_index,
                        collapsed_folders: &self.collapsed_folders,
                        archived_open: self.archived_open,
                        collapsed_tags: &self.collapsed_tags,
                        tags_collapsed: self.tags_collapsed,
                        mini: lists_panel::MiniCalendar { expanded: self.mini_expanded, month: self.mini_month, busy: &self.busy_days },
                        width: lists_width,
                        scroll_handle: &self.panel_dnd.lists_scroll,
                        rows_out: &self.panel_dnd.lists_rows,
                        active_drag,
                        highlight_target,
                    },
                    on_select,
                    {
                        let this = cx.entity().downgrade();
                        move |event, window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| this.panel_event(event, window, cx)).ok();
                        }
                    },
                    on_add_list,
                    on_drop_task,
                    cx.listener(|this, _, window, cx| this.open_filter_edit(None, window, cx)),
                    {
                        let this = cx.entity().downgrade();
                        move |action, window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| this.mini_action(action, window, cx)).ok();
                        }
                    },
                    window,
                    cx,
                )).child(self.resize_handle(Panel::Lists, cx)))
            })
            .map(|el| {
                if self.view == View::Summary {
                    return el.child(div().flex_1().min_w_0().h_full().child(self.summary.clone()));
                }
                let body = h_flex().relative().flex_1().min_h_0().w_full().items_start().map(|el| {
                    let multi = self.is_multi_selecting();
                    // As in the original, the Timeline takes the whole width until a task is opened.
                    if !detail_open && !popup_details && detail_t == 0. {
                        return el.child(list);
                    }
                    // View Options' Pop-up: in a narrow window an opened task shows over the list.
                    if popup_details {
                        if multi || (self.selected.is_none() && self.list_activity.is_none()) {
                            return el.child(list);
                        }
                        return el.child(list).child(self.render_detail_popup(detail_width, &theme, window, cx));
                    }
                    el.child(list).child(
                        div()
                            .relative()
                            .flex_none()
                            .w(px(detail_width))
                            .mr(px(-detail_width * (1. - detail_t)))
                            .opacity(detail_t)
                            .h_full()
                            .map(|el| match self.list_activity.clone() {
                                Some(entries) => el.child(self.render_list_activity(&entries, true, window, cx)),
                                None if multi => el.child(self.render_batch_panel(strings, window, cx)),
                                None => el.child(self.detail.clone()),
                            })
                            .child(self.resize_handle(Panel::Detail, cx)),
                    )
                });
                el.child(v_flex().flex_1().min_w_0().h_full().children(project_header).child(body))
            })
            .when(
                !matches!(self.view, View::Summary)
                    && self.is_multi_selecting()
                    && (popup_details || ((timeline_view || kanban_only) && self.list_activity.is_none())),
                |el| {
                    let bottom = if self.undo.is_some() { px(72.) } else { px(24.) };
                    el.child(
                        div()
                            .absolute()
                            .bottom(bottom)
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(self.render_batch_bar(strings, cx)),
                    )
                },
            )
            .when_some(self.overlays.filter_edit.as_ref().map(|edit| self.render_filter_edit(edit, window, cx)), |el, dialog| el.child(dialog))
            .when_some(undo_text, |el, label| {
                el.child(self.render_undo_toast(label, undo_visible, strings, &theme, cx))
            })
            .children(self.render_tab_notice(cx))
            .children(self.render_tear_off(window, cx))
            .children(self.render_context_menu(strings, cx))
            .children(self.render_habit_context_menu(strings, cx))
            .children(self.render_list_menu(strings, cx))
            .children(self.overlays.view_options.map(|menu| self.render_view_options(menu, strings, cx)))
            .children(self.suggestions_open.filter(|_| self.view == View::Today).map(|all| self.render_suggestions(all, strings, cx)))
            .children(self.overlays.list_dialog.clone())
            .children(self.overlays.folder_dialog.clone())
            .children(self.overlays.tag_dialog.clone())
            .children(self.overlays.merge_dialog.clone())
            .when(self.overlays.confirm_empty_trash, |el| el.child(self.render_confirm_empty_trash(strings, cx)))
            .when_some(self.overlays.confirm_delete.clone(), |el, target| {
                el.child(self.render_confirm_delete(target, strings, cx))
            })
            .when_some(self.quick_add.batch_add_pending.clone(), |el, lines| {
                el.child(self.render_batch_add_modal(lines, strings, &theme, cx))
            })
            .into_any_element()
    }
}

