"""Check that a computer stays reachable while Northroom is closed, on macOS.

Northroom runs in folders of its own and Stay Reachable When Closed is pressed in its menu, which
has the system (`launchd`) start `northroom-host stay` under a name that is this check's alone. The
computer must then answer at its socket whoever serves it: the app while it is open, the system's
program within REACHED_S of the app's end, the app again once it opens, and the system's program
after it was killed. Pressed again, nothing is left of it.

Run after building the app. It needs a desktop session, and keeps its logs under the printed
scratch directory.

Usage: stay-check.py [app]    (a copy from snapshot-app.sh; without one the build is copied)
"""

import json
import os
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

HERE = Path(__file__).resolve().parent
PRESS = "ev:wait,bar:stay-reachable"
# How long after the app closes the computer may be away.
REACHED_S = 3
# The system waits this long before it starts a program again that ran for less than that.
THROTTLED_S = 14


def environment(folder):
    kept = {name: value for name, value in os.environ.items() if not name.startswith("NR_")}
    kept.update(
        NR_WORKSPACE=str(folder / "drive"),
        NR_SUPPORT=str(folder / "support"),
        NR_METADATA=str(folder / "metadata"),
        NR_TRASH=str(folder / "trash"),
        NR_SCRATCH=str(folder),
        NR_SNAPSHOT_DIR=str(folder / "shots"),
    )
    return kept


def answer(folder):
    """What the computer answers at its own socket, as a paired computer hears it; None when nobody
    listens."""
    hello = json.dumps({"type": "hello"}).encode()
    with socket.socket(socket.AF_UNIX) as link:
        link.settimeout(2)
        try:
            link.connect(str(folder / "support/host.sock"))
            link.sendall(struct.pack(">I", len(hello)) + hello)
            size = struct.unpack(">I", read(link, 4))[0]
            return json.loads(read(link, size))["type"]
        except (OSError, struct.error):
            return None


def read(link, size):
    said = b""
    while len(said) < size:
        more = link.recv(size - len(said))
        if not more:
            raise OSError("the link ended")
        said += more
    return said


def until(what, holds, seconds):
    """How long it took until `holds`, which it must within `seconds`."""
    began = time.monotonic()
    while not holds():
        if time.monotonic() - began > seconds:
            sys.exit(f"never happened in {seconds} s: {what}")
        time.sleep(0.05)
    took = time.monotonic() - began
    print(f"{took:5.2f} s  {what}", flush=True)
    return took


def known(folder):
    """What the system knows the program by, and the process it runs it as; none when it does not."""
    for file in (folder / "support").glob("com.northroom.host.check.*.plist"):
        listed = subprocess.run(["launchctl", "list", file.stem], capture_output=True, text=True)
        pid = [line for line in listed.stdout.splitlines() if '"PID"' in line]
        return file.stem, int(pid[0].split("=")[1].strip(" ;")) if pid else None
    return None, None


def command(pid):
    said = subprocess.run(["ps", "-o", "command=", "-p", str(pid)], capture_output=True, text=True)
    return said.stdout.strip()


def serves(folder):
    _, pid = known(folder)
    return pid is not None and command(pid).endswith("serve") and answer(folder) == "welcome"


@contextmanager
def opened(folder, app, steps, name):
    """The app, open, once it did `steps`."""
    with open(folder / f"{name}.log", "w") as log:
        env = {**environment(folder), "NR_DO": steps + ",ev:observe"}
        running = subprocess.Popen([app], env=env, stdout=log, stderr=log)
    try:
        until(f"{name}: the app answers", lambda: answer(folder) == "welcome", 20)
        time.sleep(3)
        if running.poll() is not None:
            sys.exit(f"{name}: the app ended")
        yield running
    finally:
        running.terminate()
        running.wait(20)


def check(folder, app):
    with opened(folder, app, PRESS, "switched on"):
        label, pid = known(folder)
        if pid is None or not command(pid).endswith("stay"):
            sys.exit(f"the system does not run it: {label} {pid}")
        print(f"         the system runs {label} as {pid}, which waits")
    until("the app closed, and the system's program serves", lambda: serves(folder), REACHED_S)

    with opened(folder, app, "ev:wait", "opened again"):
        _, pid = known(folder)
        until("it gave way and waits", lambda: command(known(folder)[1] or 0).endswith("stay"), THROTTLED_S)
    until("the app closed, and it serves again", lambda: serves(folder), REACHED_S)

    _, pid = known(folder)
    os.kill(pid, signal.SIGKILL)
    until("killed, it is started again and serves", lambda: serves(folder), THROTTLED_S)

    with opened(folder, app, PRESS, "switched off"):
        if known(folder)[0] is not None:
            sys.exit("the system still has its file")
    time.sleep(2)
    if answer(folder) is not None:
        sys.exit("something still serves")
    print("         switched off, nothing serves once the app is closed")


def main():
    # The path of the computer's socket may be no longer than 100 letters.
    root = Path(tempfile.mkdtemp(prefix="nr-stay-", dir="/tmp")).resolve()
    print("Stay check in", root, flush=True)
    folder = root / "desk"
    for name in ("drive", "support", "metadata", "trash", "shots"):
        (folder / name).mkdir(parents=True)
    given = sys.argv[1] if len(sys.argv) > 1 else None
    snapshot = ["sh", HERE / "snapshot-app.sh", root]
    app = given or subprocess.check_output(snapshot, text=True).strip()
    try:
        check(folder, app)
    finally:
        label, _ = known(folder)
        if label is not None:
            subprocess.run(["launchctl", "bootout", f"gui/{os.getuid()}/{label}"], check=False)
    print("PASS stay")


main()
