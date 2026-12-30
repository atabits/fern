//! The original's system-wide Quick Add: a floating launcher over every window that adds a task
//! without bringing the app forward, with live date recognition, quick date chips, priority,
//! and list selection. Enter adds the task, Escape dismisses it. A blur closes an empty launcher.

use chrono::{Duration, Local, NaiveDate, NaiveTime};
use fern_core::{Id, List, Preferences, Priority};
use gpui::{
    Entity, FocusHandle, Focusable as _, WindowBounds, WindowHandle,
    WindowKind, WindowOptions,
};
use ui::prelude::*;

use crate::actions::{CloseWindow, DismissTransient};
use crate::app_view::AppView;
use crate::window_registry::WindowRegistry;
use crate::window_router::WindowRouter;
use crate::i18n;
use crate::lists_panel;
use crate::task_rows;
use crate::text_input::{Cancelled, Changed, Mode, MultiLinePasted, Submitted, TextInput};

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 118.;

/// The open Quick Add window, which the shortcut brings back rather than opening another.
pub fn open(cx: &mut App) {
    if let Some(open) = WindowRegistry::quick_add(cx)
        && open.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let Some(main) = WindowRouter::ensure(cx) else { return };
    let linux = cfg!(any(target_os = "linux", target_os = "freebsd"));
    // Centered, a third of the way down the screen, as launchers sit.
    // Fixed Linux windows are scaled centrally. The other backends use a
    // resizable popup and need the launcher's native size here.
    let factor = if linux { 1. } else { desktop_common::zoom::UiZoom::factor_in(cx) };
    let bounds = desktop_common::window_chrome::launcher_bounds(WIDTH * factor, HEIGHT * factor, 1.0 / 3.0, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: linux.then(|| gpui::TitlebarOptions {
            title: Some(i18n::t(cx).global_quick_add.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: linux.then_some(gpui::WindowDecorations::Client),
        is_resizable: !linux,
        kind: if linux { WindowKind::Normal } else { WindowKind::PopUp },
        app_id: Some(desktop_common::app_id()),
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| cx.new(|cx| QuickAddWindow::new(main, window, cx))) {
        Ok(handle) => {
            handle.update(cx, |_, window, _| window.activate_window()).ok();
            WindowRegistry::set_quick_add(Some(handle), cx);
        }
        Err(err) => desktop_common::logging::log_error("quick_add", format!("failed to open Quick Add: {err:#}")),
    }
}

pub struct QuickAddWindow {
    focus: FocusHandle,
    input: Entity<TextInput>,
    lists: Vec<List>,
    preferences: Preferences,
    picked_date: Option<NaiveDate>,
    date_picked_by_user: bool,
    parsed_due: Option<(NaiveDate, Option<NaiveTime>)>,
    parsed_deadline: Option<NaiveDate>,
    parsed_horizon: Option<fern_core::Horizon>,
    parsed_repeat: bool,
    parsed_tags: Vec<String>,
    parsed_priority: Option<Priority>,
    parsed_list: Option<Id>,
    batch_lines: Vec<String>,
    submitting: bool,
    save_failed: bool,
    priority: Priority,
    /// `None` means Inbox; `Some(id)` targets a specific list.
    list_id: Option<Id>,
}

impl gpui::Focusable for QuickAddWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl QuickAddWindow {
    fn new(main: WindowHandle<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        desktop_common::sticky_windows::set_topmost(window, true);
        if window.is_resizable() {
            cx.observe_global_in::<desktop_common::zoom::UiZoom>(window, |_, window, _| {
                window.resize(gpui::size(px(WIDTH), px(HEIGHT)));
            }).detach();
        }
        let focus = cx.focus_handle();
        let (lists, preferences) = main
            .read_with(cx, |view, _| view.quick_add_context())
            .unwrap_or_default();
        let today = Local::now().date_naive();
        let picked_date = preferences
            .task_defaults
            .date
            .map(|d| d.date_with_week_start(today, preferences.week_start));
        let priority = preferences.task_defaults.priority;
        let list_id = preferences
            .default_list
            .filter(|id| lists.iter().any(|l| l.id == *id));
        let strings = i18n::t(cx);
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.add_task, cx).intercept_multiline_paste());
        cx.subscribe_in(&input, window, |this, _, Submitted(_), window, cx| {
            this.submit(window, cx);
        })
        .detach();
        cx.subscribe(&input, |this, _, MultiLinePasted(lines), cx| {
            this.save_failed = false;
            this.batch_lines = lines
                .iter()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect();
            cx.notify();
        })
        .detach();
        cx.subscribe(&input, |this, _, _: &Changed, cx| {
            this.save_failed = false;
            this.batch_lines.clear();
            this.update_parsed_due(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&input, window, |this, _, _: &Cancelled, window, cx| this.dismiss(window, cx)).detach();
        // A blur is only a dismissal while the launcher is empty. Keep
        // failed batch lines and in-flight submissions in their own window.
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && !this.has_draft(cx) {
                close(window, cx);
            }
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.upgrade().is_none_or(|qa| !qa.read(cx).submitting)
        });
        window.focus(&input.focus_handle(cx), cx);
        Self {
            focus,
            input,
            lists,
            preferences,
            picked_date,
            date_picked_by_user: false,
            parsed_due: None,
            parsed_deadline: None,
            parsed_horizon: None,
            parsed_repeat: false,
            parsed_tags: Vec::new(),
            parsed_priority: None,
            parsed_list: None,
            batch_lines: Vec::new(),
            submitting: false,
            save_failed: false,
            priority,
            list_id,
        }
    }

    fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    fn has_draft(&self, cx: &App) -> bool {
        self.submitting || !self.batch_lines.is_empty() || !self.input.read(cx).text().trim().is_empty()
    }

    pub(crate) fn dismiss(&self, window: &mut Window, cx: &mut App) {
        if !self.submitting {
            window.defer(cx, close);
        }
    }

    pub(crate) fn prepare_exit(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_draft(cx) {
            return true;
        }
        window.activate_window();
        self.focus_input(window, cx);
        false
    }

    fn update_parsed_due(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_owned();
        let today = Local::now().date_naive();
        let list_names = fern_core::quick_add::list_match_candidates(&self.lists);
        let recognize_horizons =
            self.preferences.features.horizons && crate::calendar::horizons_enabled(cx);
        let parsed = fern_core::parse_quick_add_with_horizons(
            &text,
            today,
            &list_names,
            self.preferences.recognition,
            recognize_horizons,
        );
        self.parsed_due = parsed.due_date.map(|d| (d, parsed.due_time));
        self.parsed_deadline = parsed.deadline;
        self.parsed_horizon = parsed.horizon;
        self.parsed_repeat = parsed.repeat.is_some();
        self.parsed_tags = parsed.tags;
        self.parsed_priority = parsed.priority.filter(|p| *p != Priority::None);
        self.parsed_list = parsed
            .list
            .as_deref()
            .and_then(|tok| fern_core::quick_add::resolve_list_id(tok, &self.lists));
        self.input.update(cx, |input, cx| input.set_highlights(parsed.spans, cx));
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.submitting {
            return;
        }
        let lines: Vec<String> = if !self.batch_lines.is_empty() {
            self.batch_lines.iter()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect()
        } else {
            let text = self.input.read(cx).text().trim().to_owned();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![text]
            }
        };
        if lines.is_empty() {
            self.focus_input(window, cx);
            return;
        }
        let date = if !self.date_picked_by_user && self.parsed_horizon.is_some() {
            None
        } else {
            self.picked_date
        };
        let priority = (self.priority != Priority::None).then_some(self.priority);
        let list = Some(self.list_id);
        if desktop_common::plugin_bus::PluginHooksGlobal::global(cx)
            .is_some_and(|hooks| hooks.is_active())
        {
            let handle = window.window_handle().downcast::<QuickAddWindow>();
            let original_text = self.input.read(cx).text().to_owned();
            let original_batch = self.batch_lines.clone();
            // Keep the source lines stable until we know which ones committed.
            self.input.update(cx, |input, cx| input.set_read_only(true, cx));
            self.submitting = true;
            cx.notify();
            run_quick_add_plugins(
                None, lines, date, priority, list, self.lists.clone(), self.preferences.clone(),
                move |_, failed, cx| {
                    let has_failure = !failed.is_empty();
                    let delivered = handle.is_some_and(|handle| handle.update(cx, |qa, window, cx| {
                        qa.submitting = false;
                        qa.input.update(cx, |input, cx| input.set_read_only(false, cx));
                        if qa.input.read(cx).text() == original_text && qa.batch_lines == original_batch {
                            qa.finish_submit(failed, window, cx);
                        } else {
                            if has_failure {
                                notify_save_failure(cx);
                            }
                            cx.notify();
                        }
                    }).is_ok());
                    if !delivered && has_failure {
                        notify_save_failure(cx);
                    }
                },
                cx,
            );
            return;
        }
        let Some(workspace) = WindowRouter::ensure(cx) else {
            self.finish_submit(lines, window, cx);
            return;
        };
        let failed = workspace.update(cx, |view, _, cx| {
            lines.iter()
                .filter(|line| !view.add_quick_task_with(line, date, priority, list, cx))
                .cloned()
                .collect()
        }).unwrap_or(lines);
        self.finish_submit(failed, window, cx);
    }

    fn finish_submit(&mut self, failed: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if failed.is_empty() {
            close(window, cx);
            return;
        }
        // Only retry unsaved lines. A retry of a partial batch must not create
        // another copy of a task that was already committed.
        if !self.batch_lines.is_empty() {
            self.batch_lines = failed;
        }
        self.save_failed = true;
        self.focus_input(window, cx);
        cx.notify();
    }

    fn toggle_date(&mut self, target: NaiveDate, cx: &mut Context<Self>) {
        self.date_picked_by_user = true;
        self.picked_date = if self.picked_date == Some(target) { None } else { Some(target) };
        cx.notify();
    }

    fn cycle_priority(&mut self, cx: &mut Context<Self>) {
        self.priority = match self.priority {
            Priority::None => Priority::Low,
            Priority::Low => Priority::Medium,
            Priority::Medium => Priority::High,
            Priority::High => Priority::None,
        };
        cx.notify();
    }

    fn cycle_list(&mut self, cx: &mut Context<Self>) {
        let options = task_ui::project_picker::active_project_options(&self.lists, None);
        if options.is_empty() {
            self.list_id = None;
            cx.notify();
            return;
        }
        self.list_id = match self.list_id {
            None => Some(options[0].id),
            Some(current) => options
                .iter()
                .position(|opt| opt.id == current)
                .and_then(|i| options.get(i + 1))
                .map(|opt| opt.id),
        };
        cx.notify();
    }
}

