"""Check the box a session begins in, in a tab that shows nothing, on macOS or Linux.

Run after building the app and the bridge's stand-in-agent example. On a skin with a picture
and on a plain one, the box must show at the tab's foot over whatever the tab draws, and what
is typed in it must be the first thing said in the session Return starts, with the file pasted
in it. A press on the agent's name in it must leave the menu open once it is let go, and the
agent picked there must be the one that starts. With an agent that had a conversation before, a
model picked in that menu and a command picked in the list for "/" or the plus must reach the
session, with what was typed left alone. A file carried from the tree to a conversation must go
with what is typed next. A session's box must name its mode only while that is not the one a new
session opens with. Either box must have the button that sends only while it holds something, and
the effort slid along its scale must reach the agent once, as the pointer lets it go. It needs
FFmpeg and a desktop session, and keeps its pictures and logs under the printed scratch directory.
"""

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SAID = "Tidy the notes"
# Points of the 1280 x 800 window. The tab is 1040 x 758 at (240, 42), and its box is where a
# conversation's is: 720 across from x 400, 44 tall, its middle at y 762. Points of the box
# clear of its words and its buttons, and one of the tab over it.
IN_BOX = [(x, 762) for x in range(820, 941, 20)]
OVER_BOX = (800, 600)
# The agent's name in the empty box, before the microphone at its right end.
AGENT = "1042:762"
# The model there in its place, of an agent that had a conversation before.
MODEL = "1062:762"
# A corner of the button that sends, at the box's right end, clear of its arrow and of the
# microphone, which is there while the box has no such button.
SENDS = (1089, 753)
# The second of four rows of the list over the box, and a point of the widget over the list.
ROW = "600:655"
OVER_LIST = (800, 300)
# The plus at the left end of the box.
PLUS = "422:762"
# Where a session's empty box names a mode, before its model: points of the window, clear of both.
MODE = "50:16:972:754"


def providers():
    spec = importlib.util.spec_from_file_location("providers", HERE / "provider-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def add_codex(folder, example):
    """Installs a second agent beside the one `prepare` did, so there is one to choose."""
    tool = folder / "home/bin/codex"
    shutil.copy(folder / "home/bin/claude", tool)
    store = folder / "support/agents"
    installed = store / "programs/codex-acp/1"
    installed.mkdir(parents=True)
    shutil.copy(example, installed / "stand")
    registry = json.loads((store / "registry.json").read_text())
    (claude,) = registry["agents"]
    registry["agents"].append({**claude, "id": "codex-acp", "name": "codex-acp"})
    (store / "registry.json").write_text(json.dumps(registry))


def colour(shot, point):
    x, y = point
    crop = f"scale=1280:800,crop=8:8:{x - 4}:{y - 4},scale=1:1"
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot), "-vf", crop]
    command += ["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    return tuple(subprocess.check_output(command)[:3])


def apart(one, other):
    return max(abs(a - b) for a, b in zip(one, other))


def start(folder, app, steps, seconds=24):
    silence = folder / "silence.raw"
    silence.write_bytes(bytes(64000))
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
        # The box has its microphone, which nothing here is to turn on.
        NR_MICROPHONE_HEARS=str(silence),
    )
    run = ["sh", HERE / "native-run.sh", str(seconds), folder / "app.log"]
    subprocess.run(run, env=env, check=True)


def contrast(shot, crop):
    """How far apart the lightest and the darkest of the points in `crop` are: next to nothing on
    the box alone, and far with a word on it."""
    command = ["ffmpeg", "-loglevel", "error", "-i", str(shot)]
    command += ["-vf", f"scale=1280:800,crop={crop},format=gray"]
    command += ["-frames:v", "1", "-f", "rawvideo", "-"]
    points = subprocess.check_output(command)
    return max(points) - min(points)


def sends(shot, least=10):
    """Whether the box has the button that sends: its ground is at least `least` from the box's,
    also when it is dim."""
    return apart(colour(shot, SENDS), colour(shot, IN_BOX[0])) > least


