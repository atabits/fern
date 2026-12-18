use std::rc::Rc;

use desktop_sync::subscriptions::{self, ChinaHolidaySource};
use fern_core::Store;
use fern_i18n::{self as i18n, CurrentLocale, Locale};
use gpui::{AppContext as _, point, px};

use super::backups_diagnostics::format_bytes;
use super::{ActiveConfirm, Menu, Page, SettingsHost, SettingsWindow, shortcuts_settings_view};

#[gpui::test]
fn task_positions_share_a_painted_settings_surface(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (settings, cx) = cx.add_window_view(|_, cx| {
        let mut settings = SettingsWindow::new(store, SettingsHost::noop(cx), cx);
        settings.set_page(Page::More, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(720.)));

    for theme in [theme::Theme::light(), theme::Theme::dark()] {
        let surface = theme.colors().surface_background;
        cx.update(|_, cx| {
            theme::set(theme, cx);
            settings.update(cx, |settings, cx| {
                settings.page_scroll.scroll_to_bottom();
                cx.notify();
            });
        });
        let add_to = cx.debug_bounds("settings-row-AddTo").unwrap();
        let overdue = cx.debug_bounds("settings-row-OverdueAt").unwrap();
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let positions = [add_to.center().scale(scale), overdue.center().scale(scale)];
            assert!(
                window.painted_quads().iter().any(|quad| {
                    quad.background.as_solid() == Some(surface)
                        && positions.iter().all(|point| {
                            quad.bounds.contains(point) && quad.content_mask.bounds.contains(point)
                        })
                }),
                "both task position rows must be painted on the same settings surface"
            );
        });
    }
}

#[gpui::test]
fn china_holidays_offer_both_sources_in_settings(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::ZhCn));
        subscriptions::init(store.clone(), cx);
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store, SettingsHost::noop(cx), cx);
        settings.set_page(Page::Integrations, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(720.)));

    let trigger = cx.debug_bounds("china-holiday-source").unwrap();
    cx.simulate_click(trigger.center(), gpui::Modifiers::default());
    for source in ChinaHolidaySource::ALL {
        assert!(cx.debug_bounds(source.label()).is_some());
    }
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("china-holiday-source-menu").is_none());
    cx.update(|_, cx| assert_eq!(settings.read(cx).page, Page::Integrations));
}

#[gpui::test]
fn caldav_form_saves_and_preserves_credentials_on_visibility_toggle(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::En));
        subscriptions::init(store.clone(), cx);
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.set_page(Page::Integrations, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(720.)));

    // Open add form, switch to CalDAV + Fastmail preset, fill credentials, save.
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| s.open_subscription_form(None, window, cx));
    });
    let kind_tabs = cx.debug_bounds("subscription-kind-tabs").unwrap();
    let caldav_btn = point(kind_tabs.left() + kind_tabs.size.width * 0.75, kind_tabs.center().y);
    cx.simulate_click(caldav_btn, gpui::Modifiers::default());
    let fastmail_btn = cx.debug_bounds("caldav-provider-fastmail").unwrap().center();
    cx.simulate_click(fastmail_btn, gpui::Modifiers::default());
    settings.update(cx, |s, cx| {
        s.subs.name.update(cx, |i, cx| i.set_text("Fastmail Work", cx));
        s.subs
            .username
            .update(cx, |i, cx| i.set_text("alice@fastmail.com", cx));
        s.subs
            .password
            .update(cx, |i, cx| i.set_text("app-secret", cx));
        s.save_subscription_form(cx);
    });
    cx.run_until_parked();

    let subs = store.subscriptions().unwrap();
    assert_eq!(subs.len(), 1);
    let id = subs[0].id;
    assert_eq!(subs[0].kind, fern_core::ical::CalendarKind::CalDav);
    assert_eq!(subs[0].provider, fern_core::ical::CalendarProvider::Fastmail);
    assert_eq!(subs[0].username, "alice@fastmail.com");
    assert_eq!(subs[0].password, "app-secret");
    assert!(subs[0].writable);

    // Toggle visibility -> CalDAV credentials/provider remain intact.
    let show_sel: &'static str = Box::leak(format!("subscription-show-{id}").into_boxed_str());
    let show_btn = cx.debug_bounds(show_sel).unwrap().center();
    cx.simulate_click(show_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    let after = store.subscriptions().unwrap();
    assert!(after[0].hidden);
    assert_eq!(after[0].kind, fern_core::ical::CalendarKind::CalDav);
    assert_eq!(after[0].provider, fern_core::ical::CalendarProvider::Fastmail);
    assert_eq!(after[0].password, "app-secret");
}

