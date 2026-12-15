use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct TimelineCacheKey {
    rows_key: RowsCacheKey,
    from: NaiveDate,
    scale: usize,
    show_weekends: bool,
}

pub(super) type TimelineGroup = (String, String, Vec<(Task, usize, usize)>);

pub(super) struct TimelineCacheData {
    days: Vec<NaiveDate>,
    groups: Vec<TimelineGroup>,
}

fn visible_timeline_bar(task: &Task, days: &[NaiveDate]) -> Option<(usize, usize)> {
    let start = task.due_date?;
    let end = task.end_date.unwrap_or(start).max(start);
    let first_day = *days.first()?;
    let last_day = *days.last()?;
    if end < first_day || start > last_day {
        return None;
    }
    let first = days.iter().position(|d| *d >= start)?;
    let last = days.iter().rposition(|d| *d <= end)?;
    (last >= first).then_some((first, last - first + 1))
}

impl TodoView {
    pub(super) fn toggle_timeline_weekends(&mut self, cx: &mut Context<Self>) {
        let next = !self.timeline.show_weekends;
        let result = self.store.set_setting("timeline_show_weekends", if next { "1" } else { "0" });
        self.check(result);
        self.timeline.show_weekends = next;
        cx.notify();
    }

    pub(super) fn set_timeline_color_by(&mut self, choice: ColorBy, cx: &mut Context<Self>) {
        let result = self.store.set_setting("timeline_color_by", choice.code());
        self.check(result);
        self.timeline.color_by = choice;
        cx.notify();
    }

    pub(super) fn set_timeline_secondary_tz(&mut self, tz: Option<String>, cx: &mut Context<Self>) {
        let cleaned = tz
            .as_deref()
            .map(str::trim)
            .filter(|z| !z.is_empty() && crate::calendar::is_valid_timezone(z))
            .map(str::to_owned);
        let result = self.store.set_setting("timeline_secondary_tz", cleaned.as_deref().unwrap_or(""));
        self.check(result);
        self.timeline.secondary_tz = cleaned;
        self.timeline.tz_menu = false;
        cx.notify();
    }

    pub(super) fn resize_timeline_task(&mut self, resized: &ResizedTask, day: NaiveDate, cx: &mut Context<Self>) {
        if self.is_task_id_read_only(resized.id) {
            return;
        }
        let (start, end) = match resized.edge {
            ResizeEdge::Start => (day.min(resized.end), resized.end),
            ResizeEdge::End => (resized.start, day.max(resized.start)),
        };
        let result = self.store.resize_dates(resized.id, start, end);
        self.check(result);
        crate::data_version::data_changed(cx.entity_id(), cx);
        self.reload(cx);
    }

    fn timeline_bar_color(&self, task: &Task, theme: &theme::Theme) -> Hsla {
        let accent = theme.colors().accent;
        match self.timeline.color_by {
            ColorBy::List => task
                .list_id
                .and_then(|id| self.list_colors.get(&id).copied())
                .unwrap_or(accent),
            ColorBy::Tag => task
                .tags
                .first()
                .and_then(|name| self.tag_color_for(name))
                .unwrap_or(accent),
            ColorBy::Priority => task_rows::priority_color(task.priority, theme).unwrap_or(accent),
        }
    }

