# Importing from TickTick

Fern can import your TickTick lists and tasks in two ways:

1. In the app: **Settings → Integrations → TickTick** through the TickTick Open API.
2. From a CSV: **Settings → About → Import Backups**, using TickTick's own backup export.

Both paths feed the same importer in `crates/core/src/import.rs`.

## In-app import (Open API)

Each Fern user registers their own TickTick developer app; Fern does not ship a shared client
secret.

1. Open <https://developer.ticktick.com> and create an app.
2. Set **OAuth redirect URL** to `http://localhost:8080/callback`.
3. Request the `tasks:read` scope.
4. Copy the **Client ID** and **Client Secret**.
5. In Fern, open **Settings → Integrations → TickTick**, paste both values, and click **Connect**.
6. Approve access in the browser that opens. Fern listens only on `127.0.0.1:8080` for this one
   callback.
7. Click **Import now**.

The import is additive and safe to repeat: Fern records which TickTick task IDs it has imported and
skips them on later runs, so you can press **Import now** again after adding tasks in TickTick.

### What is mapped

- Lists (projects) and the Inbox, with names.
- Sections (kanban columns), except TickTick's ``Not Sectioned`` / ``No status`` placeholders.
- Titles, notes (Markdown/HTML descriptions become text), tags, priorities and subtasks.
- Checklist items as Fern checklist entries.
- Due and start dates, all-day and floating times, time zones.
- Reminders and repeating rules (RRULE, including `WKST` and other parts Fern ignores).

### Limits

- TickTick's Open API returns **open tasks only**. Completed and archived tasks are not imported;
  use TickTick's own backup CSV for history.
- Projects with no tasks do not create empty lists.
- This is an import, not a two-way sync: later edits, renames and deletions in TickTick are not
  reflected in Fern.
- TickTick can change its API at any time. A failed request shows its error under the TickTick
  card.

### Credentials

- The Client ID/Secret and OAuth tokens are stored in Fern's local SQLite database (the same place
  CalDAV passwords live). They are **not** synced to `fern-server`.
- They are included in Fern's local backups; keep those files private.
- Diagnostic reports redact `client_secret`, `access_token` and `refresh_token` values.
- **Disconnect** removes the tokens but keeps imported tasks and the dedupe ledger.
- The callback listener binds to `localhost:8080`; if that port is busy, free it and try again
  (TickTick requires the exact registered redirect).

## CSV import

If you prefer not to register an app, or need completed tasks:

1. In TickTick, use **Generate Backup** to save the CSV.
2. In Fern, open **Settings → About → Import Backups** and choose the file.
