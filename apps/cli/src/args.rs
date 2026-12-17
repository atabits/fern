use std::path::PathBuf;

use fern_core::{Kind, Priority, Task};

use crate::error::CliError;

fn usage_error(message: impl Into<String>) -> CliError {
    CliError::Usage { message: message.into(), usage: None }
}

fn usage_error_with(message: impl Into<String>, usage: &'static str) -> CliError {
    CliError::Usage { message: message.into(), usage: Some(usage) }
}

pub const MAIN_USAGE: &str = "\
fern-cli — Command-line interface for Fern tasks

USAGE:
    fern-cli [GLOBAL OPTIONS] <COMMAND> [OPTIONS]

COMMANDS:
    add <text...>        Create a task or note (quick-add syntax: #tag, ^list, !1, tomorrow)
    list                 List tasks and notes (default: open tasks across visible lists)
    today                List tasks due today or overdue
    inbox                List tasks in Inbox
    get <id-or-prefix>   Show one task or note in full (including its notes)
    done <id-or-prefix>  Mark a task completed (advances repeating tasks)
    update <id-or-prefix> Change fields of a task or note
    delete <id-or-prefix> Move a task or note to the Trash
    search <query...>    Search tasks and notes by title, notes, location, or tags

GLOBAL OPTIONS:
    --json               Output machine-readable JSON to stdout
    --data-dir <PATH>    Override data directory (precedence over FERN_DATA_DIR)
    -V, --version        Print version information and exit (with --json: name, version, json_schema)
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
    -k, --kind <KIND>       task (default) or note; items added to a note list are notes
    --notes-file <PATH>     Read notes/Markdown body from a file ('-' reads stdin)
    --no-parse              Keep text literal without smart quick-add parsing
    --json                  Output created task as JSON";

const LIST_USAGE: &str = "\
USAGE:
    fern-cli list [OPTIONS]

OPTIONS:
    -l, --list <NAME>       Filter by list name/path (or 'inbox')
    -s, --status <STATUS>   Status filter: open (default), completed, all
    -t, --tag <TAG>         Filter by tag (case-insensitive)
    -k, --kind <KIND>       Item kind: all (default), task, note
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

const GET_USAGE: &str = "\
USAGE:
    fern-cli get [OPTIONS] <id-or-prefix>

OPTIONS:
    --json                  Output the item as a JSON object";

const DONE_USAGE: &str = "\
USAGE:
    fern-cli done [OPTIONS] <id-or-prefix>

OPTIONS:
    --json                  Output completion result as JSON";

const UPDATE_USAGE: &str = "\
USAGE:
    fern-cli update [OPTIONS] <id-or-prefix>

Changes only the given fields; everything else is kept.

OPTIONS:
    --title <TEXT>          New title (taken literally, no quick-add parsing)
    -n, --notes <TEXT>      Replace notes/Markdown body
    --notes-file <PATH>     Replace notes from a file ('-' reads stdin)
    -l, --list <NAME>       Move to list name/path (or 'inbox')
    --add-tag <TAG>         Add a tag (repeatable)
    --remove-tag <TAG>      Remove a tag (repeatable)
    --clear-tags            Remove all tags (applied before --add-tag)
    -p, --priority <LEVEL>  none|low|medium|high (or 0|3|2|1)
    -d, --due <DATE>        Due date (YYYY-MM-DD, today, tomorrow, ...)
    --clear-due             Remove the due date and time
    -k, --kind <KIND>       Convert to task or note
    --json                  Output the updated item as JSON";

const DELETE_USAGE: &str = "\
USAGE:
    fern-cli delete [OPTIONS] <id-or-prefix>

Moves the task or note (and its subtasks) to the Trash, like the desktop app.
Restore it from the Trash in Fern.

OPTIONS:
    --json                  Output the result as JSON";

const SEARCH_USAGE: &str = "\
USAGE:
    fern-cli search [OPTIONS] <query...>

OPTIONS:
    -s, --status <STATUS>   Status filter: all (default), open, completed
    -k, --kind <KIND>       Item kind: all (default), task, note
    --limit <N>             Maximum number of tasks to return
    --json                  Output matching tasks as JSON array";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusFilter {
    Open,
    Completed,
    All,
}

