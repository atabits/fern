//! Keyboard and pointer share the same commands. Actions refer to project IDs so a
//! refresh between opening a menu and choosing an item cannot retarget the click.
use super::*;
use desktop_common::window_requests::{WorkspaceChoice, other_workspaces};
use gpui::WindowId;

#[derive(Clone, Copy)]
enum Action {
    TogglePin(Id),
    Smart(Route),
    Keep(Id),
    CloseGroup(Id, bool),
    Move(Route, Route),
    ChooseWindow(Route),
    Transfer(Route, Option<WindowId>),
    Close(Route),
    Reopen(Id),
    Layout(bool, bool),
    Workflow,
}

struct Command {
    id: &'static str,
    label: &'static str,
    icon: IconName,
    checked: bool,
    action: Action,
}

impl TodoView {
    fn project_commands(&self, menu: Menu, strings: &'static Strings, has_peers: bool, cx: &App) -> Vec<Command> {
        let mut commands = Vec::new();
        let mut add = |id, label, icon, checked, action| {
            commands.push(Command { id, label, icon, checked, action });
        };
        match menu {
            Menu::Smart(route) => {
                let pinned = self.route_pinned(route);
                add("tab-smart-pin", if pinned { strings.unpin } else { strings.pin },
                    IconName::Pin, false, Action::Smart(route));
                if let Some(left) = self.adjacent_tab(route, -1) {
                    add("tab-left", strings.project_tabs_left, IconName::ChevronLeft, false, Action::Move(route, left));
                }
                if let Some(right) = self.adjacent_tab(route, 1) {
                    add("tab-right", strings.project_tabs_right, IconName::ChevronRight, false, Action::Move(route, right));
                }
                if self.can_close_section(route) {
                    add("tab-close", strings.project_tabs_close, IconName::X, false, Action::Close(route));
                }
            }
            Menu::Actions(id) => {
                if self.projects.saved.preview_id() == Some(id) {
                    add("tab-keep", strings.project_tabs_keep, IconName::Check, false, Action::Keep(id));
                }
                let pinned = self.projects.pins.contains(&id);
                add("tab-pin", if pinned { strings.unpin } else { strings.pin },
                    IconName::Pin, false, Action::TogglePin(id));
                let route = Route::Project(id);
                if let Some(left) = self.adjacent_tab(route, -1) {
                    add("tab-left", strings.project_tabs_left, IconName::ChevronLeft, false, Action::Move(route, left));
                }
                if let Some(right) = self.adjacent_tab(route, 1) {
                    add("tab-right", strings.project_tabs_right, IconName::ChevronRight, false, Action::Move(route, right));
                }
                if !pinned {
                    add("tab-close", strings.project_tabs_close, IconName::X, false, Action::Close(Route::Project(id)));
                }
                if self.can_close_group(id, false, cx) {
                    add("tab-close-others", strings.project_tabs_close_others, IconName::X, false, Action::CloseGroup(id, false));
                }
                if self.can_close_group(id, true, cx) {
                    add("tab-close-right", strings.project_tabs_close_right, IconName::ChevronRight, false, Action::CloseGroup(id, true));
                }
                if let Some(&last) = self.projects.closed.first() {
                    add("tab-reopen", strings.project_tabs_reopen, IconName::RotateCcw, false, Action::Reopen(last));
                }
            }
            Menu::Layout => {
                let board = self.kanban.enabled;
                let timeline = self.uses_timeline_layout();
                add("tab-list", strings.layout_list, IconName::List, !board && !timeline, Action::Layout(false, false));
                add("tab-board", strings.layout_kanban, IconName::Kanban, board, Action::Layout(true, false));
                add("tab-timeline", strings.layout_timeline, IconName::ChartGantt, timeline, Action::Layout(false, true));
                if board {
                    add("tab-workflow", strings.kanban_workflow, IconName::ListChecks, self.kanban.workflow, Action::Workflow);
                }
            }
            _ => {}
        }
        let route = match menu {
            Menu::Actions(id) => Route::Project(id),
            Menu::Smart(route) if route.view().is_some() => route,
            _ => return commands,
        };
        add("tab-move-new-window", strings.move_to_new_window, IconName::SquareArrowOutUpRight, false, Action::Transfer(route, None));
        if has_peers {
            add("tab-move-window", strings.move_to_window, IconName::Layers, false, Action::ChooseWindow(route));
        }
        commands
    }

