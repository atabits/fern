//! Blocking Protocol v3 exchange. The caller owns authentication, cancellation
//! and scheduling. A batch's incoming pages share one deferred-FK transaction.

use anyhow::{Result, ensure};
use fern_core::Store;
use fern_core::e2ee::E2eeKey;
use fern_core::sync::{DEFAULT_SYNC_BATCH_BYTES, SyncOutcome, parse_sync_answer_changes};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SyncPeer {
    /// Cloud chooses page sizes. Keep the existing authenticated request shape.
    Cloud,
    /// fern-server supports the optional v3 `limit` on pushes and pulls.
    SelfHosted,
}

// Older v3 servers count rows only. Shrink the pull further when the actual
// encoded response exceeds the HTTP transport's limit.
const PAGE_ROWS: usize = 32;
const MAX_BUFFERED_BYTES: usize = 512 * 1024 * 1024;
const MAX_PULL_PAGES: usize = 4096;
const MAX_PUSH_BATCHES: usize = 1024;

/// `None` means the account or configuration changed while the exchange was
/// in flight. Any incomplete pull must leave both stored cursors untouched.
pub fn run_sync_exchange(
    store: &Store,
    peer: SyncPeer,
    key: Option<&E2eeKey>,
    post: impl FnMut(&Value) -> Result<Value>,
    still_valid: impl Fn(&Store) -> bool,
) -> Result<Option<SyncOutcome>> {
    run_sync_exchange_with_commits(store, peer, key, post, still_valid, || {})
}

