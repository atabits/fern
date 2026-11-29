//! Settings → Integrations → TickTick: connect a TickTick developer app and import through its
//! Open API. Credentials live in the local database (never synced); the fetch/import runs off the
//! UI thread through [`DbRunner`].

use desktop_common::i18n;
use desktop_common::ticktick::{AuthListener, TickTickClient, apply_tokens};
use desktop_common::{DbRunner, text_input::TextInput};
use fern_core::ticktick::TickTickCredentials;
use gpui::{Entity, FontWeight};
use ui::prelude::*;

use super::{ROW_HEIGHT, SettingsEvent, SettingsWindow};

impl SettingsWindow {
    pub(super) fn render_ticktick(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let colors = cx.theme().colors().clone();
        let error_color = cx.theme().status().error;
        let group = || v_flex().py_1p5().rounded(px(8.)).bg(colors.surface_background);
        let field = |label: &'static str, input: Entity<TextInput>| {
            h_flex()
                .h(px(40.))
                .px_4()
                .gap_4()
                .child(div().w(px(110.)).flex_none().child(Label::new(label).truncate()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .h(px(28.))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(colors.background)
                        .child(input),
                )
        };
        let button = |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .px_2()
                .py_1()
                .rounded(px(4.))
                .when(enabled, |el| {
                    el.hover(|s| s.bg(colors.element_hover)).cursor_pointer()
                })
                .when(!enabled, |el| el.opacity(0.45).cursor_default())
                .child(Label::new(label).color(Color::Accent))
        };

