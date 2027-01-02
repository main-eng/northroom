# ADR-0011: Our own code, typed at the edges, held by gates without exceptions

- One path: delete a replaced part in the same change. No readers for old formats. Old saved work
  may break; preferences fall back field by field.
- Outside contracts aren't legacy.
- Every dependency states its reason. Crypto and codecs stay dependencies.
- Every Rust package the app is built from is in one Cargo workspace (`apps/native/Cargo.toml`),
  with one lockfile and one build folder (2026-12-26). There were eight: the core was tested with
  other versions of 22 packages than the app shipped, wgpu among them, and each job compiled the
  same crates up to four times.
- Every test runs once on each system, in a debug build (2026-12-26). A debug build of the core's
  tests takes 3 minutes on GitHub's Mac where a release build took 17, and only it checks overflow
  and Objective-C message types. The release build is checked by installing and starting it.
  Rejected: testing a release build too. It doubles the wait to look for faults only the optimizer
  makes, in code whose release build is started before it ships.
- What takes minutes by design or needs other people's servers (the terminals run again and again,
  the real agents fetched) runs each night and before a release (`slow-checks.yml`), not on each
  push.
- `cargo deny` holds that workspace (`apps/native/deny.toml`, run by App CI): a licence that lets
  the app ship under Apache-2.0, no known advisory or yanked version, crates.io or a git source
  named there, and one copy each of the TLS stack, the async runtime, the image decoders and GPUI. A
  licence or source allowed by name says why. An advisory is fixed by updating or replacing the
  crate, never ignored.
- Every release carries `Acknowledgments.txt` (`apps/native/acknowledgements/`, a file for each
  system; the phone shows its own in Settings): every package and work its programs are built from,
  under the license it is used under, each license's text once. `tools/acknowledgements` writes them
  from `cargo metadata` of the programs each system ships, built for its target (what runs in the
  program, macros included; build and dev dependencies not), from the license, notice and copyright
  files in each package's folder and in code it carries from elsewhere (transcribe.cpp's ggml,
  aws-lc's OpenSSL), and from the works that are not Rust packages (`src/shipped.rs`: the page
  host's scripts and fonts, the syntax highlighter's packages, grammars and theme, Lucide, the
  speech model). App CI fails when a file is stale or a file the release ships is no work's. A
  package under `A OR B` is taken under a side whose text it ships, Apache-2.0 first, and the Apache
  License's standard terms are printed once for all; a package that ships no license file is named
  under the license's standard text (`tools/acknowledgements/texts`) with the authors its manifest
  names. Help ▸ Acknowledgments opens the file in the system's viewer, as Open Diagnostic Logs opens
  the logs: it is the app's file, not the drive's (ADR-0002). Why: MIT, BSD, ISC, Zlib, Apache-2.0,
  MPL-2.0 and the font and data licenses ask that their text goes with a binary, and the bundle
  carried only the page host's (2026-12-19). Rejected: cargo-about (a dependency for what a small
  tool does), writing the file while packaging (the phone's Xcode build has no cargo, and a changed
  license would ship with no diff to read), one file for every system (the Mac's would name Windows'
  crates), and a tab of its own (the app shows only the drive's files).
- Every Rust function stays at cognitive complexity 10 or below (`tools/cognitive-complexity`).
- No lint baseline. A new lint rule means fixing every finding first.
- **Why:** a dependency is code nobody here chose. Two paths drift apart. Baselines only grow.
  Timing tests are noise.
- **Rejected:**
  - Patching modules in tests: that tests the patch.
  - `develop` and `staging` branches: they drift.
  - Split repositories: a change across programs stops being one commit.
