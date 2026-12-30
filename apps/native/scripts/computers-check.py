"""Check that another computer's drive shows here as it does there, on macOS or Linux.

Three computers are stood in for on this one, each with its own folders: one with no window, which
`northroom-host` serves; one whose window goes to it (Command-2) through a stand-in for `ssh`; and
one just like the first, with a window of its own. The same steps are taken in both windows, over
Home, a conversation, what its agent names, a table, a page, a picture, a live page, a search, a
copied file and a session not yet begun. A widget on Home keeps its data in a database that a program
there has open: what that program writes, the widget must hear of within HEARD_MS. It also reads a
file once it has loaded, from a folder nothing else shows: written again there, the file must have
been read again within READ_MS. Under the title
bar and beside the sidebar's foot, which says whose drive it is, the pictures must be the same, in
the dark and in the light. Going to the other computer and back must draw within SWITCHED_MS. While
that computer does not answer, a widget of this one's own must go on within STOOD_STILL_MS.

The person chose how Northroom looks on the first computer last, a theme of their own with a picture.
The one that goes to it begins in another look, so the pictures are the same only once it took that
theme. Last, the look is changed where the window is, and must be the first computer's as well
within FOLLOWED_MS.

Run after building the app and the bridge's stand-in-agent example. It needs FFmpeg and a desktop
session, and keeps its pictures and logs under the printed scratch directory.

Usage: computers-check.py [app]    (a copy from snapshot-app.sh; without one the build is copied)
"""

import importlib.util
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
TARGET = "desk"
WAIT = "ev:wait,ev:wait"
# The tree's rows in the 1280 x 800 window are 30 apart from y 61, a folder's first: it is pressed
# last, since it opens over the others.
ROWS = {"Numbers.csv": 91, "Page.html": 121, "Picture.png": 151, "Plan.md": 181, "Films": 61}
# `Notes.md` in the tree once Films is open, below the folder in it.
NOTES = "100:181"
# What is seen once the rows were opened.
LAST = ["search", "found", "copied", "begin"]
# The window's title bar, and the sidebar's width and its foot, in points. The foot names the
# computer shown, which is another in each window: a press there lists the computers.
BAR = 42
SIDEBAR, FOOT = 240, 42
LISTS = "ev:click:100:779"
# The box a session begins in, and a conversation's own, at the tab's foot.
BOX = "700:746"
# A picture may differ from the other by this much in a colour before a point of it counts, and
# in this share of its points: a caret that blinks is less. A point is the mean of 4 x 4 pixels,
# since the system draws the same words a hair thicker in one run than in another.
DIFFERS_BY = 40
DIFFER_MOST = 0.0005
# How long going to another computer whose drive is open may take until it is drawn.
SWITCHED_MS = 100
# How long a look changed on one computer may take until the other has it.
FOLLOWED_MS = 1000
# How long a row a program there writes may take until a widget here wrote that it heard.
HEARD_MS = 1500
# How long a file a program there writes may take until a widget here read it again, and how long
# after it has loaded the widget reads it.
READ_MS = 2500
READS_AFTER_MS = 300
# How long this computer's own widget may stand still while the window goes to a computer that does
# not answer and comes back, which the steps take a second or two of.
STOOD_STILL_MS = 6000
# A program that waits for the person there, and where the dot is that says so here: at the corner
# of the screen beside the computer's name, and of the sidebar's button while the sidebar is away.
ASKS = "sh -c 'stty -echo; read secret'"
DOTS = {"foot": (22, 781, 10, 10), "button": (98, 20, 14, 14)}
PLAN = """# Plan

A page with **bold** words, a [link](Numbers.csv) and `code`.

![Beside it](Picture.png)

- [x] Measure
- [ ] Build

| Part | Days |
| --- | --- |
| Link | 2 |
| Files | 5 |

```rust
fn main() { println!("there"); }
```
"""
BOARD = """<!doctype html><title>Board</title><style>body{font:16px sans-serif}</style>
<h2>Sold</h2><p id=sold></p><p id=first></p><script>
const fault = e => first.textContent = e.message
const asks = sql => __nr.sql("sold.db", sql)
fetch("sold.txt").then(r => r.text()).then(t => sold.textContent = t)
asks("SELECT name FROM sold WHERE rowid = 1").then(a => first.textContent = a.rows[0].name, fault)
const hears = () => asks("INSERT INTO heard SELECT count(*) FROM sold").catch(fault)
addEventListener("nr:change", hears)
hears()
const reads = () => fetch("Nights/last.txt").then(r => r.text())
  .then(words => __nr.sql("sold.db", "INSERT INTO read VALUES (?)", [words])).catch(fault)
addEventListener("load", () => setTimeout(reads, READS_AFTER_MS))
</script>""".replace("READS_AFTER_MS", str(READS_AFTER_MS))
BOARD_AT = {"x": 3, "y": 3, "width": 18, "height": 12}
# A widget of this computer's own that writes down that it goes on, five times a second.
GOES_ON = """<!doctype html><title>Goes on</title><p>Here</p><script>
setInterval(() => __nr.sql("went.db", "INSERT INTO went VALUES (?)", [Date.now()]), 200)
</script>"""
# An agent that says one thing: the files it names are on the computer it runs on.
AGENT = '''#!{python}
import json, os, sys
SAID = """The numbers are in `Numbers.csv` and the notes in `Films/Notes.md`.

![The picture]({drive}/Picture.png)

| Part | Days |
| --- | --- |
| Link | 2 |

```rust
fn main() {{ println!("there"); }}
```
"""
def say(message):
    print(json.dumps({{"jsonrpc": "2.0", **message}}), flush=True)
for line in sys.stdin:
    asked = json.loads(line)
    method, name = asked.get("method"), asked.get("id")
    if name is None or method is None:
        continue
    if method == "initialize":
        answer = {{"protocolVersion": 1, "agentCapabilities": {{}}, "authMethods": []}}
    elif method == "session/new":
        answer = {{"sessionId": "one"}}
    elif method == "session/prompt":
        content = {{"type": "text", "text": SAID}}
        update = {{"sessionUpdate": "agent_message_chunk", "content": content}}
        say({{"method": "session/update", "params": {{"sessionId": "one", "update": update}}}})
        answer = {{"stopReason": "end_turn"}}
    else:
        answer = {{}}
    say({{"id": name, "result": answer}})
'''


