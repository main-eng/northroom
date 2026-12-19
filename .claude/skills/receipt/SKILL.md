---
name: receipt
description: How to hand in a finished Northroom change so the person can check it by looking instead of reading code — a picture from before the change beside one from after it, taken from the app itself, with what was and wasn't checked. Use it at the end of any change that shows on screen (layout, drawing, a view, a control, text), and before you start editing such a change, since the before picture is taken first.
---

# Hand in a receipt

The person checks a change by seeing it. A conversation draws a paragraph that holds only
pictures you name by a path on this computer as those pictures, where you said it, two to a row
(ADR-0020), so a picture from before your change stands beside the one from after it. End a
change that shows on screen with a receipt.

## 1. Before you edit: the before picture

Take it from the app as it is, at the place your change will show.

- Build and copy the app so other builds can't change it under you:
  `apps/native/scripts/with-build-lock.sh apps/native/scripts/build.sh`, then
  `sh apps/native/scripts/snapshot-app.sh <scratch>/before`.
- Run the copy with a script of what to do and a shot at the end, every folder inside a scratch
  folder under the system's temporary folder (`apps/native/scripts/native-run.sh` refuses
  anything else). `apps/native/scripts/html-check.sh` is a worked example: `NR_DO` takes
  `at:click:<name>`, `ev:click:<x>:<y>`, `ev:key:<key>`, `ev:text:<words>` (a space is `_`),
  `ev:wait`, and `ev:shot:<name>`, which writes `<name>.png` into `NR_SNAPSHOT_DIR`. A window
  nobody looks at draws only when made to: put `ev:shot:x,ev:wait` before the shot you keep.
- For anything with an agent in it, use the stand-in agent
  (`crates/northroom-bridge/examples/stand-in-agent.rs`) in Claude's place, never a real agent.

## 2. After: the after picture

The same script, on the app with your change, so the two pictures show the same place. If only
part of the window changed, crop both to the same box around it.

Keep both beside the repo, in `../Plans/receipts/<yyyy-mm-dd>-<short-name>/before.png` and
`after.png` when that folder exists, else in the system's temporary folder. Never inside the
repo.

## 3. The receipt

End your turn with this, and little else:

1. One sentence: what changed, as the person sees it.
2. The pictures, on a line of their own with nothing else on it, each by its whole path between
   `<` and `>` (paths can have spaces): `![Before](</…/before.png>) ![After](</…/after.png>)`
3. **Checked:** what ran: the build, the tests with their count, and the test that failed
   before the change and passes after it.
4. **Not checked:** what you didn't try: other systems, other sizes, many items, a real agent.

Rules:

- The pictures come from the app you built. Never draw, edit or reuse a picture.
- A change nothing on screen shows has no pictures: give the test that fails before and passes
  after.
- Deleting or moving files, secrets and keys, signing and releases, and the phone link's
  security can't be seen in a picture. Say that in the first line, and give the test proof.
- If you changed a test, say which under **Checked**.
- Sent back with a reason: fix it, and hand in a new receipt.
