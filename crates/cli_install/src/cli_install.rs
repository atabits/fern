//! Local, per-user CLI integration. Settings consumes the state machine, the desktop
//! owns installation, and fern-cli only needs to resolve an existing profile.

use std::path::PathBuf;

#[cfg(feature = "manager")]
mod manager;
#[cfg(all(feature = "manager", any(windows, test)))]
mod path_entries;
#[cfg(feature = "profile")]
mod receipt;
#[cfg(all(feature = "manager", windows))]
mod windows_path;

#[cfg(feature = "manager")]
pub use manager::{Bundle, manage};
#[cfg(feature = "profile")]
pub use receipt::installed_profile;

pub const FLATPAK_COMMAND: &str =
    "flatpak run --command=/app/libexec/fern/fern-cli io.github.atabits.fern";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Inspect,
    /// Reconcile an existing installation after a successful desktop launch.
    Startup,
    Install,
    Remove,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Unavailable,
    Available,
    Installed {
        version: String,
        on_path: bool,
    },
    Update {
        version: String,
    },
    Repair,
    Conflict,
    MoveApp,
    Extract,
    Flatpak,
    Nix,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub status: Status,
    pub path: Option<PathBuf>,
    pub can_remove: bool,
}