fn close(window: &mut Window, cx: &mut App) {
    if WindowRegistry::quick_add(cx).is_some_and(|handle| handle.window_id() == window.window_handle().window_id()) {
        WindowRegistry::set_quick_add(None, cx);
    }
    window.remove_window();
}

impl Render for QuickAddWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let strings = i18n::t(cx);
        let today = Local::now().date_naive();
        let tomorrow = today + Duration::days(1);
        let next_week = fern_core::next_week_date(today, self.preferences.week_start);
        let batch_count = self.batch_lines.len();
        let has_text = batch_count > 0 || !self.input.read(cx).text().trim().is_empty();
        let add_label: SharedString = if batch_count > 0 {
            format!("{} ({batch_count})", strings.add).into()
        } else {
            strings.add.into()
        };
        let chip_due = (self.date_picked_by_user || self.parsed_horizon.is_none())
            .then_some(self.picked_date)
            .flatten();
        let shown_due = self.parsed_due.or_else(|| chip_due.map(|d| (d, None)));
        let shown_horizon = shown_due.is_none().then_some(self.parsed_horizon).flatten();
        let show_repeat_only = shown_due.is_none() && shown_horizon.is_none() && self.parsed_repeat;

        let entrance = ui::motion::ease(ui::motion::enter("capture", ui::motion::FAST, window, cx));
        let badges = self.save_failed || shown_due.is_some() || shown_horizon.is_some() || self.parsed_repeat
            || self.parsed_deadline.is_some() || !self.parsed_tags.is_empty() || batch_count > 0;
        let badge_t = ui::motion::value("capture-tags", f32::from(badges), ui::motion::NORMAL, window, cx);
        let date_selection = ui::motion::Indicator::default();
        let date_chip = |id: &'static str, label: &'static str, date: NaiveDate, cx: &mut Context<Self>| {
            let active = chip_due == Some(date);
            h_flex()
                .id(id)
                .debug_selector(move || id.to_owned())
                .h(px(24.))
                .px_2()
                .rounded(px(5.))
                .cursor_pointer()
                .when(active, |el| el.relative().child(date_selection.marker()))
                .hover(|s| s.bg(theme.colors().ghost_element_hover))
                .tooltip(Tooltip::text(desktop_common::calendar::format_date(date, strings, cx)))
                .child(Label::new(label).size(LabelSize::XSmall).color(if active { Color::Accent } else { Color::Muted }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.toggle_date(date, cx);
                    this.focus_input(window, cx);
                }))
        };

        let effective_list = self.parsed_list.or(self.list_id);
        let list_tree = fern_core::ListTree::build(&self.lists);
        let (list_label, list_tip, list_icon, list_color) =
            match effective_list.and_then(|id| self.lists.iter().find(|l| l.id == id)) {
                Some(list) => {
                    let path = list_tree.path_label(list.id, " / ");
                    (
                        SharedString::from(list.name.clone()),
                        SharedString::from(path),
                        IconName::List,
                        lists_panel::color(list.color.as_deref(), cx),
                    )
                }
                None => (
                    SharedString::new_static(strings.inbox),
                    SharedString::new_static(strings.inbox),
                    IconName::Inbox,
                    theme.colors().icon_muted,
                ),
            };

        let effective_priority = self.parsed_priority.unwrap_or(self.priority);
        let priority_color = task_rows::priority_color(effective_priority, &theme).unwrap_or(theme.colors().icon_muted);
        let priority_color = ui::motion::color("capture-priority", priority_color, ui::motion::NORMAL, window, cx);
        let list_color = ui::motion::color("capture-list", list_color, ui::motion::NORMAL, window, cx);
        let priority_tip = match effective_priority {
            Priority::High => strings.priority_high,
            Priority::Medium => strings.priority_medium,
            Priority::Low => strings.priority_low,
            Priority::None => strings.filter_priority,
        };

        let root = v_flex()
            .size_full()
            .opacity(0.5 + 0.5 * entrance)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &DismissTransient, window, cx| this.dismiss(window, cx)))
            .p_4()
            .pt_2()
            .gap_1()
            .bg(theme.colors().elevated_surface_background)
            .border_1()
            .border_color(theme.colors().border)
            .text_color(theme.colors().text)
            .child(
                h_flex()
                    .flex_none()
                    .h(px(34.))
                    .gap_3()
                    .text_size(px(16.))
                    .child(Icon::new(IconName::Plus).color(Color::Accent).rotate(-0.2 * (1. - entrance)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .debug_selector(|| "qa-input".to_owned())
                            .child(self.input.clone()),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .h(px(22. * badge_t)).opacity(badge_t)
                    .w_full()
                    .pl(px(28.))
                    .gap_1p5()
                    .items_center()
                    .overflow_hidden()
                    .debug_selector(|| "qa-badges".to_owned())
                    .when(self.save_failed, |el| {
                        el.child(Label::new(strings.task_save_failed).color(Color::Error).truncate())
                    })
                    .when_some(shown_due, |el, (date, time)| {
                            let (label, _) = task_rows::due_label(date, time, today, strings, cx);
                            el.child(
                                h_flex()
                                    .flex_none()
                                    .gap_1()
                                    .px_2()
                                    .h(px(22.))
                                    .rounded(px(5.))
                                    .bg(theme.colors().accent.opacity(0.12))
                                    .child(Icon::new(IconName::CalendarDays).size(IconSize::XSmall).color(Color::Accent))
                                    .when(self.parsed_repeat, |el| {
                                        el.child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Accent))
                                    })
                                    .child(Label::new(label).size(LabelSize::XSmall).color(Color::Accent)),
                            )
                        })
                        .when_some(shown_horizon, |el, horizon| {
                            let label = crate::calendar::format_horizon_badge(horizon, strings);
                            el.child(
                                h_flex()
                                    .flex_none()
                                    .gap_1()
                                    .px_2()
                                    .h(px(22.))
                                    .rounded(px(5.))
                                    .bg(theme.colors().accent.opacity(0.12))
                                    .child(Icon::new(IconName::FernHorizons).size(IconSize::XSmall).color(Color::Accent))
                                    .when(self.parsed_repeat, |el| {
                                        el.child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Accent))
                                    })
                                    .child(Label::new(label).size(LabelSize::XSmall).color(Color::Accent)),
                            )
                        })
                        .when_some(self.parsed_deadline, |el, dl| {
                            let (label, overdue) = task_rows::due_label(dl, None, today, strings, cx);
                            let conflict = shown_due.is_some_and(|(d, _)| d > dl)
                                || shown_horizon.is_some_and(|h| h.conflicts_with_deadline(dl));
                            let (fg, bg) = if overdue {
                                (Color::Error, theme.status().error.opacity(0.14))
                            } else if conflict {
                                (Color::Warning, theme.status().warning.opacity(0.14))
                            } else {
                                (Color::Muted, theme.colors().element_hover)
                            };
                            el.child(
                                h_flex()
                                    .flex_none()
                                    .gap_1()
                                    .px_2()
                                    .h(px(22.))
                                    .rounded(px(5.))
                                    .bg(bg)
                                    .child(Icon::new(IconName::Target).size(IconSize::XSmall).color(fg))
                                    .child(Label::new(label).size(LabelSize::XSmall).color(fg)),
                            )
                        })
                        .children(self.parsed_tags.iter().take(3).map(|tag| {
                            h_flex()
                                .flex_none()
                                .max_w(px(130.))
                                .px_1p5()
                                .h(px(22.))
                                .rounded(px(5.))
                                .bg(theme.colors().element_hover)
                                .child(
                                    Label::new(format!("#{tag}"))
                                        .size(LabelSize::XSmall)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                        }))
                        .when(batch_count > 0, |el| {
                            el.child(
                                h_flex()
                                    .id("qa-batch-pill")
                                    .flex_none()
                                    .h(px(22.))
                                    .px_1p5()
                                    .gap_1()
                                    .rounded(px(4.))
                                    .bg(theme.colors().accent.opacity(0.14))
                                    .child(
                                        Label::new(strings.batch_selected.replace("{n}", &batch_count.to_string()))
                                            .size(LabelSize::XSmall)
                                            .color(Color::Accent),
                                    )
                                    .child(
                                        IconButton::new("qa-batch-clear", IconName::X)
                                            .disabled(self.submitting)
                                            .size(px(16.))
                                            .icon_size(IconSize::XSmall)
                                            .icon_color(Color::Accent)
                                            .tooltip(Tooltip::text(strings.clear))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.batch_lines.clear();
                                                this.focus_input(window, cx);
                                                cx.notify();
                                            })),
                                    ),
                            )
                        })
                        .when(show_repeat_only, |el| {
                            el.child(
                                h_flex()
                                    .flex_none()
                                    .h(px(22.))
                                    .px_1p5()
                                    .rounded(px(4.))
                                    .bg(theme.colors().accent.opacity(0.12))
                                    .child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Accent)),
                            )
                        }),
            )
            .child(
                h_flex()
                    .flex_none()
                    .mt_auto()
                    .gap_1p5()
                    .items_center()
                    .relative()
                    .child(date_selection.background("capture-date".into(), theme.colors().accent.opacity(0.15), None, px(5.)))
                    .child(date_chip("qa-today", strings.today, today, cx))
                    .child(date_chip("qa-tomorrow", strings.tomorrow, tomorrow, cx))
                    .child(date_chip("qa-next-week", strings.next_week, next_week, cx))
                    .child(
                        div()
                            .debug_selector(|| "qa-priority".to_owned())
                            .child(
                                IconButton::new("qa-priority", task_rows::priority_button_icon(effective_priority))
                                    .aria_label(priority_tip)
                                    .size(px(24.))
                                    .icon_size(IconSize::Small)
                                    .icon_color(priority_color)
                                    .tooltip(Tooltip::text(priority_tip))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cycle_priority(cx);
                                        this.focus_input(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("qa-list")
                            .debug_selector(|| "qa-list".to_owned())
                            .h(px(24.))
                            .px_2()
                            .gap_1()
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.colors().ghost_element_hover))
                            .tooltip(Tooltip::text(list_tip))
                            .child(Icon::new(list_icon).size(IconSize::XSmall).color(list_color))
                            .child(Label::new(list_label).size(LabelSize::XSmall).color(Color::Muted).truncate())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cycle_list(cx);
                                this.focus_input(window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("qa-submit-wrap")
                            .debug_selector(|| "qa-submit".to_owned())
                            .when(!has_text, |el| {
                                el.on_click(cx.listener(|this, _, window, cx| {
                                    this.focus_input(window, cx);
                                }))
                            })
                            .child(
                                Button::new("qa-submit", add_label)
                                    .variant(ButtonVariant::Primary)
                                    .size(ButtonSize::Sm)
                                    .disabled(!has_text || self.submitting)
                                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                            ),
                    ),
            );
        desktop_common::layout::linux_window_frame(root, px(10.), window, cx)
    }
}