def providers():
    spec = importlib.util.spec_from_file_location("providers", HERE / "provider-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def fill(folder):
    """The drive of the computer that is gone to, and its agent."""
    drive = folder / "drive"
    (drive / "Films").mkdir()
    (drive / "Films/Notes.md").write_text("# Notes\n\nIn a folder.\n")
    (drive / "Plan.md").write_text(PLAN)
    months = range(1, 40)
    numbers = ["Month,Sold,Left"] + [f"{month},{month * 37 % 90},{month * 11}" for month in months]
    (drive / "Numbers.csv").write_text("\n".join(numbers) + "\n")
    style = "<style>body{font:20px sans-serif}</style>"
    page = f"<!doctype html><title>Page</title>{style}<h1>A page</h1><p>From there.</p>"
    (drive / "Page.html").write_text(page + '<img src="Picture.png" width="300">')
    # A widget on its Home, which reads the file beside it, and stands on the picture there.
    (drive / "Films/Board.html").write_text(BOARD)
    (drive / "Films/sold.txt").write_text("37 this month")
    (drive / "Films/Nights").mkdir()
    (drive / "Films/Nights/last.txt").write_text("The Kid")
    with sqlite3.connect(drive / "Films/sold.db") as sold:
        sold.execute("PRAGMA journal_mode = WAL")
        sold.executescript("CREATE TABLE sold (name); CREATE TABLE heard (rows); CREATE TABLE read (words)")
    stands_on = 'url("Dusk.png") center / cover'
    pinned = {"path": str(drive / "Films/Board.html"), "cells": BOARD_AT, "background": stands_on}
    kept = {"widgets": {"space": 8, "pages": [pinned]}}
    (folder / "metadata/view.json").write_text(json.dumps(kept))
    dusk = "gradients=size=600x400:c0=0x402060:c1=0xd08040:x0=0:y0=0:x1=600:y1=400:rate=1:seed=7"
    for source, name in [("testsrc=size=800x500:rate=1", "Picture.png"), (dusk, "Films/Dusk.png")]:
        picture = ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", source, "-frames:v", "1"]
        subprocess.run([*picture, str(drive / name)], check=True)
    agent = folder / "support/agents/programs/claude-acp/1/stand"
    agent.write_text(AGENT.format(python=sys.executable, drive=drive))
    agent.chmod(0o700)


def environment(folder, **more):
    """What a program on the computer kept in `folder` is run with."""
    kept = ("NR_", "STAND_IN_")
    env = {k: v for k, v in os.environ.items() if not k.startswith(kept)}
    env.update(
        HOME=str(folder / "home"),
        SHELL=str(folder / "home/bin/bash"),
        NR_WORKSPACE=str(folder / "drive"),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        **more,
    )
    return env


def stand_in_for_ssh(root, there, app):
    """A program that stands in for `ssh`: what it runs, it runs as the computer `there`."""
    path = root / "ssh"
    ours = environment(there).items()
    sets = "\n".join(f'export {name}="{value}"' for name, value in ours if value != os.environ.get(name))
    host = Path(app).with_name("northroom-host")
    unset = "unset NR_DO NR_SNAPSHOT_DIR NR_SSH NR_STEPS_TIMED"
    path.write_text(f'#!/bin/sh\n{sets}\n{unset}\nexec "{host}" connect\n')
    path.chmod(0o700)
    return path


def knows(folder, target):
    """`folder`'s computer has the machine `ssh` reaches at `target` among its computers."""
    from hashlib import sha256

    key = sha256(f"ssh:{target}".encode()).hexdigest()
    kept = {"secret": "11" * 32, "computers": [{"key": key, "name": "Desk", "ssh": target}]}
    (folder / "support/computers.json").write_text(json.dumps(kept))


def wears(folder, theme):
    """The theme of the person's own that `folder`'s computer is in."""
    skin = folder / "metadata/skins/Harbour.nrskin"
    skin.mkdir(parents=True)
    accent = {"accent": "#D9822B"}
    described = {"id": "harbour-1", "name": "Harbour", "picture": "sea.png", "light": accent, "dark": accent}
    (skin / "skin.json").write_text(json.dumps(described))
    sea = "gradients=size=1600x1000:c0=0x123a5a:c1=0x7a4a2a:x0=0:y0=0:x1=1600:y1=1000:rate=1:seed=7"
    picture = ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", sea, "-frames:v", "1"]
    subprocess.run([*picture, str(skin / "sea.png")], check=True)
    return {"theme": theme, "skin": "Harbour.nrskin"}


def looks(folder):
    return json.loads((folder / "metadata/settings.json").read_text()).get("appearance")


def follows(here, there, app, ssh):
    """How long a look changed in the window on `here` took to be that of the computer `there`."""
    with ThreadPoolExecutor() as one:
        ran = one.submit(run, here, app, f"{WAIT},ev:key:2:cmd,ev:observe", 12, NR_SSH=str(ssh))
        time.sleep(8)
        file = here / "metadata/settings.json"
        settings = json.loads(file.read_text())
        settings["appearance"] = {"theme": "system", "skin": "nord"}
        began = time.monotonic()
        file.write_text(json.dumps(settings))
        while looks(there) != settings["appearance"] and time.monotonic() < began + 4:
            time.sleep(0.005)
        took = (time.monotonic() - began) * 1000
        ran.result()
    return took


def dotted(shot, place):
    """Whether `place` in the picture holds a colour: the rest of a plain window is grey."""
    x, y, width, height = place
    crop = f"scale=1280:800,crop={width}:{height}:{x}:{y}"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]
    points = subprocess.check_output(command)
    return any(max(points[at : at + 3]) - min(points[at : at + 3]) > 60 for at in range(0, len(points), 3))