#[gpui::test]
fn shortcuts_page_records_cancels_with_escape_and_confirms_reset(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::En));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store, SettingsHost::noop(cx), cx);
        settings.set_page(Page::Shortcuts, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(720.)));

    // Shortcuts page and sticky Reset button are rendered.
    assert!(cx.debug_bounds("settings-shortcuts-page").is_some());
    let first_pill = cx.debug_bounds("shortcut-action-0").unwrap();
    let reset_btn = cx.debug_bounds("shortcuts-reset-all").unwrap();

    // Clicking an action pill enters recording mode and shows the rule hint bar.
    cx.simulate_click(first_pill.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert_eq!(
            settings.read(cx).shortcuts.recording,
            Some(shortcuts_settings_view::RecordingTarget::Action(0))
        );
        assert!(!settings.read(cx).shortcuts.rejected);
    });
    assert!(cx.debug_bounds("shortcuts-recording-hint").is_some());

    // Pressing a bare letter on a Workspace-scoped shortcut flags rejection without closing.
    cx.simulate_keystrokes("a");
    cx.update(|_, cx| {
        assert_eq!(
            settings.read(cx).shortcuts.recording,
            Some(shortcuts_settings_view::RecordingTarget::Action(0))
        );
        assert!(settings.read(cx).shortcuts.rejected);
    });

    // Escape cancels recording and clears the rejection state without closing Settings.
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert_eq!(settings.read(cx).shortcuts.recording, None);
        assert!(!settings.read(cx).shortcuts.rejected);
        assert!(!settings.read(cx).closing);
    });
    assert!(cx.debug_bounds("shortcuts-recording-hint").is_none());

    // Clicking Reset opens the confirmation modal; Escape dismisses it without closing Settings.
    cx.simulate_click(reset_btn.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert!(matches!(
            settings.read(cx).confirm,
            Some(ActiveConfirm::ResetShortcuts)
        ));
    });
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert!(settings.read(cx).confirm.is_none());
        assert!(!settings.read(cx).closing);
    });

    // Keymap parse errors surface cleanly in the banner at the top of Page::Shortcuts.
    cx.update(|_, cx| {
        desktop_common::keymap::set_errors(vec!["keymap.json: test error".to_owned()], cx);
        settings.update(cx, |_, cx| cx.notify());
    });
    assert!(cx.debug_bounds("shortcuts-keymap-errors").is_some());
}

#[test]
fn format_bytes_produces_human_readable_units() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(1024), "1 KB");
    assert_eq!(format_bytes(127_000), "124 KB");
    assert_eq!(format_bytes(1_468_006), "1.4 MB");
    assert_eq!(format_bytes(2_147_483_648), "2.0 GB");
}

#[gpui::test]
fn mcp_guide_opens_in_data_and_sync_without_changing_the_profile(cx: &mut gpui::TestAppContext) {
    use fern_core::sync::{SyncConfig, SyncMode};

    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        desktop_common::keymap::load_default(&assets::Assets, cx).unwrap();
        cx.set_global(CurrentLocale(Locale::Ru));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut host = SettingsHost::noop(cx);
        host.sync_now = Rc::new(|_| panic!("the guide must not start a sync"));
        let settings = SettingsWindow::new(store.clone(), host, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(840.), px(680.)));
    let nav = cx.debug_bounds("settings-sync").unwrap();
    cx.simulate_click(nav.center(), gpui::Modifiers::default());
    assert!(cx.debug_bounds("sync-server-input").is_some());
    assert!(cx.debug_bounds("cloud-mcp-address").is_none());
    let guide = cx.debug_bounds("cloud-mcp-guide").unwrap();
    cx.simulate_click(guide.center(), gpui::Modifiers::default());
    assert!(cx.debug_bounds("cloud-mcp-steps").is_some());
    assert!(cx.debug_bounds("cloud-mcp-privacy").is_some());
    assert!(cx.debug_bounds("cloud-mcp-devices").is_none());
    let copy = cx.debug_bounds("cloud-mcp-copy").unwrap();
    cx.simulate_click(copy.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert_eq!(settings.read(cx).page, Page::Sync);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("https://fern.atabits.com/mcp")
        );
    });
    assert_eq!(store.sync_mode().unwrap(), SyncMode::Off);
    assert!(store.cloud_meta().unwrap().is_none());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("cloud-mcp-steps").is_none());
    assert!(cx.debug_bounds("sync-server-input").is_some());

    // The existing login button still opens the account page. The guide works there, too.
    let config = SyncConfig {
        server: "https://sync.example.org".into(),
        token: "test-only".into(),
        ..Default::default()
    };
    store.set_sync_config(&config).unwrap();
    let account = cx.debug_bounds("sync-open-cloud-page").unwrap();
    cx.simulate_click(account.center(), gpui::Modifiers::default());
    cx.update(|_, cx| assert_eq!(settings.read(cx).page, Page::Cloud));
    assert!(cx.debug_bounds("cloud-mcp-steps").is_none());
    // GPUI activates buttons on key-up. simulate_keystrokes sends only the key-down.
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    assert!(cx.debug_bounds("cloud-mcp-steps").is_some());
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("unchanged".into())));
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("space");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("space").unwrap(),
    });
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("https://fern.atabits.com/mcp")
        );
        assert!(!settings.read(cx).cloud.busy);
    });
    assert_eq!(store.sync_mode().unwrap(), SyncMode::SelfHosted(config));
    assert!(store.cloud_meta().unwrap().is_none());
}

