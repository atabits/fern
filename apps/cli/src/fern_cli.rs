//! `fern-cli`: command-line interface for Fern tasks, lists, and local SQLite data.

pub mod ipc;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use chrono::{Local, NaiveDate};
use fern_core::list_tree::ListTree;
use fern_core::quick_add::{Recognition, list_match_candidates, parse_quick_add_with_horizons, resolve_list_id};
use fern_core::{Id, List, Priority, Store, Task, TaskDraft, View};
use serde::Serialize;

const PORTABLE_MARKER: &str = ".portable";
const PORTABLE_PROFILE: &str = "Data";

pub const MAIN_USAGE: &str = "\
fern-cli — Command-line interface for Fern tasks

USAGE:
    fern-cli [GLOBAL OPTIONS] <COMMAND> [OPTIONS]

COMMANDS:
    add <text...>        Create a task (supports quick-add syntax: #tag, ^list, !1, tomorrow)
    list                 List tasks (default: open tasks across visible lists)
    today                List tasks due today or overdue
    inbox                List tasks in Inbox
    done <id-or-prefix>  Mark a task completed (advances repeating tasks)
    search <query...>    Search tasks by title, notes, location, or tags

GLOBAL OPTIONS:
    --json               Output machine-readable JSON to stdout
    --data-dir <PATH>    Override data directory (precedence over FERN_DATA_DIR)
    -V, --version        Print version information and exit
    -h, --help           Print help information and exit

ENVIRONMENT:
    FERN_DATA_DIR        Directory containing tasks.db (defaults to standard Fern data dir)";

const ADD_USAGE: &str = "\
USAGE:
    fern-cli add [OPTIONS] <text...>

OPTIONS:
    -l, --list <NAME>       Target list name/path (or 'inbox')
    -p, --priority <LEVEL>  Priority: none|low|medium|high (or 0|3|2|1)
    -d, --due <DATE>        Due date (YYYY-MM-DD, today, tomorrow, ...)
    -t, --tag <TAG>         Add tag (repeatable)
    -n, --notes <TEXT>      Task notes
    --no-parse              Keep text literal without smart quick-add parsing
    --json                  Output created task as JSON";

const LIST_USAGE: &str = "\
USAGE:
    fern-cli list [OPTIONS]

OPTIONS:
    -l, --list <NAME>       Filter by list name/path (or 'inbox')
    -s, --status <STATUS>   Status filter: open (default), completed, all
    -t, --tag <TAG>         Filter by tag (case-insensitive)
    --limit <N>             Maximum number of tasks to return
    --json                  Output tasks as JSON array";

const TODAY_USAGE: &str = "\
USAGE:
    fern-cli today [OPTIONS]

OPTIONS:
    --all, --include-completed  Include tasks completed today
    --limit <N>                 Maximum number of tasks to return
    --json                      Output tasks as JSON array";

const INBOX_USAGE: &str = "\
USAGE:
    fern-cli inbox [OPTIONS]

OPTIONS:
    --all, --include-completed  Include completed Inbox tasks
    --limit <N>                 Maximum number of tasks to return
    --json                      Output tasks as JSON array";

const DONE_USAGE: &str = "\
USAGE:
    fern-cli done [OPTIONS] <id-or-prefix>

OPTIONS:
    --json                  Output completion result as JSON";

const SEARCH_USAGE: &str = "\
USAGE:
    fern-cli search [OPTIONS] <query...>

OPTIONS:
    -s, --status <STATUS>   Status filter: all (default), open, completed
    --limit <N>             Maximum number of tasks to return
    --json                  Output matching tasks as JSON array";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusFilter {
    Open,
    Completed,
    All,
}

