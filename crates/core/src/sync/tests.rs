use super::*;
use crate::model::View;

/// Sends everything `from` changed since `since` to `to`, as a server would relay it.
fn relay(from: &Store, since: i64, to: &Store) -> i64 {
    let (changes, position) = from.changes_since(since).unwrap();
    let sent: Vec<Change> = changes.iter().map(|c| Change::from_json(&c.to_json()).unwrap()).collect();
    to.apply_changes(&sent).unwrap();
    position
}

#[test]
fn two_devices_meet() -> Result<()> {
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;

    let list = laptop.create_list("Home")?;
    let task = laptop.add_task("Fix the shelf")?;
    laptop.set_list(task.id, Some(list.id))?;
    laptop.set_tags(task.id, &["diy".to_owned()])?;
    laptop.add_checklist_item(task.id, "Buy screws", None)?;
    let sent = relay(&laptop, 0, &phone);

    let on_phone = phone.task(task.id)?.unwrap();
    assert_eq!((on_phone.title.as_str(), on_phone.list_id), ("Fix the shelf", Some(list.id)));
    assert_eq!(on_phone.tags, ["diy"]);
    assert_eq!(phone.checklist(task.id)?.len(), 1);
    // What was applied is not logged on the phone, so it is not sent back.
    assert!(phone.changes_since(0)?.0.is_empty());

    // An edit on the phone reaches the laptop; a deletion too.
    phone.set_title(task.id, "Fix the kitchen shelf")?;
    relay(&phone, 0, &laptop);
    assert_eq!(laptop.task(task.id)?.unwrap().title, "Fix the kitchen shelf");
    laptop.purge_task(task.id)?;
    relay(&laptop, sent, &phone);
    assert!(phone.task(task.id)?.is_none());
    assert!(phone.tasks_in(&View::Inbox, chrono::Local::now().date_naive())?.is_empty());
    Ok(())
}

#[test]
fn empty_trash_keeps_live_subtasks_after_sync() -> Result<()> {
    check_live_subtasks_after_sync(|store, _| store.empty_trash())
}

#[test]
fn purge_trashed_parent_keeps_live_subtasks_after_sync() -> Result<()> {
    check_live_subtasks_after_sync(|store, parent| {
        let unrelated = store.add_task("Other trash")?;
        store.delete_task(unrelated.id)?;
        store.purge_task(parent)?;
        assert!(store.task(unrelated.id)?.unwrap().is_deleted());
        Ok(())
    })
}

fn check_live_subtasks_after_sync(purge: impl FnOnce(&Store, crate::Id) -> Result<()>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?.with_attachments_dir(dir.path());
    let parent = laptop.add_task("Parent")?;
    let known = laptop.add_subtask(parent.id, "Known child")?;
    let sent = relay(&laptop, 0, &phone);

    // The laptop trashes only the tasks it knows about while the phone is offline.
    let child = phone.add_subtask(parent.id, "New child")?;
    let nested = phone.add_subtask(child.id, "Still nested")?;
    let trashed = phone.add_subtask(child.id, "Trashed grandchild")?;
    phone.delete_task(trashed.id)?;
    let grandchild = phone.add_subtask(known.id, "New grandchild")?;
    phone.set_tags(child.id, &["keep".into()])?;
    let item = phone.add_checklist_item(child.id, "Step", None)?;
    let source = dir.path().join("plan.txt");
    std::fs::write(&source, "plan")?;
    let file = phone.add_attachment(child.id, &source, dir.path())?;
    phone.mark_files_synced(&[file.storage_name()])?;
    phone.plugin_meta_set("p1", "task", &child.id.to_string(), "k", "keep")?;

    laptop.delete_task(parent.id)?;
    relay(&laptop, sent, &phone);
    let before = relay(&phone, 0, &laptop);
    assert!(phone.task(parent.id)?.unwrap().is_deleted());
    assert_eq!(phone.task(child.id)?.unwrap().parent_id, Some(parent.id));

    purge(&phone, parent.id)?;
    let (changes, _) = phone.changes_since(before)?;
    for id in [child.id, grandchild.id] {
        let key = id.to_string();
        let row = changes
            .iter()
            .find(|c| c.entity == "tasks" && c.key == key)
            .and_then(|c| c.row.as_ref())
            .expect("detaching a live child must sync an update");
        assert!(row["parent_id"].is_null());
        assert!(row["deleted_at"].is_null());
    }
    laptop.apply_changes(&changes)?;
    for store in [&phone, &laptop] {
        for id in [parent.id, known.id, trashed.id] {
            assert!(store.task(id)?.is_none());
        }
        for id in [child.id, grandchild.id] {
            let task = store.task(id)?.unwrap();
            assert!(!task.is_deleted());
            assert_eq!(task.parent_id, None);
        }
        assert_eq!(store.task(nested.id)?.unwrap().parent_id, Some(child.id));
        assert_eq!(store.task(child.id)?.unwrap().tags, ["keep"]);
        assert_eq!(store.checklist(child.id)?, std::slice::from_ref(&item));
        assert_eq!(store.attachments(child.id)?, std::slice::from_ref(&file));
    }
    assert_eq!(std::fs::read_to_string(file.path(dir.path()))?, "plan");
    assert_eq!(phone.files_to_sync(dir.path())?, (vec![], vec![]));
    assert_eq!(phone.plugin_meta_get("p1", "task", &child.id.to_string(), "k")?.as_deref(), Some("keep"));
    Ok(())
}

#[test]
fn the_later_change_wins() -> Result<()> {
    let a = Store::open_in_memory()?;
    let b = Store::open_in_memory()?;
    let task = a.add_task("Draft")?;
    relay(&a, 0, &b);
    let start = b.sync_position()?;

    // Both edit; b's edit is newer, so a's older change does not overwrite it.
    let (mut older, _) = a.changes_since(0)?;
    a.set_title(task.id, "From a")?;
    b.set_title(task.id, "From b")?;
    older = older.into_iter().map(|mut c| { c.at = 1; c }).collect();
    b.apply_changes(&older)?;
    assert_eq!(b.task(task.id)?.unwrap().title, "From b");

    relay(&b, start, &a);
    assert_eq!(a.task(task.id)?.unwrap().title, "From b");
    Ok(())
}

#[test]
fn sync_settings_and_requests() -> Result<()> {
    let store = Store::open_in_memory()?;
    assert_eq!(store.sync_config()?, None);
    let config = SyncConfig {
        server: " https://fern.example.org ".into(),
        token: "t0ken".into(),
        ..Default::default()
    };
    assert!(config.is_configured());
    store.set_sync_config(&config)?;
    assert_eq!(store.sync_config()?.unwrap().server, "https://fern.example.org");
    let device = store.sync_device()?;
    assert_eq!(store.sync_device()?, device, "the device id stays");

    store.add_task("Water the plants")?;
    assert!(store.has_unsent_changes()?);
    let request = store.sync_request()?;
    assert_eq!(request.body["protocol"], SYNC_PROTOCOL_VERSION);
    assert_eq!(request.body["device"], device.as_str());
    assert_eq!(request.body["changes"].as_array().unwrap().len(), 1);

    // The server answers with nothing new: the change counts as sent.
    store.finish_sync(&request, &serde_json::json!({ "changes": [], "position": 7 }))?;
    assert!(!store.has_unsent_changes()?);
    assert_eq!(store.sync_request()?.body["since"], 7);
    assert!(store.finish_sync(&request, &serde_json::json!({ "oops": true })).is_err());

    // Another server starts over.
    store.set_sync_config(&SyncConfig {
        server: "https://other.example.org".into(),
        token: "x".into(),
        ..Default::default()
    })?;
    assert!(store.has_unsent_changes()?);
    Ok(())
}

#[test]
fn the_log_keeps_one_entry_per_row() -> Result<()> {
    let store = Store::open_in_memory()?;
    let task = store.add_task("Draft")?;
    for i in 0..20 {
        store.set_title(task.id, &format!("Draft {i}"))?;
    }
    let entries = |store: &Store| -> i64 { store.conn.query_row("SELECT COUNT(*) FROM sync_log", [], |r| r.get(0)).unwrap() };
    assert!(entries(&store) > 20);
    let (before, _) = store.changes_since(0)?;
    store.compact_sync_log()?;
    assert_eq!(entries(&store), 1);
    // What a sync sends is the same.
    let (after, position) = store.changes_since(0)?;
    assert_eq!(after, before);
    assert_eq!(position, store.sync_position()?);
    Ok(())
}