def waits_there(here, there, app, ssh):
    """What is wrong with the dots that say a session waits on the computer that is not shown."""
    settings = here / "metadata/settings.json"
    settings.write_text(json.dumps({"appearance": {"theme": "dark"}}))
    # A new session is then a shell and not the agent started last.
    for folder in (here, there):
        (folder / "support/last-agent-command").unlink(missing_ok=True)
    steps = f"{WAIT},ev:shot:foot-before,ev:key:2:cmd,{WAIT},new:terminal,{WAIT},termfocus,termpaste"
    steps += f",ev:key:return,{WAIT},ev:key:1:cmd,{WAIT},ev:shot:foot,ev:key:s:cmd+alt,{WAIT},ev:shot:button"
    run(here, app, steps, 16, NR_SSH=str(ssh), NR_TERM_PASTE=ASKS)
    seen = {shot: dotted(here / f"shots/{shot}.png", DOTS[shot.split("-")[0]]) for shot in ("foot-before", *DOTS)}
    print("      dots for a session that waits there:", seen)
    return [] if seen == {"foot-before": False, "foot": True, "button": True} else [f"dots: {seen}"]


def stood_still(here, app):
    """How long this computer's own widget stood still, in all of a run, while the window went to a
    computer that does not answer and came back."""
    silent = here / "silent-ssh"
    silent.write_text("#!/bin/sh\nexec sleep 40\n")
    silent.chmod(0o700)
    (here / "drive/Goes on.html").write_text(GOES_ON)
    with sqlite3.connect(here / "drive/went.db") as went:
        went.execute("CREATE TABLE went (at)")
    pinned = {"path": str(here / "drive/Goes on.html"), "cells": BOARD_AT}
    (here / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": [pinned]}}))
    run(here, app, f"{WAIT},{WAIT},ev:key:2:cmd,{WAIT},ev:shot:silent,ev:key:1:cmd", 16, NR_SSH=str(silent))
    ended = time.time() * 1000
    with sqlite3.connect(here / "drive/went.db") as went:
        at = [row[0] for row in went.execute("SELECT at FROM went ORDER BY at")]
    return max(after - before for before, after in zip(at, [*at[1:], ended])) if at else None


def hears(folder):
    """How long the widget took to hear of a row that a program on `folder`'s computer wrote, which
    has the database open all the while, and then to read a file again that it wrote; None for what
    never came."""
    sold = sqlite3.connect(folder / "drive/Films/sold.db", isolation_level=None)
    sold.execute("INSERT INTO sold VALUES ('The Kid')")
    heard = "SELECT count(*) FROM heard WHERE rows = ?"
    read = "SELECT count(*) FROM read WHERE words = ?"

    def told(rows, seconds, asked=heard):
        began = time.monotonic()
        while time.monotonic() < began + seconds:
            if sold.execute(asked, [rows]).fetchone()[0]:
                return (time.monotonic() - began) * 1000
            time.sleep(0.005)
        return None

    if told(1, 40) is None or told("The Kid", 5, read) is None:
        return None, None
    # Past the look at what it wrote itself, which it is not told of.
    time.sleep(1)
    sold.execute("INSERT INTO sold VALUES ('City Lights')")
    row = told(2, 5)
    (folder / "drive/Films/Nights/last.txt").write_text("City Lights")
    return row, told("City Lights", 10, read)


def steps_there():
    """The steps taken on that drive, wherever the window is."""
    steps = f"{WAIT},ev:shot:home,ev:click:{BOX},ev:wait,ev:text:Show,ev:key:return"
    steps += f",{WAIT},{WAIT},ev:shot:conversation"
    steps += f",ev:click:{BOX},ev:text:@Fi,{WAIT},ev:shot:mention,ev:key:a:cmd,ev:key:delete"
    for name, y in ROWS.items():
        steps += f",ev:click:100:{y},{WAIT},ev:shot:{Path(name).stem.lower()}"
    steps += f",ev:key:k:cmd,ev:wait,ev:text:Plan,{WAIT},ev:shot:search,ev:key:return,{WAIT},ev:shot:found"
    steps += f",ev:click:{NOTES},ev:wait,ev:key:c:cmd,ev:key:v:cmd,{WAIT},ev:shot:copied"
    return steps + f",ev:key:t:cmd,{WAIT},ev:shot:begin,ev:observe"


def run(folder, app, steps, seconds, **more):
    env = environment(
        folder,
        NR_SCRATCH=str(folder),
        NR_APP=str(app),
        NR_DO=steps,
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        **more,
    )
    command = ["sh", HERE / "native-run.sh", str(seconds), folder / "app.log"]
    subprocess.run(command, env=env, check=True)


def differ(one, other, kept):
    """The share of the points under the title bar, but for the sidebar's foot, that are another
    colour in the two pictures. A picture of where they are is `kept`."""
    foot = f"drawbox=0:ih-{2 * FOOT}:{2 * SIDEBAR}:{2 * FOOT}:black:fill"
    under = f"crop=iw:ih-{2 * BAR}:0:{2 * BAR},{foot},scale=iw/4:-1:flags=area,format=gbrp"
    over = f"255*gt(val,{DIFFERS_BY})"
    marked = f"lutrgb=r='{over}':g='{over}':b='{over}'"
    graph = f"[0]{under}[a];[1]{under}[b];[a][b]blend=all_mode=difference,{marked},split[p][s]"
    command = ["ffmpeg", "-y", "-loglevel", "error", "-i", one, "-i", other, "-filter_complex", graph]
    command += ["-map", "[p]", "-frames:v", "1", kept, "-map", "[s]", "-frames:v", "1"]
    points = subprocess.check_output([*command, "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
    return 1 - points.count(0) / len(points)


def compare(look, there, alone):
    """What is not the same in the pictures of the two windows."""
    wrong = []
    names = ["home", "conversation", "mention", *(Path(name).stem.lower() for name in ROWS), *LAST]
    for shot in (alone / "shots" / f"{name}.png" for name in names):
        seen = there / "shots" / shot.name
        if not (seen.exists() and shot.exists()):
            wrong.append(f"{look}: {shot.stem} was not drawn in time")
            continue
        share = differ(seen, shot, there / "shots" / f"differs-{shot.name}")
        print(f"{look:5} {shot.stem:14} {share * 100:.3f}% of its points differ")
        if share > DIFFER_MOST:
            wrong.append(f"{look}: {shot.stem} is not the same")
    return wrong


def switches(log):
    """How long each press of Command-1 and Command-2 took until the window was drawn."""
    return [float(took) for took in re.findall(r"took\t([\d.]+)\tEvent\(Key\)", log)]


def check(root, look, app):
    module = providers()
    here, there, alone = (root / look / name for name in ("here", "there", "alone"))
    for folder in (here, there, alone):
        module.prepare(folder, "claude", "claude-acp")
        icons = {str(folder / "drive"): {"items": {"Plan.md": "star", "Films": "house"}}}
        chosen = {"theme": "light" if look == "dark" else "dark"} if folder == here else wears(folder, look)
        settings = {"appearance": chosen, "icons": {} if folder == here else icons}
        (folder / "metadata/settings.json").write_text(json.dumps(settings))
    # The look here was chosen a day before.
    before = time.time() - 24 * 60 * 60
    os.utime(here / "metadata/settings.json", (before, before))
    (here / "drive/Mine.md").write_text("# Mine\n")
    for folder in (there, alone):
        fill(folder)
    knows(here, TARGET)
    ssh = stand_in_for_ssh(root / look, there, app)
    away = f"{WAIT},ev:shot:mine,{LISTS},ev:wait,ev:shot:menu,ev:key:escape,ev:key:2:cmd,ev:wait"
    away += f",{steps_there()},ev:key:1:cmd,ev:wait,ev:key:2:cmd,ev:wait,ev:key:1:cmd,ev:shot:back"
    host = Path(app).with_name("northroom-host")
    with ThreadPoolExecutor() as both:
        hearing = both.submit(hears, there), both.submit(hears, alone)
        ours = both.submit(run, here, app, away, 44, NR_SSH=str(ssh), NR_HOST_DEBUG="1", NR_STEPS_TIMED="1")
        theirs = both.submit(run, alone, app, f"{WAIT},{WAIT},{steps_there()}", 44)
        try:
            ours.result(), theirs.result()
        finally:
            subprocess.run([host, "stop"], env=environment(there), check=False)
    wrong = compare(look, here, alone)
    for where, waited in (("there", hearing[0]), ("at its own computer", hearing[1])):
        heard, read = waited.result()
        print(f"{look:5} a widget heard of a row written {where} after {heard} ms, and read a file again after {read} ms")
        if heard is None or heard > HEARD_MS:
            wrong.append(f"{look}: a widget heard of a change {where} after {heard} ms, over {HEARD_MS}")
        if read is None or read > READ_MS:
            wrong.append(f"{look}: a widget read a file changed {where} after {read} ms, over {READ_MS}")
    took = switches((here / "app.log").read_text())[-3:]
    print(f"{look:5} going to the other computer and back: {took} ms")
    if len(took) < 3 or max(took) > SWITCHED_MS:
        wrong.append(f"{look}: a switch took {took} ms, over {SWITCHED_MS}")
    if looks(here) != looks(there):
        wrong.append(f"{look}: {looks(here)} is not the look there, {looks(there)}")
    followed = follows(here, there, app, ssh)
    wrong += waits_there(here, there, app, ssh)
    subprocess.run([host, "stop"], env=environment(there), check=False)
    still = stood_still(here, app)
    print(f"{look:5} this computer's own widget stood still for {still} ms while the other did not answer")
    if still is None or still > STOOD_STILL_MS:
        wrong.append(f"{look}: its own widget stood still for {still} ms, over {STOOD_STILL_MS}")
    print(f"{look:5} a look changed here is the other computer's after {followed:.0f} ms")
    if followed > FOLLOWED_MS:
        wrong.append(f"{look}: the look took {followed:.0f} ms to be there, over {FOLLOWED_MS}")
    return wrong


def main():
    # A computer's own socket is under it, and the path of one may be no longer than 100 letters.
    root = Path(tempfile.mkdtemp(prefix="nr-computers-", dir="/tmp")).resolve()
    print("Computers check in", root, flush=True)
    snapshot = ["sh", HERE / "snapshot-app.sh", root]
    given = sys.argv[1] if len(sys.argv) > 1 else None
    app = given or subprocess.check_output(snapshot, text=True).strip()
    wrong = [said for look in ("dark", "light") for said in check(root, look, app)]
    if wrong:
        sys.exit("\n".join(wrong))
    print("PASS computers")


main()