impl StatusFilter {
    fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "open" | "active" => Ok(Self::Open),
            "completed" | "done" | "closed" => Ok(Self::Completed),
            "all" | "any" => Ok(Self::All),
            other => bail!("invalid --status value {other:?} (expected open, completed, or all)"),
        }
    }

    fn matches(self, task: &Task) -> bool {
        match self {
            Self::Open => !task.is_completed(),
            Self::Completed => task.is_completed(),
            Self::All => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddOptions {
    pub text: String,
    pub list: Option<String>,
    pub priority: Option<Priority>,
    pub due: Option<String>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    pub no_parse: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListOptions {
    pub list: Option<String>,
    pub status: StatusFilter,
    pub tag: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimpleListOptions {
    pub include_completed: bool,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    pub query: String,
    pub status: StatusFilter,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Add(AddOptions),
    List(ListOptions),
    Today(SimpleListOptions),
    Inbox(SimpleListOptions),
    Done { id_prefix: String },
    Search(SearchOptions),
    Help(&'static str),
    Version,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliArgs {
    pub json: bool,
    pub data_dir: Option<PathBuf>,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TaskSummary {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub status: &'static str,
    pub completed: bool,
    pub priority: Priority,
    pub list_id: Option<String>,
    pub list_name: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub end_date: Option<String>,
    pub deadline: Option<String>,
    pub repeat: Option<String>,
    pub tags: Vec<String>,
    pub location: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub modified_at: Option<i64>,
}

impl TaskSummary {
    pub fn from_task(task: &Task, list_names: &HashMap<Id, String>) -> Self {
        let status = if task.is_wont_do() {
            "wont_do"
        } else if task.is_completed() {
            "completed"
        } else if task.is_in_progress() {
            "in_progress"
        } else {
            "open"
        };
        Self {
            id: task.id.to_string(),
            title: task.title.clone(),
            notes: task.notes.clone(),
            status,
            completed: task.is_completed(),
            priority: task.priority,
            list_id: task.list_id.map(|id| id.to_string()),
            list_name: task.list_id.and_then(|id| list_names.get(&id).cloned()),
            due_date: task.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
            due_time: task.due_time.map(|t| t.format("%H:%M").to_string()),
            end_date: task.end_date.map(|d| d.format("%Y-%m-%d").to_string()),
            deadline: task.deadline.map(|d| d.format("%Y-%m-%d").to_string()),
            repeat: task.repeat.as_ref().map(ToString::to_string),
            tags: task.tags.clone(),
            location: task.location.clone(),
            created_at: task.created_at,
            completed_at: task.completed_at,
            modified_at: task.modified_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DoneResult {
    pub id: String,
    pub title: String,
    pub completed: bool,
    pub already_completed: bool,
    pub repeated: bool,
    pub completed_copy_id: Option<String>,
    pub next_due_date: Option<String>,
    pub task: TaskSummary,
}

fn parse_priority_flag(raw: &str) -> Result<Priority> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "0" => Ok(Priority::None),
        "low" | "l" | "3" => Ok(Priority::Low),
        "medium" | "med" | "m" | "2" => Ok(Priority::Medium),
        "high" | "h" | "1" => Ok(Priority::High),
        other => bail!("invalid --priority value {other:?} (expected none, low, medium, high, or 0..3)"),
    }
}

fn parse_limit_flag(raw: &str) -> Result<usize> {
    let value = raw
        .trim()
        .parse::<usize>()
        .with_context(|| format!("invalid --limit value {raw:?}"))?;
    if value == 0 {
        bail!("--limit must be at least 1");
    }
    Ok(value)
}

fn split_flag_value(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((flag, val)) => (flag, Some(val)),
        None => (arg, None),
    }
}

fn take_value(
    flag: &str,
    inline: Option<&str>,
    iter: &mut std::vec::IntoIter<String>,
) -> Result<String> {
    if let Some(v) = inline {
        return Ok(v.to_owned());
    }
    iter.next()
        .with_context(|| format!("{flag} requires a value"))
}

/// Parses command-line arguments (excluding `argv[0]`).
pub fn parse_args<I, S>(args: I) -> Result<CliArgs>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let raw: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut iter = raw.into_iter();
    let mut json = false;
    let mut data_dir: Option<PathBuf> = None;

    let subcommand = loop {
        let Some(arg) = iter.next() else {
            return Ok(CliArgs { json, data_dir, command: Command::Help(MAIN_USAGE) });
        };
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "--json" => json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    bail!("--data-dir cannot be empty");
                }
                data_dir = Some(PathBuf::from(value));
            }
            "-h" | "--help" => {
                return Ok(CliArgs { json, data_dir, command: Command::Help(MAIN_USAGE) });
            }
            "-V" | "--version" => {
                return Ok(CliArgs { json, data_dir, command: Command::Version });
            }
            "help" => {
                let topic = iter.next();
                let usage = match topic.as_deref() {
                    Some("add") => ADD_USAGE,
                    Some("list") => LIST_USAGE,
                    Some("today") => TODAY_USAGE,
                    Some("inbox") => INBOX_USAGE,
                    Some("done") => DONE_USAGE,
                    Some("search") => SEARCH_USAGE,
                    _ => MAIN_USAGE,
                };
                return Ok(CliArgs { json, data_dir, command: Command::Help(usage) });
            }
            s if s.starts_with('-') => {
                bail!("unknown option {arg:?}\n\n{MAIN_USAGE}");
            }
            _ => break arg,
        }
    };

    let command = match subcommand.as_str() {
        "add" => parse_add(iter, &mut json, &mut data_dir)?,
        "list" | "ls" => parse_list(iter, &mut json, &mut data_dir)?,
        "today" => parse_simple_list(iter, &mut json, &mut data_dir, TODAY_USAGE, true)?,
        "inbox" => parse_simple_list(iter, &mut json, &mut data_dir, INBOX_USAGE, false)?,
        "done" | "complete" => parse_done(iter, &mut json, &mut data_dir)?,
        "search" | "find" => parse_search(iter, &mut json, &mut data_dir)?,
        other => bail!("unknown command {other:?}\n\n{MAIN_USAGE}"),
    };

    Ok(CliArgs { json, data_dir, command })
}

fn parse_add(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command> {
    let mut list = None;
    let mut priority = None;
    let mut due = None;
    let mut tags = Vec::new();
    let mut notes = None;
    let mut no_parse = false;
    let mut words = Vec::new();
    let mut literal = false;

    while let Some(arg) = iter.next() {
        if literal {
            words.push(arg);
            continue;
        }
        if arg == "--" {
            literal = true;
            continue;
        }
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(ADD_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    bail!("--data-dir cannot be empty");
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "-l" | "--list" => list = Some(take_value(flag, inline, &mut iter)?),
            "-p" | "--priority" => {
                let raw = take_value(flag, inline, &mut iter)?;
                priority = Some(parse_priority_flag(&raw)?);
            }
            "-d" | "--due" => due = Some(take_value(flag, inline, &mut iter)?),
            "-t" | "--tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                let cleaned = raw.trim().trim_start_matches('#');
                if cleaned.is_empty() {
                    bail!("--tag cannot be empty");
                }
                tags.push(cleaned.to_owned());
            }
            "-n" | "--notes" => notes = Some(take_value(flag, inline, &mut iter)?),
            "--no-parse" => no_parse = true,
            s if s.starts_with('-') => bail!("unknown option {arg:?} for 'add'\n\n{ADD_USAGE}"),
            _ => words.push(arg),
        }
    }

    let text = words.join(" ").trim().to_owned();
    if text.is_empty() {
        bail!("task text is required\n\n{ADD_USAGE}");
    }
    Ok(Command::Add(AddOptions {
        text,
        list,
        priority,
        due,
        tags,
        notes,
        no_parse,
    }))
}

fn parse_list(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command> {
    let mut list = None;
    let mut status = StatusFilter::Open;
    let mut tag = None;
    let mut limit = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(LIST_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    bail!("--data-dir cannot be empty");
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "-l" | "--list" => list = Some(take_value(flag, inline, &mut iter)?),
            "-s" | "--status" => {
                let raw = take_value(flag, inline, &mut iter)?;
                status = StatusFilter::parse(&raw)?;
            }
            "-t" | "--tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                let cleaned = raw.trim().trim_start_matches('#');
                if cleaned.is_empty() {
                    bail!("--tag cannot be empty");
                }
                tag = Some(cleaned.to_owned());
            }
            "--all" => status = StatusFilter::All,
            "--limit" => {
                let raw = take_value(flag, inline, &mut iter)?;
                limit = Some(parse_limit_flag(&raw)?);
            }
            other => bail!("unknown argument {other:?} for 'list'\n\n{LIST_USAGE}"),
        }
    }

    Ok(Command::List(ListOptions { list, status, tag, limit }))
}

fn parse_simple_list(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
    usage: &'static str,
    is_today: bool,
) -> Result<Command> {
    let mut include_completed = false;
    let mut limit = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(usage)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    bail!("--data-dir cannot be empty");
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "--all" | "--include-completed" => include_completed = true,
            "--limit" => {
                let raw = take_value(flag, inline, &mut iter)?;
                limit = Some(parse_limit_flag(&raw)?);
            }
            other => bail!("unknown argument {other:?}\n\n{usage}"),
        }
    }

    let opts = SimpleListOptions { include_completed, limit };
    Ok(if is_today { Command::Today(opts) } else { Command::Inbox(opts) })
}

