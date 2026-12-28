use std::collections::HashMap;
use std::io::{Read as _, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use chrono::{Local, NaiveDate};
use fern_core::list_tree::ListTree;
use fern_core::quick_add::{Recognition, list_match_candidates, parse_quick_add_with_horizons, resolve_list_id};
use fern_core::store::TaskParentError;
use fern_core::{Id, Kind, List, Store, Task, TaskDraft, TaskPatch, View};

use crate::args::{CliArgs, Command, NotesInput, validate_task_prefix};
use crate::dto::{
    DeleteResult, DoneResult, JSON_SCHEMA_VERSION, ListSummary, TagSummary, TaskSummary,
    VersionInfo,
};
use crate::error::{CliError, IdCandidate};
use crate::ipc;
use crate::render::{MIN_DISPLAY_PREFIX_LEN, unique_display_prefix_len};

pub struct ExecContext {
    pub data_dir: PathBuf,
    pub today: NaiveDate,
    pub notify_desktop: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Help(&'static str),
    Version(VersionInfo),
    Added(TaskSummary),
    Shown(TaskSummary),
    Updated(TaskSummary),
    Done(DoneResult),
    Deleted(DeleteResult),
    Items { items: Vec<TaskSummary>, short_id_len: usize },
    Lists(Vec<ListSummary>),
    Tags(Vec<TagSummary>),
}

fn items_output(store: Option<&Store>, items: Vec<TaskSummary>) -> Result<Output, CliError> {
    let short_id_len = match store {
        Some(store) => {
            let ids: Vec<String> = store
                .non_deleted_task_ids()?
                .into_iter()
                .map(|id| id.to_string())
                .collect();
            unique_display_prefix_len(&ids)
        }
        None => MIN_DISPLAY_PREFIX_LEN,
    };
    Ok(Output::Items { items, short_id_len })
}

fn usage_error(message: impl Into<String>) -> CliError {
    CliError::Usage { message: message.into(), usage: None }
}

fn not_found_error(message: impl Into<String>) -> CliError {
    CliError::NotFound { message: message.into() }
}

const PORTABLE_MARKER: &str = ".portable";
const PORTABLE_PROFILE: &str = "Data";

fn portable_data_dir_from(exe: &Path, app_image: Option<&Path>) -> Option<PathBuf> {
    let bundle = cfg!(target_os = "macos")
        .then(|| exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")))
        .flatten();
    let root = if let Some(bundle) = bundle {
        let legacy = bundle.join("Contents").join("MacOS");
        if legacy.join(PORTABLE_MARKER).is_file() {
            return Some(legacy.join(PORTABLE_PROFILE));
        }
        bundle.parent()?
    } else {
        app_image.unwrap_or(exe).parent()?
    };
    root.join(PORTABLE_MARKER)
        .is_file()
        .then(|| root.join(PORTABLE_PROFILE))
}

/// Resolves the Fern data directory using the same precedence as `fern_desktop`:
/// `--data-dir` > `FERN_DATA_DIR` > portable profile beside the binary > OS data dir (`fern-tasks`).
pub fn resolve_data_dir(
    cli_override: Option<&Path>,
    env_override: Option<&Path>,
    exe_path: Option<&Path>,
) -> Result<PathBuf, CliError> {
    if let Some(dir) = cli_override.filter(|p| !p.as_os_str().is_empty()) {
        return Ok(dir.to_path_buf());
    }
    if let Some(dir) = env_override.filter(|p| !p.as_os_str().is_empty()) {
        return Ok(dir.to_path_buf());
    }
    if let Some(exe) = exe_path {
        let app_image = cfg!(target_os = "linux")
            .then(|| {
                std::env::var_os("APPIMAGE")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            })
            .flatten();
        if let Some(portable) = portable_data_dir_from(exe, app_image.as_deref()) {
            return Ok(portable);
        }
    }
    Ok(dirs::data_dir()
        .context("cannot determine the user data directory")?
        .join("fern-tasks"))
}

/// The CLI shares Desktop's writable profile. SQLite can discard orphan journals
/// on first open, and Desktop applies a staged restore before its next launch.
fn checked_database_path(data_dir: &Path) -> Result<PathBuf> {
    for marker in ["restore.db", "restore.in-progress.db", "attachments.restore-journal"] {
        if data_dir.join(marker).try_exists()? {
            anyhow::bail!("A profile restore is pending. Open Fern Desktop to finish it before using fern-cli.");
        }
    }
    let path = data_dir.join("tasks.db");
    if !path.try_exists()? {
        for suffix in ["-wal", "-shm", "-journal"] {
            if data_dir.join(format!("tasks.db{suffix}")).try_exists()? {
                anyhow::bail!("tasks.db is missing but tasks.db{suffix} is present. Check the profile before using fern-cli.");
            }
        }
    }
    Ok(path)
}

fn open_existing_store(data_dir: &Path) -> Result<Option<Store>, CliError> {
    let path = checked_database_path(data_dir)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(Store::open(&path).with_context(|| {
        format!("failed to open Fern database at {}", path.display())
    })?))
}

fn open_or_create_store(data_dir: &Path) -> Result<Store, CliError> {
    std::fs::create_dir_all(data_dir)
        .with_context(|| format!("cannot create data directory {}", data_dir.display()))?;
    let path = checked_database_path(data_dir)?;
    Ok(Store::open(&path)
        .with_context(|| format!("failed to open Fern database at {}", path.display()))?)
}

fn read_notes_body(input: NotesInput) -> Result<String, CliError> {
    match input {
        NotesInput::Text(text) => Ok(text),
        NotesInput::File(path) => std::fs::read_to_string(&path).map_err(|err| {
            usage_error(format!("cannot read --notes-file {}: {err}", path.display()))
        }),
        NotesInput::Stdin => {
            let mut body = String::new();
            std::io::stdin().read_to_string(&mut body).map_err(|err| {
                usage_error(format!("cannot read --notes-file <stdin>: {err}"))
            })?;
            Ok(body)
        }
    }
}

fn build_list_name_map(lists: &[List]) -> HashMap<Id, String> {
    let tree = ListTree::build(lists);
    lists
        .iter()
        .map(|l| (l.id, tree.path_label(l.id, "/")))
        .collect()
}

fn resolve_list_target(raw: &str, lists: &[List]) -> Result<Option<Id>, CliError> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("inbox") {
        return Ok(None);
    }
    if let Some(id) = resolve_list_id(trimmed, lists) {
        return Ok(Some(id));
    }
    if let Some(list) = lists.iter().find(|l| l.name.eq_ignore_ascii_case(trimmed)) {
        return Ok(Some(list.id));
    }
    Err(not_found_error(format!("list {trimmed:?} not found")))
}

fn parse_due_flag(
    raw: &str,
    today: NaiveDate,
) -> Result<(NaiveDate, Option<chrono::NaiveTime>), CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(usage_error("--due cannot be empty"));
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Ok((date, None));
    }
    let parsed = parse_quick_add_with_horizons(
        trimmed,
        today,
        &[],
        Recognition {
            dates: true,
            remove_date_text: true,
            tags: false,
            remove_tag_text: false,
        },
        false,
    );
    match parsed.due_date {
        Some(date) if parsed.title.trim().is_empty() => Ok((date, parsed.due_time)),
        _ => Err(usage_error(format!(
            "invalid --due date {trimmed:?} (try YYYY-MM-DD, today, or tomorrow)"
        ))),
    }
}

