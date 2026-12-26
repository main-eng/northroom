# Northroom

**Your workspace, built by your AI.**

Ask for a budget, a calendar or a weekly report, and it appears on your Home. Everything it
makes is a file on your computer, so you keep it. Northroom opens over 40 kinds of file: pages,
live HTML, spreadsheets, PDFs, video, sound, pictures and 3D models.

It's free, has no accounts and has no AI of its own. Bring the one you already use, such as
Claude Code, Codex or Cursor, in conversations or terminals.

## Install

Download the installer for your computer from the
[latest release](https://github.com/main-eng/northroom/releases/latest):

- **Mac (Apple chip):** `Northroom-<version>-arm64.zip`. Unzip it and move `Northroom.app` to
  Applications.
- **Windows (x64):** `Northroom-<version>-x64.exe`. It installs for your user only. It is
  unsigned, so Windows may warn first, and you update it by installing the new version. Install
  your AI's command-line program yourself: on Windows, Northroom doesn't get it for you.
- **Linux (x86_64):** `Northroom-<version>-x86_64.AppImage`. Make it executable and run it.
  It needs `curl` to get your AIs, which a new Ubuntu leaves out: `sudo apt install curl`.

Each release's `native-mac.yml` and `native-linux.yml` list every file's SHA-512 (base64) to
check a download against; GitHub shows the Windows installer's SHA-256 beside it. Intel Macs
aren't supported; build from source.

Open it and pick a theme, the AIs you use and the folder your work is in. On a Mac and Linux,
Northroom gets each AI ready and opens your browser to sign in to it, so there is nothing else to install. Later, if you
want one set of rules and a memory every agent shares, [SETUP.md](./SETUP.md) has optional
steps an agent can follow with you.

## Workspace icons

Select a file or folder in the sidebar and choose **File ▸ Change Icon**, or right-click it
and choose **Change Icon**. Pick an icon for
that item, or use the last submenu to set the default for folders or a file extension in
this workspace. **Use Default** removes the individual choice. **Northroom Default**
removes the type preference.

Each person's choices stay in their local settings. An HTML file named `Apps.html` starts
with the four-square Apps icon. Changing its icon leaves the file and its contents alone.

## Switching HTML files

Northroom keeps the current page visible while the next one loads. If a dashboard reads
data on opening, set `aria-busy="true"` on its `<html>` element, then remove the attribute
after drawing the first results or an error. Northroom waits briefly for that first draw
so a slow or missing data source cannot block switching indefinitely.

## Conversations

On macOS and Linux, start a local session with `claude`, `codex`, `agy`, `opencode`, `gemini`,
`grok` or `copilot` to open a conversation. You'll need a working sign-in and a model your account can
use. Cursor, commands with extra arguments, remote sessions and Windows use the terminal.

Type `/` to see the commands and settings available in this session. Use the arrow keys to
choose a row. Return selects it, Tab fills in the command, and Escape dismisses the list.
If a command asks for input, add your words and press Return to send. Choose a setting such
as `/model` to see and change its value.

Use `/attach` to add files and `/clear` to start a fresh conversation on an empty screen.
When the agent provides its own command with either name, that command takes precedence. Use
`/resume` to choose an earlier conversation when the agent lists them; the screen then shows
that conversation alone. The conversation you leave is listed under `/resume`.

When the agent starts agents of its own, a tray over the message box lists them while they
work: what each is doing, in the words the agent gave for it, and for how long. Point at a row
and press its × to stop that agent alone; the stop button in the message box stops the agent and
every agent it started. Where they were started, one line says so, then "Ran 3 agents · 3 min";
press it to see how each ended. An agent's own log does not open: the main agent says what its
agents found (ADR-0026).

Rest the pointer on a table the agent wrote to copy it, or to open it as a sheet: that saves it
as a `.csv` in the session's folder, named after its first heading, and opens it in a tab.

## Layout

| Path          | What                                                         |
| ------------- | ------------------------------------------------------------ |
| `apps/native` | The app for Mac, Windows and Linux: Rust core and GPUI shell |
| `tools`       | The Rust complexity check                                    |
| `scripts`     | Repository checks                                            |

## Build and run

Install Rust with [rustup](https://rustup.rs). Each program pins its toolchain. You also need:

- **Mac:** the Xcode Command Line Tools.
- **Windows:** Git for Windows (run the scripts in Git Bash) and Visual Studio Build Tools with
  the C++ workload.
- **Linux:** the packages in `LINUX_PACKAGES` in
  [`.github/workflows/gpui-shell.yml`](./.github/workflows/gpui-shell.yml).

```bash
apps/native/scripts/with-build-lock.sh apps/native/scripts/build.sh
apps/native/gpui/target/release/northroom-gpui
```

`with-build-lock.sh` keeps two builds from running at once. Packaging is in
[`apps/native/README.md`](./apps/native/README.md).

## Test

```bash
# From apps/native
scripts/with-build-lock.sh cargo test --manifest-path core/Cargo.toml --release --lib
scripts/with-build-lock.sh cargo test --manifest-path gpui/Cargo.toml --release -p kit -p shell

# From the repository root
bun install
bun run test
```

## Docs

- [`CONTEXT.md`](./CONTEXT.md): terms, and which part owns what.
- [`DECISIONS.md`](./DECISIONS.md): decisions and why.
- [`AGENTS.md`](./AGENTS.md): rules for AI agents working here.

Releases are the repository's GitHub releases. The website (northroom.com) lives in its own
repository.

## License

[Apache 2.0](LICENSE). See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).
