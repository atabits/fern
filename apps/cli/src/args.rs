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
    lists                Show lists and subprojects with item counts
    tags                 Show tags in use with item counts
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
    --parent <id-or-prefix> Create a subtask in the parent's list and section
    -p, --priority <LEVEL>  Priority: none|low|medium|high (or 0|3|2|1)
    -d, --due <DATE>        Due date (YYYY-MM-DD, today, tomorrow, ...)
    -t, --tag <TAG>         Add tag (repeatable)
    -n, --notes <TEXT>      Task notes ('-' reads stdin)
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

const LISTS_USAGE: &str = "\
USAGE:
    fern-cli lists [OPTIONS]

Show task and note lists with their paths, open tasks and total items.

OPTIONS:
    --include-archived      Include archived lists and their subprojects
    --json                  Output lists as a JSON array";

const TAGS_USAGE: &str = "\
USAGE:
    fern-cli tags [OPTIONS]

Show tags on non-trashed items with counts of open tasks and total items.

OPTIONS:
    --json                  Output tags as a JSON array";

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
    -n, --notes <TEXT>      Replace notes/Markdown body ('-' reads stdin)
    --notes-file <PATH>     Replace notes from a file ('-' reads stdin)
    -l, --list <NAME>       Move to list name/path (or 'inbox')
    --parent <id-or-prefix> Move the task and its subtasks under a parent
    --clear-parent          Make the task top-level in its current list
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
    pub parent: Option<String>,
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
    pub parent: Option<String>,
    pub clear_parent: bool,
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
    Lists { include_archived: bool },
    Tags,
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

fn parse_item_kind(raw: &str, command: &str, usage: &'static str) -> Result<Kind, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "task" => Ok(Kind::Task),
        "note" => Ok(Kind::Note),
        other => Err(usage_error_with(
            format!("invalid --kind value {other:?} for '{command}' (expected task or note)"),
            usage,
        )),
    }
}

fn notes_file_input(raw: String) -> NotesInput {
    if raw == "-" { NotesInput::Stdin } else { NotesInput::File(PathBuf::from(raw)) }
}

fn notes_text_input(raw: String, inline: Option<&str>) -> NotesInput {
    // Separate `--notes -` reads stdin; `--notes=-` stays a literal hyphen.
    if inline.is_none() && raw == "-" { NotesInput::Stdin } else { NotesInput::Text(raw) }
}

fn clean_tag_flag(
    raw: &str,
    flag: &str,
    usage: Option<&'static str>,
) -> Result<String, CliError> {
    let filtered: String = raw.chars().filter(|c| !c.is_ascii_control()).collect();
    let cleaned = filtered.trim().trim_start_matches('#').trim();
    if cleaned.is_empty() {
        let message = format!("{flag} cannot be empty");
        return Err(match usage {
            Some(usage) => usage_error_with(message, usage),
            None => usage_error(message),
        });
    }
    Ok(cleaned.to_owned())
}

fn set_notes_input(
    slot: &mut Option<NotesInput>,
    input: NotesInput,
    usage: &'static str,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(usage_error_with(
            "--notes and --notes-file cannot be used together",
            usage,
        ));
    }
    *slot = Some(input);
    Ok(())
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
    let value = iter
        .next()
        .ok_or_else(|| usage_error(format!("{flag} requires a value")))?;
    if value.starts_with('-') && value != "-" {
        return Err(usage_error(format!(
            "{flag} requires a value (got option {value:?}); use {flag}=VALUE for values starting with '-'"
        )));
    }
    Ok(value)
}

pub(crate) fn validate_task_prefix(raw: &str) -> Result<&str, CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(usage_error("task id or prefix cannot be empty"));
    }
    if !trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        || trimmed.trim_matches('-').is_empty()
    {
        return Err(usage_error(format!(
            "invalid task id or prefix {trimmed:?}"
        )));
    }
    Ok(trimmed)
}

fn take_parent(
    inline: Option<&str>,
    iter: &mut std::vec::IntoIter<String>,
) -> Result<String, CliError> {
    let raw = take_value("--parent", inline, iter)?;
    Ok(validate_task_prefix(&raw)?.to_owned())
}

