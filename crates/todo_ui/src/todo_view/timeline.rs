use super::*;

const ARRANGE_WIDTH: Pixels = px(220.);
const BAR_HEIGHT: Pixels = px(32.);

fn bar_top(row: usize) -> Pixels {
    px(8. + 40. * row as f32)
}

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

fn secondary_time_label(day: NaiveDate, time: chrono::NaiveDateTime, strings: &Strings, cx: &App) -> String {
    let label = crate::calendar::format_time(time.time(), strings, cx);
    match (time.date() - day).num_days() {
        0 => label,
        delta => format!("{label}{delta:+}"),
    }
}

fn task_clock_label(task: &Task, zone: &str, strings: &Strings, cx: &App) -> Option<String> {
    let day = task.due_date?;
    let primary = crate::calendar::format_time(task.due_time?, strings, cx);
    let Some(time) = crate::calendar::task_datetime_in_timezone(task, zone) else {
        // A nonexistent local time during a DST jump still has a saved wall clock.
        return Some(primary);
    };
    let secondary = secondary_time_label(day, time, strings, cx);
    Some(format!("{primary} ({secondary})"))
}

fn visible_timeline_bar(task: &Task, days: &[NaiveDate]) -> Option<(usize, usize)> {
    let start = task.due_date?;
    let end = task.effective_end_date()?;
    // A range entirely on hidden days has no columns, even between visible dates.
    let first = days.partition_point(|day| *day < start);
    let after = days.partition_point(|day| *day <= end);
    (first < after).then(|| (first, after - first))
}

impl TodoView {
    pub(super) fn toggle_timeline_weekends(&mut self, cx: &mut Context<Self>) {
        let next = !self.timeline.show_weekends;
        let result = self.set_layout_setting("timeline_show_weekends", if next { "1" } else { "0" });
        self.check(result);
        self.timeline.show_weekends = next;
        self.timeline_visibility_changed(cx);
    }