pub(crate) fn active_hook_manager(cx: &App) -> Option<plugin_ui::PluginManager> {
    let host = plugin_ui::PluginHost::global(cx)?;
    if host.is_safe_mode() {
        return None;
    }
    let has_hook = host.plugins().iter().any(|p| {
        p.enabled
            && p.manifest
                .permissions
                .contains(&plugin_ui::Permission::HooksIntercept)
    });
    if !has_hook {
        return None;
    }
    host.manager().cloned()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_quick_add_plugins(
    origin: Option<WindowHandle<AppView>>,
    lines: Vec<String>,
    date: Option<NaiveDate>,
    priority: Option<Priority>,
    list: Option<Option<Id>>,
    lists: Vec<List>,
    preferences: Preferences,
    on_finished: impl FnOnce(bool, Vec<String>, &mut App) + 'static,
    cx: &mut App,
) {
    use desktop_common::plugin_bus::{QuickAddCreation, run_quick_add_hooks_with_parent};
    run_quick_add_hooks_with_parent(
        lines,
        date,
        priority,
        list,
        lists,
        preferences,
        cx,
        move |item, parent_id, cx| {
            let target = origin.filter(|handle| WindowRegistry::workspaces(cx).contains(handle))
                .or_else(|| WindowRouter::ensure(cx));
            let Some(target) = target else { return false };
            target.update(cx, |view, _, cx| match item {
                QuickAddCreation::Draft { draft, top } => view.add_plugin_task_draft(*draft, top, parent_id, cx),
                QuickAddCreation::RawLine(line) => view.add_quick_task_with(&line, date, priority, list, cx),
            }).unwrap_or(false)
        },
        on_finished,
    );
}

pub(crate) fn notify_save_failure(cx: &mut App) {
    use desktop_common::plugin_bus::{PluginBus, ToastLevel};
    let message = i18n::t(cx).task_save_failed;
    PluginBus::update(cx, |bus| {
        bus.push_toast("quick_add", message, ToastLevel::Error, chrono::Utc::now().timestamp_millis());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[gpui::test]
    fn quick_add_transform_timeout_allows_retry(cx: &mut gpui::TestAppContext) {
        check_hook_timeout(cx, true);
    }

    #[gpui::test]
    fn quick_add_creation_timeout_allows_dismissal(cx: &mut gpui::TestAppContext) {
        check_hook_timeout(cx, false);
    }

    fn check_hook_timeout(cx: &mut gpui::TestAppContext, transform: bool) {
        use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
        use std::sync::Arc;

        cx.update(theme::init);
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let main = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
        let launcher = cx.add_window(|window, cx| QuickAddWindow::new(main, window, cx));
        cx.update(|cx| {
            WindowRegistry::set_quick_add(Some(launcher), cx);
            PluginHooksGlobal::set_global(PluginHooksGlobal::new(
                Arc::new(move |draft| {
                    if !transform && draft["title"] == "Pending" {
                        return Err(std::sync::mpsc::RecvTimeoutError::Timeout.into());
                    }
                    Ok(Decision::Allow)
                }),
                Arc::new(|_| Ok(Decision::Allow)),
                Arc::new(move |line| {
                    if transform && line == "Pending" {
                        return Err(std::sync::mpsc::RecvTimeoutError::Timeout.into());
                    }
                    Ok(Decision::Allow)
                }),
            ), cx);
        });
        launcher.update(cx, |qa, window, cx| {
            qa.batch_lines = vec!["Saved".into(), "Pending".into(), "Unprocessed".into()];
            qa.submit(window, cx);
            assert!(qa.input.read(cx).is_read_only());
        }).unwrap();
        cx.run_until_parked();
        assert_eq!(store.tasks().unwrap().len(), 1);
        assert!(!cx.update(crate::shutdown::ExitCoordinator::quit));
        launcher.update(cx, |qa, window, cx| {
            assert!(qa.save_failed && !qa.submitting);
            assert_eq!(qa.batch_lines, ["Pending", "Unprocessed"]);
            assert!(!qa.input.read(cx).is_read_only());
            PluginHooksGlobal::clear_global(cx);
            if transform {
                qa.submit(window, cx);
            } else {
                qa.dismiss(window, cx);
            }
        }).unwrap();
        cx.run_until_parked();
        assert!(cx.read(WindowRegistry::quick_add).is_none());
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), if transform { 3 } else { 1 });
        assert_eq!(tasks.iter().filter(|task| task.title == "Saved").count(), 1);
        assert!(cx.update(crate::shutdown::ExitCoordinator::quit));
    }

    #[gpui::test]
    fn quick_add_keeps_cancelled_prompt_lines_for_retry(cx: &mut gpui::TestAppContext) {
        use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
        use std::sync::Arc;

        cx.update(theme::init);
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let main = cx.add_window(|window, cx| AppView::new(store.clone(), false, window, cx));
        let launcher = cx.add_window(|window, cx| QuickAddWindow::new(main, window, cx));
        cx.update(|cx| {
            WindowRegistry::set_quick_add(Some(launcher), cx);
            PluginHooksGlobal::set_global(PluginHooksGlobal::new(
                Arc::new(|draft| Ok(if draft["title"] == "Changed" {
                    Decision::Cancel(String::new())
                } else {
                    Decision::Allow
                })),
                Arc::new(|_| Ok(Decision::Allow)),
                Arc::new(|line| Ok(match line.as_str() {
                    Some("Prompt") => Decision::Cancel(String::new()),
                    Some("Original") => Decision::Modify("Changed".into()),
                    _ => Decision::Allow,
                })),
            ), cx);
        });
        launcher.update(cx, |qa, window, cx| {
            qa.input.update(cx, |input, cx| input.set_text("Prompt", cx));
            qa.submit(window, cx);
        }).unwrap();
        cx.run_until_parked();
        assert!(store.tasks().unwrap().is_empty());
        assert_eq!(cx.read(WindowRegistry::quick_add), Some(launcher));
        launcher.update(cx, |qa, window, cx| {
            assert!(!qa.submitting && !qa.input.read(cx).is_read_only());
            assert_eq!(qa.input.read(cx).text(), "Prompt");
            qa.input.update(cx, |input, cx| input.clear(window, cx));
            qa.batch_lines = vec!["Prompt".into(), "Saved".into(), "Original".into()];
            qa.submit(window, cx);
        }).unwrap();
        cx.run_until_parked();
        assert_eq!(store.tasks().unwrap().len(), 1);
        assert_eq!(cx.read(WindowRegistry::quick_add), Some(launcher));
        launcher.update(cx, |qa, window, cx| {
            assert!(!qa.submitting && !qa.input.read(cx).is_read_only());
            assert_eq!(qa.batch_lines, ["Prompt", "Original"]);
            PluginHooksGlobal::clear_global(cx);
            qa.submit(window, cx);
        }).unwrap();
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 3);
        for title in ["Prompt", "Saved", "Original"] {
            assert_eq!(tasks.iter().filter(|task| task.title == title).count(), 1);
        }
        assert!(cx.read(WindowRegistry::quick_add).is_none());
    }

    #[gpui::test]
    fn quick_add_keeps_only_failed_lines_for_retry_after_plugin_changes(cx: &mut gpui::TestAppContext) {
        use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
        use std::sync::Arc;

        cx.update(theme::init);
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let parent = store.add_task("Parent").unwrap();
        let stale = Id::now_v7();
        let (_main, main_cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
        let handle = main_cx.window_handle().downcast::<AppView>().unwrap();
        cx.update(|cx| {
            PluginHooksGlobal::set_global(PluginHooksGlobal::new(
                Arc::new(move |mut draft| {
                    let id = if draft["title"] == "Retry" { stale } else { parent.id };
                    draft["parentId"] = id.to_string().into();
                    Ok(Decision::Modify(draft))
                }),
                Arc::new(|_| Ok(Decision::Allow)),
                Arc::new(|_| Ok(Decision::Allow)),
            ), cx);
        });
        let (qa, cx) = cx.add_window_view(|window, cx| QuickAddWindow::new(handle, window, cx));
        cx.update(|window, cx| qa.update(cx, |qa, cx| {
            qa.batch_lines = vec!["Keep".into(), "Retry".into()];
            qa.submit(window, cx);
            assert!(qa.submitting);
            assert!(!qa.prepare_exit(window, cx));
            qa.dismiss(window, cx);
            qa.submit(window, cx);
        }));
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().any(|t| t.title == "Keep" && t.parent_id == Some(parent.id)));
        cx.update(|window, cx| {
            PluginHooksGlobal::clear_global(cx);
            qa.update(cx, |qa, cx| {
                assert!(qa.save_failed && !qa.submitting);
                assert_eq!(qa.batch_lines, ["Retry"]);
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks.iter().filter(|task| task.title == "Keep").count(), 1);
        assert_eq!(tasks.iter().filter(|task| task.title == "Retry").count(), 1);
    }

    #[gpui::test]
    fn quick_add_window_applies_picked_date_priority_and_list(cx: &mut gpui::TestAppContext) {
        cx.update(theme::init);
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let work = store.add_list(&fern_core::ListDraft { name: "Work".into(), ..Default::default() }).unwrap();
        let (main, main_cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
        let main_handle = main_cx.window_handle().downcast::<AppView>().unwrap();

        let (qa, qa_cx) = cx.add_window_view(|window, cx| QuickAddWindow::new(main_handle, window, cx));
        let tomorrow = Local::now().date_naive() + Duration::days(1);
        qa_cx.update(|window, cx| {
            qa.update(cx, |qa, cx| {
                qa.input.update(cx, |input, cx| input.set_text("Ship release", cx));
                qa.toggle_date(tomorrow, cx);
                qa.cycle_priority(cx); // Low
                qa.cycle_priority(cx); // Medium
                qa.cycle_priority(cx); // High
                qa.cycle_list(cx); // Work
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Ship release");
        assert_eq!(tasks[0].due_date, Some(tomorrow));
        assert_eq!(tasks[0].priority, Priority::High);
        assert_eq!(tasks[0].list_id, Some(work.id));
        let _ = main;
    }

    #[test]
    fn hook_transform_and_draft_json_roundtrip_via_parse_task_draft() {
        use desktop_common::plugin_bus::{build_quick_add_draft_json, extract_transformed_quick_add};
        assert_eq!(
            extract_transformed_quick_add(&serde_json::json!("  Buy milk tomorrow  ")).as_deref(),
            Some("Buy milk tomorrow")
        );
        assert_eq!(
            extract_transformed_quick_add(&serde_json::json!({ "text": "Write docs" })).as_deref(),
            Some("Write docs")
        );
        assert_eq!(extract_transformed_quick_add(&serde_json::json!("")), None);

        let store = fern_core::Store::open_in_memory().unwrap();
        let work = store
            .add_list(&fern_core::ListDraft {
                name: "Work".into(),
                ..Default::default()
            })
            .unwrap();
        let work_id = work.id;
        let lists = store.lists().unwrap();
        let due = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let json = build_quick_add_draft_json(
            "Release v2 #docs",
            Some(due),
            Some(Priority::High),
            Some(Some(work_id)),
            &lists,
            &Preferences::default(),
            true,
        );
        let (draft, _) = plugin_ui::api::parse_task_draft(&json).unwrap();
        assert_eq!(draft.priority, Priority::High);
        assert_eq!(draft.due_date, Some(due));
        assert_eq!(draft.list_id, Some(work_id));
        assert!(draft.tags.iter().any(|t| t == "docs"));
    }

    #[test]
    fn quick_add_draft_respects_typed_over_picked_and_preserves_task_defaults() {
        use desktop_common::plugin_bus::build_quick_add_draft_json;
        let store = fern_core::Store::open_in_memory().unwrap();
        let work = store
            .add_list(&fern_core::ListDraft {
                name: "Work".into(),
                ..Default::default()
            })
            .unwrap();
        let home = store
            .add_list(&fern_core::ListDraft {
                name: "Home".into(),
                ..Default::default()
            })
            .unwrap();
        let lists = store.lists().unwrap();
        let mut prefs = Preferences {
            default_list: Some(work.id),
            ..Default::default()
        };
        prefs.task_defaults.date = Some(fern_core::DefaultDate::Today);
        prefs.task_defaults.priority = Priority::Medium;
        prefs.task_defaults.tag = Some("default-tag".to_owned());
        prefs.task_defaults.all_day_reminders = vec![0];
        prefs.task_defaults.add_to_bottom = true;

        // 1. Plain input inherits all user task_defaults and default_list.
        let defaults_json = build_quick_add_draft_json(
            "Review PR",
            None,
            None,
            None,
            &lists,
            &prefs,
            true,
        );
        let (defaults_draft, defaults_top) = plugin_ui::api::parse_task_draft(&defaults_json).unwrap();
        assert_eq!(defaults_draft.title, "Review PR");
        assert_eq!(defaults_draft.due_date, Some(Local::now().date_naive()));
        assert_eq!(defaults_draft.priority, Priority::Medium);
        assert_eq!(defaults_draft.list_id, Some(work.id));
        assert_eq!(defaults_draft.reminders, vec![0]);
        assert!(defaults_draft.tags.iter().any(|t| t == "default-tag"));
        assert!(!defaults_top, "add_to_bottom=true must set top=false");

        // 2. Typed tokens win over picked chips (matching TodoView::add_task_as).
        let picked_date = Local::now().date_naive() + Duration::days(5);
        let typed_json = build_quick_add_draft_json(
            "Call mom tomorrow !high ^Home #family",
            Some(picked_date),
            Some(Priority::Low),
            Some(Some(work.id)),
            &lists,
            &prefs,
            true,
        );
        let (typed_draft, _) = plugin_ui::api::parse_task_draft(&typed_json).unwrap();
        assert_eq!(typed_draft.due_date, Some(Local::now().date_naive() + Duration::days(1)));
        assert_eq!(typed_draft.priority, Priority::High);
        assert_eq!(typed_draft.list_id, Some(home.id));
        assert!(typed_draft.tags.iter().any(|t| t == "family"));
        assert!(typed_draft.tags.iter().any(|t| t == "default-tag"));
    }

    #[test]
    fn hook_cancel_toast_uses_localized_fallback_when_reason_empty() {
        for locale in i18n::Locale::available() {
            let strings = locale.strings();
            assert_eq!(
                desktop_common::plugin_bus::format_hook_cancel_message(
                    "   ",
                    strings.plugins_task_create_cancelled
                ),
                strings.plugins_task_create_cancelled
            );
            assert_eq!(
                desktop_common::plugin_bus::format_hook_cancel_message(
                    "   ",
                    strings.plugins_task_complete_cancelled
                ),
                strings.plugins_task_complete_cancelled
            );
            assert_eq!(
                desktop_common::plugin_bus::format_hook_cancel_message(
                    "Custom reason",
                    strings.plugins_task_create_cancelled
                ),
                "Custom reason"
            );
        }
    }

    #[test]
    fn quick_add_draft_parses_horizon_when_enabled_and_ignores_when_disabled() {
        let today = Local::now().date_naive();
        let mut prefs = Preferences::default();
        prefs.task_defaults.date = Some(fern_core::DefaultDate::Today);

        // When Horizons is enabled, a horizon phrase wins over task_defaults.date and serializes "horizon".
        let json = desktop_common::plugin_bus::build_quick_add_draft_json(
            "Ship roadmap this month",
            None,
            None,
            None,
            &[],
            &prefs,
            true,
        );
        let (draft, _) = plugin_ui::api::parse_task_draft(&json).unwrap();
        assert_eq!(draft.title, "Ship roadmap");
        assert_eq!(draft.due_date, None);
        assert_eq!(draft.horizon, Some(fern_core::Horizon::current_month(today)));

        // When Horizons is disabled, the phrase stays in the title and no horizon is parsed.
        prefs.features.horizons = false;
        let disabled_json = desktop_common::plugin_bus::build_quick_add_draft_json(
            "Ship roadmap this month",
            None,
            None,
            None,
            &[],
            &prefs,
            false,
        );
        let (disabled_draft, _) = plugin_ui::api::parse_task_draft(&disabled_json).unwrap();
        assert_eq!(disabled_draft.title, "Ship roadmap this month");
        assert_eq!(disabled_draft.horizon, None);
        assert_eq!(disabled_draft.due_date, Some(today));
    }

    #[test]
    fn quick_add_draft_resolves_nested_list_path() {
        let store = fern_core::Store::open_in_memory().unwrap();
        let parent = store
            .add_list(&fern_core::ListDraft { name: "Work".into(), ..Default::default() })
            .unwrap();
        let child = store
            .add_list(&fern_core::ListDraft {
                name: "Backend".into(),
                parent_id: Some(parent.id),
                ..Default::default()
            })
            .unwrap();
        let lists = store.lists().unwrap();
        let json = desktop_common::plugin_bus::build_quick_add_draft_json(
            "Fix API ^Work/Backend",
            None,
            None,
            None,
            &lists,
            &Preferences::default(),
            false,
        );
        assert_eq!(json["title"], "Fix API");
        assert_eq!(json["listId"], child.id.to_string());
    }

    #[gpui::test]
    fn quick_add_window_creates_horizon_task_when_enabled(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(theme::init);
        let today = Local::now().date_naive();

        // Enabled: Global Quick Add creates a horizon task.
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let (main, main_cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
        let main_handle = main_cx.window_handle().downcast::<AppView>().unwrap();
        let (qa, qa_cx) = cx.add_window_view(|window, cx| QuickAddWindow::new(main_handle, window, cx));
        qa_cx.update(|window, cx| {
            qa.update(cx, |qa, cx| {
                qa.input.update(cx, |input, cx| input.set_text("Plan Q4 offsite this month", cx));
                qa.update_parsed_due(cx);
                assert_eq!(qa.parsed_horizon, Some(fern_core::Horizon::current_month(today)));
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Plan Q4 offsite");
        assert_eq!(tasks[0].due_date, None);
        assert_eq!(tasks[0].horizon, Some(fern_core::Horizon::current_month(today)));
        let _ = main;

    }

    #[gpui::test]
    fn quick_add_window_creates_plain_task_when_horizons_disabled(cx: &mut gpui::TestAppContext) {
        cx.update(theme::init);
        // Disabled: Global Quick Add ignores horizon phrases.
        let disabled_store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        disabled_store
            .update_preferences(|p| p.features.horizons = false)
            .unwrap();
        let (main2, main2_cx) =
            cx.add_window_view(|window, cx| AppView::new(disabled_store.clone(), false, window, cx));
        let main2_handle = main2_cx.window_handle().downcast::<AppView>().unwrap();
        let (qa2, qa2_cx) = cx.add_window_view(|window, cx| QuickAddWindow::new(main2_handle, window, cx));
        qa2_cx.update(|window, cx| {
            qa2.update(cx, |qa, cx| {
                qa.input.update(cx, |input, cx| input.set_text("Plan Q4 offsite this month", cx));
                qa.update_parsed_due(cx);
                assert_eq!(qa.parsed_horizon, None);
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let disabled_tasks = disabled_store.tasks().unwrap();
        assert_eq!(disabled_tasks.len(), 1);
        assert_eq!(disabled_tasks[0].title, "Plan Q4 offsite this month");
        assert_eq!(disabled_tasks[0].horizon, None);
        let _ = main2;
    }

    #[gpui::test]
    fn quick_add_window_seeds_defaults_and_allows_explicit_inbox_override(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(theme::init);
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let work = store
            .add_list(&fern_core::ListDraft {
                name: "Work".into(),
                ..Default::default()
            })
            .unwrap();
        let today = Local::now().date_naive();
        store
            .update_preferences(|p| {
                p.default_list = Some(work.id);
                p.task_defaults.date = Some(fern_core::DefaultDate::Today);
                p.task_defaults.priority = Priority::Medium;
            })
            .unwrap();
        let (main, main_cx) =
            cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
        let main_handle = main_cx.window_handle().downcast::<AppView>().unwrap();

        // 1. Opened window seeds list_id, picked_date, and priority from preferences.
        let (qa, qa_cx) =
            cx.add_window_view(|window, cx| QuickAddWindow::new(main_handle, window, cx));
        qa_cx.update(|window, cx| {
            qa.update(cx, |qa, cx| {
                assert_eq!(qa.list_id, Some(work.id));
                assert_eq!(qa.picked_date, Some(today));
                assert_eq!(qa.priority, Priority::Medium);
                qa.input.update(cx, |input, cx| input.set_text("Default task", cx));
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].list_id, Some(work.id));
        assert_eq!(tasks[0].due_date, Some(today));
        assert_eq!(tasks[0].priority, Priority::Medium);

        // 2. Cycling list from Work -> Inbox passes Some(None) and overrides default_list.
        let (qa2, qa2_cx) =
            cx.add_window_view(|window, cx| QuickAddWindow::new(main_handle, window, cx));
        qa2_cx.update(|window, cx| {
            qa2.update(cx, |qa, cx| {
                assert_eq!(qa.list_id, Some(work.id));
                qa.cycle_list(cx);
                assert_eq!(qa.list_id, None);
                qa.input.update(cx, |input, cx| input.set_text("Inbox override", cx));
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        let inbox_task = tasks.iter().find(|t| t.title == "Inbox override").unwrap();
        assert_eq!(inbox_task.list_id, None);

        // 3. Seeded default date does not override typed horizon when user did not click a date chip.
        let (qa3, qa3_cx) =
            cx.add_window_view(|window, cx| QuickAddWindow::new(main_handle, window, cx));
        qa3_cx.update(|window, cx| {
            qa3.update(cx, |qa, cx| {
                qa.input.update(cx, |input, cx| input.set_text("Quarterly review this month", cx));
                qa.update_parsed_due(cx);
                qa.submit(window, cx);
            });
        });
        cx.run_until_parked();
        let tasks = store.tasks().unwrap();
        let horizon_task = tasks.iter().find(|t| t.title == "Quarterly review").unwrap();
        assert_eq!(horizon_task.due_date, None);
        assert_eq!(horizon_task.horizon, Some(fern_core::Horizon::current_month(today)));
        let _ = main;
    }

    #[gpui::test]
    fn quick_add_window_matches_bottom_and_right_margins(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::Es));
        });
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        let (_main, main_cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
        let main = main_cx.window_handle().downcast::<AppView>().unwrap();
        let (_qa, qa_cx) = cx.add_window_view(|window, cx| QuickAddWindow::new(main, window, cx));
        qa_cx.simulate_resize(gpui::size(px(WIDTH), px(HEIGHT)));

        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            qa_cx.update(|window, cx| {
                window.set_scale_factor(scale);
                window.draw(cx).clear(cx);
            });
            let add = qa_cx.debug_bounds("qa-submit").unwrap();
            let bottom = px(HEIGHT) - add.bottom();
            let right = px(WIDTH) - add.right();
            assert!(
                (bottom - right).abs() <= px(1. / scale),
                "Add margins at {scale}x: bottom {bottom:?}, right {right:?}"
            );
        }
    }

    #[gpui::test]
    fn quick_add_window_chip_clicks_preserve_input_focus_and_empty_submit_is_guarded(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            theme::init(cx);
            let _ = crate::keymap::load_default(&assets::Assets, cx);
        });
        let store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        store
            .add_list(&fern_core::ListDraft {
                name: "Work".into(),
                ..Default::default()
            })
            .unwrap();
        let (main, main_cx) =
            cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
        let main_handle = main_cx.window_handle().downcast::<AppView>().unwrap();

        let (qa, qa_cx) =
            cx.add_window_view(|window, cx| QuickAddWindow::new(main_handle, window, cx));
        qa_cx.simulate_resize(gpui::size(px(WIDTH), px(HEIGHT)));
        qa_cx.run_until_parked();

        // Clicking disabled Add when empty does not close window or create a task.
        let submit_bounds = qa_cx.debug_bounds("qa-submit").unwrap();
        qa_cx.simulate_click(submit_bounds.center(), gpui::Modifiers::default());
        qa_cx.run_until_parked();
        assert!(store.tasks().unwrap().is_empty());
        qa_cx.update(|window, cx| {
            assert!(qa.read(cx).input.focus_handle(cx).is_focused(window));
        });

        // Clicking date/priority/list chips keeps input focused so Enter/Escape still work.
        for selector in ["qa-tomorrow", "qa-priority", "qa-list"] {
            let bounds = qa_cx.debug_bounds(selector).unwrap();
            qa_cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            qa_cx.run_until_parked();
            qa_cx.update(|window, cx| {
                assert!(
                    qa.read(cx).input.focus_handle(cx).is_focused(window),
                    "input must remain focused after clicking {selector}"
                );
            });
        }

        // Input width is not crushed even with due + 3 tags + batch pill.
        qa_cx.update(|_, cx| {
            qa.update(cx, |qa, cx| {
                qa.input.update(cx, |input, cx| {
                    input.set_text("Write design doc tomorrow #alpha #beta #gamma", cx);
                });
                qa.update_parsed_due(cx);
                qa.batch_lines = vec!["One".into(), "Two".into()];
                cx.notify();
            });
        });
        qa_cx.run_until_parked();
        let input_bounds = qa_cx.debug_bounds("qa-input").unwrap();
        let badges_bounds = qa_cx.debug_bounds("qa-badges").unwrap();
        assert!(
            input_bounds.size.width > px(400.),
            "input width must not be crushed by badges: {:?}",
            input_bounds.size.width
        );
        assert!(
            badges_bounds.top() >= input_bounds.bottom(),
            "badges must sit in a dedicated row below input"
        );
        assert_eq!(
            qa_cx.debug_bounds("qa-submit").unwrap().bottom(),
            submit_bounds.bottom(),
            "showing badges must not move the action row"
        );

        // Escape still dismisses cleanly after chip interactions.
        let windows_before = qa_cx.update(|_, cx| cx.windows().len());
        qa_cx.simulate_keystrokes("escape");
        qa_cx.run_until_parked();
        let windows_after = cx.update(|cx| cx.windows().len());
        assert_eq!(windows_after, windows_before - 1);
        let _ = main;
    }

    #[gpui::test]
    fn quick_add_window_next_week_chip_respects_week_start(cx: &mut gpui::TestAppContext) {
        cx.update(theme::init);
        let sun_store = Rc::new(fern_core::Store::open_in_memory().unwrap());
        sun_store
            .update_preferences(|p| p.week_start = chrono::Weekday::Sun)
            .unwrap();
        let (sun_main, sun_main_cx) =
            cx.add_window_view(|window, cx| AppView::new(sun_store.clone(), false, window, cx));
        let sun_main_handle = sun_main_cx.window_handle().downcast::<AppView>().unwrap();
        let (sun_qa, sun_qa_cx) =
            cx.add_window_view(|window, cx| QuickAddWindow::new(sun_main_handle, window, cx));
        sun_qa_cx.simulate_resize(gpui::size(px(WIDTH), px(HEIGHT)));
        sun_qa_cx.run_until_parked();
        let next_week_bounds = sun_qa_cx.debug_bounds("qa-next-week").unwrap();
        sun_qa_cx.simulate_click(next_week_bounds.center(), gpui::Modifiers::default());
        sun_qa_cx.run_until_parked();
        let expected_sun_next_week =
            fern_core::next_week_date(Local::now().date_naive(), chrono::Weekday::Sun);
        sun_qa_cx.update(|_, cx| {
            assert_eq!(sun_qa.read(cx).picked_date, Some(expected_sun_next_week));
        });
        let _ = sun_main;
    }
}
