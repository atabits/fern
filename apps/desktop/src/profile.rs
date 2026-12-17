//! Open the user's profile and recover any interrupted restore before starting
//! plugins, background sync or the daily backup.
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use desktop_common::diagnostics::DbHealth;
use fern_core::Store;
use fern_i18n::{self as i18n, Locale};
use gpui::{App, Window, WindowOptions, prelude::*};

const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// There is no AppView yet, and Windows release builds have no console. Show
/// the error without initializing plugins, sync or any profile-dependent UI.
pub(super) fn report_open_error(err: &anyhow::Error) {
    let detail = desktop_common::diagnostics::redact_sensitive(&format!("{err:#}"));
    desktop_common::logging::log_error("db", format!("database not opened: {detail}"));
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    let strings = Locale::system().strings();
    gpui::Application::with_platform(gpui_platform::current_platform(false)).run(move |cx| {
        let opened = cx.open_window(WindowOptions::default(), |window, cx| {
            let dismissed = window.prompt(
                gpui::PromptLevel::Critical,
                strings.db_open_failed,
                Some(&detail),
                &[strings.ok],
                cx,
            );
            cx.spawn(async move |cx| {
                let _ = dismissed.await;
                cx.update(|cx| cx.quit());
            })
            .detach();
            cx.new(|_| gpui::Empty)
        });
        if opened.is_err() {
            cx.quit();
        } else {
            cx.activate(true);
        }
    });
}

/// Keep the same diagnostic available in Settings after the warning closes.
pub(super) fn show_warning(window: &mut Window, cx: &mut App) {
    let strings = i18n::t(cx);
    let health = cx.global::<DbHealth>();
    let detail = desktop_common::diagnostics::redact_sensitive(&health.messages.join("\n"));
    let title = format!("{} · {}", strings.db_integrity, strings.db_integrity_issue);
    let dismissed = window.prompt(gpui::PromptLevel::Warning, &title, Some(&detail), &[strings.ok], cx);
    cx.spawn(async move |_| {
        let _ = dismissed.await;
    })
    .detach();
}

fn preserve_corrupt_database(dir: &Path, path: &Path, open_err: &anyhow::Error) -> Result<DbHealth> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%f");
    let corrupt_name = format!("tasks.db.corrupt-{stamp}");
    let corrupt_path = dir.join(&corrupt_name);
    desktop_common::diagnostics::log_event(
        "db",
        format!("failed to open database ({open_err:#}); preserving as {corrupt_name}"),
    );
    // Preflight the entire group. Move the main file last, so a failed
    // sidecar move cannot cause us to open a fresh DB next to a stale WAL.
    let mut files = Vec::new();
    for suffix in SIDECARS.into_iter().chain([""]) {
        let source = if suffix.is_empty() {
            path.to_owned()
        } else {
            dir.join(format!("tasks.db{suffix}"))
        };
        if !suffix.is_empty() && !source.try_exists()? {
            continue;
        }
        let target = dir.join(format!("{corrupt_name}{suffix}"));
        ensure!(
            std::fs::symlink_metadata(&source)?.is_file(),
            "expected a file at {}",
            source.display()
        );
        ensure!(!target.try_exists()?, "backup already exists at {}", target.display());
        files.push((source, target));
    }
    for (index, (source, target)) in files.iter().enumerate() {
        if let Err(err) = std::fs::rename(source, target) {
            for (original, moved) in files[..index].iter().rev() {
                if let Err(rollback) = std::fs::rename(moved, original) {
                    desktop_common::logging::log_error(
                        "db",
                        format!("cannot move {} back: {rollback}", moved.display()),
                    );
                }
            }
            return Err(err)
                .with_context(|| format!("cannot preserve {} as {}", source.display(), target.display()));
        }
    }
    Ok(DbHealth {
        healthy: false,
        messages: vec![format!("corrupt database preserved as {corrupt_name}")],
        recovered_corrupt_backup: Some(corrupt_path),
    })
}

