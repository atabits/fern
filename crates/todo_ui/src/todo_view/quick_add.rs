use super::*;

/// What the add field's "▾" menu set for the next task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AddDraft {
    pub(super) priority: Option<Priority>,
    /// `Some(None)` is the Inbox.
    pub(super) list: Option<Option<Id>>,
    pub(super) note: bool,
    pub(super) tags: Vec<String>,
    /// The date picked with the field's calendar button, with its time, reminders and repeat;
    /// a typed date wins.
    pub(super) date: Option<NaiveDate>,
    pub(super) time: Option<chrono::NaiveTime>,
    /// `None` keeps the default reminder from the settings.
    pub(super) reminders: Option<Vec<i64>>,
    pub(super) repeat: Option<fern_core::Recurrence>,
    /// Files picked with the menu's Attachment, attached once the task is added.
    pub(super) files: Vec<std::path::PathBuf>,
    /// The end the picker's Duration tab set, with the start in `date` and `time`.
    pub(super) end: Option<(NaiveDate, Option<chrono::NaiveTime>)>,
    /// Horizon bucket chosen from the quick-add date picker (mutually exclusive with `date`).
    pub(super) horizon: Option<fern_core::Horizon>,
    /// Hard external deadline chosen from the quick-add date picker (orthogonal to `date` and `horizon`).
    pub(super) deadline: Option<NaiveDate>,
}


impl AddDraft {
    fn options(&self, active_inline_project: Option<Id>) -> fern_core::quick_add::QuickAddOptions<'_> {
        fern_core::quick_add::QuickAddOptions {
            priority: self.priority,
            list: self.list,
            note: self.note,
            tags: &self.tags,
            date: self.date,
            time: self.time,
            reminders: self.reminders.as_deref(),
            repeat: self.repeat.as_ref(),
            end: self.end,
            horizon: self.horizon,
            deadline: self.deadline,
            active_inline_project,
        }
    }
}

struct ColumnInput {
    input: Entity<TextInput>,
    target: DropTarget,
    close_after_save: bool,
}

