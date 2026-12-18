//! Settings → About → Command line. Installation and inspection run off the UI thread.
use fern_cli_install::{Action, FLATPAK_COMMAND, Snapshot, Status};
use gpui::ClipboardItem;
use ui::prelude::*;

use super::SettingsWindow;
use super::pages::{page_group, page_title};

#[derive(Default)]
pub(super) struct CliView {
    snapshot: Snapshot,
    busy: bool,
    retry: Option<(Action, anyhow::Error)>,
}

fn failure_message(error: &anyhow::Error, strings: &fern_i18n::Strings) -> &'static str {
    use std::io::{Error, ErrorKind};
    let cause = error.chain().find_map(|e| e.downcast_ref::<Error>());
    match cause.map(Error::kind) {
        Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => strings.cli_no_space,
        Some(ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) => strings.cli_permission,
        _ => strings.cli_failed,
    }
}

impl SettingsWindow {
    pub(super) fn cli_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(run) = self.host.cli.clone() else {
            return;
        };
        if self.cli.busy {
            return;
        }
        self.cli.busy = true;
        self.cli.retry = None;
        cx.notify();
        let task = cx.background_spawn(async move { run(action) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.cli.busy = false;
                match result {
                    Ok(snapshot) => this.cli.snapshot = snapshot,
                    Err(error) => this.cli.retry = Some((action, error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_cli(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.host.cli.as_ref()?;
        let strings = fern_i18n::t(cx);
        let colors = cx.theme().colors();
        let snap = &self.cli.snapshot;
        let mut action = None;
        let mut copy = None;
        let mut hint = None;
        let message = if self.cli.busy {
            "…".into()
        } else if let Some((retry, error)) = &self.cli.retry {
            action = Some((strings.retry.to_owned(), *retry));
            failure_message(error, strings).into()
        } else {
            match &snap.status {
                Status::Available => {
                    action = Some((strings.cli_install.to_owned(), Action::Install));
                    if cfg!(windows) {
                        hint = Some(strings.cli_windows_path);
                    }
                    strings.cli_description.into()
                }
                Status::Installed { version, on_path } => {
                    if !on_path {
                        if cfg!(windows) {
                            action = Some((strings.restore.to_owned(), Action::Install));
                            hint = Some(strings.cli_windows_path);
                        } else {
                            hint = Some(strings.cli_path);
                            copy = Some(r#"export PATH="$HOME/.local/bin:$PATH""#);
                        }
                    } else if cfg!(windows) {
                        hint = Some(strings.cli_restart);
                    }
                    strings.cli_installed.replace("{version}", version)
                }
                Status::Update { version } => {
                    action = Some((strings.retry.to_owned(), Action::Startup));
                    strings.cli_pending.replace("{version}", version)
                }
                Status::Repair => {
                    action = Some((strings.restore.to_owned(), Action::Install));
                    strings.cli_repair.into()
                }
                Status::Conflict => strings.cli_conflict.into(),
                Status::MoveApp => strings.cli_move.into(),
                Status::Extract => strings.cli_extract.into(),
                Status::Flatpak => {
                    copy = Some(FLATPAK_COMMAND);
                    strings.cli_flatpak.into()
                }
                Status::Nix => strings.cli_nix.into(),
                Status::Unavailable => strings.cli_unavailable.into(),
            }
        };
        let path = snap.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let remove = snap.can_remove && !self.cli.busy && self.cli.retry.is_none();
        let buttons = h_flex()
            .min_w_0()
            .max_w_full()
            .flex_shrink(1.)
            .flex_wrap()
            .gap_2()
            .children(action.map(|(label, action)| {
                div().debug_selector(|| "cli-action".to_owned()).child(
                    Button::new("cli-action", label)
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(move |this, _, _, cx| this.cli_action(action, cx))),
                )
            }))
            .children(copy.map(|text| {
                Button::new("cli-copy", strings.copy)
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()))
                    })
            }))
            .when(remove, |row| {
                row.child(
                    div().debug_selector(|| "cli-remove".to_owned()).child(
                        Button::new("cli-remove", strings.cli_remove)
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.cli_action(Action::Remove, cx)),
                            ),
                    ),
                )
            });
        Some(
            v_flex()
                .child(page_title(strings.cli_title))
                .child(
                    page_group(colors.surface_background)
                        .px_4()
                        .gap_1()
                        .child(
                            h_flex()
                                .py_1p5()
                                .gap_2()
                                .flex_wrap()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(150.))
                                        .text_size(px(13.))
                                        .child(message),
                                )
                                .child(buttons),
                        )
                        .children(path.map(|path| {
                            div().min_w_0().max_w_full().child(
                                Label::new(path)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate_with_tooltip("cli-destination"),
                            )
                        }))
                        .children(hint.map(|s| {
                            div()
                                .text_size(px(12.))
                                .text_color(colors.text_muted)
                                .child(s)
                        }))
                        .children(copy.map(|text| {
                            div().min_w_0().max_w_full().child(
                                Label::new(text)
                                    .size(LabelSize::Small)
                                    .truncate_with_tooltip("cli-command"),
                            )
                        })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};

    use super::failure_message;

    #[test]
    fn retry_explains_disk_space_and_permissions_in_the_current_locale() {
        let strings = &fern_i18n::RU;
        for (kind, message) in [
            (ErrorKind::StorageFull, strings.cli_no_space),
            (ErrorKind::QuotaExceeded, strings.cli_no_space),
            (ErrorKind::ReadOnlyFilesystem, strings.cli_permission),
            (ErrorKind::PermissionDenied, strings.cli_permission),
            (ErrorKind::ExecutableFileBusy, strings.cli_failed),
        ] {
            let error = anyhow::Error::from(Error::from(kind)).context("deploy CLI");
            assert_eq!(failure_message(&error, strings), message);
        }
    }
}
