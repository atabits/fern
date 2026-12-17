//! Restore a complete, validated SQLite snapshot and its optional attachment directory.
//! Only the final SQLite backup writes to the live DB. A local (unsynced) setting in
//! that same commit tells startup which directory belongs to it after an interruption.
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rusqlite::{
    Connection, OpenFlags,
    backup::{Backup, StepResult},
};
use uuid::Uuid;

use super::{Store, is_safe_attachment_name};

const RESTORE_ID: &str = "_fern_local_restore_id";

fn copy_database(source: &Connection, target: &mut Connection) -> Result<()> {
    // SQLite rolls the destination transaction back on error or an unfinished backup.
    let backup = Backup::new(source, target)?;
    ensure!(backup.step(-1)? == StepResult::Done, "database busy during restore");
    Ok(())
}

fn commit_restore(source: &Connection, target: &mut Connection) -> Result<()> {
    // A restore retires the previous attachment tree. Make this single commit
    // durable before retiring it, even when normal edits use synchronous=NORMAL.
    let previous: i64 = target.pragma_query_value(None, "synchronous", |row| row.get(0))?;
    target.pragma_update(None, "synchronous", "FULL")?;
    let result = copy_database(source, target);
    let reset = target.pragma_update(None, "synchronous", previous);
    result?;
    reset?;
    Ok(())
}

fn sibling(dir: &Path, suffix: &str) -> Result<PathBuf> {
    let mut name = dir.file_name().context("missing attachment folder name")?.to_owned();
    name.push(suffix);
    Ok(dir.with_file_name(name))
}

fn save_file(path: &Path, contents: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    })?
    .sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

impl Store {
    /// Stage a consistent snapshot (including any WAL), leaving a previous pending
    /// restore untouched until the new source has been copied and checked.
    pub fn stage_restore(source: &Path, target: &Path) -> Result<()> {
        Self::check_backup(source)?;
        let parent = target.parent().context("missing restore directory")?;
        let temp = tempfile::NamedTempFile::new_in(parent)?.into_temp_path();
        let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.backup(rusqlite::MAIN_DB, &temp, rusqlite::backup::NO_PROGRESS)?;
        drop(db);
        Self::check_backup(&temp)?;
        temp.persist(target)?;
        sync_directory(parent)
    }

    /// Import a backup without exposing a half-migrated database to the application.
    /// Daily DB-only copies intentionally leave the current attachment folder alone.
    pub fn restore_from(&mut self, path: &Path, attachments: Option<&Path>) -> Result<()> {
        Self::check_backup(path)?;
        let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // An empty SQLite filename creates a private, automatically removed temp DB.
        #[cfg(not(target_arch = "wasm32"))]
        let mut candidate = Connection::open("")?;
        #[cfg(target_arch = "wasm32")]
        let mut candidate = Connection::open_in_memory()?;
        copy_database(&source, &mut candidate)?;
        drop(source);
        candidate.pragma_update(None, "foreign_keys", true)?;
        Self::migrate(&candidate)?;
        let staged = Store {
            conn: candidate,
            attachments_dir: None,
        };
        ensure!(staged.quick_check()? == ["ok"], "backup failed SQLite integrity check");
        ensure!(
            !staged.conn.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "broken references in backup"
        );
        // Reject unrelated or incomplete files claiming the current schema version.
        staged.table_counts()?;
        // quick_check cannot detect a BLOB in a TEXT column or a malformed ID.
        staged.tasks()?;
        staged.lists()?;
        staged.tags()?;
        staged.delete_setting(RESTORE_ID)?;
        let bundled = staged
            .conn
            .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='backup_files'")?
            .exists([])?;
        if let Some(dir) = attachments.filter(|_| bundled) {
            let journal = sibling(dir, ".restore-journal")?;
            ensure!(!journal.try_exists()?, "unfinished attachment restore");
            let parent = dir.parent().context("missing attachment directory")?;
            fs::create_dir_all(parent)?;
            let stage = sibling(dir, &format!(".restore.{}", std::process::id()))?;
            // Create exclusively. Never remove an existing directory on a name collision.
            let temp = tempfile::Builder::new()
                .prefix(stage.file_name().context("missing stage name")?)
                .rand_bytes(0)
                .tempdir_in(parent)?;
            let token = Uuid::now_v7().to_string();
            staged.prepare_files(dir, temp.path(), &token)?;
            fs::rename(temp.path(), &journal)?;
            let _ = temp.keep();
            let result = (|| {
                sync_directory(parent)?;
                if !journal.join("absent").try_exists()? {
                    fs::rename(dir, journal.join("previous"))?;
                }
                fs::rename(journal.join("incoming"), dir)?;
                sync_directory(&journal)?;
                sync_directory(parent)?;
                commit_restore(&staged.conn, &mut self.conn)
            })();
            self.recover_attachment_restore(dir)?;
            result
        } else {
            if bundled {
                staged.conn.execute_batch("DROP TABLE backup_files")?;
            }
            commit_restore(&staged.conn, &mut self.conn)
        }
    }