        let body = if self.ticktick.connected {
            group().child(
                h_flex()
                    .h(px(ROW_HEIGHT))
                    .px_4()
                    .gap_4()
                    .child(Label::new(strings.ticktick_connected).color(Color::Accent))
                    .child(div().flex_1())
                    .child(
                        button(
                            "ticktick-import",
                            if self.ticktick.busy {
                                strings.ticktick_importing
                            } else {
                                strings.ticktick_import_now
                            },
                            !self.ticktick.busy,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.import_ticktick_data(cx))),
                    )
                    .child(
                        button(
                            "ticktick-disconnect",
                            strings.ticktick_disconnect,
                            !self.ticktick.busy,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.disconnect_ticktick(cx))),
                    ),
            )
        } else {
            let can_connect = !self.ticktick.busy
                && !self.ticktick.client_id.read(cx).text().trim().is_empty()
                && !self
                    .ticktick
                    .client_secret
                    .read(cx)
                    .text()
                    .trim()
                    .is_empty();
            group()
                .child(field(
                    strings.ticktick_client_id,
                    self.ticktick.client_id.clone(),
                ))
                .child(field(
                    strings.ticktick_client_secret,
                    self.ticktick.client_secret.clone(),
                ))
                .child(
                    h_flex()
                        .h(px(ROW_HEIGHT))
                        .px_4()
                        .gap_4()
                        .child(div().flex_1())
                        .child(
                            button(
                                "ticktick-connect",
                                if self.ticktick.busy {
                                    strings.ticktick_connecting
                                } else {
                                    strings.ticktick_connect
                                },
                                can_connect,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.connect_ticktick(cx))),
                        ),
                )
        };

        let status = self.ticktick.status.as_ref().map(|(text, error)| {
            div()
                .px_1()
                .text_size(px(11.))
                .text_color(if *error { error_color } else { colors.text_muted })
                .debug_selector(|| "ticktick-status".to_owned())
                .child(text.clone())
        });

        v_flex()
            .pt_4()
            .gap_1p5()
            .child(
                div()
                    .pb_1()
                    .child(Label::new("TickTick").weight(FontWeight::MEDIUM)),
            )
            .child(
                div()
                    .px_1()
                    .pb_2()
                    .text_size(px(12.))
                    .text_color(colors.text_muted)
                    .child(strings.ticktick_description),
            )
            .child(body)
            .child(
                div()
                    .px_1()
                    .pt_1()
                    .text_size(px(11.))
                    .text_color(colors.text_muted)
                    .child(strings.ticktick_api_limits),
            )
            .children(status)
            .into_any_element()
    }

    fn connect_ticktick(&mut self, cx: &mut Context<Self>) {
        if self.ticktick.busy {
            return;
        }
        let client_id = self.ticktick.client_id.read(cx).text().trim().to_owned();
        let client_secret = self
            .ticktick
            .client_secret
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if client_id.is_empty() || client_secret.is_empty() {
            return;
        }
        let client = TickTickClient::new();
        let listener = match AuthListener::start(
            desktop_common::ticktick::REDIRECT_PORT,
            &client_id,
            &client,
        ) {
            Ok(listener) => listener,
            Err(err) => {
                self.ticktick.status = Some((format!("{err:#}"), true));
                cx.notify();
                return;
            }
        };
        cx.open_url(listener.authorize_url());
        let redirect_uri = listener.redirect_uri().to_owned();
        self.ticktick.busy = true;
        self.ticktick.status = Some((i18n::t(cx).ticktick_connecting.to_owned(), false));
        let work = DbRunner::run_global(&self.store, cx, move |store| {
            let code = listener.wait(std::time::Duration::from_secs(300))?;
            let tokens = client.exchange_code(&client_id, &client_secret, &code, &redirect_uri)?;
            let mut credentials = TickTickCredentials {
                client_id,
                client_secret,
                access_token: String::new(),
                refresh_token: String::new(),
                expires_at: 0,
            };
            apply_tokens(&mut credentials, tokens);
            store.set_ticktick_credentials(&credentials)?;
            Ok(())
        });
        self.ticktick.task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.ticktick.busy = false;
                let strings = i18n::t(cx);
                this.ticktick.status = Some(match &result {
                    Ok(_) => (strings.ticktick_connected.to_owned(), false),
                    Err(err) => (
                        strings
                            .ticktick_auth_error
                            .replace("{error}", &format!("{err:#}")),
                        true,
                    ),
                });
                if result.is_ok() {
                    this.ticktick.connected = true;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn import_ticktick_data(&mut self, cx: &mut Context<Self>) {
        if self.ticktick.busy {
            return;
        }
        self.ticktick.busy = true;
        self.ticktick.status = Some((i18n::t(cx).ticktick_importing.to_owned(), false));
        let work = DbRunner::run_global(&self.store, cx, move |store| {
            let mut credentials = store
                .ticktick_credentials()?
                .ok_or_else(|| anyhow::anyhow!("TickTick is not connected"))?;
            let client = TickTickClient::new();
            client.ensure_access_token(&mut credentials)?;
            store.set_ticktick_credentials(&credentials)?;
            let bundles = client.fetch_all(&credentials.access_token)?;
            let tasks = fern_core::ticktick::backup_tasks(&bundles, "UTC");
            store.import_ticktick_tasks(tasks)
        });
        self.ticktick.task = Some(cx.spawn(async move |this, cx| {
            let result: anyhow::Result<fern_core::import::ImportSummary> = work.await;
            this.update(cx, |this, cx| {
                this.ticktick.busy = false;
                let strings = i18n::t(cx);
                match result {
                    Ok(summary) => {
                        this.ticktick.status = Some((
                            strings
                                .ticktick_import_result
                                .replace("{tasks}", &summary.tasks.to_string())
                                .replace("{lists}", &summary.lists.to_string())
                                .replace("{skipped}", &summary.skipped.to_string()),
                            false,
                        ));
                        this.refresh_cached_collections(cx);
                        cx.emit(SettingsEvent::Changed);
                        desktop_common::data_version::data_changed(cx.entity_id(), cx);
                    }
                    Err(err) => {
                        this.ticktick.status = Some((format!("{err:#}"), true));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn disconnect_ticktick(&mut self, cx: &mut Context<Self>) {
        if self.ticktick.busy {
            return;
        }
        match self.store.clear_ticktick_credentials() {
            Ok(()) => {
                self.ticktick.connected = false;
                self.ticktick.status = None;
                cx.notify();
            }
            Err(err) => {
                self.ticktick.status = Some((format!("{err:#}"), true));
                cx.notify();
            }
        }
    }
}
