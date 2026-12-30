use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use chrono::{Duration, Local};
use fern_core::{Id, Kind, ListDraft, Store, TaskDraft};
use serde_json::Value;

fn run_cli(data_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fern-cli"))
        .env("FERN_DATA_DIR", data_dir)
        .args(args)
        .output()
        .expect("failed to execute fern-cli binary")
}

fn run_text(data_dir: &Path, args: &[&str]) -> String {
    let output = run_cli(data_dir, args);
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "args={args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn run_cli_stdin(data_dir: &Path, args: &[&str], stdin_bytes: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fern-cli"))
        .env("FERN_DATA_DIR", data_dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn fern-cli binary");
    child.stdin.take().unwrap().write_all(stdin_bytes).unwrap();
    child.wait_with_output().expect("failed to wait on fern-cli binary")
}

fn parse_json_stdout(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "expected success, got {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "expected clean stderr on success, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not valid JSON ({err}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

#[test]
fn read_commands_on_empty_dir_return_empty_json_without_creating_db() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["list", "--json"][..],
        &["today", "--json"][..],
        &["inbox", "--json"][..],
        &["search", "anything", "--json"][..],
    ] {
        let out = run_cli(dir.path(), args);
        let value = parse_json_stdout(&out);
        assert_eq!(value, serde_json::json!([]), "args={args:?}");
    }
    assert!(
        !dir.path().join("tasks.db").exists(),
        "read-only commands must not create an empty tasks.db"
    );
}

#[test]
fn discovery_leaves_empty_and_missing_profiles_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    for path in [dir.path(), missing.as_path()] {
        for command in ["lists", "tags"] {
            assert_eq!(run_text(path, &[command]), format!("No {command}.\n"));
            let json = parse_json_stdout(&run_cli(path, &[command, "--json"]));
            assert_eq!(json, serde_json::json!([]));
            assert!(!path.join("tasks.db").exists());
        }
    }
    assert!(!missing.exists());
}

#[test]
fn lists_show_project_paths_kinds_and_direct_counts_in_tree_order() {
    let dir = tempfile::tempdir().unwrap();
    let (work, home, launch, journal) = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let work = store.create_list("Work").unwrap().id;
        let home = store.create_list("Home").unwrap().id;
        let launch = store.create_list("Launch").unwrap().id;
        store.set_list_parent(launch, Some(work)).unwrap();
        let journal = store
            .add_list(&ListDraft {
                name: "Journal".into(),
                kind: Kind::Note,
                parent_id: Some(launch),
                ..Default::default()
            })
            .unwrap()
            .id;
        let task = store.add_task("Publish").unwrap();
        store.set_list(task.id, Some(launch)).unwrap();
        (work, home, launch, journal)
    };
    let note = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--list", "Work/Launch/Journal", "Entry", "--json"],
    ));
    let lists = parse_json_stdout(&run_cli(dir.path(), &["lists", "--json"]));
    assert_eq!(
        lists,
        serde_json::json!([
            {"id": work, "name": "Work", "path": "Work", "kind": "list", "parent_id": null,
             "archived": false, "open_count": 0, "total_count": 0},
            {"id": launch, "name": "Launch", "path": "Work/Launch", "kind": "list", "parent_id": work,
             "archived": false, "open_count": 1, "total_count": 1},
            {"id": journal, "name": "Journal", "path": "Work/Launch/Journal", "kind": "note_list",
             "parent_id": launch, "archived": false, "open_count": 0, "total_count": 1},
            {"id": home, "name": "Home", "path": "Home", "kind": "list", "parent_id": null,
             "archived": false, "open_count": 0, "total_count": 0}
        ])
    );
    assert_eq!(lists[2]["path"], note["list_name"]);

    let text = run_text(dir.path(), &["lists"]);
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[1].ends_with("  Work/Launch  list  1 open, 1 total"));
    assert!(lines[2].ends_with("  Work/Launch/Journal  note_list  0 open, 1 total"));
    for (line, list) in lines.iter().zip(lists.as_array().unwrap()) {
        let short_id = line.split_whitespace().next().unwrap();
        assert!(list["id"].as_str().unwrap().starts_with(short_id));
    }
}

#[test]
fn lists_hide_archived_branches_and_mark_inherited_archives() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let parent = store.create_list("Old").unwrap();
        let child = store.create_list("Subproject").unwrap();
        store.set_list_parent(child.id, Some(parent.id)).unwrap();
        let task = store.add_task("Review draft").unwrap();
        store.set_list(task.id, Some(child.id)).unwrap();
        store.set_tags(task.id, &["review".into()]).unwrap();
        store.set_list_archived(parent.id, true).unwrap();
        store.create_list("Current").unwrap();
        let inbox = store.add_task("Review invoice").unwrap();
        store.set_tags(inbox.id, &["review".into()]).unwrap();
    }
    let text = run_text(dir.path(), &["lists"]);
    assert_eq!(text.lines().count(), 1);
    assert!(text.contains("Current"));
    let visible = parse_json_stdout(&run_cli(dir.path(), &["lists", "--json"]));
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["path"], "Current");

    let all = parse_json_stdout(&run_cli(
        dir.path(),
        &["--json", "lists", "--include-archived"],
    ));
    assert_eq!(all.as_array().unwrap().len(), 3);
    assert_eq!(all[0]["path"], "Old");
    assert_eq!(all[0]["archived"], true);
    assert_eq!(all[1]["path"], "Old/Subproject");
    assert_eq!(all[1]["archived"], true);
    assert_eq!(all[1]["total_count"], 1);
    assert_eq!(all[2], visible[0]);
    let text = run_text(dir.path(), &["lists", "--include-archived"]);
    assert_eq!(text.lines().count(), 3);
    assert_eq!(text.matches("[archived]").count(), 2);

    let tags = parse_json_stdout(&run_cli(dir.path(), &["tags", "--json"]));
    assert_eq!(
        tags,
        serde_json::json!([{"name": "review", "open_count": 2, "total_count": 2}])
    );
}

#[test]
fn tags_in_use_and_lists_count_open_tasks_and_all_non_trashed_items() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let work = store.create_list("Work").unwrap();
        store.add_tag("unused", None, None).unwrap();
        let add = |title: &str, kind, tags: &[&str]| {
            store
                .create_task(
                    TaskDraft {
                        title: title.into(),
                        list_id: Some(work.id),
                        kind,
                        tags: tags.iter().map(|s| s.to_string()).collect(),
                        ..Default::default()
                    },
                    true,
                )
                .unwrap()
                .id
        };
        add("Open", Kind::Task, &["work"]);
        let started = add("Started", Kind::Task, &["Work"]);
        store.set_in_progress(started, true).unwrap();
        let done = add("Done", Kind::Task, &["work", "done"]);
        store.set_completed(done, true).unwrap();
        let skipped = add("Skipped", Kind::Task, &["work", "skipped"]);
        store.set_wont_do(skipped, true).unwrap();
        add("Reference", Kind::Note, &["work", "notes"]);
        let trashed = add("Trashed", Kind::Task, &["work", "removed"]);
        store.delete_task(trashed).unwrap();
    }

    let tags = parse_json_stdout(&run_cli(dir.path(), &["tags", "--json"]));
    assert_eq!(
        tags,
        serde_json::json!([
            {"name": "done", "open_count": 0, "total_count": 1},
            {"name": "notes", "open_count": 0, "total_count": 1},
            {"name": "skipped", "open_count": 0, "total_count": 1},
            {"name": "work", "open_count": 2, "total_count": 5}
        ])
    );
    assert_eq!(
        run_text(dir.path(), &["tags"]),
        "#done  0 open, 1 total\n#notes  0 open, 1 total\n\
         #skipped  0 open, 1 total\n#work  2 open, 5 total\n"
    );
    let lists = parse_json_stdout(&run_cli(dir.path(), &["lists", "--json"]));
    assert_eq!(lists[0]["open_count"], 2);
    assert_eq!(lists[0]["total_count"], 5);
}