impl TodoView {
    /// A task from a template, placed like a typed one: in the current list, tag or day.
    pub(super) fn add_from_template(&mut self, template: Id, cx: &mut Context<Self>) {
        self.quick_add.templates_open = false;
        let today = Self::today();
        let result = (|| -> anyhow::Result<Task> {
            let task = self.store.add_from_template(template)?;
            match &self.view {
                View::Today | View::Next7Days => self.store.set_due(task.id, Some(today), None)?,
                View::Tomorrow => self.store.set_due(task.id, Some(today + Duration::days(1)), None)?,
                View::List(list) => {
                    let target = self.active_inline_project.unwrap_or(*list);
                    self.store.set_list(task.id, Some(target))?;
                }
                View::Tag(tag) if !task.tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) => {
                    let mut tags = task.tags.clone();
                    tags.push(tag.clone());
                    self.store.set_tags(task.id, &tags)?;
                }
                _ => {}
            }
            Ok(task)
        })();
        if let Some(task) = self.check(result) {
            crate::data_version::data_changed(cx.entity_id(), cx);
            self.reload(cx);
            self.select(task.id, cx);
        }
    }

    pub(super) fn render_templates(&self, strings: &Strings, cx: &mut Context<Self>) -> AnyElement {
        let templates = &self.cached_templates;
        let theme = cx.theme().clone();
        popover(cx)
            .w(px(280.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.quick_add.templates_open = false;
                cx.notify();
            }))
            .child(div().px_2().py_1().child(Label::new(strings.templates).weight(FontWeight::SEMIBOLD)))
            .when(templates.is_empty(), |el| {
                el.child(div().px_2().py_2().child(Label::new(strings.no_templates).size(LabelSize::Small).color(Color::Muted)))
            })
            .children(templates.iter().cloned().map(|template| {
                let id = template.id;
                let template_title = template.title.clone();
                let group = SharedString::from(format!("template-{id}"));
                let tags = (!template.tags.is_empty())
                    .then(|| template.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "));
                let checklist = template.checklist.len();
                h_flex()
                    .id(group.clone())
                    .group(group.clone())
                    .when(cfg!(test), |el| el.debug_selector(move || format!("template-{id}")))
                    .h(px(34.))
                    .px_2()
                    .gap_2()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.colors().element_hover))
                    .child(Icon::new(IconName::LayoutTemplate).size(IconSize::Small).color(Color::Muted))
                    .child(div().flex_1().min_w_0().child(Label::new(template.title).truncate()))
                    .children(tags.map(|t| Label::new(t).size(LabelSize::XSmall).color(Color::Muted)))
                    .when(checklist > 0, |el| {
                        el.child(Icon::new(IconName::ListChecks).size(IconSize::XSmall).color(Color::Muted))
                            .child(Label::new(checklist.to_string()).size(LabelSize::XSmall).color(Color::Muted))
                    })
                    .child(
                        div()
                            .opacity(if crate::touch::active() { 1. } else { 0. })
                            .group_hover(group, |s| s.opacity(1.))
                            .when(cfg!(test), |el| el.debug_selector(move || format!("delete-template-{id}")))
                            .child(
                                IconButton::new(SharedString::from(format!("delete-template-{id}")), IconName::X)
                                    .size(px(20.))
                                    .icon_size(IconSize::XSmall)
                                    .icon_color(Color::Muted)
                                    .hover_icon_color(Color::Error)
                                    .tooltip(Tooltip::text(strings.delete))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.quick_add.templates_open = false;
                                        this.overlays.confirm_delete = Some(ConfirmDeleteTarget::Template(id, template_title.clone()));
                                        cx.notify();
                                    })),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.add_from_template(id, cx)))
            }))
            .into_any_element()
    }

    /// The system-wide Quick Add's task: added as from All, so that it takes the Settings'
    /// defaults (the default list among them) and nothing from the view or the add field's menu.
    /// Adds a task from the system-wide Quick Add window, with optional date, priority, and list.
    pub fn add_quick_with(
        &mut self,
        text: &str,
        date: Option<NaiveDate>,
        priority: Option<Priority>,
        list: Option<Option<Id>>,
        cx: &mut Context<Self>,
    ) {
        self.try_add_quick_with(text, date, priority, list, cx);
    }

    /// The caller can keep a failed system-wide entry open without changing
    /// the original `add_quick_with` API used by other hosts.
    pub fn try_add_quick_with(
        &mut self,
        text: &str,
        date: Option<NaiveDate>,
        priority: Option<Priority>,
        list: Option<Option<Id>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.refresh.is_dirty() {
            let context = self.store.read_snapshot(|s| Ok((s.preferences()?, s.lists()?)));
            let Some((preferences, lists)) = self.check(context) else {
                cx.notify();
                return false;
            };
            self.preferences = preferences;
            self.lists = lists;
            self.refresh_list_colors();
            self.refresh_archived_list_ids();
            self.panel_dnd.lists_index_dirty = true;
        }
        let draft = AddDraft { date, priority, list, ..Default::default() };
        let result = self.add_task_as(text, &View::All, &draft, cx);
        if self.check(result).is_none() {
            cx.notify();
            return false;
        }
        if self.refresh.is_active() {
            self.reload(cx);
        } else {
            crate::data_version::data_changed_scoped(
                cx.entity_id(),
                crate::data_version::DataScope::TASKS | crate::data_version::DataScope::LISTS,
                cx,
            );
            let _ = self.refresh.mark_dirty_or_reload();
        }
        true
    }

    pub fn add_quick(&mut self, text: &str, cx: &mut Context<Self>) {
        self.add_quick_with(text, None, None, None, cx);
    }

    fn attach_draft_files(&mut self, task_id: Id, files: Vec<std::path::PathBuf>, cx: &App) {
        let strings = i18n::t(cx);
        let errors: Vec<_> = files
            .into_iter()
            .filter_map(|file| {
                let result =
                    crate::attachments_dir().and_then(|dir| self.store.add_attachment(task_id, &file, &dir));
                let error = result.err()?;
                let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
                Some(
                    strings
                        .attachment_failed
                        .replace("{file}", &name)
                        .replace("{error}", &crate::sync::attachment_error(&error, strings)),
                )
            })
            .collect();
        self.quick_add.attachment_error = (!errors.is_empty()).then(|| errors.join("\n"));
    }

    #[cfg(debug_assertions)]
    pub(super) fn add_task(&mut self, input: &str, cx: &App) -> Option<Task> {
        let result = self.add_task_as(input, &self.view, &self.quick_add.draft, cx);
        let task = self.check(result)?;
        let files = std::mem::take(&mut self.quick_add.draft.files);
        self.attach_draft_files(task.id, files, cx);
        Some(task)
    }

    /// Adds a task from the add field's text as if typed in `view` with `draft`'s choices.
    pub(super) fn add_task_as(&self, input: &str, view: &View, draft: &AddDraft, cx: &App) -> anyhow::Result<Task> {
        let (fields, top) = draft.options(self.active_inline_project).resolve(
            input, view, &self.lists, &self.preferences, Self::today(),
            self.preferences.features.horizons && crate::calendar::horizons_enabled(cx),
        );
        self.store.create_task(fields, top)
    }

    /// Highlights what quick add recognizes in the field and shows the recognized date or horizon.
    pub(super) fn update_quick_add_hint(&mut self, cx: &mut Context<Self>) {
        let text = self.quick_add.input.read(cx).text().to_owned();
        let list_names = fern_core::quick_add::list_match_candidates(&self.lists);
        let parsed = fern_core::parse_quick_add_with_horizons(
            &text,
            Self::today(),
            &list_names,
            self.preferences.recognition,
            self.preferences.features.horizons && crate::calendar::horizons_enabled(cx),
        );
        let spans = parsed.spans.clone();
        self.quick_add.input.update(cx, |input, cx| input.set_highlights(spans, cx));
        self.quick_add.due = parsed.due_date.map(|date| (date, parsed.due_time));
        self.quick_add.deadline = parsed.deadline;
        self.quick_add.horizon = if parsed.due_date.is_some() { None } else { parsed.horizon };
        self.quick_add.repeat = parsed.repeat.is_some();
        cx.notify();
    }

    /// The add field's placeholder: the Detailed box asks "What would you like to do?".
    pub(super) fn sync_input_placeholder(&mut self, cx: &mut Context<Self>) {
        let strings = i18n::t(cx);
        // In the smart lists, as the original: 'Add task to "Inbox"', naming where new tasks go.
        let smart = matches!(self.view, View::All | View::Today | View::Tomorrow | View::Next7Days);
        let placeholder: SharedString = if self.preferences.detailed_input {
            strings.input_box_placeholder.into()
        } else if let View::Tag(tag) = &self.view {
            // As the original: the tag the new task gets, "#work".
            format!("#{tag}").into()
        } else if matches!(self.view, View::List(_))
            && let Some(sub_id) = self.active_inline_project
            && let Some(sub) = self.lists.iter().find(|l| l.id == sub_id)
        {
            strings.add_task_to.replace("{list}", &sub.name).into()
        } else if smart {
            let list = self.preferences.default_list.and_then(|id| self.lists.iter().find(|l| l.id == id)).map_or(strings.inbox.to_owned(), |l| l.name.clone());
            strings.add_task_to.replace("{list}", &list).into()
        } else {
            strings.add_task.into()
        };
        let compact = (!self.preferences.detailed_input && !matches!(self.view, View::Tag(_))
            && placeholder.as_ref() != strings.add_task)
            .then(|| SharedString::new_static(strings.add_task));
        self.quick_add.input.update(cx, |input, cx| input.set_adaptive_placeholder(placeholder, compact, cx));
    }

    /// Adds the typed task, as Enter in the add field or its "Add" button does.
    pub(super) fn submit_new_task(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        self.set_add_side(None, window, cx);
        self.quick_add.menu_open = false;
        self.submit_input(text, None, Some(window), cx);
    }

    pub(super) fn submit_column_task(
        &mut self,
        text: &str,
        input: Entity<TextInput>,
        target: DropTarget,
        close_after_save: bool,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty() {
            if close_after_save {
                self.kanban.column_add = None;
                cx.notify();
            }
            return;
        }
        let column = ColumnInput { input, target, close_after_save };
        self.submit_input(text, Some(column), None, cx);
    }

    fn create_input_task(
        &self,
        fields: fern_core::TaskDraft,
        top: bool,
        parent: Option<Id>,
        column: Option<&ColumnInput>,
    ) -> anyhow::Result<Task> {
        let Some(column) = column else {
            return self.store.create_task_with_parent(fields, top, parent);
        };
        let target = column.target.clone();
        self.store.create_task_with_setup(fields, top, |store, id| {
            Self::apply_column_to(store, id, target)?;
            if let Some(parent) = parent {
                store.set_parent(id, Some(parent))?;
            }
            Ok(())
        })
    }

    fn finish_input(&mut self, column: Option<&ColumnInput>) {
        if let Some(column) = column {
            if column.close_after_save {
                self.close_submitted_column(&column.input);
            }
        } else {
            self.quick_add.due = None;
            self.quick_add.deadline = None;
            self.quick_add.horizon = None;
            self.quick_add.draft = AddDraft::default();
        }
    }

    fn submit_input(
        &mut self,
        text: &str,
        column: Option<ColumnInput>,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let View::List(id) = self.view {
            self.keep_tab(id, cx);
        }
        let input = column.as_ref().map_or_else(|| self.quick_add.input.clone(), |c| c.input.clone());
        // A column has an independent text field. Do not consume pending files
        // or date-picker choices from a different, hidden Quick Add draft.
        let draft_snapshot = if column.is_some() { AddDraft::default() } else { self.quick_add.draft.clone() };
        if let Some(hooks) = desktop_common::plugin_bus::PluginHooksGlobal::global(cx)
            .filter(desktop_common::plugin_bus::PluginHooksGlobal::is_active)
        {
            if self.quick_add.submitting_task {
                return;
            }
            self.quick_add.submitting_task = true;
            let original_input = input.read(cx).text().to_owned();
            // Permanent board inputs can be recreated when switching tabs.
            let board_key = column.as_ref().and_then(|_| {
                self.kanban
                    .quick_adds
                    .iter()
                    .find_map(|(key, (_, field))| (field == &input).then(|| key.clone()))
            });
            let raw_text = text.to_owned();
            let view = self.view.clone();
            let active_inline_project = self.active_inline_project;
            let lists = self.lists.clone();
            let preferences = self.preferences.clone();
            let today = Self::today();
            let horizons_enabled = crate::calendar::horizons_enabled(cx);
            let window_handle = self.window_handle;
            cx.spawn(async move |this, cx| {
                let failed = |this: &mut Self, cx: &mut Context<Self>| {
                    this.quick_add.submitting_task = false;
                    desktop_common::plugin_bus::PluginBus::warn_window(window_handle.window_id(), i18n::t(cx).task_save_failed, cx);
                    cx.notify();
                };
                let hooks_t = hooks.clone();
                let raw_for_t = raw_text.clone();
                let transform = cx
                    .background_spawn(async move { hooks_t.run_quick_add_transform(raw_for_t) })
                    .await;
                let transformed = match transform {
                    Ok(desktop_common::plugin_bus::PluginHookDecision::Cancel(reason)) => {
                        cx.update(|cx| {
                            let fallback = i18n::t(cx).plugins_task_create_cancelled;
                            desktop_common::plugin_bus::push_hook_cancel_toast(&reason, fallback, cx);
                        });
                        let _ = this.update(cx, |this, cx| {
                            this.quick_add.submitting_task = false;
                            cx.notify();
                        });
                        return;
                    }
                    Ok(desktop_common::plugin_bus::PluginHookDecision::Modify(val)) => {
                        desktop_common::plugin_bus::extract_transformed_quick_add(&val)
                            .unwrap_or(raw_text)
                    }
                    Ok(desktop_common::plugin_bus::PluginHookDecision::Allow) => raw_text,
                    Err(err) => {
                        desktop_common::logging::log_error(
                            "todo_ui",
                            format!("plugin quickAddTransform hook failed: {err:#}"),
                        );
                        let _ = this.update(cx, failed);
                        return;
                    }
                };

                let (task_draft, default_top) = draft_snapshot.options(active_inline_project).resolve(
                    &transformed,
                    &view,
                    &lists,
                    &preferences,
                    today,
                    horizons_enabled,
                );
                let draft_json =
                    desktop_common::plugin_bus::task_draft_to_hook_json(&task_draft, default_top);
                let before_res = cx
                    .background_spawn(async move { hooks.run_before_task_create(draft_json) })
                    .await;

                let (fields, top, parent_id) = match before_res {
                    Ok(desktop_common::plugin_bus::PluginHookDecision::Cancel(reason)) => {
                        cx.update(|cx| {
                            let fallback = i18n::t(cx).plugins_task_create_cancelled;
                            desktop_common::plugin_bus::push_hook_cancel_toast(&reason, fallback, cx);
                        });
                        let _ = this.update(cx, |this, cx| {
                            this.quick_add.submitting_task = false;
                            cx.notify();
                        });
                        return;
                    }
                    Ok(desktop_common::plugin_bus::PluginHookDecision::Modify(modified_json)) => {
                        desktop_common::plugin_bus::parse_hook_creation(&modified_json, default_top)
                            .unwrap_or_else(|err| {
                                desktop_common::logging::log_error(
                                    "todo_ui", format!("plugin beforeTaskCreate returned invalid draft: {err:#}"),
                                );
                                (task_draft, default_top, None)
                            })
                    }
                    Ok(desktop_common::plugin_bus::PluginHookDecision::Allow) => (task_draft, default_top, None),
                    Err(err) => {
                        desktop_common::logging::log_error("todo_ui", format!("plugin beforeTaskCreate hook failed: {err:#}"));
                        let _ = this.update(cx, failed);
                        return;
                    }
                };
                let mut input_to_clear = None;
                let _ = this.update(cx, |this, cx| {
                    this.quick_add.submitting_task = false;
                    let result = this.create_input_task(fields, top, parent_id, column.as_ref());
                    let Some(task) = this.check(result) else {
                        cx.notify();
                        return;
                    };
                    // A slow plugin may finish after the user has begun the next draft.
                    let submitted = match (&column, board_key) {
                        (Some(column), Some(key)) => {
                            this.finish_board_add(&view, key, &column.target, &original_input)
                        }
                        (Some(_), None) => Some(input),
                        (None, _) => {
                            let parked =
                                this.finish_background_add(&view, &original_input, &draft_snapshot);
                            (!parked && this.quick_add.draft == draft_snapshot).then_some(input)
                        }
                    };
                    if let Some(field) =
                        submitted.filter(|field| field.read(cx).text() == original_input)
                    {
                        this.finish_input(column.as_ref());
                        input_to_clear = Some(field);
                    }
                    if column.is_none() {
                        this.attach_draft_files(task.id, draft_snapshot.files, cx);
                    }
                    this.reload(cx);
                });
                if let Some(input) = input_to_clear {
                    let _ = window_handle.update(cx, |_, window, cx| {
                        input.update(cx, |input, cx| input.clear(window, cx));
                    });
                }
            })
            .detach();
            return;
        }
        let (fields, top) = draft_snapshot.options(self.active_inline_project).resolve(
            text, &self.view, &self.lists, &self.preferences, Self::today(),
            crate::calendar::horizons_enabled(cx),
        );
        let result = self.create_input_task(fields, top, None, column.as_ref());
        let Some(task) = self.check(result) else {
            cx.notify();
            return;
        };
        if column.is_none() {
            self.attach_draft_files(task.id, draft_snapshot.files, cx);
        }
        input.update(cx, |input, cx| match window {
            Some(window) => input.clear(window, cx),
            None => input.set_text("", cx),
        });
        self.finish_input(column.as_ref());
        self.reload(cx);
    }

    /// The popovers the add field's buttons open: the "▾" menu, Input Box Setting,
    /// and the templates.
    pub(super) fn add_field_popovers(&self, el: Div, strings: &'static Strings, cx: &mut Context<Self>) -> Div {
        el.when(self.quick_add.menu_open, |el| {
            // As the original's, the menu hangs from the field's calendar button, opening rightwards.
            el.child(PopoverAttachment::new(Placement::BelowLeft, self.render_add_menu(strings, cx)))
        })
        .when(self.quick_add.input_box_open, |el| {
            el.child(PopoverAttachment::new(Placement::BelowRight, self.render_input_box_setting(strings, cx)))
        })
        .when(self.quick_add.templates_open, |el| {
            el.child(PopoverAttachment::new(Placement::BelowRight, self.render_templates(strings, cx)))
        })
    }

    /// The date the field shows: the typed one, or the one picked with its calendar button.
    pub(super) fn shown_add_due(&self) -> Option<(NaiveDate, Option<chrono::NaiveTime>)> {
        self.quick_add.due.or(self.quick_add.draft.date.map(|date| (date, self.quick_add.draft.time)))
    }

    /// The hard external deadline the field shows: the typed one, or the one picked in the popover.
    pub(super) fn shown_add_deadline(&self) -> Option<NaiveDate> {
        self.quick_add.deadline.or(self.quick_add.draft.deadline)
    }

    /// The horizon the field shows when no concrete date is set.
    pub(super) fn shown_add_horizon(&self, cx: &App) -> Option<fern_core::Horizon> {
        if !crate::calendar::horizons_enabled(cx) || self.shown_add_due().is_some() {
            return None;
        }
        self.quick_add.horizon.or(self.quick_add.draft.horizon)
    }

    /// The field's calendar button, as in the original: it opens a date picker for the next task,
    /// placed under the button.
    pub(super) fn add_date_button(&self, placement: Placement, window: &Window, strings: &'static Strings, cx: &mut Context<Self>) -> Div {
        let picked = self.quick_add.draft.date.is_some()
            || self.quick_add.draft.horizon.is_some()
            || self.quick_add.draft.deadline.is_some();
        let button = IconButton::new("add-date", IconName::CalendarDays)
            .size(px(24.))
            .icon_size(IconSize::Small)
            .icon_color(if picked { Color::Accent } else { Color::Muted })
            .tooltip(Tooltip::text(strings.due_date))
            .on_click(cx.listener(|this, _, _, cx| {
                this.quick_add.date_month = match this.quick_add.date_month {
                    Some(_) => None,
                    None => Some(crate::calendar::month_start(this.quick_add.draft.date.unwrap_or_else(Self::today))),
                };
                cx.notify();
            }));
        div().relative().child(button).when_some(self.quick_add.date_month, |el, month| {
            el.child(PopoverAttachment::new(placement, self.render_add_date(month, window, strings, cx)))
        })
    }

    /// Focuses the quick-add field (or, in kanban view, the first column's add input).
    pub fn focus_new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refresh.is_dirty() {
            self.reload_inner(false, false, cx);
        }
        if self.is_read_only_view() {
            self.set_view(View::Inbox, cx);
        }
        if self.kanban.enabled && !self.timeline.enabled {
            let strings = i18n::t(cx);
            let columns = self.board_columns(strings, cx);
            if self.kanban.quick_add {
                self.sync_kanban_quick_adds(&columns, strings, cx);
                if let Some(col) = columns.iter().find(|c| c.drop.as_ref().is_some_and(|t| !matches!(t, DropTarget::Complete)))
                    && let Some((_, input)) = self.kanban.quick_adds.get(&col.key)
                {
                    window.focus(&input.focus_handle(cx), cx);
                    return;
                }
            } else if let Some((col_key, target)) = columns
                .iter()
                .find(|c| c.drop.as_ref().is_some_and(|t| !matches!(t, DropTarget::Complete)))
                .and_then(|col| col.drop.clone().map(|target| (col.key.clone(), target)))
            {
                self.start_column_add(col_key, target, window, cx);
                return;
            }
        }
        window.focus(&self.quick_add.input.focus_handle(cx), cx);
    }

}