#[gpui::test]
fn mcp_dashboard_uses_existing_devices_and_tracks_the_session(cx: &mut gpui::TestAppContext) {
    use desktop_common::sync::{CloudSyncSnapshot, LiveCloudSnapshot, RealtimeStatus};
    use fern_core::cloud::{CloudMeta, DEFAULT_CLOUD_URL, DeviceSessionInfo};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let mut meta = CloudMeta {
        server_url: DEFAULT_CLOUD_URL.into(),
        email: "test@example.org".into(),
        user_id: "test-user".into(),
        ..Default::default()
    };
    store.set_cloud_meta(Some(&meta)).unwrap();
    let mut snapshot = CloudSyncSnapshot::from_meta(&meta);
    snapshot.realtime = RealtimeStatus::Live;
    snapshot.storage_quota_bytes = 1024;
    cx.update(|cx| {
        theme::init(cx);
        theme::set(theme::Theme::dark(), cx);
        cx.set_global(CurrentLocale(Locale::Ru));
        cx.set_global(LiveCloudSnapshot(snapshot.clone()));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut host = SettingsHost::noop(cx);
        host.sync_now = Rc::new(|_| panic!("the guide must not start a sync"));
        let mut settings = SettingsWindow::new(store.clone(), host, cx);
        // Supply a snapshot without starting any real account or device requests.
        settings.cloud.devices_loading = true;
        settings.cloud.devices.push(DeviceSessionInfo {
            session_id: "example-session".into(),
            device_id: "test-assistant".into(),
            device_name: "Assistant (MCP)".into(),
            platform: "mcp".into(),
            created_at: 0,
            last_seen_at: 0,
            ip_hint: String::new(),
            is_current: false,
        });
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(840.), px(680.)));
    for id in ["settings-sync", "sync-open-cloud-page"] {
        let item = cx.debug_bounds(id).unwrap();
        cx.simulate_click(item.center(), gpui::Modifiers::default());
    }
    assert!(cx.debug_bounds("cloud-mcp-privacy").is_some());
    assert!(cx.debug_bounds("cloud-mcp-steps").is_none());
    let copy = cx.debug_bounds("cloud-mcp-copy").unwrap();
    cx.simulate_click(copy.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("https://fern.atabits.com/mcp")
        );
    });
    let before = cx.debug_bounds("cloud-devices-section").unwrap();
    let devices = cx.debug_bounds("cloud-mcp-devices").unwrap();
    cx.simulate_click(devices.center(), gpui::Modifiers::default());
    // GPUI resolves ScrollAnchor at the start of the next platform frame.
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let after = cx.debug_bounds("cloud-devices-section").unwrap();
    let page = cx.debug_bounds("settings-page").unwrap();
    assert!(
        after.top() < before.top() && page.contains(&after.center()),
        "expected the devices section to scroll into view: {before:?} -> {after:?}, {page:?}"
    );
    cx.update(|_, cx| {
        let view = settings.read(cx);
        assert_eq!(view.page, Page::Cloud);
        assert_eq!(view.cloud.devices.len(), 1);
        assert!(!view.cloud.busy);
    });
    assert_eq!(store.cloud_meta().unwrap(), Some(meta.clone()));

    settings.update(cx, |view, cx| {
        view.page_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    let toggle = cx.debug_bounds("cloud-mcp-guide").unwrap();
    cx.simulate_click(toggle.center(), gpui::Modifiers::default());
    assert!(cx.debug_bounds("cloud-mcp-steps").is_some());

    // The long guide can push the device link below the viewport. Tabbing must reveal it
    // and reverse tabbing must bring the disclosure back without activating either one.
    cx.simulate_resize(gpui::size(px(640.), px(400.)));
    cx.update(|window, cx| {
        let focus = settings.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_keystrokes("tab tab tab");
    let page = cx.debug_bounds("settings-page").unwrap();
    let devices = cx.debug_bounds("cloud-mcp-devices").unwrap();
    assert!(page.contains(&devices.center()), "{devices:?} outside {page:?}");
    cx.simulate_keystrokes("shift-tab shift-tab");
    let guide = cx.debug_bounds("cloud-mcp-guide").unwrap();
    assert!(page.contains(&guide.center()), "{guide:?} outside {page:?}");
    assert!(cx.debug_bounds("cloud-mcp-steps").is_some());
    cx.simulate_keystrokes("pagedown");
    assert!(cx.debug_bounds("cloud-mcp-guide").unwrap().top() < guide.top());
    cx.simulate_keystrokes("pageup");
    assert!(page.contains(&cx.debug_bounds("cloud-mcp-guide").unwrap().center()));
    cx.simulate_resize(gpui::size(px(840.), px(680.)));

    snapshot.realtime = RealtimeStatus::SessionExpired;
    cx.update(|_, cx| cx.set_global(LiveCloudSnapshot(snapshot.clone())));
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-reauth-password").is_some());
    assert!(cx.debug_bounds("cloud-mcp").is_none());
    cx.update(|_, cx| assert!(!settings.read(cx).cloud.mcp_expanded));
    snapshot.realtime = RealtimeStatus::Disconnected;
    cx.update(|_, cx| cx.set_global(LiveCloudSnapshot(snapshot)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-mcp-copy").is_some());

    // An alternate Cloud deployment must never send its users to the hosted MCP endpoint.
    meta.server_url = "https://other.example.org".into();
    store.set_cloud_meta(Some(&meta)).unwrap();
    settings.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-mcp").is_none());
}

#[gpui::test]
fn locked_cloud_shows_relogin_and_keeps_offline_edits(cx: &mut gpui::TestAppContext) {
    use desktop_common::sync::{CloudSyncSnapshot, LiveCloudSnapshot, RealtimeStatus};
    use fern_core::cloud::{CloudMeta, DEFAULT_CLOUD_URL};

    let store = Rc::new(Store::open_in_memory().unwrap());
    let meta = CloudMeta {
        server_url: DEFAULT_CLOUD_URL.into(),
        email: "local@example.org".into(),
        user_id: "original-user".into(),
        ..Default::default()
    };
    store.set_cloud_meta(Some(&meta)).unwrap();
    let task = store.add_task("Pending local task").unwrap();
    let mut snapshot = CloudSyncSnapshot::from_meta(&meta);
    snapshot.realtime = RealtimeStatus::SessionExpired;
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::Ru));
        cx.set_global(LiveCloudSnapshot(snapshot.clone()));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.set_page(Page::Cloud, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(720.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-reauth-password").is_some());
    assert!(cx.debug_bounds("cloud-changes-pending").is_some());
    assert!(cx.debug_bounds("cloud-storage-summary").is_none());
    settings.update(cx, |settings, cx| {
        settings.submit_cloud_auth(cx);
        assert_eq!(
            settings.cloud.status_message.as_ref().unwrap().0,
            i18n::t(cx).cloud_enter_password
        );
    });
    assert_eq!(store.cloud_meta().unwrap(), Some(meta));
    assert!(store.has_unsent_changes().unwrap());
    assert!(store.task(task.id).unwrap().is_some());

    // Neither a transient disconnection nor missing statistics mean signed out.
    snapshot.realtime = RealtimeStatus::Disconnected;
    cx.update(|_, cx| cx.set_global(LiveCloudSnapshot(snapshot.clone())));
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-reauth-password").is_none());
    assert!(cx.debug_bounds("cloud-storage-summary").is_none());
    snapshot.storage_quota_bytes = 1024;
    cx.update(|_, cx| cx.set_global(LiveCloudSnapshot(snapshot)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("cloud-storage-summary").is_some());
}

#[gpui::test]
fn sync_page_saves_and_reloads_e2ee_passphrase(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::En));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.set_page(Page::Sync, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(720.)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("sync-server-input").is_some());
    assert!(cx.debug_bounds("sync-token-input").is_some());
    let pass_bounds = cx.debug_bounds("sync-passphrase-input").unwrap();

    // Populate server and token, then enter passphrase via real user input + Enter submit.
    settings.update(cx, |s, cx| {
        s.sync
            .server
            .update(cx, |i, cx| i.set_text("https://sync.example.org", cx));
        s.sync.token.update(cx, |i, cx| i.set_text("tok-123", cx));
    });
    cx.simulate_click(pass_bounds.center(), gpui::Modifiers::default());
    cx.simulate_input("correct-horse-battery-staple");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let saved = store.sync_config().unwrap().expect("sync config must be saved");
    assert_eq!(saved.server, "https://sync.example.org");
    assert_eq!(saved.token, "tok-123");
    assert_eq!(saved.passphrase, "correct-horse-battery-staple");

    // Reopening SettingsWindow reloads the persisted E2EE passphrase.
    let reloaded = cx.update(|_, cx| cx.new(|cx| SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx)));
    cx.update(|_, cx| {
        assert_eq!(
            reloaded.read(cx).sync.passphrase.read(cx).text(),
            "correct-horse-battery-staple"
        );
    });
}

#[gpui::test]
fn about_page_renders_auto_backups_db_health_and_restore_confirmation(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = std::env::temp_dir().join(format!("fern-settings-about-{}", uuid::Uuid::now_v7()));
    let backups_dir = tmp.join("backups");
    let restore_target = tmp.join("restore.db");
    std::fs::create_dir_all(&backups_dir).unwrap();

    let store = Rc::new(Store::open_in_memory().unwrap());
    store.add_task("Important task").unwrap();
    let older_backup = backups_dir.join("fern-2026-11-20.db");
    let newer_backup = backups_dir.join("fern-2026-11-21.db");
    store.backup_to(&older_backup, None).unwrap();
    store.backup_to(&newer_backup, None).unwrap();

    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::En));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.backups.backups_dir_override = Some(backups_dir.clone());
        settings.backups.restore_target_override = Some(restore_target.clone());
        settings.set_page(Page::About, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(780.)));
    cx.run_until_parked();

    // Auto-backups list, DB integrity row, and Save Diagnostic Log button render cleanly.
    assert!(cx.debug_bounds("settings-auto-backups").is_some());
    assert!(cx.debug_bounds("auto-backup-0").is_some());
    assert!(cx.debug_bounds("auto-backup-1").is_some());
    assert!(cx.debug_bounds("settings-db-integrity").is_some());
    assert!(cx.debug_bounds("settings-db-integrity-detail").is_none());
    assert!(cx.debug_bounds("save-diagnostic-log").is_some());

    // Unhealthy DbHealth surfaces warning detail.
    cx.update(|_, cx| {
        cx.set_global(desktop_common::diagnostics::DbHealth {
            healthy: false,
            messages: vec!["corrupt database preserved as tasks.db.corrupt-20261121-101500".to_owned()],
            recovered_corrupt_backup: Some(tmp.join("tasks.db.corrupt-20261121-101500")),
        });
        settings.update(cx, |_, cx| cx.notify());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-db-integrity-detail").is_some());

    // Clicking Restore on the newest auto-backup opens the confirmation modal.
    let restore_btn = cx.debug_bounds("auto-backup-restore-0").unwrap();
    cx.simulate_click(restore_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(matches!(
            &settings.read(cx).confirm,
            Some(ActiveConfirm::RestoreBackup(path)) if path == &newer_backup
        ));
    });
    assert!(cx.debug_bounds("confirm-restore-backup").is_some());

    // Pressing Escape dismisses confirmation without closing Settings.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(settings.read(cx).confirm.is_none());
        assert!(!settings.read(cx).closing);
    });
    assert!(cx.debug_bounds("confirm-restore-backup").is_none());

    // Clicking Restore again and confirming stages restore.db off the UI thread.
    let restore_btn = cx.debug_bounds("auto-backup-restore-0").unwrap();
    cx.simulate_click(restore_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    settings.update(cx, |s, cx| s.confirm_restore(cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(settings.read(cx).confirm.is_none());
        assert_eq!(
            settings.read(cx).backups.message.as_deref(),
            Some(i18n::EN.restore_on_restart)
        );
    });
    assert!(restore_target.exists(), "confirmed restore must stage restore.db");
    Store::check_backup(&restore_target).unwrap();

    let _ = std::fs::remove_dir_all(&tmp);
}

