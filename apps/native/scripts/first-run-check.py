"""Take the first run from its opening to the window, on macOS or Linux, with stand-in agents.

Run after building the app, its bridge and the bridge's stand-in-agent example. Each person is
made up, with a home folder of their own, and all of them go through it at once. Their pictures
and logs stay under the printed scratch directory.
"""

import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXAMPLE = HERE.parent / "target/release/examples/stand-in-agent"
# How each stand-in signs in (`STAND_IN_SIGNS_IN`): by a program of its own, by a page in the
# browser, and not at all.
AGENTS = {"claude-acp": "program", "codex-acp": "several", "opencode": None}
WAIT = "ev:wait"
# The seconds one of them may take.
LONGEST = 60


def program(path, script):
    path.write_text("#!/bin/sh\n" + script + "\n")
    path.chmod(0o700)


def person(folder, look, **kept):
    """A made-up person's home, with the agents where the bridge keeps the ones it got, and
    `kept` in their settings."""
    for name in ["home/bin", "home/Documents", "agents", "metadata", "trash", "shots"]:
        (folder / name).mkdir(parents=True)
    support = folder / "support"
    support.mkdir()
    kept["appearance"] = {"theme": look, **kept.get("appearance", {})}
    (support / "settings.json").write_text(json.dumps(kept))
    (folder / "home/Documents/Notes.md").write_text("# Notes\n")
    # Never use the account's shell profile, nor the agents installed on this computer.
    program(
        folder / "home/bin/bash",
        """export PATH="$HOME/bin:/usr/bin:/bin"
if [ "$1" = "-l" ]; then shift; fi
exec /bin/bash --noprofile --norc "$@\"""",
    )
    machine = platform.machine().replace("arm64", "aarch64")
    target = f"{sys.platform}-{machine}"
    binary = {
        "archive": "https://example.invalid/unused",
        "cmd": "./start",
        "sha256": "unused",
    }
    entries = []
    for agent, signs_in in AGENTS.items():
        installed = support / "agents/programs" / agent / "1"
        installed.mkdir(parents=True)
        shutil.copy(EXAMPLE, installed / "stand")
        asks = f"STAND_IN_SIGNS_IN={signs_in} " if signs_in else ""
        # A person is signed in all over their home, and the stand-in where it runs.
        run = f'cd "$HOME" && {asks}exec "$at/stand" "$@"'
        program(installed / "start", f'at=$(cd "$(dirname "$0")" && pwd)\n{run}')
        entries.append(
            {
                "id": agent,
                "name": agent,
                "version": "1",
                "distribution": {"binary": {target: binary}},
            }
        )
    (support / "agents/registry.json").write_text(json.dumps({"agents": entries}))


def observed(log):
    lines = [line.split("\t", 1) for line in log.read_text().splitlines()]
    return [json.loads(line[1]) for line in lines if line[0] == "observe"]


def seen(folder, app, steps):
    """What the window showed at each `ev:observe` of `steps`, the last of which is one."""
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("NR_", "STAND_IN_", "CLAUDE", "ANTHROPIC", "OPENAI"))
    }
    env.update(
        HOME=str(folder / "home"),
        SHELL=str(folder / "home/bin/bash"),
        NR_DO=",".join(steps),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_SNAPSHOT_AFTER="300",
    )
    log = folder / "app.log"
    with log.open("w") as out:
        running = subprocess.Popen([app], env=env, stdout=out, stderr=out, cwd=folder)
        until = time.monotonic() + LONGEST
        while time.monotonic() < until and running.poll() is None:
            if len(observed(log)) == steps.count("ev:observe"):
                break
            time.sleep(0.2)
        running.terminate()
        running.wait(10)
    return observed(log)


def same(what, got, wanted):
    if got != wanted:
        raise ValueError(f"{what}: {got!r}, not {wanted!r}")


def says(state, words):
    said = state.get("first_run", [])
    if not any(words in line for line in said):
        raise ValueError(f"{words!r} is not in {said!r}")


