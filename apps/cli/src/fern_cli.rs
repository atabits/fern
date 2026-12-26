//! `fern-cli`: command-line interface for Fern tasks, lists, and local SQLite data.

pub mod ipc;

mod args;
mod dto;
mod error;
mod exec;
mod render;

pub use args::{
    AddOptions, CliArgs, Command, KindFilter, ListOptions, MAIN_USAGE, SearchOptions,
    SimpleListOptions, StatusFilter, UpdateOptions, parse_args, wants_json,
};
pub use dto::{
    DeleteResult, DoneResult, ErrorBody, ErrorOutput, JSON_SCHEMA_VERSION, ListSummary, TagSummary,
    TaskSummary, VersionInfo,
};
pub use error::{CliError, IdCandidate};
pub use render::{write_error, write_output};
pub use exec::{
    ExecContext, Output, execute, resolve_data_dir, resolve_task_by_prefix, run, run_with_data_dir,
};