fn parse_done(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command> {
    let mut id_prefix: Option<String> = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(DONE_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    bail!("--data-dir cannot be empty");
                }
                *data_dir = Some(PathBuf::from(value));
            }
            s if s.starts_with('-') => bail!("unknown option {arg:?} for 'done'\n\n{DONE_USAGE}"),
            _ => {
                if id_prefix.is_some() {
                    bail!("unexpected extra argument {arg:?} for 'done'\n\n{DONE_USAGE}");
                }
                id_prefix = Some(arg);
            }
        }
    }

    let id_prefix = id_prefix
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .with_context(|| format!("task id or prefix is required\n\n{DONE_USAGE}"))?;
    Ok(Command::Done { id_prefix })
}

fn parse_search(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command> {
    let mut status = StatusFilter::All;
    let mut limit = None;
    let mut words = Vec::new();
    let mut literal = false;

    while let Some(arg) = iter.next() {
        if literal {
            words.push(arg);
            continue;
        }
        if arg == "--" {
            literal = true;
            continue;
        }
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(SEARCH_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    bail!("--data-dir cannot be empty");
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "-s" | "--status" => {
                let raw = take_value(flag, inline, &mut iter)?;
                status = StatusFilter::parse(&raw)?;
            }
            "--limit" => {
                let raw = take_value(flag, inline, &mut iter)?;
                limit = Some(parse_limit_flag(&raw)?);
            }
            s if s.starts_with('-') => {
                bail!("unknown option {arg:?} for 'search'\n\n{SEARCH_USAGE}");
            }
            _ => words.push(arg),
        }
    }

    let query = words.join(" ").trim().to_owned();
    if query.is_empty() {
        bail!("search query cannot be empty\n\n{SEARCH_USAGE}");
    }
    Ok(Command::Search(SearchOptions { query, status, limit }))
}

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
) -> Result<PathBuf> {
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
            bail!("A profile restore is pending. Open Fern Desktop to finish it before using fern-cli.");
        }
    }
    let path = data_dir.join("tasks.db");
    if !path.try_exists()? {
        for suffix in ["-wal", "-shm", "-journal"] {
            if data_dir.join(format!("tasks.db{suffix}")).try_exists()? {
                bail!("tasks.db is missing but tasks.db{suffix} is present. Check the profile before using fern-cli.");
            }
        }
    }
    Ok(path)
}

