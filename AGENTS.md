# AGENTS.md — Development Guide for AI Agents

This file defines the architecture, build workflow, and coding rules for working on **Fern** (a native Rust + GPUI desktop task manager and sync server). Follow these rules to keep builds fast and CI green across Windows, macOS, and Linux.

---

## 1. Workspace Architecture & Crate Boundaries

Fern uses a layered Cargo workspace so crates compile in parallel and edits to one screen do not recompile the entire app:

- **Core & Design System**
  - `crates/core` (`fern_core`): domain models, SQLite storage, recurrence, quick-add parser, sync protocol, summary/stats logic. No GPUI dependency.
  - `crates/icons`, `crates/assets`, `crates/theme`, `crates/ui`: design tokens, bundled fonts/icons, reusable GPUI primitives.
  - `crates/i18n` (`fern_i18n`): static translation tables (13 locales: `EN`, `RU`, `ZH_CN`, `ZH_TW`, `DE`, `ES`, `FR`, `PT_BR`, `JA`, `KO`, `PL`, `IT`, `TR`) and `CurrentLocale` global. Every new UI string must be added to all locales in `Strings`.
- **Shared Desktop Layers**
  - `crates/desktop_common`: app paths (`paths`), global actions (`actions`), `keymap`, date/time formatting (`calendar`), `text_input`, `touch`/`touch_keyboard`, `markdown_toolbar`, `export`, `sync_types`, `task_snapshot`, `plugin_bus`, `undo`, `DataVersion`, `StickyOpener`, layout constants, and small cross-view presenters (`colors`, `habit_helpers`, `countdown_helpers`).
  - `crates/desktop_sync` handles native Cloud and self-hosted HTTP, the paginated exchange, CalDAV and iCal subscriptions.
  - `crates/plugins` hosts the headless QuickJS runtime, permission checks, manifest parsing and plugin API. `crates/plugin_ui` renders plugin views and settings.
  - `crates/task_ui`: reusable task components shared across views (`drag`, `task_rows`, `task_menu`, `due_picker`, `lists_panel`, `list_dialog`, `tag_dialog`, `print`, `task_detail`).
- **Parallel Feature Crates** *(independent siblings — compile in parallel)*
  - `crates/countdown_ui`
  - `crates/habit_ui`
  - `crates/matrix_ui`
  - `crates/focus_ui`
  - `crates/sticky_ui`
  - `crates/calendar_ui`
  - `crates/horizons_ui`
  - `crates/life_clock_ui`
  - `crates/settings_ui`
  - `crates/summary_ui`
  - `crates/things_ui` is retained for compatibility and tests. The desktop shell has no Things screen.
  - `crates/todo_ui` embeds `summary_ui` and uses shared controls from `task_ui`.
- **Thin Binaries**
  - `apps/desktop` (`fern_desktop`): profile startup and recovery (`profile.rs`) and the thin window shell (`main.rs`, `app_view.rs`, `sidebar.rs`, `title_bar.rs`, `settings_window.rs`, `quick_add_window.rs`, `reminders.rs`, `hotkeys.rs`, `tray.rs`, `updater.rs`).
  - `apps/cli` (`fern_cli`): lightweight CLI (`fern-cli`) for tasks, search, JSON output, and silent IPC reload.
  - `apps/server` (`fern_server`): optional self-hosted HTTP sync server (Protocol v3).

### Strict Architectural Rules
1. **Keep `apps/desktop` thin.** Put feature UI code in its corresponding `crates/<feature>_ui` crate (or create a new crate if adding a major section). Never dump large new views into `apps/desktop`.
2. **Feature screens use shared `task_ui` controls.** The sole feature-to-feature dependency is `todo_ui -> summary_ui`. Run `python3 script/check-architecture` to check these boundaries.
   - Wire cross-view actions via GPUI `EventEmitter` + `cx.subscribe` / `cx.subscribe_in` in `apps/desktop/src/app_view.rs`.
   - Use shared globals/callbacks in `desktop_common` (such as `DataVersion` for cross-window refresh and `StickyOpener` for opening sticky notes) rather than importing another feature crate.
3. **New crate conventions:**
   - Use `[lib] path = "src/<crate_name>.rs"` (no `mod.rs` files).
   - Inherit `edition.workspace = true`, `version.workspace = true`, `license.workspace = true`, and `[lints] workspace = true`.
   - Register the crate in root `Cargo.toml` under both `[workspace] members` and `[workspace.dependencies]`.
   - Export only the crate's own public API (`pub`). Use `pub(crate) use` internally if needed, and ensure zero `unused_imports` warnings.

---

## 2. Dependency & Build Profile Hygiene

1. **Workspace dependencies only:** Declare every external and internal dependency in root `Cargo.toml` `[workspace.dependencies]` and reference it with `<dep>.workspace = true` in member crates. This prevents feature/version duplication.
2. **Keep `gpui/test-support` in `[dev-dependencies]` only:** Never enable `test-support` in normal `[dependencies]` — it pulls `proptest` and test harnesses into release builds.
   - Any crate with `#[gpui::test]` tests that load keymaps should declare `assets.workspace = true` and `gpui = { workspace = true, features = ["test-support"] }` under `[dev-dependencies]`.