def answered(folder):
    """What the one agent a person talked to said."""
    (log,) = (folder / "support/agents/conversations").glob("*.jsonl")
    lines = [json.loads(line) for line in log.read_text().splitlines()]
    told = [line["got"].get("params", {}) for line in lines if "got" in line]
    updates = [params.get("update", {}) for params in told]
    chunks = [one for one in updates if one.get("sessionUpdate") == "agent_message_chunk"]
    return "".join(chunk["content"]["text"] for chunk in chunks)


def settings(folder):
    return json.loads((folder / "support/settings.json").read_text())


def somebody_new(folder, app):
    """Theme, two agents and OpenCode, Documents, both sign-ins, and the first message."""
    person(folder, "dark")
    steps = [WAIT, "ev:shot:opening", "ev:key:return", WAIT, WAIT, "ev:observe"]
    # Down to the heroes, a mood at a time, and one on.
    steps += [*["ev:key:down", WAIT] * 3, "ev:key:right", WAIT, WAIT, WAIT]
    steps += ["ev:observe", "ev:shot:theme", "ev:key:return", WAIT, WAIT]
    steps += [f"at:click:{name}" for name in ["Claude", "ChatGPT", "OpenCode"]]
    steps += [WAIT, "ev:observe"]
    steps += ["ev:shot:agents", "at:click:Continue", WAIT, WAIT, "ev:observe"]
    steps += ["ev:shot:folder", "ev:key:return", *[WAIT] * 6, "ev:observe"]
    steps += ["ev:shot:sign-in", "at:click:Claude", *[WAIT] * 5, "ev:observe"]
    steps += ["at:click:ChatGPT", *[WAIT] * 8, "ev:shot:window", "ev:observe"]
    # The first message is written for them, and Return says it.
    steps += ["ev:key:return", *[WAIT] * 6, "ev:shot:said", "ev:observe"]
    first, theme, agents, where, sign_in, one_in, window, _ = seen(
        folder, app, steps
    )
    same("the first step", first["first_run"][:2], ["Theme", "Glasshouse"])
    says(first, "[Cozy (on)]")
    same("the second hero", theme["first_run"][:2], ["Theme", "Rooftop Watch"])
    says(theme, "[Heroes (on)]")
    for picked in ["● Claude paid plan default", "● ChatGPT", "● OpenCode", "○ Gemini"]:
        says(agents, picked)
    same("the third step", where["first_run"][0], "Folder")
    says(where, "Documents")
    same("the last step", sign_in["first_run"][0], "SignIn")
    says(sign_in, "Claude opens your browser")
    # It was ready before the person came here, so there is nothing to ask about it.
    if any("OpenCode" in line for line in sign_in["first_run"]):
        raise ValueError("an agent that is ready is asked about")
    says(one_in, "Claude signed in")
    same("the first run after it", window.get("first_run"), None)
    same("the folder's files", window["rows"], ["Notes"])
    kept = settings(folder)
    same("the theme kept", kept["appearance"]["skin"], "rooftop-watch")
    same("the agents kept", kept["agents"][:3], ["claude", "codex", "opencode"])
    same("the folder kept", Path(kept["drive"]).name, "Documents")
    if "You said: Make me a to-do list I can keep here" not in answered(folder):
        raise ValueError("the first message was not answered")


def with_no_settings(folder, app):
    """Somebody whose computer has no settings file yet. The theme they pick has no age, so a
    computer linked to this one keeps the look the person made there."""
    person(folder, "dark")
    (folder / "support/settings.json").unlink()
    # Fast through the themes: each is kept while the news of the one before is still coming.
    steps = [WAIT, "ev:key:return", WAIT, WAIT, *["ev:key:right"] * 60, WAIT, WAIT]
    steps += ["ev:observe", "ev:key:return", WAIT, WAIT, "ev:observe"]
    theme, agents = seen(folder, app, steps)
    same("the first step", theme["first_run"][0], "Theme")
    says(agents, "Which AIs")
    if not settings(folder)["appearance"]["skin"]:
        raise ValueError("no theme was kept")
    age = (folder / "support/look-changed").read_text().split()[0]
    same("when the look was chosen", age, "0")


