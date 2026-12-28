use ui::prelude::*;
use ui::popover;

use crate::i18n;
use crate::reminders::{Notice, NoticeAction, Reply, Target};
use crate::sidebar::Section;

use super::AppView;

impl AppView {
    /// Opening the list marks the notifications read, which clears the badge.
    pub(crate) fn set_notices_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.notices_open = open;
        if open {
            self.reminders.update(cx, |alerts, cx| {
                alerts.notices.mark_read();
                cx.notify();
            });
        }
        cx.notify();
    }

    fn open_notice(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.reminders.update(cx, |alerts, cx| {
            alerts.active_alerts.retain(|n| n.target != target);
            cx.notify();
        });
        self.set_notices_open(false, cx);
        match target {
            Target::Task(task) => self.open_task(task, window, cx),
            Target::Habit(habit) => {
                if self.select(Section::Habits, window, cx) {
                    self.habits.update(cx, |habits, cx| habits.select(habit, cx));
                }
            }
            Target::Countdown(_) => {
                self.select(Section::Countdown, window, cx);
            }
        }
    }

    pub fn answer_notice(&mut self, notice: &Notice, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        match reply {
            Reply::Open => {
                window.activate_window();
                self.open_notice(notice.target, window, cx);
            }
            Reply::Action(NoticeAction::Record) => {
                if let Target::Habit(habit) = notice.target {
                    window.activate_window();
                    self.set_notices_open(false, cx);
                    if self.select(Section::Habits, window, cx) {
                        self.habits.update(cx, |habits, cx| habits.record(habit, window, cx));
                        self.reminders.update(cx, |alerts, cx| alerts.dismiss(notice, cx));
                    }
                }
            }
            Reply::Action(action) => self.reminders.update(cx, |alerts, cx| alerts.answer(notice, action, cx)),
        }
    }

    pub(super) fn render_active_alerts(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.reminders.read(cx).active_alerts.is_empty()
            || crate::window_registry::WindowRegistry::front_document(cx) != Some(self.window_handle)
        {
            return None;
        }
        let active_alerts = self.reminders.read(cx).active_alerts.clone();
        let strings = i18n::t(cx);
        let today = chrono::Local::now().date_naive();
        let theme = cx.theme().clone();
        let header_height = desktop_common::window_chrome::document_header_height(window, cx);
        Some(
            v_flex()
                .id("active-reminder-alerts")
                .debug_selector(|| "active-reminder-alerts".to_owned())
                .absolute()
                .top(header_height + px(12.))
                .right(px(16.))
                .w(px(320.))
                .gap_2()
                .children(active_alerts.iter().enumerate().map(|(i, notice)| {
                    let target = notice.target;
                    let focus_title = notice.title.clone();
                    let (when, _) = crate::task_rows::due_label(notice.at.date(), Some(notice.at.time()), today, strings, cx);
                    let actions = notice.actions();
                    let dismiss_notice = notice.clone();
                    let focus_notice = notice.clone();
                    let can_focus = matches!(target, Target::Task(_) | Target::Habit(_));
                    v_flex()
                        .id(SharedString::from(format!("alert-{i}")))
                        .debug_selector(move || format!("alert-{i}"))
                        .occlude()
                        .p_3()
                        .gap_2()
                        .rounded(px(10.))
                        .bg(theme.colors().elevated_surface_background)
                        .border_1()
                        .border_color(if notice.constant { theme.colors().accent } else { theme.colors().border })
                        .shadow_md()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Icon::new(IconName::AlarmClock).size(IconSize::Small).color(Color::Accent))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("alert-{i}-open")))
                                        .flex_1()
                                        .min_w_0()
                                        .cursor_pointer()
                                        .tooltip(Tooltip::text(notice.title.clone()))
                                        .child(Label::new(notice.title.clone()).truncate())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.open_notice(target, window, cx);
                                        })),
                                )
                                .when(can_focus, |el| {
                                    el.child(
                                        IconButton::new(SharedString::from(format!("alert-{i}-focus")), IconName::CircleDot)
                                            .size(px(22.))
                                            .icon_size(IconSize::XSmall)
                                            .icon_color(Color::Muted)
                                            .hover_icon_color(Color::Accent)
                                            .tooltip(Tooltip::text(strings.start_pomo))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.reminders.update(cx, |alerts, cx| alerts.dismiss(&focus_notice, cx));
                                                match target {
                                                    Target::Task(id) => {
                                                        this.timer.update(cx, |focus, cx| {
                                                            focus.start_for(Some(id), focus_title.clone(), false, cx);
                                                        });
                                                    }
                                                    Target::Habit(id) => {
                                                        this.timer.update(cx, |focus, cx| {
                                                            focus.start_for_habit(Some(id), focus_title.clone(), false, cx);
                                                        });
                                                    }
                                                    Target::Countdown(_) => {}
                                                }
                                                let _ = this.select(Section::Pomodoro, window, cx);
                                                cx.notify();
                                            })),
                                    )
                                })
                                .child(
                                    div()
                                        .id(SharedString::from(format!("alert-{i}-dismiss")))
                                        .debug_selector(move || format!("alert-{i}-dismiss"))
                                        .child(
                                            IconButton::new(SharedString::from(format!("alert-{i}-dismiss-btn")), IconName::X)
                                                .size(px(22.))
                                                .icon_size(IconSize::XSmall)
                                                .icon_color(Color::Muted)
                                                .hover_icon_color(Color::Icon)
                                                .tooltip(Tooltip::text(strings.dismiss))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.answer_notice(&dismiss_notice, Reply::Action(NoticeAction::Dismiss), window, cx);
                                                })),
                                        ),
                                ),
                        )
                        .child(Label::new(when).size(LabelSize::XSmall).color(Color::Muted))
                        .when(!actions.is_empty(), |el| {
                            el.child(
                                h_flex().flex_wrap().gap_1().children(actions.iter().map(|&action| {
                                    let notice = notice.clone();
                                    let key = action.key();
                                    let primary = matches!(
                                        action,
                                        NoticeAction::Complete | NoticeAction::CheckIn | NoticeAction::PlusOne
                                    );
                                    div()
                                        .debug_selector(move || format!("alert-{i}-{key}"))
                                        .child(
                                            Button::new(
                                                SharedString::from(format!("alert-{i}-{key}")),
                                                action.label(strings),
                                            )
                                            .variant(if primary {
                                                ButtonVariant::Primary
                                            } else {
                                                ButtonVariant::Secondary
                                            })
                                            .size(ButtonSize::Sm)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.answer_notice(&notice, Reply::Action(action), window, cx);
                                            })),
                                        )
                                })),
                            )
                        })
                }))
                .into_any_element(),
        )
    }

    pub(super) fn render_notices(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let today = chrono::Local::now().date_naive();
        let theme = cx.theme().clone();
        let alerts = self.reminders.read(cx);
        let items = alerts.notices.items.clone();
        let can_clear = !items.is_empty() || !alerts.active_alerts.is_empty();
        popover(cx)
            .id("notices-popover")
            .debug_selector(|| "notices-popover".to_owned())
            .w(px(300.))
            .max_h(px(420.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.set_notices_open(false, cx)))
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .items_center()
                    .child(div().flex_1().child(Label::new(strings.notifications).weight(gpui::FontWeight::SEMIBOLD)))
                    .when(can_clear, |el| {
                        el.child(
                            div()
                                .debug_selector(|| "notices-clear-all".to_owned())
                                .child(
                                    Button::new("notices-clear-all", strings.clear)
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.reminders.update(cx, |alerts, cx| {
                                                alerts.notices = Default::default();
                                                alerts.active_alerts.clear();
                                                cx.notify();
                                            });
                                        })),
                                ),
                        )
                    }),
            )
            .when(items.is_empty(), |el| {
                el.child(
                    v_flex()
                        .py_6()
                        .px_3()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(IconName::Bell).size(IconSize::Medium).color(Color::Muted))
                        .child(Label::new(strings.no_notifications).size(LabelSize::Small).color(Color::Muted)),
                )
            })
            .child(
                v_scroll(
                    "notices-scroll",
                    v_flex().id("notices").children(items.iter().enumerate().map(|(i, notice)| {
                        let target = notice.target;
                        let (when, _) = crate::task_rows::due_label(notice.at.date(), Some(notice.at.time()), today, strings, cx);
                        let actions = notice.actions();
                        let buttons = actions.iter().map(|&action| {
                            let notice = notice.clone();
                            let primary = matches!(
                                action,
                                NoticeAction::Complete | NoticeAction::CheckIn | NoticeAction::PlusOne
                            );
                            Button::new(
                                SharedString::from(format!("notice-{i}-{}", action.key())),
                                action.label(strings),
                            )
                            .variant(if primary {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            })
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.answer_notice(&notice, Reply::Action(action), window, cx);
                            }))
                        });
                        h_flex()
                            .id(SharedString::from(format!("notice-{i}")))
                            .debug_selector(move || format!("notice-{i}"))
                            .min_h(px(44.))
                            .w_full()
                            .items_start()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.colors().ghost_element_hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_notice(target, window, cx);
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .pt(px(2.))
                                    .child(Icon::new(IconName::AlarmClock).color(Color::Accent)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(Label::new(notice.title.clone()).truncate())
                                    .child(Label::new(when).size(LabelSize::XSmall).color(Color::Muted))
                                    .when(!actions.is_empty(), |el| {
                                        el.child(h_flex().flex_wrap().gap_1().children(buttons))
                                    }),
                            )
                    })),
                )
                .min_h_0()
                .compact(),
            )
            .into_any_element()
    }
}