def apart_in_words(one, other):
    """How far the words in the empty box, past its caret, are from those of another shot: next to
    nothing where they are the same."""
    command = ["-vf", "scale=1280:800,crop=280:26:450:749,format=gray", "-frames:v", "1"]
    command += ["-f", "rawvideo", "-"]
    words = [
        subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", str(shot), *command])
        for shot in (one, other)
    ]
    return max(abs(a - b) for a, b in zip(*words))


def told(folder):
    """What the app told the agent of the one conversation there is, and the log's lines."""
    (log,) = (folder / "support/agents/conversations").glob("*.jsonl")
    lines = [json.loads(line) for line in log.read_text().splitlines()]
    return [line["sent"] for line in lines if "sent" in line], lines


def prepare_known(folder):
    """An agent that had a conversation before, whose model and commands are known, and a widget
    that fills Home."""
    module = providers()
    module.prepare(folder, "claude", "claude-acp")
    page = "<body style='margin:0;height:100vh;background:#c33'>"
    page += "<script>onmousedown=()=>{document.body.style.background='#3c3'}</script>"
    (folder / "drive/red.html").write_text(page)
    cells = {"x": 0, "y": 0, "width": 48, "height": 32}
    pages = [{"path": str((folder / "drive/red.html").resolve()), "cells": cells}]
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    kept = folder / "support/agents/next"
    kept.mkdir()
    model = {
        "id": "model",
        "name": "Model",
        "category": "model",
        "type": "select",
        # The stand-in starts with this one itself, so the other is picked.
        "currentValue": "smart",
        "options": [
            {"value": "fast", "name": "Fast"},
            {"value": "smart", "name": "Smart"},
        ],
    }
    commands = [
        {"name": "plan", "description": "Plan the work", "input": {"hint": "what"}},
        {"name": "review", "description": "Review the changes"},
    ]
    known = {"opens": {"configOptions": [model]}, "picked": {}, "commands": commands}
    (kept / "claude-acp.json").write_text(json.dumps(known))


def prompts_of(calls):
    return [
        call["params"]["prompt"][0]["text"].strip()
        for call in calls
        if call["method"] == "session/prompt"
    ]


def check_draft(folder, app):
    """Tab on the plus's first row, which has nothing more to list, puts the list away: Return
    then says what is typed, and does not ask for files."""
    prepare_known(folder)
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:click:700:762,ev:wait,ev:text:later,ev:wait,"
        f"ev:click:{PLUS},ev:wait,ev:shot:plus,ev:key:tab,ev:wait,ev:shot:away,"
        "ev:key:return,ev:wait,ev:wait,ev:wait,ev:wait,ev:shot:said,ev:state"
    )
    start(folder, app, steps)
    prompts = prompts_of(told(folder)[0])
    if prompts != ["later"]:
        raise ValueError(f"Return did not say what was typed: {prompts}")


def check_carried(folder, app):
    """A file carried from the tree to a conversation goes with what is typed next: the message box
    has the keys then, and not the tree, where Return renames the file."""
    module = providers()
    module.prepare(folder, "claude", "claude-acp")
    (folder / "drive/plan.md").write_text("# Plan\n")
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:click:700:762,ev:wait,ev:text:Begin,ev:key:return,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:drag:100:61:760:500,ev:wait,ev:shot:dropped,ev:text:Read_it,ev:wait,"
        "ev:shot:carried,ev:key:return,ev:wait,ev:wait,ev:wait,ev:shot:said,ev:state"
    )
    start(folder, app, steps)
    sent = [
        call["params"]["prompt"]
        for call in told(folder)[0]
        if call["method"] == "session/prompt"
    ]
    if [prompt[0]["text"] for prompt in sent] != ["Begin", "Read it"]:
        raise ValueError(f"what was typed after the file was not said: {sent}")
    if "plan.md" not in json.dumps(sent[1][1:]):
        raise ValueError(f"the file carried did not go with what was typed: {sent}")