#[test]
fn limit_keeps_the_first_matches_after_filtering() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let today = Local::now().date_naive();
        for title in ["Match A", "Match B", "Match C"] {
            store
                .create_task(
                    TaskDraft {
                        title: title.into(),
                        due_date: Some(today),
                        tags: vec!["keep".into()],
                        ..Default::default()
                    },
                    true,
                )
                .unwrap();
        }
        // First in the store, but excluded by each command's filters.
        store
            .create_task(
                TaskDraft {
                    title: "Match note".into(),
                    list_id: Some(store.create_list("Other").unwrap().id),
                    kind: Kind::Note,
                    ..Default::default()
                },
                true,
            )
            .unwrap();
    }
    for args in [
        &["list", "--tag", "keep", "--json"][..],
        &["search", "Match", "--kind", "task", "--json"],
        &["today", "--json"],
        &["inbox", "--json"],
    ] {
        let all = parse_json_stdout(&run_cli(dir.path(), args));
        let items = all.as_array().unwrap();
        assert_eq!(items.len(), 3, "args={args:?}");
        for limit in [1, 2, 5] {
            let value = limit.to_string();
            let mut limited = args.to_vec();
            limited.extend(["--limit", &value]);
            let result = parse_json_stdout(&run_cli(dir.path(), &limited));
            assert_eq!(
                result.as_array().unwrap(),
                &items[..limit.min(items.len())],
                "{limited:?}"
            );
        }
    }
}

#[test]
fn invalid_limits_are_json_usage_errors_for_all_task_queries() {
    let dir = tempfile::tempdir().unwrap();
    for args in [&["list"][..], &["search", "query"], &["today"], &["inbox"]] {
        for value in ["0", "-1", "bad"] {
            let mut invalid = args.to_vec();
            invalid.extend(["--limit", value, "--json"]);
            let out = run_cli(dir.path(), &invalid);
            assert_eq!(out.status.code(), Some(2), "{invalid:?}");
            let error = parse_json_error_stderr(&out);
            assert_eq!(error["json_schema"], 1);
            assert_eq!(error["error"]["code"], "usage", "{invalid:?}");
        }
    }
}

#[test]
fn add_list_today_inbox_search_done_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let today = Local::now().date_naive();
    let tomorrow = today + Duration::days(1);

    // Seed a Work list directly in the isolated DB to verify ^list and --list resolution.
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.create_list("Work").unwrap();
    }

    // 1. Quick-add parsing into Inbox.
    let out = run_cli(
        dir.path(),
        &["add", "Buy", "milk", "tomorrow", "at", "18:00", "#home", "!1", "--json"],
    );
    let milk = parse_json_stdout(&out);
    let milk_id = milk["id"].as_str().unwrap().to_owned();
    assert_eq!(milk["title"], "Buy milk");
    assert_eq!(milk["priority"], "high");
    assert_eq!(milk["due_date"], tomorrow.format("%Y-%m-%d").to_string());
    assert_eq!(milk["due_time"], "18:00");
    assert_eq!(milk["tags"], serde_json::json!(["home"]));
    assert!(milk["list_id"].is_null());

    // 2. Explicit flags overriding/setting Work list, due today, tag, and notes.
    let out = run_cli(
        dir.path(),
        &[
            "--json",
            "add",
            "--list",
            "Work",
            "--priority",
            "medium",
            "--due",
            "today",
            "--tag",
            "ops",
            "--notes",
            "Check deployment metrics",
            "Ship v0.4.3",
        ],
    );
    let ship = parse_json_stdout(&out);
    let ship_id = ship["id"].as_str().unwrap().to_owned();
    assert_eq!(ship["title"], "Ship v0.4.3");
    assert_eq!(ship["list_name"], "Work");
    assert_eq!(ship["priority"], "medium");
    assert_eq!(ship["due_date"], today.format("%Y-%m-%d").to_string());
    assert_eq!(ship["tags"], serde_json::json!(["ops"]));
    assert_eq!(ship["notes"], "Check deployment metrics");

    // 3. Literal mode (--no-parse) preserves tokens verbatim.
    let out = run_cli(
        dir.path(),
        &["add", "--no-parse", "--json", "Literal #raw !1 tomorrow"],
    );
    let literal = parse_json_stdout(&out);
    assert_eq!(literal["title"], "Literal #raw !1 tomorrow");
    assert_eq!(literal["tags"], serde_json::json!([]));
    assert!(literal["due_date"].is_null());

    // 4. today returns only tasks due today (or overdue), not tomorrow's task.
    let today_tasks = parse_json_stdout(&run_cli(dir.path(), &["today", "--json"]));
    let today_ids: Vec<&str> = today_tasks
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["id"].as_str())
        .collect();
    assert_eq!(today_ids, vec![ship_id.as_str()]);

    // 5. inbox returns only tasks without a list.
    let inbox_tasks = parse_json_stdout(&run_cli(dir.path(), &["inbox", "--json"]));
    let inbox_titles: Vec<&str> = inbox_tasks
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["title"].as_str())
        .collect();
    assert!(inbox_titles.contains(&"Buy milk"));
    assert!(inbox_titles.contains(&"Literal #raw !1 tomorrow"));
    assert!(!inbox_titles.contains(&"Ship v0.4.3"));

    // 6. list filters by list and tag.
    let work_tasks = parse_json_stdout(&run_cli(dir.path(), &["list", "--list", "Work", "--json"]));
    assert_eq!(work_tasks.as_array().unwrap().len(), 1);
    assert_eq!(work_tasks[0]["id"], ship_id);

    let tagged = parse_json_stdout(&run_cli(dir.path(), &["list", "--tag", "HOME", "--json"]));
    assert_eq!(tagged.as_array().unwrap().len(), 1);
    assert_eq!(tagged[0]["id"], milk_id);

    // 7. search matches title and notes.
    let by_notes = parse_json_stdout(&run_cli(dir.path(), &["search", "deployment", "metrics", "--json"]));
    assert_eq!(by_notes.as_array().unwrap().len(), 1);
    assert_eq!(by_notes[0]["id"], ship_id);

    // 8. Ambiguous short UUIDv7 prefix fails cleanly on stderr with empty stdout.
    let shared_prefix = &milk_id[..6];
    assert!(ship_id.starts_with(shared_prefix));
    let ambiguous = run_cli(dir.path(), &["done", shared_prefix, "--json"]);
    assert!(!ambiguous.status.success());
    assert!(ambiguous.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(stderr.contains("ambiguous"), "unexpected stderr: {stderr}");

    // 9. done with a unique short prefix completes the task; repeating done reports already_completed.
    let diff_idx = ship_id
        .bytes()
        .zip(milk_id.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(ship_id.len());
    let literal_id = literal["id"].as_str().unwrap();
    let diff_idx2 = ship_id
        .bytes()
        .zip(literal_id.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(ship_id.len());
    let unique_prefix_len = (diff_idx.max(diff_idx2) + 1).min(ship_id.len());
    let short_ship_prefix = &ship_id[..unique_prefix_len];
    assert!(short_ship_prefix.len() < ship_id.len(), "prefix must be shorter than full UUID");

    let done = parse_json_stdout(&run_cli(dir.path(), &["done", short_ship_prefix, "--json"]));
    assert_eq!(done["id"], ship_id);
    assert_eq!(done["completed"], true);
    assert_eq!(done["already_completed"], false);
    assert_eq!(done["repeated"], false);

    let done_again = parse_json_stdout(&run_cli(dir.path(), &["done", &ship_id, "--json"]));
    assert_eq!(done_again["already_completed"], true);

    let completed = parse_json_stdout(&run_cli(
        dir.path(),
        &["list", "--status", "completed", "--json"],
    ));
    assert_eq!(completed.as_array().unwrap().len(), 1);
    assert_eq!(completed[0]["id"], ship_id);

    // 10. Repeating task advances on done and emits completed_copy_id + next_due_date.
    let repeat_task = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "Daily standup today every day", "--json"],
    ));
    let repeat_id = repeat_task["id"].as_str().unwrap().to_owned();
    let repeat_done = parse_json_stdout(&run_cli(dir.path(), &["done", &repeat_id, "--json"]));
    assert_eq!(repeat_done["repeated"], true);
    assert!(repeat_done["completed_copy_id"].as_str().is_some());
    assert_eq!(
        repeat_done["next_due_date"],
        tomorrow.format("%Y-%m-%d").to_string()
    );

    // 11. Human-readable text output works cleanly without --json.
    let text_out = run_cli(dir.path(), &["inbox"]);
    assert!(text_out.status.success());
    let text = String::from_utf8_lossy(&text_out.stdout);
    assert!(text.contains("Buy milk"));
    assert!(text.contains("#home"));

    // 12. Unknown list fails cleanly on stderr with empty stdout; --version and --help work.
    let missing_list = run_cli(dir.path(), &["list", "--list", "DoesNotExist", "--json"]);
    assert!(!missing_list.status.success());
    assert!(missing_list.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing_list.stderr).contains("not found"));

    let version_out = run_cli(dir.path(), &["--version"]);
    assert!(version_out.status.success());
    assert!(String::from_utf8_lossy(&version_out.stdout).starts_with("fern-cli "));

    let version_json_out = run_cli(dir.path(), &["--version", "--json"]);
    let version_json = parse_json_stdout(&version_json_out);
    assert_eq!(version_json["name"], "fern-cli");
    assert_eq!(version_json["json_schema"], 1);
    assert!(
        version_json["version"].as_str().is_some_and(|v| !v.is_empty()),
        "expected non-empty version: {version_json}"
    );

    let help_out = run_cli(dir.path(), &["--help"]);
    assert!(help_out.status.success());
    assert!(String::from_utf8_lossy(&help_out.stdout).contains("COMMANDS:"));
}