#[gpui::test]
fn live_markdown_switch_updates_open_editors_and_persists(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::En));
    });
    let (_settings, cx) = cx.add_window_view(|_, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.set_page(Page::More, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(800.), px(600.)));
    assert!(!store.preferences().unwrap().live_markdown);
    for expected in [true, false] {
        let toggle = cx.debug_bounds("settings-live-markdown").unwrap();
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(store.preferences().unwrap().live_markdown, expected);
        cx.update(|_, cx| assert_eq!(desktop_common::ActivePreferences::get(cx).live_markdown, expected));
    }
}

#[gpui::test]
fn features_page_toggles_sections_omits_things_and_plugins_page_renders(
    cx: &mut gpui::TestAppContext,
) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::En));
        let _ = desktop_common::keymap::reload(&assets::Assets, cx);
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.set_page(Page::Features, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(900.), px(780.)));
    cx.run_until_parked();

    // Things toggle is no longer exposed in the main app's Features settings page.
    assert!(cx.debug_bounds("settings-feature-things").is_none());
    assert!(cx.debug_bounds("settings-feature-tasks").is_none());

    // Toggling a feature section (Calendar = index 0) updates preferences cleanly.
    let calendar_btn = cx.debug_bounds("settings-feature-0").unwrap();
    cx.simulate_click(calendar_btn.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(!settings.read(cx).preferences.features.calendar);
    });

    // Switching to Page::Plugins renders the hosted plugin settings view cleanly.
    let plugins_nav = cx.debug_bounds("settings-plugins");
    if let Some(bounds) = plugins_nav {
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    } else {
        settings.update(cx, |s, cx| s.set_page(Page::Plugins, cx));
    }
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(settings.read(cx).page, Page::Plugins));
}