#[test]
fn attachments_and_their_files() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("fern-sync-files-{}", uuid::Uuid::now_v7()));
    let (laptop_dir, phone_dir) = (dir.join("laptop"), dir.join("phone"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("plan.txt"), "plan")?;
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let task = laptop.add_task("Trip")?;
    let attachment = laptop.add_attachment(task.id, &dir.join("plan.txt"), &laptop_dir)?;
    let file = attachment.path(&laptop_dir).file_name().unwrap().to_string_lossy().into_owned();

    // The laptop has a file to send; once sent, nothing.
    assert_eq!(laptop.files_to_sync(&laptop_dir)?, (vec![file.clone()], vec![]));
    laptop.mark_files_synced(std::slice::from_ref(&file))?;
    assert_eq!(laptop.files_to_sync(&laptop_dir)?, (vec![], vec![]));

    // The record reaches the phone, which then has a file to fetch.
    relay(&laptop, 0, &phone);
    assert_eq!(phone.attachments(task.id)?, [attachment]);
    assert_eq!(phone.files_to_sync(&phone_dir)?, (vec![], vec![file.clone()]));
    laptop.set_sync_config(&SyncConfig {
        server: "https://other.example.org".into(),
        token: "new".into(),
        ..Default::default()
    })?;
    assert_eq!(laptop.files_to_sync(&laptop_dir)?, (vec![file], vec![]));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn focus_timers_travel() -> Result<()> {
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let mut timer = crate::focus::FocusTimer::new("Reading");
    timer.icon = Some("📚".into());
    timer.minutes = 45;
    laptop.save_focus_timer(&timer)?;
    let sent = relay(&laptop, 0, &phone);
    assert_eq!(phone.focus_timers(false)?, [timer.clone()]);

    // Archived on the phone, then deleted on the laptop.
    phone.set_focus_timer_archived(timer.id, true)?;
    relay(&phone, 0, &laptop);
    assert!(laptop.focus_timers(false)?.is_empty() && laptop.focus_timers(true)?.len() == 1);
    laptop.delete_focus_timer(timer.id)?;
    relay(&laptop, sent, &phone);
    assert!(phone.focus_timers(true)?.is_empty());
    Ok(())
}

#[test]
fn matrix_rules_travel() -> Result<()> {
    use crate::matrix::QuadrantRule;
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let rule = QuadrantRule { name: "Do now".into(), ..QuadrantRule::defaults()[0].clone() };
    laptop.save_matrix_rule(0, Some(&rule))?;
    let sent = relay(&laptop, 0, &phone);
    assert_eq!(phone.matrix_rules()?[0], rule);
    // "Restore" on the laptop brings the default back on the phone too.
    laptop.save_matrix_rule(0, None)?;
    relay(&laptop, sent, &phone);
    assert_eq!(phone.matrix_rules()?[0], QuadrantRule::defaults()[0]);
    Ok(())
}

#[test]
fn renamed_tags_travel() -> Result<()> {
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let task = laptop.add_task("Run")?;
    laptop.set_tags(task.id, &["health".to_owned()])?;
    let sent = relay(&laptop, 0, &phone);
    laptop.update_tag("health", "fitness", None, None)?;
    relay(&laptop, sent, &phone);
    let names: Vec<String> = phone.tags()?.into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["fitness"], "the old name goes on the phone too");
    assert_eq!(phone.task(task.id)?.unwrap().tags, ["fitness"]);
    Ok(())
}

#[test]
fn list_folders_travel() -> Result<()> {
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let work = laptop.add_list_folder("Work")?;
    let draft = crate::ListDraft { name: "Reports".into(), icon: Some("📊".into()), folder: Some(work.id), ..Default::default() };
    let reports = laptop.add_list(&draft)?;
    let sent = relay(&laptop, 0, &phone);
    assert_eq!(phone.list_folders()?, std::slice::from_ref(&work));
    assert_eq!(phone.lists()?[0], reports);
    // Ungrouping on the laptop takes the folder away on the phone and keeps the list.
    laptop.ungroup_list_folder(work.id)?;
    relay(&laptop, sent, &phone);
    assert!(phone.list_folders()?.is_empty());
    assert_eq!(phone.lists()?[0].folder, None);
    Ok(())
}

#[test]
fn countdown_pictures_travel() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("fern-sync-pictures-{}", uuid::Uuid::now_v7()));
    let (laptop_dir, phone_dir) = (dir.join("laptop"), dir.join("phone"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("photo.jpg"), "jpeg")?;
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let wedding = laptop.add_countdown("Wedding", chrono::NaiveDate::from_ymd_opt(2024, 8, 27).unwrap(), crate::CountdownKind::Anniversary)?;
    let file = laptop.set_countdown_background(wedding.id, Some(&dir.join("photo.jpg")), &laptop_dir)?.unwrap();
    assert_eq!(laptop.files_to_sync(&laptop_dir)?, (vec![file.clone()], vec![]));
    laptop.mark_files_synced(std::slice::from_ref(&file))?;

    // The phone gets the countdown, then has its picture to fetch.
    relay(&laptop, 0, &phone);
    assert_eq!(phone.files_to_sync(&phone_dir)?, (vec![], vec![file.clone()]));

    // A new picture is a new file, so it is sent again.
    let newer = laptop.set_countdown_background(wedding.id, Some(&dir.join("photo.jpg")), &laptop_dir)?.unwrap();
    assert_ne!(newer, file);
    assert_eq!(laptop.files_to_sync(&laptop_dir)?.0, [newer]);
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn foreign_input_is_checked() {
    let store = Store::open_in_memory().unwrap();
    let unknown = Change { entity: "settings".into(), key: "theme".into(), at: 1, row: None };
    assert_eq!(store.apply_changes(&[unknown]).unwrap(), 0, "unknown/non-synced tables are safely skipped");
    let future = Change {
        entity: "plugin_kv".into(),
        key: "p1\x1fk".into(),
        at: 2,
        row: Some(Map::from_iter([("value".into(), Json::from("v"))])),
    };
    assert_eq!(store.apply_changes(&[future]).unwrap(), 0, "future synced entities are safely skipped");
    let mut row = Map::new();
    row.insert("id; DROP TABLE tasks".into(), Json::from("x"));
    row.insert("id".into(), Json::from("00000000-0000-0000-0000-000000000000"));
    row.insert("name".into(), Json::from("Odd"));
    row.insert("created_at".into(), Json::from(0));
    let odd = Change { entity: "lists".into(), key: "00000000-0000-0000-0000-000000000000".into(), at: 1, row: Some(row) };
    store.apply_changes(&[odd]).unwrap();
    assert_eq!(store.lists().unwrap().len(), 1, "odd column names are skipped");
    assert!(store.tasks().is_ok());
}

#[test]
fn stale_offline_edit_does_not_resurrect_over_newer_remote_edit() -> Result<()> {
    let a = Store::open_in_memory()?;
    let b = Store::open_in_memory()?;
    let c = Store::open_in_memory()?;

    let task = a.add_task("v1 from A")?;
    let key = task.id.to_string();
    // Normalize A's local edit timestamp to 1000.
    a.conn.execute("UPDATE sync_log SET at = 1000 WHERE entity = 'tasks' AND key = ?1", [&key])?;
    a.conn.execute("UPDATE sync_watermarks SET at = 1000 WHERE entity = 'tasks' AND key = ?1", [&key])?;

    // Relay initial task to B and C.
    relay(&a, 0, &b);
    relay(&a, 0, &c);

    // B edits at t=2000; A pulls B's newer edit.
    b.set_title(task.id, "v2 from B")?;
    let (mut b_changes, _) = b.changes_since(0)?;
    for ch in &mut b_changes {
        ch.at = 2000;
    }
    assert_eq!(a.apply_changes(&b_changes)?, 1);
    assert_eq!(a.task(task.id)?.unwrap().title, "v2 from B");
    // Applied remote edit must NOT be re-logged to sync_log.
    assert_eq!(a.changes_since(a.sync_position()?)?.0.len(), 0);

    // Offline device C delivers an older edit at t=1500 (newer than A's local t=1000, older than B's t=2000).
    c.set_title(task.id, "stale from C")?;
    let (mut c_changes, _) = c.changes_since(0)?;
    for ch in &mut c_changes {
        ch.at = 1500;
    }
    assert_eq!(a.apply_changes(&c_changes)?, 0);
    assert_eq!(a.task(task.id)?.unwrap().title, "v2 from B", "stale edit must not overwrite newer remote edit");

    // A genuinely newer edit at t=3000 still wins.
    for ch in &mut c_changes {
        ch.at = 3000;
    }
    assert_eq!(a.apply_changes(&c_changes)?, 1);
    assert_eq!(a.task(task.id)?.unwrap().title, "stale from C");
    Ok(())
}

#[test]
fn apply_changes_is_forward_compatible_with_future_columns_and_empty_rows() -> Result<()> {
    let store = Store::open_in_memory()?;
    let id = uuid::Uuid::now_v7().to_string();
    let mut row = Map::new();
    row.insert("id".into(), Json::from(id.clone()));
    row.insert("name".into(), Json::from("Future List"));
    row.insert("created_at".into(), Json::from(12345));
    row.insert("future_ai_priority_score".into(), Json::from(99));
    row.insert("another_v2_column".into(), Json::from("hello"));
    let future_change = Change { entity: "lists".into(), key: id, at: 500, row: Some(row) };

    // Empty row or row with only unknown columns is skipped cleanly without SQL errors.
    let empty_change = Change {
        entity: "lists".into(),
        key: uuid::Uuid::now_v7().to_string(),
        at: 500,
        row: Some(Map::new()),
    };
    let mut only_unknown = Map::new();
    only_unknown.insert("future_only".into(), Json::from(1));
    let unknown_only_change = Change {
        entity: "lists".into(),
        key: uuid::Uuid::now_v7().to_string(),
        at: 500,
        row: Some(only_unknown),
    };

    let applied = store.apply_changes(&[future_change, empty_change, unknown_only_change])?;
    assert_eq!(applied, 1);
    let lists = store.lists()?;
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].name, "Future List");
    Ok(())
}