    pub(super) fn set_timeline_color_by(&mut self, choice: ColorBy, cx: &mut Context<Self>) {
        let result = self.set_layout_setting("timeline_color_by", choice.code());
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
        let result = self.set_layout_setting("timeline_secondary_tz", cleaned.as_deref().unwrap_or(""));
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
            .min_w_0()
            .max_w(px(152.))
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
                    .child(Label::new(label).size(LabelSize::Small).truncate_with_tooltip("timeline-city"))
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
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_timeline_secondary_tz(None, cx);
                                                window.focus(&this.list_focus, cx);
                                            })),
                                    )
                                    .children(tz_choices.into_iter().map(|zone| {
                                        let active = self.timeline.secondary_tz.as_deref() == Some(zone);
                                        ListItem::new(SharedString::from(format!("timeline-tz-{zone}")))
                                            .height(px(28.))
                                            .toggle_state(active)
                                            .child(Label::new(zone).size(LabelSize::Small).truncate())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.set_timeline_secondary_tz(Some(zone.to_owned()), cx);
                                                window.focus(&this.list_focus, cx);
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
                                    let result = this.set_layout_setting(&format!("timeline_scale:{}", this.view_key()), &i.to_string());
                                    this.check(result);
                                    this.timeline_visibility_changed(cx);
                                }))
                        }))
                        .into_any_element(),
                ))
            })
            .into_any_element()
    }

    /// The original's Timeline: the groups as rows, the coming days as columns (weekends shaded),
    /// and each dated task as a bar from its date to the end of its duration; a click opens it.
    fn timeline_cache_data(&self, strings: &Strings, cx: &App) -> Rc<TimelineCacheData> {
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
        let today = Self::today();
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
                // Keep Today/Tomorrow. Use the calendar's short weekday and date
                // for later days so next week's groups have distinguishable names.
                let label = match drop {
                    Some(DropTarget::Due(Some(day))) if (day - today).num_days() > 1 => {
                        task_rows::card_due_label(day, None, today, strings, cx)
                    }
                    _ => label,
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

    /// Navigate the rendered bars, excluding folded groups, undated tasks and other periods.
    pub(super) fn timeline_task_ids(&self, strings: &Strings, cx: &App) -> Vec<Id> {
        self.timeline_cache_data(strings, cx)
            .groups
            .iter()
            .filter(|(key, _, _)| !self.timeline.folded.contains(key))
            .flat_map(|(_, _, bars)| bars.iter().map(|(task, _, _)| task.id))
            .collect()
    }

    pub(super) fn timeline_visibility_changed(&mut self, cx: &mut Context<Self>) {
        // Ctrl/Cmd-click extends a single selection too. Do not keep a hidden anchor.
        if self.selected.is_some() || self.is_multi_selecting() {
            let visible: HashSet<_> = self.timeline_task_ids(i18n::t(cx), cx).into_iter().collect();
            if self.selected.is_some_and(|id| !visible.contains(&id)) || !self.multi_selected.is_subset(&visible) {
                self.selected = None;
                self.selection_anchor = None;
                self.clear_multi_selection(cx);
                self.detail.update(cx, |detail, cx| detail.show(None, cx));
            }
        }
        cx.notify();
    }

    pub(super) fn reveal_timeline_bar(&self, id: Id, cx: &App) {
        // Scroll children are groups. A single group can be taller than the viewport.
        let scroll = &self.timeline.scroll;
        let viewport = scroll.bounds();
        let cached = self.timeline_cache_data(i18n::t(cx), cx);
        for (i, (key, _, bars)) in cached.groups.iter().enumerate() {
            if self.timeline.folded.contains(key) {
                continue;
            }
            let Some(row) = bars.iter().position(|(task, _, _)| task.id == id) else { continue };
            if let Some(group) = scroll.bounds_for_item(i) {
                let mut offset = scroll.offset();
                let y = group.top() + bar_top(row) + offset.y;
                let last = (viewport.bottom() - BAR_HEIGHT).max(viewport.top());
                offset.y += y.clamp(viewport.top(), last) - y;
                scroll.set_offset(offset);
            }
            break;
        }
    }

    pub(super) fn render_timeline(&self, strings: &'static Strings, cx: &mut Context<Self>) -> AnyElement {
        let render = cx.processor(move |this, size: gpui::Size<Pixels>, _, cx| {
            let arrange = this.timeline.arrange_open && !this.is_current_view_archived_list();
            // On a narrow board the detail pane and the arrange panel can
            // otherwise leave only a few pixels for the dates and drop targets.
            let below = arrange && size.width < ARRANGE_WIDTH + px(320.);
            let grid_width = if arrange && !below { size.width - ARRANGE_WIDTH } else { size.width };
            let grid = this.render_timeline_grid(strings, grid_width, cx);
            div()
                .size_full()
                .flex()
                .when(below, |el| el.flex_col())
                .child(div().min_w_0().min_h_0().flex_1().child(grid))
                .when(arrange, |el| {
                    el.child(this.render_arrange(strings, below.then_some(size.height), cx))
                })
        });
        gpui::container_query(render).flex_1().min_h_0().min_w_0().into_any_element()
    }

    fn render_timeline_grid(&self, strings: &'static Strings, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        // The original's scales: Day shows ten days, Week three weeks, Month six; the arrows move
        // by a week, two weeks or a month.
        let scale = self.timeline.scale;
        let step = [7i64, 14, 30][scale];
        let theme = cx.theme().clone();
        let today = Self::today();
        let from = self.timeline.from;
        let today_line = theme.status().error;
        let weekend = |date: &NaiveDate| matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
        let cached = self.timeline_cache_data(strings, cx);
        let days = &cached.days;
        let grouped = cached.groups.iter().any(|(_, label, _)| !label.is_empty());
        let label_width = px(if grouped { 108. } else { 32. });
        let grid_width = (width - label_width - px(20.)).max(px(0.));
        let day_width = grid_width / days.len().max(1) as f32;
        let last = days.last().copied().unwrap_or(from);
        let month_label = if from.month() == last.month() {
            strings.months[from.month0() as usize].to_owned()
        } else {
            format!("{} – {}", strings.months_short[from.month0() as usize], strings.months_short[last.month0() as usize])
        };
        let scale_button = self.render_scale_button(strings, cx);
        let tz_button = self.render_timeline_tz_button(strings, cx);
        let dual_clock = self.timeline.secondary_tz.as_deref().and_then(|tz_name| {
            let now_local = Local::now();
            let sec_time = crate::calendar::datetime_in_timezone(now_local, tz_name)?;
            let city = tz_name.rsplit('/').next().unwrap_or(tz_name).replace('_', " ");
            Some(format!(
                "{} {} · {} {}",
                strings.timezone_local,
                crate::calendar::format_time(now_local.time(), strings, cx),
                city,
                secondary_time_label(now_local.date_naive(), sec_time, strings, cx)
            ))
        });
        let shift = |delta: i64| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.timeline.from += chrono::Duration::days(delta);
                this.timeline_visibility_changed(cx);
            })
        };
        // The day columns behind each row, so that weekends stay shaded all the way down; a bar
        // dropped on one moves or resizes its task there.
        let archived_view = self.is_current_view_archived_list();
        let accent = theme.colors().accent;
        let backdrop = |row: usize, cx: &mut Context<Self>| {
            h_flex().absolute().inset_0().children(days.iter().map(|&date| {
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
        let split_toolbar = width < px(if dual_clock.is_some() { 600. } else { 320. });
        let period = h_flex()
            .min_w_0()
            .gap_2()
            .justify_between()
            .when(split_toolbar, |el| el.w_full().h(px(20.)))
            .when(!split_toolbar, |el| el.flex_1().mr_2())
            .child(
                Label::new(month_label)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate_with_tooltip("timeline-months"),
            )
            .when_some(dual_clock, |el, text| {
                el.child(
                    Label::new(text)
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate_with_tooltip("timeline-clocks"),
                )
            });
        let controls = h_flex()
            .min_w_0()
            .max_w_full()
            .h(px(30.))
            .when(split_toolbar, |el| el.w_full().justify_end())
            .child(
                div()
                    .id("timeline-today")
                    .flex_none()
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
                        this.timeline_visibility_changed(cx);
                    })),
            )
            .child(scale_button)
            .child(tz_button);
        // At dense scales leave enough room for two digits. Reserve today's
        // position even if it falls between two regularly spaced labels.
        let stride = (21. / f32::from(day_width).max(1.)).ceil() as usize;
        let week = if self.timeline.show_weekends { 7 } else { 5 };
        let interval = if scale == 2 { week.max(stride) } else { stride };
        let today_col = days.iter().position(|day| *day == today);
        let header = v_flex()
            .flex_none()
            .child(
                h_flex()
                    .px_3()
                    .when(split_toolbar, |el| el.flex_col())
                    .child(period)
                    .child(controls),
            )
            .child(
                h_flex()
                    .h(px(34.))
                    .border_b_1()
                    .border_color(theme.colors().border_variant)
                    .child(
                        h_flex()
                            .w(label_width)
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
                    .child(h_flex().flex_1().min_w_0().h_full().children(days.iter().enumerate().map(|(index, date)| {
                        let is_today = *date == today;
                        let labelled = index.is_multiple_of(interval)
                            && today_col.is_none_or(|col| col.abs_diff(index) >= stride);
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
                .flex_none()
                .h(height)
                .border_b_1()
                .border_color(theme.colors().border_variant)
                .child(
                    h_flex()
                        .id(SharedString::from(format!("timeline-group-{i}")))
                        .w(label_width)
                        .flex_none()
                        .h_full()
                        .items_start()
                        .gap_1()
                        .pl_2()
                        .pt(px(14.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.colors().ghost_element_hover))
                        .child(Icon::new(if folded { IconName::ChevronRight } else { IconName::ChevronDown }).size(IconSize::XSmall).color(Color::Muted))
                        .when(!label.is_empty(), |el| {
                            el.child(
                                div()
                                    .min_w_0()
                                    .pr_1()
                                    .text_size(LabelSize::Small.pixels())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(px(16.))
                                    .line_clamp(if folded { 1 } else { 2 })
                                    .text_ellipsis()
                                    .child(ui::text_with_overflow_tooltip("timeline-group-title", label.clone().into())),
                            )
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.list_focus, cx);
                            if !this.timeline.folded.remove(&fold_id) {
                                this.timeline.folded.insert(fold_id.clone());
                            }
                            this.timeline_visibility_changed(cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .mr(px(20.))
                        .relative()
                        .child(backdrop(i, cx))
                        .children(bars.iter().enumerate().map(|(n, bar)| {
                            self.render_timeline_bar(i, n, bar, grid_width, day_width, cx)
                        })),
                )
        }).collect::<Vec<_>>();
        let filler = h_flex()
            .flex_1()
            .min_h_0()
            .child(div().w(label_width).flex_none())
            .child(div().flex_1().h_full().mr(px(20.)).relative().child(backdrop(usize::MAX, cx)));
        let grid = self.bind_task_list_actions(
            v_flex().id("timeline").track_focus(&self.list_focus),
            cx,
        );
        v_flex()
            .size_full()
            .child(header)
            .child(
                v_scroll("timeline-scroll", grid.children(rows).child(filler))
                    .track_scroll(&self.timeline.scroll)
                    .flex_1()
                    .min_h_0(),
            )
            .into_any_element()
    }

    fn render_timeline_bar(
        &self,
        group: usize,
        row: usize,
        (task, first, span): &(Task, usize, usize),
        grid_width: Pixels,
        day_width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let left = day_width * *first as f32;
        let bar_width = day_width * *span as f32;
        let right = (grid_width - left - bar_width).max(px(0.));
        let id = task.id;
        let completed = task.is_completed();
        let read_only = self.is_task_read_only(task);
        let tint = self.timeline_bar_color(task, &theme);
        let fill = task_rows::task_bar_fill(tint, task.is_closed(), self.timeline.modern);
        let effective_bg = theme.colors().background.blend(fill);
        let handle_title: SharedString = task.title.clone().into();
        let dragged = DraggedTask { id, title: handle_title.clone() };
        let span_start = task.due_date.unwrap_or_else(Self::today);
        let span_end = task.end_date.unwrap_or(span_start).max(span_start);
        let sec_time_label = self.timeline.secondary_tz.as_deref()
            .and_then(|zone| task_clock_label(task, zone, strings, cx));
        // A task owns its row. Short bars can use the free space on either side
        // for the title without changing their dates or covering another task.
        let outside = bar_width < px(if sec_time_label.is_some() { 220. } else { 132. })
            && right.max(left) > bar_width;
        let fill_fg = theme::foreground_on(&[effective_bg], 4.5);
        let bar_fg = if outside { theme.colors().text } else { fill_fg };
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
                .id(SharedString::from(format!("timeline-resize-{tag}-{group}-{id}")))
                .flex_none()
                .w((bar_width * 0.2).min(px(6.)))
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
        let target = |part: &'static str| {
            h_flex()
                .id(SharedString::from(format!("timeline-{part}-{group}-{id}")))
                .min_w_0()
                .h_full()
                .when(!read_only, |el| {
                    el.cursor_grab().on_drag(dragged.clone(), |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                })
                .when(read_only, |el| el.cursor_pointer())
                .tooltip(Tooltip::text(bar_tooltip.clone()))
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.handle_row_click(id, event.modifiers(), window, cx);
                }))
        };
        let label = target("body")
            .px_1()
            .gap_1()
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
                            Checkbox::new(SharedString::from(format!("timeline-check-{group}-{id}")))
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
                el.child(
                    Label::new(tz_txt)
                        .size(LabelSize::XSmall)
                        .color(Color::Custom(bar_fg.opacity(0.8)))
                        .truncate(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(completed, |el| el.line_through())
                    .child(Label::new(handle_title.clone()).color(Color::Custom(bar_fg)).truncate()),
            );
        let (middle, caption) = if outside {
            let on_right = right >= left;
            let caption = label
                .absolute()
                .top_0()
                .px_2()
                .max_w(right.max(left))
                .when(on_right, |el| el.left(left + bar_width))
                .when(!on_right, |el| el.right(grid_width - left));
            let time = task.due_time
                .filter(|_| *span == 1 && self.timeline.secondary_tz.is_none())
                .map(|time| crate::calendar::format_time(time, strings, cx))
                .filter(|time| bar_width >= px(if time.len() <= 5 { 50. } else { 84. }));
            let fill = target("fill").justify_center().when_some(time, |el, text| {
                el.child(
                    Label::new(text)
                        .size(LabelSize::XSmall)
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Custom(fill_fg)),
                )
            });
            (fill, Some(caption))
        } else {
            (label, None)
        };
        div()
            .id(SharedString::from(format!("timeline-{group}-{id}")))
            .absolute()
            .top(bar_top(row))
            .w_full()
            .h(BAR_HEIGHT)
            .when(self.is_task_selected(id), |el| el.rounded(px(6.)).bg(theme.colors().accent.opacity(0.10)))
            .child(
                div()
                    .absolute()
                    .left(left)
                    .w(bar_width)
                    .h_full()
                    .when(bar_width > px(14.), |el| el.px_0p5())
                    .child(
                        h_flex()
                            .size_full()
                            .rounded(px(8.))
                            .bg(fill)
                            .child(resize_handle(ResizeEdge::Start))
                            .child(middle.flex_1())
                            .child(resize_handle(ResizeEdge::End)),
                    ),
            )
            .children(caption)
            .into_any_element()
    }

    /// The original's "Arrange Tasks": the list's undated open tasks by group, as bars in their
    /// first tag's color, to drag onto a day of the Timeline.
    fn render_arrange(&self, strings: &'static Strings, board_height: Option<Pixels>, cx: &mut Context<Self>) -> AnyElement {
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
                .flex_none()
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
            let label = if label.is_empty() { strings.group_no_date.to_owned() } else { label };
            items.push(
                h_flex()
                    .id(SharedString::from(collapse_id))
                    .flex_none()
                    .pt_2()
                    .pb_1()
                    .px_1()
                    .gap_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.colors().ghost_element_hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(toggle_key.clone(), cx)))
                    .child(Icon::new(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown }).size(IconSize::XSmall).color(Color::Muted))
                    .child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .weight(FontWeight::SEMIBOLD)
                            .truncate_with_tooltip("arrange-group"),
                    )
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
        let max_height = if items.is_empty() { px(94.) } else { px(210.) };
        v_flex()
            .flex_none()
            .border_color(theme.colors().border_variant)
            .map(|el| match board_height {
                Some(height) => el.border_t_1().h((height * 0.38).min(max_height)),
                None => el.border_l_1().w(ARRANGE_WIDTH),
            })
            .p_2()
            .gap_1()
            .child(
                h_flex()
                    .flex_none()
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(strings.arrange_tasks)
                                .weight(FontWeight::SEMIBOLD)
                                .truncate_with_tooltip("arrange-title"),
                        ),
                    )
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
            .map(|panel| {
                if items.is_empty() {
                    panel.child(
                        EmptyState::new(IconName::CalendarCheck, strings.arrange_empty)
                            .max_width(px(180.))
                            .when(board_height.is_some(), EmptyState::compact),
                    )
                } else {
                    panel.child(
                        v_scroll("todo-arrange-tasks-scroll", v_flex().id("arrange-tasks").gap_1().children(items))
                            .flex_1()
                            .min_h_0()
                            .compact(),
                    )
                }
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_all(
        store: Rc<Store>,
        height: f32,
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::Entity<TodoView>, &mut gpui::VisualTestContext) {
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
            crate::keymap::load_default(&assets::Assets, cx).unwrap();
        });
        let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store, window, cx));
        cx.simulate_resize(gpui::size(px(1100.), px(height)));
        cx.update(|window, cx| view.update(cx, |v, cx| v.select_view(View::All, window, cx)));
        cx.run_until_parked();
        (view, cx)
    }

    #[gpui::test]
    fn timeline_keyboard_uses_the_visible_range_and_unfolded_groups(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let day = TodoView::today();
        store.set_setting("group:all", GroupBy::Date.key()).unwrap();
        let add = |name: &str, offset| {
            let task = store.add_task(name).unwrap();
            store.set_due(task.id, Some(day + Duration::days(offset)), None).unwrap();
            task.id
        };
        add("Past", -5);
        let now = add("Today", 0);
        let next = add("Tomorrow", 1);
        add("Later", 60);
        store.add_task("Undated").unwrap();
        let original = store.tasks().unwrap();
        let (view, cx) = open_all(store.clone(), 580., cx);
        cx.simulate_keystrokes("v t");
        cx.run_until_parked();
        let header = cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(v.uses_timeline_layout());
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), vec![now, next]);
            let cached = v.timeline_cache_data(i18n::t(cx), cx);
            let group = cached.groups.iter().position(|(_, _, bars)| bars.iter().any(|b| b.0.id == now)).unwrap();
            let bounds = v.timeline.scroll.bounds_for_item(group).unwrap();
            gpui::point(bounds.left() + px(16.), bounds.top() + px(18.))
        });
        cx.simulate_keystrokes("down");
        cx.update(|_, cx| assert_eq!(view.read(cx).selected, Some(now)));
        // A later Ctrl/Cmd click must not re-select the previously focused, folded bar.
        cx.simulate_click(header, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(v.selected_task_ids().is_empty());
            assert!(v.selection_anchor.is_none());
        });
        cx.simulate_click(header, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("down shift-down");
        cx.update(|_, cx| assert_eq!(view.read(cx).multi_selected, HashSet::from([now, next])));
        cx.simulate_click(header, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(v.multi_selected.is_empty());
            assert_eq!(v.visible_task_ids(i18n::t(cx), cx), vec![next]);
        });
        cx.simulate_keystrokes("secondary-a");
        cx.update(|_, cx| assert_eq!(view.read(cx).selected_task_ids(), vec![next]));
        cx.simulate_click(header, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("secondary-a");
        cx.update(|_, cx| assert_eq!(view.read(cx).multi_selected, HashSet::from([now, next])));
        cx.simulate_keystrokes("v l");
        cx.update(|_, cx| {
            assert!(!view.read(cx).uses_board_layout());
            assert_eq!(view.read(cx).visible_task_ids(i18n::t(cx), cx).len(), 5);
        });
        assert_eq!(store.tasks().unwrap(), original);
    }

    #[gpui::test]
    fn timeline_selection_cannot_include_newly_hidden_bars(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        store.set_setting("timeline:all", "1").unwrap();
        store.set_setting("group:all", GroupBy::None.key()).unwrap();
        let day = TodoView::today();
        let open = store.add_task("Open").unwrap().id;
        let done = store.add_task("Done").unwrap().id;
        store.set_due(open, Some(day), None).unwrap();
        store.set_due(done, Some(day), None).unwrap();
        store.set_completed(done, true).unwrap();
        let original = store.tasks().unwrap();
        let (view, cx) = open_all(store.clone(), 580., cx);
        cx.simulate_keystrokes("secondary-a");
        cx.update(|_, cx| view.update(cx, |v, cx| {
            assert_eq!(v.multi_selected, HashSet::from([open, done]));
            v.toggle_view_flag("show_completed", true, cx);
            assert!(v.selected_task_ids().is_empty());
        }));
        cx.simulate_keystrokes("secondary-a");
        cx.update(|_, cx| view.update(cx, |v, cx| {
            assert_eq!(v.selected_task_ids(), vec![open]);
            v.toggle_view_flag("show_completed", true, cx);
            assert_eq!(v.selected_task_ids(), vec![open]);
            v.timeline.from = day + Duration::days(7);
            v.timeline_visibility_changed(cx);
            assert!(v.selected_task_ids().is_empty());
        }));
        assert_eq!(store.tasks().unwrap(), original);
    }

    #[gpui::test]
    fn timeline_keyboard_reveals_bars_inside_a_tall_group(cx: &mut gpui::TestAppContext) {
        let store = Rc::new(Store::open_in_memory().unwrap());
        store.set_setting("timeline:all", "1").unwrap();
        store.set_setting("group:all", GroupBy::None.key()).unwrap();
        for i in 0..24 {
            let task = store.add_task(&format!("Bar {i}")).unwrap();
            store.set_due(task.id, Some(TodoView::today()), None).unwrap();
        }
        let (view, cx) = open_all(store, 440., cx);
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let v = view.read(cx);
            let ids = v.visible_task_ids(i18n::t(cx), cx);
            assert_eq!(v.selected, ids.last().copied());
            let scroll = &v.timeline.scroll;
            let top = scroll.bounds_for_item(0).unwrap().top() + bar_top(ids.len() - 1) + scroll.offset().y;
            assert!(top >= scroll.bounds().top());
            assert!(top + BAR_HEIGHT <= scroll.bounds().bottom() + px(1.));
        });
    }

    #[gpui::test]
    fn timeline_clock_keeps_saved_time_in_dst_gaps_and_marks_day_changes(cx: &mut gpui::TestAppContext) {
        let store = Store::open_in_memory().unwrap();
        let mut task = store.add_task("Early").unwrap();
        task.timezone = Some("America/New_York".into());
        task.is_floating = false;
        task.due_date = NaiveDate::from_ymd_opt(2027, 3, 14);
        cx.update(|cx| {
            let strings = &i18n::EN;
            assert_eq!(task_clock_label(&task, "UTC", strings, cx), None);
            task.due_time = chrono::NaiveTime::from_hms_opt(2, 30, 0);
            let primary = crate::calendar::format_time(task.due_time.unwrap(), strings, cx);
            assert_eq!(task_clock_label(&task, "UTC", strings, cx), Some(primary));
            task.due_time = chrono::NaiveTime::from_hms_opt(1, 30, 0);
            let west = task_clock_label(&task, "America/Los_Angeles", strings, cx).unwrap();
            assert!(west.ends_with("-1)"));
            task.due_time = chrono::NaiveTime::from_hms_opt(23, 45, 0);
            let east = task_clock_label(&task, "Asia/Tokyo", strings, cx).unwrap();
            assert!(east.ends_with("+1)"));
        });
    }

    #[test]
    fn projected_bars_match_calendar_days_across_year_and_hidden_weekends() {
        let store = Store::open_in_memory().unwrap();
        let mut task = store.add_task("Range").unwrap();
        let start = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(); // Friday
        let day = |offset| start + Duration::days(offset);
        for count in [0, 10, 22, 45] {
            for weekends in [false, true] {
                let days: Vec<_> = (0..count)
                    .map(day)
                    .filter(|d| weekends || d.weekday().number_from_monday() <= 5)
                    .collect();
                task.due_date = None;
                task.end_date = None;
                assert_eq!(visible_timeline_bar(&task, &days), None);
                for first in -3..=count + 1 {
                    task.due_date = Some(day(first));
                    for len in [-1, 0, 1, 2, 6, 45] {
                        task.end_date = (len != 0).then(|| day(first + len));
                        let columns: Vec<_> = days.iter().enumerate()
                            .filter_map(|(i, date)| task.occurs_on(*date).then_some(i))
                            .collect();
                        assert_eq!(
                            visible_timeline_bar(&task, &days),
                            columns.first().map(|&i| (i, columns.len())),
                            "count={count} weekends={weekends} first={first} len={len}"
                        );
                    }
                }
            }
        }
    }
}