impl StatusFilter {
    fn parse(raw: &str) -> Result<Self, CliError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "open" | "active" => Ok(Self::Open),
            "completed" | "done" | "closed" => Ok(Self::Completed),
            "all" | "any" => Ok(Self::All),
            other => Err(usage_error(format!(
                "invalid --status value {other:?} (expected open, completed, or all)"
            ))),
        }
    }

    pub(crate) fn matches(self, task: &Task) -> bool {
        match self {
            Self::Open => !task.is_completed(),
            Self::Completed => task.is_completed(),
            Self::All => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindFilter {
    Task,
    Note,
    All,
}

impl KindFilter {
    fn parse(raw: &str) -> Result<Self, CliError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "task" => Ok(Self::Task),
            "note" => Ok(Self::Note),
            "all" => Ok(Self::All),
            other => Err(usage_error(format!(
                "invalid --kind value {other:?} (expected task, note, or all)"
            ))),
        }
    }

    pub(crate) fn matches(self, kind: Kind) -> bool {
        match self {
            Self::Task => kind == Kind::Task,
            Self::Note => kind == Kind::Note,
            Self::All => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotesInput {
    Text(String),
    File(PathBuf),
    Stdin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddOptions {
    pub text: String,
    pub list: Option<String>,
    pub priority: Option<Priority>,
    pub due: Option<String>,
    pub tags: Vec<String>,
    pub notes: Option<NotesInput>,
    pub kind: Option<Kind>,
    pub no_parse: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOptions {
    pub id_prefix: String,
    pub title: Option<String>,
    pub notes: Option<NotesInput>,
    pub list: Option<String>,
    pub add_tags: Vec<String>,
    pub remove_tags: Vec<String>,
    pub clear_tags: bool,
    pub priority: Option<Priority>,
    pub due: Option<String>,
    pub clear_due: bool,
    pub kind: Option<Kind>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListOptions {
    pub list: Option<String>,
    pub status: StatusFilter,
    pub kind: KindFilter,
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
    pub kind: KindFilter,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Add(AddOptions),
    List(ListOptions),
    Today(SimpleListOptions),
    Inbox(SimpleListOptions),
    Get { id_prefix: String },
    Done { id_prefix: String },
    Delete { id_prefix: String },
    Update(UpdateOptions),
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

fn parse_priority_flag(raw: &str) -> Result<Priority, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "0" => Ok(Priority::None),
        "low" | "l" | "3" => Ok(Priority::Low),
        "medium" | "med" | "m" | "2" => Ok(Priority::Medium),
        "high" | "h" | "1" => Ok(Priority::High),
        other => Err(usage_error(format!(
            "invalid --priority value {other:?} (expected none, low, medium, high, or 0..3)"
        ))),
    }
}

fn parse_limit_flag(raw: &str) -> Result<usize, CliError> {
    let value = raw.trim().parse::<usize>().map_err(|err| {
        usage_error(format!("invalid --limit value {raw:?}: {err}"))
    })?;
    if value == 0 {
        return Err(usage_error("--limit must be at least 1"));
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
) -> Result<String, CliError> {
    if let Some(v) = inline {
        return Ok(v.to_owned());
    }
    iter.next()
        .ok_or_else(|| usage_error(format!("{flag} requires a value")))
}

/// Returns true when `--json` appears before the first bare `--`.
pub fn wants_json(args: &[String]) -> bool {
    for arg in args {
        if arg == "--" {
            return false;
        }
        if arg == "--json" {
            return true;
        }
    }
    false
}

/// Parses command-line arguments (excluding `argv[0]`).
pub fn parse_args<I, S>(args: I) -> Result<CliArgs, CliError>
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
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                data_dir = Some(PathBuf::from(value));
            }
            "-h" | "--help" => {
                return Ok(CliArgs { json, data_dir, command: Command::Help(MAIN_USAGE) });
            }
            "-V" | "--version" => {
                if iter.any(|rest| rest == "--json") {
                    json = true;
                }
                return Ok(CliArgs { json, data_dir, command: Command::Version });
            }
            "help" => {
                let topic = iter.next();
                let usage = match topic.as_deref() {
                    Some("add") => ADD_USAGE,
                    Some("list") => LIST_USAGE,
                    Some("today") => TODAY_USAGE,
                    Some("inbox") => INBOX_USAGE,
                    Some("get") => GET_USAGE,
                    Some("done") => DONE_USAGE,
                    Some("update") => UPDATE_USAGE,
                    Some("delete") => DELETE_USAGE,
                    Some("search") => SEARCH_USAGE,
                    _ => MAIN_USAGE,
                };
                return Ok(CliArgs { json, data_dir, command: Command::Help(usage) });
            }
            s if s.starts_with('-') => {
                return Err(usage_error_with(format!("unknown option {arg:?}"), MAIN_USAGE));
            }
            _ => break arg,
        }
    };

    let command = match subcommand.as_str() {
        "add" => parse_add(iter, &mut json, &mut data_dir)?,
        "list" | "ls" => parse_list(iter, &mut json, &mut data_dir)?,
        "today" => parse_simple_list(iter, &mut json, &mut data_dir, TODAY_USAGE, true)?,
        "inbox" => parse_simple_list(iter, &mut json, &mut data_dir, INBOX_USAGE, false)?,
        "get" | "show" => parse_get(iter, &mut json, &mut data_dir)?,
        "done" | "complete" => parse_done(iter, &mut json, &mut data_dir)?,
        "update" | "edit" => parse_update(iter, &mut json, &mut data_dir)?,
        "delete" | "rm" | "trash" => parse_delete(iter, &mut json, &mut data_dir)?,
        "search" | "find" => parse_search(iter, &mut json, &mut data_dir)?,
        other => return Err(usage_error_with(format!("unknown command {other:?}"), MAIN_USAGE)),
    };

    Ok(CliArgs { json, data_dir, command })
}

fn parse_add(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut list = None;
    let mut priority = None;
    let mut due = None;
    let mut tags = Vec::new();
    let mut notes = None;
    let mut kind = None;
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
                    return Err(usage_error("--data-dir cannot be empty"));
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
                    return Err(usage_error("--tag cannot be empty"));
                }
                tags.push(cleaned.to_owned());
            }
            "-n" | "--notes" => {
                if notes.is_some() {
                    return Err(usage_error_with(
                        "--notes and --notes-file cannot be used together",
                        ADD_USAGE,
                    ));
                }
                notes = Some(NotesInput::Text(take_value(flag, inline, &mut iter)?));
            }
            "--notes-file" => {
                if notes.is_some() {
                    return Err(usage_error_with(
                        "--notes and --notes-file cannot be used together",
                        ADD_USAGE,
                    ));
                }
                let raw = take_value(flag, inline, &mut iter)?;
                notes = Some(if raw == "-" { NotesInput::Stdin } else { NotesInput::File(PathBuf::from(raw)) });
            }
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = Some(match raw.trim().to_ascii_lowercase().as_str() {
                    "task" => Kind::Task,
                    "note" => Kind::Note,
                    other => {
                        return Err(usage_error_with(
                            format!("invalid --kind value {other:?} for 'add' (expected task or note)"),
                            ADD_USAGE,
                        ));
                    }
                });
            }
            "--no-parse" => no_parse = true,
            s if s.starts_with('-') => {
                return Err(usage_error_with(format!("unknown option {arg:?} for 'add'"), ADD_USAGE));
            }
            _ => words.push(arg),
        }
    }

    let text = words.join(" ").trim().to_owned();
    if text.is_empty() {
        return Err(usage_error_with("task text is required", ADD_USAGE));
    }
    Ok(Command::Add(AddOptions {
        text,
        list,
        priority,
        due,
        tags,
        notes,
        kind,
        no_parse,
    }))
}

