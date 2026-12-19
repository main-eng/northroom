---
name: receipt
description: How to hand in a finished Northroom change so the person can judge it by looking instead of reading code — a short film or picture from before the change beside one from after it, recorded from the app itself, with what was and wasn't checked. Use it at the end of any change that shows on screen (layout, drawing, a view, a control, text, motion), and before you start editing such a change, since the before film is recorded first.
---

# Hand in a receipt

The person judges a change by seeing it. A conversation draws a paragraph that holds only
pictures and films you name by a path on this computer as those pictures and films, where you
said it, two to a row (ADR-0020): a film plays there by itself, without sound and over again,
so the film from before your change runs beside the one from after it. When that paragraph is
the last thing you say in your turn, Approve and Send back show under it. Approve tells you
"Approved. Commit it."; Send back tells you "Sent back: " and why. End a change that shows on
screen with a receipt.

## 1. Before you edit: the before film

Record it from the app as it is, doing what your change will change.

- Build and copy the app so other builds can't change it under you:
  `apps/native/scripts/with-build-lock.sh apps/native/scripts/build.sh`, then
  `sh apps/native/scripts/snapshot-app.sh <scratch>/before`.
- Run the copy with a script of what to do, every folder inside a scratch folder under the
  system's temporary folder (`apps/native/scripts/native-run.sh` refuses anything else).
  `apps/native/scripts/html-check.sh` is a worked example: `NR_DO` takes `at:click:<name>`,
  `ev:click:<x>:<y>`, `ev:move:<x>:<y>`, `ev:key:<key>`, `ev:text:<words>` (a space is `_`),
  `wait` (half a second), `ev:shot:<name>`, which writes `<name>.png` into `NR_SNAPSHOT_DIR`,
  and `ev:record:<name>:<seconds>`, which records the window as `<name>.mp4` there while the
  steps after it run. Points are the window's, 1280 by 800.
- Record the moment that matters, 3 to 10 seconds of it: `ev:record:before:6` and then the
  clicks and keys that show the change, with `wait` steps lasting past the film's end (a run
  that ends first leaves no film). Keep the film short: the person watches it loop.
- A still change (a colour, a layout at rest) needs no film: take a picture instead. A window
  nobody looks at draws only when made to: put `ev:shot:x,wait` before the shot you keep.
- For anything with an agent in it, use the stand-in agent
  (`crates/northroom-bridge/examples/stand-in-agent.rs`) in Claude's place, never a real agent.

## 2. After: the after film

The same script, on the app with your change, so the two films show the same moves. If only
part of the window changed, say where to look in the first sentence.

Keep both beside the repo, in `../Plans/receipts/<yyyy-mm-dd>-<short-name>/before.mp4` and
`after.mp4` (or `.png`) when that folder exists, else in the system's temporary folder. Never
inside the repo. A press on a picture or film opens it in a tab of its own only when it is in
the person's drive, which `../Plans` is.

## 3. The receipt

End your turn with this, and nothing after it:

1. One sentence: what changed, as the person sees it.
2. The films or pictures, on a line of their own with nothing else on it, each by its whole
   path between `<` and `>` (paths can have spaces):
   `![Before](</…/before.mp4>) ![After](</…/after.mp4>)`
3. **Checked:** what ran: the build, the tests with their count, and the test that failed
   before the change and passes after it.
4. **Not checked:** what you didn't try: other systems, other sizes, many items, a real agent.

Rules:

- The films and pictures come from the app you built. Never draw, edit or reuse one.
- A change nothing on screen shows has no film: give the test that fails before and passes
  after.
- Deleting or moving files, secrets and keys, signing and releases, and the phone link's
  security can't be seen in a film. Say that in the first line, and give the test proof.
- If you changed a test, say which under **Checked**.
- "Approved. Commit it.": commit the change as the repo says (`AGENTS.md`), and say the commit.
- "Sent back: …": fix what it says, record the after film again, and hand in a new receipt.
