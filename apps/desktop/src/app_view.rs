use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use desktop_common::plugin_bus::PluginBus;
use desktop_common::window_requests::FocusedTarget;
use fern_core::{RailItemId, Store, link::DeepLink};
use gpui::Focusable as _;
use plugin_ui::{PluginHost, PluginView, render_plugin_overlays};
use ui::prelude::*;
use ui::{Placement, PopoverAttachment};

mod alerts;
mod chrome;
mod draft_exit;
mod focused;
mod plugins;
mod tab_transfer;

pub(crate) use draft_exit::{ExitIntent, WorkspaceDrafts};

use crate::actions::{
    DismissTransient, GoToHorizons, GoToSummary, MinimizeWindow, NewTask,
    OpenSettings, PrintDetail, PrintList, Search, ShowAll, ShowCompleted, ShowInbox,
    ShowNext7Days, ShowShortcuts, ShowToday, ShowTomorrow, ShowTrash, ShowWontDo, StartStop,
    SyncNow, ToggleFullscreen, TogglePause, ToggleSidebar,
};
use crate::calendar_view::{self, CalendarView};
use crate::countdown_view::CountdownView;
use crate::focus_view::{FocusController, FocusView};
use crate::habit_view::HabitView;
use crate::horizons_view::{HorizonsEvent, HorizonsView};
use crate::i18n;
use crate::life_clock_view::{LifeClockEvent, LifeClockPaletteMode, LifeClockView};
use crate::matrix_view::{self, MatrixView};
use crate::release_notes::{self, ReleaseNotes};
use crate::reminders::ReminderController;
use crate::runtime::AppRuntime;
use crate::session_restore::{Document, SessionRestore};
use crate::search_modal::{SearchEvent, SearchModal};
use crate::settings_window;
use crate::sidebar::{self, Section};
use crate::sync_loop::SyncController;
use crate::title_bar::{self, ShowReleaseNotes, TitleBar};
use crate::todo_view::TodoView;
use crate::window_registry::WindowRegistry;
use crate::window_router::WindowRouter;

/// Handles Escape for an active plugin modal: closes any open `Select` popover inside a `View`
/// modal first, otherwise dismisses the modal via `plugin_ui::dismiss_active_plugin_modal`
/// (resolving pending `Confirm`/`Prompt` promises and unmounting `"__modal__"` handlers).
pub(crate) fn dismiss_plugin_modal(cx: &mut App) -> bool {
    plugin_ui::handle_plugin_modal_escape(cx)
}

trait WorkspaceSection {
    fn set_section_active(&self, active: bool, cx: &mut App);
    fn focus_section(&self, window: &mut Window, cx: &mut App);
    fn render_section(&self) -> AnyElement;
}

macro_rules! impl_workspace_section {
    ($($view:ty),+ $(,)?) => {
        $(
            impl WorkspaceSection for gpui::Entity<$view> {
                fn set_section_active(&self, active: bool, cx: &mut App) {
                    self.update(cx, |view, cx| view.set_active(active, cx));
                }

                fn focus_section(&self, window: &mut Window, cx: &mut App) {
                    window.focus(&self.focus_handle(cx), cx);
                }

                fn render_section(&self) -> AnyElement {
                    self.clone().into_any_element()
                }
            }
        )+
    };
}

impl_workspace_section!(
    TodoView,
    CalendarView,
    HorizonsView,
    MatrixView,
    CountdownView,
    LifeClockView,
    HabitView,
    FocusView,
);

pub struct AppView {
    pub(crate) store: Rc<Store>,
    section: Section,
    visible: bool,
    pub(crate) todo: gpui::Entity<TodoView>,
    pub(crate) calendar: gpui::Entity<CalendarView>,
    pub(crate) horizons: gpui::Entity<HorizonsView>,
    pub(crate) matrix: gpui::Entity<MatrixView>,
    pub(crate) countdown: gpui::Entity<CountdownView>,
    pub(crate) life_clock: gpui::Entity<LifeClockView>,
    pub(crate) life_clock_rail_hidden: bool,
    pub(crate) habits: gpui::Entity<HabitView>,
    pub(crate) focus: gpui::Entity<FocusView>,
    plugin_views: HashMap<(String, String), gpui::Entity<PluginView>>,
    window_handle: gpui::WindowHandle<Self>,
    document_title: SharedString,
    named_window: bool,
    pub(crate) session_bounds: desktop_common::window_state::DocumentBounds,
    focused: Option<focused::FocusedChrome>,
    window_drag: desktop_common::window_chrome::WindowDragState,
    title_bar: gpui::Entity<TitleBar>,
    pub(crate) search: Option<gpui::Entity<SearchModal>>,
    search_return_focus: Option<gpui::FocusHandle>,
    failed_search_tasks: VecDeque<String>,
    pending_search_tasks: HashSet<String>,
    draft_exit: Option<draft_exit::DraftExit>,
    pub(crate) account_menu_open: bool,
    window_switcher: Option<chrome::WindowSwitcher>,
    notices_open: bool,
    pub(crate) reminders: gpui::Entity<ReminderController>,
    pub(crate) timer: gpui::Entity<FocusController>,
    sync: gpui::Entity<SyncController>,
    /// Cached `tray::always_on_top` so `render_account_menu` never queries SQLite every frame.
    always_on_top: bool,
    /// Settings → Features: the sections shown in the sidebar.
    pub(crate) features: fern_core::Features,
    /// Full rail item order including plugin sidebar views.
    rail_items: Vec<RailItemId>,
    /// Scroll handle for the left navigation rail (needed so drag slot calculation accounts for scroll).
    rail_scroll: gpui::ScrollHandle,
    /// The rail icon currently being dragged, and the order before the drag started (for Escape).
    dragging_rail: Option<Section>,
    rail_drag_origin: Option<Vec<RailItemId>>,
    update_notice: Option<Rc<ReleaseNotes>>,
    /// The Statistics page opened from the account menu, which covers the whole window.
    statistics_open: bool,
    /// The sidebar icon under the pointer, whose name shows beside it.
    nav_hovered: Option<Section>,
    rail_menu: Option<(FocusedTarget, gpui::Point<Pixels>)>,
    last_window_state: Option<desktop_common::window_state::MainWindowState>,
    window_bounds_save_task: Option<gpui::Task<()>>,
    #[cfg(test)]
    minimized_count: usize,
}