#[test]
fn data_dir_flag_overrides_fern_data_dir_env() {
    let env_dir = tempfile::tempdir().unwrap();
    let flag_dir = tempfile::tempdir().unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_fern-cli"))
        .env("FERN_DATA_DIR", env_dir.path())
        .args([
            "--data-dir",
            flag_dir.path().to_str().unwrap(),
            "add",
            "--json",
            "Flag wins",
        ])
        .output()
        .unwrap();
    let added = parse_json_stdout(&out);
    assert_eq!(added["title"], "Flag wins");

    assert!(flag_dir.path().join("tasks.db").exists());
    assert!(!env_dir.path().join("tasks.db").exists());
}

#[cfg(unix)]
#[test]
fn unix_mutations_send_reload_signal_to_running_desktop_socket() {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let sock = fern_cli::ipc::socket_path(dir.path());
    if let Some(parent) = sock.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = std::thread::spawn(move || {
        let mut received = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let _ = stream.write_all(b"OK\n");
            received.push(line);
        }
        received
    });

    let add_out = Command::new(env!("CARGO_BIN_EXE_fern-cli"))
        .env("FERN_DATA_DIR", dir.path())
        .args(["add", "--json", "Trigger reload"])
        .output()
        .unwrap();
    let task = parse_json_stdout(&add_out);
    let task_id = task["id"].as_str().unwrap().to_owned();

    let done_out = Command::new(env!("CARGO_BIN_EXE_fern-cli"))
        .env("FERN_DATA_DIR", dir.path())
        .args(["done", "--json", &task_id])
        .output()
        .unwrap();
    let _ = parse_json_stdout(&done_out);

    let received = server.join().unwrap();
    assert_eq!(received, vec!["reload\n", "reload\n"]);
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn bare_daily_repeats_and_displayed_ids_work_after_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let mut ids = Vec::new();
    for title in ["Audit every day", "Аудит каждый день"] {
        let added = run_cli(dir.path(), &["add", title]);
        assert!(added.status.success());
        let line = String::from_utf8(added.stdout).unwrap();
        let id = line.split_whitespace().nth(3).unwrap();
        ids.push(fern_core::Id::parse_str(id).unwrap());
    }
    assert_ne!(ids[0], ids[1]);
    let limited = run_cli(dir.path(), &["list", "--limit", "1"]);
    let line = String::from_utf8(limited.stdout).unwrap();
    let shown = line.split_whitespace().nth(2).unwrap();
    let done = parse_json_stdout(&run_cli(dir.path(), &["done", shown, "--json"]));
    assert_eq!(done["repeated"], true);
    assert!(done["next_due_date"].is_string());
    let remaining = ids.iter().find(|id| id.to_string() != done["id"]).unwrap();
    let other = parse_json_stdout(&run_cli(dir.path(), &["done", &remaining.to_string(), "--json"]));
    assert_eq!(other["repeated"], true);
    let list = parse_json_stdout(&run_cli(dir.path(), &["list", "--json"]));
    assert_eq!(list.as_array().unwrap().len(), 2);
}

#[test]
fn missing_database_with_orphan_sidecars_is_never_recreated() {
    for suffix in ["-wal", "-shm", "-journal"] {
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join(format!("tasks.db{suffix}"));
        std::fs::write(&sidecar, b"recoverable data").unwrap();
        for args in [
            &["list", "--json"][..],
            &["lists", "--json"],
            &["tags", "--json"],
            &["add", "Do not overwrite"],
        ] {
            let out = run_cli(dir.path(), args);
            assert!(!out.status.success(), "unexpected success for {suffix} and {args:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains(suffix));
            assert!(!dir.path().join("tasks.db").exists());
            assert_eq!(std::fs::read(&sidecar).unwrap(), b"recoverable data");
        }
    }
}

#[test]
fn commands_wait_for_desktop_to_finish_profile_restores() {
    for marker in ["restore.db", "restore.in-progress.db", "attachments.restore-journal"] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("tasks.db");
        let id = Store::open(&db).unwrap().add_task("Original task").unwrap().id.to_string();
        let pending = dir.path().join(marker);
        if marker.ends_with(".db") {
            std::fs::copy(&db, &pending).unwrap();
        } else {
            std::fs::create_dir(&pending).unwrap();
        }
        let before = std::fs::read(&db).unwrap();
        for args in [
            &["add", "Would be lost"][..],
            &["done", id.as_str()],
            &["lists"],
            &["tags"],
        ] {
            let out = run_cli(dir.path(), args);
            assert!(!out.status.success(), "unexpected success for {marker} and {args:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains("restore"));
            assert_eq!(std::fs::read(&db).unwrap(), before);
            assert!(pending.exists());
        }
    }
}

#[test]
fn bogus_command_exits_with_usage_code() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_cli(dir.path(), &["bogus"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("error: unknown command"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn done_missing_task_exits_with_not_found_code() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.add_task("Only task").unwrap();
    }
    let out = run_cli(dir.path(), &["done", "ffffffff"]);
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("error: no task matching"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn done_ambiguous_prefix_exits_with_ambiguous_id_code() {
    let dir = tempfile::tempdir().unwrap();
    let first_id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let first = store.add_task("First task").unwrap();
        let _second = store.add_task("Second task").unwrap();
        first.id.to_string()
    };
    let prefix = &first_id[..6];
    let out = run_cli(dir.path(), &["done", prefix]);
    assert_eq!(out.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("ambiguous"), "unexpected stderr: {stderr}");
}

fn parse_json_error_stderr(output: &Output) -> Value {
    assert!(
        output.stdout.is_empty(),
        "expected empty stdout on error, got: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "expected one JSON line on stderr, got: {stderr}");
    assert!(stderr.ends_with('\n'), "JSON error line must end with newline");
    serde_json::from_str(lines[0])
        .unwrap_or_else(|err| panic!("stderr is not valid JSON ({err}): {stderr}"))
}

fn assert_json_error(dir: &Path, args: &[&str], exit: i32, code: &str) -> Value {
    let out = run_cli(dir, args);
    assert_eq!(
        out.status.code(),
        Some(exit),
        "args={args:?}, output={out:?}"
    );
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["json_schema"], 1);
    assert_eq!(value["error"]["code"], code, "args={args:?}");
    value
}

#[test]
fn bogus_command_with_json_emits_structured_usage_error() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_cli(dir.path(), &["bogus", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["json_schema"], 1);
    assert_eq!(value["error"]["code"], "usage");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(!message.contains("USAGE:"), "message must omit usage text: {message}");
    assert!(value["error"]["details"].is_null());
}

#[test]
fn done_missing_task_with_json_emits_structured_not_found_error() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.add_task("Only task").unwrap();
    }
    let out = run_cli(dir.path(), &["done", "ffffffff", "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["json_schema"], 1);
    assert_eq!(value["error"]["code"], "not_found");
    assert!(value["error"]["details"].is_null());
}

#[test]
fn done_ambiguous_prefix_with_json_emits_structured_ambiguous_error() {
    let dir = tempfile::tempdir().unwrap();
    let first_id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let first = store.add_task("First task").unwrap();
        let _second = store.add_task("Second task").unwrap();
        first.id.to_string()
    };
    let prefix = &first_id[..6];
    let out = run_cli(dir.path(), &["--json", "done", prefix]);
    assert_eq!(out.status.code(), Some(4));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["json_schema"], 1);
    assert_eq!(value["error"]["code"], "ambiguous_id");
    assert_eq!(value["error"]["details"]["prefix"], prefix);
    let candidates = value["error"]["details"]["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 2);
    for candidate in candidates {
        assert!(candidate["id"].is_string());
        assert!(candidate["title"].is_string());
        assert_eq!(candidate["kind"], "task");
    }
}

#[test]
fn kind_is_exposed_and_list_and_search_can_filter_by_kind() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.add_task("Regular task").unwrap();
        store
            .create_task(
                fern_core::TaskDraft {
                    title: "Body note".into(),
                    kind: fern_core::Kind::Note,
                    notes: "# Heading\nbody".into(),
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
    }

    let all = parse_json_stdout(&run_cli(dir.path(), &["list", "--json"]));
    let items = all.as_array().unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        assert!(item["kind"].is_string(), "missing kind: {item}");
    }

    let notes = parse_json_stdout(&run_cli(dir.path(), &["list", "--kind", "note", "--json"]));
    let notes = notes.as_array().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["kind"], "note");
    assert_eq!(notes[0]["notes"], "# Heading\nbody");

    let search_note =
        parse_json_stdout(&run_cli(dir.path(), &["search", "body", "--kind", "note", "--json"]));
    let search_note = search_note.as_array().unwrap();
    assert_eq!(search_note.len(), 1);
    assert_eq!(search_note[0]["kind"], "note");

    let search_task =
        parse_json_stdout(&run_cli(dir.path(), &["search", "body", "--kind", "task", "--json"]));
    assert_eq!(search_task, serde_json::json!([]));
}

