use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use sha2::{Digest as _, Sha256};
use tempfile::NamedTempFile;

use super::receipt::{Paths, Payload, Receipt, fingerprint};
use super::{Action, Snapshot, Status};

/// Facts supplied by the running desktop, never by the installation receipt.
pub struct Bundle {
    pub executable: PathBuf,
    pub app_image: Option<PathBuf>,
    pub embedded: Option<&'static [u8]>,
    pub profile: PathBuf,
    pub portable: bool,
    pub flatpak: bool,
}

enum Source {
    #[cfg(unix)]
    Link(PathBuf),
    Embedded(&'static [u8]),
    Blocked(Status),
}

impl Source {
    fn payload(&self) -> Result<Payload> {
        match self {
            #[cfg(unix)]
            Self::Link(path) => {
                use std::os::unix::fs::PermissionsExt as _;
                let info = fs::metadata(path)?;
                ensure!(
                    info.is_file() && info.permissions().mode() & 0o111 != 0,
                    "CLI is not executable"
                );
                Ok(Payload::Link(path.clone()))
            }
            Self::Embedded(bytes) => Ok(Payload::Copy(format!("{:x}", Sha256::digest(bytes)))),
            Self::Blocked(_) => anyhow::bail!("no bundled CLI"),
        }
    }
}

/// The official disk image includes a drag-to-Applications shortcut. A
/// portable app on a persistent external drive also lives under /Volumes.
#[cfg(all(unix, any(target_os = "macos", test)))]
fn transient_mac_location(exe: &Path) -> bool {
    exe.components()
        .any(|c| c.as_os_str() == "AppTranslocation")
        || exe.ends_with("Contents/MacOS/fern")
            && exe.ancestors().nth(4).is_some_and(|dir| {
                fs::read_link(dir.join("Applications"))
                    .is_ok_and(|p| p == Path::new("/Applications"))
            })
}

fn source(bundle: &Bundle) -> Source {
    let exe = &bundle.executable;
    if bundle.flatpak {
        return Source::Blocked(if Path::new("/app/libexec/fern/fern-cli").is_file() {
            Status::Flatpak
        } else {
            Status::Unavailable
        });
    }
    #[cfg(target_os = "macos")]
    {
        if transient_mac_location(exe) {
            return Source::Blocked(Status::MoveApp);
        }
        if exe.ends_with("Contents/MacOS/fern") {
            let helper = exe.with_file_name("fern-cli");
            if helper.is_file() {
                return Source::Link(helper);
            }
        }
    }
    #[cfg(windows)]
    if exe.starts_with(std::env::temp_dir()) {
        return Source::Blocked(Status::Extract);
    }
    #[cfg(target_os = "linux")]
    if bundle.app_image.is_none() {
        if exe.starts_with("/snap") || exe.starts_with("/app") {
            return Source::Blocked(Status::Unavailable);
        }
        if exe.starts_with("/nix/store") {
            // A generation in /nix/store can disappear after a garbage collection.
            // Link only through a stable profile that points at this exact build.
            if let Some(prefix) = exe.parent().and_then(Path::parent)
                && let Ok(target) = prefix.join("libexec/fern/fern-cli").canonicalize()
            {
                let roots = [
                    dirs::home_dir().map(|p| p.join(".nix-profile")),
                    dirs::state_dir().map(|p| p.join("nix/profile")),
                    Some(PathBuf::from("/run/current-system/sw")),
                ];
                for root in roots.into_iter().flatten() {
                    let path = root.join("libexec/fern/fern-cli");
                    if path.canonicalize().is_ok_and(|p| p == target) {
                        return Source::Link(path);
                    }
                }
            }
            return Source::Blocked(Status::Nix);
        }
        if exe == Path::new("/usr/bin/fern") {
            let helper = PathBuf::from("/usr/libexec/fern/fern-cli");
            if helper.is_file() {
                return Source::Link(helper);
            }
        }
    }
    match bundle.embedded {
        Some(bytes) if !bytes.is_empty() => Source::Embedded(bytes),
        _ => Source::Blocked(Status::Unavailable),
    }
}

/// Run on the background executor. The startup path never creates an installation,
/// adds PATH entries, follows a moved application, or restores a deleted command.
pub fn manage(bundle: Bundle, action: Action) -> Result<Snapshot> {
    static GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = GUARD
        .lock()
        .map_err(|_| anyhow::anyhow!("CLI manager unavailable"))?;
    let source = source(&bundle);
    if let Source::Blocked(status) = source {
        return Ok(Snapshot {
            status,
            ..Default::default()
        });
    }
    let paths = Paths::user()?;
    let origin = match &source {
        // Nix's real executable changes on every generation. Its stable profile
        // is the application's identity across updates.
        #[cfg(target_os = "linux")]
        Source::Link(path) if bundle.executable.starts_with("/nix/store") => path.clone(),
        _ => bundle.app_image.unwrap_or(bundle.executable),
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let manager = Manager {
        paths,
        origin,
        source,
        profile: bundle.profile,
        portable: bundle.portable,
        search: std::env::split_paths(&path)
            .filter(|p| p.is_absolute())
            .collect(),
        version: env!("CARGO_PKG_VERSION"),
        #[cfg(windows)]
        user_path: Some(UserPath {
            add: super::windows_path::add,
            remove: super::windows_path::remove,
            contains: super::windows_path::contains,
        }),
        #[cfg(not(windows))]
        user_path: None,
    };
    manager.perform(action)
}

/// Unix shells own their startup configuration. Windows has an editable
/// per-user PATH. The callbacks also let tests run without touching a registry.
struct UserPath {
    add: fn(&Path) -> Result<bool>,
    remove: fn(&Path) -> Result<()>,
    contains: fn(&Path) -> Result<bool>,
}

struct Manager {
    user_path: Option<UserPath>,
    paths: Paths,
    origin: PathBuf,
    source: Source,
    profile: PathBuf,
    portable: bool,
    search: Vec<PathBuf>,
    version: &'static str,
}

impl Manager {
    fn perform(&self, action: Action) -> Result<Snapshot> {
        let bin = &self.paths.bin;
        let mut result = Snapshot {
            status: Status::Available,
            path: Some(bin.clone()),
            can_remove: false,
        };
        let previous = self.paths.read()?;
        if action == Action::Startup && previous.is_none() {
            return Ok(result);
        }
        // A pre-existing entry, including a dangling symlink or a named pipe,
        // is never ours without a valid local receipt. Do not even read it.
        if previous.is_none() && fs::symlink_metadata(bin).is_ok() {
            result.status = Status::Conflict;
            return Ok(result);
        }
        let current = fingerprint(bin)?;
        if let Some(ref actual) = current
            && !previous.as_ref().is_some_and(|r| r.owns(actual))
        {
            result.status = Status::Conflict;
            return Ok(result);
        }
        result.can_remove = previous.is_some();
        if action == Action::Remove {
            if let Some(record) = previous {
                self.remove(&record, current.as_ref())?;
            }
            return self.perform(Action::Inspect);
        }
        // A later addition to PATH must not prevent security updates to our
        // own verified file or cause us to touch a different installation.
        if action != Action::Startup
            && let Some(path) = self.conflict()
        {
            result.status = Status::Conflict;
            result.path = Some(path);
            return Ok(result);
        }
        if previous.is_none() && action != Action::Install {
            return Ok(result);
        }
        let desired = self.source.payload()?;
        let mut record = match previous {
            None => {
                self.install_first(&desired)?;
                self.paths
                    .read()?
                    .context("installation receipt is missing")?
            }
            Some(mut record) => {
                let moved = record.origin != self.origin;
                let missing = current.is_none();
                let changed_profile =
                    record.profile != self.profile || record.portable != self.portable;
                if (moved || missing) && action != Action::Install
                    || changed_profile && action == Action::Inspect
                {
                    result.status = Status::Repair;
                    return Ok(result);
                }
                let outdated = current.as_ref() != Some(&desired)
                    || record.version != self.version
                    || record.pending.is_some();
                if outdated && action == Action::Inspect {
                    result.status = Status::Update {
                        version: record.version,
                    };
                    return Ok(result);
                }
                if action == Action::Install && (moved || changed_profile || missing) {
                    self.validate_profile()?;
                    record.profile.clone_from(&self.profile);
                    record.portable = self.portable;
                    record.origin.clone_from(&self.origin);
                }
                if outdated || moved || (changed_profile && action == Action::Install) {
                    self.replace(&mut record, current.as_ref(), desired)?;
                }
                record
            }
        };
        if action == Action::Install
            && let Some(editor) = &self.user_path
        {
            let dir = bin.parent().context("missing CLI directory")?;
            if (editor.add)(dir)? {
                record.path_added = true;
                if let Err(e) = self.write(&record, false) {
                    (editor.remove)(dir)?;
                    return Err(e);
                }
            }
        }
        result.can_remove = true;
        result.status = if record.profile != self.profile || record.portable != self.portable {
            Status::Repair
        } else {
            Status::Installed {
                version: record.version,
                on_path: self.on_path()?,
            }
        };
        Ok(result)
    }

    fn validate_profile(&self) -> Result<()> {
        ensure!(
            self.origin.is_absolute()
                && self.profile.is_absolute()
                && self.profile.join("tasks.db").is_file(),
            "missing Fern profile"
        );
        Ok(())
    }

    fn install_first(&self, payload: &Payload) -> Result<()> {
        self.validate_profile()?;
        let bin = &self.paths.bin;
        let parent = bin.parent().context("missing CLI directory")?;
        fs::create_dir_all(parent)?;
        fs::create_dir_all(
            self.paths
                .receipt
                .parent()
                .context("missing CLI state directory")?,
        )?;
        let record = Receipt {
            format: 1,
            origin: self.origin.clone(),
            version: self.version.into(),
            payload: payload.clone(),
            pending: None,
            path_added: false,
            profile: self.profile.clone(),
            portable: self.portable,
        };
        self.deploy(None)?;
        if let Err(e) = self.write(&record, true) {
            if fingerprint(bin)?.as_ref() == Some(payload) {
                fs::remove_file(bin)?;
            }
            return Err(e);
        }
        Ok(())
    }

    fn replace(
        &self,
        record: &mut Receipt,
        current: Option<&Payload>,
        desired: Payload,
    ) -> Result<()> {
        if current != Some(&desired) {
            // Keep both identities until the atomic rename succeeds. A locked
            // Windows exe or a crash leaves a receipt that can be retried.
            if let Some(old) = current {
                record.payload = old.clone();
            }
            record.pending = Some(desired.clone());
            self.write(record, false)?;
            self.deploy(current)?;
        }
        record.payload = desired;
        record.pending = None;
        record.version = self.version.into();
        self.write(record, false)
    }

    fn write(&self, record: &Receipt, first: bool) -> Result<()> {
        let path = &self.paths.receipt;
        let mut file = NamedTempFile::new_in(path.parent().context("missing state directory")?)?;
        serde_json::to_writer(&mut file, record)?;
        file.as_file().sync_all()?;
        if first {
            file.persist_noclobber(path)?;
        } else {
            file.persist(path)?;
        }
        Ok(())
    }

    fn deploy(&self, current: Option<&Payload>) -> Result<()> {
        let bin = &self.paths.bin;
        let parent = bin.parent().context("missing CLI directory")?;
        if current.is_none() {
            fs::create_dir_all(parent)?;
        }
        match &self.source {
            #[cfg(unix)]
            Source::Link(target) => {
                if current.is_none() {
                    std::os::unix::fs::symlink(target, bin)?;
                } else {
                    let staging = tempfile::tempdir_in(parent)?;
                    let link = staging.path().join("fern-cli");
                    std::os::unix::fs::symlink(target, &link)?;
                    ensure!(
                        fingerprint(bin)?.as_ref() == current,
                        "the CLI changed during installation"
                    );
                    fs::rename(link, bin)?;
                }
            }
            Source::Embedded(bytes) => {
                let mut file = NamedTempFile::new_in(parent)?;
                file.write_all(bytes)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    file.as_file()
                        .set_permissions(fs::Permissions::from_mode(0o755))?;
                }
                file.as_file().sync_all()?;
                if current.is_none() {
                    file.persist_noclobber(bin)?;
                } else {
                    ensure!(
                        fingerprint(bin)?.as_ref() == current,
                        "the CLI changed during installation"
                    );
                    file.persist(bin)?;
                }
            }
            Source::Blocked(_) => anyhow::bail!("no bundled CLI"),
        }
        Ok(())
    }

    fn remove(&self, record: &Receipt, current: Option<&Payload>) -> Result<()> {
        let bin = &self.paths.bin;
        if let Some(expected) = current {
            ensure!(
                fingerprint(bin)?.as_ref() == Some(expected),
                "the CLI changed during removal"
            );
            fs::remove_file(bin)?;
        }
        if record.path_added
            && let Some(editor) = &self.user_path
        {
            let dir = bin.parent().context("missing CLI directory")?;
            // If another tool now uses this directory, leave PATH intact.
            if !dir.exists() || fs::read_dir(dir)?.next().is_none() {
                (editor.remove)(dir)?;
            }
        }
        fs::remove_file(&self.paths.receipt)?;
        Ok(())
    }

    fn on_path(&self) -> Result<bool> {
        let dir = self.paths.bin.parent().context("missing CLI directory")?;
        match &self.user_path {
            Some(editor) => (editor.contains)(dir),
            None => Ok(self.search.iter().any(|entry| same_path(entry, dir))),
        }
    }

    // Never invoke an existing command to determine whether we own it.
    fn conflict(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        let names = [
            "fern-cli.exe",
            "fern-cli.com",
            "fern-cli.cmd",
            "fern-cli.bat",
            "fern-cli.ps1",
        ];
        #[cfg(not(windows))]
        let names = ["fern-cli"];
        for dir in &self.search {
            for name in names {
                let path = dir.join(name);
                if self.paths.bin.parent().is_some_and(|p| same_path(dir, p))
                    && self.paths.bin.file_name().is_some_and(|n| n == name)
                {
                    continue;
                }
                if fs::symlink_metadata(&path).is_ok() {
                    return Some(path);
                }
            }
        }
        None
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || a.canonicalize()
            .is_ok_and(|path| b.canonicalize().is_ok_and(|p| p == path))
}

#[cfg(test)]
mod tests;
