# Architecture

Fern is organized as a layered Cargo workspace of focused crates on top of GPUI so feature screens compile in parallel, shared layers remain reusable across desktop and `wasm32`, and core logic stays completely independent of UI frameworks.

```text
assets/                  Bundled icons, fonts, and default keymaps
crates/
  core/                  Data model, SQLite storage & migrations, Quick Add, recurrence,
                         Horizons, Things queries, E2EE sync protocol (no GPUI dependency)
  icons/                 IconName: one enum variant per SVG in assets/icons
  assets/                AssetSource embedding assets/ (read from disk in debug builds)
  theme/                 Theme, semantic ThemeColors, StatusColors, and JSONC ThemeRegistry
  ui/                    Reusable RenderOnce GPUI primitives (Button, Icon, Label, Checkbox,
                         Chip, ListItem, Modal, Popover, Scrollbar); import via ui::prelude::*
  i18n/                  Static translation tables (13 locales: EN, RU, ZH_CN, ZH_TW, DE, ES, FR,
                         PT_BR, JA, KO, PL, IT, TR) and CurrentLocale global
  cli_install/           Per-user CLI registration, profile lookup and offline updates (no GPUI)
  desktop_common/        Shared actions, keymap, text_input, calendar helpers, audio synthesis,
                         export, undo, paths, DataVersion, task snapshots and plugin events
  desktop_sync/          Cloud and self-hosted exchange, two-way CalDAV and iCal subscriptions
  task_ui/               Shared task UI (rows, menus, due picker, drag-and-drop, lists panel,
                         list/tag dialogs, search modal, print, task details)
  plugins/               Sandboxed QuickJS-NG (ES2022) runtime, manifest validation, permissions,
                         HTTP egress guard, and virtual "fern" / "fern:ui" modules
  plugin_ui/             Native GPUI renderer for declarative UiNode trees & Settings -> Plugins
  calendar_ui/           Calendar views (Day, Week, Multi-Day, Month, Year, Agenda)
  countdown_ui/          Countdowns, anniversaries, and holidays
  focus_ui/              Pomodoro & Stopwatch timers, Focus Mini, and Focus/Task statistics
  habit_ui/              Habit tracking, check-in modes, streaks, and logs
  horizons_ui/           Panoramic Horizons planner (Inbox, Today, Week..Life, rollover)
  life_clock_ui/         Split-screen kinetic Life Clock timeline
  matrix_ui/             Eisenhower Matrix with custom profiles and rule editor
  settings_ui/           Modular Settings window (General, Appearance, Shortcuts, Data & Sync, Integrations, About)
  sticky_ui/             Floating desktop sticky notes
  summary_ui/            Auto-generated Markdown Summary reports & templates
  things_ui/             Legacy Things workspace retained for compatibility tests
  todo_ui/               Task list, Kanban boards, and Timeline views
apps/
  desktop/               Thin native desktop shell (profile recovery, window frame, sidebar, settings window,
                         quick add window, reminders, global hotkeys, tray, updater, user themes)
  cli/                   fern-cli — CLI for tasks and notes (JSON output, typed errors, IPC reload)
  server/                fern-server — self-hosted HTTP sync server (Protocol v3)
```

## Crate Boundaries

- Keep `apps/desktop` thin: feature UI belongs in its corresponding `crates/<feature>_ui` crate.
- Feature screens share task controls through `task_ui`. The only dependency between screens is `todo_ui -> summary_ui`. Run `python3 script/check-architecture` to check these edges, headless dependencies, cycles and development features.
- The desktop shell no longer mounts `things_ui`. Workspace maintainers keep its tests and WASM check for compatibility with existing consumers. Preserve old preference decoding and `fern_core::things::ProjectProgress`, which Tasks still uses. Revisit removal only after checking shared consumers and saved profiles.
- Cross-view actions flow through GPUI `EventEmitter` + `cx.subscribe` / `cx.subscribe_in` in `apps/desktop/src/app_view.rs`, and cross-window refresh uses `desktop_common::data_version::data_changed`.
- `crates/core` has no GPUI dependency, enabling reuse across `apps/server`, WebAssembly targets, and future mobile clients (via UniFFI).

## Task creation and refresh

`fern_core::quick_add::QuickAddOptions` resolves typed text, explicit picker values, the current view and user defaults. Calendar uses its selected day, Matrix applies its quadrant rules and the CLI honors explicit flags. All use the same project path resolver. A recurrence typed without a date, deadline or horizon starts today. Structured drafts from Web and plugins can remain undated. Their next explicit completion advances the recurrence without a bulk rewrite during upgrade.

The desktop runs interception hooks before opening a write transaction. `fern_core::plugin_task` translates the shared JS fields. The store commits placement, tags and checklist together. Calendar stages attachments before saving. Quick Add reports optional attachment failures separately after the task has been saved.

The Tasks view reads lists, tags, filters and counts in one deferred SQLite transaction. External disk refreshes use a read-only `DbRunner` connection. New requests, navigation and local reloads cancel delivery of an earlier result. Tasks, Horizons and Search retain their previous data on read failure and offer a retry.

## Profile recovery

Startup preserves the original database path for an unsupported schema, a busy database or an I/O failure. Only an explicit SQLite corruption diagnosis triggers automatic quarantine. An imported backup is copied and migrated in isolation. For bundled files the desktop uses a sibling restore journal and an unsynced transaction marker in SQLite. Recovery runs before opening views. A failed or interrupted import is retained as `restore.failed-*.db` for manual retry. A daily database-only backup leaves the attachment directory in place.

