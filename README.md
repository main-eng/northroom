# Northroom

Northroom is a desktop file browser for working with AI agents. It shows a folder on your
computer. You can use your agents in conversations and terminals and preview their work as
pages, live HTML, video, sound, pictures, 3D models and tables.

It's free, has no accounts and generates nothing itself. Bring your own agent and model.
Your files stay on your computer.

## Install

Download the installer for your computer from the
[latest release](https://github.com/main-eng/northroom/releases/latest):

- **Mac (Apple chip):** `Northroom-<version>-arm64.zip`. Unzip it and move `Northroom.app` to
  Applications.
- **Windows (x64):** `Northroom-<version>-x64.exe`. It installs for your user only. It is
  unsigned, so Windows may warn first.
- **Linux (x86_64):** `Northroom-<version>-x86_64.AppImage`. Make it executable and run it.

Each release's `native-mac.yml`, `native-windows.yml` and `native-linux.yml` list every file's
SHA-512 (base64) to check a download against. Intel Macs aren't supported; build from source.

Then [set up your workspace](./SETUP.md): one folder for your work, rules and memory every
agent shares, and screenshots where agents can see them.

## Workspace icons

Right-click a file or folder in the sidebar and choose **Change Icon**. Pick an icon for
that item, or use the last submenu to set the default for folders or a file extension in
this workspace. **Use Default** removes the individual choice. **Northroom Default**
removes the type preference. Open the workspace menu in the title bar and choose
**Workspace Icon** to change the workspace's own mark.

Each person's choices stay in their local settings. An HTML file named `Apps.html` starts
with the four-square Apps icon. Changing its icon leaves the file and its contents alone.

## Switching HTML files

Northroom keeps the current page visible while the next one loads. If a dashboard reads
data on opening, set `aria-busy="true"` on its `<html>` element, then remove the attribute
after drawing the first results or an error. Northroom waits briefly for that first draw
so a slow or missing data source cannot block switching indefinitely.

## Conversations

On macOS and Linux, start a local session with `claude`, `codex`, `agy`, `opencode`, `gemini`
or `grok` to open a conversation. You'll need a working sign-in and a model your account can
use. Cursor, commands with extra arguments, remote sessions and Windows use the terminal.

Type `/` to see the commands and settings available in this session. Use the arrow keys to
choose a row. Return selects it, Tab fills in the command, and Escape dismisses the list.
If a command asks for input, add your words and press Return to send. Choose a setting such
as `/model` to see and change its value.

Use `/attach` to add files and `/clear` to start a fresh conversation on an empty screen.
When the agent provides its own command with either name, that command takes precedence. Use
`/resume` to choose an earlier conversation when the agent lists them; the screen then shows
that conversation alone. The conversation you leave is listed under `/resume`.

When the agent starts agents of its own, they show where it started them, a row each with what
the agent is doing or what it did. Press a row to read that agent's log: what it was told, its
steps, and what it sent back, which is all the main agent sees of it. Press Escape, ⌘[ or the
bar's back to return. The phone opens an agent's log from its row too. What you type there goes to the main agent, about that agent. The bar's Stop
stops that agent alone; the stop button in the message box stops the agent and every agent it
started.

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