/// Resolves a task by exact UUID or unambiguous UUID prefix (with or without dashes).
pub fn resolve_task_by_prefix<'a>(tasks: &'a [Task], raw_prefix: &str) -> Result<&'a Task, CliError> {
    resolve_task_in(tasks.iter().filter(|task| !task.is_deleted()), raw_prefix)
}

fn resolve_task_in<'a>(
    mut tasks: impl Iterator<Item = &'a Task>,
    raw_prefix: &str,
) -> Result<&'a Task, CliError> {
    let trimmed = validate_task_prefix(raw_prefix)?;
    let normalized = trimmed.to_ascii_lowercase();
    if let Ok(exact_id) = Id::parse_str(&normalized) {
        return tasks
            .find(|t| t.id == exact_id)
            .ok_or_else(|| not_found_error(format!("no task matching {trimmed:?}")));
    }

    let compact = normalized.replace('-', "");
    let matches: Vec<&Task> = tasks
        .filter(|t| {
            let hyphenated = t.id.to_string();
            let simple = t.id.simple().to_string();
            hyphenated.starts_with(&normalized) || simple.starts_with(&compact)
        })
        .collect();

    match matches.as_slice() {
        [] => Err(not_found_error(format!("no task matching {trimmed:?}"))),
        [only] => Ok(*only),
        many => Err(CliError::AmbiguousId {
            prefix: trimmed.to_string(),
            candidates: many
                .iter()
                .map(|candidate| IdCandidate {
                    id: candidate.id.to_string(),
                    title: candidate.title.clone(),
                    kind: candidate.kind.as_str(),
                })
                .collect(),
        }),
    }
}