    fn run_project_command(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(action, Action::ChooseWindow(_)) {
            self.close_project_menu(window, cx);
        }
        match action {
            Action::TogglePin(id) => self.toggle_project_pin(id, window, cx),
            Action::Smart(route) => self.change_smart_pin(route, None, cx),
            Action::Keep(id) => { self.keep_tab(id, cx); }
            Action::CloseGroup(anchor, right) => self.close_tab_group(anchor, right, window, cx),
            Action::Move(route, target) => { self.reorder_tab(route, target, cx); }
            Action::ChooseWindow(_) => {
                self.projects.window_choice = other_workspaces(self.window_handle.window_id(), cx).first().map(|w| w.id);
                cx.notify();
            }
            Action::Transfer(route, destination) => {
                if let Some(view) = route.view() {
                    cx.emit(MoveTab { view, destination });
                }
            }
            Action::Close(route) => self.close_route(route, window, cx),
            Action::Reopen(id) => self.open_project_tab(id, window, cx),
            Action::Layout(board, timeline) => {
                if (self.kanban.enabled, self.uses_timeline_layout()) != (board, timeline) {
                    self.set_layout(board, timeline, cx);
                }
            }
            Action::Workflow => self.toggle_kanban_workflow(cx),
        }
    }

    fn command_keys(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.projects.menu else { return };
        let peers = other_workspaces(self.window_handle.window_id(), cx);
        let commands = self.project_commands(menu, i18n::t(cx), !peers.is_empty(), cx);
        if commands.is_empty() {
            return;
        }
        let len = commands.len();
        let index = self.projects.selected.min(len - 1);
        if let Some(id) = self.projects.window_choice {
            // A peer may close while this submenu has keyboard focus. Never
            // let Enter fall through to the adjacent "new window" command.
            let (Action::ChooseWindow(route), Some(current)) =
                (commands[index].action, peers.iter().position(|w| w.id == id))
            else {
                self.close_project_menu(window, cx);
                self.tab_move_failed(cx);
                cx.stop_propagation();
                return;
            };
            match event.keystroke.key.as_str() {
                "up" => self.projects.window_choice = Some(peers[(current + peers.len() - 1) % peers.len()].id),
                "down" => self.projects.window_choice = Some(peers[(current + 1) % peers.len()].id),
                "enter" | "space" => self.run_project_command(Action::Transfer(route, Some(id)), window, cx),
                "left" | "escape" => self.projects.window_choice = None,
                _ => return,
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.projects.selected = (index + len - 1) % len,
            "down" => self.projects.selected = (index + 1) % len,
            "right" if matches!(commands[index].action, Action::ChooseWindow(_)) => {
                self.run_project_command(commands[index].action, window, cx);
            }
            "enter" | "space" => self.run_project_command(commands[index].action, window, cx),
            "escape" => { self.close_project_menu(window, cx); }
            _ => return,
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn window_submenu(&self, route: Route, index: usize, peers: &[WorkspaceChoice], cx: &mut Context<Self>) -> AnyElement {
        let choice = self.projects.window_choice;
        let items = peers.iter().map(|peer| {
            let id = peer.id;
            let selector = format!("tab-window-{}", id.as_u64());
            div().w(px(254.)).min_w_0()
                .debug_selector(move || selector)
                .child(ListItem::new(("tab-window", id.as_u64()))
                    .height(px(34.))
                    .toggle_state(choice == Some(id))
                    .child(Label::new(peer.label.clone()).truncate_with_tooltip("tab-window-label"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_project_command(Action::Transfer(route, Some(id)), window, cx);
                    })))
        }).collect::<Vec<_>>();
        div().debug_selector(|| "tab-move-window".to_owned())
            .when(self.projects.selected == index, |el| el.rounded(px(5.)).bg(cx.theme().colors().ghost_element_selected))
            .child(SubmenuItem::new("tab-move-window", i18n::t(cx).move_to_window)
                .height(px(34.)).icon(IconName::Layers).placement(Placement::RightSide)
                .open(choice.is_some()).focus_on_click(self.projects.menu_focus.clone())
                .on_hover(cx.listener(move |this, hovered, window, cx| {
                    if *hovered {
                        this.projects.selected = index;
                        this.run_project_command(Action::ChooseWindow(route), window, cx);
                    }
                }))
                .items(items))
            .into_any_element()
    }

    pub(super) fn render_project_commands(&self, menu: Menu, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let peers = other_workspaces(self.window_handle.window_id(), cx);
        let commands = self.project_commands(menu, i18n::t(cx), !peers.is_empty(), cx);
        let title = match menu {
            Menu::Actions(id) => self.projects.paths.get(&id).cloned(),
            Menu::Smart(route) => Some(route.name(i18n::t(cx), &self.filters)),
            _ => None,
        };
        popover(cx)
            .id("project-commands")
            .debug_selector(|| "project-commands".to_owned())
            .track_focus(&self.projects.menu_focus)
            .w(px(if title.is_some() { 282. } else { 232. }))
            .when_some(title, |el, name| el.child(
                div().px_2().py_1().min_w_0()
                    .child(Label::new(name).truncate().color(Color::Muted).size(LabelSize::Small)),
            ).child(div().my_1().child(Divider::horizontal())))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                if event.button != MouseButton::Left {
                    this.close_project_menu(window, cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |_, _, window, cx| {
                cx.defer_in(window, move |this, window, cx| {
                    if this.projects.menu == Some(menu) {
                        this.close_project_menu(window, cx);
                    }
                });
            }))
            .capture_key_down(cx.listener(Self::command_keys))
            .children(commands.into_iter().enumerate().map(|(i, item)| {
                let action = item.action;
                let id = item.id;
                if let Action::ChooseWindow(route) = action {
                    return self.window_submenu(route, i, &peers, cx);
                }
                v_flex().w_full()
                    .when(matches!(action, Action::Workflow | Action::Close(_)), |el| {
                        el.child(div().my_1().child(Divider::horizontal()))
                    })
                    .child(
                        h_flex().id(id).debug_selector(move || id.to_owned())
                            .role(gpui::Role::Button).aria_label(item.label)
                            .gap_2().w_full().min_w_0().h(px(34.)).px_2().rounded(px(5.)).cursor_pointer()
                            .when(self.projects.selected == i, |el| el.bg(colors.ghost_element_selected))
                            .hover(|s| s.bg(colors.ghost_element_hover))
                            .on_hover(cx.listener(move |this, hovered, _, cx| {
                                if *hovered && this.projects.window_choice.take().is_some() {
                                    this.projects.selected = i;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| this.run_project_command(action, window, cx)))
                            .child(Icon::new(item.icon).size(IconSize::Small).color(Color::Muted))
                            .child(div().flex_1().min_w_0().child(Label::new(item.label).truncate_with_tooltip(id)))
                            .when(item.checked, |el| el.child(Icon::new(IconName::Check).color(Color::Accent))),
                    ).into_any_element()
            }))
            .into_any_element()
    }

    pub(in crate::todo_view) fn render_tab_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let &(notice, _) = self.projects.notice.as_ref()?;
        if let Notice::Closed(route) = notice {
            let closed = match route {
                Route::Project(id) => self.projects.closed.contains(&id),
                _ => self.projects.last_closed_section.is_some_and(|(closed, _)| closed == route),
            };
            if !closed {
                return None;
            }
        }
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        // The existing task undo toast and batch bar have priority on small screens.
        if self.undo.is_some() || self.is_multi_selecting() {
            return None;
        }
        let message = match notice {
            Notice::Closed(_) => strings.project_tabs_dismissed,
            Notice::Group(_) => strings.project_tabs_group_closed,
            Notice::Error => strings.project_tabs_save_failed,
            Notice::TransferFailed => strings.tab_move_failed,
        };
        Some(div().absolute().bottom(px(22.)).left_0().right_0().flex().justify_center()
            .child(h_flex().occlude().rounded(px(10.)).px_3().h(px(42.)).gap_3().shadow_lg().max_w_full()
                .when(matches!(notice, Notice::TransferFailed), |el| el.debug_selector(|| "tab-move-failed".to_owned()))
                .bg(theme.colors().elevated_surface_background)
                .border_1().border_color(theme.colors().border)
                .child(div().min_w_0().child(Label::new(message).size(LabelSize::Small).truncate_with_tooltip("tab-notice-text")))
                .when(!matches!(notice, Notice::Error | Notice::TransferFailed), |el| el.child(
                    h_flex().id("tab-undo").debug_selector(|| "tab-undo".to_owned())
                        .role(gpui::Role::Button).aria_label(strings.restore)
                        .cursor_pointer().rounded(px(5.)).px_2().h(px(28.))
                        .hover(|s| s.bg(theme.colors().ghost_element_hover))
                        .on_click(cx.listener(move |this, _, window, cx| this.undo_tab_notice(notice, window, cx)))
                        .child(Label::new(strings.restore).color(Color::Accent).weight(FontWeight::SEMIBOLD)),
                ))
                .child(IconButton::new("tab-notice-dismiss", IconName::X).aria_label(strings.close)
                    .icon_size(IconSize::Small).on_click(cx.listener(|this, _, _, cx| {
                        this.projects.notice = None;
                        cx.notify();
                    }))))
            .into_any_element())
    }
}