def in_the_light(folder, app):
    """A mood and a light theme in it pressed, and the way back from the folder to it."""
    person(folder, "light")
    steps = [WAIT, "ev:key:return", WAIT, WAIT, "at:click:Nature", WAIT]
    steps += ["at:click:theme/3", *[WAIT] * 4]
    steps += ["ev:observe", "ev:shot:theme", "at:click:Use this theme", WAIT, WAIT]
    steps += ["ev:shot:agents", "ev:key:down", "ev:key:down", "ev:key:space"]
    steps += ["ev:key:return", WAIT, WAIT, "ev:observe", "ev:shot:folder"]
    steps += ["ev:key:escape", WAIT, "ev:observe", "at:click:Back", WAIT, "ev:observe"]
    theme, where, back, again = seen(folder, app, steps)
    same("the theme pressed", theme["first_run"][:2], ["Theme", "Riviera"])
    same("the step after the agents", where["first_run"][0], "Folder")
    says(back, "Which AIs")
    says(back, "● Gemini")
    same("the theme after the way back", again["first_run"][:2], ["Theme", "Riviera"])


def whose_folder_has_gone(folder, app):
    """Somebody with a theme and agents already is asked only where the folder is now."""
    gone = str(folder / "home/Gone")
    person(folder, "dark", appearance={"skin": "noir"}, drive=gone)
    steps = [WAIT, WAIT, WAIT, "ev:observe", "ev:shot:folder"]
    steps += ["at:click:Documents", *[WAIT] * 4, "ev:shot:window", "ev:observe"]
    asked, window = seen(folder, app, steps)
    same("the only step", asked["first_run"][:2], ["Folder", "Noir"])
    says(asked, "Your last folder, Gone, can’t be found.")
    same("the first run after it", window.get("first_run"), None)
    same("the folder's files", window["rows"], ["Notes"])
    same("the theme kept", settings(folder)["appearance"]["skin"], "noir")


def whose_settings_are_broken(folder, app):
    """Somebody who wrote a mistake into their settings is no newcomer, and loses nothing."""
    person(folder, "dark")
    broken = '{ "appearance": { "skin": "noir" }, "drive": "/Work", }\n'
    (folder / "support/settings.json").write_text(broken)
    (asked,) = seen(folder, app, [WAIT, WAIT, WAIT, "ev:observe", "ev:shot:folder"])
    same("the only step", asked["first_run"][0], "Folder")
    says(asked, "is not valid JSON")
    same("the settings", (folder / "support/settings.json").read_text(), broken)


PEOPLE = {
    "new": somebody_new,
    "bare": with_no_settings,
    "light": in_the_light,
    "moved": whose_folder_has_gone,
    "broken": whose_settings_are_broken,
}


def main():
    names = sys.argv[1:] or list(PEOPLE)
    if not set(names) <= PEOPLE.keys():
        sys.exit("Choose from " + ", ".join(PEOPLE))
    if not EXAMPLE.is_file():
        sys.exit("Build the bridge's stand-in-agent example first.")
    root = Path(tempfile.mkdtemp(prefix="nr-first-run-")).resolve()
    print("First runs in", root, flush=True)
    app = (
        os.environ.get("NR_APP")
        or subprocess.check_output(
            ["sh", HERE / "snapshot-app.sh", root], text=True
        ).strip()
    )
    if not Path(app).with_name("northroom-bridge").is_file():
        sys.exit("Build the app and its bridge first.")

    def outcome(name):
        try:
            PEOPLE[name](root / name, app)
        except (OSError, ValueError, KeyError, IndexError) as error:
            return error
        return None

    with ThreadPoolExecutor() as pool:
        outcomes = list(zip(names, pool.map(outcome, names)))
    for name, error in outcomes:
        print("PASS" if error is None else f"FAIL {error}", name, flush=True)
    return any(error for _, error in outcomes)


if __name__ == "__main__":
    sys.exit(main())