3. **Preserve dev profile tuning in root `Cargo.toml`:**
   - Do **not** re-add global `opt-level = 2` under `[profile.dev.package."*"]`.
   - Keep `debug = 0` on `[profile.dev.package."*"]` and mirror `[profile.dev.build-override]` (`debug = 0`, `codegen-units = 16`, `split-debuginfo = "unpacked"`) so shared target/host crates are not compiled twice and Windows PDBs stay small.
   - Add `opt-level = 3` only for specific proc-macros or hot rendering/layout crates (`taffy`, `resvg`, `usvg`, `tiny-skia`, `cosmic-text`, `serde_json`).
4. **Windows linker policy:** Keep standard MSVC `link.exe` as the default in the repo's `.cargo/config.toml` (do not hardcode `rust-lld.exe` or `lld-link.exe` in the repo config). Developers may opt into `lld-link.exe` locally via `~/.cargo/config.toml`.

---

## 3. Fast Local Development Workflow

Use the narrowest Cargo command for your current iteration:

```bash
# Fast type-check of a single crate while editing
cargo check -p <crate>

# Type-check the desktop app (alias defined in .cargo/config.toml)
cargo c

# Run unit tests for ONLY the crate you modified (seconds instead of full workspace)
cargo test -p habit_ui
cargo test -p task_ui
cargo test -p fern_core

# Fast local optimized run (no LTO, parallel codegen)
cargo run-fast

# Full debug symbols when attaching a debugger
cargo build --profile dbg -p fern_desktop
```

- **Protect user data:** When launching debug builds manually, set `FERN_DATA_DIR` to a temporary directory so the user's real `tasks.db` is untouched.
- **Isolate `CARGO_TARGET_DIR` for worktrees:** Never share `CARGO_TARGET_DIR` across multiple `git worktree` checkouts. In debug builds, `crates/assets` (`rust-embed`) bakes absolute worktree paths into `libassets-*.rlib`, causing `fern_desktop` asset tests to fail once the temporary worktree is removed (until `cargo clean -p assets`).
- **Disk cleanup:** Avoid bare `cargo clean` if `target/` contains release binaries or QA artifacts; remove only `target/debug` when reclaiming debug cache space.

---

## 4. Coding & GPUI Conventions

- **Workspace Clippy denials (`Cargo.toml`):** `dbg_macro`, `declare_interior_mutable_const`, `let_underscore_future`, `redundant_clone`, and `todo` are all `deny`.
- **Error handling:** Propagate fallible operations with `?` or log/surface errors cleanly; avoid `.unwrap()` in production paths.
- **GPUI patterns:**
  - Inside `entity.update(cx, |this, cx| ...)` closures, always use the inner `cx` rather than the outer `cx`.
  - Keep blocking I/O, HTTP (`ureq`), and heavy exports off the foreground UI thread via `cx.background_spawn(...)`.
  - Always `.detach()`, `.detach_and_log_err(cx)`, `.await`, or store `gpui::Task` values (dropping a `Task` cancels it).
  - After mutating SQLite data that other windows (e.g., sticky notes) also display, call `desktop_common::data_version::data_changed(cx.entity_id(), cx)`.
  - **Rows with badges & popovers (overflow discipline):** In rows with a title and right-side badges or buttons, apply `.truncate()` on the inner `Label` and give the button/slot `.min_w_0().max_w_full().flex_shrink(1.)`. Never put `.overflow_hidden()` on a container that anchors a `PopoverAttachment` (it clips the popover). Verify long strings (EN/RU/DE, multi-day date ranges, time zones) in narrow cards (`402px`) and with the narrow macOS rail (`66pt`).
- **SQLite migrations & E2EE sync safety:** Any migration that modifies or deletes rows in synced tables (`tasks`, `lists`, `list_sections`, `tags`, etc.) must be covered by a `crates/core` test (see `assert_sync_migration_invariants` in `crates/core/src/sync/tests.rs`) verifying:
  1. Clean `since=0` replay onto a fresh peer with zero foreign-key violations (`PRAGMA foreign_key_check`),
  2. Upgrading after `reset_sync_cursors(true)` (empty `sync_watermarks`),
  3. Zero spurious `note conflict` markers when applying a newer remote `notes` edit via `apply_changes_detailed` to untouched tasks.
- **Cross-platform builds:** Gate Win32/WinRT code (`windows`, `raw-window-handle`, `tray`) behind `#[cfg(windows)]` so Linux and macOS CI never break.

---

## 5. Required Verification Before Finishing

After completing changes (and updating `Cargo.lock` via `cargo check --workspace` if workspace crates/deps changed), run the exact CI checks with `--locked`:

```bash
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo check --workspace --bins --locked
cargo test --workspace --locked
```

For release-impacting changes, also verify:

```bash
cargo build --profile release-fast -p fern_desktop -p fern_server --locked
```
