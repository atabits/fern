use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use fern_core::Store;
use plugins::{
    HandlerId, HostUpdate, HookDecision, LoadedManifest, PluginEngineConfig, PluginManager,
    PluginUiEffect, PromptReplyValue, UiEvent, UiNode,
};
use serde_json::json;

fn fixture_plugin_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/com.fern.test-workspace")
}

fn copy_runtime_plugin_files(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst.join("dist"))?;
    fs::create_dir_all(dst.join("icons"))?;
    fs::copy(src.join("manifest.json"), dst.join("manifest.json"))?;
    fs::copy(src.join("dist/index.js"), dst.join("dist/index.js"))?;
    fs::copy(src.join("icons/workspace.svg"), dst.join("icons/workspace.svg"))?;
    Ok(())
}

fn collect_text(node: &UiNode, out: &mut Vec<String>) {
    match node {
        UiNode::VStack { children, .. }
        | UiNode::HStack { children, .. }
        | UiNode::Grid { children, .. } => {
            for c in children {
                collect_text(c, out);
            }
        }
        UiNode::Scroll { child, children, .. } => {
            if let Some(c) = child {
                collect_text(c, out);
            }
            for c in children {
                collect_text(c, out);
            }
        }
        UiNode::Card {
            title,
            subtitle,
            children,
            ..
        } => {
            if let Some(t) = title {
                out.push(t.clone());
            }
            if let Some(s) = subtitle {
                out.push(s.clone());
            }
            for c in children {
                collect_text(c, out);
            }
        }
        UiNode::Section {
            title,
            subtitle,
            children,
        } => {
            out.push(title.clone());
            if let Some(s) = subtitle {
                out.push(s.clone());
            }
            for c in children {
                collect_text(c, out);
            }
        }
        UiNode::Heading { text, .. } | UiNode::Text { text, .. } => out.push(text.clone()),
        UiNode::Markdown { content } => out.push(content.clone()),
        UiNode::Badge { label, .. } | UiNode::Button { label, .. } => out.push(label.clone()),
        UiNode::KeyValue { label, value, .. } => {
            out.push(label.clone());
            out.push(value.clone());
        }
        UiNode::Progress { label, .. } | UiNode::Donut { label, .. } => {
            if let Some(l) = label {
                out.push(l.clone());
            }
        }
        UiNode::EmptyState {
            title, subtitle, ..
        } => {
            out.push(title.clone());
            if let Some(s) = subtitle {
                out.push(s.clone());
            }
        }
        UiNode::SegmentedTabs { options, .. } | UiNode::Select { options, .. } => {
            for o in options {
                out.push(o.label.clone());
            }
        }
        UiNode::ListItem {
            title,
            subtitle,
            badge,
            trailing,
            ..
        } => {
            out.push(title.clone());
            if let Some(s) = subtitle {
                out.push(s.clone());
            }
            if let Some(b) = badge {
                out.push(b.clone());
            }
            if let Some(tr) = trailing {
                out.push(tr.clone());
            }
        }
        UiNode::Divider
        | UiNode::Spacer { .. }
        | UiNode::Svg { .. }
        | UiNode::IconButton { .. }
        | UiNode::Input { .. }
        | UiNode::TextArea { .. }
        | UiNode::Checkbox { .. }
        | UiNode::Switch { .. } => {}
    }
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

fn find_segmented_tabs_handler(node: &UiNode, key_match: &str) -> Option<HandlerId> {
    match node {
        UiNode::SegmentedTabs {
            key, on_change, ..
        } if key.as_deref() == Some(key_match) => *on_change,
        UiNode::VStack { children, .. }
        | UiNode::HStack { children, .. }
        | UiNode::Grid { children, .. }
        | UiNode::Card { children, .. }
        | UiNode::Section { children, .. } => children
            .iter()
            .find_map(|c| find_segmented_tabs_handler(c, key_match)),
        UiNode::Scroll {
            child, children, ..
        } => child
            .as_deref()
            .and_then(|c| find_segmented_tabs_handler(c, key_match))
            .or_else(|| {
                children
                    .iter()
                    .find_map(|c| find_segmented_tabs_handler(c, key_match))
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

#[test]
fn workspace_plugin_fixture_loads_renders_syncs_and_hooks_in_quickjs() -> Result<()> {
    let src_dir = fixture_plugin_dir();
    let loaded = LoadedManifest::load_from_dir(&src_dir)
        .context("Workspace fixture manifest, dist/index.js, and icons/workspace.svg must load cleanly")?;
    assert_eq!(loaded.manifest.id, "com.fern.test-workspace");
    assert_eq!(loaded.manifest.min_fern_version.as_deref(), Some("0.4.0"));
    assert!(
        loaded.sidebar_icons.contains_key("workspace"),
        "sanitized SVG icon for sidebar view 'workspace' must be loaded"
    );
    assert_eq!(loaded.manifest.contributions.commands.len(), 2);
    assert_eq!(loaded.manifest.contributions.search_providers.len(), 1);
    assert_eq!(loaded.manifest.settings.len(), 5);

    let tmp = tempfile::tempdir()?;
    let plugins_dir = tmp.path().join("plugins");
    let plugin_id = "com.fern.test-workspace";
    let installed_dir = plugins_dir.join(plugin_id);
    copy_runtime_plugin_files(&src_dir, &installed_dir)?;

    let db_path = tmp.path().join("tasks.db");
    let store = Store::open(&db_path)?;
    let vault_path = tmp.path().join("plugin-secrets.vault");
    let key_path = tmp.path().join("plugin-secrets.key");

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
    })?;

    mgr.approve_permissions(plugin_id)?;
    mgr.set_plugin_enabled(plugin_id, true)?;

    // 1. Mount unauthenticated view -> shows onboarding card cleanly.
    let unauth_tree = mgr.mount_view(plugin_id, "workspace")?;
    let mut unauth_texts = Vec::new();
    collect_text(&unauth_tree.root, &mut unauth_texts);
    assert!(
        unauth_texts
            .iter()
            .any(|t| t.contains("Connect Your Workspace Account")),
        "expected onboarding card when unauthenticated, got: {unauth_texts:?}"
    );

    // 2. Seed cached workspace data and configure secret token in vault.
    let seeded_cache = json!({
        "issues": [{
            "key": "issue:atabits/fern#101",
            "repo": "atabits/fern",
            "number": 101,
            "title": "Build Workspace plugin host tests",
            "body": "## Plan\n\n- [ ] Add SegmentedTabs\n- [x] Use fern.meta",
            "labels": [
                { "name": "plugin" },
                { "name": "high priority" }
            ]
        }],
        "reviews": [{
            "key": "pr:atabits/fern#202",
            "repo": "atabits/fern",
            "number": 202,
            "title": "Add CI checks viewer",
            "body": "Reviews welcome!"
        }],
        "myPrs": [{
            "key": "pr:atabits/fern#205",
            "repo": "atabits/fern",
            "number": 205,
            "title": "Implement ETag caching",
            "body": "Uses If-None-Match",
            "draft": true
        }],
        "notifications": [{
            "key": "notif:thread-1",
            "repo": "atabits/fern",
            "reason": "review_requested",
            "unread": true,
            "subjectTitle": "Add CI checks viewer",
            "subjectNumber": 202
        }],
        "prDetails": {
            "pr:atabits/fern#202": {
                "headRef": "feat/ci",
                "baseRef": "main",
                "ci": {
                    "passed": 1,
                    "failed": 1,
                    "checks": [
                        { "name": "cargo-clippy", "state": "failing", "detail": "failure" },
                        { "name": "cargo-test", "state": "passing", "detail": "success" }
                    ]
                }
            }
        }
    });
    store.plugin_kv_set(plugin_id, "workspace_cache_v1", &seeded_cache.to_string())?;
    mgr.set_secret(plugin_id, "token", "tok_dummy_secret_value")?;
    mgr.reload_plugin(plugin_id)?;

    // 3. Mount authenticated view -> verify SegmentedTabs + Markdown + To Today action.
    let auth_tree = mgr.mount_view(plugin_id, "workspace")?;
    let mut texts = Vec::new();
    collect_text(&auth_tree.root, &mut texts);
    assert!(texts.iter().any(|t| t == "Assigned Issues (1)"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Review Requests (1)"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "My PRs (1)"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Notifications (1)"), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("## Plan") && t.contains("- [ ] Add SegmentedTabs")),
        "expected Markdown description in detail card"
    );

    // 4. Click "To Today" -> verifies real SQLite list, tags, checklist, due_date, and fern.meta.
    let to_today_hid = find_button_handler(&auth_tree.root, "To Today")
        .context("To Today button handler must exist")?;
    let after_today = mgr
        .dispatch_ui_event(plugin_id, UiEvent::click("workspace", to_today_hid))?
        .context("re-rendered view after clicking To Today")?;
    let mut after_today_texts = Vec::new();
    collect_text(&after_today.root, &mut after_today_texts);
    assert!(
        after_today_texts.iter().any(|t| t == "In Today"),
        "expected linked Today badge after clicking To Today, got: {after_today_texts:?}"
    );

    let tasks = store.tasks()?;
    assert_eq!(tasks.len(), 1);
    let created_task = &tasks[0];
    assert_eq!(created_task.title, "#101 Build Workspace plugin host tests");
    assert_eq!(
        created_task.notes,
        "## Plan\n\n- [ ] Add SegmentedTabs\n- [x] Use fern.meta"
    );
    assert!(created_task.due_date.is_some());
    assert!(created_task.list_id.is_some());
    let mut sorted_tags = created_task.tags.clone();
    sorted_tags.sort();
    assert_eq!(sorted_tags, vec!["high-priority", "plugin"]);

    let checklist = store.checklist(created_task.id)?;
    assert_eq!(checklist.len(), 2);
    assert_eq!(checklist[0].title, "Add SegmentedTabs");
    assert!(!checklist[0].completed);
    assert_eq!(checklist[1].title, "Use fern.meta");
    assert!(checklist[1].completed);

    let meta_raw = store
        .plugin_meta_get(plugin_id, "task", &created_task.id.to_string(), "workspace")?
        .context("expected fern.meta linkage on created task")?;
    let meta_json: serde_json::Value = serde_json::from_str(&meta_raw)?;
    assert_eq!(meta_json["key"], "issue:atabits/fern#101");
    assert_eq!(meta_json["autoClose"], true);

    // 5. Switch to "Review Requests" tab and verify PR CI checks semantic Badge colors.
    let tabs_hid = find_segmented_tabs_handler(&after_today.root, "ws-workspace-tabs")
        .context("SegmentedTabs handler must exist")?;
    let reviews_tree = mgr
        .dispatch_ui_event(
            plugin_id,
            UiEvent::with_value("workspace", tabs_hid, "reviews"),
        )?
        .context("re-rendered view for reviews tab")?;
    let mut review_texts = Vec::new();
    collect_text(&reviews_tree.root, &mut review_texts);
    assert!(
        review_texts.iter().any(|t| t.contains("CI: 1 failed")),
        "expected PR CI failure badge, got: {review_texts:?}"
    );
    assert!(
        review_texts.iter().any(|t| t == "cargo-clippy"),
        "expected individual check run name, got: {review_texts:?}"
    );
    assert_eq!(
        find_badge_color(&reviews_tree.root, "CI: 1 failed"),
        Some(Some("error")),
        "failing PR CI summary badge must render with error color"
    );
    assert_eq!(
        find_badge_color(&reviews_tree.root, "failure"),
        Some(Some("error")),
        "failing check run badge must render with error color"
    );
    assert_eq!(
        find_badge_color(&reviews_tree.root, "success"),
        Some(Some("success")),
        "passing check run badge must render with success color"
    );

    // 5b. Switch to "My PRs" and "Notifications" tabs and verify all 4 tabs render cleanly.
    let tabs_hid_2 = find_segmented_tabs_handler(&reviews_tree.root, "ws-workspace-tabs")
        .context("SegmentedTabs handler on reviews tab")?;
    let prs_tree = mgr
        .dispatch_ui_event(plugin_id, UiEvent::with_value("workspace", tabs_hid_2, "prs"))?
        .context("re-rendered view for prs tab")?;
    let mut prs_texts = Vec::new();
    collect_text(&prs_tree.root, &mut prs_texts);
    assert!(
        prs_texts.iter().any(|t| t == "Implement ETag caching"),
        "expected My PRs item, got: {prs_texts:?}"
    );
    assert!(
        prs_texts.iter().any(|t| t == "Draft"),
        "expected Draft badge on draft PR, got: {prs_texts:?}"
    );

    let tabs_hid_3 = find_segmented_tabs_handler(&prs_tree.root, "ws-workspace-tabs")
        .context("SegmentedTabs handler on prs tab")?;
    let notif_tree = mgr
        .dispatch_ui_event(
            plugin_id,
            UiEvent::with_value("workspace", tabs_hid_3, "notifications"),
        )?
        .context("re-rendered view for notifications tab")?;
    let mut notif_texts = Vec::new();
    collect_text(&notif_tree.root, &mut notif_texts);
    assert!(
        notif_texts.iter().any(|t| t == "Add CI checks viewer"),
        "expected notification subject title, got: {notif_texts:?}"
    );
    assert!(
        notif_texts.iter().any(|t| t == "Mark Read"),
        "expected Mark Read button on notification detail, got: {notif_texts:?}"
    );

    // 6. Click "Comment" button -> verifies openModal emits OpenModal UI effect.
    while rx.try_recv().is_ok() {}
    let comment_hid = find_button_handler(&notif_tree.root, "Comment")
        .context("Comment button handler must exist")?;
    let _ = mgr.dispatch_ui_event(plugin_id, UiEvent::click("workspace", comment_hid))?;
    let mut modal_tree = None;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(HostUpdate::UiEffect(PluginUiEffect::OpenModal { title, tree, .. })) => {
                assert!(
                    title.contains("atabits/fern#202"),
                    "unexpected modal title: {title}"
                );
                modal_tree = Some(tree);
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }
    let modal_root =
        modal_tree.context("clicking Comment must open quick comment modal via openModal")?;

    // 6a. Typing in the modal TextArea must NOT re-emit OpenModal (prevents GPUI focus theft).
    while rx.try_recv().is_ok() {}
    let textarea_hid = find_textarea_on_change(&modal_root, "ws-quick-comment-textarea")
        .context("comment modal TextArea onChange handler must exist")?;
    let _ = mgr.dispatch_ui_event(
        plugin_id,
        UiEvent::with_value("__modal__", textarea_hid, "Looks great!"),
    )?;
    let mut extra_open_modal = false;
    let check_deadline = Instant::now() + Duration::from_millis(150);
    while Instant::now() < check_deadline {
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(HostUpdate::UiEffect(PluginUiEffect::OpenModal { .. })) => {
                extra_open_modal = true;
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }
    assert!(
        !extra_open_modal,
        "typing in CommentModal TextArea must not re-emit OpenModal (prevents GPUI focus theft)"
    );

    // 6b. `open_item` command rejects invalid URLs at the host boundary, allows 3 rapid
    // https:// calls, and catches the host rate-limit throw cleanly (4th call within 5s).
    let bad_scheme_res =
        mgr.run_command(plugin_id, "open_item", Some("javascript:alert(1)".into()))?;
    assert_eq!(bad_scheme_res, json!(false));
    let bad_ctrl_res = mgr.run_command(
        plugin_id,
        "open_item",
        Some("https://example.org/atabits/fern\n/x".into()),
    )?;
    assert_eq!(bad_ctrl_res, json!(false));
    let bad_uri_res = mgr.run_command(
        plugin_id,
        "open_item",
        Some("https://example.org/atabits/<x>".into()),
    )?;
    assert_eq!(bad_uri_res, json!(false));
    let overlong_url = format!("https://example.org/{}", "a".repeat(2100));
    let bad_len_res = mgr.run_command(plugin_id, "open_item", Some(overlong_url))?;
    assert_eq!(bad_len_res, json!(false));

    let valid_urls = [
        "https://example.org/atabits/fern/issues/1",
        "https://example.org/atabits/fern/issues/2?w=1#diff",
        "https://example.org/atabits/fern/issues/3",
    ];
    for (idx, url) in valid_urls.iter().enumerate() {
        let ok_res = mgr.run_command(plugin_id, "open_item", Some((*url).into()))?;
        assert_eq!(
            ok_res,
            json!(true),
            "call #{} ({url}) within openExternal rate limit should succeed",
            idx + 1
        );
    }
    // 4th rapid openExternal exceeds host limit (3 per 5s) -> caught cleanly by plugin.
    let rate_limited_res = mgr.run_command(
        plugin_id,
        "open_item",
        Some("https://example.org/atabits/fern/issues/101".into()),
    )?;
    assert_eq!(rate_limited_res, json!(false));
    let plugin_info = mgr
        .plugins()?
        .into_iter()
        .find(|p| p.manifest.id == plugin_id)
        .context("plugin must remain registered")?;
    assert_eq!(
        plugin_info.metrics.consecutive_errors, 0,
        "caught openExternal rate limit must not record plugin failure or trip circuit breaker"
    );

    // 7. Command Search provider `ws:` returns hits linked to the created Fern task,
    // and ignores single-character non-prefixed noise queries.
    let hits = mgr.search("ws:Workspace")?;
    assert!(
        hits.iter()
            .any(|h| h.task_id == Some(created_task.id) && h.title.contains("#101")),
        "expected search provider hit linked to Fern task, got: {hits:?}"
    );
    let single_char_hits = mgr.search("a")?;
    assert!(
        single_char_hits.is_empty(),
        "1-char non-prefixed global search should not flood hits, got: {single_char_hits:?}"
    );

    // 8. `beforeTaskComplete` hook prompts confirmation for linked task and cancels on decline.
    while rx.try_recv().is_ok() {}
    let mgr_for_hook = mgr.clone();
    let task_payload = json!({
        "id": created_task.id.to_string(),
        "title": created_task.title,
        "completed": false
    });
    let hook_thread = thread::spawn(move || mgr_for_hook.run_before_task_complete(task_payload));

    let mut confirm_req_id = None;
    let confirm_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < confirm_deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(HostUpdate::UiEffect(PluginUiEffect::Confirm {
                request_id,
                title,
                ..
            })) => {
                assert_eq!(title, "Close Linked Item?");
                confirm_req_id = Some(request_id);
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }
    let req_id = confirm_req_id.context("beforeTaskComplete must emit Confirm dialog")?;
    mgr.resolve_prompt(req_id, PromptReplyValue::Confirm(false))?;
    let decision = hook_thread.join().expect("hook thread panicked")?;
    assert!(
        matches!(decision, HookDecision::Cancel(_)),
        "declining confirm dialog must cancel completion, got: {decision:?}"
    );

    // 9. `beforeTaskComplete` allows unrelated tasks immediately without prompting.
    let unrelated = store.add_task("Buy groceries")?;
    let unrelated_decision = mgr.run_before_task_complete(json!({
        "id": unrelated.id.to_string(),
        "title": unrelated.title,
        "completed": false
    }))?;
    assert_eq!(unrelated_decision, HookDecision::Allow);

    mgr.shutdown();
    Ok(())
}