#[test]
fn key_separator_in_tags_is_blocked_and_splitn_survives_legacy_rows() -> Result<()> {
    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;

    // Direct tag creation / rename rejects U+001F and other ASCII control chars.
    assert!(laptop.add_tag("bad\u{1f}tag", None, None).is_err());
    assert!(laptop.add_tag("bad\x07tag", None, None).is_err());
    laptop.add_tag("clean", None, None)?;
    assert!(laptop.update_tag("clean", "bad\u{1f}rename", None, None).is_err());

    // set_tags and quick_add strip ASCII control characters.
    let task = laptop.add_task("Tagged")?;
    laptop.set_tags(task.id, &["alpha\u{1f}beta".into(), "\u{1f}".into()])?;
    assert_eq!(laptop.task(task.id)?.unwrap().tags, ["alphabeta"]);
    let parsed = crate::parse_quick_add("Buy milk #gro\u{1f}ceries", chrono::NaiveDate::from_ymd_opt(2026, 10, 18).unwrap(), &[]);
    assert_eq!(parsed.tags, ["groceries"]);

    // Even if a pre-existing DB already holds a tag containing U+001F, splitn(keys.len()) keeps sync working.
    laptop.conn.execute("INSERT INTO tags (name, created_at) VALUES (?1, 1)", ["legacy\u{1f}tag"])?;
    laptop.conn.execute(
        "INSERT INTO task_tags (task_id, tag) VALUES (?1, ?2)",
        rusqlite::params![task.id.to_string(), "legacy\u{1f}tag"],
    )?;
    let (changes, _) = laptop.changes_since(0)?;
    assert!(changes.iter().any(|c| c.entity == "task_tags" && c.key.ends_with("legacy\u{1f}tag")));
    phone.apply_changes(&changes)?;
    assert!(phone.task(task.id)?.unwrap().tags.contains(&"legacy\u{1f}tag".to_owned()));
    Ok(())
}

#[test]
fn finish_sync_is_atomic_when_apply_fails() -> Result<()> {
    let store = Store::open_in_memory()?;
    let task = store.add_task("Local")?;
    let request = store.sync_request()?;
    let good_list_id = uuid::Uuid::now_v7().to_string();
    let bad_answer = serde_json::json!({
        "position": 42,
        "changes": [
            {
                "entity": "lists",
                "key": good_list_id,
                "at": 100,
                "row": { "id": good_list_id, "name": "Partial", "created_at": 100 }
            },
            {
                "entity": "task_tags",
                "key": "malformed_key_missing_separator",
                "at": 100,
                "row": null
            }
        ]
    });
    assert!(store.finish_sync(&request, &bad_answer).is_err());
    // Neither the partial list nor the cursors should be persisted.
    assert!(store.lists()?.is_empty());
    assert!(store.has_unsent_changes()?);
    assert_eq!(store.sync_request()?.body["since"], 0);
    assert!(store.task(task.id)?.is_some());
    Ok(())
}

#[test]
fn protocol_version_mismatch_is_rejected() -> Result<()> {
    let store = Store::open_in_memory()?;
    let request = store.sync_request()?;
    assert_eq!(request.body["protocol"], SYNC_PROTOCOL_VERSION);

    // Server reporting future protocol version is rejected with IncompatibleProtocol.
    let future_answer = serde_json::json!({
        "protocol": 99,
        "min_protocol": 5,
        "position": 1,
        "changes": []
    });
    let err = store.finish_sync(&request, &future_answer).unwrap_err();
    let incompat = err.downcast_ref::<IncompatibleProtocol>().expect("expected IncompatibleProtocol");
    assert_eq!(incompat.client, SYNC_PROTOCOL_VERSION);
    assert_eq!(incompat.server, 99);
    assert_eq!(incompat.min_server, 5);

    // Server reporting protocol 0 (below MIN_SYNC_PROTOCOL_VERSION) is rejected.
    let old_answer = serde_json::json!({
        "protocol": 0,
        "position": 1,
        "changes": []
    });
    assert!(store.finish_sync(&request, &old_answer).unwrap_err().is::<IncompatibleProtocol>());

    // Protocol v1 and v2 are both accepted.
    store.finish_sync(&request, &serde_json::json!({ "protocol": 1, "position": 1, "changes": [] }))?;
    store.finish_sync(&request, &serde_json::json!({ "protocol": 2, "position": 2, "changes": [] }))?;
    Ok(())
}

#[test]
fn e2ee_sync_between_two_stores_and_wrong_passphrase_rejected() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("fern-e2ee-sync-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("secret.txt"), "top secret file")?;

    let laptop = Store::open_in_memory()?;
    let phone = Store::open_in_memory()?;
    let intruder = Store::open_in_memory()?;
    let no_pass = Store::open_in_memory()?;

    let cfg_ok = SyncConfig {
        server: "https://sync.example.org".into(),
        token: "tok".into(),
        passphrase: "correct-vault-passphrase".into(),
    };
    let cfg_wrong = SyncConfig {
        passphrase: "wrong-vault-passphrase".into(),
        ..cfg_ok.clone()
    };
    laptop.set_sync_config(&cfg_ok)?;
    phone.set_sync_config(&cfg_ok)?;
    intruder.set_sync_config(&cfg_wrong)?;

    let task = laptop.add_task("Confidential meeting")?;
    laptop.set_notes(task.id, "Bring encrypted ledger")?;
    let att = laptop.add_attachment(task.id, &dir.join("secret.txt"), &dir.join("laptop"))?;
    let stored_name = att.path(&dir.join("laptop")).file_name().unwrap().to_string_lossy().into_owned();

    let req = laptop.sync_request()?;
    let wire_changes = req.body["changes"].as_array().unwrap();
    assert_eq!(wire_changes.len(), 2);

    // Verify every wire row is encrypted and does not leak plaintext title/notes.
    let wire_str = req.body.to_string();
    assert!(!wire_str.contains("Confidential meeting"));
    assert!(!wire_str.contains("Bring encrypted ledger"));

    // Verify task_attachments change carries plaintext file_key outside encrypted row.
    let att_change = wire_changes.iter().find(|c| c["entity"] == "task_attachments").unwrap();
    assert_eq!(att_change["file_key"], file_key(&stored_name));
    assert!(e2ee::is_encrypted_row(att_change["row"].as_object().unwrap()));

    let server_answer = serde_json::json!({
        "protocol": SYNC_PROTOCOL_VERSION,
        "position": 10,
        "changes": wire_changes,
    });

    // Device without passphrase gets PassphraseRequired.
    let no_pass_req = no_pass.sync_request()?;
    let err = no_pass.finish_sync(&no_pass_req, &server_answer).unwrap_err();
    assert_eq!(err.downcast_ref::<E2eeError>(), Some(&E2eeError::PassphraseRequired));

    // Device with wrong passphrase gets WrongPassphrase.
    let intruder_req = intruder.sync_request()?;
    let err = intruder.finish_sync(&intruder_req, &server_answer).unwrap_err();
    assert_eq!(err.downcast_ref::<E2eeError>(), Some(&E2eeError::WrongPassphrase));

    // Device with matching passphrase decrypts cleanly.
    let phone_req = phone.sync_request()?;
    let outcome = phone.finish_sync_detailed(&phone_req, &server_answer)?;
    assert_eq!(outcome.applied, 2);
    assert_eq!(outcome.conflicts_preserved, 0);
    let synced_task = phone.task(task.id)?.unwrap();
    assert_eq!(synced_task.title, "Confidential meeting");
    assert_eq!(synced_task.notes, "Bring encrypted ledger");
    assert_eq!(phone.attachments(task.id)?, [att]);

    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}

#[test]
fn offline_concurrent_note_edit_preserves_both_and_converges() -> Result<()> {
    let a = Store::open_in_memory()?;
    let b = Store::open_in_memory()?;

    // Initial task synced to both devices.
    let task = a.add_task("Architecture RFC")?;
    a.set_notes(task.id, "Initial outline")?;
    let req_a0 = a.sync_request()?;
    let initial_changes = req_a0.body["changes"].clone();
    a.finish_sync(&req_a0, &serde_json::json!({ "position": 1, "changes": [] }))?;
    let req_b0 = b.sync_request()?;
    b.finish_sync(&req_b0, &serde_json::json!({ "position": 1, "changes": initial_changes }))?;

    // Both devices go offline and edit the same task's notes concurrently.
    a.set_notes(task.id, "Offline notes from device A")?;
    a.conn.execute(
        "UPDATE sync_log SET at = 1000 WHERE entity = 'tasks' AND key = ?1",
        [task.id.to_string()],
    )?;
    a.conn.execute(
        "UPDATE sync_watermarks SET at = 1000 WHERE entity = 'tasks' AND key = ?1",
        [task.id.to_string()],
    )?;

    b.set_notes(task.id, "Offline notes from device B")?;
    b.conn.execute(
        "UPDATE sync_log SET at = 2000 WHERE entity = 'tasks' AND key = ?1",
        [task.id.to_string()],
    )?;
    b.conn.execute(
        "UPDATE sync_watermarks SET at = 2000 WHERE entity = 'tasks' AND key = ?1",
        [task.id.to_string()],
    )?;

    // Device B syncs first; server records B's version (at=2000).
    let req_b1 = b.sync_request()?;
    let b_wire_changes = req_b1.body["changes"].clone();
    b.finish_sync(&req_b1, &serde_json::json!({ "position": 2, "changes": [] }))?;

    // Device A comes online and syncs; B's version wins LWW (2000 > 1000),
    // but A preserves its own offline notes in a conflict section and re-logs the task.
    let req_a1 = a.sync_request()?;
    let outcome_a = a.finish_sync_detailed(
        &req_a1,
        &serde_json::json!({ "position": 2, "changes": b_wire_changes }),
    )?;
    assert_eq!(outcome_a.applied, 1);
    assert_eq!(outcome_a.conflicts_preserved, 1);

    let merged_on_a = a.task(task.id)?.unwrap().notes;
    assert!(merged_on_a.contains("Offline notes from device B"));
    assert!(merged_on_a.contains("Offline notes from device A"));
    assert!(merged_on_a.contains("Sync conflict ("));
    assert!(a.has_unsent_changes()?, "merged note must be queued to sync back");

    // Next sync: A pushes the merged note, B pulls it, and both converge with zero conflicts.
    let req_a2 = a.sync_request()?;
    let merged_wire_changes = req_a2.body["changes"].clone();
    a.finish_sync(&req_a2, &serde_json::json!({ "position": 3, "changes": [] }))?;
    assert!(!a.has_unsent_changes()?);

    let req_b2 = b.sync_request()?;
    let outcome_b = b.finish_sync_detailed(
        &req_b2,
        &serde_json::json!({ "position": 3, "changes": merged_wire_changes }),
    )?;
    assert_eq!(outcome_b.applied, 1);
    assert_eq!(outcome_b.conflicts_preserved, 0);
    assert_eq!(b.task(task.id)?.unwrap().notes, merged_on_a);
    assert!(!b.has_unsent_changes()?);
    Ok(())
}