fn parse_list(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut list = None;
    let mut status = StatusFilter::Open;
    let mut kind = KindFilter::All;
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
                    return Err(usage_error("--data-dir cannot be empty"));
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
                    return Err(usage_error("--tag cannot be empty"));
                }
                tag = Some(cleaned.to_owned());
            }
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = KindFilter::parse(&raw)?;
            }
            "--all" => status = StatusFilter::All,
            "--limit" => {
                let raw = take_value(flag, inline, &mut iter)?;
                limit = Some(parse_limit_flag(&raw)?);
            }
            other => {
                return Err(usage_error_with(
                    format!("unknown argument {other:?} for 'list'"),
                    LIST_USAGE,
                ));
            }
        }
    }

    Ok(Command::List(ListOptions { list, status, kind, tag, limit }))
}

fn parse_simple_list(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
    usage: &'static str,
    is_today: bool,
) -> Result<Command, CliError> {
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
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "--all" | "--include-completed" => include_completed = true,
            "--limit" => {
                let raw = take_value(flag, inline, &mut iter)?;
                limit = Some(parse_limit_flag(&raw)?);
            }
            other => return Err(usage_error_with(format!("unknown argument {other:?}"), usage)),
        }
    }

    let opts = SimpleListOptions { include_completed, limit };
    Ok(if is_today { Command::Today(opts) } else { Command::Inbox(opts) })
}

