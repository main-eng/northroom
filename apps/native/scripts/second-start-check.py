"""Check that starting the app again hands its file to the window that is open, on every system.

The app is started on a scratch drive, then started again as another program does it: with a file,
with the same file named from the folder it is in, with nothing, and with a file that is not there.
Each of these starts must end by itself, soon and well, and the file must wait in one tab of the
first window, Home staying as it was. Once that window has closed, a start opens a window itself.

Usage: second-start-check.py <app> <new folder under a system temp folder>
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
# How long the first window stays, in seconds, and how long it may take to open.
STAYS = int(os.environ.get("NR_START_SECONDS", "15")) + 10
OPENS_WITHIN = STAYS - 8
# How long a second start may take. A window drawn without a graphics card is slow to answer.
ENDS_WITHIN = 8
LOOKS = ",".join(["ev:wait", "ev:observe"] * 80)


def environment(folder):
    places = {"SUPPORT": "support", "METADATA": "metadata", "TRASH": "trash", "WORKSPACE": "drive"}
    for name in [*places.values(), "shots", "home"]:
        (folder / name).mkdir(parents=True)
    env = {name: value for name, value in os.environ.items() if not name.startswith("NR_")}
    env.update({f"NR_{name}": str(folder / place) for name, place in places.items()})
    # A start that opens a window by mistake is a check's too, and takes nobody from their work.
    env.update(NR_SCRATCH=str(folder), NR_SNAPSHOT_DIR=str(folder / "shots"), NR_SNAPSHOT_AFTER="600", NR_DO=LOOKS)
    return env


def seen(log):
    """What the window last showed; None before it shows anything."""
    lines = log.read_text(errors="replace").splitlines() if log.exists() else []
    found = [line.split("\t", 1)[1] for line in lines if line.startswith("observe\t") and line.endswith("}")]
    return json.loads(found[-1]) if found else None


def waits_for(log, holds, seconds):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        window = seen(log)
        if window and holds(window):
            return window
        time.sleep(0.1)
    raise SystemExit(f"after {seconds} s the window shows {seen(log)}; see {log}")


def opens(program, env, folder, name):
    """Starts the app with a window that closes after STAYS seconds."""
    log = folder / f"{name}.log"
    script = (HERE / "native-run.sh").as_posix()
    started = subprocess.Popen(["sh", script, str(STAYS), log.as_posix()], env={**env, "NR_APP": Path(program).as_posix()})
    return started, log


def starts_again(program, env, drive, *given):
    began = time.monotonic()
    try:
        ended = subprocess.run([program, *given], env=env, cwd=drive, timeout=ENDS_WITHIN, capture_output=True)
    except subprocess.TimeoutExpired as still:
        raise SystemExit(f"started again with {given}, it opened a window of its own: {still.stderr}")
    if ended.returncode:
        raise SystemExit(f"started again with {given}, it ended with {ended.returncode}: {ended.stderr}")
    print(f"started again with {list(given)}: ended after {time.monotonic() - began:.2f} s", flush=True)


def main():
    # Whole, since it is started from other folders too.
    program, folder = os.path.abspath(sys.argv[1]), Path(sys.argv[2]).resolve()
    env = environment(folder)
    drive = folder / "drive"
    (drive / "Plans").mkdir()
    page = drive / "Plans" / "A plan é.md"
    page.write_text("# A plan\n", encoding="utf-8")
    first, log = opens(program, env, folder, "first")
    before = waits_for(log, lambda window: window["rows"], OPENS_WITHIN)
    if before["tabs"]:
        raise SystemExit(f"a new drive has tabs: {before['tabs']}")
    starts_again(program, env, drive, str(page))
    after = waits_for(log, lambda window: window["tabs"], ENDS_WITHIN)
    starts_again(program, env, drive / "Plans", page.name)
    starts_again(program, env, drive)
    starts_again(program, env, drive, "not there.md")
    time.sleep(1.5)
    last = seen(log)
    if len(last["tabs"]) != 1 or last["file"] or last["opened"]:
        raise SystemExit(f"the file does not wait in one tab: {after}, then {last}")
    if first.wait():
        raise SystemExit("the first window did not run")
    second, log = opens(program, env, folder, "second")
    waits_for(log, lambda window: window["rows"], OPENS_WITHIN)
    second.wait()
    print("PASS a second start hands its file over and ends")


if __name__ == "__main__":
    main()
