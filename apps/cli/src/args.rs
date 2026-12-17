use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use fern_core::{Priority, Task};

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

    pub(crate) fn matches(self, task: &Task) -> bool {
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
}
