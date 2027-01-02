# Working in this repository

You maintain this codebase. Choose what is best for Northroom five to ten years out, even when it
means more work now. Replace a weak structure instead of patching around it. Finish what you start:
every code path, its tests and the docs it affects.

## Run the app

Build under the build lock, then run the program it prints:

```bash
apps/native/scripts/with-build-lock.sh apps/native/scripts/build.sh
apps/native/target/release/northroom-gpui
```

`apps/native/scripts/bundle.sh <folder>` makes `Northroom.app`. The website is the private repo
`main-eng/northroom-web`, and DNS is `main-eng/northroom-infra`; both sit beside this repo.

## Check your change

While you edit, run the smallest check that covers the edit: `cargo check`, or one test by name.
When you're done, run what CI runs for the packages you touched, from `apps/native`, fastest first,
and stop at the first failure. `-p` names a package: `northroom-core`, `kit`, `shell`, `webhost` or
one in `crates`.

1. Format: `cargo fmt --all --check`, and `bun run quality` for the other files you changed
   (`bun run quality --write` formats them, a document's lines included). In a document, sentences
   go in a list and not in a table: a search leaves out lines of over 500 bytes.
2. Complexity: `cargo run --release --locked --manifest-path tools/cognitive-complexity/Cargo.toml`.
3. Lint: `cargo clippy --locked -p <package> --all-targets -- -D warnings`.
4. Tests: `cargo test --locked -p <package>`, and `bun run test:repo` for repository scripts. Never
   with `--release`: it takes minutes longer to build, and only a debug build checks overflow and,
   on a Mac, each Objective-C message's types (REVIEW.md).
5. Dependencies, after a change to a `Cargo.toml` or `Cargo.lock`: `cargo deny --locked check`, then
   `cargo run --release --locked --manifest-path ../../tools/acknowledgements/Cargo.toml -- --check`.
   When it says a release's acknowledgements are stale, run it without `--check` and commit what it
   writes.

Every package on every platform is App CI's work, on each push to master: read its result for your
commit, and fix what it finds at once. A new test covers something no other test does; one that says
the same as another, or restates the code, is deleted.

Run every `cargo` command through `apps/native/scripts/with-build-lock.sh`. Several agents share one
16 GB machine: run one Rust build at a time, and check `df -h /` before a full gate.

## The same on every system

There is no difference between a Mac, Windows and Linux: the same features, the same settings and
the same look (ADR-0001, the owner's rule).

- Build a change people see for all three together, and commit it for all three together. A design
  that only one system can do is the wrong design: find the one that all three can.
- Before you write `cfg(target_os = …)`, look for the code that needs none. Where a system needs
  code of its own, its result is the same as the others', and the others' code is in the commit.
- See it work on each: this Mac, then App CI and Native packages, which run Windows and Linux.
- ADR-0001 lists what a system still lacks from before this rule. Take things off that list. Put
  nothing on it without the owner's yes.

## The phone too

A change people see, or a new feature, most likely belongs on the phone as well (the owner's rule,
2026-12-31: diagrams were drawn on the computer for twelve days while the phone showed their code).
Before it is done, go through Mac, Windows, Linux and iPhone and say of each that it works there, or
why it does not belong there. A gap written down in `docs/decisions/open.md` is still to be closed.

## The phone's views

The phone draws and changes each kind of file in views of its own, in Swift (`apps/ios`, ADR-0016).
A change to how a kind of file draws or is changed on the computer (its view in the shell, its
layout or its changes in the core) ships with the phone's view in the same commit, or the commit
says why it does not and `docs/decisions/open.md` lists what the phone still lacks. Before
committing such a change, run `apps/ios/scripts/compare-drawings.sh` for the folders of sample files
it touches and read the two drawings side by side; it fails where the phone shows no view for a file
the computer draws.

A review checks the change against [REVIEW.md](REVIEW.md). When one finds a bug, its fix comes with
a test that fails without it, and a kind of bug, not a one-off, gets a line in REVIEW.md.

Performance runs are opt-in: `cargo bench`, timing workloads, and stress fixtures. Run them only
when asked in the current task. Don't add them to ordinary checks, and don't delete them unless the
owner asks.

## Don't run these unless asked in the current task

- Deploys and releases: the native `release-*.sh` scripts, and `review-record.sh tag`, which makes a
  release tag.
- The release review, `/release-review`: it starts five reviewers.
- Repo-wide rewrites such as `bun run format` or any `--fix`/`--write` over the whole repo. Format
  the files you touched, by name.
- Anything that writes a lint baseline or allowlist. Fix the code instead.
