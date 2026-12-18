use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};
use std::{fs, io};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

pub(super) struct Paths {
    pub bin: PathBuf,
    pub receipt: PathBuf,
}

impl Paths {
    pub fn user() -> Result<Self> {
        #[cfg(windows)]
        let (bin, state) = {
            let root = dirs::data_local_dir()
                .context("LOCALAPPDATA is missing")?
                .join("Fern");
            (root.join("bin").join("fern-cli.exe"), root.join("cli"))
        };
        #[cfg(not(windows))]
        let (bin, state) = {
            // Fixed under HOME so desktop and login shells can find each other even
            // when their XDG environments differ.
            let root = dirs::home_dir().context("HOME is missing")?.join(".local");
            (root.join("bin/fern-cli"), root.join("state/fern-cli"))
        };
        ensure!(bin.is_absolute(), "expected an absolute user directory");
        Ok(Self {
            bin,
            receipt: state.join("installation.json"),
        })
    }

    pub fn read(&self) -> Result<Option<Receipt>> {
        let metadata = match fs::symlink_metadata(&self.receipt) {
            Ok(info) => info,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            metadata.is_file() && metadata.len() < 64 * 1024,
            "invalid CLI receipt"
        );
        let value: Receipt = serde_json::from_slice(&fs::read(&self.receipt)?)?;
        ensure!(
            value.format == 1
                && value.origin.is_absolute()
                && value.profile.is_absolute()
                && value.payload.valid()
                && value.pending.as_ref().is_none_or(Payload::valid),
            "invalid CLI receipt"
        );
        Ok(Some(value))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Payload {
    Link(PathBuf),
    Copy(String),
}

impl Payload {
    fn valid(&self) -> bool {
        match self {
            Self::Link(path) => path.is_absolute() && path.ends_with("fern-cli"),
            Self::Copy(hash) => hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Receipt {
    pub format: u8,
    pub origin: PathBuf,
    pub version: String,
    pub payload: Payload,
    /// During an atomic replacement either the old or the new file can be present.
    pub pending: Option<Payload>,
    pub path_added: bool,
    pub profile: PathBuf,
    pub portable: bool,
}

impl Receipt {
    pub fn owns(&self, payload: &Payload) -> bool {
        &self.payload == payload || self.pending.as_ref() == Some(payload)
    }
}

pub(super) fn fingerprint(path: &Path) -> Result<Option<Payload>> {
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if info.is_symlink() {
        return Ok(Some(Payload::Link(fs::read_link(path)?)));
    }
    if !info.is_file() {
        // A directory, device or pipe is always a conflict, never read it.
        return Ok(Some(Payload::Copy(String::new())));
    }
    let mut sha = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut sha)?;
    Ok(Some(Payload::Copy(format!("{:x}", sha.finalize()))))
}

/// Only a managed command inherits the desktop profile. A Cargo install or a CLI
/// from a different application bundle must keep its own resolution rules.
pub fn installed_profile(exe: &Path) -> Result<Option<PathBuf>> {
    let paths = Paths::user()?;
    profile_at(&paths, exe)
}

pub(super) fn profile_at(paths: &Paths, exe: &Path) -> Result<Option<PathBuf>> {
    let Ok(command) = paths.bin.canonicalize() else {
        return Ok(None);
    };
    if command != exe.canonicalize()? {
        return Ok(None);
    }
    let Some(receipt) = paths.read()? else {
        return Ok(None);
    };
    // Do not hand a stale profile to an independent CLI that has since taken
    // over the same file name (or to a user-retargeted symlink).
    if !fingerprint(&paths.bin)?.is_some_and(|actual| receipt.owns(&actual)) {
        return Ok(None);
    }
    let profile = receipt.profile;
    // A disconnected portable drive or a moved profile must never result in
    // opening the default database or creating an empty replacement.
    ensure!(
        profile.join("tasks.db").is_file()
            && (!receipt.portable
                || profile
                    .parent()
                    .is_some_and(|p| p.join(".portable").is_file())),
        "Fern profile unavailable. Reconnect it or reinstall the CLI from Fern. Use --data-dir to choose a profile."
    );
    Ok(Some(profile))
}
