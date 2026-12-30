use super::*;
use desktop_common::data_version::{DataVersion, changed_elsewhere};
use desktop_common::text_input::Submitted;
use gpui::WindowHandle;

const PANEL: &str = "com.test.panels";

fn submit(handle: WindowHandle<PluginView>, title: &str, cx: &mut TestAppContext) {
    handle
        .update(cx, |view, _, cx| {
            let input = view.input_entity("draft").expect("mounted panel");
            input.update(cx, |_, cx| cx.emit(Submitted(title.to_owned())));
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(PluginHost::drain_updates_for_test);
    cx.run_until_parked();
}

#[gpui::test]
fn two_panel_renderers_route_their_own_edits_and_share_committed_data(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("tasks.db");
    let store = Store::open(&db).unwrap();
    let plugins_dir = dir.path().join("plugins");
    write_test_plugin(
        &plugins_dir.join(PANEL),
        r#"{
            "id": "com.test.panels", "name": "Panels", "version": "1.0.0", "api_version": 1,
            "entry": "index.js", "permissions": ["tasks:read", "tasks:write"],
            "activation_events": ["*"],
            "contributions": {"sidebar": [{"id":"main", "title":"Add a task"}]}
        }"#,
        r#"
            import fern from "fern";
            import ui from "fern:ui";
            export function activate() {
                fern.views.register("main", {
                    render: () => ui.input({
                        key: "draft", value: "", revision: 1,
                        onSubmit: async (title) => {
                            await Promise.resolve();
                            const created = fern.tasks.create({title});
                            fern.ui.openTask(created.id);
                        }
                    })
                });
            }
        "#,
    );
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::En));
        PluginHost::init(
            PluginHostConfig {
                plugins_dir,
                registry_cache_dir: dir.path().join("cache"),
                db_path: Some(db),
                secrets_vault_path: dir.path().join("test.vault"),
                secrets_key_path: dir.path().join("test.key"),
                safe_mode: false,
                locale: "en".into(),
                theme_appearance: "light".into(),
                hot_reload: false,
            },
            cx,
        )
        .unwrap();
        PluginHost::global(cx).unwrap().manager().unwrap().approve_permissions(PANEL).unwrap();
        PluginHost::drain_updates_for_test(cx);
    });
    let first = cx.add_window(|w, cx| PluginView::new_in_window(PANEL, "main", w, cx));
    let second = cx.add_window(|w, cx| PluginView::new_in_window(PANEL, "main", w, cx));
    cx.run_until_parked();
    let input_a = first
        .update(cx, |v, _, cx| {
            let input = v.input_entity("draft").unwrap();
            input.update(cx, |i, cx| i.set_text("unfinished", cx));
            input.entity_id()
        })
        .unwrap();
    second
        .update(cx, |v, window, cx| {
            let input = v.input_entity("draft").unwrap();
            assert_ne!(input_a, input.entity_id());
            assert_eq!(input.read(cx).text(), "");
            window.activate_window();
        })
        .unwrap();
    cx.run_until_parked();

    let before = cx.read(DataVersion::revision);
    submit(first, "First panel", cx);
    cx.read(|cx| {
        assert!(DataVersion::revision(cx) > before);
        assert_eq!(cx.active_window(), Some(second.into()));
    });
    for handle in [first, second] {
        handle.update(cx, |_, _, cx| assert!(changed_elsewhere(cx.entity_id(), cx))).unwrap();
    }

    let verify = |handle: WindowHandle<PluginView>, expected: &str, cx: &mut TestAppContext| {
        let nav = cx.update(|cx| PluginBus::update(cx, PluginBus::drain_nav));
        assert_eq!(nav.len(), 1);
        assert_eq!(nav[0].origin, Some(handle.window_id()));
        let PluginNavAction::OpenTask(id) = nav[0].action else { panic!("expected task") };
        assert_eq!(store.task(id).unwrap().unwrap().title, expected);
    };
    verify(first, "First panel", cx);
    first
        .update(cx, |view, window, cx| {
            assert_eq!(view.input_entity("draft").unwrap().read(cx).text(), "unfinished");
            view.unmount(cx);
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    submit(second, "Surviving panel", cx);
    verify(second, "Surviving panel", cx);
    // Leave one worker refresh in the queue until the final renderer is gone.
    let manager = cx.read(|cx| PluginHost::global(cx).unwrap().manager().unwrap().clone());
    manager.render_view(PANEL, "main").unwrap();
    second
        .update(cx, |view, window, cx| {
            view.unmount(cx);
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        PluginHost::drain_updates_for_test(cx);
        assert!(PluginHost::global(cx).unwrap().view_tree(PANEL, "main").is_none());
    });
    let reopened = cx.add_window(|w, cx| PluginView::new_in_window(PANEL, "main", w, cx));
    cx.run_until_parked();
    submit(reopened, "Reopened panel", cx);
    verify(reopened, "Reopened panel", cx);
    cx.update(|cx| {
        PluginHost::shutdown(cx);
    });
}