    fn prepare_files(&self, dir: &Path, stage: &Path, token: &str) -> Result<()> {
        let incoming = stage.join("incoming");
        fs::create_dir(&incoming)?;
        if dir.try_exists()? {
            ensure!(fs::symlink_metadata(dir)?.is_dir(), "expected an attachment directory");
        } else {
            save_file(&stage.join("absent"), b"")?;
        }
        {
            let mut query = self.conn.prepare("SELECT name, data FROM backup_files")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let name: String = row.get(0)?;
                ensure!(is_safe_attachment_name(&name), "invalid attachment filename in backup");
                save_file(&incoming.join(name), row.get_ref(1)?.as_blob()?)?;
            }
        }
        self.check_attachments(dir, &incoming)?;
        self.conn.execute_batch("DROP TABLE backup_files")?;
        self.set_setting(RESTORE_ID, token)?;
        save_file(&stage.join("id"), token.as_bytes())?;
        sync_directory(&incoming)?;
        sync_directory(stage)
    }

    fn check_attachments(&self, current: &Path, incoming: &Path) -> Result<()> {
        let mut query = self.conn.prepare("SELECT id, name, size FROM task_attachments")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let size = u64::try_from(row.get::<_, i64>(2)?).context("negative attachment size")?;
            let storage_name = format!("{id}-{name}");
            ensure!(is_safe_attachment_name(&storage_name), "invalid attachment name");
            let dest = incoming.join(&storage_name);
            if dest.try_exists()? {
                ensure!(
                    dest.metadata()?.len() == size,
                    "incorrect attachment size for {storage_name}"
                );
                continue;
            }

            // Metadata can arrive over Cloud before the bytes. Keep an existing
            // local copy for the same immutable attachment ID when available.
            let local = current.join(&storage_name);
            if local.try_exists()? {
                let meta = fs::symlink_metadata(&local)?;
                if meta.is_file() && meta.len() == size {
                    let mut from = fs::File::open(local)?;
                    let mut to = fs::File::create_new(dest)?;
                    ensure!(
                        std::io::copy(&mut from, &mut to)? == size,
                        "attachment changed during restore"
                    );
                    to.sync_all()?;
                }
            }
        }
        Ok(())
    }

    /// Called by the desktop before opening windows or starting background work.
    /// Before SQLite commits, undo any file swaps. Afterwards keep the new directory.
    /// The two rollback renames are independently restartable.
    pub fn recover_attachment_restore(&self, dir: &Path) -> Result<()> {
        let journal = sibling(dir, ".restore-journal")?;
        if !journal.try_exists()? {
            return Ok(());
        }
        ensure!(fs::symlink_metadata(&journal)?.is_dir(), "invalid restore journal");
        let token = fs::read_to_string(journal.join("id"))?;
        let id = Uuid::parse_str(&token)?;
        let committed = self.setting(RESTORE_ID)?.as_deref() == Some(&token);
        let previous = journal.join("previous");
        let incoming = journal.join("incoming");
        if committed {
            ensure!(
                dir.is_dir() && !incoming.try_exists()?,
                "restored attachments unavailable"
            );
        } else {
            let absent = journal.join("absent").try_exists()?;
            if !incoming.try_exists()? {
                ensure!(absent || previous.is_dir(), "missing previous attachments");
                fs::rename(dir, &incoming)?;
            }
            if previous.try_exists()? {
                ensure!(!dir.try_exists()?, "unexpected directory during restore rollback");
                fs::rename(&previous, dir)?;
            }
        }
        // Retire the journal before removing any files needed for a restart.
        let retired = sibling(dir, &format!(".retired-{id}"))?;
        fs::rename(&journal, &retired)?;
        sync_directory(dir.parent().context("missing attachment directory")?)?;
        if committed {
            self.delete_setting(RESTORE_ID)?;
        }
        fs::remove_dir_all(retired)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_incomplete_backups_and_busy_destination_without_losing_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let db_path = root.join("tasks.db");
        let files = root.join("attachments");
        fs::create_dir(&files)?;
        fs::write(files.join("before"), "before")?;
        let mut live = Store::open(&db_path)?;
        live.add_task("existing")?;
        let backup = root.join("backup.db");
        let source = Store::open_in_memory()?;
        source.add_task("imported")?;
        let assets = root.join("assets");
        fs::create_dir(&assets)?;
        fs::write(assets.join("after"), "after")?;
        source.backup_to(&backup, Some(&assets))?;
        let writer = Connection::open(&db_path)?;
        writer.execute_batch("BEGIN IMMEDIATE")?;
        live.conn.busy_timeout(std::time::Duration::from_millis(10))?;
        assert!(live.restore_from(&backup, Some(&files)).is_err());
        writer.execute_batch("ROLLBACK")?;
        assert_eq!(live.tasks()?[0].title, "existing");
        assert_eq!(fs::read_to_string(files.join("before"))?, "before");
        assert!(!files.join("after").exists());
        assert!(!root.join("attachments.restore-journal").exists());
        let bad = Connection::open(&backup)?;
        bad.execute_batch("DROP TABLE task_attachments")?;
        drop(bad);
        assert!(live.restore_from(&backup, Some(&files)).is_err());
        assert_eq!(live.tasks()?[0].title, "existing");
        assert!(files.join("before").exists());
        live.backup_to(&root.join("next.db"), Some(&files))?;
        Ok(())
    }

    #[test]
    fn rejects_truncated_blobs_and_retains_downloads_missing_from_a_cloud_snapshot() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let db_path = root.join("tasks.db");
        let files = root.join("attachments");
        fs::create_dir(&files)?;
        let mut live = Store::open(&db_path)?;
        live.add_task("existing")?;
        let source = Store::open_in_memory()?;
        let task = source.add_task("cloud")?;
        let original = root.join("ticket.txt");
        fs::write(&original, b"seat 14C")?;
        let attachment = source.add_attachment(task.id, &original, &files)?;
        let backup = root.join("backup.db");
        source.backup_to(&backup, Some(&files))?;

        let copy = Connection::open(&backup)?;
        copy.execute("UPDATE backup_files SET data = x'00'", [])?;
        assert!(live.restore_from(&backup, Some(&files)).is_err());
        assert_eq!(live.tasks()?[0].title, "existing");
        assert_eq!(fs::read(attachment.path(&files))?, b"seat 14C");

        copy.execute("DELETE FROM backup_files", [])?;
        drop(copy);
        live.restore_from(&backup, Some(&files))?;
        assert_eq!(live.tasks()?[0].title, "cloud");
        assert_eq!(fs::read(attachment.path(&files))?, b"seat 14C");
        let empty = root.join("new-device");
        live.restore_from(&backup, Some(&empty))?;
        assert_eq!(live.attachments(task.id)?, [attachment]);
        assert_eq!(fs::read_dir(empty)?.count(), 0);
        let mode: i64 = live.conn.pragma_query_value(None, "synchronous", |row| row.get(0))?;
        assert_eq!(mode, 1, "ordinary writes keep synchronous=NORMAL");
        Ok(())
    }

    #[test]
    fn interrupted_directory_swaps_recover_on_either_side_of_sqlite_commit() -> Result<()> {
        for existing in [false, true] {
            for phase in 0..=3 {
                let tmp = tempfile::tempdir()?;
                let db = tmp.path().join("tasks.db");
                let dir = tmp.path().join("attachments");
                let journal = sibling(&dir, ".restore-journal")?;
                let token = Uuid::now_v7().to_string();
                let store = Store::open(&db)?;
                fs::create_dir_all(journal.join("incoming"))?;
                fs::write(journal.join("id"), &token)?;
                fs::write(journal.join("incoming/new"), "new")?;
                if existing {
                    fs::create_dir(&dir)?;
                    fs::write(dir.join("old"), "old")?;
                } else {
                    fs::write(journal.join("absent"), "")?;
                }
                if phase >= 1 && existing {
                    fs::rename(&dir, journal.join("previous"))?;
                }
                if phase >= 2 {
                    fs::rename(journal.join("incoming"), &dir)?;
                }
                if phase == 3 {
                    store.set_setting(RESTORE_ID, &token)?;
                }
                drop(store);
                let reopened = Store::open(&db)?;
                reopened.recover_attachment_restore(&dir)?;
                reopened.recover_attachment_restore(&dir)?;
                assert_eq!(dir.join("new").exists(), phase == 3);
                assert_eq!(dir.join("old").exists(), phase != 3 && existing);
                assert!(reopened.setting(RESTORE_ID)?.is_none());
                assert!(!journal.exists());
            }
        }
        Ok(())
    }

    #[test]
    fn old_schema_and_wal_are_staged_without_mutating_the_source() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("legacy.db");
        let db = Connection::open(&path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        let old = crate::SCHEMA_VERSION - 1;
        crate::store::apply_migrations_up_to(&db, old)?;
        db.execute("INSERT INTO settings (key, value) VALUES ('locale', 'ru')", [])?;
        let target = tmp.path().join("restore.db");
        Store::stage_restore(&path, &target)?;
        assert!(Store::stage_restore(&tmp.path().join("missing"), &target).is_err());
        let mut destination = Store::open_in_memory()?;
        destination.restore_from(&target, Some(&tmp.path().join("files")))?;
        assert_eq!(destination.schema_version()?, crate::SCHEMA_VERSION);
        assert_eq!(destination.setting("locale")?.as_deref(), Some("ru"));
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
            old as i64
        );
        Ok(())
    }
}