#[gpui::test]
fn subscription_delete_confirms_locale_refreshes_placeholder_and_select_scrolls(
    cx: &mut gpui::TestAppContext,
) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::En));
        subscriptions::init(store.clone(), cx);
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.attach_window(window, cx);
        settings.set_page(Page::Integrations, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.simulate_resize(gpui::size(px(800.), px(400.)));
    cx.run_until_parked();

    // Add a subscription directly, then test Trash confirmation + Escape + Confirm.
    cx.update(|_, cx| {
        subscriptions::feeds(cx).unwrap().update(cx, |feeds, cx| {
            feeds.add("Team Calendar", "https://example.com/team.ics", None, cx);
        });
    });
    cx.run_until_parked();
    let sub_id = store.subscriptions().unwrap()[0].id;
    let del_sel: &'static str = Box::leak(format!("subscription-delete-{sub_id}").into_boxed_str());
    let del_btn = cx.debug_bounds(del_sel).unwrap().center();
    cx.simulate_click(del_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-subscription").is_some());
    assert_eq!(store.subscriptions().unwrap().len(), 1);

    // Escape cancels deletion without closing Settings.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-subscription").is_none());
    assert_eq!(store.subscriptions().unwrap().len(), 1);
    cx.update(|_, cx| assert!(!settings.read(cx).is_closing()));

    // Confirming deletes the subscription.
    let del_btn = cx.debug_bounds(del_sel).unwrap().center();
    cx.simulate_click(del_btn, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-subscription").is_some());
    settings.update(cx, |s, cx| s.confirm_delete_subscription(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("confirm-delete-subscription").is_none());
    assert!(store.subscriptions().unwrap().is_empty());

    // Switching locale updates window & subscription_name placeholder cleanly.
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| {
            s.open_subscription_form(None, window, cx);
            s.set_locale(Locale::Ru, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(i18n::locale(cx), Locale::Ru);
        settings.update(cx, |s, _| s.subs.form = None);
    });

    // 19-row DailyTime select popover caps height in a 400px-tall Settings window.
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| {
            s.update(window, cx, |p| {
                p.notifications.daily = chrono::NaiveTime::from_hms_opt(9, 0, 0);
            });
            s.set_page(Page::Notifications, cx);
            s.set_menu(Some(Menu::DailyTime), cx);
        });
    });
    cx.run_until_parked();
    let row = cx.debug_bounds("settings-row-DailyTime").unwrap();
    let pop = cx.debug_bounds("settings-select-popover-DailyTime").unwrap();
    assert!(row.bottom() <= px(400.));
    assert!(pop.size.height <= px(280.), "popover must stay bounded: {pop:?}");
}

