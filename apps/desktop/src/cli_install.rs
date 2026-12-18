//! Desktop boundary for the headless per-user CLI installer.

use anyhow::Result;
use fern_cli_install::{Action, Bundle, Snapshot};

#[cfg(fern_bundled_cli)]
const EMBEDDED: Option<&[u8]> = Some(include_bytes!(env!("FERN_BUNDLED_CLI_FILE")));
#[cfg(not(fern_bundled_cli))]
const EMBEDDED: Option<&[u8]> = None;

pub fn run(action: Action) -> Result<Snapshot> {
    if desktop_common::is_dev_state() {
        return Ok(Snapshot::default());
    }
    let bundle = Bundle {
        executable: std::env::current_exe()?,
        app_image: crate::portable::app_image(),
        embedded: EMBEDDED,
        profile: std::path::absolute(crate::data_dir()?)?,
        portable: crate::portable::data_dir().is_some(),
        flatpak: desktop_common::is_flatpak(),
    };
    let result = fern_cli_install::manage(bundle, action);
    if let Err(e) = &result {
        desktop_common::logging::log_warn("cli", format!("{action:?} failed: {e:#}"));
    }
    result
}
