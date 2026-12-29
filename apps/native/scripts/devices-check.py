"""Check that computers paired once all know each other, in real windows, on macOS or Linux.

Three computers are stood in for on this one, each with folders and a window of its own. The first
shows its pairing code and copies the link with the button under it; the second pastes that, says
yes to the question, and is then paired with the third the same way. From then on each must have the
other two among the computers it opens and among those it lets in, though the first and the third
were never paired, and each says which it is connected to.

Run after building the app. It needs a desktop session, and keeps its pictures and logs under the
printed scratch directory. Checks have a clipboard of their own, so the person's stays as it is.

Usage: devices-check.py [app]    (a copy from snapshot-app.sh; without one the build is copied)
"""

import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
NAMES = ["first", "second", "third"]
# Copy link and Paste link, under the code in the 1280 x 800 window.
COPY, PASTE = "583:640", "698:640"
# Connect, in the question: Return is Cancel there.
CONNECT = "828:441"
# The computer's name at the sidebar's foot, which lists them all.
LISTS = "ev:click:100:779"
SECONDS = 34


def waits(steps):
    return ",".join(["ev:wait"] * steps)


def made(root, name):
    folder = root / name
    for part in ("drive", "support", "metadata", "trash", "home", "shots"):
        (folder / part).mkdir(parents=True)
    (folder / "drive/Mine.md").write_text(f"# The {name}\n")
    # No relay: all three are on this machine.
    (folder / "metadata/settings.json").write_text(json.dumps({"phone_relay": "none"}))
    return folder


def run(folder, app, steps):
    env = {k: v for k, v in os.environ.items() if not k.startswith("NR_")}
    env.update(
        HOME=str(folder / "home"),
        NR_SCRATCH=str(folder),
        NR_WORKSPACE=str(folder / "drive"),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
        NR_APP=str(app),
        NR_DO=steps,
    )
    subprocess.run(["sh", HERE / "native-run.sh", str(SECONDS), folder / "app.log"], env=env, check=True)


def kept(folder):
    """The computers `folder`'s opens, by the key each dials with, and the devices it lets in."""
    computers = json.loads((folder / "support/computers.json").read_text())["computers"]
    devices = json.loads((folder / "support/phone-link.json").read_text())["devices"]
    return {one.get("device") for one in computers}, {one["key"] for one in devices}


def main():
    root = Path(tempfile.mkdtemp(prefix="nr-devices-", dir="/tmp")).resolve()
    print("Devices check in", root, flush=True)
    snapshot = ["sh", HERE / "snapshot-app.sh", root]
    app = sys.argv[1] if len(sys.argv) > 1 else subprocess.check_output(snapshot, text=True).strip()
    first, second, third = (made(root, name) for name in NAMES)
    pastes = f"phone,{waits(2)},ev:click:{PASTE},{waits(2)},ev:shot:question,ev:click:{CONNECT},{waits(6)},ev:shot:paired"
    shows = f"{waits(2)},{LISTS},ev:wait,ev:shot:menu,ev:observe"
    steps = {
        first: f"{waits(2)},phone,{waits(2)},ev:shot:code,ev:click:{COPY},ev:wait,ev:shot:copied,{waits(40)},{shows}",
        second: f"{waits(8)},{pastes},phone,{waits(2)},ev:click:{COPY},{waits(26)},{shows}",
        third: f"{waits(32)},{pastes},{shows}",
    }
    with ThreadPoolExecutor() as at_once:
        for ran in [at_once.submit(run, folder, app, done) for folder, done in steps.items()]:
            ran.result()
    wrong = []
    for folder in steps:
        opens, lets_in = kept(folder)
        print(f"{folder.name:7} opens {len(opens)}, lets in {len(lets_in)}")
        if len(opens) != 2 or opens != lets_in:
            wrong.append(f"{folder.name} opens {opens} and lets in {lets_in}")
    if wrong:
        sys.exit("\n".join(wrong))
    print("PASS devices")


main()