fn reject_flag_value(
    flag: &str,
    inline: Option<&str>,
    usage: Option<&'static str>,
) -> Result<(), CliError> {
    if inline.is_some() {
        return Err(CliError::Usage {
            message: format!("{flag} does not take a value"),
            usage,
        });
    }
    Ok(())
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
            "--json" => {
                reject_flag_value(flag, inline, Some(MAIN_USAGE))?;
                json = true;
            }
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                data_dir = Some(PathBuf::from(value));
            }
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(MAIN_USAGE))?;
                return Ok(CliArgs { json, data_dir, command: Command::Help(MAIN_USAGE) });
            }
            "-V" | "--version" => {
                reject_flag_value(flag, inline, Some(MAIN_USAGE))?;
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
                    Some("lists") => LISTS_USAGE,
                    Some("tags") => TAGS_USAGE,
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
        "lists" | "tags" => parse_discovery(&subcommand, iter, &mut json, &mut data_dir)?,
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
    let mut parent = None;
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(ADD_USAGE))?;
                return Ok(Command::Help(ADD_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(ADD_USAGE))?;
                *json = true;
            }
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "-l" | "--list" => list = Some(take_value(flag, inline, &mut iter)?),
            "--parent" => parent = Some(take_parent(inline, &mut iter)?),
            "-p" | "--priority" => {
                let raw = take_value(flag, inline, &mut iter)?;
                priority = Some(parse_priority_flag(&raw)?);
            }
            "-d" | "--due" => due = Some(take_value(flag, inline, &mut iter)?),
            "-t" | "--tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                tags.push(clean_tag_flag(&raw, "--tag", None)?);
            }
            "-n" | "--notes" => {
                let raw = take_value(flag, inline, &mut iter)?;
                let input = notes_text_input(raw, inline);
                set_notes_input(&mut notes, input, ADD_USAGE)?;
            }
            "--notes-file" => {
                let raw = take_value(flag, inline, &mut iter)?;
                set_notes_input(&mut notes, notes_file_input(raw), ADD_USAGE)?;
            }
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = Some(parse_item_kind(&raw, "add", ADD_USAGE)?);
            }
            "--no-parse" => {
                reject_flag_value(flag, inline, Some(ADD_USAGE))?;
                no_parse = true;
            }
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
        parent,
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(LIST_USAGE))?;
                return Ok(Command::Help(LIST_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(LIST_USAGE))?;
                *json = true;
            }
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
                tag = Some(clean_tag_flag(&raw, "--tag", None)?);
            }
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = KindFilter::parse(&raw)?;
            }
            "--all" => {
                reject_flag_value(flag, inline, Some(LIST_USAGE))?;
                status = StatusFilter::All;
            }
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

