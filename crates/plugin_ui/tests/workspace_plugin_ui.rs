use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use desktop_common::plugin_bus::{PluginBus, PluginModalKind, PluginModalSpec};
use fern_core::Store;
use fern_i18n::{CurrentLocale, Locale};
use gpui::{
    AppContext as _, Entity, Focusable as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window, div, px, size,
};
use plugin_ui::{PluginHost, PluginHostConfig, PluginOverlayView, PluginView};
use plugins::{
    HandlerId, HostUpdate, PluginEngineConfig, PluginManager, PluginUiEffect, UiEvent, UiNode,
};
use serde_json::json;

fn fixture_plugin_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/tests/fixtures/com.fern.test-workspace")
}

fn copy_runtime_plugin_files(src: &Path, dst: &Path) {
    fs::create_dir_all(dst.join("dist")).unwrap();
    fs::create_dir_all(dst.join("icons")).unwrap();
    fs::copy(src.join("manifest.json"), dst.join("manifest.json")).unwrap();
    fs::copy(src.join("dist/index.js"), dst.join("dist/index.js")).unwrap();
    fs::copy(src.join("icons/workspace.svg"), dst.join("icons/workspace.svg")).unwrap();
}

fn find_button_handler(node: &UiNode, label_prefix: &str) -> Option<HandlerId> {
    match node {
        UiNode::Button {
            label, on_click, ..
        } if label.starts_with(label_prefix) => *on_click,
        UiNode::VStack { children, .. }
        | UiNode::HStack { children, .. }
        | UiNode::Grid { children, .. }
        | UiNode::Card { children, .. }
        | UiNode::Section { children, .. } => children
            .iter()
            .find_map(|c| find_button_handler(c, label_prefix)),
        UiNode::Scroll {
            child, children, ..
        } => child
            .as_deref()
            .and_then(|c| find_button_handler(c, label_prefix))
            .or_else(|| {
                children
                    .iter()
                    .find_map(|c| find_button_handler(c, label_prefix))
            }),
        _ => None,
    }
}

fn find_segmented_tabs_handler(node: &UiNode) -> Option<HandlerId> {
    match node {
        UiNode::SegmentedTabs { on_change, .. } => *on_change,
        UiNode::VStack { children, .. }
        | UiNode::HStack { children, .. }
        | UiNode::Grid { children, .. }
        | UiNode::Card { children, .. }
        | UiNode::Section { children, .. } => children.iter().find_map(find_segmented_tabs_handler),
        UiNode::Scroll {
            child, children, ..
        } => child
            .as_deref()
            .and_then(find_segmented_tabs_handler)
            .or_else(|| children.iter().find_map(find_segmented_tabs_handler)),
        _ => None,
    }
}

fn find_textarea_on_change(node: &UiNode, key_match: &str) -> Option<HandlerId> {
    match node {
        UiNode::TextArea {
            key, on_change, ..
        } if key == key_match => *on_change,
        UiNode::VStack { children, .. }
        | UiNode::HStack { children, .. }
        | UiNode::Grid { children, .. }
        | UiNode::Card { children, .. }
        | UiNode::Section { children, .. } => children
            .iter()
            .find_map(|c| find_textarea_on_change(c, key_match)),
        UiNode::Scroll {
            child, children, ..
        } => child
            .as_deref()
            .and_then(|c| find_textarea_on_change(c, key_match))
            .or_else(|| {
                children
                    .iter()
                    .find_map(|c| find_textarea_on_change(c, key_match))
            }),
        _ => None,
    }
}

fn find_badge_color<'a>(node: &'a UiNode, label_match: &str) -> Option<Option<&'a str>> {
    match node {
        UiNode::Badge { label, color } if label == label_match => Some(color.as_deref()),
        UiNode::VStack { children, .. }
        | UiNode::HStack { children, .. }
        | UiNode::Grid { children, .. }
        | UiNode::Card { children, .. }
        | UiNode::Section { children, .. } => {
            children.iter().find_map(|c| find_badge_color(c, label_match))
        }
        UiNode::Scroll {
            child, children, ..
        } => child
            .as_deref()
            .and_then(|c| find_badge_color(c, label_match))
            .or_else(|| {
                children
                    .iter()
                    .find_map(|c| find_badge_color(c, label_match))
            }),
        _ => None,
    }
}

struct ShellView {
    plugin_view: Entity<PluginView>,
    overlay: Entity<PluginOverlayView>,
}

impl Render for ShellView {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(self.plugin_view.clone())
            .child(self.overlay.clone())
    }
}