/// Opens the data, whether it was just created (first start), its path, and startup DB health.
pub(super) fn open_store(dir: &Path) -> Result<(Store, bool, PathBuf, DbHealth)> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let path = dir.join("tasks.db");
    let first_start = !path.try_exists()?;
    if first_start {
        for suffix in SIDECARS {
            ensure!(
                !dir.join(format!("tasks.db{suffix}")).try_exists()?,
                "tasks.db is missing but tasks.db{suffix} is present. Check the profile before starting Fern."
            );
        }
    }
    let (mut store, recovered_health) = match Store::open(&path) {
        Ok(store) => (store, None),
        Err(open_err) if !first_start && Store::is_corruption_error(&open_err) => {
            let health = preserve_corrupt_database(dir, &path, &open_err)?;
            let fresh =
                Store::open(&path).context("failed to open fresh database after preserving corrupt database")?;
            (fresh, Some(health))
        }
        Err(err) => return Err(err),
    };
    let attachments = dir.join("attachments");
    store.recover_attachment_restore(&attachments)?;
    let pending = dir.join("restore.db");
    let claimed = dir.join("restore.in-progress.db");
    let welcome = first_start && !pending.try_exists()? && !claimed.try_exists()?;
    let mut restore_issue = None;
    if claimed.try_exists()? {
        // A crash could have happened either side of the SQLite commit. Never
        // replay the import over changes written after that commit.
        restore_issue = Some("interrupted restore".to_owned());
    } else if pending.try_exists()? {
        std::fs::rename(&pending, &claimed)?;
        match store.restore_from(&claimed, Some(&attachments)) {
            Ok(()) => {
                std::fs::remove_file(&claimed)?;
                desktop_common::logging::log_info("db", "restored pending backup on startup");
            }
            Err(err) => {
                // Refuse to launch if the previous attachment tree cannot be recovered.
                store.recover_attachment_restore(&attachments)?;
                restore_issue = Some(format!("failed to restore pending backup: {err:#}"));
            }
        }
    }
    if let Some(issue) = &mut restore_issue {
        let name = format!("restore.failed-{}.db", chrono::Local::now().format("%Y%m%d-%H%M%S-%f"));
        std::fs::rename(&claimed, dir.join(&name))?;
        issue.push_str(&format!(" (saved as {name})"));
        desktop_common::logging::log_error("db", issue.as_str());
    }
    let mut db_health = match recovered_health {
        Some(health) => health,
        None => match store.quick_check() {
            Ok(msgs) if msgs.len() == 1 && msgs[0].eq_ignore_ascii_case("ok") => DbHealth {
                healthy: true,
                messages: msgs,
                recovered_corrupt_backup: None,
            },
            Ok(msgs) => {
                if msgs.is_empty() {
                    desktop_common::diagnostics::log_event("db", "quick check returned no rows");
                } else {
                    for msg in &msgs {
                        desktop_common::diagnostics::log_event("db", format!("quick check: {msg}"));
                    }
                }
                DbHealth {
                    healthy: false,
                    messages: msgs,
                    recovered_corrupt_backup: None,
                }
            }
            Err(err) => {
                let msg = format!("quick check failed: {err:#}");
                desktop_common::diagnostics::log_event("db", &msg);
                DbHealth {
                    healthy: false,
                    messages: vec![msg],
                    recovered_corrupt_backup: None,
                }
            }
        },
    };
    if let Some(issue) = restore_issue {
        if db_health.healthy {
            db_health.messages.clear();
        }
        db_health.healthy = false;
        db_health.messages.push(issue);
    }
    Ok((store, welcome, path, db_health))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_store_reports_healthy_db_on_fresh_and_existing_store() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("fern-open-healthy-{}", uuid::Uuid::now_v7()));
        let (store, first_start, db_path, health) = open_store(&dir)?;
        assert!(first_start);
        assert_eq!(db_path, dir.join("tasks.db"));
        assert!(health.healthy);
        assert_eq!(health.messages, vec!["ok"]);
        assert!(health.recovered_corrupt_backup.is_none());
        store.add_task("Keep me")?;
        drop(store);

        let (reopened, first_start2, _, health2) = open_store(&dir)?;
        assert!(!first_start2);
        assert!(health2.healthy);
        assert_eq!(reopened.tasks()?.len(), 1);
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn newer_profile_is_never_renamed_or_reset() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("fern-newer-{}", uuid::Uuid::now_v7()));
        let (store, _, path, _) = open_store(&dir)?;
        store.add_task("Keep me")?;
        drop(store);
        // SQLite's user_version is the big-endian word at offset 60.
        let mut bytes = std::fs::read(&path)?;
        let old_version = fern_core::SCHEMA_VERSION as u32;
        bytes[60..64].copy_from_slice(&(old_version + 1).to_be_bytes());
        std::fs::write(&path, &bytes)?;
        let error = open_store(&dir).err().expect("must require a newer Fern");
        assert!(error.to_string().contains("newer version"));
        assert_eq!(std::fs::read(&path)?, bytes);
        bytes[60..64].copy_from_slice(&old_version.to_be_bytes());
        std::fs::write(&path, &bytes)?;
        assert_eq!(Store::open(&path)?.tasks()?[0].title, "Keep me");
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn failed_pending_restore_retains_the_original_profile_and_a_retry_copy() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("fern-restore-{}", uuid::Uuid::now_v7()));
        let (store, _, _, _) = open_store(&dir)?;
        store.add_task("Original")?;
        drop(store);
        let imported = Store::open_in_memory()?;
        imported.add_task("Imported")?;
        let files = dir.join("attachments");
        std::fs::create_dir_all(&files)?;
        imported.backup_to(&dir.join("restore.db"), Some(&files))?;
        let collision = dir.join(format!("attachments.restore.{}", std::process::id()));
        std::fs::write(&collision, "occupied")?;
        let (store, _, _, health) = open_store(&dir)?;
        assert!(!health.healthy);
        assert!(health.messages[0].contains("restore.failed-"));
        assert_eq!(store.tasks()?[0].title, "Original");
        store.backup_to(&dir.join("next.db"), Some(&files))?;
        drop(store);
        std::fs::remove_file(collision)?;
        let failed = std::fs::read_dir(&dir)?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("restore.failed-"))
            .expect("preserve failed restore")
            .path();
        assert_eq!(open_store(&dir)?.0.tasks()?[0].title, "Original");
        Store::stage_restore(&failed, &dir.join("restore.db"))?;
        let (restored, _, _, health) = open_store(&dir)?;
        assert!(health.healthy);
        assert_eq!(restored.tasks()?[0].title, "Imported");
        drop(restored);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn open_store_preserves_corrupt_db_then_opens_fresh_store() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("fern-open-corrupt-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir)?;
        let db = dir.join("tasks.db");
        std::fs::write(&db, b"definitely not a valid sqlite database file")?;

        let (store, first_start, db_path, health) = open_store(&dir)?;
        assert!(!first_start);
        assert_eq!(db_path, db);
        assert!(!health.healthy);
        let preserved = health
            .recovered_corrupt_backup
            .as_ref()
            .expect("corrupt backup path must be recorded");
        let preserved_name = preserved
            .file_name()
            .and_then(|n| n.to_str())
            .expect("valid utf-8 filename");
        assert!(
            preserved_name.starts_with("tasks.db.corrupt-"),
            "unexpected name: {preserved_name}"
        );
        assert_eq!(
            std::fs::read(preserved).with_context(|| format!("reading {}", preserved.display()))?,
            b"definitely not a valid sqlite database file"
        );
        assert!(
            health.messages.iter().any(|m| m.contains(preserved_name)),
            "expected preserved filename in health messages: {:?}",
            health.messages
        );

        // Fresh store must be healthy and writable.
        assert_eq!(store.integrity_check()?, vec!["ok"]);
        store.add_task("Fresh start after recovery")?;
        assert_eq!(store.tasks()?.len(), 1);

        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn unavailable_profile_and_orphan_wal_never_create_a_replacement() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("fern-unavailable-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("tasks.db"))?;
        assert!(open_store(&dir).is_err());
        assert!(dir.join("tasks.db").is_dir());
        std::fs::remove_dir(dir.join("tasks.db"))?;
        let wal = dir.join("tasks.db-wal");
        std::fs::write(&wal, b"preserve me")?;
        assert!(open_store(&dir).is_err());
        assert!(!dir.join("tasks.db").exists());
        assert_eq!(std::fs::read(&wal)?, b"preserve me");
        let db = dir.join("tasks.db");
        std::fs::write(&db, b"corrupt")?;
        std::fs::create_dir(dir.join("tasks.db-shm"))?;
        assert!(preserve_corrupt_database(&dir, &db, &anyhow::anyhow!("corrupt page")).is_err());
        assert_eq!(std::fs::read(&db)?, b"corrupt");
        assert_eq!(std::fs::read(&wal)?, b"preserve me");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn preserve_corrupt_database_moves_wal_and_shm_sidecars_alongside_db() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("fern-preserve-sidecars-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir)?;
        let db = dir.join("tasks.db");
        let wal = dir.join("tasks.db-wal");
        let shm = dir.join("tasks.db-shm");
        std::fs::write(&db, b"corrupt main db")?;
        std::fs::write(&wal, b"corrupt wal bytes")?;
        std::fs::write(&shm, b"corrupt shm bytes")?;

        let health = preserve_corrupt_database(&dir, &db, &anyhow::anyhow!("corrupt page"))?;
        assert!(!health.healthy);
        let preserved = health
            .recovered_corrupt_backup
            .as_ref()
            .expect("corrupt backup path must be recorded");
        let preserved_name = preserved
            .file_name()
            .and_then(|n| n.to_str())
            .expect("valid utf-8 filename");
        assert!(preserved_name.starts_with("tasks.db.corrupt-"));
        assert!(!db.exists());
        assert!(!wal.exists());
        assert!(!shm.exists());
        assert_eq!(std::fs::read(preserved)?, b"corrupt main db");
        assert_eq!(
            std::fs::read(dir.join(format!("{preserved_name}-wal")))?,
            b"corrupt wal bytes"
        );
        assert_eq!(
            std::fs::read(dir.join(format!("{preserved_name}-shm")))?,
            b"corrupt shm bytes"
        );

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