fn parse_get(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut id_prefix: Option<String> = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(GET_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            s if s.starts_with('-') => {
                return Err(usage_error_with(
                    format!("unknown option {arg:?} for 'get'"),
                    GET_USAGE,
                ));
            }
            _ => {
                if id_prefix.is_some() {
                    return Err(usage_error_with(
                        format!("unexpected extra argument {arg:?} for 'get'"),
                        GET_USAGE,
                    ));
                }
                id_prefix = Some(arg);
            }
        }
    }

    let id_prefix = id_prefix
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| usage_error_with("task id or prefix is required", GET_USAGE))?;
    Ok(Command::Get { id_prefix })
}

fn parse_done(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut id_prefix: Option<String> = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(DONE_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            s if s.starts_with('-') => {
                return Err(usage_error_with(
                    format!("unknown option {arg:?} for 'done'"),
                    DONE_USAGE,
                ));
            }
            _ => {
                if id_prefix.is_some() {
                    return Err(usage_error_with(
                        format!("unexpected extra argument {arg:?} for 'done'"),
                        DONE_USAGE,
                    ));
                }
                id_prefix = Some(arg);
            }
        }
    }

    let id_prefix = id_prefix
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| usage_error_with("task id or prefix is required", DONE_USAGE))?;
    Ok(Command::Done { id_prefix })
}

fn parse_delete(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut id_prefix: Option<String> = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(DELETE_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            s if s.starts_with('-') => {
                return Err(usage_error_with(
                    format!("unknown option {arg:?} for 'delete'"),
                    DELETE_USAGE,
                ));
            }
            _ => {
                if id_prefix.is_some() {
                    return Err(usage_error_with(
                        format!("unexpected extra argument {arg:?} for 'delete'"),
                        DELETE_USAGE,
                    ));
                }
                id_prefix = Some(arg);
            }
        }
    }

    let id_prefix = id_prefix
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| usage_error_with("task id or prefix is required", DELETE_USAGE))?;
    Ok(Command::Delete { id_prefix })
}

