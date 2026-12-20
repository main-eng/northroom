# Working in this repository

You maintain this codebase. Choose what is best for Northroom five to ten years out, even when it
means more work now. Replace a weak structure instead of patching around it. Finish what you start:
every code path, its tests and the docs it affects.

## Run the app

Build under the build lock, then run the program it prints:

```bash
apps/native/scripts/with-build-lock.sh apps/native/scripts/build.sh
apps/native/gpui/target/release/northroom-gpui
```

`apps/native/scripts/bundle.sh <folder>` makes `Northroom.app`. The website is the private repo
`main-eng/northroom-web`, and DNS is `main-eng/northroom-infra`; both sit beside this repo.

## Check your change

While you edit, run the smallest check that covers the edit: `cargo check`, or one test by name.
When you're done, run what CI runs for the workspaces you touched (`apps/native/core`,
`apps/native/gpui`, a crate), fastest first, and stop at the first failure:

1. Format: `cargo fmt --check`, and `bun run quality` for the other files you changed.
2. Complexity: `cargo run --release --locked --manifest-path tools/cognitive-complexity/Cargo.toml`.
3. Lint: `cargo clippy --locked --all-targets -- -D warnings` (`--workspace` in `gpui`).
4. Tests: `cargo test --release --locked --lib` in the core, `-p kit --lib` and `-p shell` in
   `gpui`, a crate's own tests, and `bun run test:repo` for repository scripts. Then the core's
   and kit's once more in a debug build, `cargo test --locked --lib` and `-p kit --lib`: only a
   debug build checks overflow and, on a Mac, each Objective-C message's types (REVIEW.md).
5. Dependencies, after a change to a `Cargo.toml` or `Cargo.lock`: from `apps/native`,
   `cargo deny --manifest-path <workspace>/Cargo.toml --locked check`, then
   `cargo run --release --locked --manifest-path ../../tools/acknowledgements/Cargo.toml -- --check`.
   When it says a release's acknowledgements are stale, run it without `--check` and commit what
   it writes.

Every workspace on every platform is a full gate: run it only when asked.

Run every `cargo` command through `apps/native/scripts/with-build-lock.sh`. Several agents share
one 16 GB machine: run one Rust build at a time, and check `df -h /` before
a full gate.

## The phone's views

The phone draws and changes each kind of file in views of its own, in Swift (`apps/ios`,
ADR-0016). A change to how a kind of file draws or is changed on the computer (its view in the
shell, its layout or its changes in the core) ships with the phone's view in the same commit, or
the commit says why it does not and DECISIONS Open lists what the phone still lacks. Before
committing such a change, run `apps/ios/scripts/compare-drawings.sh` for the folders of sample
files it touches and read the two drawings side by side; it fails where the phone shows no view
for a file the computer draws.

A review checks the change against [REVIEW.md](REVIEW.md). When one finds a bug, its fix comes with
a test that fails without it, and a kind of bug, not a one-off, gets a line in REVIEW.md.

Performance runs are opt-in: `cargo bench`, timing workloads, and stress fixtures. Run them only when asked in the current task. Don't add them
to ordinary checks, and don't delete them unless the owner asks.

## Don't run these unless asked in the current task

- Deploys and releases: the
  native `release-*.sh` scripts, and `review-record.sh tag`, which makes a release tag.
- The release review, `/release-review`: it starts five reviewers.
- Repo-wide rewrites such as `bun run format` or any `--fix`/`--write` over the whole repo. Format
  the files you touched, by name.
- Anything that writes a lint baseline or allowlist. Fix the code instead.