def check_mode(folder, app):
    """The box names the mode while Shift-Tab has set another than the one a new session opens
    with, and not before, nor once it is that one again."""
    module = providers()
    module.prepare(folder, "claude", "claude-acp")
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:click:700:762,ev:wait,ev:text:Begin,ev:key:return,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:click:600:762,ev:wait,ev:shot:usual,"
        "ev:key:tab:shift,ev:wait,ev:wait,ev:shot:other,"
        "ev:key:tab:shift,ev:wait,ev:key:tab:shift,ev:wait,ev:wait,ev:shot:again,ev:state"
    )
    start(folder, app, steps)
    sets = [
        (call["params"]["configId"], call["params"]["value"])
        for call in told(folder)[0]
        if call["method"] == "session/set_config_option"
    ]
    if sets != [("mode", "plan"), ("mode", "auto"), ("mode", "default")]:
        raise ValueError(f"Shift-Tab did not go through the modes: {sets}")
    names = {
        shot: contrast(folder / f"shots/{shot}.png", MODE) > 60
        for shot in ("usual", "other", "again")
    }
    if names != {"usual": False, "other": True, "again": False}:
        raise ValueError(f"the box named the mode at the wrong time: {names}")


def check_sends(folder, app):
    """A session's box has the button that sends while something is typed in it and while the agent
    works, where it stops it, and no such button otherwise. The effort's handle goes along its scale
    with the pointer, and the agent is told of it once, where it is let go; a key steps it, and that
    is told as the menu closes. The second press of two on the button is not the microphone's, which
    is there once the first took the button away."""
    module = providers()
    module.prepare(folder, "claude", "claude-acp")
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:click:700:762,ev:wait,ev:text:Begin,ev:key:return,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:click:600:762,ev:wait,ev:shot:rests,"
        "ev:text:More,ev:wait,ev:shot:typed,ev:key:a:cmd,ev:key:delete,ev:wait,"
        f"ev:shot:emptied,ev:click:{MODEL},ev:wait,ev:shot:menu,"
        # The effort is the last row: from its first step to past its last, and one back by a key.
        "ev:drag:855:701:1200:640,ev:wait,ev:shot:slid,ev:key:left,ev:wait,ev:shot:stepped,"
        "ev:key:return,ev:wait,"
        # The agent works on this until it is stopped.
        # Said by the button, this sets the effort and leaves the agent at rest, so the button goes.
        "ev:click:600:762,ev:text:/effort_high,ev:wait,ev:dclick:1098:762,ev:move:600:600,ev:wait,"
        "ev:shot:set,ev:click:600:762,ev:text:steer,ev:key:return,ev:wait,ev:shot:works,"
        "ev:click:1098:762,ev:move:600:600,ev:wait,ev:wait,ev:shot:stopped,ev:state"
    )
    start(folder, app, steps, 34)
    shots = ("rests", "typed", "emptied", "works", "stopped")
    has = {shot: sends(folder / f"shots/{shot}.png") for shot in shots}
    if has != {"rests": False, "typed": True, "emptied": False, "works": True, "stopped": False}:
        raise ValueError(f"the box had the button that sends at the wrong time: {has}")
    # Listening, or getting the voice model, the box says so in place of what it takes.
    if apart_in_words(folder / "shots/emptied.png", folder / "shots/set.png") > 40:
        raise ValueError("two presses on the button turned the microphone on")
    calls, _ = told(folder)
    sets = [
        (call["params"]["configId"], call["params"]["value"])
        for call in calls
        if call["method"] == "session/set_config_option"
    ]
    if sets != [("effort", "high"), ("effort", "medium"), ("effort", "high")]:
        raise ValueError(f"sliding the effort did not set it as it was let go, or its command: {sets}")
    if not any(call["method"] == "session/cancel" for call in calls):
        raise ValueError("the button did not stop the agent")


