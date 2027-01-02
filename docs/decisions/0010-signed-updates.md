# ADR-0010: Updates install only what the app's own signer signed

- Install only if three checks pass: the SHA-512 matches the feed, the signature is by the app's own
  key (on a Mac our Apple team's, elsewhere the minisign key built into the app), and the signed
  version equals the offered version.
- On a Mac the third check was missing until 2026-12-26: the app compared the new app's signature
  and not the version sealed under it, so an older signed Northroom offered as a newer one was
  installed. `update-check.sh`'s `downgrade` case ran on Linux and Windows alone, and now runs on
  every platform. GitHub ran none of the cases on a Mac until 2026-12-27, when Native packages took
  them up there too.
- Every push to master is tested (App CI) and built into each system's unsigned programs (Native
  packages), with no secrets. A release signs the programs that run built and checked on its own
  commit, and the release workflows refuse any other run's (2026-12-26). So a release waits for
  signing alone, the signing certificate is never on a machine that ran about a thousand crates'
  build scripts, and what ships is what was checked. Before, the Mac's release linted, tested and
  built the commit again, 48 minutes of it for checks that had passed. Every action is named by its
  commit, not by a tag its maker can move.
- Publishing is the owner's manual step. Scripts never upload.
- A release is the commit the release review read. `/release-review`
  (`.claude/workflows/release-review.js`) has four Claude reviewers (logic, security, Windows and
  Linux, these decisions) and Codex read every commit since the last release tag, reports only the
  findings another agent reproduces, and records the commit.
  `apps/native/scripts/review-record.sh tag` makes the release tag only on that commit, and the
  release workflows refuse a tag that doesn't name its own commit as reviewed. A fix made after the
  review is reviewed in turn, its commits alone.
- The owner may release without a review when speed matters more (`review-record.sh tag-unreviewed`,
  2026-12-23): the tests pass on a Mac first, and the tag says it was not reviewed.
- The app takes only the newest `v<version>` release, so a release holds every platform's files.
  Each version must be higher than the last.
- Never open a release build from its output folder: it has the installed app's bundle id.
- Mac: always sign with the same Apple team. A notarytool 403 "required agreement is missing" means
  accepting the Developer Program agreement, not replacing the certificate.
- Windows and Linux: the setup and the AppImage are signed with one minisign key, whose public half
  is built into the app (`update-key.pub`), and the signature names the file and the version. The
  app checks both names, so a feed can put neither an older release nor the other system's file in
  an update's place. Native Windows and Linux release signs both, on a machine that compiles
  nothing, and refuses a packages run whose update checks failed.
- Windows had its own rule until 2026-12-30: an update had to carry the same Windows certificate as
  the running app. There never was a certificate, so every version was installed by hand. What an
  update needs is proof that we made it, which our own key gives for nothing; a certificate costs
  money each month, wants a person's papers, and Microsoft's hosted kind may change its key often,
  which that rule would have refused. What a certificate would add is fewer warnings for a person
  who downloads the setup, and it can still be bought for that alone: it is no part of the update's
  check.
- Windows: the channel file is `native-windows-signed.yml`. Never publish a `native-windows.yml`:
  the apps up to 1.27.0 read that name and still ask for a certificate, so they would download every
  update and refuse it. Without it they say to update by hand, and the first version with our key
  has to be installed so, once.
- Windows: an update closes nobody else's program (2026-12-28, `updates::install`,
  `scripts/windows/northroom.iss`). Inno Setup has Windows close whatever has the app's files open,
  and in a silent run asks nobody: on GitHub's machines that was their own agent, which looks at new
  programs, and on a person's it can be a virus checker or Explorer. The setup waits up to a minute
  for the files instead, before it changes anything, and when it gives up it opens the old app
  again, or starts the host that keeps the computer reachable. A person who runs the setup is still
  shown what it would close.
- Windows: nobody starts the app while its files are replaced (2027-01-01, `second_start::setup`,
  `northroom.iss`). An update put in as the app quits takes some seconds, and a person who opened
  the app again in them ran half of one version and half of the other, and held on to what was still
  to be replaced. The setup holds an event of the system's, named for its folder, from when it waits
  for the app until it is done; a start that finds it, and no open window to hand its file to, sets
  it and ends, and the setup opens the app then, updated or not. What that start was to open is not
  kept. The setup is always the newer of the two, so the event's name and what setting it means
  never change. Left for later: unpacking beside the app and swapping the two folders, as on a Mac.
  Windows renames a folder that a program runs from (tried the same day), but not one a file is open
  in, and Inno Setup writes into the app's folder itself, its record for the uninstaller too.
  `update-check.sh`'s `reopened` case has it.
- Windows: no setup is begun as Windows shuts down (2027-01-01, `updates::install_on_quit`). The app
  quits then too, and an update put off until it did would have started a setup that Windows ends
  halfway. It is offered again at the next start. Not seen on a real shutdown.
- Windows and Linux: keep an offline backup of the minisign key, or installed apps can never update
  in place.
- **Why:** each check closes a gap. The version check stops older builds being replayed. A manual
  publish prevents accidental releases. The reviews of 1.6.1, 1.8.0, 1.10.0 and 1.13.0 each found
  bugs every gate had passed, and a commit made after a review was never read.
- **Rejected:**
  - MSIX: needs a trusted certificate, and its virtual filesystem breaks terminals.
  - Per-user MSI: can't update in place.
  - NSIS: Inno has a per-user mode built in.
  - A `.deb` with no repository: can't update itself.
  - Publishing from CI: one wrong tag reaches everyone.
  - Keeping the review's record in a commit: the record would be a commit after the review. It lives
    in the checkout's git folder and travels in the tag.