#[test]
fn macos_settings_header_clears_traffic_lights_and_aligns_with_page_title() {
    let (h, pt) = super::nav_header_metrics(true, false);
    assert_eq!((h, pt), (80., 40.));
    // Visual 12 pt circles end at y + 14 pt (30 pt); the centered 18 pt title sits around 52..68 pt,
    // giving ~22 pt breathing room below the traffic lights and aligning vertically with the right
    // pane's page title (centered around 60 pt).
    let traffic_light_visual_bottom = f32::from(super::MACOS_TRAFFIC_LIGHTS.y) + 14.0;
    let title_center = pt + (h - pt) / 2.0;
    let approx_title_top = title_center - 8.0;
    assert!(approx_title_top - traffic_light_visual_bottom >= 20.0);
    assert_eq!(super::nav_header_metrics(false, false), (44., 0.));
    assert_eq!(super::nav_header_metrics(false, true), (40., 0.));
}

#[gpui::test]
fn custom_default_reminder_supports_enter_and_escape(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable as _;
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        assert!(
            desktop_common::keymap::load_default(&assets::Assets, cx)
                .unwrap()
                .is_empty()
        );
        cx.set_global(CurrentLocale(Locale::En));
    });
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.attach_window(window, cx);
        settings.set_page(Page::More, cx);
        window.focus(&settings.focus_handle, cx);
        settings
    });
    cx.run_until_parked();

    // Open TimedReminder menu and its custom sub-editor, type 25, press Enter.
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| {
            s.set_menu(Some(Menu::TimedReminder), cx);
            let custom = task_ui::due_picker::CustomReminder::new(true);
            s.custom_reminder = Some(custom);
            s.custom_reminder_amount.update(cx, |input, cx| {
                input.set_text("", cx);
            });
            let focus = s.custom_reminder_amount.focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("2 5 enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = settings.read(cx);
        assert!(s.custom_reminder.is_none());
        assert_eq!(s.menu, Some(Menu::TimedReminder));
        assert!(s.preferences.task_defaults.timed_reminders.contains(&25));
    });

    // Re-open custom sub-editor, type 99, press Escape: returns to list without saving 99.
    cx.update(|window, cx| {
        settings.update(cx, |s, cx| {
            let custom = task_ui::due_picker::CustomReminder::new(true);
            s.custom_reminder = Some(custom);
            s.custom_reminder_amount.update(cx, |input, cx| {
                input.set_text("99", cx);
            });
            let focus = s.custom_reminder_amount.focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = settings.read(cx);
        assert!(s.custom_reminder.is_none());
        assert_eq!(s.menu, Some(Menu::TimedReminder));
        assert!(!s.preferences.task_defaults.timed_reminders.contains(&99));
    });

    // Second Escape closes the reminder menu without closing Settings.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = settings.read(cx);
        assert!(s.menu.is_none());
        assert!(!s.is_closing());
    });
}