#[test]
fn horizon_sync_and_legacy_client_preservation() -> Result<()> {
    use crate::horizon::Horizon;

    let a = Store::open_in_memory()?;
    let b = Store::open_in_memory()?;

    let w48 = Horizon::Week { year: 2026, week: 48 };
    let m12 = Horizon::Month { year: 2026, month: 12 };

    // Device A creates a horizon task and syncs to Device B.
    let task = a.create_task(
        crate::model::TaskDraft {
            title: "Ship Horizons".into(),
            horizon: Some(w48),
            ..Default::default()
        },
        true,
    )?;
    let pos_a1 = relay(&a, 0, &b);
    assert_eq!(b.task(task.id)?.unwrap().horizon, Some(w48));

    // Device A updates horizon to Month and syncs.
    a.set_horizon(task.id, Some(m12))?;
    let pos_a2 = relay(&a, pos_a1, &b);
    assert_eq!(b.task(task.id)?.unwrap().horizon, Some(m12));

    // Simulated older client sends a newer row WITHOUT the `horizon` column key.
    // Local `horizon` on Device B must NOT be erased!
    let (changes, _) = b.changes_since(0)?;
    let mut legacy_row = changes
        .into_iter()
        .find(|c| c.entity == "tasks" && c.key == task.id.to_string())
        .and_then(|c| c.row)
        .unwrap_or_else(|| {
            // Grab directly from A's last change if B had no local log entries.
            a.changes_since(0)
                .unwrap()
                .0
                .into_iter()
                .find(|c| c.entity == "tasks" && c.key == task.id.to_string())
                .unwrap()
                .row
                .unwrap()
        });
    assert!(legacy_row.remove("horizon").is_some(), "new client row must contain horizon");
    legacy_row.insert("title".into(), Json::from("Ship Horizons (edited on legacy client)"));
    let future_at = chrono::Utc::now().timestamp_millis() + 60_000;
    let legacy_change = Change {
        entity: "tasks".into(),
        key: task.id.to_string(),
        at: future_at,
        row: Some(legacy_row),
    };
    assert_eq!(b.apply_changes(&[legacy_change])?, 1);
    let after_legacy = b.task(task.id)?.unwrap();
    assert_eq!(after_legacy.title, "Ship Horizons (edited on legacy client)");
    assert_eq!(
        after_legacy.horizon,
        Some(m12),
        "legacy client row omitting horizon must preserve local horizon"
    );

    // Device A explicitly clears horizon (`horizon: null`) at an even later timestamp -> clears on B.
    a.set_horizon(task.id, None)?;
    let clear_at = future_at + 60_000;
    a.conn.execute(
        "UPDATE sync_log SET at = ?2 WHERE entity = 'tasks' AND key = ?1",
        params![task.id.to_string(), clear_at],
    )?;
    relay(&a, pos_a2, &b);
    assert_eq!(b.task(task.id)?.unwrap().horizon, None);
    Ok(())
}

#[test]
fn e2ee_rejects_plaintext_downgrade_injection() -> Result<()> {
    let plain_sender = Store::open_in_memory()?;
    let e2ee_client = Store::open_in_memory()?;
    e2ee_client.set_sync_config(&SyncConfig {
        server: "https://sync.example.org".into(),
        token: "tok".into(),
        passphrase: "correct-vault-passphrase".into(),
    })?;

    let injected = plain_sender.add_task("Injected plaintext task")?;
    let plain_changes = plain_sender.sync_request()?.body["changes"].clone();
    let req = e2ee_client.sync_request()?;
    let server_answer = serde_json::json!({
        "protocol": SYNC_PROTOCOL_VERSION,
        "position": 5,
        "changes": plain_changes,
    });

    let err = e2ee_client.finish_sync(&req, &server_answer).unwrap_err();
    assert!(matches!(err.downcast_ref::<E2eeError>(), Some(E2eeError::Malformed(_))));
    assert!(e2ee_client.task(injected.id)?.is_none());
    assert_eq!(e2ee_client.sync_request()?.body["since"], 0);
    Ok(())
}

#[test]
fn clear_synced_user_data_wipes_entities_without_tombstones() -> Result<()> {
    let store = Store::open_in_memory()?;
    let list = store.create_list("Account A List")?;
    let task = store.add_task("Account A secret task")?;
    store.set_list(task.id, Some(list.id))?;
    assert!(store.has_unsent_changes()?);

    store.clear_synced_user_data()?;

    assert!(store.tasks()?.is_empty());
    assert!(store.lists()?.is_empty());
    // Must emit zero deletion tombstones so switching to Account B never deletes B's rows or uploads A's rows.
    assert!(!store.has_unsent_changes()?);
    assert!(store.changes_since(0)?.0.is_empty());
    Ok(())
}

#[test]
fn deadline_syncs_and_clears_across_stores() -> Result<()> {
    let a = Store::open_in_memory()?;
    let b = Store::open_in_memory()?;
    let dl = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();

    let task = a.add_task("Sync deadline")?;
    a.set_deadline(task.id, Some(dl))?;

    let (changes, pos) = a.changes_since(0)?;
    b.apply_changes(&changes)?;
    assert_eq!(b.task(task.id)?.unwrap().deadline, Some(dl));

    a.set_deadline(task.id, None)?;
    let (clear_changes, _) = a.changes_since(pos)?;
    b.apply_changes(&clear_changes)?;
    assert_eq!(b.task(task.id)?.unwrap().deadline, None);
    Ok(())
}

#[test]
fn project_parent_migration_and_legacy_sync_bridge_never_resurrect() -> Result<()> {
    // 1. Build a pre-migration database with a legacy folder and child list, then migrate to latest.
    let mut conn = rusqlite::Connection::open_in_memory()?;
    let before_parent = crate::store::version_before_migration("ALTER TABLE lists ADD COLUMN parent_id TEXT");
    crate::store::apply_migrations_up_to(&conn, before_parent)?;
    let folder_id = uuid::Uuid::now_v7();
    let folder_no_wm_id = uuid::Uuid::now_v7();
    let child_id = uuid::Uuid::now_v7();
    let root_id = uuid::Uuid::now_v7();
    conn.execute("INSERT INTO sync_applying VALUES (1)", [])?;
    conn.execute(
        "INSERT INTO list_folders (id, name, created_at, sort_order) VALUES (?1, 'Area', 1000, 0)",
        [folder_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO list_folders (id, name, created_at, sort_order) VALUES (?1, 'EmptyArea', 1005, 1)",
        [folder_no_wm_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO sync_watermarks (entity, key, at) VALUES ('list_folders', ?1, 1500)",
        [folder_id.to_string()],
    )?;
    conn.execute("DELETE FROM sync_applying", [])?;
    conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order, folder_id) VALUES (?1, 'RootFirst', 1001, 0, NULL)",
        [root_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order, folder_id) VALUES (?1, 'Child', 1002, 1, ?2)",
        params![child_id.to_string(), folder_id.to_string()],
    )?;
    // Upgrade by running remaining migration via Store::open_from_bytes.
    let bytes = conn.serialize(rusqlite::MAIN_DB)?.to_vec();
    let migrated = Store::open_from_bytes(&bytes)?;
    let lists = migrated.lists()?;
    let area = lists.iter().find(|l| l.id == folder_id).expect("folder projected into lists");
    let child = lists.iter().find(|l| l.id == child_id).unwrap();
    assert_eq!(area.parent_id, None);
    assert_eq!(child.parent_id, Some(folder_id));

    // Deterministic sync_log timestamps: uses folder watermark (1500) when present, else created_at (1005).
    let (changes, _) = migrated.changes_since(0)?;
    let area_change = changes
        .iter()
        .find(|c| c.entity == "lists" && c.key == folder_id.to_string())
        .expect("migrated folder must emit deterministic sync_log entry");
    assert_eq!(area_change.at, 1500);
    let empty_area_change = changes
        .iter()
        .find(|c| c.entity == "lists" && c.key == folder_no_wm_id.to_string())
        .expect("unwatermarked folder must fall back to created_at");
    assert_eq!(empty_area_change.at, 1005);

    // 2. Legacy client sending a `lists` update without `parent_id` preserves local `parent_id`,
    //    while a brand-new legacy list seeds `parent_id = folder_id`.
    let b = Store::open_in_memory()?;
    b.apply_changes(&changes)?;
    let new_parent = b.create_list("NewParent")?;
    b.set_list_parent(child_id, Some(new_parent.id))?;
    let mut legacy_update = serde_json::Map::new();
    legacy_update.insert("id".into(), Json::from(child_id.to_string()));
    legacy_update.insert("name".into(), Json::from("Child renamed on old client"));
    legacy_update.insert("folder_id".into(), Json::from(folder_id.to_string()));
    legacy_update.insert("created_at".into(), Json::from(1002));
    legacy_update.insert("sort_order".into(), Json::from(1));
    legacy_update.insert("kind".into(), Json::from("task"));
    legacy_update.insert("in_smart_lists".into(), Json::from(1));
    let future_at = chrono::Utc::now().timestamp_millis() + 60_000;
    b.apply_changes(&[Change {
        entity: "lists".into(),
        key: child_id.to_string(),
        at: future_at,
        row: Some(legacy_update),
    }])?;
    let child_after = b.lists()?.into_iter().find(|l| l.id == child_id).unwrap();
    assert_eq!(child_after.name, "Child renamed on old client");
    assert_eq!(child_after.parent_id, Some(new_parent.id), "must preserve local parent_id");

    // 3. Deleting a project locally and receiving an older/newer legacy `list_folders` row must NOT resurrect it.
    let del_target = b.create_list("DeleteMe")?;
    b.delete_list(del_target.id)?;
    let mut folder_row = serde_json::Map::new();
    folder_row.insert("id".into(), Json::from(del_target.id.to_string()));
    folder_row.insert("name".into(), Json::from("Ghost Folder"));
    folder_row.insert("created_at".into(), Json::from(500));
    folder_row.insert("sort_order".into(), Json::from(0));
    b.apply_changes(&[Change {
        entity: "list_folders".into(),
        key: del_target.id.to_string(),
        at: future_at + 10_000,
        row: Some(folder_row),
    }])?;
    assert!(
        b.lists()?.iter().all(|l| l.id != del_target.id),
        "legacy list_folders change must never resurrect a deleted project"
    );
    Ok(())
}