fn parse_update(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut id_prefix: Option<String> = None;
    let mut title = None;
    let mut notes = None;
    let mut list = None;
    let mut add_tags = Vec::new();
    let mut remove_tags = Vec::new();
    let mut clear_tags = false;
    let mut priority = None;
    let mut due = None;
    let mut clear_due = false;
    let mut kind = None;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => return Ok(Command::Help(UPDATE_USAGE)),
            "--json" => *json = true,
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "--title" => {
                let raw = take_value(flag, inline, &mut iter)?;
                if raw.trim().is_empty() {
                    return Err(usage_error_with("--title cannot be empty", UPDATE_USAGE));
                }
                title = Some(raw);
            }
            "-n" | "--notes" => {
                if notes.is_some() {
                    return Err(usage_error_with(
                        "--notes and --notes-file cannot be used together",
                        UPDATE_USAGE,
                    ));
                }
                notes = Some(NotesInput::Text(take_value(flag, inline, &mut iter)?));
            }
            "--notes-file" => {
                if notes.is_some() {
                    return Err(usage_error_with(
                        "--notes and --notes-file cannot be used together",
                        UPDATE_USAGE,
                    ));
                }
                let raw = take_value(flag, inline, &mut iter)?;
                notes = Some(if raw == "-" { NotesInput::Stdin } else { NotesInput::File(PathBuf::from(raw)) });
            }
            "-l" | "--list" => list = Some(take_value(flag, inline, &mut iter)?),
            "--add-tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                let cleaned = raw.trim().trim_start_matches('#');
                if cleaned.is_empty() {
                    return Err(usage_error_with("--add-tag cannot be empty", UPDATE_USAGE));
                }
                add_tags.push(cleaned.to_owned());
            }
            "--remove-tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                let cleaned = raw.trim().trim_start_matches('#');
                if cleaned.is_empty() {
                    return Err(usage_error_with("--remove-tag cannot be empty", UPDATE_USAGE));
                }
                remove_tags.push(cleaned.to_owned());
            }
            "--clear-tags" => clear_tags = true,
            "-p" | "--priority" => {
                let raw = take_value(flag, inline, &mut iter)?;
                priority = Some(parse_priority_flag(&raw)?);
            }
            "-d" | "--due" => due = Some(take_value(flag, inline, &mut iter)?),
            "--clear-due" => clear_due = true,
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = Some(match raw.trim().to_ascii_lowercase().as_str() {
                    "task" => Kind::Task,
                    "note" => Kind::Note,
                    other => {
                        return Err(usage_error_with(
                            format!("invalid --kind value {other:?} for 'update' (expected task or note)"),
                            UPDATE_USAGE,
                        ));
                    }
                });
            }
            s if s.starts_with('-') => {
                return Err(usage_error_with(
                    format!("unknown option {arg:?} for 'update'"),
                    UPDATE_USAGE,
                ));
            }
            _ => {
                if id_prefix.is_some() {
                    return Err(usage_error_with(
                        format!("unexpected extra argument {arg:?} for 'update'"),
                        UPDATE_USAGE,
                    ));
                }
                id_prefix = Some(arg);
            }
        }
    }

    if due.is_some() && clear_due {
        return Err(usage_error_with(
            "--due and --clear-due cannot be used together",
            UPDATE_USAGE,
        ));
    }

    let id_prefix = id_prefix
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| usage_error_with("task id or prefix is required", UPDATE_USAGE))?;

    let has_update = title.is_some()
        || notes.is_some()
        || list.is_some()
        || !add_tags.is_empty()
        || !remove_tags.is_empty()
        || clear_tags
        || priority.is_some()
        || due.is_some()
        || clear_due
        || kind.is_some();
    if !has_update {
        return Err(usage_error_with(
            "nothing to update (give at least one of --title, --notes, --notes-file, --list, \
             --add-tag, --remove-tag, --clear-tags, --priority, --due, --clear-due, --kind)",
            UPDATE_USAGE,
        ));
    }

    Ok(Command::Update(UpdateOptions {
        id_prefix,
        title,
        notes,
        list,
        add_tags,
        remove_tags,
        clear_tags,
        priority,
        due,
        clear_due,
        kind,
    }))
}