#[test]
fn add_note_reads_markdown_body_from_file_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let body = "# Plan\n\n- [ ] step one\n- step two ✓\n\n```sh\necho hi\n```\n";
    let notes_file = dir.path().join("body.md");
    std::fs::write(&notes_file, body).unwrap();

    let out = run_cli(
        dir.path(),
        &[
            "add",
            "--kind",
            "note",
            "--no-parse",
            "--notes-file",
            notes_file.to_str().unwrap(),
            "--json",
            "Meeting #1",
        ],
    );
    let note = parse_json_stdout(&out);
    assert_eq!(note["kind"], "note");
    assert_eq!(note["title"], "Meeting #1");
    assert_eq!(note["notes"], body);
}

#[test]
fn add_note_reads_markdown_body_from_stdin_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let body = "# Plan\n\n- [ ] step one\n- step two ✓\n\n```sh\necho hi\n```\n";
    let out = run_cli_stdin(
        dir.path(),
        &["add", "--kind", "note", "--notes-file", "-", "--json", "From stdin"],
        body.as_bytes(),
    );
    let note = parse_json_stdout(&out);
    assert_eq!(note["kind"], "note");
    assert_eq!(note["title"], "From stdin");
    assert_eq!(note["notes"], body);
}

#[test]
fn add_to_note_list_defaults_to_note_unless_kind_overridden() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store
            .add_list(&ListDraft { name: "Journal".into(), kind: Kind::Note, ..Default::default() })
            .unwrap();
    }

    let entry = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--list", "Journal", "--json", "Entry"],
    ));
    assert_eq!(entry["kind"], "note");
    assert_eq!(entry["list_name"], "Journal");

    let todo = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--list", "Journal", "--kind", "task", "--json", "Todo"],
    ));
    assert_eq!(todo["kind"], "task");
    assert_eq!(todo["list_name"], "Journal");
}

#[test]
fn add_unreadable_notes_file_is_usage_error_and_does_not_create_db() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_cli(
        dir.path(),
        &["add", "--notes-file", "/nonexistent/file", "--json", "X"],
    );
    assert_eq!(out.status.code(), Some(2));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "usage");
    assert!(
        !dir.path().join("tasks.db").exists(),
        "usage error must not create tasks.db"
    );
}

#[test]
fn get_prints_note_json_in_full() {
    let dir = tempfile::tempdir().unwrap();
    let body = "# Title\n\nline 2\n";
    let added = run_cli_stdin(
        dir.path(),
        &["add", "--kind", "note", "--no-parse", "--notes-file", "-", "--json", "Spec"],
        body.as_bytes(),
    );
    let added = parse_json_stdout(&added);
    let id = added["id"].as_str().unwrap().to_owned();

    let note = parse_json_stdout(&run_cli(dir.path(), &["get", &id, "--json"]));
    assert_eq!(note["kind"], "note");
    assert_eq!(note["notes"], body);
    assert_eq!(note["title"], "Spec");
}

#[test]
fn get_prints_note_text_with_full_notes() {
    let dir = tempfile::tempdir().unwrap();
    let body = "# Title\n\nline 2\n";
    let added = run_cli_stdin(
        dir.path(),
        &["add", "--kind", "note", "--no-parse", "--notes-file", "-", "--json", "Spec"],
        body.as_bytes(),
    );
    let added = parse_json_stdout(&added);
    let id = added["id"].as_str().unwrap().to_owned();

    let out = run_cli(dir.path(), &["get", &id]);
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("Spec"), "unexpected stdout: {stdout}");
    assert!(stdout.contains("line 2"), "unexpected stdout: {stdout}");
    assert!(stdout.ends_with('\n') && !stdout.ends_with("\n\n"));
}

#[test]
fn get_missing_db_exits_not_found_without_creating_db() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_cli(dir.path(), &["get", "0190", "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "not_found");
    assert!(
        !dir.path().join("tasks.db").exists(),
        "get must not create tasks.db"
    );
}

#[test]
fn parent_id_is_present_in_every_task_summary() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| parse_json_stdout(&run_cli(dir.path(), args));
    let parent = run(&["add", "Project plan", "--due", "today", "--json"]);
    let parent_id = parent["id"].as_str().unwrap();
    assert_eq!(parent.get("parent_id"), Some(&Value::Null));
    let child = run(&[
        "add",
        "Project brief",
        "--parent",
        parent_id,
        "--due",
        "today",
        "--json",
    ]);
    let child_id = child["id"].as_str().unwrap();
    assert_eq!(child["parent_id"], parent_id);

    let root = run(&["get", parent_id, "--json"]);
    assert_eq!(root.get("parent_id"), Some(&Value::Null));
    assert_eq!(run(&["get", child_id, "--json"])["parent_id"], parent_id);
    for args in [
        &["list", "--json"][..],
        &["today", "--json"],
        &["inbox", "--json"],
        &["search", "Project", "--json"],
    ] {
        let items = run(args);
        let items = items.as_array().unwrap();
        assert_eq!(items.len(), 2, "args={args:?}");
        let root = items.iter().find(|task| task["id"] == parent_id).unwrap();
        let child = items.iter().find(|task| task["id"] == child_id).unwrap();
        assert_eq!(root.get("parent_id"), Some(&Value::Null), "args={args:?}");
        assert_eq!(child["parent_id"], parent_id, "args={args:?}");
    }
    let edited = run(&["update", child_id, "--priority", "high", "--json"]);
    assert_eq!(edited["parent_id"], parent_id);
    let done = run(&["done", child_id, "--json"]);
    assert_eq!(done["task"]["parent_id"], parent_id);
    let done = run(&["done", parent_id, "--json"]);
    assert_eq!(done["task"].get("parent_id"), Some(&Value::Null));
}