#[test]
fn concurrent_offline_indirect_project_cycle_renders_and_converges() -> Result<()> {
    let d1 = Store::open_in_memory()?;
    let d2 = Store::open_in_memory()?;

    let a = d1.create_list("Project A")?;
    let b = d1.create_list("Project B")?;
    let c = d1.create_list("Project C")?;
    let d_child = d1.create_list("Child of A")?;
    d1.set_list_parent(d_child.id, Some(a.id))?;
    let t_a = d1.add_task("Task in A")?;
    d1.set_list(t_a.id, Some(a.id))?;
    let t_b = d1.add_task("Task in B")?;
    d1.set_list(t_b.id, Some(b.id))?;
    let t_d = d1.add_task("Task in D")?;
    d1.set_list(t_d.id, Some(d_child.id))?;

    let pos_d1 = relay(&d1, 0, &d2);
    let pos_d2 = d2.sync_position()?;

    // Concurrent offline reparents creating an indirect 2-cycle: A -> B on d1, B -> A on d2.
    d1.set_list_parent(a.id, Some(b.id))?;
    d2.set_list_parent(b.id, Some(a.id))?;

    // Sync both ways: neither side rejects or drops rows.
    let pos_d1 = relay(&d1, pos_d1, &d2);
    let _pos_d2 = relay(&d2, pos_d2, &d1);

    let today = chrono::Local::now().date_naive();
    let expected_all: std::collections::HashSet<crate::Id> =
        [a.id, b.id, c.id, d_child.id].into_iter().collect();

    for (label, store) in [("d1", &d1), ("d2", &d2)] {
        let lists = store.lists()?;
        let by_id: std::collections::HashMap<crate::Id, Option<crate::Id>> =
            lists.iter().map(|l| (l.id, l.parent_id)).collect();
        assert_eq!(by_id.get(&a.id), Some(&Some(b.id)), "{label}: A points to B");
        assert_eq!(by_id.get(&b.id), Some(&Some(a.id)), "{label}: B points to A");
        assert_eq!(by_id.get(&d_child.id), Some(&Some(a.id)), "{label}: D stays under A");

        let tree = crate::ListTree::build(&lists);
        let flat = tree.flatten_active_with_depth(|_| true);
        assert_eq!(flat.len(), 4, "{label}: all projects must render once despite cycle");
        let flat_ids: std::collections::HashSet<crate::Id> =
            flat.iter().map(|(l, _)| l.id).collect();
        assert_eq!(flat_ids, expected_all, "{label}: no projects dropped");

        // All cycle-sensitive queries terminate cleanly with bounded results.
        assert!(tree.ancestors(a.id).len() <= 2);
        assert!(tree.breadcrumb_path(d_child.id).len() <= 2);
        assert!(tree.subtree_ids(a.id).contains(&a.id));
        assert!(tree.subtree_ids(a.id).contains(&b.id));
        assert!(tree.subtree_ids(a.id).contains(&d_child.id));
        assert_eq!(tree.depth(c.id), 0);

        let a_tasks = store.tasks_in(&View::List(a.id), today)?;
        assert_eq!(a_tasks.len(), 3, "{label}: subtree query returns A, B, and D tasks once");
        let progress = store.all_subtree_project_progress()?;
        assert_eq!(progress[&a.id].total, 3);
        assert_eq!(progress[&b.id].total, 3);
    }

    // Device 1 breaks the cycle by promoting A back to root; sync converges both sides deterministically.
    d1.set_list_parent(a.id, None)?;
    // Ensure a strictly newer timestamp even if the test runs inside the same millisecond.
    let bump = chrono::Utc::now().timestamp_millis() + 10_000;
    d1.conn.execute(
        "UPDATE sync_log SET at = ?2 WHERE entity = 'lists' AND key = ?1",
        params![a.id.to_string(), bump],
    )?;
    let pos_d1 = relay(&d1, pos_d1, &d2);

    let snapshot = |store: &Store| -> Result<Vec<(crate::Id, Option<crate::Id>, usize)>> {
        let lists = store.lists()?;
        let tree = crate::ListTree::build(&lists);
        Ok(tree
            .flatten_active_with_depth(|_| true)
            .into_iter()
            .map(|(l, depth)| (l.id, l.parent_id, depth))
            .collect())
    };
    let s1 = snapshot(&d1)?;
    let s2 = snapshot(&d2)?;
    assert_eq!(s1, s2, "both devices converge to identical acyclic hierarchy");
    assert_eq!(s1.len(), 4);
    assert!(s1.iter().any(|&(id, p, depth)| id == a.id && p.is_none() && depth == 0));
    assert!(s1.iter().any(|&(id, p, depth)| id == b.id && p == Some(a.id) && depth == 1));
    assert!(s1.iter().any(|&(id, p, depth)| id == d_child.id && p == Some(a.id) && depth == 1));
    assert!(s1.iter().any(|&(id, p, depth)| id == c.id && p.is_none() && depth == 0));

    // Reparenting A under C also converges cleanly across both sides.
    d1.set_list_parent(a.id, Some(c.id))?;
    d1.conn.execute(
        "UPDATE sync_log SET at = ?2 WHERE entity = 'lists' AND key = ?1",
        params![a.id.to_string(), bump + 10_000],
    )?;
    relay(&d1, pos_d1, &d2);
    let s1_next = snapshot(&d1)?;
    let s2_next = snapshot(&d2)?;
    assert_eq!(s1_next, s2_next);
    assert!(s1_next.iter().any(|&(id, p, depth)| id == a.id && p == Some(c.id) && depth == 1));
    assert!(s1_next.iter().any(|&(id, p, depth)| id == b.id && p == Some(a.id) && depth == 2));
    Ok(())
}

#[test]
fn superseded_task_notes_conflict_is_preserved_and_relogged() -> Result<()> {
    let store = Store::open_in_memory()?;
    let task = store.add_task("Draft spec")?;
    store.set_notes(task.id, "Local winning notes")?;
    let sent = store.sync_position()?;

    // Case 1: Plaintext superseded task with diverging notes and a future timestamp.
    let future_at = chrono::Utc::now().timestamp_millis() + 60_000;
    let mut row = serde_json::Map::new();
    row.insert("id".into(), serde_json::json!(task.id.to_string()));
    row.insert("notes".into(), serde_json::json!("Superseded remote notes"));
    let superseded = vec![Change {
        entity: "tasks".into(),
        key: task.id.to_string(),
        at: future_at,
        row: Some(row),
    }];

    let outcome = store.finish_paginated_sync_with_key(sent, 10, &[], &superseded, None)?;
    assert_eq!(outcome.conflicts_preserved, 1);
    let updated = store.task(task.id)?.unwrap();
    assert!(updated.notes.starts_with("Local winning notes"));
    assert!(updated.notes.contains("Sync conflict ("));
    assert!(updated.notes.contains("Superseded remote notes"));

    // Must be relogged after `sent` with `at >= future_at + 1` so the next push sends the merge.
    let (pending, _) = store.changes_since(sent)?;
    let relogged = pending
        .iter()
        .find(|c| c.entity == "tasks" && c.key == task.id.to_string())
        .expect("conflict merge must be queued for next sync");
    assert!(relogged.at > future_at);

    // Case 2: E2EE-encrypted superseded task with diverging notes also decrypts and preserves conflict.
    let key = crate::e2ee::E2eeKey::from_passphrase("test-passphrase-123")?;
    let task2 = store.add_task("Encrypted spec")?;
    store.set_notes(task2.id, "Local secret notes")?;
    let sent2 = store.sync_position()?;
    let mut plain_row = serde_json::Map::new();
    plain_row.insert("id".into(), serde_json::json!(task2.id.to_string()));
    plain_row.insert("notes".into(), serde_json::json!("Older remote secret notes"));
    let enc_row = key.encrypt_row("tasks", &task2.id.to_string(), &plain_row)?;
    let superseded_enc = vec![Change {
        entity: "tasks".into(),
        key: task2.id.to_string(),
        at: future_at + 100,
        row: Some(enc_row),
    }];
    let outcome2 = store.finish_paginated_sync_with_key(sent2, 20, &[], &superseded_enc, Some(&key))?;
    assert_eq!(outcome2.conflicts_preserved, 1);
    let updated2 = store.task(task2.id)?.unwrap();
    assert!(updated2.notes.contains("Local secret notes"));
    assert!(updated2.notes.contains("Older remote secret notes"));

    // Case 3: Substring notes do not create a duplicate conflict.
    let sent3 = store.sync_position()?;
    let mut sub_row = serde_json::Map::new();
    sub_row.insert("id".into(), serde_json::json!(task2.id.to_string()));
    sub_row.insert("notes".into(), serde_json::json!("Older remote secret notes"));
    let enc_sub = key.encrypt_row("tasks", &task2.id.to_string(), &sub_row)?;
    let outcome3 = store.finish_paginated_sync_with_key(
        sent3,
        30,
        &[],
        &[Change {
            entity: "tasks".into(),
            key: task2.id.to_string(),
            at: future_at + 200,
            row: Some(enc_sub),
        }],
        Some(&key),
    )?;
    assert_eq!(outcome3.conflicts_preserved, 0);
    Ok(())
}

