<a href="./docs/screenshots/overview-dark.png?raw=1" title="Open Fern at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/overview-small-dark.png">
    <img src="./docs/screenshots/overview-dark.png" alt="Fern on a forest landscape, showing the Today view with projects, tasks and an open task checklist." width="100%">
  </picture>
</a>

<p align="center">
  <a href="https://github.com/atabits/fern/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/atabits/fern?color=16815e&amp;label=release"></a>
  <a href="https://github.com/atabits/fern/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/atabits/fern/actions/workflows/ci.yml/badge.svg"></a>
  <a href="./LICENSE"><img alt="AGPL 3.0 or later" src="https://img.shields.io/badge/license-AGPL--3.0%2B-5e69bc"></a>
  <a href="./docs/architecture.md"><img alt="Built with Rust and GPUI" src="https://img.shields.io/badge/Rust-GPUI-c46640"></a>
</p>

<p align="center">
  <strong>Fern is an open-source planner for projects, tasks, calendars, habits and focused work.</strong><br>
  The native app works offline on Windows, macOS and Linux. No account required.
</p>

<p align="center">
  <strong><a href="https://github.com/atabits/fern/releases/latest">Download Fern</a></strong> &nbsp;·&nbsp;
  <strong><a href="https://fern.atabits.com/app/">Try the web app</a></strong> &nbsp;·&nbsp;
  <a href="#install-fern">Install guide</a> &nbsp;·&nbsp;
  <a href="./docs/self-hosting.md">Self-host</a> &nbsp;·&nbsp;
  <a href="./docs/plugins/README.md">Plugin SDK</a>
</p>