#[test]
fn add_parent_overrides_quick_add_and_default_lists_at_any_depth() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let work = store.create_list("Work").unwrap();
    let journal = store
        .add_list(&ListDraft {
            name: "Journal".into(),
            kind: Kind::Note,
            ..Default::default()
        })
        .unwrap();
    store
        .update_preferences(|prefs| prefs.default_list = Some(journal.id))
        .unwrap();
    let section = store.add_list_section(Some(work.id), "Review").unwrap();
    let parent = store.add_task("Project").unwrap();
    store.set_list(parent.id, Some(work.id)).unwrap();
    store.set_section(parent.id, Some(section.id)).unwrap();
    let parent_id = parent.id.to_string();
    let run = |args: &[&str]| parse_json_stdout(&run_cli(dir.path(), args));

    let child = run(&[
        "add",
        "Draft ^Journal #ops",
        "--parent",
        &parent_id,
        "--json",
    ]);
    assert_eq!(child["parent_id"], parent_id);
    assert_eq!(child["list_id"], work.id.to_string());
    assert_eq!(child["list_name"], "Work");
    assert_eq!(child["kind"], "task");
    assert_eq!(child["title"], "Draft");
    assert_eq!(child["tags"], serde_json::json!(["ops"]));

    let child_id = child["id"].as_str().unwrap();
    let prefix = child_id.replace('-', "").to_ascii_uppercase();
    let grandchild = run(&[
        "add",
        "Proofread",
        "--parent",
        &prefix[..24],
        "--list",
        "Work",
        "--json",
    ]);
    assert_eq!(grandchild["parent_id"], child_id);
    assert_eq!(grandchild["list_id"], child["list_id"]);
    for item in [&child, &grandchild] {
        let id = Id::parse_str(item["id"].as_str().unwrap()).unwrap();
        assert_eq!(
            store.task(id).unwrap().unwrap().section_id,
            Some(section.id)
        );
    }

    let inbox = store.add_task("Inbox parent").unwrap().id.to_string();
    let item = run(&["add", "Review", "--parent", &inbox, "--json"]);
    assert_eq!(item["parent_id"], inbox);
    assert!(item["list_id"].is_null());
    assert_eq!(item["kind"], "task");
}

#[test]
fn update_parent_moves_the_subtree_and_clear_preserves_its_placement() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let work = store.create_list("Work").unwrap();
    let section = store.add_list_section(Some(work.id), "Review").unwrap();
    let parent = store.add_task("Destination").unwrap();
    store.set_list(parent.id, Some(work.id)).unwrap();
    store.set_section(parent.id, Some(section.id)).unwrap();
    let sibling = store.add_subtask(parent.id, "Sibling").unwrap();
    let original = store.add_task("Original parent").unwrap();
    let branch = store.add_subtask(original.id, "Branch").unwrap();
    let leaf = store.add_subtask(branch.id, "Leaf").unwrap();
    let parent_id = parent.id.to_string();
    let id = branch.id.to_string();
    let run = |args: &[&str]| parse_json_stdout(&run_cli(dir.path(), args));

    let moved = run(&[
        "update",
        &id,
        "--parent",
        &parent_id[..28],
        "--title",
        "Moved",
        "--add-tag",
        "ops",
        "--json",
    ]);
    assert_eq!(moved["parent_id"], parent_id);
    assert_eq!(moved["list_id"], work.id.to_string());
    assert_eq!(moved["title"], "Moved");
    assert_eq!(moved["tags"], serde_json::json!(["ops"]));
    let before = store.subtasks_in_task_order(parent.id).unwrap();
    assert!(before.iter().any(|task| task.id == sibling.id));
    let unchanged = run(&[
        "update", &id, "--parent", &parent_id, "--list", "Work", "--json",
    ]);
    assert_eq!(unchanged, moved);
    assert_eq!(store.subtasks_in_task_order(parent.id).unwrap(), before);

    let detached = run(&["update", &id, "--clear-parent", "--json"]);
    assert_eq!(detached.get("parent_id"), Some(&Value::Null));
    assert_eq!(detached["list_id"], work.id.to_string());
    assert_eq!(run(&["update", &id, "--clear-parent", "--json"]), detached);
    let branch = store.task(branch.id).unwrap().unwrap();
    let leaf = store.task(leaf.id).unwrap().unwrap();
    assert_eq!(branch.parent_id, None);
    assert_eq!(leaf.parent_id, Some(branch.id));
    for task in [branch, leaf] {
        assert_eq!(task.list_id, Some(work.id));
        assert_eq!(task.section_id, Some(section.id));
    }
}

#[test]
fn attaching_to_a_closed_parent_closes_open_tasks_in_the_subtree() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let run = |args: &[&str]| parse_json_stdout(&run_cli(dir.path(), args));
    for status in ["completed", "wont_do"] {
        let parent = store.add_task("Closed parent").unwrap();
        let branch = store.add_task("Branch").unwrap();
        let leaf = store.add_subtask(branch.id, "Leaf").unwrap();
        let closed = store.add_subtask(branch.id, "Already closed").unwrap();
        if status == "completed" {
            store.set_completed(parent.id, true).unwrap();
            store.set_wont_do(closed.id, true).unwrap();
        } else {
            store.set_wont_do(parent.id, true).unwrap();
            store.set_completed(closed.id, true).unwrap();
        }
        let closed = store.task(closed.id).unwrap().unwrap();
        let parent = store.task(parent.id).unwrap().unwrap();
        let parent_id = parent.id.to_string();
        let added = run(&["add", "Child", "--parent", &parent_id, "--json"]);
        let moved = run(&[
            "update",
            &branch.id.to_string(),
            "--parent",
            &parent_id,
            "--json",
        ]);
        for item in [&added, &moved] {
            assert_eq!(item["parent_id"], parent_id);
            assert_eq!(item["status"], status);
        }
        let added_id = Id::parse_str(added["id"].as_str().unwrap()).unwrap();
        for id in [added_id, branch.id, leaf.id] {
            let task = store.task(id).unwrap().unwrap();
            assert_eq!(task.completed_at, parent.completed_at);
            assert_eq!(task.wont_do_at, parent.wont_do_at);
        }
        let preserved = store.task(closed.id).unwrap().unwrap();
        assert_eq!(preserved.completed_at, closed.completed_at);
        assert_eq!(preserved.wont_do_at, closed.wont_do_at);
    }
}

#[test]
fn parent_prefix_errors_are_structured_and_leave_tasks_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let id = store.add_task("Target").unwrap().id.to_string();
    let other = store.add_task("Other").unwrap().id.to_string();
    let shared = &id[..6];
    assert!(other.starts_with(shared));
    let before = store.tasks().unwrap();

    for (prefix, exit, code) in [
        ("", 2, "usage"),
        ("not-an-id", 2, "usage"),
        ("ffffffff", 3, "not_found"),
        (shared, 4, "ambiguous_id"),
    ] {
        for args in [
            &["add", "New", "--parent", prefix, "--json"][..],
            &[
                "update", &id, "--parent", prefix, "--title", "Changed", "--json",
            ],
        ] {
            let err = assert_json_error(dir.path(), args, exit, code);
            if code == "ambiguous_id" {
                let details = &err["error"]["details"];
                assert_eq!(details["prefix"], shared);
                assert_eq!(details["candidates"].as_array().unwrap().len(), 2);
            }
        }
    }
    assert_json_error(
        dir.path(),
        &[
            "update",
            &id,
            "--clear-parent",
            "--parent",
            &other,
            "--json",
        ],
        2,
        "usage",
    );
    assert_eq!(store.tasks().unwrap(), before);
}

