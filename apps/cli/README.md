# Fern command line

Open **Settings → About → Command line → Install CLI**. Installing Fern alone leaves your shell configuration and PATH unchanged. The button uses the CLI from the same package and needs no administrator privileges or extra download.

```sh
fern-cli --help
fern-cli list --json
fern-cli today
fern-cli inbox
fern-cli search "proposal"
fern-cli add "Read proposal" --due tomorrow
fern-cli done 019abc  # Replace 019abc with a task ID or unique prefix from the list.
```

The CLI opens the selected local `tasks.db` directly, even with Fern closed. A running desktop receives a refresh notification after a change. Use `--data-dir` to choose another folder for one invocation. It takes precedence over `FERN_DATA_DIR`, which takes precedence over the installed profile. Reconnect a missing portable drive before using the managed command. After moving the app or changing profiles, use **Restore** to bind it to the current app and profile.

## Installation and updates

- **macOS** — drag Fern out of the disk image into Applications before installing the CLI. The user command links to the helper inside the signed app.
- **Windows** — run Setup or extract the ZIP first. Fern copies the bundled executable to `%LOCALAPPDATA%\Fern\bin` and adds that directory to the user PATH if needed. Reopen the terminal application, including any terminal hosted in an editor.
- **Linux** — DEB and RPM packages provide a private helper in `/usr/libexec/fern`. The user command links to it. AppImage and portable archives provide an embedded copy, so the command still works after the image is unmounted.
- **Flatpak** — a build that includes the helper offers a command to copy. Run `flatpak run --command=/app/libexec/fern/fern-cli io.github.atabits.fern list --json` in a host terminal. It runs inside the app's sandbox and uses its profile.
- **Nix** — install Fern in a persistent profile that exposes `libexec/fern/fern-cli`. A temporary store path may disappear during garbage collection.

On macOS and Linux, verify with `command -v fern-cli`. The full path is `"$HOME/.local/bin/fern-cli"`. If needed, use `export PATH="$HOME/.local/bin:$PATH"` in the current Bash or Zsh session. For future sessions, add it to your preferred shell startup file yourself.

Links follow package updates in place. Copies are updated automatically at the first launch of the new Fern, independently of network update checks. If an executable is busy, close it and use **Retry** or restart Fern. **Remove CLI** removes only the managed command and any user PATH entry Fern added for it. It keeps tasks, settings and the package itself intact. A command managed by another installer must be updated or removed by that installer.

## Development

