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