impl AppView {
    #[cfg(test)]
    pub fn new(store: Rc<Store>, first_start: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_prefs = store.preferences().unwrap_or_default();
        AppRuntime::install(store, initial_prefs, cx);
        Self::document(first_start, None, None, window, cx)
    }

    pub(crate) fn document(
        first_start: bool,
        target: Option<FocusedTarget>,
        restored: Option<&Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(target_os = "linux")]
        crate::zoom_platform::configure_wayland_frame(window, cx);
        let runtime = cx.global::<AppRuntime>();
        let store = runtime.store.clone();
        let store_features = runtime.preferences.features;
        let rail_items = runtime.preferences.rail_items.clone();
        let timer = runtime.focus.clone();
        let reminders = runtime.reminders.clone();
        let sync = runtime.sync.clone();
        let window_handle = gpui::WindowHandle::<Self>::new(window.window_handle().window_id());
        let saves_fallback = target.is_none() && WindowRegistry::mru(cx).is_none();
        if let Some(target) = target {
            WindowRegistry::register_entity(target, window_handle, cx);
        } else {
            WindowRegistry::activated(window_handle, cx);
        }
        let app_view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            app_view.update(cx, |view, cx| view.prepare_close(window, cx)).unwrap_or(true)
        });
        desktop_common::motion::refresh(cx);
        cx.observe_window_activation(window, |this, window, cx| {
            cx.defer(crate::window_menu::refresh);
            if window.is_window_active() {
                WindowRegistry::activated(this.window_handle, cx);
                desktop_common::motion::refresh(cx);
            }
        }).detach();
        cx.observe_window_visibility(window, |this, visibility, _, cx| {
            this.visible = visibility.is_visible();
            this.sync_active_section(cx);
            if this.visible {
                cx.notify();
            }
        }).detach();
        cx.observe(&timer, |_, _, cx| cx.notify()).detach();
        cx.observe(&reminders, |_, _, cx| cx.notify()).detach();
        cx.observe(&sync, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<WindowRegistry>(|_, cx| cx.notify()).detach();
        cx.observe_global::<desktop_common::window_requests::WindowMenu>(|this, cx| {
            if this.account_menu_open {
                if !WindowRegistry::multiple(cx) {
                    this.window_switcher = None;
                }
                cx.notify();
            }
        }).detach();
        cx.observe_global_in::<AppRuntime>(window, |this, window, cx| {
            this.apply_settings_changes(window, cx);
        }).detach();
        let initial_section = match target {
            Some(FocusedTarget::Calendar) => Section::Calendar,
            Some(FocusedTarget::Focus) => Section::Pomodoro,
            _ => Section::Tasks,
        };
        let todo = cx.new(|cx| match target {
            Some(target) => TodoView::for_focused_window(store.clone(), target, window, cx),
            None => match restored {
                Some(Document::Workspace { tabs, .. }) =>
                    TodoView::restored_workspace(store.clone(), window, saves_fallback, tabs, cx),
                _ => TodoView::for_workspace(store.clone(), window, saves_fallback, cx),
            },
        });
        cx.observe_in(&todo, window, |this, _, window, cx| {
            if this.focused.is_none() {
                SessionRestore::schedule(cx);
            } else {
                cx.notify();
            }
            if this.section == Section::Tasks {
                this.sync_window_title(window, cx);
            }
        }).detach();
        cx.subscribe(&todo, |_, _, crate::todo_view::OpenInNewWindow(view), cx| {
            WindowRouter::request(Some(view.clone()), cx);
        }).detach();
        cx.subscribe(&todo, |this, _, request: &todo_ui::MoveTab, cx| {
            WindowRouter::request_tab_move(this.window_handle, request.clone(), cx);
        }).detach();
        let calendar = cx.new(|cx| CalendarView::new_inactive(store.clone(), window, cx));
        // A task clicked in the calendar opens in the task list with its details.
        cx.subscribe_in(&calendar, window, |this, _, calendar_view::OpenTask(id), window, cx| {
            this.open_task(*id, window, cx);
        })
        .detach();
        // A picker asked for in the calendar's right-click menu opens with the task in the list.
        cx.subscribe_in(&calendar, window, |this, _, calendar_view::OpenTaskPicker(id, what), window, cx| {
            let (id, what) = (*id, *what);
            if !this.select(Section::Tasks, window, cx) {
                return;
            }
            this.todo.update(cx, |todo, cx| {
                todo.open_task_in_all(id, cx);
                todo.start_detail(id, what, window, cx);
            });
        })
        .detach();
        cx.subscribe_in(&calendar, window, |this, _, crate::task_detail::StartFocus(id, title, stopwatch), window, cx| {
            let (target, stopwatch) = ((*id, title.clone()), *stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.timer.update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
            }
        })
        .detach();
        cx.subscribe_in(&calendar, window, |this, _, calendar_view::OpenHabit(id), window, cx| {
            let id = *id;
            if this.select(Section::Habits, window, cx) {
                this.habits.update(cx, |habits, cx| habits.select(id, cx));
            }
        })
        .detach();
        // "Start Focus" in a task's menu starts a Pomodoro for it in the Focus section.
        cx.subscribe_in(&todo, window, |this, _, crate::task_detail::StartFocus(id, title, stopwatch), window, cx| {
            let (target, stopwatch) = ((*id, title.clone()), *stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.timer.update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
            }
        })
        .detach();
        cx.subscribe_in(&todo, window, |this, _, crate::todo_view::OpenHabit(id), window, cx| {
            let id = *id;
            if this.select(Section::Habits, window, cx) {
                this.habits.update(cx, |habits, cx| habits.select(id, cx));
            }
        })
        .detach();
        cx.subscribe_in(&todo, window, |this, _, event: &crate::todo_view::StartHabitFocus, window, cx| {
            let (habit_id, title, stopwatch) = (event.habit_id, event.title.clone(), event.stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.timer.update(cx, |focus, cx| focus.start_for_habit(Some(habit_id), title, stopwatch, cx));
            }
        })
        .detach();
        let horizons = cx.new(|cx| HorizonsView::new_inactive(store.clone(), window, cx));
        cx.subscribe_in(&horizons, window, |this, _, event: &HorizonsEvent, window, cx| {
            match event {
                HorizonsEvent::StartFocus {
                    task_id,
                    title,
                    stopwatch,
                } => {
                    let (target, stopwatch) = ((*task_id, title.clone()), *stopwatch);
                    if this.select(Section::Pomodoro, window, cx) {
                        this.timer
                            .update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
                    }
                }
                HorizonsEvent::OpenSearch => {
                    this.open_search(window, cx);
                }
            }
        })
        .detach();
        let matrix = cx.new(|cx| MatrixView::new_inactive(store.clone(), cx));
        cx.subscribe_in(&matrix, window, |this, _, matrix_view::OpenTask(id), window, cx| {
            this.open_task(*id, window, cx);
        })
        .detach();
        cx.subscribe_in(&matrix, window, |this, _, crate::task_detail::StartFocus(id, title, stopwatch), window, cx| {
            let (target, stopwatch) = ((*id, title.clone()), *stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.timer.update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
            }
        })
        .detach();
        let countdown = cx.new(|cx| CountdownView::new_inactive(store.clone(), cx));
        let life_clock = cx.new(|cx| LifeClockView::new_inactive(store.clone(), cx));
        cx.subscribe(&life_clock, |this, _, event: &LifeClockEvent, cx| match event {
            LifeClockEvent::ToggleSidebar => {
                this.toggle_life_clock_rail(cx);
            }
            LifeClockEvent::PaletteChanged(_) => {
                this.sync_title_bar_appearance(cx);
            }
        })
        .detach();
        let habits = cx.new(|cx| HabitView::new_inactive(store.clone(), cx));
        // "Start Focus" in a habit's menu starts a Pomodoro or a stopwatch linked to it.
        cx.subscribe_in(&habits, window, |this, _, event: &crate::habit_view::StartFocus, window, cx| {
            let (habit_id, title, stopwatch) = (event.habit_id, event.title.clone(), event.stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.timer.update(cx, |focus, cx| focus.start_for_habit(habit_id, title, stopwatch, cx));
            }
        })
        .detach();
        let focus = cx.new(|cx| FocusView::with_controller(timer.clone(), false, cx));
        cx.subscribe_in(&focus, window, |this, _, crate::focus_view::StatsClosed, window, cx| {
            this.statistics_open = false;
            this.sync_active_section(cx);
            if this.section == Section::LifeClock {
                window.focus(&this.life_clock.focus_handle(cx), cx);
            }
            this.sync_title_bar_appearance(cx);
            cx.notify();
        })
        .detach();
        let focused = target.map(|_| focused::FocusedChrome::new(window));
        let always_on_top = match &focused {
            Some(chrome) => chrome.supports_topmost && matches!(restored, Some(Document::Focused { always_on_top: true, .. })),
            None => crate::tray::TrayPrefs::current(&store, cx).always_on_top,
        };
        // Development builds can share the user database and must leave its update notice intact.
        let update_notice = if target.is_some() || cfg!(all(debug_assertions, not(test))) {
            None
        } else {
            release_notes::take_update_notice(&store, first_start)
                .unwrap_or_else(|err| {
                    desktop_common::logging::log_error("app", format!("failed to read the update notification: {err:#}"));
                    None
                })
                .map(Rc::new)
        };
        let title_bar = cx.new(TitleBar::new);
        cx.subscribe_in(&title_bar, window, |this, _, ShowReleaseNotes(notes), window, cx| {
            this.open_settings(Some(notes.clone()), window, cx);
        })
        .detach();
        if always_on_top {
            desktop_common::sticky_windows::set_topmost(window, true);
        }
        cx.observe_global_in::<crate::tray::TrayPrefs>(window, |this, window, cx| {
            let topmost = cx.global::<crate::tray::TrayPrefs>().always_on_top;
            if this.focused.is_none() && this.always_on_top != topmost {
                this.always_on_top = topmost;
                desktop_common::sticky_windows::set_topmost(window, topmost);
                cx.notify();
            }
        })
        .detach();
        cx.observe_global::<PluginBus>(|this, cx| {
            this.on_plugin_bus_changed(cx);
        })
        .detach();
        cx.observe_global::<desktop_common::celebration::Celebration>(|_, cx| cx.notify()).detach();
        let mut this = Self {
            title_bar,
            store,
            section: initial_section,
            visible: window.is_visible(),
            todo,
            calendar,
            horizons,
            matrix,
            countdown,
            life_clock,
            life_clock_rail_hidden: false,
            habits,
            focus,
            plugin_views: HashMap::new(),
            window_handle,
            document_title: SharedString::default(),
            named_window: false,
            session_bounds: desktop_common::window_state::DocumentBounds::capture(window, cx),
            focused,
            window_drag: Default::default(),
            search: None,
            search_return_focus: None,
            failed_search_tasks: VecDeque::new(),
            pending_search_tasks: HashSet::new(),
            draft_exit: None,
            account_menu_open: false,
            window_switcher: None,
            notices_open: false,
            reminders,
            timer,
            sync,
            always_on_top,
            features: store_features,
            rail_items,
            rail_scroll: gpui::ScrollHandle::new(),
            dragging_rail: None,
            rail_drag_origin: None,
            update_notice,
            statistics_open: false,
            nav_hovered: None,
            rail_menu: None,
            last_window_state: (target.is_none() && !window.is_fullscreen()).then(|| desktop_common::window_state::capture(window)),
            window_bounds_save_task: None,
            #[cfg(test)]
            minimized_count: 0,
        };
        cx.observe_window_bounds(window, |this, window, cx| {
            SessionRestore::schedule(cx);
            this.schedule_save_window_state(window, cx);
            this.title_bar.update(cx, |_, cx| cx.notify());
        })
        .detach();
        // "Follow System Dark Mode" tracks the system's appearance while the app runs.
        cx.observe_window_appearance(window, |this, window, cx| {
            let preferences = this.store.preferences().unwrap_or_default();
            if preferences.theme.mode == fern_core::ThemeMode::System {
                settings_window::apply(&preferences, window, cx);
            }
        })
        .detach();
        #[cfg(debug_assertions)]
        if target.is_none() {
            crate::dev_state::apply(&mut this, window, cx);
        }
        if let Some(Document::Workspace { section, life_clock_rail_hidden, statistics, .. }) = restored {
            let enabled = match section {
                Section::Plugin { plugin_id, view_id } => plugins::is_plugin_view_available(plugin_id, view_id, cx),
                _ => section.enabled(this.features),
            };
            if enabled && *section != Section::Tasks {
                this.select(section.clone(), window, cx);
            }
            if this.section == Section::LifeClock && *life_clock_rail_hidden {
                this.set_life_clock_rail_hidden(true, cx);
            }
            if *statistics {
                this.open_statistics(window, cx);
            }
        }
        this.sync_active_section(cx);
        if target.is_some() && this.section != Section::Tasks
            && let Some(widget) = this.builtin_section(&this.section)
        {
            widget.focus_section(window, cx);
        }
        this.sync_title_bar_appearance(cx);
        this
    }

    pub(crate) fn session_document(&self, cx: &App) -> Document {
        if let Some(target) = WindowRegistry::target(self.window_handle.window_id(), cx) {
            Document::Focused { target, always_on_top: self.always_on_top }
        } else {
            Document::Workspace {
                section: self.section.clone(),
                tabs: self.todo.read(cx).window_tabs(),
                life_clock_rail_hidden: self.life_clock_rail_hidden,
                statistics: self.statistics_open,
            }
        }
    }

    fn schedule_save_window_state(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.focused.is_some() || desktop_common::is_dev_state() || window.is_fullscreen() {
            return;
        }
        let state = desktop_common::window_state::capture(window);
        self.last_window_state = Some(state.clone());
        let store = self.store.clone();
        self.window_bounds_save_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            desktop_common::window_state::save(&store, &state);
        }));
    }

    pub(crate) fn flush_window_state(&mut self, cx: &App) {
        if self.focused.is_some() {
            return;
        }
        self.todo.read(cx).save_tab_session();
        self.window_bounds_save_task = None;
        if let Some(state) = &self.last_window_state {
            desktop_common::window_state::save(&self.store, state);
        }
    }

    pub(crate) fn prepare_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.prepare_exit(ExitIntent::Close, window, cx) {
            crate::tray::restore_window(window);
            window.activate_window();
            return false;
        }
        self.finish_close(window, cx);
        true
    }

    pub(crate) fn finish_close(&mut self, window: &Window, cx: &mut Context<Self>) {
        SessionRestore::closing(self, window, cx);
        self.flush_window_state(cx);
        self.unmount_all_plugin_views(cx);
    }

    fn prepare_to_leave_calendar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.section != Section::Calendar
            || self.calendar.update(cx, |calendar, cx| calendar.finish_task_before_navigation(cx))
        {
            return true;
        }
        window.focus(&self.calendar.focus_handle(cx), cx);
        false
    }

    fn builtin_sections(&self) -> [(Section, &dyn WorkspaceSection); 8] {
        [
            (Section::Tasks, &self.todo),
            (Section::Calendar, &self.calendar),
            (Section::Horizons, &self.horizons),
            (Section::Matrix, &self.matrix),
            (Section::Countdown, &self.countdown),
            (Section::LifeClock, &self.life_clock),
            (Section::Habits, &self.habits),
            (Section::Pomodoro, &self.focus),
        ]
    }

    fn builtin_section(&self, section: &Section) -> Option<&dyn WorkspaceSection> {
        let normalized = if matches!(section, Section::Search) {
            &Section::Tasks
        } else {
            section
        };
        self.builtin_sections()
            .into_iter()
            .find_map(|(sec, widget)| (sec == *normalized).then_some(widget))
    }

    fn sync_active_section(&mut self, cx: &mut Context<Self>) {
        SessionRestore::schedule(cx);
        let stats = self.statistics_open;
        let current = if matches!(self.section, Section::Search) {
            Section::Tasks
        } else {
            self.section.clone()
        };
        for (sec, widget) in self.builtin_sections() {
            let active = if sec == Section::Pomodoro {
                stats || current == Section::Pomodoro
            } else {
                !stats && current == sec
            };
            widget.set_section_active(self.visible && active, cx);
        }
    }

    pub(crate) fn sync_title_bar_appearance(&self, cx: &mut Context<Self>) {
        let appearance = (self.section == Section::LifeClock
            && !self.statistics_open
            && self.life_clock.read(cx).palette_mode() == LifeClockPaletteMode::Classic)
            .then_some(theme::Appearance::Light);
        self.title_bar
            .update(cx, |bar, cx| bar.set_caption_appearance(appearance, cx));
    }

    pub(crate) fn set_life_clock_rail_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        SessionRestore::schedule(cx);
        self.life_clock_rail_hidden = hidden;
        self.life_clock
            .update(cx, |view, cx| view.set_sidebar_hidden(hidden, cx));
        cx.notify();
    }

    fn toggle_life_clock_rail(&mut self, cx: &mut Context<Self>) {
        let hidden = !self.life_clock_rail_hidden;
        self.set_life_clock_rail_hidden(hidden, cx);
    }

    pub(crate) fn select(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Search is a popover over the current screen, as in the original.
        if section == Section::Search {
            self.open_search(window, cx);
            return true;
        }
        if section != Section::Calendar && !self.prepare_to_leave_calendar(window, cx) {
            return false;
        }
        if self.statistics_open {
            self.statistics_open = false;
            self.focus.update(cx, |focus, cx| focus.close_stats(cx));
        }
        if self.focused.is_some() && self.section != section {
            self.expand_to_workspace(window, cx);
        }
        if self.section == Section::LifeClock && section != Section::LifeClock {
            self.life_clock_rail_hidden = false;
            self.life_clock
                .update(cx, |view, cx| view.set_sidebar_hidden(false, cx));
        }
        if self.section != section
            && let Section::Plugin {
                ref plugin_id,
                ref view_id,
            } = self.section
        {
            let key = (plugin_id.to_string(), view_id.to_string());
            if let Some(prev) = self.plugin_views.remove(&key) {
                prev.update(cx, |view, cx| view.unmount(cx));
            }
        }
        self.todo.update(cx, |todo, cx| todo.stop_search(cx));
        let plugin_target = match &section {
            Section::Plugin { plugin_id, view_id } => Some((plugin_id.clone(), view_id.clone())),
            _ => None,
        };
        self.section = section;
        self.sync_active_section(cx);
        if let Some((plugin_id, view_id)) = plugin_target {
            let view = self.ensure_plugin_view(plugin_id.as_ref(), view_id.as_ref(), window, cx);
            window.focus(&view.focus_handle(cx), cx);
        } else if !matches!(self.section, Section::Tasks | Section::Search)
            && let Some(widget) = self.builtin_section(&self.section)
        {
            widget.focus_section(window, cx);
        }
        self.sync_title_bar_appearance(cx);
        cx.notify();
        true
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.take() else { return false };
        // Dismissing search should resume the same editor, tab or list. A result
        // that navigates elsewhere can then focus its own destination.
        if let Some(previous) = self.search_return_focus.take()
            && self.section == Section::Tasks
            && search.focus_handle(cx).is_focused(window)
        {
            window.focus(&previous, cx);
        }
        cx.notify();
        true
    }

    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = &self.search {
            window.focus(&search.focus_handle(cx), cx);
            return;
        }
        if self.section == Section::Tasks {
            self.search_return_focus = window.focused(cx);
        }
        let selection = self.selected_window_target(window, cx);
        let search = cx.new(|cx| SearchModal::new(self.store.clone(), cx).with_window_commands(selection, self.features, window, cx));
        if let Some(query) = self.failed_search_tasks.front() {
            search.update(cx, |search, cx| search.set_query(query, cx));
        }
        cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            this.close_search(window, cx);
            match event {
                SearchEvent::NewWindow => WindowRouter::request(None, cx),
                SearchEvent::ActivateWindow(id) => crate::window_menu::activate(*id, cx),
                SearchEvent::BringAllToFront => crate::window_menu::bring_all(cx),
                SearchEvent::OpenFocused(target) => target.open(cx),
                SearchEvent::OpenTask(id) => {
                    this.open_task(*id, window, cx);
                }
                SearchEvent::OpenHabit(id) => {
                    let id = *id;
                    if this.select(Section::Habits, window, cx) {
                        this.habits.update(cx, |habits, cx| habits.select(id, cx));
                    }
                }
                SearchEvent::OpenView(fern_core::View::Search(query)) => {
                    this.expand_to_workspace(window, cx);
                    let query = query.clone();
                    if this.select(Section::Tasks, window, cx) {
                        this.todo.update(cx, |todo, cx| todo.show_search_results(query, cx));
                    }
                }
                SearchEvent::OpenView(view) => {
                    let view = view.clone();
                    this.show_view(view, window, cx);
                }
                SearchEvent::CreateTask(query) => {
                    // Dismissing Search or submitting a different query must leave
                    // the recovery queue intact. Protect retries until they finish.
                    if this.pending_search_tasks.contains(query) {
                        return;
                    }
                    this.failed_search_tasks.retain(|text| text != query);
                    let target = Section::Tasks;
                    if desktop_common::plugin_bus::PluginHooksGlobal::global(cx)
                        .is_some_and(|hooks| hooks.is_active())
                    {
                        let win = this.window_handle;
                        let (lists, preferences) = this.quick_add_context();
                        let query = query.clone();
                        this.pending_search_tasks.insert(query.clone());
                        crate::quick_add_window::run_quick_add_plugins(
                            Some(win),
                            vec![query.clone()],
                            None,
                            None,
                            None,
                            lists,
                            preferences,
                            move |created, failed, cx| {
                                let has_failure = !failed.is_empty();
                                let _ = win.update(cx, |view, window, cx| {
                                    view.pending_search_tasks.remove(&query);
                                    view.failed_search_tasks.extend(failed);
                                    if created {
                                        view.select(target, window, cx);
                                    }
                                });
                                if has_failure {
                                    crate::quick_add_window::notify_save_failure(cx);
                                }
                            },
                            cx,
                        );
                    } else if this.add_quick_task_with(query, None, None, None, cx) {
                        this.select(target, window, cx);
                    } else {
                        this.failed_search_tasks.push_back(query.clone());
                        crate::quick_add_window::notify_save_failure(cx);
                    }
                }
                SearchEvent::RunPluginCommand {
                    plugin_id,
                    command_id,
                    arg,
                } => {
                    PluginHost::run_command_async(
                        plugin_id.clone(),
                        command_id.clone(),
                        arg.clone(),
                        window,
                        cx,
                    );
                }
                SearchEvent::Dismissed => {}
            }
            cx.notify();
        })
        .detach();
        window.focus(&search.focus_handle(cx), cx);
        self.search = Some(search);
        cx.notify();
    }

    fn new_task(&mut self, _: &NewTask, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_add(window, cx);
    }

    /// A task from the Quick Add window.
    pub fn add_quick_task_with(
        &mut self,
        text: &str,
        date: Option<chrono::NaiveDate>,
        priority: Option<fern_core::Priority>,
        list: Option<Option<fern_core::Id>>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.todo.update(cx, |todo, cx| todo.try_add_quick_with(text, date, priority, list, cx))
    }

    /// Creates a task from a plugin-modified `beforeTaskCreate` draft.
    pub fn add_plugin_task_draft(
        &mut self,
        draft: fern_core::TaskDraft,
        top: bool,
        parent_id: Option<fern_core::Id>,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Err(err) = self.store.create_task_with_parent(draft, top, parent_id) {
            desktop_common::logging::log_error("plugin", format!("failed to create plugin-modified task: {err:#}"));
            return false;
        }
        crate::sticky_note::data_changed(cx.entity_id(), cx);
        true
    }

    /// Lists and user preferences (recognition + task defaults) for the Quick Add window.
    pub fn quick_add_context(&self) -> (Vec<fern_core::List>, fern_core::Preferences) {
        let archived = self.store.archived_list_ids().unwrap_or_default();
        let lists = self
            .store
            .lists()
            .unwrap_or_default()
            .into_iter()
            .filter(|l| !archived.contains(&l.id))
            .collect();
        let preferences = self.store.preferences().unwrap_or_default();
        (lists, preferences)
    }

    /// The add field of the task list, focused: New Task.
    pub fn quick_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(WindowRegistry::target(self.window_handle.window_id(), cx), Some(FocusedTarget::Task(_))) {
            self.expand_to_workspace(window, cx);
        }
        if self.select(Section::Tasks, window, cx) {
            self.todo.update(cx, |todo, cx| todo.focus_new_task(window, cx));
        }
    }

    fn search(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Section::Search, window, cx);
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        if self.section == Section::LifeClock {
            self.toggle_life_clock_rail(cx);
        } else {
            self.todo.update(cx, |todo, cx| todo.toggle_lists(cx));
        }
    }

    pub(crate) fn show_view(&mut self, view: fern_core::View, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused.is_some() && FocusedTarget::for_view(&view) != WindowRegistry::target(self.window_handle.window_id(), cx) {
            self.expand_to_workspace(window, cx);
        }
        if self.select(Section::Tasks, window, cx) {
            self.todo.update(cx, |todo, cx| todo.select_view(view, window, cx));
        }
    }

    pub(crate) fn open_statistics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.account_menu_open = false;
        self.statistics_open = true;
        self.sync_active_section(cx);
        self.focus.update(cx, |focus, cx| focus.open_stats_overview(cx));
        window.focus(&self.focus.focus_handle(cx), cx);
        self.sync_title_bar_appearance(cx);
        cx.notify();
    }

    fn apply_settings_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = &cx.global::<AppRuntime>().preferences;
        self.features = prefs.features;
        if self.dragging_rail.is_none() {
            self.rail_items = prefs.rail_items.clone();
        }
        if !self.section.enabled(self.features) {
            self.select(Section::Tasks, window, cx);
        }
        self.sync_title_bar_appearance(cx);
        cx.notify();
    }

    pub(crate) fn open_settings(&mut self, notes: Option<Rc<ReleaseNotes>>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(notes, None, window, cx);
    }

    fn sync_or_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if SyncController::cloud_needs_sign_in(cx) {
            self.open_settings_page(settings_window::Page::Cloud, window, cx);
        } else {
            AppRuntime::sync_now(cx);
        }
    }

    pub(crate) fn open_settings_page(
        &mut self,
        page: settings_window::Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_at(None, Some(page), window, cx);
    }

    fn open_settings_at(
        &mut self,
        notes: Option<Rc<ReleaseNotes>>,
        initial_page: Option<settings_window::Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.account_menu_open = false;
        if notes.is_some() {
            self.close_search(window, cx);
        }
        if let Some(settings) = WindowRegistry::settings(cx) {
            let reused = settings.update(cx, |settings, settings_window, cx| {
                if settings.is_closing() {
                    return false;
                }
                if let Some(notes) = notes.clone() {
                    settings.show_release_notes(notes, settings_window, cx);
                } else {
                    if let Some(page) = initial_page {
                        settings.set_page(page, cx);
                    }
                    settings_window.focus(&settings.focus_handle(cx), cx);
                }
                settings_window.activate_window();
                true
            });
            if matches!(reused, Ok(true)) {
                cx.notify();
                return;
            }
            WindowRegistry::set_settings(None, cx);
        }
        let sync_now_cb: Rc<dyn Fn(&mut App)> = Rc::new(AppRuntime::sync_now);
        let handle = match settings_window::open(
            self.store.clone(),
            notes,
            initial_page,
            sync_now_cb,
            window,
            cx,
        ) {
            Ok(handle) => handle,
            Err(err) => {
                desktop_common::logging::log_error("settings", format!("failed to open Settings: {err:#}"));
                return;
            }
        };
        AppRuntime::watch_settings(handle, cx);
        cx.notify();
    }

    /// Opens a task from a `fern://task/…` link or notice.
    pub fn open_task(&mut self, task: fern_core::Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused.is_some() {
            FocusedTarget::Task(task).open(cx);
            return;
        }
        if self.select(Section::Tasks, window, cx) {
            self.todo.update(cx, |todo, cx| {
                todo.open_task_in_all(task, cx);
            });
        }
    }

    /// Dispatches any parsed `fern://` deep link (`task` or `plugin`).
    pub fn open_deep_link(&mut self, link: DeepLink, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            DeepLink::Task(id) => self.open_task(id, window, cx),
            DeepLink::Plugin {
                plugin_id,
                command,
                params,
            } => {
                let arg = if params.is_empty() {
                    None
                } else if params.len() == 1 && params[0].0 == "arg" {
                    Some(params[0].1.clone())
                } else {
                    let map: serde_json::Map<String, serde_json::Value> = params
                        .into_iter()
                        .map(|(k, v)| (k, serde_json::Value::String(v)))
                        .collect();
                    Some(serde_json::Value::Object(map).to_string())
                };
                PluginHost::run_command_async(plugin_id, command, arg, window, cx);
            }
        }
    }

    fn dismiss_any_transient(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.draft_exit.is_some() {
            self.cancel_draft_exit(window, cx);
            return true;
        }
        if dismiss_plugin_modal(cx) {
            return true;
        }
        if self.cancel_rail_drag(window, cx) {
            return true;
        }
        if self.rail_menu.take().is_some() {
            cx.notify();
            return true;
        }
        if self.account_menu_open {
            self.set_account_menu(false, cx);
            return true;
        }
        if self.notices_open {
            self.set_notices_open(false, cx);
            return true;
        }
        if self.close_search(window, cx) {
            cx.notify();
            return true;
        }
        if self.statistics_open {
            if self.focus.update(cx, |focus, cx| focus.dismiss_transient(cx)) {
                return true;
            }
            self.statistics_open = false;
            self.focus.update(cx, |focus, cx| focus.close_stats(cx));
            self.sync_active_section(cx);
            self.sync_title_bar_appearance(cx);
            cx.notify();
            return true;
        }
        match &self.section {
            Section::Tasks | Section::Search => {
                self.todo.update(cx, |todo, cx| todo.dismiss_transient(window, cx))
            }
            Section::Calendar => {
                self.calendar.update(cx, |cal, cx| cal.try_dismiss_transient(window, cx))
            }
            Section::Horizons => {
                self.horizons.update(cx, |horizons, cx| horizons.dismiss_transient(window, cx))
            }
            Section::Matrix => {
                self.matrix.update(cx, |matrix, cx| matrix.try_dismiss_transient(window, cx))
            }
            Section::Habits => self.habits.update(cx, |habits, cx| habits.dismiss_transient(cx)),
            Section::Pomodoro => self.focus.update(cx, |focus, cx| focus.dismiss_transient(cx)),
            Section::Countdown => {
                self.countdown.update(cx, |countdown, cx| countdown.dismiss_transient(cx))
            }
            Section::LifeClock => {
                if self.life_clock.update(cx, |view, cx| view.dismiss_transient(cx)) {
                    true
                } else if self.life_clock_rail_hidden {
                    self.set_life_clock_rail_hidden(false, cx);
                    true
                } else {
                    false
                }
            }
            Section::Plugin { .. } => false,
        }
    }

    fn dismiss_transient(&mut self, _: &DismissTransient, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dismiss_any_transient(window, cx) {
            cx.propagate();
        }
    }

    fn minimize_window(&mut self, _: &MinimizeWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.dismiss_any_transient(window, cx) {
            return;
        }
        #[cfg(test)]
        {
            let _ = window;
            self.minimized_count += 1;
            cx.notify();
        }
        #[cfg(not(test))]
        if !crate::tray::hide_to_tray_if_enabled(window, cx) {
            window.minimize_window();
        }
    }

    pub(super) fn toggle_fullscreen(&mut self, _: &ToggleFullscreen, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        self.title_bar.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::touch::begin_frame(window);
        self.sync_window_title(window, cx);
        let theme = cx.theme().clone();
        if !cx.has_active_drag() && self.dragging_rail.take().is_some()
            && let Some(origin) = self.rail_drag_origin.take()
        {
            self.rail_items = origin;
        }
        let this = cx.entity().downgrade();
        let on_select = move |section, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.select(section, window, cx)).ok();
        };
        let hover_target = cx.entity().downgrade();
        let menu_target = cx.weak_entity();
        let on_context = move |section, at, cx: &mut App| {
            let target = match section {
                Section::Calendar => FocusedTarget::Calendar,
                Section::Pomodoro => FocusedTarget::Focus,
                _ => return,
            };
            let _ = menu_target.update(cx, |this, cx| {
                this.rail_menu = Some((target, at));
                this.nav_hovered = None;
                cx.notify();
            });
        };
        let on_nav_hover = move |section: Section, hovered: bool, cx: &mut App| {
            hover_target
                .update(cx, |this, cx| {
                    let now = if hovered {
                        Some(section)
                    } else {
                        this.nav_hovered.take().filter(|s| s != &section)
                    };
                    if this.nav_hovered != now {
                        this.nav_hovered = now;
                        cx.notify();
                    }
                })
                .ok();
        };
        let on_start_rail_drag = {
            let this = cx.entity().downgrade();
            move |section, cx: &mut App| {
                this.update(cx, |this, cx| this.start_rail_drag(section, cx)).ok();
            }
        };
        let on_avatar = cx.listener(|this, _, _, cx| this.set_account_menu(!this.account_menu_open, cx));
        let avatar_badge = cx
            .try_global::<desktop_common::sync::LiveCloudSnapshot>()
            .map(|g| &g.0)
            .filter(|s| s.signed_in)
            .map(|snap| {
                let status = theme.status();
                let dot = if matches!(self.sync.read(cx).sync, crate::sync::SyncStatus::Failed(_)) {
                    Some(status.error)
                } else {
                    match snap.realtime {
                        desktop_common::sync::RealtimeStatus::Live => Some(status.success),
                        desktop_common::sync::RealtimeStatus::Connecting => Some(status.warning),
                        desktop_common::sync::RealtimeStatus::Disconnected => None,
                        desktop_common::sync::RealtimeStatus::SessionExpired => Some(status.error),
                    }
                };
                sidebar::AvatarBadge {
                    initials: Some(snap.initials.clone()),
                    status_dot: dot,
                    tooltip: Some(if snap.display_name.trim().is_empty() {
                        snap.email.clone()
                    } else {
                        format!("{} ({})", snap.display_name, snap.email)
                    }),
                }
            })
            .unwrap_or_default();
        let account_menu = self.account_menu_open.then(|| {
            PopoverAttachment::new(Placement::RightTop, self.render_account_menu(window, cx)).into_any_element()
        });
        let features = self.features;
        let syncing = matches!(self.sync.read(cx).sync, crate::sync::SyncStatus::Running);
        let sync_finished = ui::motion::change(
            "sync-finished", syncing, std::time::Duration::from_millis(940), window, cx,
        ).is_some_and(|(previous, _)| previous && matches!(self.sync.read(cx).sync, crate::sync::SyncStatus::Done(_)));
        let sync_button = self.sync.read(cx).has_sync_config.then(|| sidebar::SyncButton {
            running: syncing,
            confirmed: sync_finished,
            tooltip: self.sync.read(cx).sync_tooltip(i18n::t(cx), cx),
            failed: matches!(self.sync.read(cx).sync, crate::sync::SyncStatus::Failed(_)),
            on_click: Box::new(cx.listener(|this, _, window, cx| this.sync_or_sign_in(window, cx))),
        });
        let bell_panel = if self.notices_open {
            Some(self.render_notices(cx))
        } else if WindowRegistry::settings(cx).is_none() && self.search.is_none() && !self.account_menu_open {
            self.render_update_notice(cx)
        } else {
            None
        };
        let bell = sidebar::Bell {
            unread: self.reminders.read(cx).notices.unread,
            on_click: Box::new(cx.listener(|this, _, _, cx| {
                this.update_notice = None;
                let open = !this.notices_open;
                this.set_notices_open(open, cx)
            })),
            menu: bell_panel.map(|panel| PopoverAttachment::new(Placement::RightBottom, panel).into_any_element()),
        };

        let main_panel = if !self.statistics_open {
            let focus_clock = self.timer.read(cx).running_clock();
            let plugin_view_entity = if let Section::Plugin {
                ref plugin_id,
                ref view_id,
            } = self.section
            {
                self.plugin_views
                    .get(&(plugin_id.to_string(), view_id.to_string()))
                    .cloned()
            } else {
                None
            };
            let hide_rail = self.focused.is_some() || (self.section == Section::LifeClock && self.life_clock_rail_hidden);
            let rail = (!hide_rail).then(|| {
                sidebar::render(
                    &self.section,
                    self.nav_hovered.as_ref(),
                    &self.rail_items,
                    self.dragging_rail.as_ref(),
                    &self.rail_scroll,
                    on_nav_hover,
                    on_select,
                    on_context,
                    on_start_rail_drag,
                    on_avatar,
                    avatar_badge,
                    account_menu,
                    bell,
                    sync_button,
                    focus_clock,
                    features,
                    window,
                    cx,
                )
            });
            let body = if let Some(widget) = self.builtin_section(&self.section) {
                div().flex_1().min_w_0().h_full().child(widget.render_section())
            } else {
                let mut el = div().flex_1().min_w_0().h_full();
                if let Some(view) = plugin_view_entity {
                    el = el.child(view);
                }
                el
            };
            Some((rail, body))
        } else {
            None
        };

        let content = h_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .key_context("Workspace")
            .on_action(cx.listener(|this, _: &crate::actions::OpenInNewWindow, window, cx| {
                if let Some(target) = this.selected_window_target(window, cx) {
                    target.open(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::actions::CloseWindow, window, cx| {
                if this.prepare_close(window, cx) {
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(Self::minimize_window))
            .on_action(cx.listener(Self::toggle_fullscreen))
            .on_action(cx.listener(Self::new_task))
            .on_action(cx.listener(Self::search))
            .on_action(cx.listener(|this, _: &SyncNow, window, cx| this.sync_or_sign_in(window, cx)))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                this.open_settings_page(settings_window::Page::Shortcuts, window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(None, window, cx)))
            .on_action(cx.listener(|this, _: &ShowAll, window, cx| this.show_view(fern_core::View::All, window, cx)))
            .on_action(cx.listener(|this, _: &ShowInbox, window, cx| this.show_view(fern_core::View::Inbox, window, cx)))
            .on_action(cx.listener(|this, _: &ShowToday, window, cx| this.show_view(fern_core::View::Today, window, cx)))
            .on_action(cx.listener(|this, _: &ShowTomorrow, window, cx| {
                this.show_view(fern_core::View::Tomorrow, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowNext7Days, window, cx| {
                this.show_view(fern_core::View::Next7Days, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowCompleted, window, cx| {
                this.show_view(fern_core::View::Completed, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowWontDo, window, cx| {
                this.show_view(fern_core::View::WontDo, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowTrash, window, cx| {
                this.show_view(fern_core::View::Trash, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoToHorizons, window, cx| {
                if this.features.horizons && desktop_common::calendar::horizons_enabled(cx) {
                    this.select(Section::Horizons, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &GoToSummary, window, cx| {
                if this.features.tasks {
                    this.show_view(fern_core::View::Summary, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrintList, _, cx| {
                if matches!(this.section, Section::Tasks | Section::Search) {
                    this.todo.update(cx, |todo, cx| todo.print_list(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &PrintDetail, _, cx| {
                if matches!(this.section, Section::Tasks | Section::Search) {
                    this.todo.update(cx, |todo, cx| todo.print_selected_detail(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &TogglePause, _, cx| {
                this.timer.update(cx, |focus, cx| focus.toggle_pause_or_start(cx));
            }))
            .on_action(cx.listener(|this, _: &StartStop, window, cx| {
                this.timer.update(cx, |focus, cx| focus.start_or_end(window, cx));
            }))
            .items_start()
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .when(self.statistics_open, |el| el.child(div().size_full().child(self.focus.clone())))
            .when_some(main_panel, |el, (rail, body)| el.children(rail).child(body))
            .when_some(self.search.clone(), |el, search| {
                let entry = ui::motion::ease(ui::motion::enter("search-scrim", ui::motion::FAST, window, cx));
                let scrim_opacity = (if theme.is_dark() { 0.50 } else { 0.35 }) * (0.25 + 0.75 * entry);
                el.child(
                    div()
                        .id("search-modal-backdrop")
                        .debug_selector(|| "search-modal-backdrop".to_owned())
                        .absolute()
                        .inset_0()
                        .pt(px(120.))
                        .px_4()
                        .flex()
                        .items_start()
                        .justify_center()
                        .bg(gpui::black().opacity(scrim_opacity))
                        .occlude()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_search(window, cx);
                            }),
                        )
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_search(window, cx);
                            }),
                        )
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(ui::motion::scrim(scrim_opacity))
                        .child(search),
                )
            });
        let root = v_flex()
            .relative()
            .size_full()
            .on_action(cx.listener(Self::dismiss_transient))
            .on_drag_move(cx.listener(Self::move_rail_drag))
            .capture_any_mouse_up(cx.listener(Self::finish_rail_drag_up))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(Self::finish_rail_drag_up))
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .children(self.focused_header(window, cx))
            .child(content)
            .children(desktop_common::celebration::overlay(window, cx))
            .when(self.focused.is_none(), |el| el.child(self.title_bar.clone()))
            .children(self.render_rail_menu(cx))
            .children(self.render_active_alerts(window, cx))
            .child(render_plugin_overlays(window, cx))
            .child(ui::motion::PanelExits)
            .children(self.render_draft_exit(window, cx))
            .children(crate::task_detail::render_text_conflict(window, cx))
            // A ring under a finger held long enough: lifting it opens the context menu.
            .when_some(crate::touch::held(), |el, at| {
                let accent = theme.colors().accent;
                el.child(
                    div()
                        .absolute()
                        .left(at.x - px(24.))
                        .top(at.y - px(24.))
                        .size(px(48.))
                        .rounded_full()
                        .border_2()
                        .border_color(accent)
                        .bg(accent.opacity(0.15)),
                )
            });
        title_bar::window_frame(root, window, cx)
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