#[test]
fn parent_prefix_prefers_live_tasks_and_reports_trash_only_matches() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let live = store.add_task("Live").unwrap().id.to_string();
    let trash = store.add_task("Removed").unwrap();
    store.delete_task(trash.id).unwrap();
    let trash = trash.id.to_string();
    let shared = &live[..6];
    assert!(trash.starts_with(shared));
    let before = store.tasks().unwrap();
    for prefix in [trash.as_str(), &trash[..28]] {
        for command in ["add", "update"] {
            let err = assert_json_error(
                dir.path(),
                &[command, &live, "--parent", prefix, "--json"],
                5,
                "conflict",
            );
            assert!(err["error"]["message"].as_str().unwrap().contains("Trash"));
        }
        assert_json_error(dir.path(), &["get", prefix, "--json"], 3, "not_found");
        assert_json_error(
            dir.path(),
            &["update", prefix, "--clear-parent", "--json"],
            3,
            "not_found",
        );
    }
    assert_eq!(store.tasks().unwrap(), before);
    let child = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "Child", "--parent", shared, "--json"],
    ));
    assert_eq!(child["parent_id"], live);
}

#[test]
fn invalid_parents_and_conflicting_lists_never_create_or_modify_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let work = store.create_list("Work").unwrap();
    let archive = store.create_list("Archive").unwrap();
    let archived = store.add_task("Archived parent").unwrap();
    store.set_list(archived.id, Some(archive.id)).unwrap();
    store.set_list_archived(archive.id, true).unwrap();
    let archived = archived.id.to_string();
    let note = store.add_task("Note").unwrap();
    store.set_kind(note.id, Kind::Note).unwrap();
    let note = note.id.to_string();
    let parent = store.add_task("Work parent").unwrap();
    store.set_list(parent.id, Some(work.id)).unwrap();
    let parent = parent.id.to_string();
    let id = store.add_task("Inbox target").unwrap().id.to_string();
    let before = store.tasks().unwrap();
    let position = store.sync_position().unwrap();

    for (flags, problem) in [
        (&["--parent", note.as_str()][..], "note"),
        (&["--parent", &archived], "archived"),
        (&["--parent", &parent, "--kind", "note"], "note"),
        (&["--parent", &parent, "--list", "inbox"], "--list"),
        (&["--parent", &id, "--list", "Work"], "--list"),
    ] {
        for mut args in [
            vec!["add", "Rejected", "--tag", "new", "--json"],
            vec![
                "update",
                &id,
                "--title",
                "Changed",
                "--add-tag",
                "new",
                "--json",
            ],
        ] {
            args.extend_from_slice(flags);
            let err = assert_json_error(dir.path(), &args, 5, "conflict");
            let message = err["error"]["message"].as_str().unwrap();
            assert!(
                message.contains(problem),
                "args={args:?}, message={message}"
            );
        }
    }
    for target in [&note, &archived] {
        assert_json_error(
            dir.path(),
            &["update", target, "--parent", &parent, "--json"],
            5,
            "conflict",
        );
    }
    assert_json_error(
        dir.path(),
        &["update", &archived, "--clear-parent", "--json"],
        5,
        "conflict",
    );
    assert_eq!(store.tasks().unwrap(), before);
    assert_eq!(store.sync_position().unwrap(), position);
}

#[test]
fn note_list_parent_defaults_to_a_task_subtask_and_clearing_a_note_is_a_noop() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let journal = store
        .add_list(&ListDraft {
            name: "Journal".into(),
            kind: Kind::Note,
            ..Default::default()
        })
        .unwrap();
    let parent = store.add_task("Task in a note list").unwrap();
    store.set_list(parent.id, Some(journal.id)).unwrap();
    let parent = parent.id.to_string();
    let run = |args: &[&str]| parse_json_stdout(&run_cli(dir.path(), args));
    // A subtask is always a task, even when its parent lives in a note list.
    let implicit = run(&["add", "Implicit child", "--parent", &parent, "--json"]);
    assert_eq!(implicit["kind"], "task");
    assert_eq!(implicit["parent_id"], parent);
    assert_json_error(
        dir.path(),
        &["add", "Explicit note", "--parent", &parent, "--kind", "note", "--json"],
        5,
        "conflict",
    );
    assert_eq!(store.tasks().unwrap().len(), 2);
    let child = run(&[
        "add", "Child", "--parent", &parent, "--kind", "task", "--json",
    ]);
    assert_eq!(child["parent_id"], parent);
    let id = child["id"].as_str().unwrap();
    let note = run(&["update", id, "--clear-parent", "--kind", "note", "--json"]);
    assert_eq!(note["kind"], "note");
    assert_eq!(note.get("parent_id"), Some(&Value::Null));
    assert_eq!(run(&["update", id, "--clear-parent", "--json"]), note);
    let err = assert_json_error(
        dir.path(),
        &["add", "Invalid", "--parent", id, "--json"],
        5,
        "conflict",
    );
    assert!(err["error"]["message"].as_str().unwrap().contains("parent"));
}

#[test]
fn update_parent_rejects_self_and_descendants_without_applying_other_edits() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let root = store.add_task("Root").unwrap();
    let child = store.add_subtask(root.id, "Branch").unwrap();
    let leaf = store.add_subtask(child.id, "Leaf").unwrap();
    let root = root.id.to_string();
    let before = store.tasks().unwrap();
    for (id, problem) in [(&root, "own parent"), (&leaf.id.to_string(), "descendant")] {
        let err = assert_json_error(
            dir.path(),
            &[
                "update", &root, "--title", "Changed", "--parent", id, "--json",
            ],
            5,
            "conflict",
        );
        assert!(err["error"]["message"].as_str().unwrap().contains(problem));
    }
    assert_eq!(store.tasks().unwrap(), before);
}

#[test]
fn update_notes_from_stdin_preserves_other_fields() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.create_list("Work").unwrap();
    }
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &[
            "add",
            "--kind",
            "note",
            "--no-parse",
            "--list",
            "Work",
            "--priority",
            "high",
            "--tag",
            "a",
            "--tag",
            "b",
            "--notes",
            "old",
            "--json",
            "Plan",
        ],
    ));
    let id = added["id"].as_str().unwrap().to_owned();
    let list_id = added["list_id"].as_str().unwrap().to_owned();

    let updated = parse_json_stdout(&run_cli_stdin(
        dir.path(),
        &["update", &id, "--notes-file", "-", "--json"],
        b"new\nbody\n",
    ));
    assert_eq!(updated["id"], id);
    assert_eq!(updated["notes"], "new\nbody\n");
    assert_eq!(updated["title"], "Plan");
    assert_eq!(updated["tags"], serde_json::json!(["a", "b"]));
    assert_eq!(updated["list_id"], list_id);
    assert_eq!(updated["list_name"], "Work");
    assert_eq!(updated["priority"], "high");
    assert_eq!(updated["kind"], "note");
}

#[test]
fn update_title_and_tags_edits_only_requested_fields() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--no-parse", "--tag", "a", "--tag", "b", "--json", "Plan"],
    ));
    let id = added["id"].as_str().unwrap().to_owned();

    let updated = parse_json_stdout(&run_cli(
        dir.path(),
        &[
            "update",
            &id,
            "--title",
            "Plan v2",
            "--add-tag",
            "c",
            "--remove-tag",
            "A",
            "--json",
        ],
    ));
    assert_eq!(updated["title"], "Plan v2");
    assert_eq!(updated["tags"], serde_json::json!(["b", "c"]));
    assert_eq!(updated["kind"], added["kind"]);
    assert_eq!(updated["notes"], added["notes"]);
    assert_eq!(updated["priority"], added["priority"]);
    assert_eq!(updated["list_id"], added["list_id"]);
}