fn open_existing_store(data_dir: &Path) -> Result<Option<Store>> {
    let path = checked_database_path(data_dir)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(Store::open(&path).with_context(|| {
        format!("failed to open Fern database at {}", path.display())
    })?))
}

fn open_or_create_store(data_dir: &Path) -> Result<Store> {
    std::fs::create_dir_all(data_dir)
        .with_context(|| format!("cannot create data directory {}", data_dir.display()))?;
    let path = checked_database_path(data_dir)?;
    Store::open(&path)
        .with_context(|| format!("failed to open Fern database at {}", path.display()))
}

fn build_list_name_map(lists: &[List]) -> HashMap<Id, String> {
    let tree = ListTree::build(lists);
    lists
        .iter()
        .map(|l| (l.id, tree.path_label(l.id, "/")))
        .collect()
}

fn resolve_list_target(raw: &str, lists: &[List]) -> Result<Option<Id>> {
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
    bail!("list {trimmed:?} not found");
}

fn parse_due_flag(raw: &str, today: NaiveDate) -> Result<(NaiveDate, Option<chrono::NaiveTime>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("--due cannot be empty");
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
        _ => bail!("invalid --due date {trimmed:?} (try YYYY-MM-DD, today, or tomorrow)"),
    }
}

/// Resolves a task by exact UUID or unambiguous UUID prefix (with or without dashes).
pub fn resolve_task_by_prefix<'a>(tasks: &'a [Task], raw_prefix: &str) -> Result<&'a Task> {
    let trimmed = raw_prefix.trim();
    if trimmed.is_empty() {
        bail!("task id or prefix cannot be empty");
    }
    if !trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        bail!("invalid task id or prefix {trimmed:?}");
    }
    let normalized = trimmed.to_ascii_lowercase();
    let compact: String = normalized.chars().filter(|&c| c != '-').collect();
    if compact.is_empty() {
        bail!("invalid task id or prefix {trimmed:?}");
    }

    if let Ok(exact_id) = Id::parse_str(&normalized) {
        return tasks
            .iter()
            .find(|t| !t.is_deleted() && t.id == exact_id)
            .with_context(|| format!("no task matching {trimmed:?}"));
    }

    let matches: Vec<&Task> = tasks
        .iter()
        .filter(|t| {
            if t.is_deleted() {
                return false;
            }
            let hyphenated = t.id.to_string();
            let simple = t.id.simple().to_string();
            hyphenated.starts_with(&normalized) || simple.starts_with(&compact)
        })
        .collect();

    match matches.as_slice() {
        [] => bail!("no task matching {trimmed:?}"),
        [only] => Ok(*only),
        many => {
            let mut msg = format!(
                "ambiguous task id prefix {trimmed:?} matches {} tasks:",
                many.len()
            );
            for candidate in many.iter().take(5) {
                msg.push_str(&format!("\n  {}  {}", candidate.id, candidate.title));
            }
            if many.len() > 5 {
                msg.push_str(&format!("\n  ... and {} more", many.len() - 5));
            }
            bail!("{msg}");
        }
    }
}