#[test]
fn legacy_list_with_folder_id_promotes_existing_list_folder_across_separate_syncs() -> Result<()> {
    let store = Store::open_in_memory()?;
    let folder_id = uuid::Uuid::now_v7();
    let list_id = uuid::Uuid::now_v7();
    let now = chrono::Utc::now().timestamp_millis();

    // Sync 1: legacy `list_folders` row arrives before any list references it.
    let mut folder_row = serde_json::Map::new();
    folder_row.insert("id".into(), serde_json::json!(folder_id.to_string()));
    folder_row.insert("name".into(), serde_json::json!("Work Folder"));
    folder_row.insert("created_at".into(), serde_json::json!(now));
    folder_row.insert("sort_order".into(), serde_json::json!(0));
    store.apply_changes(&[Change {
        entity: "list_folders".into(),
        key: folder_id.to_string(),
        at: now,
        row: Some(folder_row),
    }])?;
    assert!(
        store.lists()?.iter().all(|l| l.id != folder_id),
        "unreferenced folder is not promoted during sync 1"
    );

    // Sync 2: legacy `lists` row (no `parent_id`, only `folder_id`) arrives in a separate batch.
    let mut list_row = serde_json::Map::new();
    list_row.insert("id".into(), serde_json::json!(list_id.to_string()));
    list_row.insert("name".into(), serde_json::json!("Q4 Roadmap"));
    list_row.insert("created_at".into(), serde_json::json!(now + 1));
    list_row.insert("sort_order".into(), serde_json::json!(1));
    list_row.insert("folder_id".into(), serde_json::json!(folder_id.to_string()));
    list_row.insert("kind".into(), serde_json::json!("task"));
    list_row.insert("in_smart_lists".into(), serde_json::json!(1));
    store.apply_changes(&[Change {
        entity: "lists".into(),
        key: list_id.to_string(),
        at: now + 1,
        row: Some(list_row),
    }])?;

    let lists = store.lists()?;
    let promoted = lists.iter().find(|l| l.id == folder_id).expect("folder promoted into lists");
    assert_eq!(promoted.name, "Work Folder");
    assert_eq!(promoted.parent_id, None);
    let child = lists.iter().find(|l| l.id == list_id).expect("child list inserted");
    assert_eq!(child.parent_id, Some(folder_id));
    Ok(())
}

#[test]
fn changes_since_skips_unknown_sync_log_entities_and_advances_position() -> Result<()> {
    let store = Store::open_in_memory()?;
    let task = store.add_task("Keep syncing")?;
    let before = store.sync_position()?;
    store.conn.execute(
        "INSERT INTO sync_log (entity, key, at) VALUES ('notes', 'legacy-note-1', 1000)",
        [],
    )?;
    let after = store.sync_position()?;
    assert!(after > before);

    let (changes, pos) = store.changes_since(0)?;
    assert_eq!(pos, after, "position must advance past skipped unknown entities");
    assert!(changes.iter().any(|c| c.entity == "tasks" && c.key == task.id.to_string()));
    assert!(changes.iter().all(|c| c.entity != "notes"));
    Ok(())
}

#[test]
fn apply_changes_reconciles_dangling_foreign_keys_instead_of_failing_787() -> Result<()> {
    let store = Store::open_in_memory()?;
    let now = chrono::Utc::now().timestamp_millis();
    let missing_list = uuid::Uuid::now_v7();
    let missing_parent = uuid::Uuid::now_v7();
    let missing_section = uuid::Uuid::now_v7();
    let missing_task = uuid::Uuid::now_v7();
    let live_task = uuid::Uuid::now_v7();
    let orphan_section = uuid::Uuid::now_v7();
    let orphan_check = uuid::Uuid::now_v7();
    let focus_id = uuid::Uuid::now_v7();

    let mut task_row = serde_json::Map::new();
    task_row.insert("id".into(), serde_json::json!(live_task.to_string()));
    task_row.insert("title".into(), serde_json::json!("Surviving task"));
    task_row.insert("created_at".into(), serde_json::json!(now));
    task_row.insert("modified_at".into(), serde_json::json!(now));
    task_row.insert("list_id".into(), serde_json::json!(missing_list.to_string()));
    task_row.insert("parent_id".into(), serde_json::json!(missing_parent.to_string()));
    task_row.insert("section_id".into(), serde_json::json!(missing_section.to_string()));

    let mut orphan_tag_row = serde_json::Map::new();
    orphan_tag_row.insert("task_id".into(), serde_json::json!(live_task.to_string()));
    orphan_tag_row.insert("tag".into(), serde_json::json!("deleted-tag"));

    let mut orphan_check_row = serde_json::Map::new();
    orphan_check_row.insert("id".into(), serde_json::json!(orphan_check.to_string()));
    orphan_check_row.insert("task_id".into(), serde_json::json!(missing_task.to_string()));
    orphan_check_row.insert("title".into(), serde_json::json!("Orphan checklist item"));
    orphan_check_row.insert("sort_order".into(), serde_json::json!(0));
    orphan_check_row.insert("created_at".into(), serde_json::json!(now));

    let mut orphan_section_row = serde_json::Map::new();
    orphan_section_row.insert("id".into(), serde_json::json!(orphan_section.to_string()));
    orphan_section_row.insert("list_id".into(), serde_json::json!(missing_list.to_string()));
    orphan_section_row.insert("name".into(), serde_json::json!("Orphan section"));
    orphan_section_row.insert("sort_order".into(), serde_json::json!(0));
    orphan_section_row.insert("created_at".into(), serde_json::json!(now));

    let mut focus_row = serde_json::Map::new();
    focus_row.insert("id".into(), serde_json::json!(focus_id.to_string()));
    focus_row.insert("task_id".into(), serde_json::json!(missing_task.to_string()));
    focus_row.insert("title".into(), serde_json::json!("Deleted task"));
    focus_row.insert("started_at".into(), serde_json::json!(now));
    focus_row.insert("ended_at".into(), serde_json::json!(now + 1_500_000));
    focus_row.insert("duration_secs".into(), serde_json::json!(1500));

    let changes = vec![
        Change { entity: "tasks".into(), key: live_task.to_string(), at: now, row: Some(task_row) },
        Change {
            entity: "task_tags".into(),
            key: format!("{live_task}\u{1f}deleted-tag"),
            at: now,
            row: Some(orphan_tag_row),
        },
        Change { entity: "checklist_items".into(), key: orphan_check.to_string(), at: now, row: Some(orphan_check_row) },
        Change { entity: "list_sections".into(), key: orphan_section.to_string(), at: now, row: Some(orphan_section_row) },
        Change { entity: "focus_sessions".into(), key: focus_id.to_string(), at: now, row: Some(focus_row) },
    ];

    let outcome = store.finish_paginated_sync_with_key(0, 42, &changes, &[], None)?;
    assert_eq!(outcome.applied, 5);
    assert_eq!(store.sync_seen_position()?, 42);

    // Surviving task was preserved with its dangling nullable FKs nulled out.
    let task = store.task(live_task)?.expect("task should survive FK reconciliation");
    assert_eq!(task.list_id, None);
    assert_eq!(task.parent_id, None);
    assert_eq!(task.section_id, None);
    assert!(task.tags.is_empty());

    // Focus session survived with its dangling task_id nulled out.
    let sessions = store.focus_sessions()?;
    let session = sessions.iter().find(|s| s.id == focus_id).expect("focus session preserved");
    assert_eq!(session.task_id, None);

    // Non-nullable cascade orphans were dropped cleanly.
    let orphan_check_count: i64 = store.conn.query_row(
        "SELECT COUNT(*) FROM checklist_items WHERE id = ?1",
        [orphan_check.to_string()],
        |r| r.get(0),
    )?;
    assert_eq!(orphan_check_count, 0);
    let orphan_section_count: i64 = store.conn.query_row(
        "SELECT COUNT(*) FROM list_sections WHERE id = ?1",
        [orphan_section.to_string()],
        |r| r.get(0),
    )?;
    assert_eq!(orphan_section_count, 0);
    Ok(())
}