**Explore Fern** &nbsp; [Projects](#tasks-and-projects) · [Kanban](#kanban-and-timeline) · [Matrix](#eisenhower-matrix) · [Horizons](#horizons) · [Calendar](#calendar) · [Habits & focus](#habits-and-focus) · [Reports](#statistics-and-summary) · [Countdowns](#countdowns-and-life-clock) · [Plugins](#plugins-and-themes)

**Reference** &nbsp; [Full-size screenshots](./docs/screenshots/README.md) · [Backups and sync](#data-and-sync) · [Shortcuts](#keyboard-and-desktop) · [CLI](#command-line) · [Build from source](#build-and-contribute)

## <img src="./docs/icons/tasks.svg" width="36" height="28" alt="" align="middle">Tasks and projects

The museum proposal is due Friday. To start it this afternoon, type this in **Quick Add** and press <kbd>Enter</kbd>.

> `Draft the proposal today 3pm deadline Friday #design`

Fern schedules the work for **3 PM today**, sets a **Friday deadline** and adds the **design** tag. If you reschedule the writing session, the deadline stays put.

<a href="./docs/screenshots/today-full-dark.png?raw=1" title="Open Today and task details at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/today-small-dark.png">
    <img src="./docs/screenshots/today-dark.png" alt="Today in Fern. Draft the proposal is scheduled for 3 PM, with a separate Friday deadline." width="100%">
  </picture>
</a>

- **Projects** can contain sections, subprojects and nested tasks. Keep the proposal in Work and the tickets for Lisbon in Personal → Lisbon trip.
- **Task details** hold Markdown notes, checklists, comments and attachments. After you check off the first two steps of the proposal, the board shows **2/3**.
- **Saved filters** bring related tasks together across projects. Use tags for context, priorities for urgency and reminders for work you need to return to.

<details>
<summary><strong>More Quick Add examples, repeats and batch editing</strong></summary>

| Type this | Fern understands |
| --- | --- |
| `Standup every weekday 9:00` | A recurring meeting at 9 AM on weekdays |
| `Buy milk tomorrow at 6pm #home !1` | Tomorrow at 6 PM with high priority and a tag |
| `Book flights this week` | A weekly goal with no fixed day |
| `Draft proposal this week {fri}` | A weekly goal with a Friday deadline |
| `Review the layout ^Work` | A task in the existing Work project |

Paste several lines into Quick Add and review them together before creating the tasks. Select multiple tasks to change dates, move them to another project or convert them into notes.

Quick Add recognizes horizon phrases in English, Russian and Chinese. You can also choose a period in the date picker.

</details>

### Kanban and Timeline

The same project can be a **list**, a **Kanban board** or a **timeline**. On a board, use project sections as columns or switch to **Workflow Kanban** to move work through To Do, In Progress and Completed.

<a href="./docs/screenshots/workflow-full-dark.png?raw=1" title="Open Workflow Kanban at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/workflow-small-dark.png">
    <img src="./docs/screenshots/workflow-dark.png" alt="The Work project in Workflow Kanban, with the proposal and a blog post in progress." width="100%">
  </picture>
</a>

Use **Timeline** to see how long tasks run and where work overlaps. Switch views from the project menu or press <kbd>V</kbd> then <kbd>T</kbd> from the task list.

### Eisenhower Matrix

Which tasks need attention first? The default matrix groups tasks by urgency and importance. Drag a task between quadrants, edit the rules or save a separate profile for another project.

<a href="./docs/screenshots/matrix-full-dark.png?raw=1" title="Open Eisenhower Matrix at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/matrix-small-dark.png">
    <img src="./docs/screenshots/matrix-dark.png" alt="Examples from all four quadrants of the Eisenhower Matrix. Draft the proposal is both urgent and important." width="100%">
  </picture>
</a>

## <img src="./docs/icons/horizons.svg" width="36" height="28" alt="" align="middle">Horizons

Plan a trip before you know the exact dates. Set a goal to **learn Portuguese** this year, **renew the passport** this month and **book flights** this week. Pick a day when you’re ready.

<a href="./docs/screenshots/horizons-full-dark.png?raw=1" title="Open Horizons at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/horizons-small-dark.png">
    <img src="./docs/screenshots/horizons-dark.png" alt="The Horizons board groups plans by time. Book flights is a goal for this week and Buy a rail pass has carried over from November." width="100%">
  </picture>
</a>

Move tasks between **Inbox, Today, Week, Month, Quarter, Year, Decade and Life**. Unfinished goals from a previous period appear under **Earlier**, where you can move them forward individually or together.

## <img src="./docs/icons/calendar.svg" width="36" height="28" alt="" align="middle">Calendar

Weekly goals sit above your schedule. Drag one onto the calendar to give it a time. The proposal appears on Tuesday at 3 PM and has a separate deadline marker on Friday.

<a href="./docs/screenshots/calendar-full-dark.png?raw=1" title="Open Weekly calendar at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/calendar-small-dark.png">
    <img src="./docs/screenshots/calendar-dark.png" alt="The calendar on Tuesday and Wednesday, including a 3 PM writing block on Tuesday." width="100%">
  </picture>
</a>

- Switch between **Day, Multi-Day, Week, Month, Year** and **Agenda**. Resize a time block or drag it to another day.
- Add a **second time zone** when planning across cities.
- In **Settings → Integrations**, subscribe to a read-only iCal feed or connect a [two-way CalDAV calendar](./docs/architecture.md#calendar-subscriptions--caldav) to create and edit events.

## <img src="./docs/icons/focus.svg" width="36" height="28" alt="" align="middle">Habits and focus

Start a **Pomodoro** from the proposal's task menu, or use the **stopwatch** for an open-ended session. Keep the timer visible in **Focus Mini** while you write.

<a href="./docs/screenshots/routines-dark.png?raw=1" title="Open Habits and focus at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/routines-small-dark.png">
    <img src="./docs/screenshots/routines-dark.png" alt="A 25-minute Pomodoro for Draft the proposal alongside weekly habit check-ins." width="100%">
  </picture>
</a>

- **Habits** support check-ins, numeric goals, streaks and a log. Track a daily walk by distance or check off your reading once a day.
- **Focus** records time against a task or custom timer. Set a daily goal, choose a completion chime and turn on a ticking sound if it helps you concentrate.

## <img src="./docs/icons/reports.svg" width="36" height="28" alt="" align="middle">Statistics and Summary

**Statistics** shows where your time went. In this example, Work took 5 hours and 50 minutes, the Lisbon trip took 50 minutes and Personal took 25 minutes.

<a href="./docs/screenshots/reports-dark.png?raw=1" title="Open Statistics at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/report-small-dark.png">
    <img src="./docs/screenshots/reports-dark.png" alt="Monthly focus time broken down by project, including Work, Lisbon trip and Personal." width="100%">
  </picture>
</a>

**Summary** turns the week's tasks into an editable report. Filter by dates, projects, tags or status, choose the fields to include and save the setup as a template.

<a href="./docs/screenshots/recap-full-dark.png?raw=1" title="Open Summary at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/recap-small-dark.png">
    <img src="./docs/screenshots/recap-dark.png" alt="An editable weekly report for December 14–20 with four completed tasks." width="100%">
  </picture>
</a>

Copy the result as **Markdown** or **plain text**, or save it as a **PDF** or **PNG**.

## <img src="./docs/icons/clock.svg" width="36" height="28" alt="" align="middle">Countdowns and Life Clock

Pin a countdown for a trip, see how long it's been since an anniversary or show someone's age on their next birthday. **Life Clock** displays time passing across seconds, days, months and years.

<a href="./docs/screenshots/dates-dark.png?raw=1" title="Open Countdowns and Life Clock at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/dates-small-dark.png">
    <img src="./docs/screenshots/dates-dark.png" alt="A New Year countdown, an anniversary and the changing date in Life Clock." width="100%">
  </picture>
</a>

## <img src="./docs/icons/plugins.svg" width="36" height="28" alt="" align="middle">Plugins and themes

Open **Settings → Plugins → Browse** to see the [plugin registry](https://github.com/atabits/fern-plugins). Each entry lists the permissions the plugin requests.

<a href="./docs/screenshots/customize-dark.png?raw=1" title="Open Plugins and themes at full resolution">
  <picture>
    <source media="(max-width: 620px)" srcset="./docs/screenshots/customize-small-dark.png">
    <img src="./docs/screenshots/customize-dark.png" alt="GitHub Workspace and TickTick Sync in the plugin catalog alongside the built-in color palettes." width="100%">
  </picture>
</a>

- [**GitHub Workspace**](https://github.com/atabits/fern-github-workspace) brings assigned issues, review requests, pull requests and CI status into Fern.
- [**TickTick Sync**](https://github.com/atabits/fern-ticktick-sync) syncs projects and tasks with TickTick or Dida365. For a one-time migration, [import a CSV backup](#backups-and-imports).
- **Appearance** includes 17 built-in palettes. Drop a `.json` or `.jsonc` theme into the themes folder to preview edits as you save.
- **Settings → Features** lets you choose which sections appear. Drag the icons to put the ones you use most within reach.

<details>
<summary><strong>Write a plugin or run a script</strong></summary>

Desktop plugins are in beta. They run in a QuickJS-NG sandbox and render native GPUI controls. Start with **New Plugin Template** for JavaScript, or use TypeScript and JSX with `@fern/sdk`. For a small automation, open the **Scripts** tab. Safe Mode skips plugins and user scripts at startup.

[Plugin and script guide](./docs/plugins/README.md) · [SDK example](./sdk/fern-sdk/example) · [Type definitions](./sdk/fern-sdk/fern.d.ts)

</details>

<details>
<summary><strong>All 13 interface languages</strong></summary>

English · Русский · 简体中文 · 繁體中文 · Deutsch · Español · Français · Português do Brasil · 日本語 · 한국어 · Polski · Italiano · Türkçe

</details>

## <img src="./docs/icons/install.svg" width="36" height="28" alt="" align="middle">Install Fern

**[Get the latest desktop release](https://github.com/atabits/fern/releases/latest)** or **[open Fern in your browser](https://fern.atabits.com/app/)**. You can start using either one without creating an account.

| Platform | What to use |
| --- | --- |
| **Windows** | x86-64 installer `.exe` or standalone `.zip` |
| **macOS** | `.dmg` for Apple Silicon (`arm64`) or Intel (`x86_64`) |
| **Linux** | `.deb`, `.rpm`, AppImage or `.tar.gz` for x86-64 and ARM64 |
| **Web** | [Web preview](https://fern.atabits.com/app/) with local storage in your browser's IndexedDB |

See the [Linux installation guide](./docs/linux-distribution.md) for Arch, Nix, Flatpak and Wayland.

### Known limitations

- Windows and macOS may warn you about unsigned builds. See [code signing](./docs/code-signing.md) for details.
- On mobile, use the [web preview](https://fern.atabits.com/app/). It runs in WebAssembly and keeps its own copy of your data. Use the desktop app for system-wide shortcuts, the tray, floating notes and plugins.

## <img src="./docs/icons/sync.svg" width="36" height="28" alt="" align="middle">Data and sync

Fern works offline by default. Choose a sync option in **Settings → Data & Sync** if you want to use multiple devices.

| Option | How it works |
| --- | --- |
| **Local only** | The desktop app saves your work in a local SQLite database called `tasks.db`. No server or account is required. |
| **Fern Cloud** | Sign in for [end-to-end encrypted sync](./docs/architecture.md#sync-fern-cloud--end-to-end-encryption) through the optional hosted service. Keep the recovery key somewhere safe. |
| **Self-hosted** | Run [`fern-server`](./docs/self-hosting.md) and enter its HTTPS address and token. To enable end-to-end encryption, set the same encryption passphrase on every device. |

The [self-hosting guide](./docs/self-hosting.md) covers Docker Compose, systemd, HTTPS, server backups and the metadata the server can see.

### Backups and imports

- **Move between devices.** In **Settings → About**, choose **Generate Backup**. On the destination, choose **Import Backups** and select the `.db` file. Back up the destination first. Restoring a database replaces its contents.
- **Bring tasks from TickTick.** Choose **Import Backups** and select the CSV file exported by TickTick.
- **Keep a local history.** Fern keeps seven daily database backups on desktop. Include the separate `attachments/` folder when copying an entire profile.

<details>
<summary><strong>Data folders and portable mode</strong></summary>

By default, Fern stores your desktop profile in one of these folders.

- **Windows** &nbsp; `%APPDATA%\fern-tasks\`
- **macOS** &nbsp; `~/Library/Application Support/fern-tasks/`
- **Linux** &nbsp; `~/.local/share/fern-tasks/`

For a portable profile, place an empty `.portable` file beside the executable, AppImage or macOS app bundle before starting Fern. It uses a sibling `Data/` folder. A custom `FERN_DATA_DIR` takes precedence.

</details>

## <img src="./docs/icons/keyboard.svg" width="36" height="28" alt="" align="middle">Keyboard and desktop

Use <kbd>Ctrl</kbd> on Windows and Linux or <kbd>⌘</kbd> on macOS. Press <kbd>?</kbd> outside a text field to see shortcuts. Change bindings in **Settings → Shortcuts**.

| Action | Default shortcut |
| --- | --- |
| Create a task or search | `Ctrl+N` or `Ctrl+K` |
| Open Inbox, Today, Tomorrow or Next 7 Days | `Ctrl+1` through `Ctrl+4` |
| Open Horizons or Summary | `G H` or `G U` |
| Switch a task list to List, Kanban or Timeline | `V L`, `V K` or `V T` |
| Move through tasks and mark one complete | `J` or `K`, then `Space` |
| Move a selected task to Trash | `Ctrl+Backspace` or `Ctrl+Delete` |
| Sync now | `Ctrl+S` |

Keep a color-coded **Sticky Note** on top of other windows, capture a task with **Quick Add** or check the running timer from the tray.

Set a **Quick Note** shortcut in **Settings → Shortcuts → Global Actions**. Each press creates a new note by default. Turn on **Resume the last quick note** to return to the same note, even after restarting Fern. Click **+** in a sticky note’s title bar to start a new quick note.

<details>
<summary><strong>Wayland shortcuts</strong></summary>

Bind these commands in your desktop environment or compositor. They forward to the running instance of Fern.

| Command | Action |
| --- | --- |
| `fern --quick-add` | Open Quick Add |
| `fern --toggle` | Show or hide Fern |
| `fern --focus-mini` | Toggle the floating timer |
| `fern --quick-note` | Use the Quick Note shortcut and its resume setting |
| `fern --new-note` | Always create a new quick note |

</details>

## <img src="./docs/icons/source.svg" width="36" height="28" alt="" align="middle">Build and contribute

Fern is written in Rust with [GPUI](https://github.com/zed-industries/zed). The [core library](./crates/core) handles storage, recurrence, Quick Add and sync. The [desktop app](./apps/desktop), [command-line client](./apps/cli) and [sync server](./apps/server) share that core.

Start with stable Rust. On Windows, install the Visual Studio C++ build tools. On macOS, install Xcode. On Debian or Ubuntu, see [the Linux dependency script](./script/linux-deps).

Clone the repository with `git clone https://github.com/atabits/fern.git`. Use the workspace shortcut to launch an optimized desktop build.

```sh
cd fern
cargo run-fast --locked
```

### Command line

In a desktop package that includes the CLI, go to **Settings → About → Command line → Install CLI**. This optional, per-user step works offline. The CLI updates automatically with Fern. Open a new terminal on Windows. On macOS and Linux, follow the instructions in Settings if `~/.local/bin` is missing from your PATH.

`fern-cli` uses the same local tasks as Fern, even with the desktop closed.

```sh
fern-cli --help
fern-cli today --json
fern-cli search "proposal"
```

The CLI also supports `add`, `get`, `list`, `inbox`, `update`, `delete` and `done`, and it can create and edit Markdown notes; see the [CLI guide](./apps/cli/README.md) for portable profiles, Flatpak and developer installation. Set `FERN_DATA_DIR` to an empty directory for an isolated development profile.

[Architecture](./docs/architecture.md) · [Contributing](./CONTRIBUTING.md) · [Contributor agreement](./CLA.md) · [Security](./SECURITY.md)

### License and credits

Fern and `fern-server` are licensed under [AGPL-3.0-or-later](./LICENSE). The [plugin SDK](./sdk/fern-sdk) uses the [MIT license](./sdk/fern-sdk/LICENSE). Fern Cloud is a separate, optional hosted service.

Fern is an independent implementation inspired by TickTick. There is no affiliation with TickTick. Fern uses [Lucide icons](./assets/icons/LICENSE) and [IBM Plex fonts](./assets/fonts/OFL.txt).

Thanks to [HeliusHao](https://github.com/HeliusHao) for contributing the Simplified Chinese translation in [PR #5](https://github.com/atabits/fern/pull/5).

<p align="center">
  <strong>Built by <a href="https://github.com/atabits">Amin Atabiev</a> and contributors</strong><br>
  <a href="https://fern.atabits.com/">Website</a> &nbsp;·&nbsp;
  <a href="https://github.com/atabits/fern/releases">Releases</a> &nbsp;·&nbsp;
  <a href="https://github.com/atabits/fern/issues">Report a bug</a> &nbsp;·&nbsp;
  <a href="https://github.com/atabits/fern/discussions">Discussions</a>
</p>