/// Computes a compact display ID prefix (at least 8 chars) that uniquely distinguishes every task
/// in `tasks` even when multiple UUIDv7 IDs share the same millisecond timestamp prefix.
fn unique_display_prefix_len(ids: &[String]) -> usize {
    const MIN_PREFIX: usize = 8;
    let Some(max_len) = ids.iter().map(String::len).max() else {
        return MIN_PREFIX;
    };
    let mut len = MIN_PREFIX.min(max_len);
    while len < max_len {
        let mut seen = std::collections::HashSet::with_capacity(ids.len());
        let all_unique = ids.iter().all(|id| seen.insert(&id[..len.min(id.len())]));
        if all_unique {
            break;
        }
        len = (len + 4).min(max_len);
    }
    len
}

fn format_task_line(task: &TaskSummary, prefix_len: usize) -> String {
    let check = match task.status {
        "completed" => "[x]",
        "wont_do" => "[-]",
        "in_progress" => "[~]",
        _ => "[ ]",
    };
    let short_id = &task.id[..prefix_len.min(task.id.len())];
    let mut parts = vec![format!("{check} {short_id}  {}", task.title)];
    match task.priority {
        Priority::High => parts.push("!high".to_owned()),
        Priority::Medium => parts.push("!med".to_owned()),
        Priority::Low => parts.push("!low".to_owned()),
        Priority::None => {}
    }
    if let Some(list) = &task.list_name {
        parts.push(format!("^{list}"));
    }
    if let Some(due) = &task.due_date {
        match &task.due_time {
            Some(time) => parts.push(format!("due:{due} {time}")),
            None => parts.push(format!("due:{due}")),
        }
    }
    if let Some(dl) = &task.deadline {
        parts.push(format!("deadline:{dl}"));
    }
    for tag in &task.tags {
        parts.push(format!("#{tag}"));
    }
    parts.join("  ")
}

fn write_tasks_output(store: Option<&Store>, tasks: &[TaskSummary], json: bool, out: &mut impl Write) -> Result<()> {
    if json {
        serde_json::to_writer_pretty(&mut *out, tasks)?;
        writeln!(out)?;
        return Ok(());
    }
    if tasks.is_empty() {
        writeln!(out, "No tasks.")?;
        return Ok(());
    }
    // Filtering or limiting the result cannot narrow the namespace used by `done`.
    let ids: Vec<String> = store.context("missing task store")?.non_deleted_task_ids()?
        .into_iter().map(|id| id.to_string()).collect();
    let prefix_len = unique_display_prefix_len(&ids);
    for task in tasks {
        writeln!(out, "{}", format_task_line(task, prefix_len))?;
    }
    Ok(())
}