fn parse_discovery(
    command: &str,
    mut iter: std::vec::IntoIter<String>,
    json: &mut bool,
    data_dir: &mut Option<PathBuf>,
) -> Result<Command, CliError> {
    let is_lists = command == "lists";
    let usage = if is_lists { LISTS_USAGE } else { TAGS_USAGE };
    let mut include_archived = false;

    while let Some(arg) = iter.next() {
        let (flag, inline) = split_flag_value(&arg);
        match flag {
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(usage))?;
                return Ok(Command::Help(usage));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(usage))?;
                *json = true;
            }
            "--data-dir" => {
                let value = take_value(flag, inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "--include-archived" if is_lists => {
                reject_flag_value(flag, inline, Some(usage))?;
                include_archived = true;
            }
            _ => {
                return Err(usage_error_with(
                    format!("unknown argument {arg:?} for '{command}'"),
                    usage,
                ));
            }
        }
    }

    Ok(if is_lists {
        Command::Lists { include_archived }
    } else {
        Command::Tags
    })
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(usage))?;
                return Ok(Command::Help(usage));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(usage))?;
                *json = true;
            }
            "--data-dir" => {
                let value = take_value("--data-dir", inline, &mut iter)?;
                if value.is_empty() {
                    return Err(usage_error("--data-dir cannot be empty"));
                }
                *data_dir = Some(PathBuf::from(value));
            }
            "--all" | "--include-completed" => {
                reject_flag_value(flag, inline, Some(usage))?;
                include_completed = true;
            }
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(GET_USAGE))?;
                return Ok(Command::Help(GET_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(GET_USAGE))?;
                *json = true;
            }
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(DONE_USAGE))?;
                return Ok(Command::Help(DONE_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(DONE_USAGE))?;
                *json = true;
            }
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(DELETE_USAGE))?;
                return Ok(Command::Help(DELETE_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(DELETE_USAGE))?;
                *json = true;
            }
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
    let mut parent = None;
    let mut clear_parent = false;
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(UPDATE_USAGE))?;
                return Ok(Command::Help(UPDATE_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(UPDATE_USAGE))?;
                *json = true;
            }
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
                let raw = take_value(flag, inline, &mut iter)?;
                let input = notes_text_input(raw, inline);
                set_notes_input(&mut notes, input, UPDATE_USAGE)?;
            }
            "--notes-file" => {
                let raw = take_value(flag, inline, &mut iter)?;
                set_notes_input(&mut notes, notes_file_input(raw), UPDATE_USAGE)?;
            }
            "-l" | "--list" => list = Some(take_value(flag, inline, &mut iter)?),
            "--parent" => parent = Some(take_parent(inline, &mut iter)?),
            "--clear-parent" => {
                reject_flag_value(flag, inline, Some(UPDATE_USAGE))?;
                clear_parent = true;
            }
            "--add-tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                add_tags.push(clean_tag_flag(&raw, "--add-tag", Some(UPDATE_USAGE))?);
            }
            "--remove-tag" => {
                let raw = take_value(flag, inline, &mut iter)?;
                remove_tags.push(clean_tag_flag(&raw, "--remove-tag", Some(UPDATE_USAGE))?);
            }
            "--clear-tags" => {
                reject_flag_value(flag, inline, Some(UPDATE_USAGE))?;
                clear_tags = true;
            }
            "-p" | "--priority" => {
                let raw = take_value(flag, inline, &mut iter)?;
                priority = Some(parse_priority_flag(&raw)?);
            }
            "-d" | "--due" => due = Some(take_value(flag, inline, &mut iter)?),
            "--clear-due" => {
                reject_flag_value(flag, inline, Some(UPDATE_USAGE))?;
                clear_due = true;
            }
            "-k" | "--kind" => {
                let raw = take_value(flag, inline, &mut iter)?;
                kind = Some(parse_item_kind(&raw, "update", UPDATE_USAGE)?);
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
    if parent.is_some() && clear_parent {
        return Err(usage_error_with(
            "--parent and --clear-parent cannot be used together",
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
        || parent.is_some()
        || clear_parent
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
             --parent, --clear-parent, --add-tag, --remove-tag, --clear-tags, --priority, \
             --due, --clear-due, --kind)",
            UPDATE_USAGE,
        ));
    }

    Ok(Command::Update(UpdateOptions {
        id_prefix,
        title,
        notes,
        list,
        parent,
        clear_parent,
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
            "-h" | "--help" => {
                reject_flag_value(flag, inline, Some(SEARCH_USAGE))?;
                return Ok(Command::Help(SEARCH_USAGE));
            }
            "--json" => {
                reject_flag_value(flag, inline, Some(SEARCH_USAGE))?;
                *json = true;
            }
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
                parent: None,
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
    fn parse_lists_and_tags_support_global_flags_and_help() {
        let lists = parse_args(["lists"]).unwrap();
        assert_eq!(
            lists.command,
            Command::Lists {
                include_archived: false
            }
        );

        let all = parse_args([
            "--json",
            "lists",
            "--include-archived",
            "--data-dir=profile",
        ])
        .unwrap();
        assert_eq!(
            all.command,
            Command::Lists {
                include_archived: true
            }
        );
        assert!(all.json);
        assert_eq!(all.data_dir, Some(PathBuf::from("profile")));

        let tags = parse_args(["tags", "--data-dir", "profile", "--json"]).unwrap();
        assert_eq!(tags.command, Command::Tags);
        assert!(tags.json);
        assert_eq!(tags.data_dir, Some(PathBuf::from("profile")));

        for (name, usage) in [("lists", LISTS_USAGE), ("tags", TAGS_USAGE)] {
            assert_eq!(
                parse_args([name, "--help"]).unwrap().command,
                Command::Help(usage)
            );
            assert_eq!(
                parse_args(["help", name]).unwrap().command,
                Command::Help(usage)
            );
        }
    }

    #[test]
    fn parse_lists_and_tags_reject_unsupported_arguments() {
        for args in [
            ["lists", "--include-archived=false"],
            ["tags", "--include-archived"],
            ["lists", "--limit=1"],
            ["tags", "--json=false"],
            ["lists", "Work"],
            ["tags", "work"],
        ] {
            assert!(
                matches!(parse_args(args), Err(CliError::Usage { .. })),
                "{args:?}"
            );
        }
    }

    #[test]
    fn parse_inline_limits_require_a_positive_integer() {
        for args in [&["list"][..], &["search", "query"], &["today"], &["inbox"]] {
            let parse = |flag| parse_args(args.iter().copied().chain([flag]));
            let limit = match parse("--limit=3").unwrap().command {
                Command::List(opts) => opts.limit,
                Command::Search(opts) => opts.limit,
                Command::Today(opts) | Command::Inbox(opts) => opts.limit,
                other => panic!("unexpected command {other:?}"),
            };
            assert_eq!(limit, Some(3));
            for flag in [
                "--limit=0",
                "--limit=-1",
                "--limit=bad",
                "--limit=",
                "--limit",
            ] {
                assert!(
                    matches!(parse(flag), Err(CliError::Usage { .. })),
                    "{args:?} {flag}"
                );
            }
        }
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
                parent: None,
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
    fn parse_parent_flags_for_add_and_update() {
        let add = parse_args(["add", "Child", "--parent", "abc"]).unwrap();
        let Command::Add(opts) = add.command else {
            panic!("expected add");
        };
        assert_eq!(opts.parent.as_deref(), Some("abc"));
        assert_eq!(opts.text, "Child");

        let update = parse_args(["update", "def", "--parent=abc"]).unwrap();
        let Command::Update(opts) = update.command else {
            panic!("expected update");
        };
        assert_eq!(opts.parent.as_deref(), Some("abc"));
        assert!(!opts.clear_parent);

        let clear = parse_args(["edit", "def", "--clear-parent"]).unwrap();
        let Command::Update(opts) = clear.command else {
            panic!("expected update");
        };
        assert_eq!(opts.parent, None);
        assert!(opts.clear_parent);
    }

    #[test]
    fn parse_parent_requires_a_value() {
        for command in ["add", "update"] {
            for args in [
                &[command, "abc", "--parent"][..],
                &[command, "abc", "--parent", "--json"][..],
            ] {
                let err = parse_args(args.iter().copied()).unwrap_err();
                assert_eq!(err.code(), "usage");
                assert!(err.message().contains("--parent requires a value"));
            }
            for value in ["--parent=", "--parent=  ", "--parent=---", "--parent=xyz"] {
                let err = parse_args([command, "abc", value]).unwrap_err();
                assert_eq!(err.code(), "usage");
            }
        }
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
                parent: None,
                clear_parent: false,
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
                parent: None,
                clear_parent: false,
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
        check(
            &["update", "abc", "--parent", "def", "--clear-parent"],
            "--parent and --clear-parent cannot be used together",
        );
        check(&["update", "abc", "--title", "  "], "--title cannot be empty");
        check(
            &["update", "abc"],
            "nothing to update (give at least one of --title, --notes, --notes-file, --list, \
             --parent, --clear-parent, --add-tag, --remove-tag, --clear-tags, --priority, \
             --due, --clear-due, --kind)",
        );
    }

    #[test]
    fn parse_update_rejects_missing_values_and_inline_values_on_boolean_flags() {
        let missing = parse_args(["update", "abc", "--notes", "--json"]).unwrap_err();
        assert!(missing.to_string().contains("--notes requires a value"));
        assert!(matches!(missing, CliError::Usage { .. }));

        let literal = parse_args(["update", "abc", "--notes=--json"]).unwrap();
        assert_eq!(
            literal.command,
            Command::Update(UpdateOptions {
                id_prefix: "abc".into(),
                title: None,
                notes: Some(NotesInput::Text("--json".into())),
                list: None,
                parent: None,
                clear_parent: false,
                add_tags: Vec::new(),
                remove_tags: Vec::new(),
                clear_tags: false,
                priority: None,
                due: None,
                clear_due: false,
                kind: None,
            })
        );

        for args in [
            &["update", "abc", "--clear-tags=false"][..],
            &["update", "abc", "--clear-due=false"][..],
            &["update", "abc", "--clear-parent=false"][..],
            &["update", "abc", "--json=false"][..],
        ] {
            let err = parse_args(args.iter().copied()).unwrap_err();
            assert!(matches!(err, CliError::Usage { .. }), "args={args:?}: {err}");
            assert!(
                err.to_string().contains("does not take a value"),
                "args={args:?}: {err}"
            );
        }
    }

    #[test]
    fn parse_notes_dash_reads_stdin_and_control_only_tags_are_rejected() {
        let update = parse_args(["update", "abc", "--notes", "-"]).unwrap();
        assert!(matches!(
            update.command,
            Command::Update(UpdateOptions { notes: Some(NotesInput::Stdin), .. })
        ));
        let literal = parse_args(["update", "abc", "--notes=-"]).unwrap();
        assert!(matches!(
            literal.command,
            Command::Update(UpdateOptions { notes: Some(NotesInput::Text(ref text)), .. })
            if text == "-"
        ));
        let add = parse_args(["add", "--no-parse", "--notes", "-", "Title"]).unwrap();
        assert!(matches!(
            add.command,
            Command::Add(AddOptions { notes: Some(NotesInput::Stdin), .. })
        ));
        let add_literal = parse_args(["add", "--no-parse", "--notes=-", "Title"]).unwrap();
        assert!(matches!(
            add_literal.command,
            Command::Add(AddOptions { notes: Some(NotesInput::Text(ref text)), .. })
            if text == "-"
        ));

        let err = parse_args(["update", "abc", "--clear-tags", "--add-tag", "\u{0007}"])
            .unwrap_err();
        let CliError::Usage { message, usage } = err else {
            panic!("expected usage error");
        };
        assert!(message.contains("--add-tag cannot be empty"), "unexpected message: {message}");
        assert_eq!(usage, Some(UPDATE_USAGE));

        let err = parse_args(["add", "--tag", "\u{0007}", "Title"]).unwrap_err();
        assert!(err.to_string().contains("--tag cannot be empty"), "unexpected error: {err}");
    }
}