def check_known(folder, app):
    """That agent's model and commands, listed over the widget: a press on a row is the row's
    and not the widget's."""
    prepare_known(folder)
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:shot:known,"
        f"ev:click:{MODEL},ev:wait,ev:shot:models,"
        "ev:key:down,ev:key:return,ev:wait,ev:shot:set,"
        "ev:click:700:762,ev:wait,ev:text:/,ev:wait,ev:shot:slash,"
        # The first row is the box's own; the next is the model, which lists its values.
        f"ev:click:{ROW},ev:wait,ev:shot:values,"
        # The plus lists the same over what is typed, which is neither changed nor said: the
        # last of its rows is the command.
        f"ev:key:a:cmd,ev:text:later,ev:wait,ev:click:{PLUS},ev:wait,ev:shot:plus,"
        "ev:key:up,ev:wait,ev:shot:review,ev:key:return,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:shot:said,ev:state"
    )
    start(folder, app, steps)
    red, green, _ = colour(folder / "shots/values.png", OVER_LIST)
    if red < green + 60:
        raise ValueError("no widget is under the list, or a press on the list went to it")
    calls, _ = told(folder)
    sets = [
        (call["params"]["configId"], call["params"]["value"])
        for call in calls
        if call["method"] == "session/set_config_option"
    ]
    prompts = prompts_of(calls)
    if sets != [("model", "fast")] or prompts != ["/review"]:
        raise ValueError(f"the model or the command was not the session's: {sets} {prompts}")


def check(folder, app, skin):
    module = providers()
    module.prepare(folder, "claude", "claude-acp")
    add_codex(folder, module.EXAMPLE)
    (folder / "drive/plan.md").write_text("# Plan\n")
    settings = {"appearance": {"theme": "dark", "skin": skin}} if skin else {}
    (folder / "metadata/settings.json").write_text(json.dumps(settings))
    # The menu is opened by a press held a moment and let go with the pointer still, as a hand
    # does; Down and Return then pick the second agent. The file is copied in the tree.
    steps = (
        "ev:wait,ev:wait,ev:wait,ev:shot:empty,"
        f"ev:down:{AGENT},ev:wait,ev:up:{AGENT},ev:wait,ev:observe,ev:shot:menu,"
        "ev:key:down,ev:key:down,ev:key:return,ev:wait,ev:shot:picked,"
        "ev:click:100:61,ev:wait,ev:key:c:cmd,ev:key:t:cmd,ev:wait,"
        "ev:click:700:762,ev:wait,ev:key:v:cmd,ev:wait,"
        f"ev:text:{SAID.replace(' ', '_')},ev:wait,ev:shot:typed,ev:key:return,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:shot:said,ev:state"
    )
    start(folder, app, steps)
    empty = folder / "shots/empty.png"
    # Over a skin's picture the box itself changes by more than a dim button would.
    least = 60 if skin else 10
    has = [sends(folder / f"shots/{shot}.png", least) for shot in ("empty", "typed")]
    if has != [False, True]:
        raise ValueError(f"the box had the button that sends at the wrong time: {has}")
    box = [colour(empty, point) for point in IN_BOX]
    # The box is one flat colour, or glass, whose colour changes slowly. A picture drawn over
    # it, or a tab with no box, changes by 40 and more from one point to the next.
    if max(map(apart, box, box[1:])) > 12:
        raise ValueError(f"the tab's foot has no box: {box}")
    if skin and apart(box[0], colour(empty, OVER_BOX)) <= 6:
        raise ValueError("the skin's picture is not over the box")
    # Neither had a conversation before, so they are all there is to choose.
    if '"menus":[["claude","codex"]]' not in (folder / "app.log").read_text():
        raise ValueError("the agents' menu did not stay open once the press was let go")
    calls, lines = told(folder)
    if lines[0]["note"]["opened"]["agent"] != "codex-acp":
        raise ValueError("the agent picked in the box is not the one that started")
    prompts = [
        call["params"]["prompt"] for call in calls if call["method"] == "session/prompt"
    ]
    if [prompt[0]["text"] for prompt in prompts] != [SAID]:
        raise ValueError(f"the session was not told what was typed: {prompts}")
    if "plan.md" not in json.dumps(prompts[0][1:]):
        raise ValueError(f"the file pasted did not go with what was typed: {prompts}")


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
    checks = [
        ("picture", lambda folder: check(folder, app, "glasshouse")),
        ("plain", lambda folder: check(folder, app, None)),
        ("known", lambda folder: check_known(folder, app)),
        ("draft", lambda folder: check_draft(folder, app)),
        ("carried", lambda folder: check_carried(folder, app)),
        ("mode", lambda folder: check_mode(folder, app)),
        ("sends", lambda folder: check_sends(folder, app)),
    ]
    for name, run in checks:
        try:
            run(root / name)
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