#[gpui::test]
fn notifications_page_gates_and_wires_macos_dock_and_badge_settings(cx: &mut gpui::TestAppContext) {
    use std::cell::Cell;
    use fern_core::BadgeCountMode;

    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::En));
    });

    // 1. Non-macOS host (`dock_settings_available: false`) must hide Dock/badge rows.
    let (_hidden_settings, hidden_cx) = cx.add_window_view(|window, cx| {
        let mut settings = SettingsWindow::new(store.clone(), SettingsHost::noop(cx), cx);
        settings.attach_window(window, cx);
        settings.set_page(Page::Notifications, cx);
        settings
    });
    hidden_cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(760.)));
    hidden_cx.run_until_parked();
    assert!(
        hidden_cx.debug_bounds("settings-hide-dock-icon").is_none(),
        "Dock icon switch must not render when dock_settings_available is false"
    );
    assert!(
        hidden_cx.debug_bounds("settings-row-BadgeCount").is_none(),
        "Badge counter row must not render when dock_settings_available is false"
    );

    // 2. macOS host (`dock_settings_available: true`) renders both controls and invokes host setters.
    let hide_dock_saved = Rc::new(Cell::new(false));
    let badge_mode_saved = Rc::new(Cell::new(BadgeCountMode::Off));
    let hide_dock_ref = Rc::clone(&hide_dock_saved);
    let badge_mode_ref = Rc::clone(&badge_mode_saved);

    let (settings, cx) = cx.add_window_view(|window, cx| {
        let mut host = SettingsHost::noop(cx);
        host.tray_state = Rc::new(|_, _| super::TrayState {
            dock_settings_available: true,
            ..Default::default()
        });
        host.set_hide_dock_icon = Rc::new(move |_, hide, _| {
            hide_dock_ref.set(hide);
            Ok(())
        });
        host.set_badge_count_mode = Rc::new(move |_, mode, _| {
            badge_mode_ref.set(mode);
            Ok(())
        });
        let mut settings = SettingsWindow::new(store.clone(), host, cx);
        settings.attach_window(window, cx);
        settings.set_page(Page::Notifications, cx);
        settings
    });
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(760.)));
    cx.run_until_parked();

    let dock_bounds = cx
        .debug_bounds("settings-hide-dock-icon")
        .expect("Dock icon switch must render when dock_settings_available is true");
    assert!(
        cx.debug_bounds("settings-row-BadgeCount").is_some(),
        "Badge counter row must render when dock_settings_available is true"
    );

    // Clicking the Hide Dock icon row toggles state and calls host setter.
    cx.simulate_click(dock_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(hide_dock_saved.get());
    cx.update(|_, cx| {
        assert!(settings.read(cx).tray.hide_dock_icon);
    });

    // Opening BadgeCount dropdown renders popover and updates mode when clicked.
    cx.update(|_, cx| {
        settings.update(cx, |s, cx| s.set_menu(Some(Menu::BadgeCount), cx));
    });
    cx.run_until_parked();
    let popover_bounds = cx
        .debug_bounds("settings-select-popover-BadgeCount")
        .expect("BadgeCount popover must open");
    // Four options stacked vertically: Off (0), Today (1), Overdue (2), All (3).
    let today_y = popover_bounds.origin.y + popover_bounds.size.height * (1.5 / 4.0);
    let today_pt = gpui::point(popover_bounds.center().x, today_y);
    cx.simulate_click(today_pt, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(badge_mode_saved.get(), BadgeCountMode::Today);
    cx.update(|_, cx| {
        let s = settings.read(cx);
        assert_eq!(s.tray.badge_count_mode, BadgeCountMode::Today);
        assert!(s.menu.is_none(), "picking a badge count mode must close the menu");
    });
}

#[gpui::test]
fn cli_install_retry_and_remove_are_available_without_the_updater(cx: &mut gpui::TestAppContext) {
    use std::sync::{Arc, Mutex};
    use fern_cli_install::{Action, Snapshot, Status};
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::Ru));
    });
    let calls = Arc::new(Mutex::new(Vec::new()));
    let results = calls.clone();
    let (_settings, cx) = cx.add_window_view(|_, cx| {
        let mut host = SettingsHost::noop(cx);
        host.cli = Some(Arc::new(move |action| {
            let mut seen = results.lock().unwrap();
            seen.push(action);
            let status = match action {
                Action::Inspect | Action::Remove => Status::Available,
                Action::Install if seen.len() == 2 => anyhow::bail!("busy"),
                Action::Install => Status::Installed { version: "1.0.0".into(), on_path: false },
                Action::Startup => panic!("opening Settings must not install or update"),
            };
            Ok(Snapshot {
                can_remove: matches!(status, Status::Installed { .. }),
                status,
                path: Some("/home/name/.local/bin/fern-cli".into()),
            })
        }));
        let mut window = SettingsWindow::new(store, host, cx);
        window.set_page(Page::About, cx);
        window
    });
    cx.simulate_resize(gpui::size(px(660.), px(780.)));
    cx.run_until_parked();
    assert_eq!(*calls.lock().unwrap(), [Action::Inspect]);
    for button in ["cli-action", "cli-action", "cli-remove"] {
        let bounds = cx.debug_bounds(button).expect("CLI action visible");
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    assert_eq!(*calls.lock().unwrap(), [Action::Inspect, Action::Install, Action::Install, Action::Remove]);
    assert!(cx.debug_bounds("cli-action").is_some());
}
