# App

The Rust core and the GPUI shell for Mac, Windows and Linux (ADR-0001).

```
core/      every rule, state, layout and word, behind a typed boundary
gpui/      shell/ (the app, its icon and entitlements), kit/ (components),
           webhost/ (live HTML pages and 3D stills), mac-tools/ (helpers for the checks)
crates/    libraries only the core uses: northroom-media, northroom-link (a paired phone's
           connection, ADR-0016) and northroom-keeper, which is also the small program that
           holds a session's shell while the app is away (ADR-0017); and northroom-host, the
           program that is the core with no window, for a machine reached through SSH
           (ADR-0019)
scripts/   build, package, release and checks
```

## Build and package

```bash
scripts/with-build-lock.sh scripts/build.sh   # build
gpui/target/release/northroom-gpui            # run
scripts/bundle.sh <folder>                    # Northroom.app, signed ad hoc
scripts/package-windows.sh <folder>           # Windows setup (Git Bash)
scripts/package-linux.sh <folder>             # Linux AppImage
```

Releases use `scripts/release-mac.sh`, `release-windows.sh` and `release-linux.sh`. The rules
they can't check are in ADR-0010.

## Debugging

- `NR_SNAPSHOT_DIR=<folder>` saves a picture of the window.
- `NR_DO=<steps>` runs check steps in order (`core/src/script.rs`), for example
  `at:click:Notes,sidebar,ev:observe`: a click on the tree's row, the sidebar put away, and
  what the window shows as one line of JSON.
- `NR_SSH=<program>` is run in place of `ssh`, with the same arguments, to reach a machine
  (Connect Over SSH…, or a check's `machine` step).
- `NR_KEEPERS=<folder>` gives a check's sessions keepers, listening in that folder. Keep its
  path short, and end the sessions when the check is done: they outlive the app.
- `NR_MICROPHONE_HEARS=<file>` is heard in place of the microphone, at the pace it was said,
  and the system is asked nothing: raw 32-bit float samples at 16 kHz, one channel (ADR-0022).
  The scribe gets its speech model (671 MB) on the first press unless it is already in
  `<NR_SUPPORT>/voice`.
- `NR_AUTOPLAY=1` starts playback.
- `gpui/target/release/window-time 6 "$PWD/gpui/target/release/northroom-gpui"` times the first
  window from outside the app. Build it with `cargo build --release -p mac-tools` in `gpui`,
  through the build lock.
