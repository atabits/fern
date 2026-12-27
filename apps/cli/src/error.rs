use std::fmt;

use fern_core::store::TaskParentError;

#[derive(Debug)]
pub enum CliError {
    Usage { message: String, usage: Option<&'static str> },
    NotFound { message: String },
    AmbiguousId { prefix: String, candidates: Vec<IdCandidate> },
    Conflict { message: String },
    Internal { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct IdCandidate {
    pub id: String,
    pub title: String,
    pub kind: &'static str,
}

fn ambiguous_text(prefix: &str, candidates: &[IdCandidate]) -> String {
    let mut msg = format!("ambiguous task id prefix {prefix:?} matches {} tasks:", candidates.len());
    for candidate in candidates.iter().take(5) {
        msg.push_str(&format!("\n  {}  {}", candidate.id, candidate.title));
    }
    if candidates.len() > 5 {
        msg.push_str(&format!("\n  ... and {} more", candidates.len() - 5));
    }
    msg
}

impl CliError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Usage { .. } => "usage",
            Self::NotFound { .. } => "not_found",
            Self::AmbiguousId { .. } => "ambiguous_id",
            Self::Conflict { .. } => "conflict",
            Self::Internal { .. } => "internal",
        }
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage { .. } => 2,
            Self::NotFound { .. } => 3,
            Self::AmbiguousId { .. } => 4,
            Self::Conflict { .. } => 5,
            Self::Internal { .. } => 1,
        }
    }

    pub fn details(&self) -> serde_json::Value {
        match self {
            Self::AmbiguousId { prefix, candidates } => serde_json::json!({
                "prefix": prefix,
                "candidates": candidates,
            }),
            _ => serde_json::Value::Null,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Usage { message, .. }
            | Self::NotFound { message }
            | Self::Conflict { message }
            | Self::Internal { message } => message.clone(),
            Self::AmbiguousId { prefix, candidates } => ambiguous_text(prefix, candidates),
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage { message, usage: Some(usage) } => write!(f, "{message}\n\n{usage}"),
            _ => f.write_str(&self.message()),
        }
    }
}

impl std::error::Error for CliError {}

impl From<TaskParentError> for CliError {
    fn from(err: TaskParentError) -> Self {
        match err {
            TaskParentError::NotFound => Self::NotFound {
                message: err.to_string(),
            },
            TaskParentError::ListMismatch => Self::Conflict {
                message: "--list must match the parent task's list".into(),
            },
            _ => Self::Conflict {
                message: err.to_string(),
            },
        }
    }
}

impl From<anyhow::Error> for CliError {
    fn from(err: anyhow::Error) -> Self {
        match err.downcast::<TaskParentError>() {
            Ok(parent) => parent.into(),
            Err(err) => Self::Internal {
                message: format!("{err:#}"),
            },
        }
    }
}

impl From<std::io::Error> for CliError {
    fn from(err: std::io::Error) -> Self {
        Self::Internal { message: err.to_string() }
    }
}

impl From<serde_json::Error> for CliError {
    fn from(err: serde_json::Error) -> Self {
        Self::Internal { message: err.to_string() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_exit_codes_are_stable() {
        let cases: [(CliError, &str, u8); 5] = [
            (CliError::Usage { message: "bad".into(), usage: None }, "usage", 2),
            (CliError::NotFound { message: "missing".into() }, "not_found", 3),
            (
                CliError::AmbiguousId { prefix: "abc".into(), candidates: Vec::new() },
                "ambiguous_id",
                4,
            ),
            (CliError::Conflict { message: "conflict".into() }, "conflict", 5),
            (CliError::Internal { message: "boom".into() }, "internal", 1),
        ];
        for (err, code, exit_code) in cases {
            assert_eq!(err.code(), code);
            assert_eq!(err.exit_code(), exit_code);
        }
    }

    #[test]
    fn parent_errors_keep_their_codes_through_store_context() {
        for (cause, code) in [
            (TaskParentError::NotFound, "not_found"),
            (TaskParentError::Trashed, "conflict"),
            (TaskParentError::Archived, "conflict"),
            (TaskParentError::Cycle, "conflict"),
        ] {
            let err = anyhow::Error::new(cause).context("linking parent");
            assert_eq!(CliError::from(err).code(), code);
        }
        let err = anyhow::anyhow!("database busy").context("linking parent");
        assert_eq!(CliError::from(err).code(), "internal");
    }

    #[test]
    fn usage_display_appends_usage_and_message_omits_it() {
        let err = CliError::Usage { message: "bad flag".into(), usage: Some("USAGE: demo") };
        assert_eq!(err.message(), "bad flag");
        assert_eq!(err.to_string(), "bad flag\n\nUSAGE: demo");

        let err = CliError::Usage { message: "bad flag".into(), usage: None };
        assert_eq!(err.message(), "bad flag");
        assert_eq!(err.to_string(), "bad flag");
    }

    #[test]
    fn ambiguous_display_lists_at_most_five_and_reports_more() {
        let candidates: Vec<IdCandidate> = (0..7)
            .map(|i| IdCandidate {
                id: format!("id-{i}"),
                title: format!("task-{i}"),
                kind: "task",
            })
            .collect();
        let err = CliError::AmbiguousId { prefix: "ab".into(), candidates };
        let text = err.to_string();
        assert_eq!(err.message(), text);
        assert!(text.starts_with("ambiguous task id prefix \"ab\" matches 7 tasks:"));
        assert!(text.contains("\n  id-0  task-0"));
        assert!(text.contains("\n  id-4  task-4"));
        assert!(!text.contains("id-5"));
        assert!(text.ends_with("\n  ... and 2 more"));
    }
}