If a restore was interrupted, restart the updated desktop once so it can finish recovery before switching to an older build. Check the tasks and attachments before retrying the import in Settings. A crash can happen after SQLite has committed the new data. Replaying a backup then would overwrite later changes.

## Sync, Fern Cloud & End-to-End Encryption

Devices can stay 100% local, sync through **Fern Cloud**, or sync through a self-hosted `fern-server` row by row (`crates/core/src/sync.rs`, `crates/core/src/cloud.rs`, and `crates/desktop_sync/`):

- `desktop_sync::exchange` batches outgoing rows and drains incoming pages before applying a batch in one transaction. Fern Cloud keeps its existing request format. Self-hosted clients use the optional Protocol v3 `limit` on every page. [Self-hosting](self-hosting.md) covers upgrades and size limits.
- SQLite triggers record every write to synced tables in `sync_log` (`table`, `row key`, `timestamp`), so all write paths are captured consistently. `compact_sync_log` retains only the latest entry per row.
- Each device sends `changes_since(position)` and applies remote changes with `apply_changes` using last-write-wins watermarks, deferred foreign-key validation at commit, and echo suppression so applied changes are not re-logged.
- **Fern Cloud Zero-Knowledge Vault (`crates/core/src/cloud.rs`):** Accounts use a split-key design. Clients run **Argon2id** (`m=19456 KiB, t=2, p=1`, unique 16-byte salt) and split the master key via **HKDF-SHA256** into an `auth_key` (sent over TLS and hashed again server-side with Argon2id) and a client-only `kek` that unwraps a random 256-bit `VaultKey` (ChaCha20-Poly1305). A 256-bit Crockford Base32 **Recovery Key** independently wraps the same `VaultKey`, enabling password changes and recovery without re-encrypting rows. On Desktop, sessions persist in an OS-protected `cloud-session.vault` whose master key is stored in the OS keychain via GPUI (Windows Credential Manager, macOS Keychain, Linux Secret Service, with DPAPI/`0600` local fallback); HTTP calls share pooled keep-alive agents behind a single-flight session coordinator, and real-time cross-device push uses single-use-ticket Server-Sent Events (`/api/v1/events`).
- **Self-Hosted Protocol v3 & E2EE (`apps/server`):** When an encryption passphrase is configured for `fern-server`, clients derive a 256-bit key via PBKDF2-HMAC-SHA256 and encrypt row payloads and attachment blobs locally with **ChaCha20-Poly1305** and domain-separated AAD before upload (see [self-hosting.md](self-hosting.md)).
- `fern-server` (`apps/server`) persists the latest change of each row with a monotonic server sequence number in SQLite (`POST /sync`), stores attachment and countdown-cover blobs in `<data>.files/` (`PUT`/`GET`/`DELETE /files/<key>`), exposes `GET /health` and `POST /gc`, and speaks plain HTTP behind a TLS reverse proxy.
- Device-local preferences (such as active views, theme mode, and habit snoozes) are intentionally not synced so each device can keep its own layout.

## Calendar Subscriptions & CalDAV

- Original iCal feeds are preserved in SQLite. Parsed events retain their source date/time representation and time zone; recurrences (`RRULE` with `UNTIL`, `COUNT`, `EXDATE`) expand in the source calendar before converting occurrences to the display time zone.
- All-day dates and floating times never pass through UTC, and unknown time zones surface explicit subscription errors rather than silently falling back to local time.
- Two-way CalDAV calendars (`crates/desktop_sync/`) support creating, editing, and deleting events with ETag (`412 Precondition Failed`) conflict recovery and `TZID` preservation.

## Plugins & Sandboxing

- Plugins live in `<FERN_DATA_DIR>/plugins/<plugin_id>/` and execute inside isolated `rquickjs` (QuickJS-NG, ES2022) runtimes on a dedicated worker thread (`crates/plugins/`).
- Capabilities are deny-by-default and verified against a manifest SHA-256 hash; outbound HTTP requests enforce host allowlists and SSRF/egress rules.
- Plugins never render HTML or access a DOM. Views return declarative `UiNode` trees mapped 1-to-1 to native GPUI elements in `crates/plugin_ui/`. See [plugins/README.md](plugins/README.md).

## Conventions

- **GPUI Views:** Views are GPUI entities implementing `Render`, communicating via `EventEmitter` events and subscriptions instead of direct sibling dependencies.
- **UI Primitives & Tokens:** Reusable elements live in `crates/ui` as `RenderOnce` builders. Use `Color` or `cx.theme().colors()` for application chrome. The classic Life Clock face and the user-selected sticky-note color schemes have dedicated palettes. Check their foreground contrast on both light and dark backgrounds when changing those palettes.
- **Icons:** Referenced via `IconName` (`crates/icons`), backed by SVGs in `assets/icons/`. Unit tests assert every variant has a matching asset.
- **Internationalization:** All user-visible strings live in `crates/i18n/src/` across all 13 locales (`EN`, `RU`, `ZH_CN`, `ZH_TW`, `DE`, `ES`, `FR`, `PT_BR`, `JA`, `KO`, `PL`, `IT`, `TR`).
- **Text Input:** Editable fields share `desktop_common::text_input::TextInput`, which clips text, selection, and carets to the viewport with consistent mouse/IME hit-testing and bounded flex widths (`flex_1().min_w_0()`).
- **Actions & Keymaps:** Actions are declared in `desktop_common::actions`, bound in `assets/keymaps/default.json` (with user overrides in `keymap.json`), and validated by tests so unknown actions fail CI.
- **Performance & Threading:** Blocking I/O, network calls, backups, audio synthesis, and printing run off the foreground UI thread (`cx.background_spawn`). Hidden views defer reloads via lazy `DataVersion` checks to keep edits and startup snappy.