/// Executes a parsed `CliArgs` command, writing output exclusively to `out`.
pub fn run(args: CliArgs, out: &mut impl Write) -> Result<()> {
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
) -> Result<()> {
    match command {
        Command::Help(usage) => {
            writeln!(out, "{usage}")?;
            Ok(())
        }
        Command::Version => {
            writeln!(out, "fern-cli {}", env!("CARGO_PKG_VERSION"))?;
            Ok(())
        }
        Command::Add(opts) => {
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
                bail!("task title cannot be empty");
            }
            if let Some(raw_list) = opts.list.as_deref() {
                draft.list_id = resolve_list_target(raw_list, &lists)?;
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
            if let Some(notes) = opts.notes {
                draft.notes = notes;
            }
            for tag in opts.tags {
                if !draft.tags.iter().any(|existing| existing.eq_ignore_ascii_case(&tag)) {
                    draft.tags.push(tag);
                }
            }

            draft.anchor_undated_repeat(today);
            let created = store.create_task(draft, !preferences.task_defaults.add_to_bottom)?;
            if notify_ipc {
                let _ = ipc::notify_desktop_reload(data_dir);
            }
            let list_names = build_list_name_map(&lists);
            let summary = TaskSummary::from_task(&created, &list_names);
            if json {
                serde_json::to_writer_pretty(&mut *out, &summary)?;
                writeln!(out)?;
            } else {
                writeln!(out, "Added {}", format_task_line(&summary, summary.id.len()))?;
            }
            Ok(())
        }
        Command::List(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                if let Some(raw_list) = opts.list.as_deref()
                    && !raw_list.trim().eq_ignore_ascii_case("inbox")
                {
                    bail!("list {:?} not found", raw_list.trim());
                }
                return write_tasks_output(None, &[], json, out);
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
            tasks.retain(|t| opts.status.matches(t));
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
            write_tasks_output(Some(&store), &summaries, json, out)
        }
        Command::Today(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                return write_tasks_output(None, &[], json, out);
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
            write_tasks_output(Some(&store), &summaries, json, out)
        }
        Command::Inbox(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                return write_tasks_output(None, &[], json, out);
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
            write_tasks_output(Some(&store), &summaries, json, out)
        }
        Command::Done { id_prefix } => {
            let Some(store) = open_existing_store(data_dir)? else {
                bail!("no task matching {id_prefix:?}");
            };
            let tasks = store.tasks()?;
            let target = resolve_task_by_prefix(&tasks, &id_prefix)?.clone();
            let lists = store.lists()?;
            let list_names = build_list_name_map(&lists);

            let (already_completed, completed_copy_id, updated) = if target.is_completed() {
                (true, None, target)
            } else {
                let copy = store.complete(target.id, true)?;
                if notify_ipc {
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
                next_due_date: next_due_date.clone(),
                task: summary,
            };
            if json {
                serde_json::to_writer_pretty(&mut *out, &result)?;
                writeln!(out)?;
            } else if already_completed {
                writeln!(out, "Already completed {}  {}", result.id, result.title)?;
            } else if let Some(next_due) = next_due_date {
                writeln!(
                    out,
                    "Completed {}  {} (next due: {next_due})",
                    result.id,
                    result.title
                )?;
            } else {
                writeln!(out, "Completed {}  {}", result.id, result.title)?;
            }
            Ok(())
        }
        Command::Search(opts) => {
            let Some(store) = open_existing_store(data_dir)? else {
                return write_tasks_output(None, &[], json, out);
            };
            let lists = store.lists()?;
            let mut tasks = store.tasks_in(&View::Search(opts.query), today)?;
            tasks.retain(|t| opts.status.matches(t));
            if let Some(limit) = opts.limit {
                tasks.truncate(limit);
            }
            let list_names = build_list_name_map(&lists);
            let summaries: Vec<TaskSummary> =
                tasks.iter().map(|t| TaskSummary::from_task(t, &list_names)).collect();
            write_tasks_output(Some(&store), &summaries, json, out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_supports_global_flags_before_and_after_subcommand() {
        let before = parse_args(["--json", "--data-dir", "/tmp/fern-a", "today"]).unwrap();
        assert!(before.json);
        assert_eq!(before.data_dir, Some(PathBuf::from("/tmp/fern-a")));
        assert_eq!(
            before.command,
            Command::Today(SimpleListOptions { include_completed: false, limit: None })
        );

        let after = parse_args(["inbox", "--json", "--all", "--limit=5"]).unwrap();
        assert!(after.json);
        assert_eq!(
            after.command,
            Command::Inbox(SimpleListOptions { include_completed: true, limit: Some(5) })
        );

        let add = parse_args([
            "add",
            "--list",
            "Work",
            "-p",
            "high",
            "--due=2026-12-20",
            "-t",
            "#ops",
            "Ship",
            "release",
        ])
        .unwrap();
        assert_eq!(
            add.command,
            Command::Add(AddOptions {
                text: "Ship release".into(),
                list: Some("Work".into()),
                priority: Some(Priority::High),
                due: Some("2026-12-20".into()),
                tags: vec!["ops".into()],
                notes: None,
                no_parse: false,
            })
        );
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

    #[test]
    fn unique_display_prefix_expands_when_uuidv7_timestamps_collide() {
        let ids = vec![
            "019b1234-5678-7000-8000-000000000001".to_owned(),
            "019b1234-5678-7001-8000-000000000002".to_owned(),
        ];
        let len = unique_display_prefix_len(&ids);
        assert!(len >= 18);
        assert_ne!(&ids[0][..len], &ids[1][..len]);
    }
}