#[test]
fn update_matches_tags_case_insensitively_in_unicode() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--no-parse", "--tag", "Работа", "--json", "Plan"],
    ));
    let id = added["id"].as_str().unwrap().to_owned();

    let updated = parse_json_stdout(&run_cli(
        dir.path(),
        &[
            "update",
            &id,
            "--remove-tag",
            "работа",
            "--add-tag",
            "ЛИЧНОЕ",
            "--json",
        ],
    ));
    assert_eq!(updated["tags"], serde_json::json!(["ЛИЧНОЕ"]));

    let updated = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--add-tag", "личное", "--json"],
    ));
    assert_eq!(updated["tags"], serde_json::json!(["ЛИЧНОЕ"]));
}

#[test]
fn update_moves_to_inbox_and_clears_due() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.create_list("Work").unwrap();
    }
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &[
            "add",
            "--no-parse",
            "--list",
            "Work",
            "--due",
            "2026-12-20",
            "--json",
            "Plan",
        ],
    ));
    let id = added["id"].as_str().unwrap().to_owned();
    assert!(added["list_id"].is_string());
    assert_eq!(added["due_date"], "2026-12-20");

    let updated = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--list", "inbox", "--clear-due", "--json"],
    ));
    assert!(updated["list_id"].is_null());
    assert!(updated["list_name"].is_null());
    assert!(updated["due_date"].is_null());
    assert!(updated["due_time"].is_null());
    assert_eq!(updated["title"], "Plan");
}

#[test]
fn update_converting_nested_task_to_note_conflicts_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let parent_id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let parent = store.add_task("Parent task").unwrap();
        let child = store.add_task("Child task").unwrap();
        store.set_parent(child.id, Some(parent.id)).unwrap();
        parent.id.to_string()
    };
    let out = run_cli(
        dir.path(),
        &["update", &parent_id, "--kind", "note", "--title", "X", "--json"],
    );
    assert_eq!(out.status.code(), Some(5));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "conflict");

    let parent = parse_json_stdout(&run_cli(dir.path(), &["get", &parent_id, "--json"]));
    assert_eq!(parent["title"], "Parent task");
    assert_eq!(parent["kind"], "task");
}

#[test]
fn update_archived_item_or_target_list_conflicts_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (archived_task_id, other_task_id) = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let list = store.create_list("Archive").unwrap();
        let archived_task = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Archived task".into(),
                    list_id: Some(list.id),
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
        let other_task = store.add_task("Other task").unwrap();
        store.set_list_archived(list.id, true).unwrap();
        (archived_task.id.to_string(), other_task.id.to_string())
    };

    let out = run_cli(
        dir.path(),
        &["update", &archived_task_id, "--title", "X", "--json"],
    );
    assert_eq!(out.status.code(), Some(5));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "conflict");
    let archived_task =
        parse_json_stdout(&run_cli(dir.path(), &["get", &archived_task_id, "--json"]));
    assert_eq!(archived_task["title"], "Archived task");

    let out = run_cli(
        dir.path(),
        &["update", &other_task_id, "--list", "Archive", "--title", "X", "--json"],
    );
    assert_eq!(out.status.code(), Some(5));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "conflict");
    let other_task = parse_json_stdout(&run_cli(dir.path(), &["get", &other_task_id, "--json"]));
    assert_eq!(other_task["title"], "Other task");
    assert!(other_task["list_id"].is_null());
}

#[test]
fn update_unknown_task_id_exits_with_not_found_code() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.add_task("Only task").unwrap();
    }
    let out = run_cli(dir.path(), &["update", "ffffffff", "--title", "X", "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "not_found");
}

#[cfg(unix)]
#[test]
fn unix_update_sends_reload_signal_to_running_desktop_socket() {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let task_id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        store.add_task("Trigger reload").unwrap().id.to_string()
    };
    let sock = fern_cli::ipc::socket_path(dir.path());
    if let Some(parent) = sock.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let _ = stream.write_all(b"OK\n");
        line
    });

    let out = run_cli(
        dir.path(),
        &["update", &task_id, "--title", "Updated", "--json"],
    );
    let updated = parse_json_stdout(&out);
    assert_eq!(updated["title"], "Updated");

    let received = server.join().unwrap();
    assert_eq!(received, "reload\n");
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn delete_note_moves_to_trash_hides_from_get_and_list_but_keeps_row() {
    let dir = tempfile::tempdir().unwrap();
    let note_id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let note = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Trash me".into(),
                    kind: Kind::Note,
                    notes: "body".into(),
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
        note.id.to_string()
    };

    let deleted = parse_json_stdout(&run_cli(dir.path(), &["delete", &note_id, "--json"]));
    assert_eq!(deleted["id"], note_id);
    assert_eq!(deleted["title"], "Trash me");
    assert_eq!(deleted["kind"], "note");
    assert_eq!(deleted["trashed"], true);
    assert!(deleted["deleted_at"].is_i64(), "expected deleted_at number: {deleted}");

    let get = run_cli(dir.path(), &["get", &note_id, "--json"]);
    assert_eq!(get.status.code(), Some(3));

    let notes = parse_json_stdout(&run_cli(dir.path(), &["list", "--kind", "note", "--json"]));
    assert_eq!(notes, serde_json::json!([]));

    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let row = store
        .task(fern_core::Id::parse_str(&note_id).unwrap())
        .unwrap()
        .expect("trashed row must still exist in the Trash");
    assert!(row.deleted_at.is_some());
}

#[test]
fn delete_task_moves_task_and_subtasks_to_trash() {
    let dir = tempfile::tempdir().unwrap();
    let (parent_id, child_id) = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let parent = store.add_task("Parent").unwrap();
        let child = store.add_task("Child").unwrap();
        store.set_parent(child.id, Some(parent.id)).unwrap();
        (parent.id.to_string(), child.id.to_string())
    };

    let deleted = parse_json_stdout(&run_cli(dir.path(), &["rm", &parent_id, "--json"]));
    assert_eq!(deleted["trashed"], true);

    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let parent = store
        .task(fern_core::Id::parse_str(&parent_id).unwrap())
        .unwrap()
        .unwrap();
    let child = store
        .task(fern_core::Id::parse_str(&child_id).unwrap())
        .unwrap()
        .unwrap();
    assert!(parent.deleted_at.is_some(), "parent must be trashed");
    assert!(child.deleted_at.is_some(), "subtask must be trashed");
}

#[test]
fn delete_in_archived_list_conflicts_without_deleting() {
    let dir = tempfile::tempdir().unwrap();
    let task_id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let list = store.create_list("Archive").unwrap();
        let task = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Archived task".into(),
                    list_id: Some(list.id),
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
        store.set_list_archived(list.id, true).unwrap();
        task.id.to_string()
    };

    let out = run_cli(dir.path(), &["delete", &task_id, "--json"]);
    assert_eq!(out.status.code(), Some(5));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "conflict");

    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let task = store
        .task(fern_core::Id::parse_str(&task_id).unwrap())
        .unwrap()
        .unwrap();
    assert!(task.deleted_at.is_none(), "archived-list task must stay undeleted");
}

#[test]
fn delete_ambiguous_prefix_exits_with_ambiguous_id_code_and_deletes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (first_id, second_id) = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let first = store.add_task("First task").unwrap();
        let second = store.add_task("Second task").unwrap();
        (first.id.to_string(), second.id.to_string())
    };
    let prefix = &first_id[..6];
    let out = run_cli(dir.path(), &["delete", prefix, "--json"]);
    assert_eq!(out.status.code(), Some(4));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "ambiguous_id");

    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    for id in [&first_id, &second_id] {
        let task = store
            .task(fern_core::Id::parse_str(id).unwrap())
            .unwrap()
            .unwrap();
        assert!(task.deleted_at.is_none(), "ambiguous delete must not delete anything");
    }
}

#[test]
fn delete_missing_db_exits_not_found_without_creating_db() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_cli(dir.path(), &["delete", "0190", "--json"]);
    assert_eq!(out.status.code(), Some(3));
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "not_found");
    assert!(
        !dir.path().join("tasks.db").exists(),
        "delete must not create tasks.db"
    );
}