fn parse_search(
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let mut status = StatusFilter::All;
    let mut kind = KindFilter::All;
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
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "-s" | "--status" => {
                let raw = take_value(flag, inline, &mut iter)?;
                status = StatusFilter::parse(&raw)?;
            }
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = KindFilter::parse(&raw)?;
            }
            "--limit" => {
                let raw = take_value(flag, inline, &mut iter)?;
                limit = Some(parse_limit_flag(&raw)?);
            }
            s if s.starts_with('-') => {
                return Err(usage_error_with(
                    format!("unknown option {arg:?} for 'search'"),
                    SEARCH_USAGE,
                ));
            }
            _ => words.push(arg),
        }
    }

    let query = words.join(" ").trim().to_owned();
    if query.is_empty() {
        return Err(usage_error_with("search query cannot be empty", SEARCH_USAGE));
    }
    Ok(Command::Search(SearchOptions { query, status, kind, limit }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wants_json_respects_bare_double_dash() {
        let on: Vec<String> = ["list", "--json"].iter().map(|s| s.to_string()).collect();
        assert!(wants_json(&on));
        let off: Vec<String> = ["add", "--", "--json"].iter().map(|s| s.to_string()).collect();
        assert!(!wants_json(&off));
    }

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
                kind: None,
                no_parse: false,
            })
        );
    }

    #[test]
    fn parse_args_version_honours_json_after_or_before_flag() {
        let after = parse_args(["--version", "--json"]).unwrap();
        assert!(after.json);
        assert_eq!(after.command, Command::Version);

        let before = parse_args(["--json", "-V"]).unwrap();
        assert!(before.json);
        assert_eq!(before.command, Command::Version);
    }

    #[test]
    fn parse_args_supports_kind_filter() {
        let list = parse_args(["list", "--kind", "note"]).unwrap();
        assert_eq!(list.command, Command::List(ListOptions {
            list: None,
            status: StatusFilter::Open,
            kind: KindFilter::Note,
            tag: None,
            limit: None,
        }));

        let search = parse_args(["search", "--kind=task", "foo"]).unwrap();
        assert_eq!(search.command, Command::Search(SearchOptions {
            query: "foo".into(),
            status: StatusFilter::All,
            kind: KindFilter::Task,
            limit: None,
        }));

        let err = parse_args(["list", "--kind", "bogus"]).unwrap_err();
        assert!(err.to_string().contains("invalid --kind value \"bogus\""));
    }

    #[test]
    fn parse_add_supports_kind_and_notes_file() {
        let add = parse_args(["add", "--kind", "note", "--notes-file", "-", "Title"]).unwrap();
        assert_eq!(
            add.command,
            Command::Add(AddOptions {
                text: "Title".into(),
                list: None,
                priority: None,
                due: None,
                tags: Vec::new(),
                notes: Some(NotesInput::Stdin),
                kind: Some(Kind::Note),
                no_parse: false,
            })
        );

        let err = parse_args(["add", "--notes", "a", "--notes-file", "b", "X"]).unwrap_err();
        assert!(err.to_string().contains("--notes and --notes-file cannot be used together"));

        let err = parse_args(["add", "--kind", "all", "X"]).unwrap_err();
        assert!(err.to_string().contains("invalid --kind value \"all\" for 'add'"));
    }

    #[test]
    fn parse_get_supports_id_prefix_json_and_show_alias() {
        let get = parse_args(["get", "abc", "--json"]).unwrap();
        assert!(get.json);
        assert_eq!(get.command, Command::Get { id_prefix: "abc".into() });

        let show = parse_args(["show", "abc"]).unwrap();
        assert!(!show.json);
        assert_eq!(show.command, Command::Get { id_prefix: "abc".into() });

        let missing = parse_args(["get"]).unwrap_err();
        assert!(matches!(missing, CliError::Usage { .. }));

        let extra = parse_args(["get", "a", "b"]).unwrap_err();
        assert!(matches!(extra, CliError::Usage { .. }));
    }

    #[test]
    fn parse_delete_supports_id_prefix_json_and_aliases() {
        let delete = parse_args(["delete", "abc"]).unwrap();
        assert!(!delete.json);
        assert_eq!(delete.command, Command::Delete { id_prefix: "abc".into() });

        let rm = parse_args(["rm", "abc", "--json"]).unwrap();
        assert!(rm.json);
        assert_eq!(rm.command, Command::Delete { id_prefix: "abc".into() });

        let trash = parse_args(["trash", "abc"]).unwrap();
        assert!(!trash.json);
        assert_eq!(trash.command, Command::Delete { id_prefix: "abc".into() });

        let missing = parse_args(["delete"]).unwrap_err();
        assert!(matches!(missing, CliError::Usage { .. }));
    }

    #[test]
    fn parse_update_supports_all_flags_and_edit_alias() {
        let update = parse_args([
            "update",
            "abc",
            "--title",
            "New title #literal",
            "--notes-file",
            "-",
            "-l",
            "Work/Sub",
            "--add-tag",
            "#one",
            "--add-tag",
            "two",
            "--remove-tag",
            "old",
            "--clear-tags",
            "-p",
            "high",
            "-d",
            "2026-12-20",
            "--kind",
            "note",
            "--json",
        ])
        .unwrap();
        assert!(update.json);
        assert_eq!(
            update.command,
            Command::Update(UpdateOptions {
                id_prefix: "abc".into(),
                title: Some("New title #literal".into()),
                notes: Some(NotesInput::Stdin),
                list: Some("Work/Sub".into()),
                add_tags: vec!["one".into(), "two".into()],
                remove_tags: vec!["old".into()],
                clear_tags: true,
                priority: Some(Priority::High),
                due: Some("2026-12-20".into()),
                clear_due: false,
                kind: Some(Kind::Note),
            })
        );

        let edit = parse_args(["edit", "abc", "--notes", "body", "--clear-due"]).unwrap();
        assert_eq!(
            edit.command,
            Command::Update(UpdateOptions {
                id_prefix: "abc".into(),
                title: None,
                notes: Some(NotesInput::Text("body".into())),
                list: None,
                add_tags: Vec::new(),
                remove_tags: Vec::new(),
                clear_tags: false,
                priority: None,
                due: None,
                clear_due: true,
                kind: None,
            })
        );
    }

    #[test]
    fn parse_update_reports_usage_errors_with_update_usage() {
        let check = |args: &[&str], expected: &str| {
            let err = parse_args(args.iter().copied()).unwrap_err();
            let CliError::Usage { message, usage } = &err else {
                panic!("expected usage error for {args:?}, got: {err}");
            };
            assert!(message.contains(expected), "missing {expected:?} in {message:?}");
            assert_eq!(*usage, Some(UPDATE_USAGE));
        };

        check(&["update"], "task id or prefix is required");
        check(
            &["update", "abc", "x", "--clear-tags"],
            "unexpected extra argument \"x\" for 'update'",
        );
        check(
            &["update", "abc", "--notes", "a", "--notes-file", "b"],
            "--notes and --notes-file cannot be used together",
        );
        check(
            &["update", "abc", "--due", "today", "--clear-due"],
            "--due and --clear-due cannot be used together",
        );
        check(&["update", "abc", "--title", "  "], "--title cannot be empty");
        check(
            &["update", "abc"],
            "nothing to update (give at least one of --title, --notes, --notes-file, --list, \
             --add-tag, --remove-tag, --clear-tags, --priority, --due, --clear-due, --kind)",
        );
    }
}