    fn render_timeline_tz_button(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let label = self
            .timeline.secondary_tz
            .as_deref()
            .map(|z| z.rsplit('/').next().unwrap_or(z).replace('_', " "))
            .unwrap_or_else(|| strings.secondary_timezone_none.to_owned());
        let query = self.timeline.tz_input.read(cx).text().trim().to_lowercase();
        let tz_choices: Vec<&'static str> = if query.is_empty() {
            vec![
                "UTC",
                "America/New_York",
                "America/Los_Angeles",
                "America/Chicago",
                "Europe/London",
                "Europe/Berlin",
                "Europe/Moscow",
                "Asia/Dubai",
                "Asia/Kolkata",
                "Asia/Shanghai",
                "Asia/Tokyo",
                "Australia/Sydney",
            ]
        } else {
            crate::calendar::matching_timezone_names(&query, 40)
        };
        div()
            .relative()
            .ml_1p5()
            .child(
                h_flex()
                    .id("timeline-secondary-tz")
                    .px_2()
                    .h(px(22.))
                    .gap_1()
                    .rounded(px(11.))
                    .border_1()
                    .border_color(theme.colors().border)
                    .cursor_pointer()
                    .child(Icon::new(IconName::Clock).size(IconSize::XSmall).color(Color::Muted))
                    .child(Label::new(label).size(LabelSize::Small))
                    .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.timeline.tz_menu = !this.timeline.tz_menu;
                        if this.timeline.tz_menu {
                            window.focus(&this.timeline.tz_input.focus_handle(cx), cx);
                        }
                        cx.notify();
                    })),
            )
            .when(self.timeline.tz_menu, |el| {
                el.child(PopoverAttachment::new(
                    Placement::BelowRight,
                    popover(cx)
                        .w(px(260.))
                        .p_2()
                        .gap_1p5()
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.timeline.tz_menu = false;
                            cx.notify();
                        }))
                        .child(
                            h_flex()
                                .h(px(28.))
                                .px_2()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(theme.colors().border)
                                .child(self.timeline.tz_input.clone())
                                .child(
                                    Label::new(if self.timeline.tz_input.read(cx).text().is_empty() {
                                        strings.timezone_search
                                    } else {
                                        ""
                                    })
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                                ),
                        )
                        .child(
                            v_scroll(
                                "timeline-tz-scroll",
                                v_flex()
                                    .id("timeline-tz-list")
                                    .child(
                                        ListItem::new("timeline-tz-none")
                                            .height(px(28.))
                                            .toggle_state(self.timeline.secondary_tz.is_none())
                                            .child(Label::new(strings.secondary_timezone_none).size(LabelSize::Small))
                                            .on_click(cx.listener(|this, _, _, cx| this.set_timeline_secondary_tz(None, cx))),
                                    )
                                    .children(tz_choices.into_iter().map(|zone| {
                                        let active = self.timeline.secondary_tz.as_deref() == Some(zone);
                                        ListItem::new(SharedString::from(format!("timeline-tz-{zone}")))
                                            .height(px(28.))
                                            .toggle_state(active)
                                            .child(Label::new(zone).size(LabelSize::Small).truncate())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_timeline_secondary_tz(Some(zone.to_owned()), cx);
                                            }))
                                    })),
                            )
                            .max_h(px(200.))
                            .compact(),
                        )
                        .into_any_element(),
                ))
            })
            .into_any_element()
    }

    /// The Timeline's scale button, "Day ▾", and its menu: Day, Week, Month.
    pub(super) fn render_scale_button(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let labels = [strings.day, strings.week, strings.month];
        div()
            .relative()
            .ml_2()
            .child(
                h_flex()
                    .id("timeline-scale")
                    .px_2()
                    .h(px(22.))
                    .gap_1()
                    .rounded(px(11.))
                    .border_1()
                    .border_color(theme.colors().border)
                    .cursor_pointer()
                    .child(Label::new(labels[self.timeline.scale]).size(LabelSize::Small))
                    .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.timeline.scale_menu_open = !this.timeline.scale_menu_open;
                        cx.notify();
                    })),
            )
            .when(self.timeline.scale_menu_open, |el| {
                el.child(PopoverAttachment::new(
                    Placement::BelowRight,
                    popover(cx)
                        .min_w(px(150.))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.timeline.scale_menu_open = false;
                            cx.notify();
                        }))
                        .children(labels.into_iter().enumerate().map(|(i, label)| {
                            let selected = i == self.timeline.scale;
                            ListItem::new(SharedString::from(format!("timeline-scale-{i}")))
                                .child(Label::new(label).color(if selected { Color::Accent } else { Color::Default }))
                                .when(selected, |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.timeline.scale = i;
                                    this.timeline.scale_menu_open = false;
                                    let result = this.store.set_setting(&format!("timeline_scale:{}", this.view_key()), &i.to_string());
                                    this.check(result);
                                    cx.notify();
                                }))
                        }))
                        .into_any_element(),
                ))
            })
            .into_any_element()
    }

    /// The original's Timeline: the groups as rows, the coming days as columns (weekends shaded),
    /// and each dated task as a bar from its date to the end of its duration; a click opens it.
    fn timeline_cache_data(&self, strings: &'static Strings, cx: &App) -> Rc<TimelineCacheData> {
        let scale = self.timeline.scale;
        let from = self.timeline.from;
        let show_weekends = self.timeline.show_weekends;
        let key = TimelineCacheKey {
            rows_key: self.rows_cache_key(strings, cx),
            from,
            scale,
            show_weekends,
        };
        if let Some((cached_key, cached)) = self.timeline.cache.borrow().as_ref()
            && *cached_key == key
        {
            return Rc::clone(cached);
        }
        let days_shown = [10usize, 22, 45][scale];
        let days: Vec<NaiveDate> = (0..days_shown as i64)
            .map(|i| from + chrono::Duration::days(i))
            .filter(|d| show_weekends || !matches!(d.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun))
            .collect();
        let raw_groups =
            task_rows::kanban_columns(self.rows_with(strings, &HashSet::new(), &HashSet::new(), cx), strings);
        let groups = raw_groups
            .into_iter()
            .enumerate()
            .map(|(idx, (label, drop, cards))| {
                let fold_key = match &drop {
                    Some(DropTarget::Section { list, section }) => format!("sec:{list:?}:{section:?}"),
                    Some(DropTarget::List(Some(id))) => format!("sub:{id}"),
                    Some(DropTarget::List(None)) => "list:inbox".to_owned(),
                    _ => format!("lbl:{idx}:{label}"),
                };
                let bars = cards
                    .into_iter()
                    .flat_map(|(task, subtasks)| std::iter::once(task).chain(subtasks))
                    .filter_map(|task| visible_timeline_bar(&task, &days).map(|(first, span)| (task, first, span)))
                    .collect();
                (fold_key, label, bars)
            })
            .collect();
        let data = Rc::new(TimelineCacheData { days, groups });
        *self.timeline.cache.borrow_mut() = Some((key, Rc::clone(&data)));
        data
    }

    pub(super) fn render_timeline(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        // The original's scales: Day shows ten days, Week three weeks, Month six; the arrows move
        // by a week, two weeks or a month.
        let scale = self.timeline.scale;
        let step = [7i64, 14, 30][scale];
        const LABEL_WIDTH: f32 = 108.;
        let theme = cx.theme().clone();
        let today = Self::today();
        let from = self.timeline.from;
        let today_line = theme.status().error;
        let weekend = |date: &NaiveDate| matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
        let cached = self.timeline_cache_data(strings, cx);
        let days = &cached.days;
        let visible_cols = days.len().max(1);
        let scale_button = self.render_scale_button(strings, cx);
        let tz_button = self.render_timeline_tz_button(strings, cx);
        let dual_clock = self.timeline.secondary_tz.as_deref().and_then(|tz_name| {
            let now_local = Local::now();
            let sec_time = crate::calendar::time_in_timezone(now_local, tz_name)?;
            let city = tz_name.rsplit('/').next().unwrap_or(tz_name).replace('_', " ");
            Some(format!(
                "{} {} · {} {}",
                strings.timezone_local,
                crate::calendar::format_time(now_local.time(), strings, cx),
                city,
                crate::calendar::format_time(sec_time, strings, cx)
            ))
        });
        let shift = |delta: i64| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.timeline.from += chrono::Duration::days(delta);
                cx.notify();
            })
        };
        // The day columns behind each row, so that weekends stay shaded all the way down; a bar
        // dropped on one moves or resizes its task there.
        let archived_view = self.is_current_view_archived_list();
        let accent = theme.colors().accent;
        let backdrop = |row: usize, height: Pixels, cx: &mut Context<Self>| {
            h_flex().absolute().top_0().left_0().w_full().h(height).children(days.iter().map(|&date| {
                div()
                    .id(SharedString::from(format!("timeline-day-{row}-{date}")))
                    .flex_1()
                    .h_full()
                    .when(weekend(&date), |el| el.bg(theme.colors().element_hover.opacity(0.5)))
                    // Week and Month mark today with a red line, as the original does.
                    .when(scale > 0 && date == today, |el| el.border_l_2().border_color(today_line))
                    .when(!archived_view, |el| {
                        el.drag_over::<DraggedTask>(move |style, _, _, _| style.bg(accent.opacity(0.15)))
                            .on_drop(cx.listener(move |this, dragged: &DraggedTask, _, cx| {
                                if this.is_task_id_read_only(dragged.id) {
                                    return;
                                }
                                let result = this.store.move_dates(dragged.id, date);
                                if this.check(result).is_some() {
                                    crate::data_version::data_changed(cx.entity_id(), cx);
                                }
                                this.reload(cx);
                            }))
                            .drag_over::<ResizedTask>(move |style, _, _, _| style.bg(accent.opacity(0.18)))
                            .on_drop(cx.listener(move |this, resized: &ResizedTask, _, cx| {
                                this.resize_timeline_task(resized, date, cx);
                            }))
                    })
            }))
        };
        let header = v_flex()
            .flex_none()
            .child(
                h_flex()
                    .h(px(30.))
                    .px_3()
                    .child(
                        div()
                            .w(px(LABEL_WIDTH - 12.))
                            .flex_none()
                            .child(
                                Label::new(strings.months[from.month0() as usize])
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                    )
                    // A month's name above its first day, for the scales that cross months.
                    .child(h_flex().flex_1().mr(px(8.)).children(days.iter().map(|date| {
                        div().flex_1().when(scale > 0 && date.day() == 1 && *date != from, |el| {
                            el.child(Label::new(strings.months_short[date.month0() as usize]).size(LabelSize::Small).color(Color::Muted))
                        })
                    })))
                    .when_some(dual_clock, |el, text| {
                        el.child(div().mr_2().child(Label::new(text).size(LabelSize::XSmall).color(Color::Muted)))
                    })
                    .child(
                        div()
                            .id("timeline-today")
                            .px_2()
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .rounded(px(11.))
                            .border_1()
                            .border_color(theme.colors().border)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.colors().element_hover))
                            .child(Label::new(strings.today).size(LabelSize::Small))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.timeline.from = Self::today();
                                cx.notify();
                            })),
                    )
                    .child(scale_button)
                    .child(tz_button),
            )
            .child(
                h_flex()
                    .h(px(34.))
                    .border_b_1()
                    .border_color(theme.colors().border_variant)
                    .child(
                        h_flex()
                            .w(px(LABEL_WIDTH))
                            .flex_none()
                            .px_1()
                            .child(
                                IconButton::new("timeline-prev", IconName::ChevronLeft)
                                    .size(px(20.))
                                    .icon_size(IconSize::XSmall)
                                    .tooltip(Tooltip::text("←"))
                                    .on_click(shift(-step)),
                            ),
                    )
                    .child(h_flex().flex_1().children(days.iter().map(|date| {
                        let is_today = *date == today;
                        // Month shows every seventh day's number, so that they fit.
                        let labelled = scale < 2 || (date.day() - 1) % 7 == 0;
                        // As in the original: the numbers centered over their days, semibold, and
                        // the weekend's muted.
                        let color = match (is_today, scale) {
                            (true, 0) => Color::Accent,
                            (true, _) => Color::Custom(today_line),
                            _ if weekend(date) => Color::Muted,
                            _ => Color::Default,
                        };
                        div()
                            .id(SharedString::from(format!("timeline-hdr-day-{date}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(weekend(date), |el| el.bg(theme.colors().element_hover.opacity(0.5)))
                            .tooltip(Tooltip::text(crate::calendar::format_date(*date, strings, cx)))
                            .when(labelled || is_today, |el| el.child(Label::new(date.day().to_string()).centered().weight(FontWeight::SEMIBOLD).color(color)))
                    })))
                    .child(
                        IconButton::new("timeline-next", IconName::ChevronRight)
                            .size(px(20.))
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text("→"))
                            .on_click(shift(step)),
                    ),
            );
        let rows = cached.groups.iter().enumerate().map(|(i, (fold_key, label, bars))| {
            // A group folds up with the arrow before its name, as in the original.
            let folded = self.timeline.folded.contains(fold_key);
            let bars: &[(Task, usize, usize)] = if folded { &[] } else { bars.as_slice() };
            let height = px(if folded { 40. } else { 20. + 40. * bars.len().max(1) as f32 });
            let fold_id = fold_key.clone();
            h_flex()
                .h(height)
                .border_b_1()
                .border_color(theme.colors().border_variant)
                .child(
                    h_flex()
                        .id(SharedString::from(format!("timeline-group-{i}")))
                        .w(px(LABEL_WIDTH))
                        .flex_none()
                        .h_full()
                        .items_start()
                        .gap_1()
                        .pl_2()
                        .pt(px(14.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.colors().ghost_element_hover))
                        .child(Icon::new(if folded { IconName::ChevronRight } else { IconName::ChevronDown }).size(IconSize::XSmall).color(Color::Muted))
                        .child(Label::new(label.clone()).size(LabelSize::Small).weight(FontWeight::SEMIBOLD))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.timeline.folded.remove(&fold_id) {
                                this.timeline.folded.insert(fold_id.clone());
                            }
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .mr(px(20.))
                        .relative()
                        .child(backdrop(i, height, cx))
                        .children(bars.iter().enumerate().map(|(n, (task, first, span))| {
                            let first = *first;
                            let span = *span;
                            let id = task.id;
                            let completed = task.is_completed();
                            let read_only = self.is_task_read_only(task);
                            let tint = self.timeline_bar_color(task, &theme);
                            let fill_alpha = if completed { 0.3 } else { 0.75 };
                            let effective_bg = theme.colors().background.blend(tint.opacity(fill_alpha));
                            let bar_fg = theme::foreground_on(&[effective_bg], 3.8);
                            let handle_title: SharedString = task.title.clone().into();
                            let dragged = DraggedTask { id, title: handle_title.clone() };
                            let span_start = task.due_date.unwrap_or(today);
                            let span_end = task.end_date.unwrap_or(span_start).max(span_start);
                            let sec_time_label = self.timeline.secondary_tz.as_deref().and_then(|tz_name| {
                                let d = task.due_date?;
                                let t = task.due_time?;
                                let naive = d.and_time(t);
                                let local_dt = Local.from_local_datetime(&naive).earliest()?;
                                let sec_time = crate::calendar::time_in_timezone(local_dt, tz_name)?;
                                Some(format!(
                                    "{} ({})",
                                    crate::calendar::format_time(t, strings, cx),
                                    crate::calendar::format_time(sec_time, strings, cx)
                                ))
                            });
                            let resize_handle = |edge: ResizeEdge| {
                                let tag = if edge == ResizeEdge::Start { "start" } else { "end" };
                                let payload = ResizedTask {
                                    id,
                                    title: handle_title.clone(),
                                    start: span_start,
                                    end: span_end,
                                    edge,
                                };
                                div()
                                    .id(SharedString::from(format!("timeline-resize-{tag}-{i}-{id}")))
                                    .flex_none()
                                    .w(px(6.))
                                    .h_full()
                                    .when(!read_only, |el| {
                                        el.cursor_ew_resize()
                                            .on_drag(payload, |p, _, _, cx| cx.new(|_| p.clone()))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                            .on_click(|_, _, cx| cx.stop_propagation())
                                    })
                            };
                            let bar_tooltip: SharedString = match (task.due_date, task.end_date) {
                                (Some(start), Some(end)) if end > start => format!(
                                    "{} ({} – {})",
                                    task.title,
                                    task_rows::short_date(start, strings),
                                    task_rows::short_date(end, strings),
                                )
                                .into(),
                                (Some(start), _) => format!("{} ({})", task.title, task_rows::short_date(start, strings)).into(),
                                _ => task.title.clone().into(),
                            };
                            let middle = h_flex()
                                .id(SharedString::from(format!("timeline-body-{i}-{id}")))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .px_1()
                                .gap_1()
                                .items_center()
                                .when(!read_only, |el| {
                                    el.cursor_grab().on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                                })
                                .when(read_only, |el| el.cursor_pointer())
                                .tooltip(Tooltip::text(bar_tooltip))
                                .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx)))
                                .when(task.kind != Kind::Note, |el| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .when(!read_only, |el| {
                                                el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                            })
                                            .child(
                                                Checkbox::new(SharedString::from(format!("timeline-check-{i}-{id}")))
                                                    .size(px(12.))
                                                    .tint(Some(bar_fg))
                                                    .toggle_state(completed)
                                                    .in_progress(task.is_in_progress())
                                                    .dismissed(task.is_wont_do())
                                                    .when(!read_only, |cb| {
                                                        cb.on_click(cx.listener(move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.toggle(id, !completed, cx);
                                                        }))
                                                    }),
                                            ),
                                    )
                                })
                                .when_some(sec_time_label, |el, tz_txt| {
                                    el.child(Label::new(tz_txt).size(LabelSize::XSmall).color(Color::Custom(bar_fg.opacity(0.8))))
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .when(completed, |el| el.line_through())
                                        .child(Label::new(task.title.clone()).color(Color::Custom(bar_fg)).truncate()),
                                );
                            h_flex()
                                .id(SharedString::from(format!("timeline-{i}-{id}")))
                                .absolute()
                                .top(px(8. + 40. * n as f32))
                                .left(gpui::relative(first as f32 / visible_cols as f32))
                                .w(gpui::relative(span as f32 / visible_cols as f32))
                                .h(px(32.))
                                .px_0p5()
                                .child(
                                    h_flex()
                                        .size_full()
                                        .rounded(px(8.))
                                        .bg(tint.opacity(fill_alpha))
                                        .child(resize_handle(ResizeEdge::Start))
                                        .child(middle)
                                        .child(resize_handle(ResizeEdge::End)),
                                )
                        })),
                )
        }).collect::<Vec<_>>();
        // Under the groups the weekends stay shaded down to the bottom, as in the original.
        let filler = h_flex()
            .flex_1()
            .min_h(px(200.))
            .child(div().w(px(LABEL_WIDTH)).flex_none())
            .child(div().flex_1().h_full().mr(px(20.)).relative().overflow_hidden().child(backdrop(usize::MAX, px(4000.), cx)));
        let timeline = v_scroll("timeline-scroll", v_flex().id("timeline").child(header).children(rows).child(filler))
            .flex_1()
            .min_w_0()
            .h_full();
        h_flex()
            .flex_1()
            .min_h_0()
            .items_start()
            .child(timeline)
            .when(self.timeline.arrange_open && !archived_view, |el| el.child(self.render_arrange(strings, cx)))
            .into_any_element()
    }

    /// The original's "Arrange Tasks": the list's undated open tasks by group, as bars in their
    /// first tag's color, to drag onto a day of the Timeline.
    pub(super) fn render_arrange(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let groups = task_rows::kanban_columns(self.rows_with(strings, &HashSet::new(), &HashSet::new(), cx), strings);
        let tag_color = |task: &Task| {
            task.tags
                .first()
                .and_then(|name| self.tag_color_for(name))
                .unwrap_or(theme.colors().accent)
        };
        let bar = |task: Task, depth: usize, cx: &mut Context<Self>| {
            let id = task.id;
            let read_only = self.is_task_read_only(&task);
            let color = tag_color(&task);
            let dragged = DraggedTask { id, title: task.title.clone().into() };
            let tip_title: SharedString = task.title.clone().into();
            h_flex()
                .id(SharedString::from(format!("arrange-{id}")))
                .ml(px(depth as f32 * 14.))
                .h(px(22.))
                .px_1p5()
                .rounded(px(3.))
                .bg(color.opacity(0.7))
                .when(!read_only, |el| {
                    el.cursor_grab().on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                })
                .when(read_only, |el| el.cursor_pointer())
                .tooltip(Tooltip::text(tip_title))
                .gap_1()
                .when(task.kind == Kind::Note, |el| el.child(Icon::new(IconName::FileText).size(IconSize::XSmall)))
                .child(Label::new(task.title).size(LabelSize::XSmall).truncate())
                .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx)))
                .into_any_element()
        };
        let mut items: Vec<AnyElement> = Vec::new();
        for (idx, (label, drop, cards)) in groups.into_iter().enumerate() {
            let undated: Vec<(Task, Vec<Task>)> = cards
                .into_iter()
                .filter(|(task, _)| !task.is_closed())
                .map(|(task, subtasks)| (task, subtasks.into_iter().filter(|t| t.due_date.is_none() && !t.is_closed()).collect::<Vec<_>>()))
                .filter(|(task, subtasks)| task.due_date.is_none() || !subtasks.is_empty())
                .collect();
            let count: usize = undated.iter().map(|(t, s)| usize::from(t.due_date.is_none()) + s.len()).sum();
            if count == 0 {
                continue;
            }
            let collapse_id = match &drop {
                Some(DropTarget::Section { list, section }) => format!("arrange:sec:{list:?}:{section:?}"),
                Some(DropTarget::List(Some(id))) => format!("arrange:sub:{id}"),
                _ => format!("arrange:{idx}:{label}"),
            };
            let collapse_key = task_rows::CollapseKey::Label(collapse_id.clone());
            let collapsed = self.collapsed_days.contains(&collapse_key);
            let toggle_key = collapse_key.clone();
            items.push(
                h_flex()
                    .id(SharedString::from(collapse_id))
                    .pt_2()
                    .pb_1()
                    .px_1()
                    .gap_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.colors().ghost_element_hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(toggle_key.clone(), cx)))
                    .child(Icon::new(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown }).size(IconSize::XSmall).color(Color::Muted))
                    .child(Label::new(label).size(LabelSize::Small).weight(FontWeight::SEMIBOLD))
                    .child(ui::motion::Counter::new("item-count", count).size(LabelSize::XSmall).color(Color::Muted))
                    .into_any_element(),
            );
            if !collapsed {
                for (task, subtasks) in undated {
                    if task.due_date.is_none() {
                        items.push(bar(task, 0, cx));
                    }
                    for subtask in subtasks {
                        items.push(bar(subtask, 1, cx));
                    }
                }
            }
        }
        let no_undated = items.is_empty();
        v_scroll(
            "todo-arrange-tasks-scroll",
            v_flex()
                .id("arrange-tasks")
                .px_2()
                .pt_2()
                .gap_1()
                .child(
                    h_flex()
                        .child(div().flex_1().child(Label::new(strings.arrange_tasks).weight(FontWeight::SEMIBOLD)))
                        .child(
                            IconButton::new("arrange-close", IconName::X)
                                .size(px(22.))
                                .icon_size(IconSize::Small)
                                .tooltip(Tooltip::text(strings.close))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.timeline.arrange_open = false;
                                    cx.notify();
                                })),
                        ),
                )
                .when(no_undated, |el| {
                    el.child(
                        div()
                            .pt_4()
                            .px_2()
                            .child(EmptyState::new(IconName::CalendarCheck, strings.no_tasks).max_width(px(180.))),
                    )
                })
                .children(items),
        )
        .w(px(220.))
        .flex_none()
        .h_full()
        .border_l_1()
        .border_color(theme.colors().border_variant)
        .into_any_element()
    }

}