For an independent source build, run `cargo install --locked --path apps/cli` from the repository root. Set `FERN_DATA_DIR` to an empty temporary directory for isolated development. To build a desktop bundle, use `script/package <target-triple>` or run `script/build-bundle <target-triple>` before packaging prebuilt binaries. For signed Windows packages, see [CLI signing](../../docs/code-signing.md#optional-windows-cli-signing). The CLI is omitted when a signing project is configured for only the original Windows programs and installer.

## Data directory

`fern-cli` resolves the data directory in this order:

1. `--data-dir <PATH>`
2. `FERN_DATA_DIR`
3. Installed profile from **Settings → About → Command line**
4. Portable profile next to the binary (when the `.portable` marker file is present)
5. OS data directory (`fern-tasks`)

Read-only commands (`list`, `lists`, `tags`, `today`, `inbox`, `search`, `get`) never create the data directory or `tasks.db`. The `add` command creates both if they do not exist.

## Commands

| Command | What it does |
| --- | --- |
| `add <text...>` | Create a task or note. Use `--parent <id-or-prefix>` to create a subtask. Supports quick-add syntax and flags for list, priority, due date, tags, notes, kind, and literal text. |
| `get <id-or-prefix>` | Show one task or note in full, including its `notes` body. Alias: `show`. |
| `list` | List tasks and notes. Defaults to open tasks across visible lists. Alias: `ls`. |
| `lists` | Show task and note lists in stored order, with subprojects under each parent. Use `--include-archived` to include archived lists and their descendants. |
| `tags` | Show tags attached to at least one non-trashed item, including items in Inbox and archived lists. |
| `today` | List tasks due today or overdue. |
| `inbox` | List tasks in Inbox. |
| `search <query...>` | Search tasks and notes by title, notes, location, or tags. Alias: `find`. |
| `update <id-or-prefix>` | Change selected fields. Use `--parent <id-or-prefix>` to move a task under another task or `--clear-parent` to make it top-level. Alias: `edit`. |
| `delete <id-or-prefix>` | Move a task or note to the Trash. Aliases: `rm`, `trash`. |
| `done <id-or-prefix>` | Mark a task completed and advance repeating tasks. Alias: `complete`. |

Global options: `--json`, `--data-dir <PATH>`, `-V`/`--version`, `-h`/`--help`. Run `fern-cli help <command>` for the flags of one command.

`list`, `search`, `today`, and `inbox` accept `--limit <N>` to return the first N matches in their usual order after filtering. N must be a positive integer.

## Subtasks

`--parent` accepts a full UUID or a unique prefix, with or without dashes. It searches non-trashed items using the same rules as `get` and `update`. Only `--parent` also checks the Trash when nothing matches. A unique match there returns `conflict`.

The task and its subtasks move to the parent's list and section, overriding quick-add and default lists. An explicit `--list` must match the parent's list. If the parent is completed or marked `wont_do`, open tasks in the attached subtree inherit that status and timestamp.

`--clear-parent` keeps the task in its current list and section unless you also move it with `--list`. Clearing a top-level task or note and setting the current parent leave it unchanged. Use only one parent flag per update. Parent changes and other edits succeed or fail together.

## Notes

A note is an item with `kind` set to `"note"` and a Markdown body in `notes`. Items added to a note list become notes unless you pass `--kind task`. A subtask created with `--parent` is a task even when its parent lives in a note list, unless you pass `--kind note`, which is rejected.

Bodies are stored verbatim. Use `--notes-file PATH`, `--notes-file -`, or `--notes -` for stdin; `--notes=-` stores a literal `-`.

`delete` moves the item and its subtasks to the Trash. Restore it in the app.

## Using fern-cli from an agent

Rules:

- Always pass `--json`.
- Read stdout only on exit code `0`.
- On failure, parse the single JSON line on stderr.
- The CLI never prompts and reads stdin only for `--notes-file -` or `--notes -`.
- Use full ids returned by previous calls. Prefixes work, but fail with `ambiguous_id` when they match several items.

Create a note from a heredoc:

```sh
fern-cli --json add --kind note --no-parse --list Journal --notes-file - "Standup notes" <<'EOF'
# Standup notes

- shipped the CLI docs
EOF
```

Read it:

```sh
fern-cli --json get <id>
```

List notes with a tag:

```sh
fern-cli --json list --kind note --tag work --status all
```

Search notes:

```sh
fern-cli --json search --kind note "retro"
```

Replace the body:

```sh
fern-cli --json update <id> --notes-file ./standup.md
```

Rename and retag:

```sh
fern-cli --json update <id> --title "Standup (done)" --add-tag archive --remove-tag draft
```

Move to the Trash:

```sh
fern-cli --json delete <id>
```

Check the schema version once:

```sh
fern-cli --version --json
```

## JSON output

- `add`, `get`, `update` print one item object.
- `list`, `today`, `inbox`, `search` print an array of items.
- `lists` prints an array of list summaries. Each `path` matches the item's slash-separated `list_name`. The `kind` is `"list"` or `"note_list"`, `parent_id` is a UUID or `null` for roots, and `archived` includes inherited archives.
- `tags` prints an array of tag summaries. Unused tags and tags found only in Trash are omitted.
- `done` prints an object with `id`, `title`, `completed`, `already_completed`, `repeated`, `completed_copy_id`, `next_due_date`, and `task`.
- `delete` prints an object with `id`, `title`, `kind`, `trashed`, and `deleted_at` (`deleted_at` is Unix time in milliseconds).

Example `lists --json` output

```json
[{"id":"019abcde-1234-7000-8000-000000000001","name":"Work","path":"Work","kind":"list","parent_id":null,"archived":false,"open_count":2,"total_count":5}]
```

Example `tags --json` output

```json
[{"name":"work","open_count":2,"total_count":5}]
```

Both commands count items assigned directly to the list or tag. `open_count` counts open and in-progress tasks. `total_count` also includes notes, completed tasks, and `wont_do` tasks. Both counts exclude Trash.

Item fields (`TaskSummary`):

| Field | Type | Notes |
| --- | --- | --- |
| `id` | string | Full UUID. |
| `parent_id` | string or null | Parent task UUID, or null for a top-level item. |
| `title` | string | Item title. |
| `kind` | string | `"task"` or `"note"`. |
| `notes` | string | Plain text or Markdown body. |
| `status` | string | `"open"`, `"completed"`, `"in_progress"`, or `"wont_do"`. |
| `completed` | boolean | Whether the item is completed. |
| `priority` | string | `"none"`, `"low"`, `"medium"`, or `"high"`. |
| `list_id` | string or null | List UUID, or null for Inbox. |
| `list_name` | string or null | List path, or null for Inbox. |
| `due_date` | string or null | `YYYY-MM-DD`. |
| `due_time` | string or null | `HH:MM`. |
| `end_date` | string or null | `YYYY-MM-DD`. |
| `deadline` | string or null | `YYYY-MM-DD`. |
| `repeat` | string or null | Recurrence rule. |
| `tags` | array of strings | Tag names. |
| `location` | string or null | Location text. |
| `created_at` | number | Unix time in milliseconds. |
| `completed_at` | number or null | Unix time in milliseconds. |
| `modified_at` | number or null | Unix time in milliseconds. |

Versioning: `json_schema` is currently `1`. It is reported by `--version --json` and in every error. Within one schema version fields are only added, never removed, renamed, or retyped. Consumers must ignore unknown fields.

## Errors and exit codes

Error JSON example:

```json
{"error":{"code":"ambiguous_id","message":"...","details":{"prefix":"0190","candidates":[{"id":"...","title":"...","kind":"note"}]}},"json_schema":1}
```

| Exit | Code | Meaning |
| --- | --- | --- |
| 0 | — | Success. |
| 1 | `internal` | Internal error. |
| 2 | `usage` | Invalid commands, flags, or values, or an unreadable `--notes-file`. |
| 3 | `not_found` | No item or list matches. |
| 4 | `ambiguous_id` | The id prefix matches several items. |
| 5 | `conflict` | Item, destination or parent in an archived list, a note passed to `done`, a nested task converted to a note, a note as parent or child, a trashed parent, self-parenting, a cycle, or a `--list` that differs from the parent's list. |

Flag values that start with `-` are rejected when passed as a separate argument (`--notes --json` is a usage error); pass them with `=` instead (`--notes=--json`). Boolean flags do not take values, so `--clear-tags=false` is a usage error rather than a silent no-op.
