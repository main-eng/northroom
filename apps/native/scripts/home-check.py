"""Check Home in the real window, on macOS or Linux.

Home is no tab: a file opened from it has a tab of its own, the house goes back with the tabs as
they were, and closing the last tab, or one come to from Home, shows it. A press in a widget opens
a file of the drive in front, or a website in the browser (`window.__nr.open`), and a page that asks
with no press opens nothing.

Usage: home-check.py [app]    (a copy from snapshot-app.sh; without one the build is copied)
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
PAGE = """<!doctype html><style>body{margin:0;background:green;height:100vh}</style>
<script>
window.__nrPost({ type: 'open', path: '/Plan.md' })
window.__nrPost({ type: 'open', path: 'https://example.com/unasked' })
try { window.__nr.open('/Plan.md') } catch (error) {}
document.addEventListener('click', (press) =>
  window.__nr.open(press.clientY > innerHeight / 2 ? 'https://example.com/pressed' : '/Films/Notes.md'))
</script>"""
# Points of the 1280 x 800 window: the tree's rows are 30 apart from y 61, the widget fills Home's
# left third, and the house is the fourth button of the bar.
HOUSE = "ev:click:177:21"
STEPS = [
    ("home at first", "ev:wait,ev:wait"),
    ("pinned", "ev:rclick:80:91,ev:click:146:159,ev:wait,ev:wait,ev:wait"),
    ("pressed", "ev:click:420:200,ev:wait,ev:wait,ev:shot:pressed"),
    ("house", f"{HOUSE},ev:wait,ev:wait,ev:shot:home"),
    ("pressed for a website", "ev:click:420:340,ev:wait,ev:wait"),
    ("from the tree", "ev:click:100:151,ev:wait"),
    ("house again", f"{HOUSE},ev:wait"),
    ("close on Home", "ev:key:w:cmd,ev:wait"),
    ("a tab again", "ev:click:100:151,ev:wait"),
    ("back to Home", "ev:key:w:cmd,ev:wait"),
    ("from the tree again", "ev:click:100:151,ev:wait"),
    ("Settings beside it", "ev:key:comma:cmd,ev:wait"),
    ("to its neighbour", "ev:key:w:cmd,ev:wait"),
    ("and the next", "ev:key:w:cmd,ev:wait"),
    ("all closed", "ev:key:w:cmd,ev:wait,ev:shot:closed"),
]
EXPECTED = [
    ([], ""),
    ([], ""),
    (["Notes"], "Notes"),
    (["Notes"], ""),
    (["Notes"], ""),
    (["Notes", "Plan"], "Plan"),
    (["Notes", "Plan"], ""),
    (["Notes", "Plan"], ""),
    (["Notes", "Plan"], "Plan"),
    (["Notes"], ""),
    (["Notes", "Plan"], "Plan"),
    (["Notes", "Plan", "Settings"], ""),
    (["Notes", "Plan"], "Plan"),
    (["Notes"], "Notes"),
    ([], ""),
]


def main():
    folder = Path(tempfile.mkdtemp(prefix="nr-home."))
    places = {"SUPPORT": "support", "METADATA": "metadata", "TRASH": "trash", "WORKSPACE": "drive"}
    for name in [*places.values(), "shots", "drive/Films"]:
        (folder / name).mkdir()
    (folder / "drive/Links.html").write_text(PAGE)
    (folder / "drive/Films/Notes.md").write_text("# Notes\n")
    (folder / "drive/Plan.md").write_text("# Plan\n")
    env = {name: value for name, value in os.environ.items() if not name.startswith("NR_")}
    env.update({f"NR_{name}": str(folder / place) for name, place in places.items()})
    env.update(
        NR_SCRATCH=str(folder),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_SNAPSHOT_AFTER="120",
        NR_DO=",".join(f"{steps},ev:observe" for _, steps in STEPS),
    )
    if len(sys.argv) > 1:
        env["NR_APP"] = sys.argv[1]
    log = folder / "app.log"
    subprocess.run(["sh", HERE / "native-run.sh", "32", log], env=env, check=True)
    lines = [line.split("\t", 1)[1] for line in log.read_text().splitlines() if line.startswith("observe\t")]
    seen = [json.loads(line) for line in lines]
    print(f"Home check files in {folder}")
    for (name, _), (tabs, opened), state in zip(STEPS, EXPECTED, seen):
        if (state["tabs"], state["opened"].removesuffix(".md")) != (tabs, opened):
            raise SystemExit(f"{name}: tabs {state['tabs']}, showing {state['opened']!r}; expected {tabs}, {opened!r}")
    if len(seen) != len(STEPS):
        raise SystemExit(f"{len(seen)} of {len(STEPS)} steps ran; see {log}")
    sites = [line for line in log.read_text().splitlines() if line.startswith("address\t")]
    if sites != ["address\thttps://example.com/pressed"]:
        raise SystemExit(f"websites opened: {sites}; expected the one that was pressed")
    print("Home stays as files open, the house and the last tab closed go to it, and a press in a widget opens a file or a website.")


main()