#[test]
fn update_rejects_option_like_values_and_boolean_flag_values_without_mutating() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &[
            "add",
            "--no-parse",
            "--tag",
            "keep",
            "--due",
            "2026-12-20",
            "--notes",
            "original",
            "--json",
            "Plan",
        ],
    ));
    let id = added["id"].as_str().unwrap().to_owned();

    for args in [
        vec!["update", "abc", "--notes", "--json"],
        vec!["update", "abc", "--clear-tags=false"],
        vec!["update", "abc", "--clear-due=false"],
    ] {
        let mut full = vec![args[0]];
        full.push(&id);
        full.extend_from_slice(&args[1..]);
        let out = run_cli(dir.path(), &full);
        assert_eq!(out.status.code(), Some(2), "args={full:?}");
    }

    let current = parse_json_stdout(&run_cli(dir.path(), &["get", &id, "--json"]));
    assert_eq!(current["notes"], "original");
    assert_eq!(current["tags"], serde_json::json!(["keep"]));
    assert_eq!(current["due_date"], "2026-12-20");

    let updated = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--notes=--json", "--json"],
    ));
    assert_eq!(updated["notes"], "--json");
}

#[test]
fn add_to_archived_list_and_done_on_archived_or_note_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (archived_task_id, note_id) = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let archive = store.create_list("Archive").unwrap();
        let archived = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Archived task".into(),
                    list_id: Some(archive.id),
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
        let note = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Note".into(),
                    kind: Kind::Note,
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
        store.set_list_archived(archive.id, true).unwrap();
        (archived.id.to_string(), note.id.to_string())
    };

    let out = run_cli(
        dir.path(),
        &["add", "--no-parse", "--list", "Archive", "--json", "New task"],
    );
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(parse_json_error_stderr(&out)["error"]["code"], "conflict");

    let out = run_cli(dir.path(), &["done", &archived_task_id, "--json"]);
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(parse_json_error_stderr(&out)["error"]["code"], "conflict");

    let out = run_cli(dir.path(), &["done", &note_id, "--json"]);
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(parse_json_error_stderr(&out)["error"]["code"], "conflict");

    let archived =
        parse_json_stdout(&run_cli(dir.path(), &["get", &archived_task_id, "--json"]));
    assert_eq!(archived["completed"], false);
    let note = parse_json_stdout(&run_cli(dir.path(), &["get", &note_id, "--json"]));
    assert_eq!(note["completed"], false);
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 2, "add must not create a task");
    assert!(tasks.iter().all(|task| task.title != "New task"));
}

#[test]
fn update_due_shifts_a_ranged_task_preserving_its_span() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let task = store
            .create_task(
                fern_core::TaskDraft {
                    title: "Sprint".into(),
                    due_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()),
                    end_date: Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()),
                    ..fern_core::TaskDraft::default()
                },
                true,
            )
            .unwrap();
        task.id.to_string()
    };

    let updated = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--due", "2026-12-30", "--json"],
    ));
    assert_eq!(updated["due_date"], "2026-12-30");
    assert_eq!(updated["end_date"], "2027-01-04");
}

#[test]
fn update_noop_does_not_change_modified_at() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--no-parse", "--priority", "none", "--json", "Plan"],
    ));
    let id = added["id"].as_str().unwrap().to_owned();
    let edited = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--title", "Plan edited", "--json"],
    ));
    let modified_at = edited["modified_at"].clone();
    assert!(!modified_at.is_null());

    std::thread::sleep(std::time::Duration::from_millis(20));
    let unchanged = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--priority", "none", "--json"],
    ));
    assert_eq!(unchanged["title"], "Plan edited");
    assert_eq!(unchanged["priority"], "none");
    assert_eq!(unchanged["modified_at"], modified_at);
}

#[test]
fn update_with_out_of_range_due_is_a_structured_usage_error() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--no-parse", "--due", "2026-12-20", "--json", "Plan"],
    ));
    let id = added["id"].as_str().unwrap().to_owned();

    for args in [
        vec!["update", id.as_str(), "--due", "in 1000000000 days", "--json"],
        vec!["add", "--no-parse", "--due", "in 1000000000 days", "--json", "Overflow"],
    ] {
        let out = run_cli(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        assert!(out.stdout.is_empty(), "JSON errors must not write stdout");
        let value = parse_json_error_stderr(&out);
        assert_eq!(value["error"]["code"], "usage", "args={args:?}");
    }

    let current = parse_json_stdout(&run_cli(dir.path(), &["get", &id, "--json"]));
    assert_eq!(current["due_date"], "2026-12-20");
    assert_eq!(current["title"], "Plan");
    let tasks = Store::open(dir.path().join("tasks.db")).unwrap().tasks().unwrap();
    assert_eq!(tasks.len(), 1, "failed add must not create a task");
}

#[test]
fn notes_dash_reads_stdin_for_add_and_update_while_inline_dash_is_literal() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli_stdin(
        dir.path(),
        &["add", "--no-parse", "--notes", "-", "--json", "Plan"],
        b"first body\n",
    ));
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(added["notes"], "first body\n");

    let updated = parse_json_stdout(&run_cli_stdin(
        dir.path(),
        &["update", &id, "--notes", "-", "--json"],
        b"second body\n",
    ));
    assert_eq!(updated["notes"], "second body\n");

    let literal = parse_json_stdout(&run_cli(
        dir.path(),
        &["update", &id, "--notes=-", "--json"],
    ));
    assert_eq!(literal["notes"], "-");
}

#[test]
fn update_control_only_tag_is_usage_error_and_keeps_tags() {
    let dir = tempfile::tempdir().unwrap();
    let added = parse_json_stdout(&run_cli(
        dir.path(),
        &["add", "--no-parse", "--tag", "keep", "--json", "Plan"],
    ));
    let id = added["id"].as_str().unwrap().to_owned();

    let out = run_cli(
        dir.path(),
        &["update", &id, "--clear-tags", "--add-tag", "\u{0007}", "--json"],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let value = parse_json_error_stderr(&out);
    assert_eq!(value["error"]["code"], "usage");

    let current = parse_json_stdout(&run_cli(dir.path(), &["get", &id, "--json"]));
    assert_eq!(current["tags"], serde_json::json!(["keep"]));
}

#[test]
fn update_converts_a_note_to_a_task_and_attaches_a_parent_in_one_command() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("tasks.db")).unwrap();
    let parent = store.add_task("Parent").unwrap().id.to_string();
    let note = store.add_task("Note").unwrap();
    store.set_kind(note.id, Kind::Note).unwrap();
    let note = note.id.to_string();
    let run = |args: &[&str]| parse_json_stdout(&run_cli(dir.path(), args));
    let updated = run(&["update", &note, "--kind", "task", "--parent", &parent, "--json"]);
    assert_eq!(updated["kind"], "task");
    assert_eq!(updated["parent_id"], parent);

    // Without converting, a note still cannot become a subtask.
    let other = store.add_task("Other note").unwrap();
    store.set_kind(other.id, Kind::Note).unwrap();
    let other = other.id.to_string();
    assert_json_error(
        dir.path(),
        &["update", &other, "--parent", &parent, "--json"],
        5,
        "conflict",
    );
    // A task cannot become a note subtask.
    let task = store.add_task("Task").unwrap().id.to_string();
    assert_json_error(
        dir.path(),
        &["update", &task, "--kind", "note", "--parent", &parent, "--json"],
        5,
        "conflict",
    );
}

#[test]
fn search_open_includes_in_progress_but_excludes_wont_do() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path().join("tasks.db")).unwrap();
        let skipped = store.add_task("Report skipped").unwrap();
        store.set_wont_do(skipped.id, true).unwrap();
        let started = store.add_task("Report started").unwrap();
        store.set_in_progress(started.id, true).unwrap();
    }
    let search = |status| {
        parse_json_stdout(&run_cli(
            dir.path(),
            &["search", "Report", "--status", status, "--json"],
        ))
    };
    let open = search("open");
    assert_eq!(open.as_array().unwrap().len(), 1);
    assert_eq!(open[0]["status"], "in_progress");
    assert_eq!(search("all").as_array().unwrap().len(), 2);
}
