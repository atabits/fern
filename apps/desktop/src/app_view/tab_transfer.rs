use super::*;
use crate::window_registry::Workspace;
use todo_ui::{MoveTab, TabTransfer};

impl AppView {
    fn flush_tab_edits(&mut self, cx: &mut Context<Self>) -> bool {
        self.todo.update(cx, |todo, cx| todo.flush_title_edit(cx))
            && crate::task_detail::flush_window_text_edits(self.window_handle.into(), cx)
    }

    pub(crate) fn prepare_tab_move(&mut self, request: &MoveTab, cx: &mut Context<Self>) -> Option<TabTransfer> {
        if self.focused.is_some() || self.draft_exit.is_some() || !self.flush_tab_edits(cx) {
            return None;
        }
        self.todo.read(cx).prepare_tab_move(&request.view, cx)
    }

    pub(crate) fn accept_tab(
        &mut self,
        source: Workspace,
        transfer: TabTransfer,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.focused.is_some() || self.draft_exit.is_some()
            || !self.todo.read(cx).can_receive_tab(&transfer, cx)
            || !self.flush_tab_edits(cx) || !self.select(Section::Tasks, window, cx)
        {
            return false;
        }
        if !self.todo.update(cx, |todo, cx| todo.stage_tab_move(&transfer, new_window, window, cx)) {
            return false;
        }
        // Both handles are live for the entire hand-off. No deferred work
        // between detaching from the source and installing the draft here.
        let detached = source.update(cx, |view, window, cx| {
            view.draft_exit.is_none() && view.todo.update(cx, |todo, cx| todo.detach_tab(&transfer, window, cx))
        });
        if !matches!(detached, Ok(true)) {
            return false;
        }
        self.close_search(window, cx);
        if std::mem::take(&mut self.statistics_open) {
            self.focus.update(cx, |focus, cx| focus.close_stats(cx));
            self.sync_active_section(cx);
        }
        self.todo.update(cx, |todo, cx| todo.receive_tab(transfer, window, cx));
        cx.notify();
        true
    }

    pub(crate) fn tab_move_failed(&mut self, cx: &mut Context<Self>) {
        self.todo.update(cx, |todo, cx| todo.tab_move_failed(cx));
    }
}