#[gpui::test]
fn workspace_fixture_renders_in_gpui_and_comment_modal_preserves_typing(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let plugins_dir = tmp.path().join("plugins");
    let host_plugins_dir = tmp.path().join("host-empty-plugins");
    let cache_dir = tmp.path().join("registry-cache");
    let db_path = tmp.path().join("tasks.db");
    let vault_path = tmp.path().join("secrets.vault");
    let key_path = tmp.path().join("secrets.key");
    let plugin_id = "com.fern.test-workspace";

    fs::create_dir_all(&host_plugins_dir).unwrap();
    copy_runtime_plugin_files(&fixture_plugin_dir(), &plugins_dir.join(plugin_id));

    let seeded_cache = json!({
        "issues": [{
            "key": "issue:atabits/fern#101",
            "repo": "atabits/fern",
            "number": 101,
            "title": "Render Workspace fixture cleanly in GPUI",
            "body": "## Summary\n\n- [ ] Check wide layout\n- [x] Check narrow layout",
            "labels": [
                { "name": "ui" },
                { "name": "plugin" }
            ]
        }],
        "reviews": [{
            "key": "pr:atabits/fern#205",
            "repo": "atabits/fern",
            "number": 205,
            "title": "Add CI link buttons and flatten UI tree",
            "body": "Verifies deepest PR + CI checks rendering in GPUI."
        }],
        "myPrs": [],
        "notifications": [{
            "key": "notif:77",
            "repo": "atabits/fern",
            "subjectTitle": "CI suite failed on main",
            "reason": "ci_activity",
            "unread": true
        }],
        "prDetails": {
            "pr:atabits/fern#205": {
                "headRef": "feat/ci-links",
                "baseRef": "main",
                "ci": {
                    "passed": 1,
                    "failed": 1,
                    "checks": [
                        { "name": "cargo clippy", "state": "passing", "detail": "success" },
                        { "name": "cargo test", "state": "failing", "detail": "failure" }
                    ]
                }
            }
        }
    });

    {
        let store = Store::open(&db_path).unwrap();
        store
            .plugin_kv_set(plugin_id, "workspace_cache_v1", &seeded_cache.to_string())
            .unwrap();
    }

    let (mgr, rx) = PluginManager::spawn(PluginEngineConfig {
        plugins_dir,
        db_path: Some(db_path),
        secrets_vault_path: vault_path,
        secrets_key_path: key_path,
        safe_mode: false,
        locale: "en".to_owned(),
        theme_appearance: "dark".to_owned(),
        hot_reload: false,
        wake_callback: None,
    })
    .unwrap();
    mgr.approve_permissions(plugin_id).unwrap();
    mgr.set_plugin_enabled(plugin_id, true).unwrap();
    mgr.set_secret(plugin_id, "token", "tok_test_token").unwrap();
    mgr.reload_plugin(plugin_id).unwrap();

    let workspace_tree = mgr.mount_view(plugin_id, "workspace").unwrap();
    let comment_hid =
        find_button_handler(&workspace_tree.root, "Comment").expect("Comment button handler");
    let tabs_hid =
        find_segmented_tabs_handler(&workspace_tree.root).expect("SegmentedTabs handler");

    // Capture the PR Review Requests tab tree (PR + CI checks + link icon buttons)
    // and the Notifications tab tree via QuickJS.
    let reviews_tree = mgr
        .dispatch_ui_event(
            plugin_id,
            UiEvent::with_value("workspace", tabs_hid, "reviews"),
        )
        .unwrap()
        .expect("switching to reviews tab should return updated tree");
    assert_eq!(
        find_badge_color(&reviews_tree.root, "CI: 1 failed"),
        Some(Some("error")),
        "reviews tab should render failing CI summary badge with error color"
    );
    assert_eq!(
        find_badge_color(&reviews_tree.root, "success"),
        Some(Some("success")),
        "passing check run should render success color"
    );
    assert_eq!(
        find_badge_color(&reviews_tree.root, "failure"),
        Some(Some("error")),
        "failing check run should render error color"
    );
    let tabs_hid_2 = find_segmented_tabs_handler(&reviews_tree.root)
        .expect("SegmentedTabs handler on reviews tab");
    let notifications_tree = mgr
        .dispatch_ui_event(
            plugin_id,
            UiEvent::with_value("workspace", tabs_hid_2, "notifications"),
        )
        .unwrap()
        .expect("switching to notifications tab should return updated tree");
    let tabs_hid_3 = find_segmented_tabs_handler(&notifications_tree.root)
        .expect("SegmentedTabs handler on notifications tab");
    let workspace_tree = mgr
        .dispatch_ui_event(
            plugin_id,
            UiEvent::with_value("workspace", tabs_hid_3, "issues"),
        )
        .unwrap()
        .expect("switching back to issues tab should return updated tree");
    let comment_hid = find_button_handler(&workspace_tree.root, "Comment").unwrap_or(comment_hid);

    // Open CommentModal via QuickJS and capture the real emitted modal tree.
    while rx.try_recv().is_ok() {}
    let _ = mgr
        .dispatch_ui_event(plugin_id, UiEvent::click("workspace", comment_hid))
        .unwrap();
    let mut modal_spec_data = None;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(HostUpdate::UiEffect(PluginUiEffect::OpenModal {
                view_id,
                title,
                tree,
                ..
            })) => {
                modal_spec_data = Some((view_id, title, tree));
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }
    let (modal_view_id, modal_title, modal_tree) =
        modal_spec_data.expect("Comment button must emit OpenModal");
    let textarea_hid = find_textarea_on_change(&modal_tree, "ws-quick-comment-textarea")
        .expect("TextArea onChange handler in CommentModal");

    // Render WorkspaceView (issues, PR+CI reviews, notifications) and CommentModal inside GPUI.
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(CurrentLocale(Locale::En));
        PluginHost::init(
            PluginHostConfig {
                plugins_dir: host_plugins_dir,
                registry_cache_dir: cache_dir,
                db_path: None,
                secrets_vault_path: tmp.path().join("host-secrets.vault"),
                secrets_key_path: tmp.path().join("host-secrets.key"),
                safe_mode: false,
                locale: "en".to_owned(),
                theme_appearance: "dark".to_owned(),
                hot_reload: false,
            },
            cx,
        )
        .unwrap();
        PluginHost::set_view_tree(plugin_id, "workspace", workspace_tree, cx);
    });

    let (shell, cx) = cx.add_window_view(|_, cx| {
        let plugin_view = cx.new(|cx| PluginView::new(plugin_id, "workspace", cx));
        let overlay = cx.new(PluginOverlayView::new);
        ShellView {
            plugin_view,
            overlay,
        }
    });

    // 1. Render Issues, PR+CI Reviews, and Notifications at wide & narrow sizes.
    cx.simulate_resize(size(px(920.), px(700.)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let search_input = shell
            .read(cx)
            .plugin_view
            .read(cx)
            .input_entity("ws-workspace-search")
            .expect("search input should mount in GPUI");
        assert_eq!(search_input.read(cx).text(), "");
    });

    cx.update(|_, cx| {
        PluginHost::set_view_tree(plugin_id, "workspace", reviews_tree, cx);
    });
    cx.simulate_resize(size(px(480.), px(640.)));
    cx.run_until_parked();

    cx.update(|_, cx| {
        PluginHost::set_view_tree(plugin_id, "workspace", notifications_tree, cx);
    });
    cx.run_until_parked();

    // 2. Focus search input and verify typing works without losing focus.
    cx.update(|window, cx| {
        let input = shell
            .read(cx)
            .plugin_view
            .read(cx)
            .input_entity("ws-workspace-search")
            .unwrap()
            .clone();
        let fh = input.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
    });
    cx.simulate_input("GPUI");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let input = shell
            .read(cx)
            .plugin_view
            .read(cx)
            .input_entity("ws-workspace-search")
            .unwrap();
        assert_eq!(input.read(cx).text(), "GPUI");
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    });

    // 3. Open the real CommentModal in PluginOverlayView and render it cleanly in GPUI.
    let modal_tree_json = serde_json::to_value(&modal_tree).unwrap();
    cx.update(|_, cx| {
        PluginBus::update(cx, |bus| {
            bus.open_modal(PluginModalSpec {
                plugin_id: plugin_id.to_owned(),
                view_id: modal_view_id,
                title: modal_title,
                kind: PluginModalKind::View {
                    tree: modal_tree_json,
                },
            });
        });
    });
    cx.run_until_parked();

    // 4. Verify typing into CommentModal via QuickJS produces ZERO extra OpenModal effects
    // (preventing modal_generation bump / focus theft in PluginOverlayView).
    while rx.try_recv().is_ok() {}
    let _ = mgr
        .dispatch_ui_event(
            plugin_id,
            UiEvent::with_value("__modal__", textarea_hid, "Looks great!"),
        )
        .unwrap();
    let check_deadline = Instant::now() + Duration::from_millis(120);
    while Instant::now() < check_deadline {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(HostUpdate::UiEffect(PluginUiEffect::OpenModal { .. })) => {
                panic!("typing in CommentModal must not emit OpenModal");
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }

    mgr.shutdown();
    cx.update(|_, cx| PluginHost::shutdown(cx));
}