#[test]
fn not_sectioned_cleanup_migration_is_sync_safe() -> Result<()> {
    // Build a pre-cleanup database that synced at t=1000 with two legacy placeholder sections
    // (one will be deleted cleanly, one was renamed on another device before this device synced).
    let mut conn = rusqlite::Connection::open_in_memory()?;
    let before_cleanup = crate::store::version_before_migration("kanban:section_color:");
    crate::store::apply_migrations_up_to(&conn, before_cleanup)?;

    let list_id = uuid::Uuid::now_v7();
    let placeholder_id = uuid::Uuid::now_v7();
    let renamed_placeholder_id = uuid::Uuid::now_v7();
    let task_id = uuid::Uuid::now_v7();

    conn.execute("INSERT INTO sync_applying VALUES (1)", [])?;
    conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'Projects', 1000, 0)",
        [list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Без раздела', 1000, 0)",
        params![placeholder_id.to_string(), list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Not Sectioned', 1000, 1)",
        params![renamed_placeholder_id.to_string(), list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO tasks (id, title, notes, list_id, section_id, created_at, sort_order) VALUES (?1, 'Stale local title', 'Local draft v1', ?2, ?3, 1000, -1000)",
        params![task_id.to_string(), list_id.to_string(), placeholder_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO sync_watermarks (entity, key, at) VALUES ('list_sections', ?1, 1500)",
        [placeholder_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO sync_watermarks (entity, key, at) VALUES ('list_sections', ?1, 1500)",
        [renamed_placeholder_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO sync_watermarks (entity, key, at) VALUES ('tasks', ?1, 1500)",
        [task_id.to_string()],
    )?;
    conn.execute("DELETE FROM sync_applying", [])?;

    let bytes = conn.serialize(rusqlite::MAIN_DB)?.to_vec();
    let migrated = Store::open_from_bytes(&bytes)?;

    // 1. Outbound sync_log must NOT contain the detached task (no NOW_MS LWW clobber),
    //    and must contain deterministic orig_at + 1 (1501) tombstones for the deleted placeholders.
    let (changes, _) = migrated.changes_since(0)?;
    assert!(
        changes.iter().all(|c| c.entity != "tasks"),
        "migration must not stamp detached tasks into sync_log: {changes:?}"
    );
    let placeholder_tombstone = changes
        .iter()
        .find(|c| c.entity == "list_sections" && c.key == placeholder_id.to_string())
        .expect("placeholder section tombstone must be logged");
    assert_eq!(placeholder_tombstone.row, None);
    assert_eq!(placeholder_tombstone.at, 1501);

    // 2. A newer remote edit to the task (at=2000 < NOW_MS) still pointing to the deleted
    //    placeholder section must NOT be overwritten; its edits apply and section_id reconciles to None.
    let mut remote_task = serde_json::Map::new();
    remote_task.insert("id".into(), Json::from(task_id.to_string()));
    remote_task.insert("title".into(), Json::from("Newer remote title"));
    remote_task.insert("notes".into(), Json::from("Remote final v2"));
    remote_task.insert("list_id".into(), Json::from(list_id.to_string()));
    remote_task.insert("section_id".into(), Json::from(placeholder_id.to_string()));
    remote_task.insert("created_at".into(), Json::from(1000));
    remote_task.insert("modified_at".into(), Json::from(2000));
    remote_task.insert("sort_order".into(), Json::from(-1000));

    // 3. A newer remote rename of the second placeholder section (at=2000 > 1501) must win over
    //    the deterministic tombstone and restore the renamed section.
    let mut remote_renamed_section = serde_json::Map::new();
    remote_renamed_section.insert("id".into(), Json::from(renamed_placeholder_id.to_string()));
    remote_renamed_section.insert("list_id".into(), Json::from(list_id.to_string()));
    remote_renamed_section.insert("name".into(), Json::from("Backlog"));
    remote_renamed_section.insert("created_at".into(), Json::from(1000));
    remote_renamed_section.insert("sort_order".into(), Json::from(1));

    let outcome = migrated.apply_changes_detailed(&[
        Change {
            entity: "tasks".into(),
            key: task_id.to_string(),
            at: 2000,
            row: Some(remote_task),
        },
        Change {
            entity: "list_sections".into(),
            key: renamed_placeholder_id.to_string(),
            at: 2000,
            row: Some(remote_renamed_section),
        },
    ])?;

    assert_eq!(
        outcome.conflicts_preserved, 0,
        "migration must not trigger spurious offline note conflict banners for untouched tasks"
    );
    let task = migrated.task(task_id)?.expect("task exists");
    assert_eq!(task.title, "Newer remote title", "newer remote edit must win over pre-sync migration");
    assert_eq!(task.notes, "Remote final v2", "newer remote notes must apply cleanly without conflict markers");
    assert_eq!(task.section_id, None, "dangling placeholder section_id must reconcile to None");

    let sections = migrated.list_sections(Some(list_id))?;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].id, renamed_placeholder_id);
    assert_eq!(sections[0].name, "Backlog", "remote rename must beat deterministic placeholder tombstone");

    // 4. Propagating the tombstone to another peer cleanly removes the placeholder and nulls task.section_id.
    let peer = Store::open_in_memory()?;
    peer.conn.execute("INSERT INTO sync_applying VALUES (1)", [])?;
    peer.conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'Projects', 1000, 0)",
        [list_id.to_string()],
    )?;
    peer.conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Без раздела', 1000, 0)",
        params![placeholder_id.to_string(), list_id.to_string()],
    )?;
    peer.conn.execute(
        "INSERT INTO tasks (id, title, list_id, section_id, created_at, sort_order) VALUES (?1, 'Peer task', ?2, ?3, 1000, -1000)",
        params![task_id.to_string(), list_id.to_string(), placeholder_id.to_string()],
    )?;
    peer.conn.execute(
        "INSERT INTO sync_watermarks (entity, key, at) VALUES ('list_sections', ?1, 1500)",
        [placeholder_id.to_string()],
    )?;
    peer.conn.execute("DELETE FROM sync_applying", [])?;

    peer.apply_changes(std::slice::from_ref(placeholder_tombstone))?;
    assert!(peer.list_sections(Some(list_id))?.is_empty());
    assert_eq!(peer.task(task_id)?.unwrap().section_id, None);
    Ok(())
}

#[test]
fn not_sectioned_cleanup_migration_handles_empty_sync_watermarks_after_cursor_reset() -> Result<()> {
    // Simulate a device where placeholder sections arrived via `apply_changes` (absent from
    // `sync_log`) and `reset_sync_cursors(true)` cleared `sync_watermarks` before upgrading.
    // On the server, `placeholder_id` had its `sort_order` updated at t=5000 (> created_at=1000).
    let mut conn = rusqlite::Connection::open_in_memory()?;
    let before_cleanup = crate::store::version_before_migration("kanban:section_color:");
    crate::store::apply_migrations_up_to(&conn, before_cleanup)?;

    let list_id = uuid::Uuid::now_v7();
    let other_list_id = uuid::Uuid::now_v7();
    let placeholder_id = uuid::Uuid::now_v7();
    let renamed_placeholder_id = uuid::Uuid::now_v7();
    let sibling_section_id = uuid::Uuid::now_v7();
    let task_id = uuid::Uuid::now_v7();

    conn.execute("INSERT INTO sync_applying VALUES (1)", [])?;
    conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'Projects', 1000, 0)",
        [list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'Other', 2000, 1)",
        [other_list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Not Sectioned', 1000, 0)",
        params![placeholder_id.to_string(), list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Без раздела', 1000, 1)",
        params![renamed_placeholder_id.to_string(), list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Doing', 3000, 2)",
        params![sibling_section_id.to_string(), list_id.to_string()],
    )?;
    conn.execute(
        "INSERT INTO tasks (id, title, list_id, section_id, created_at, modified_at, sort_order) VALUES (?1, 'Synced task', ?2, ?3, 1000, 4000, -1000)",
        params![task_id.to_string(), list_id.to_string(), placeholder_id.to_string()],
    )?;
    // Unrelated local change that survived `reset_sync_cursors(true)` in `sync_log`.
    conn.execute(
        "INSERT INTO sync_log (entity, key, at) VALUES ('lists', ?1, 5000)",
        [other_list_id.to_string()],
    )?;
    // `reset_sync_cursors(true)` clears `sync_watermarks` completely.
    conn.execute("DELETE FROM sync_watermarks", [])?;
    conn.execute("DELETE FROM sync_applying", [])?;

    let bytes = conn.serialize(rusqlite::MAIN_DB)?.to_vec();
    let migrated = Store::open_from_bytes(&bytes)?;

    let (changes, _) = migrated.changes_since(0)?;
    assert!(
        changes.iter().all(|c| c.entity != "tasks"),
        "migration must still not relog detached tasks: {changes:?}"
    );
    let placeholder_tombstone = changes
        .iter()
        .find(|c| c.entity == "list_sections" && c.key == placeholder_id.to_string())
        .expect("placeholder tombstone must be logged");
    assert_eq!(placeholder_tombstone.row, None);
    assert!(
        placeholder_tombstone.at >= 5001,
        "fallback tombstone must beat server sort_order update at 5000 (not fall back to created_at + 1 = 1001): got {}",
        placeholder_tombstone.at
    );

    // Server / peer holding `placeholder_id` with watermark 5000 accepts the tombstone and deletes it.
    let peer = Store::open_in_memory()?;
    peer.conn.execute("INSERT INTO sync_applying VALUES (1)", [])?;
    peer.conn.execute(
        "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'Projects', 1000, 0)",
        [list_id.to_string()],
    )?;
    peer.conn.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Not Sectioned', 1000, 2)",
        params![placeholder_id.to_string(), list_id.to_string()],
    )?;
    peer.conn.execute(
        "INSERT INTO tasks (id, title, list_id, section_id, created_at, sort_order) VALUES (?1, 'Synced task', ?2, ?3, 1000, -1000)",
        params![task_id.to_string(), list_id.to_string(), placeholder_id.to_string()],
    )?;
    peer.conn.execute(
        "INSERT INTO sync_watermarks (entity, key, at) VALUES ('list_sections', ?1, 5000)",
        [placeholder_id.to_string()],
    )?;
    peer.conn.execute("DELETE FROM sync_applying", [])?;

    peer.apply_changes(std::slice::from_ref(placeholder_tombstone))?;
    assert!(peer.list_sections(Some(list_id))?.is_empty());
    assert_eq!(peer.task(task_id)?.unwrap().section_id, None);

    // A genuinely newer remote rename (at=6000) still beats the fallback tombstone (LWW preserved).
    let mut remote_renamed = serde_json::Map::new();
    remote_renamed.insert("id".into(), Json::from(renamed_placeholder_id.to_string()));
    remote_renamed.insert("list_id".into(), Json::from(list_id.to_string()));
    remote_renamed.insert("name".into(), Json::from("Backlog"));
    remote_renamed.insert("created_at".into(), Json::from(1000));
    remote_renamed.insert("sort_order".into(), Json::from(1));
    migrated.apply_changes(&[Change {
        entity: "list_sections".into(),
        key: renamed_placeholder_id.to_string(),
        at: 6000,
        row: Some(remote_renamed),
    }])?;
    let sections = migrated.list_sections(Some(list_id))?;
    assert!(
        sections.iter().any(|s| s.id == renamed_placeholder_id && s.name == "Backlog"),
        "newer remote rename must still win over fallback tombstone: {sections:?}"
    );

    // Also verify read-only device case where both `sync_watermarks` and `sync_log` are empty:
    // fallback still rises to max historical `tasks.modified_at` / `list_sections.created_at` + 1.
    let mut conn_empty = rusqlite::Connection::open_in_memory()?;
    crate::store::apply_migrations_up_to(&conn_empty, before_cleanup)?;
    let ro_list = uuid::Uuid::now_v7();
    let ro_placeholder = uuid::Uuid::now_v7();
    let ro_task = uuid::Uuid::now_v7();
    conn_empty.execute("INSERT INTO sync_applying VALUES (1)", [])?;
    conn_empty.execute(
        "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'RO', 1000, 0)",
        [ro_list.to_string()],
    )?;
    conn_empty.execute(
        "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Not Sectioned', 1000, 0)",
        params![ro_placeholder.to_string(), ro_list.to_string()],
    )?;
    conn_empty.execute(
        "INSERT INTO tasks (id, title, list_id, section_id, created_at, modified_at, sort_order) VALUES (?1, 'Edited elsewhere', ?2, ?3, 1000, 4000, -1000)",
        params![ro_task.to_string(), ro_list.to_string(), ro_placeholder.to_string()],
    )?;
    conn_empty.execute("DELETE FROM sync_log", [])?;
    conn_empty.execute("DELETE FROM sync_watermarks", [])?;
    conn_empty.execute("DELETE FROM sync_applying", [])?;

    let ro_bytes = conn_empty.serialize(rusqlite::MAIN_DB)?.to_vec();
    let ro_migrated = Store::open_from_bytes(&ro_bytes)?;
    let (ro_changes, _) = ro_migrated.changes_since(0)?;
    let ro_tombstone = ro_changes
        .iter()
        .find(|c| c.entity == "list_sections" && c.key == ro_placeholder.to_string())
        .expect("read-only device placeholder tombstone must be logged");
    assert_eq!(ro_tombstone.row, None);
    assert_eq!(ro_tombstone.at, 4001);
    Ok(())
}