fn resolve_parent<'a>(tasks: &'a [Task], prefix: &str) -> Result<&'a Task, CliError> {
    // Displayed prefixes are unique among live tasks. Only consult Trash when none match.
    match resolve_task_by_prefix(tasks, prefix) {
        Ok(parent) if parent.kind == Kind::Note => Err(TaskParentError::NoteParent.into()),
        Err(CliError::NotFound { .. }) => {
            let trashed = resolve_task_in(tasks.iter().filter(|task| task.is_deleted()), prefix)?;
            Err(CliError::Conflict {
                message: format!("parent task {} is in the Trash", trashed.id),
            })
        }
        result => result,
    }
}

/// Executes a parsed `CliArgs` command, writing output exclusively to `out`.
pub fn run(args: CliArgs, out: &mut impl Write) -> Result<(), CliError> {
    let today = Local::now().date_naive();
    let env_dir = std::env::var_os("FERN_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let exe_path = std::env::current_exe().ok();
    // An installed copy can live outside the original portable bundle. Explicit
    // overrides always win, and help/version work even if that drive is offline.
    let bound = if args.data_dir.is_none()
        && env_dir.is_none()
        && !matches!(args.command, Command::Help(_) | Command::Version)
    {
        exe_path.as_deref().map(fern_cli_install::installed_profile).transpose()?.flatten()
    } else {
        None
    };
    let data_dir = resolve_data_dir(
        args.data_dir.as_deref(),
        env_dir.as_deref().or(bound.as_deref()),
        exe_path.as_deref(),
    )?;
    run_with_data_dir(args.command, args.json, &data_dir, today, true, out)
}

/// Executes a command against an explicit `data_dir` and `today` date (ideal for deterministic tests).
pub fn run_with_data_dir(
    command: Command,
    json: bool,
    data_dir: &Path,
    today: NaiveDate,
    notify_ipc: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let ctx = ExecContext {
        data_dir: data_dir.to_path_buf(),
        today,
        notify_desktop: notify_ipc,
    };
    let output = execute(command, &ctx)?;
    crate::render::write_output(&output, json, out)
}

/// Executes a command and returns a typed result without writing any output.
pub fn execute(command: Command, ctx: &ExecContext) -> Result<Output, CliError> {
    let data_dir = ctx.data_dir.as_path();
    let today = ctx.today;
    let notify_desktop = ctx.notify_desktop;
    match command {
        Command::Help(usage) => Ok(Output::Help(usage)),
        Command::Version => Ok(Output::Version(VersionInfo {
            name: "fern-cli",
            version: env!("CARGO_PKG_VERSION"),
            json_schema: JSON_SCHEMA_VERSION,
        })),
        Command::Add(opts) => {
            let notes_body = match opts.notes {
                Some(input) => Some(read_notes_body(input)?),
                None => None,
            };
            let store = open_or_create_store(data_dir)?;
            let lists = store.lists()?;
            let preferences = store.preferences()?;
            let mut draft = if opts.no_parse {
                TaskDraft {
                    title: opts.text.clone(),
                    ..TaskDraft::default()
                }
            } else {
                let candidates = list_match_candidates(&lists);
                let parsed = parse_quick_add_with_horizons(
                    &opts.text,
                    today,
                    &candidates,
                    preferences.recognition,
                    preferences.features.horizons,
                );
                let parsed_list_id = parsed
                    .list
                    .as_deref()
                    .and_then(|token| resolve_list_id(token, &lists));
                TaskDraft {
                    title: parsed.title,
                    list_id: parsed_list_id,
                    priority: parsed.priority.unwrap_or(preferences.task_defaults.priority),
                    due_date: parsed.due_date,
                    due_time: parsed.due_time,
                    repeat: parsed.repeat,
                    tags: parsed.tags,
                    horizon: parsed.horizon,
                    deadline: parsed.deadline,
                    ..TaskDraft::default()
                }
            };

            if draft.title.trim().is_empty() {
                return Err(usage_error("task title cannot be empty"));
            }
            let explicit_list = opts
                .list
                .as_deref()
                .map(|raw| resolve_list_target(raw, &lists))
                .transpose()?;
            let mut parent_id = None;
            if let Some(prefix) = opts.parent.as_deref() {
                let tasks = store.tasks()?;
                let parent = resolve_parent(&tasks, prefix)?;
                draft.list_id = parent.list_id;
                parent_id = Some(parent.id);
            } else if let Some(list) = explicit_list {
                draft.list_id = list;
            } else if draft.list_id.is_none() {
                let archived = ListTree::build(&lists).effectively_archived_ids();
                if let Some(default_id) = preferences.default_list
                    && lists.iter().any(|l| l.id == default_id)
                    && !archived.contains(&default_id)
                {
                    draft.list_id = Some(default_id);
                }
            }
            if let Some(priority) = opts.priority {
                draft.priority = priority;
            }
            if let Some(raw_due) = opts.due.as_deref() {
                let (date, time) = parse_due_flag(raw_due, today)?;
                draft.due_date = Some(date);
                if time.is_some() {
                    draft.due_time = time;
                }
            }
            draft.kind = match opts.kind {
                Some(kind) => kind,
                // Subtasks are always tasks, even when the parent lives in a note list.
                None if parent_id.is_some() => Kind::Task,
                None => draft
                    .list_id
                    .and_then(|id| lists.iter().find(|list| list.id == id))
                    .filter(|list| list.kind == Kind::Note)
                    .map(|_| Kind::Note)
                    .unwrap_or(Kind::Task),
            };
            if parent_id.is_some() && draft.kind == Kind::Note {
                return Err(TaskParentError::NoteChild.into());
            }
            if parent_id.is_none()
                && let Some(list_id) = draft.list_id
                && store.is_list_archived(list_id)?
            {
                let name = lists
                    .iter()
                    .find(|list| list.id == list_id)
                    .map(|list| list.name.clone())
                    .unwrap_or_else(|| "selected list".into());
                return Err(CliError::Conflict {
                    message: format!("list {name:?} is archived"),
                });
            }
            if let Some(notes) = notes_body {
                draft.notes = notes;
            }
            for tag in opts.tags {
                if !draft.tags.iter().any(|existing| existing.eq_ignore_ascii_case(&tag)) {
                    draft.tags.push(tag);
                }
            }

            draft.anchor_undated_repeat(today);
            let top = !preferences.task_defaults.add_to_bottom;
            let created = match parent_id {
                Some(parent) => {
                    let list = explicit_list.unwrap_or(draft.list_id);
                    store.create_task_with_setup(draft, top, |store, id| {
                        store.check_parent_placement(parent, Some(list))?;
                        store.link_parent(id, parent)
                    })?
                }
                None => store.create_task(draft, top)?,
            };
            if notify_desktop {
                let _ = ipc::notify_desktop_reload(data_dir);
            }
            let list_names = build_list_name_map(&lists);
            let summary = TaskSummary::from_task(&created, &list_names);
            Ok(Output::Added(summary))
        }
        Command::List(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                if let Some(raw_list) = opts.list.as_deref()
                    && !raw_list.trim().eq_ignore_ascii_case("inbox")
                {
                    return Err(not_found_error(format!(
                        "list {:?} not found",
                        raw_list.trim()
                    )));
                }
                return items_output(None, Vec::new());
            };
            let lists = store.lists()?;
            let view = match opts.list.as_deref() {
                Some(raw) => match resolve_list_target(raw, &lists)? {
                    Some(id) => View::List(id),
                    None => View::Inbox,
                },
                None => View::All,
            };
            let mut tasks = store.tasks_in(&view, today)?;
            tasks.retain(|t| opts.status.matches(t) && opts.kind.matches(t.kind));
            if let Some(tag_filter) = opts.tag.as_deref() {
                let needle = tag_filter.to_lowercase();
                tasks.retain(|t| t.tags.iter().any(|tag| tag.to_lowercase() == needle));
            }
            if let Some(limit) = opts.limit {
                tasks.truncate(limit);
            }
            let list_names = build_list_name_map(&lists);
            let summaries: Vec<TaskSummary> =
                tasks.iter().map(|t| TaskSummary::from_task(t, &list_names)).collect();
            items_output(Some(&store), summaries)
        }
        Command::Lists { include_archived } => {
            let Some(store) = open_existing_store(data_dir)? else {
                return Ok(Output::Lists(Vec::new()));
            };
            let (lists, totals) =
                store.read_snapshot(|store| Ok((store.lists()?, store.list_item_totals()?)))?;
            let tree = ListTree::build(&lists);
            let archived_ids = tree.effectively_archived_ids();
            let summaries = tree
                .flatten_with_depth(|_| true)
                .into_iter()
                .filter_map(|(list, _)| {
                    let archived = archived_ids.contains(&list.id);
                    if archived && !include_archived {
                        return None;
                    }
                    Some(ListSummary {
                        id: list.id.to_string(),
                        name: list.name.clone(),
                        path: tree.path_label(list.id, "/"),
                        kind: match list.kind {
                            Kind::Task => "list",
                            Kind::Note => "note_list",
                        },
                        parent_id: list.parent_id.map(|id| id.to_string()),
                        archived,
                        open_count: list.open_count,
                        total_count: totals.get(&list.id).copied().unwrap_or_default(),
                    })
                })
                .collect();
            Ok(Output::Lists(summaries))
        }
        Command::Tags => {
            let Some(store) = open_existing_store(data_dir)? else {
                return Ok(Output::Tags(Vec::new()));
            };
            let summaries = store
                .tag_item_counts()?
                .into_iter()
                .map(|(name, open_count, total_count)| TagSummary {
                    name,
                    open_count,
                    total_count,
                })
                .collect();
            Ok(Output::Tags(summaries))
        }
        Command::Today(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                return items_output(None, Vec::new());
            };
            let lists = store.lists()?;
            let all = store.tasks()?;
            let mut tasks = store.tasks_in_from_with_today_completed(
                all,
                &View::Today,
                today,
                opts.include_completed,
            )?;
            if let Some(limit) = opts.limit {
                tasks.truncate(limit);
            }
            let list_names = build_list_name_map(&lists);
            let summaries: Vec<TaskSummary> =
                tasks.iter().map(|t| TaskSummary::from_task(t, &list_names)).collect();
            items_output(Some(&store), summaries)
        }
        Command::Inbox(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                return items_output(None, Vec::new());
            };
            let lists = store.lists()?;
            let mut tasks = store.tasks_in(&View::Inbox, today)?;
            if !opts.include_completed {
                tasks.retain(|t| !t.is_completed());
            }
            if let Some(limit) = opts.limit {
                tasks.truncate(limit);
            }
            let list_names = build_list_name_map(&lists);
            let summaries: Vec<TaskSummary> =
                tasks.iter().map(|t| TaskSummary::from_task(t, &list_names)).collect();
            items_output(Some(&store), summaries)
        }
        Command::Get { id_prefix } => {
            let Some(store) = open_existing_store(data_dir)? else {
                return Err(not_found_error(format!("no task matching {id_prefix:?}")));
            };
            let tasks = store.tasks()?;
            let target = resolve_task_by_prefix(&tasks, &id_prefix)?;
            let lists = store.lists()?;
            let list_names = build_list_name_map(&lists);
            let summary = TaskSummary::from_task(target, &list_names);
            Ok(Output::Shown(summary))
        }
        Command::Done { id_prefix } => {
            let Some(store) = open_existing_store(data_dir)? else {
                return Err(not_found_error(format!("no task matching {id_prefix:?}")));
            };
            let tasks = store.tasks()?;
            let target = resolve_task_by_prefix(&tasks, &id_prefix)?.clone();
            if target.kind == Kind::Note {
                return Err(CliError::Conflict {
                    message: format!("note {} cannot be completed", target.id),
                });
            }
            if store.is_task_read_only(target.id)? {
                return Err(CliError::Conflict {
                    message: format!(
                        "task {} is read-only because its list is archived",
                        target.id
                    ),
                });
            }
            let lists = store.lists()?;
            let list_names = build_list_name_map(&lists);

            let (already_completed, completed_copy_id, updated) = if target.is_completed() {
                (true, None, target)
            } else {
                let copy = store.complete(target.id, true)?;
                if notify_desktop {
                    let _ = ipc::notify_desktop_reload(data_dir);
                }
                let latest = store
                    .task(target.id)?
                    .context("completed task disappeared from database")?;
                (false, copy, latest)
            };

            let repeated = completed_copy_id.is_some();
            let next_due_date = if repeated {
                updated.due_date.map(|d| d.format("%Y-%m-%d").to_string())
            } else {
                None
            };
            let summary = TaskSummary::from_task(&updated, &list_names);
            let result = DoneResult {
                id: updated.id.to_string(),
                title: updated.title.clone(),
                completed: updated.is_completed() || repeated,
                already_completed,
                repeated,
                completed_copy_id: completed_copy_id.map(|id| id.to_string()),
                next_due_date,
                task: summary,
            };
            Ok(Output::Done(result))
        }
        Command::Delete { id_prefix } => {
            let Some(store) = open_existing_store(data_dir)? else {
                return Err(not_found_error(format!("no task matching {id_prefix:?}")));
            };
            let tasks = store.tasks()?;
            let target = resolve_task_by_prefix(&tasks, &id_prefix)?.clone();
            if store.is_task_read_only(target.id)? {
                return Err(CliError::Conflict {
                    message: format!(
                        "task {} is read-only because its list is archived",
                        target.id
                    ),
                });
            }
            store.delete_task(target.id)?;
            if notify_desktop {
                let _ = ipc::notify_desktop_reload(data_dir);
            }
            let latest = store
                .task(target.id)?
                .context("deleted task disappeared from database")?;
            let result = DeleteResult {
                id: target.id.to_string(),
                title: target.title.clone(),
                kind: target.kind.as_str(),
                trashed: true,
                deleted_at: latest.deleted_at,
            };
            Ok(Output::Deleted(result))
        }
        Command::Update(opts) => {
            let notes_body = match opts.notes {
                Some(input) => Some(read_notes_body(input)?),
                None => None,
            };
            let Some(store) = open_existing_store(data_dir)? else {
                return Err(not_found_error(format!(
                    "no task matching {:?}",
                    opts.id_prefix
                )));
            };
            let tasks = store.tasks()?;
            let target = resolve_task_by_prefix(&tasks, &opts.id_prefix)?.clone();
            if store.is_task_read_only(target.id)? {
                return Err(CliError::Conflict {
                    message: format!(
                        "task {} is read-only because its list is archived",
                        target.id
                    ),
                });
            }
            let lists = store.lists()?;
            let mut patch = TaskPatch {
                title: opts.title.map(|title| title.trim().to_owned()),
                notes: notes_body,
                list_id: None,
                parent_id: opts.clear_parent.then_some(None),
                kind: None,
                priority: opts.priority,
                due: None,
                clear_tags: opts.clear_tags,
                add_tags: opts.add_tags,
                remove_tags: opts.remove_tags,
            };
            if let Some(raw_list) = opts.list.as_deref() {
                let list_id = resolve_list_target(raw_list, &lists)?;
                if let Some(id) = list_id
                    && store.is_list_archived(id)?
                {
                    let name = lists
                        .iter()
                        .find(|list| list.id == id)
                        .map(|list| list.name.clone())
                        .unwrap_or_else(|| raw_list.trim().to_owned());
                    return Err(CliError::Conflict {
                        message: format!("list {name:?} is archived"),
                    });
                }
                patch.list_id = Some(list_id);
            }
            if let Some(prefix) = opts.parent.as_deref() {
                let parent = resolve_parent(&tasks, prefix)?;
                if opts.kind.unwrap_or(target.kind) == Kind::Note {
                    return Err(TaskParentError::NoteChild.into());
                }
                patch.parent_id = Some(Some(parent.id));
            }
            if opts.clear_due {
                patch.due = Some(None);
            } else if let Some(raw_due) = opts.due.as_deref() {
                patch.due = Some(Some(parse_due_flag(raw_due, today)?));
            }
            if let Some(kind) = opts.kind {
                if kind == Kind::Note {
                    let has_child = tasks.iter().any(|task| {
                        task.parent_id == Some(target.id) && !task.is_deleted()
                    });
                    if (target.parent_id.is_some() && !opts.clear_parent) || has_child {
                        return Err(CliError::Conflict {
                            message: "nested tasks cannot be converted to notes".into(),
                        });
                    }
                }
                patch.kind = Some(kind);
            }
            let updated = store
                .update_task(target.id, &patch)?
                .ok_or_else(|| {
                    not_found_error(format!("no task matching {:?}", opts.id_prefix))
                })?;
            if notify_desktop {
                let _ = ipc::notify_desktop_reload(data_dir);
            }
            let list_names = build_list_name_map(&lists);
            let summary = TaskSummary::from_task(&updated, &list_names);
            Ok(Output::Updated(summary))
        }
        Command::Search(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                return items_output(None, Vec::new());
            };
            let lists = store.lists()?;
            let mut tasks = store.tasks_in(&View::Search(opts.query), today)?;
            tasks.retain(|t| opts.status.matches(t) && opts.kind.matches(t.kind));
            if let Some(limit) = opts.limit {
                tasks.truncate(limit);
            }
            let list_names = build_list_name_map(&lists);
            let summaries: Vec<TaskSummary> =
                tasks.iter().map(|t| TaskSummary::from_task(t, &list_names)).collect();
            items_output(Some(&store), summaries)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::AddOptions;

    #[test]
    fn execute_returns_typed_output_without_printing() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ExecContext {
            data_dir: dir.path().to_path_buf(),
            today: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            notify_desktop: false,
        };
        let added = execute(
            Command::Add(AddOptions {
                text: "Remember this".to_owned(),
                list: None,
                parent: None,
                priority: None,
                due: None,
                tags: Vec::new(),
                notes: Some(NotesInput::Text("note body".to_owned())),
                kind: Some(Kind::Note),
                no_parse: true,
            }),
            &ctx,
        )
        .unwrap();
        let Output::Added(added_summary) = &added else {
            panic!("expected Output::Added, got {added:?}");
        };
        assert_eq!(added_summary.kind, "note");
        assert_eq!(added_summary.notes, "note body");

        let shown = execute(
            Command::Get { id_prefix: added_summary.id.clone() },
            &ctx,
        )
        .unwrap();
        match shown {
            Output::Shown(summary) => {
                assert_eq!(summary.id, added_summary.id);
                assert_eq!(summary.notes, added_summary.notes);
            }
            other => panic!("expected Output::Shown, got {other:?}"),
        }
    }

    #[test]
    fn resolve_data_dir_respects_cli_then_env_then_portable() {
        let dir = tempfile::tempdir().unwrap();
        let fake_exe = dir.path().join("fern-cli");
        std::fs::write(&fake_exe, b"").unwrap();
        std::fs::write(dir.path().join(PORTABLE_MARKER), b"").unwrap();

        let cli = Path::new("/custom/cli");
        let env = Path::new("/custom/env");
        assert_eq!(resolve_data_dir(Some(cli), Some(env), Some(&fake_exe)).unwrap(), cli);
        assert_eq!(resolve_data_dir(None, Some(env), Some(&fake_exe)).unwrap(), env);
        assert_eq!(
            resolve_data_dir(None, None, Some(&fake_exe)).unwrap(),
            dir.path().join(PORTABLE_PROFILE)
        );
    }

    #[test]
    fn resolve_task_by_prefix_rejects_ambiguous_and_invalid_prefixes() {
        let store = Store::open_in_memory().unwrap();
        let first = store.add_task("First task").unwrap();
        let second = store.add_task("Second task").unwrap();
        let tasks = store.tasks().unwrap();

        // Full UUID always matches unambiguously.
        assert_eq!(resolve_task_by_prefix(&tasks, &first.id.to_string()).unwrap().id, first.id);
        assert_eq!(
            resolve_task_by_prefix(&tasks, &second.id.simple().to_string()).unwrap().id,
            second.id
        );

        // Two UUIDv7 IDs created back-to-back share a common hex prefix -> must fail as ambiguous.
        let shared = &first.id.to_string()[..6];
        let err = resolve_task_by_prefix(&tasks, shared).unwrap_err().to_string();
        assert!(err.contains("ambiguous"), "expected ambiguity error, got: {err}");
        assert!(err.contains("First task"));
        assert!(err.contains("Second task"));

        // Non-hex input is rejected cleanly.
        assert!(resolve_task_by_prefix(&tasks, "not-a-uuid!").is_err());
        assert!(resolve_task_by_prefix(&tasks, "ffffffff").is_err());
    }
}
