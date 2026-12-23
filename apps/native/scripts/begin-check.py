"""Check the box a session begins in, in a tab that shows nothing, on macOS or Linux.

Run after building the app and the bridge's stand-in-agent example. On a skin with a picture
and on a plain one, the box must show at the tab's foot over whatever the tab draws, and what
is typed in it must be the first thing said in the session Return starts. It needs FFmpeg and
a desktop session, and keeps its pictures and logs under the printed scratch directory.
"""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SAID = "Tidy the notes"
# Points of the 1280 x 800 window. The tab is 1040 x 758 at (240, 42), and its box is where a
# conversation's is: 720 across from x 400, 44 tall, its middle at y 746. Points of the box
# clear of its words, its hint and its buttons, and one of the tab over it.
IN_BOX = [(x, 746) for x in range(780, 981, 20)]
OVER_BOX = (800, 600)


def providers():
    spec = importlib.util.spec_from_file_location("providers", HERE / "provider-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=8:8:{x - 4}:{y - 4},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    return tuple(subprocess.check_output(command)[:3])


def apart(one, other):
    return max(abs(a - b) for a, b in zip(one, other))


def check(folder, app, skin):
    module = providers()
    module.prepare(folder, "claude", "claude-acp")
    settings = {"appearance": {"theme": "dark", "skin": skin}} if skin else {}
    (folder / "metadata/settings.json").write_text(json.dumps(settings))
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:shot:empty,ev:click:700:746,ev:wait,"
        f"ev:text:{SAID.replace(' ', '_')},ev:wait,ev:shot:typed,ev:key:return,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:shot:said,ev:state"
    )
    kept = ("NR_", "STAND_IN_")
    env = {k: v for k, v in os.environ.items() if not k.startswith(kept)}
    env.update(
        HOME=str(folder / "home"),
        SHELL=str(folder / "home/bin/bash"),
        NR_SCRATCH=str(folder),
        NR_APP=str(app),
        NR_DO=steps,
        NR_WORKSPACE=str(folder / "drive"),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
    )
    run = ["sh", HERE / "native-run.sh", "16", folder / "app.log"]
    subprocess.run(run, env=env, check=True)
    empty = folder / "shots/empty.png"
    box = [colour(empty, point) for point in IN_BOX]
    # The box is one flat colour, or glass, whose colour changes slowly. A picture drawn over
    # it, or a tab with no box, changes by 40 and more from one point to the next.
    if max(map(apart, box, box[1:])) > 12:
        raise ValueError(f"the tab's foot has no box: {box}")
    if skin and apart(box[0], colour(empty, OVER_BOX)) <= 6:
        raise ValueError("the skin's picture is not over the box")
    (log,) = (folder / "support/agents/conversations").glob("*.jsonl")
    lines = [json.loads(line) for line in log.read_text().splitlines()]
    calls = [line["sent"] for line in lines if "sent" in line]
    prompts = [
        call["params"]["prompt"][0]["text"]
        for call in calls
        if call["method"] == "session/prompt"
    ]
    if prompts != [SAID]:
        raise ValueError(f"the session was not told what was typed: {prompts}")


def main():
    module = providers()
    if not module.EXAMPLE.is_file():
        sys.exit("Build the bridge's stand-in-agent example first.")
    root = Path(tempfile.mkdtemp(prefix="nr-begin-")).resolve()
    print("Start box checks in", root, flush=True)
    snapshot = ["sh", HERE / "snapshot-app.sh", root]
    app = os.environ.get("NR_APP") or subprocess.check_output(snapshot, text=True).strip()
    if not Path(app).with_name("northroom-bridge").is_file():
        sys.exit("Build the app and its bridge first.")
    failed = []
    for name, skin in [("picture", "glasshouse"), ("plain", None)]:
        try:
            check(root / name, app, skin)
            print("PASS", name, flush=True)
        except (
            OSError,
            ValueError,
            KeyError,
            IndexError,
            subprocess.CalledProcessError,
        ) as error:
            print("FAIL", name, error, flush=True)
            failed.append(name)
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())