/// Reusable verification harness for SQLite migrations touching synced tables.
/// Checks: (1) clean `since=0` replay onto a fresh peer with zero FK violations,
/// (2) zero spurious note-conflict markers when a newer remote edit arrives for
/// an untouched task, and (3) clean behavior after `reset_sync_cursors(true)`.
fn assert_sync_migration_invariants(
    pre_migration_db: &mut rusqlite::Connection,
    untouched_task_id: uuid::Uuid,
    list_id: uuid::Uuid,
    remote_at: i64,
    expected_remote_notes: &str,
) -> Result<Store> {
    let bytes = pre_migration_db.serialize(rusqlite::MAIN_DB)?.to_vec();
    let mut migrated = Store::open_from_bytes(&bytes)?;

    let fk_violations: i64 = migrated
        .conn
        .prepare("PRAGMA foreign_key_check")?
        .query_map([], |_| Ok(()))?
        .count() as i64;
    assert_eq!(fk_violations, 0, "migrated DB must have zero foreign key violations");

    // 1. Outbound `since=0` slice must not stamp untouched tasks into sync_log
    //    and must replay cleanly onto a fresh peer without FK errors.
    let (changes, _) = migrated.changes_since(0)?;
    assert!(
        changes.iter().all(|c| !(c.entity == "tasks" && c.key == untouched_task_id.to_string())),
        "migration must not relog untouched task {untouched_task_id} into sync_log: {changes:?}"
    );
    let fresh_peer = Store::open_in_memory()?;
    let wire_changes: Vec<Change> = changes
        .iter()
        .map(|c| Change::from_json(&c.to_json()).expect("round-trip change JSON"))
        .collect();
    fresh_peer.apply_changes(&wire_changes)?;
    let peer_fk_violations: i64 = fresh_peer
        .conn
        .prepare("PRAGMA foreign_key_check")?
        .query_map([], |_| Ok(()))?
        .count() as i64;
    assert_eq!(
        peer_fk_violations, 0,
        "fresh peer after since=0 migration replay must have zero FK violations"
    );

    // 2. A newer remote notes update for the untouched task must apply cleanly
    //    without triggering a spurious note conflict marker.
    let mut remote_task = serde_json::Map::new();
    remote_task.insert("id".into(), Json::from(untouched_task_id.to_string()));
    remote_task.insert("title".into(), Json::from("Remote updated title"));
    remote_task.insert("notes".into(), Json::from(expected_remote_notes));
    remote_task.insert("list_id".into(), Json::from(list_id.to_string()));
    remote_task.insert("created_at".into(), Json::from(1000));
    remote_task.insert("modified_at".into(), Json::from(remote_at));
    remote_task.insert("sort_order".into(), Json::from(-1000));

    let outcome = migrated.apply_changes_detailed(&[Change {
        entity: "tasks".into(),
        key: untouched_task_id.to_string(),
        at: remote_at,
        row: Some(remote_task),
    }])?;
    assert_eq!(
        outcome.conflicts_preserved, 0,
        "migration must not cause spurious note conflicts on untouched tasks"
    );
    let updated = migrated
        .task(untouched_task_id)?
        .expect("untouched task must exist after remote update");
    assert_eq!(updated.notes, expected_remote_notes);

    // 3. Clearing watermarks via `reset_sync_cursors(true)` and reopening must
    //    preserve clean FK state and never re-introduce spurious conflicts.
    migrated.reset_sync_cursors(true)?;
    let reopened_bytes = migrated.conn.serialize(rusqlite::MAIN_DB)?.to_vec();
    let reopened = Store::open_from_bytes(&reopened_bytes)?;
    let reopened_fk_violations: i64 = reopened
        .conn
        .prepare("PRAGMA foreign_key_check")?
        .query_map([], |_| Ok(()))?
        .count() as i64;
    assert_eq!(
        reopened_fk_violations, 0,
        "reopened DB after reset_sync_cursors(true) must have zero FK violations"
    );

    Ok(reopened)
}

#[test]
fn sync_migration_invariants_hold_for_since_zero_cursor_reset_and_note_conflicts() -> Result<()> {
    let before_cleanup = crate::store::version_before_migration("kanban:section_color:");

    for clear_watermarks_before_upgrade in [false, true] {
        let mut conn = rusqlite::Connection::open_in_memory()?;
        crate::store::apply_migrations_up_to(&conn, before_cleanup)?;

        let list_id = uuid::Uuid::now_v7();
        let placeholder_id = uuid::Uuid::now_v7();
        let task_id = uuid::Uuid::now_v7();

        conn.execute("INSERT INTO sync_applying VALUES (1)", [])?;
        conn.execute(
            "INSERT INTO lists (id, name, created_at, sort_order) VALUES (?1, 'Projects', 1000, 0)",
            [list_id.to_string()],
        )?;
        conn.execute(
            "INSERT INTO list_sections (id, list_id, name, created_at, sort_order) VALUES (?1, ?2, 'Not Sectioned', 1000, 0)",
            params![placeholder_id.to_string(), list_id.to_string()],
        )?;
        conn.execute(
            "INSERT INTO tasks (id, title, notes, list_id, section_id, created_at, modified_at, sort_order) VALUES (?1, 'Local task', 'Local draft', ?2, ?3, 1000, 1500, -1000)",
            params![task_id.to_string(), list_id.to_string(), placeholder_id.to_string()],
        )?;
        if !clear_watermarks_before_upgrade {
            conn.execute(
                "INSERT INTO sync_watermarks (entity, key, at) VALUES ('list_sections', ?1, 1500)",
                [placeholder_id.to_string()],
            )?;
            conn.execute(
                "INSERT INTO sync_watermarks (entity, key, at) VALUES ('tasks', ?1, 1500)",
                [task_id.to_string()],
            )?;
        }
        conn.execute("DELETE FROM sync_applying", [])?;

        let reopened = assert_sync_migration_invariants(
            &mut conn,
            task_id,
            list_id,
            2500,
            "Remote final notes",
        )?;
        assert_eq!(reopened.task(task_id)?.unwrap().section_id, None);
    }

    Ok(())
}
