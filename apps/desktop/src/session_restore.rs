//! Local document session. Only navigation and native geometry cross a restart.
//! The existing editors and exit coordinator retain ownership of unsent input.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, ensure};
use desktop_common::window_requests::FocusedTarget;
use desktop_common::window_state::DocumentBounds;
use fern_core::{Id, Store};
use gpui::{App, AppContext as _, Global};
use serde::{Deserialize, Serialize};
use todo_ui::WindowTabs;

use crate::app_view::AppView;
use crate::sidebar::Section;
use crate::window_registry::WindowRegistry;

const FILE: &str = "window-session.json";
const RESTORING: &str = ".window-session-restoring";
const VERSION: u32 = 1;
// Bound startup work even if the file was truncated, edited or replaced.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_WINDOWS: usize = 128;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    /// Most recently active first, including focused windows.
    windows: Vec<SavedWindow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedWindow {
    pub bounds: DocumentBounds,
    pub document: Document,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Document {
    Workspace { section: Section, tabs: WindowTabs, life_clock_rail_hidden: bool, statistics: bool },
    Focused { target: FocusedTarget, always_on_top: bool },
}

impl SavedWindow {
    fn capture(view: &mut AppView, window: &gpui::Window, cx: &App) -> Self {
        view.session_bounds.refresh(window, cx);
        Self {
            bounds: view.session_bounds.clone(),
            document: view.session_document(cx),
        }
    }
}

impl Manifest {
    fn capture(cx: &mut App) -> Result<Self> {
        let mut windows = WindowRegistry::by_recency(cx)
            .into_iter()
            .map(|handle| {
                handle.update(cx, |view, window, cx| {
                    SavedWindow::capture(view, window, cx)
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if windows.is_empty() {
            windows.extend(cx.global::<SessionRestore>().last_closed.clone());
        }
        let manifest = Self { version: VERSION, windows };
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.version == VERSION, "unknown window session version");
        ensure!(self.windows.len() <= MAX_WINDOWS, "too many windows");
        for window in &self.windows {
            ensure!(window.bounds.valid(), "invalid window bounds");
            if let Document::Workspace { tabs, section, .. } = &window.document {
                ensure!(tabs.valid() && *section != Section::Search, "invalid workspace route");
            }
        }
        Ok(())
    }

    fn read(path: &Path, store: &Store) -> Result<Vec<SavedWindow>> {
        let file = match File::open(path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            result => result?,
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_BYTES, "oversized window session");
        let manifest: Self = serde_json::from_slice(&bytes)?;
        manifest.validate()?;

        // Validate all targets before opening any windows. A read failure
        // falls back to the regular launch instead of a partial replay.
        store.read_snapshot(|store| {
            let mut restored = Vec::new();
            let mut seen = HashSet::new();
            let mut projects = None;
            for window in manifest.windows {
                if let Document::Focused { target, .. } = window.document {
                    if !seen.insert(target) {
                        continue;
                    }
                    let available = match target {
                        FocusedTarget::Task(id) => store.task(id)?.is_some_and(|task| !task.is_deleted()),
                        FocusedTarget::Project(id) => {
                            if projects.is_none() {
                                projects = Some(store.lists()?.into_iter().map(|l| l.id).collect::<HashSet<_>>());
                            }
                            projects.as_ref().is_some_and(|ids| ids.contains(&id))
                        }
                        _ => true,
                    };
                    if !available {
                        continue;
                    }
                }
                restored.push(window);
            }
            Ok(restored)
        })
    }
}

pub(crate) fn load(profile: &Path, first_start: bool, store: &Store) -> Vec<SavedWindow> {
    if first_start || desktop_common::is_dev_state() {
        return Vec::new();
    }
    Manifest::read(&profile.join(FILE), store).unwrap_or_else(|err| {
        desktop_common::logging::log_warn("session", format!("ignoring window session: {err:#}"));
        Vec::new()
    })
}

/// The profile lock serializes startups. Leave the marker in place through
/// window creation and initial rendering, until the first successful save.
/// A crash or an unwritable profile must fall back to a regular workspace.
pub(crate) fn begin_restore(profile: &Path, skip: bool, store: &Store) -> Vec<SavedWindow> {
    if skip || desktop_common::is_dev_state() || !profile.join(FILE).is_file() {
        return Vec::new();
    }
    match File::create_new(profile.join(RESTORING)) {
        Ok(_) => load(profile, false, store),
        Err(err) => {
            desktop_common::logging::log_warn("session", format!("skipping window restore: {err}"));
            Vec::new()
        }
    }
}

fn write_atomic(path: &Path, manifest: &Manifest) -> Result<()> {
    let bytes = serde_json::to_vec(manifest)?;
    ensure!(bytes.len() <= MAX_BYTES, "oversized window session");
    let temp = path.with_file_name(format!(".{FILE}.{}.tmp", Id::now_v7()));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&temp, path)) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(())
}

#[derive(Default)]
struct Writer {
    revision: u64,
    saved: Option<Manifest>,
}

impl Writer {
    fn commit(&mut self, path: &Path, revision: u64, manifest: Manifest) -> Result<()> {
        // An older debounce may still be waiting on the executor when a
        // close or quit runs. It must never overwrite the newer snapshot.
        if revision <= self.revision {
            return Ok(());
        }
        self.revision = revision;
        if self.saved.as_ref() != Some(&manifest) {
            write_atomic(path, &manifest)?;
            if self.saved.is_none()
                && let Err(err) = fs::remove_file(path.with_file_name(RESTORING))
                && err.kind() != io::ErrorKind::NotFound
            {
                desktop_common::logging::log_warn("session", format!("could not clear restore marker: {err}"));
            }
            self.saved = Some(manifest);
        }
        Ok(())
    }
}

pub(crate) struct SessionRestore {
    path: PathBuf,
    writer: Arc<Mutex<Writer>>,
    revision: u64,
    pending: Option<gpui::Task<()>>,
    last_closed: Option<SavedWindow>,
    _registry: gpui::Subscription,
}

impl Global for SessionRestore {}

impl SessionRestore {
    pub(crate) fn start(profile: &Path, cx: &mut App) {
        if desktop_common::is_dev_state() {
            return;
        }
        let registry = cx.observe_global::<WindowRegistry>(Self::schedule);
        cx.set_global(Self {
            path: profile.join(FILE),
            writer: Default::default(),
            revision: 0,
            pending: None,
            last_closed: None,
            _registry: registry,
        });
        Self::schedule(cx);
    }

    pub(crate) fn schedule(cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        let task = cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            cx.update(Self::save_background);
        });
        cx.global_mut::<Self>().pending = Some(task);
    }

    /// The registry loses the last document before both the close callback
    /// and the final quit flush. Keep its latest route and bounds for both.
    pub(crate) fn closing(view: &mut AppView, window: &gpui::Window, cx: &mut App) {
        if cx.has_global::<Self>() && !WindowRegistry::multiple(cx) {
            let saved = SavedWindow::capture(view, window, cx);
            cx.global_mut::<Self>().last_closed = Some(saved);
        }
    }

    pub(crate) fn closed(cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.global_mut::<Self>().pending = None;
            Self::save_background(cx);
        }
    }

    fn save_background(cx: &mut App) {
        if let Some(write) = Self::snapshot(cx) {
            cx.background_spawn(async move { write() }).detach();
        }
    }

    fn snapshot(cx: &mut App) -> Option<impl FnOnce() + Send + 'static> {
        if !cx.has_global::<Self>() {
            return None;
        }
        let manifest = Manifest::capture(cx)
            .inspect_err(|err| {
                desktop_common::logging::log_warn("session", format!("could not capture windows: {err:#}"));
            })
            .ok()?;
        if manifest.windows.is_empty() {
            return None;
        }
        let session = cx.global_mut::<Self>();
        session.revision += 1;
        let revision = session.revision;
        let writer = session.writer.clone();
        let path = session.path.clone();
        Some(move || {
            let mut writer = writer.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(err) = writer.commit(&path, revision, manifest) {
                desktop_common::logging::log_warn("session", format!("cannot save window session: {err:#}"));
            }
        })
    }

    /// The profile lock may be released as soon as this returns. Flush the
    /// final snapshot before another process can open the same profile.
    pub(crate) fn stop(cx: &mut App) -> Option<Self> {
        if !cx.has_global::<Self>() {
            return None;
        }
        cx.global_mut::<Self>().pending = None;
        if let Some(write) = Self::snapshot(cx) {
            write();
        } else {
            // Even on capture failure, finish an in-progress write and
            // invalidate outstanding jobs before releasing the profile.
            let session = cx.global::<Self>();
            session.writer.lock().unwrap_or_else(|e| e.into_inner()).revision = session.revision;
        }
        Some(cx.remove_global::<Self>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop_common::window_state::WindowMode;
    use gpui::{Bounds, point, px, size};

    fn focused(target: FocusedTarget, always_on_top: bool) -> SavedWindow {
        SavedWindow {
            bounds: DocumentBounds {
                mode: WindowMode::Fullscreen,
                bounds: Bounds::new(point(px(-920.), px(50.)), size(px(810.), px(610.))),
                display: Some("second".into()),
                display_origin: point(px(-1920.), px(0.)),
            },
            document: Document::Focused { target, always_on_top },
        }
    }

    #[test]
    fn round_trip_keeps_first_occurrence_of_a_focused_entity() {
        let store = Store::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let task = FocusedTarget::Task(store.add_task("Example").unwrap().id);
        let manifest = Manifest {
            version: VERSION,
            windows: vec![focused(task, true), focused(FocusedTarget::Calendar, false), focused(task, false)],
        };
        write_atomic(&path, &manifest).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(serde_json::from_slice::<Manifest>(&bytes).unwrap(), manifest);
        assert_eq!(Manifest::read(&path, &store).unwrap(), manifest.windows[..2]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn interrupted_restore_is_skipped_until_a_healthy_snapshot_and_safe_mode_leaves_it_alone() {
        let store = Store::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let path = profile.join(FILE);
        let marker = profile.join(RESTORING);
        let session = |target| Manifest { version: VERSION, windows: vec![focused(target, false)] };
        let old = session(FocusedTarget::Calendar);
        write_atomic(&path, &old).unwrap();
        assert!(begin_restore(profile, true, &store).is_empty());
        assert!(!marker.exists());
        assert_eq!(begin_restore(profile, false, &store), old.windows);
        assert!(marker.exists());
        // Simulate a crash before the first window has rendered.
        assert!(begin_restore(profile, false, &store).is_empty());
        let mut writer = Writer::default();
        assert!(writer.commit(&path.join("missing"), 1, session(FocusedTarget::Today)).is_err());
        assert!(begin_restore(profile, false, &store).is_empty());
        assert_eq!(Manifest::read(&path, &store).unwrap(), old.windows);
        writer.commit(&path, 2, session(FocusedTarget::Today)).unwrap();
        assert!(!marker.exists());
        assert_eq!(begin_restore(profile, false, &store), session(FocusedTarget::Today).windows);
    }

    #[test]
    fn reject_invalid_sessions_before_replaying_any_window() {
        let store = Store::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        assert!(Manifest::read(&path, &store).unwrap().is_empty());
        let mut manifest = Manifest {
            version: VERSION + 1,
            windows: vec![focused(FocusedTarget::Today, false), focused(FocusedTarget::Focus, false)],
        };
        write_atomic(&path, &manifest).unwrap();
        assert!(Manifest::read(&path, &store).is_err());
        manifest.version = VERSION;
        manifest.windows[1].bounds.bounds.size.width = px(0.);
        write_atomic(&path, &manifest).unwrap();
        assert!(Manifest::read(&path, &store).is_err());
        manifest.windows = (0..=MAX_WINDOWS).map(|_| focused(FocusedTarget::Today, false)).collect();
        write_atomic(&path, &manifest).unwrap();
        assert!(Manifest::read(&path, &store).is_err());
        File::create(&path).unwrap().set_len(MAX_BYTES as u64 + 1).unwrap();
        assert!(Manifest::read(&path, &store).unwrap_err().to_string().contains("oversized"));
    }

    #[test]
    fn late_and_failed_snapshots_cannot_overwrite_a_newer_session() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut writer = Writer::default();
        let session = |target| Manifest { version: VERSION, windows: vec![focused(target, false)] };
        let saved = || serde_json::from_slice::<Manifest>(&fs::read(&path).unwrap()).unwrap();
        writer.commit(&path, 2, session(FocusedTarget::Calendar)).unwrap();
        writer.commit(&path, 1, session(FocusedTarget::Focus)).unwrap();
        assert_eq!(saved(), session(FocusedTarget::Calendar));
        assert!(writer.commit(&path.join("missing"), 4, session(FocusedTarget::Today)).is_err());
        writer.commit(&path, 3, session(FocusedTarget::Focus)).unwrap();
        assert_eq!(saved(), session(FocusedTarget::Calendar));
        writer.commit(&path, 5, session(FocusedTarget::Today)).unwrap();
        assert_eq!(saved(), session(FocusedTarget::Today));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