/// Report each durable change to the workspace, even if a subsequent request
/// fails. Partial pages and acknowledgements alone never invalidate a view.
pub fn run_sync_exchange_with_commits(
    store: &Store,
    peer: SyncPeer,
    key: Option<&E2eeKey>,
    mut post: impl FnMut(&Value) -> Result<Value>,
    still_valid: impl Fn(&Store) -> bool,
    mut committed: impl FnMut(),
) -> Result<Option<SyncOutcome>> {
    let mut total = SyncOutcome::default();
    let mut rows = PAGE_ROWS;
    for _ in 0..MAX_PUSH_BATCHES {
        if !still_valid(store) {
            return Ok(None);
        }
        let (request, more_outbound) = store.sync_request_batched_with_key(key, DEFAULT_SYNC_BATCH_BYTES)?;
        let sent = request.sent();
        let mut body = request.body;
        let mut position = body["since"].as_i64().unwrap_or_default();
        let mut changes = Vec::new();
        let mut superseded = Vec::new();
        let mut buffered = 0usize;
        let mut pages = 0;
        loop {
            let pushing = body["changes"].as_array().is_some_and(|c| !c.is_empty());
            if peer == SyncPeer::SelfHosted {
                // A push can carry one-off `superseded` rows. Never replay it to
                // negotiate size with an older server that has already committed.
                body["limit"] = Value::from(if pushing { 1 } else { rows });
            }
            if !still_valid(store) {
                return Ok(None);
            }
            let answer = match post(&body) {
                Err(err)
                    if peer == SyncPeer::SelfHosted
                        && !pushing
                        && rows > 1
                        && matches!(
                            err.downcast_ref::<ureq::Error>(),
                            Some(ureq::Error::BodyExceedsLimit(_))
                        ) =>
                {
                    rows /= 2;
                    continue;
                }
                result => result?,
            };
            if !still_valid(store) {
                return Ok(None);
            }
            let (page, conflicts, next, more) = parse_sync_answer_changes(&answer)?;
            drop(answer);
            // A retry can fetch any missing page, but the server no longer has
            // the note replaced by this push. Save that copy before the next
            // network operation. Incoming rows still commit together at the end.
            if more && pushing && !conflicts.is_empty() {
                let preserved = store.preserve_push_conflicts(&conflicts, key)?;
                if preserved > 0 {
                    committed();
                }
                total.conflicts_preserved += preserved;
            } else {
                buffered += conflicts.iter().map(|c| c.buffered_bytes()).sum::<usize>();
                superseded.extend(conflicts);
            }
            // An empty final page may repeat its cursor. A newly reset server
            // may also have an earlier final position on the initial request.
            ensure!(
                next >= 0 && (pages == 0 || next >= position) && (!more || next > position),
                "sync server returned an invalid page position ({position} -> {next})"
            );
            buffered += page.iter().map(|c| c.buffered_bytes()).sum::<usize>();
            ensure!(
                buffered <= MAX_BUFFERED_BYTES,
                "sync pull exceeds the in-memory batch limit"
            );
            changes.extend(page);
            position = next;
            pages += 1;
            if !more {
                break;
            }
            ensure!(
                pages < MAX_PULL_PAGES,
                "sync pull still has more pages after {pages} requests"
            );
            body = store.sync_pull_request(Some(position), None)?.body;
        }
        if !still_valid(store) {
            return Ok(None);
        }
        let outcome = store.finish_paginated_sync_with_key(sent, position, &changes, &superseded, key)?;
        if outcome.applied > 0 || outcome.conflicts_preserved > 0 {
            committed();
        }
        total.applied += outcome.applied;
        total.conflicts_preserved += outcome.conflicts_preserved;
        if !more_outbound {
            return Ok(Some(total));
        }
    }
    anyhow::bail!("sync still has outgoing changes after {MAX_PUSH_BATCHES} batches")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fern_core::sync::SyncConfig;
    use fern_server::Server;
    use serde_json::json;

    #[test]
    fn encrypted_pull_over_http_keeps_dependencies_across_pages() -> Result<()> {
        let key = E2eeKey::from_raw_bytes([7; 32]);
        let source = Store::open_in_memory()?;
        let child = source.add_task("child")?;
        let parent = source.add_task("parent")?;
        source.set_parent(child.id, Some(parent.id))?;
        for i in 0..63 {
            source.add_task(&format!("Note {i}"))?;
        }
        // Force the parent to be sent after the child, across a page boundary.
        source.set_notes(parent.id, "parent notes")?;
        let mut server = Server::open_in_memory()?;
        let legacy = source.sync_request_with_key(Some(&key))?;
        assert!(legacy.body.get("limit").is_none());
        server.sync(&legacy.body)?;

        let http = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = http.server_addr().to_ip().unwrap().port();
        let token = "local-exchange-test-only";
        std::thread::spawn(move || fern_server::serve(&http, server, token));
        let config = SyncConfig {
            server: format!("http://127.0.0.1:{port}"),
            token: token.to_owned(),
            ..Default::default()
        };
        let other = Store::open_in_memory()?;
        let mut pages = 0;
        let result = run_sync_exchange(
            &other,
            SyncPeer::SelfHosted,
            Some(&key),
            |body| {
                assert_eq!(body["limit"], PAGE_ROWS);
                assert!(body["changes"].as_array().unwrap().is_empty());
                pages += 1;
                crate::sync::post(&config, body)
            },
            |_| true,
        )?
        .unwrap();
        assert_eq!(pages, 3);
        assert_eq!(result.applied, 65);
        assert_eq!(other.task(child.id)?.unwrap().parent_id, Some(parent.id));
        assert_eq!(other.task(parent.id)?.unwrap().notes, "parent notes");
        assert!(!other.has_unsent_changes()?);
        Ok(())
    }

    #[test]
    fn interrupted_pull_restarts_at_last_commit_and_finishes_after_64_pages() -> Result<()> {
        let source = Store::open_in_memory()?;
        for i in 0..65 {
            source.add_task(&format!("Note {i}"))?;
        }
        let mut server = Server::open_in_memory()?;
        server.sync(&source.sync_request()?.body)?;
        let other = Store::open_in_memory()?;
        let local = other.add_task("Unacknowledged")?;
        for interrupt in [true, false] {
            let mut pages = 0;
            let mut commits = 0;
            let result = run_sync_exchange_with_commits(
                &other,
                SyncPeer::SelfHosted,
                None,
                |body| {
                    assert!(body["limit"].as_u64().unwrap() > 0);
                    assert_eq!(body["since"], pages);
                    if pages == 0 {
                        assert_eq!(body["changes"][0]["key"], local.id.to_string());
                    } else {
                        assert_eq!(body["changes"], json!([]));
                    }
                    if interrupt && pages == 2 {
                        anyhow::bail!("connection closed");
                    }
                    pages += 1;
                    let mut request = body.clone();
                    request["limit"] = json!(1);
                    server.sync(&request)
                },
                |_| true,
                || commits += 1,
            );
            assert_eq!(commits, usize::from(!interrupt));
            if interrupt {
                assert!(result.is_err());
                assert_eq!(other.tasks()?.len(), 1);
                assert_eq!(other.sync_seen_position()?, 0);
                assert!(other.has_unsent_changes()?);
            } else {
                assert_eq!(result?.unwrap().applied, 65);
                assert_eq!(pages, 65);
                assert_eq!(other.tasks()?.len(), 66);
                assert!(!other.has_unsent_changes()?);
            }
        }
        Ok(())
    }

    #[test]
    fn cloud_edits_survive_failed_auth_restart_and_same_account_sign_in() -> Result<()> {
        use desktop_common::sync::CloudApiError;
        use fern_core::cloud::CloudMeta;

        let meta = CloudMeta {
            server_url: "https://cloud.example.org".into(),
            user_id: "original-user".into(),
            email: "local@example.org".into(),
            ..Default::default()
        };
        let key = E2eeKey::from_raw_bytes([42; 32]);
        let mut server = Server::open_in_memory()?;
        let dir = std::env::temp_dir().join(format!("fern-reauth-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("tasks.db");
        let local = Store::open(&path)?;
        local.set_cloud_meta(Some(&meta))?;
        let id = local.add_task("Already synced")?.id;
        run_sync_exchange(&local, SyncPeer::Cloud, Some(&key), |b| server.sync(b), |_| true)?;
        let seen = local.sync_seen_position()?;
        assert!(seen > 0);
        assert!(!local.has_unsent_changes()?);

        local.set_notes(id, "Offline edit")?;
        let new_id = local.add_task("Offline task")?.id;
        let failed = run_sync_exchange(
            &local, SyncPeer::Cloud, Some(&key),
            |_| Err(CloudApiError::NotSignedIn.into()), |_| true,
        );
        assert!(failed.is_err());
        assert!(local.has_unsent_changes()?);
        drop(local);

        let reopened = Store::open(&path)?;
        reopened.set_cloud_meta(Some(&meta))?;
        assert_eq!(reopened.sync_seen_position()?, seen);
        assert!(reopened.has_unsent_changes()?);
        run_sync_exchange(&reopened, SyncPeer::Cloud, Some(&key), |body| {
            assert_eq!(body["since"], seen);
            assert!(reopened.has_unsent_changes()?);
            assert!(!body.to_string().contains("Offline"));
            server.sync(body)
        }, |_| true)?;
        assert!(!reopened.has_unsent_changes()?);
        drop(reopened);
        std::fs::remove_dir_all(dir)?;

        let second = Store::open_in_memory()?;
        run_sync_exchange(&second, SyncPeer::Cloud, Some(&key), |b| server.sync(b), |_| true)?;
        assert_eq!(second.tasks()?.len(), 2);
        assert_eq!(second.task(id)?.unwrap().notes, "Offline edit");
        assert_eq!(second.task(new_id)?.unwrap().title, "Offline task");
        Ok(())
    }

    #[test]
    fn cloud_preserves_an_encrypted_overwritten_note_if_the_next_page_fails() -> Result<()> {
        let key = E2eeKey::from_raw_bytes([17; 32]);
        let local = Store::open_in_memory()?;
        let task = local.add_task("Shared")?;
        local.set_notes(task.id, "Remote draft")?;
        let mut remote = local.sync_request_with_key(Some(&key))?.body;
        remote["device"] = json!("another-device");
        remote["changes"][0]["at"] = json!(1);
        let mut server = Server::open_in_memory()?;
        server.sync(&remote)?;
        let source = Store::open_in_memory()?;
        source.add_task("First page")?;
        source.add_task("Second page")?;
        server.sync(&source.sync_request_with_key(Some(&key))?.body)?;
        local.set_notes(task.id, "Local draft")?;

        for interrupt in [true, false] {
            let mut calls = 0;
            let mut commits = 0;
            let result = run_sync_exchange_with_commits(
                &local,
                SyncPeer::Cloud,
                Some(&key),
                |body| {
                    // Keep the payload accepted by existing Cloud endpoints.
                    assert_eq!(body.as_object().unwrap().len(), 4);
                    for field in ["device", "protocol", "changes", "since"] {
                        assert!(body.get(field).is_some());
                    }
                    assert_eq!(body["protocol"], 3);
                    calls += 1;
                    if calls == 2 && interrupt {
                        anyhow::bail!("second page unavailable");
                    }
                    let mut request = body.clone();
                    request["limit"] = json!(1); // The API chooses its own page size.
                    server.sync(&request)
                },
                |_| true,
                || commits += 1,
            );
            assert_eq!(commits, 1);
            assert_eq!(calls, 2);
            if interrupt {
                assert!(result.is_err());
                assert!(local.has_unsent_changes()?);
                assert_eq!(local.sync_seen_position()?, 0);
                assert_eq!(local.tasks()?.len(), 1);
            } else {
                assert_eq!(result?.unwrap().applied, 2);
                assert!(!local.has_unsent_changes()?);
                assert_eq!(local.tasks()?.len(), 3);
            }
            let notes = local.task(task.id)?.unwrap().notes;
            assert!(notes.starts_with("Local draft"));
            assert_eq!(notes.matches("Remote draft").count(), 1);
        }
        Ok(())
    }

    #[test]
    fn invalid_cursor_or_account_switch_does_not_acknowledge_changes() -> Result<()> {
        let store = Store::open_in_memory()?;
        store.add_task("Pending")?;
        let valid = std::cell::Cell::new(true);
        for cancel in [false, true] {
            let result = run_sync_exchange(
                &store,
                SyncPeer::Cloud,
                None,
                |body| {
                    assert!(body.get("limit").is_none());
                    valid.set(!cancel);
                    Ok(json!({"position": 0, "changes": [], "has_more": true}))
                },
                |_| valid.get(),
            );
            if cancel {
                assert!(result?.is_none());
            } else {
                assert!(result.is_err());
            }
            assert!(store.has_unsent_changes()?);
            assert_eq!(store.sync_seen_position()?, 0);
        }
        Ok(())
    }

    #[test]
    fn only_a_read_only_oversized_self_hosted_request_can_be_retried() -> Result<()> {
        let store = Store::open_in_memory()?;
        let mut limits = Vec::new();
        run_sync_exchange(
            &store,
            SyncPeer::SelfHosted,
            None,
            |body| {
                limits.push(body["limit"].as_u64().unwrap());
                if limits.len() == 1 {
                    return Err(ureq::Error::BodyExceedsLimit(1024).into());
                }
                Ok(json!({"position": 5, "changes": []}))
            },
            |_| true,
        )?;
        assert_eq!(limits, [PAGE_ROWS as u64, PAGE_ROWS as u64 / 2]);
        assert_eq!(store.sync_seen_position()?, 5);

        store.add_task("Pending")?;
        for peer in [SyncPeer::Cloud, SyncPeer::SelfHosted] {
            let mut calls = 0;
            let result = run_sync_exchange(
                &store,
                peer,
                None,
                |_| {
                    calls += 1;
                    Err(ureq::Error::BodyExceedsLimit(1024).into())
                },
                |_| true,
            );
            assert!(result.is_err());
            assert_eq!(calls, 1);
            assert!(store.has_unsent_changes()?);
        }
        Ok(())
    }
}
