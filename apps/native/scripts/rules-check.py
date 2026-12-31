"""Check that a company's rule ends a computer's links while the app runs, and that they come back.

Two computers are stood in for on this one, each with folders and a window of its own, paired with
each other both ways. Once each is reached from the other, the rule is put where the first reads
its rules (`NR_RULES`), as a company's IT would (docs/company-rules.md). Within ENDED_S the first
must have no way in or out left: not one UDP socket, which is all a link by key has. Both windows
must then show the other computer out of reach, Connect Device… must say who turned it off, and
Connect Over SSH… must not open. A rule that can't be read must keep it so. With the rule taken
away the first must listen again within LISTENS_S, and by the end both windows must be drawn just
as they were before, still paired, with Connect Device… showing its code.

Run after building the app, on any of the three systems. It needs a desktop session, and keeps its
pictures and logs under the printed scratch directory.

Usage: rules-check.py [app]    (a copy from snapshot-app.sh; without one the build is copied)
"""

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
WINDOWS = os.name == "nt"
ENDED_S = 3
LISTENS_S = 5
# A computer out of reach is tried again after up to half a minute, and each try takes a while.
BACK_STEPS = 80
SECONDS = 76
# The computer's name at the sidebar's foot, which lists every computer.
LISTS = "ev:click:100:779"


# The public key of a secret one (Ed25519, RFC 8032), which is how a device is known.
P = 2**255 - 19
D = -121665 * pow(121666, -1, P) % P
BASE_Y = 4 * pow(5, -1, P) % P


def across(y):
    square = (y * y - 1) * pow(D * y * y + 1, -1, P) % P
    x = pow(square, (P + 3) // 8, P)
    if (x * x - square) % P:
        x = x * pow(2, (P - 1) // 4, P) % P
    return x if x % 2 == 0 else P - x


def added(one, other):
    (x1, y1), (x2, y2) = one, other
    both = D * x1 * x2 * y1 * y2 % P
    x = (x1 * y2 + x2 * y1) * pow(1 + both, -1, P) % P
    return x, (y1 * y2 + x1 * x2) * pow(1 - both, -1, P) % P


def public(secret):
    digest = bytearray(hashlib.sha512(secret).digest()[:32])
    digest[0] &= 248
    digest[31] = digest[31] & 127 | 64
    times, power, point = int.from_bytes(digest, "little"), (across(BASE_Y), BASE_Y), (0, 1)
    while times:
        if times & 1:
            point = added(point, power)
        power, times = added(power, power), times >> 1
    x, y = point
    return (y | (x & 1) << 255).to_bytes(32, "little")


class Computer:
    def __init__(self, root, name):
        self.name, self.folder = name, root / name
        for part in ("drive", "support", "metadata", "trash", "home", "shots"):
            (self.folder / part).mkdir(parents=True)
        (self.folder / "drive/Mine.md").write_text(f"# The {name}\n")
        # No relay: both are on this machine.
        (self.folder / "metadata/settings.json").write_text(json.dumps({"phone_relay": "none"}))
        self.log = self.folder / "app.log"
        self.rules = self.folder / "company"
        # A key it is dialled by, and one it dials with.
        self.lets_in, self.dials = os.urandom(32), os.urandom(32)

    def pairs(self, other):
        key = public(other.lets_in)
        port = 40960 + int.from_bytes(key[:2], "big") % 8192
        computer = dict(name=other.name, key=key.hex(), relay=None, direct=[f"127.0.0.1:{port}"])
        computer["device"] = device = public(other.dials).hex()
        kept = {
            "computers.json": {"secret": self.dials.hex(), "computers": [computer]},
            "phone-link.json": {
                "secret": self.lets_in.hex(),
                "devices": [{"key": device, "name": other.name, "joined": 1}],
                "joined": 1,
            },
        }
        for file, holds in kept.items():
            (self.folder / "support" / file).write_text(json.dumps(holds))

    def run(self, app, steps):
        env = {k: v for k, v in os.environ.items() if not k.startswith("NR_")}
        folders = dict(NR_WORKSPACE="drive", NR_SUPPORT="support", NR_METADATA="metadata")
        folders.update(NR_TRASH="trash", NR_SNAPSHOT_DIR="shots", NR_RULES="company", HOME="home")
        # The shell's scripts want forward slashes on Windows too.
        env.update({name: (self.folder / part).as_posix() for name, part in folders.items()})
        env.update(NR_SCRATCH=self.folder.as_posix(), NR_APP=Path(app).as_posix(), NR_DO=steps)
        script = (HERE / "native-run.sh").as_posix()
        subprocess.run(["sh", script, str(SECONDS), self.log.as_posix()], env=env, check=True)

    def said(self):
        return self.log.read_text(errors="replace") if self.log.exists() else ""

    def observed(self):
        """What the window showed at each `ev:observe`."""
        lines = (line.split("\t", 1) for line in self.said().splitlines())
        return [json.loads(line[1]) for line in lines if line[0] == "observe"]

    def kept(self, file):
        return json.loads((self.folder / "support" / file).read_text())

    def was_reached(self):
        """Whether the other computer has come in."""
        return "seen" in self.kept("phone-link.json")["devices"][0]

    def looked(self, name):
        return (self.folder / "shots" / f"{name}.png").read_bytes()

    def ports(self):
        """Its UDP sockets, found by its process, which the lock it holds names."""
        holder = self.folder / "support" / ("serving.txt" if WINDOWS else "serving.lock")
        process = holder.read_text().split()[1]
        if WINDOWS:
            every = subprocess.check_output(["netstat", "-ano", "-p", "UDP"], text=True)
            every += subprocess.check_output(["netstat", "-ano", "-p", "UDPv6"], text=True)
            return [line.split()[1] for line in every.splitlines() if line.split()[-1:] == [process]]
        listed = ["lsof", "-nP", "-a", "-iUDP", "-p", process, "-Fn"]
        found = subprocess.run(listed, capture_output=True, text=True).stdout
        return [line[1:] for line in found.splitlines() if line.startswith("n")]


def until(what, most, look):
    began = time.monotonic()
    while not look():
        if time.monotonic() - began > most:
            sys.exit(f"FAIL after {most} s: {what}")
        time.sleep(0.05)
    print(f"  {time.monotonic() - began:4.1f} s  {what}", flush=True)


def waits(steps):
    return ",".join(["ev:wait"] * steps)


def dialogs(name):
    """Asks for each link's dialog, and says what is shown for it."""
    shown = (f"{asked},ev:wait,ev:shot:{name}-{asked},ev:observe,ev:key:escape,ev:wait" for asked in ("phone", "machine"))
    return ",".join(shown)


def main():
    root = Path(tempfile.mkdtemp(prefix="nr-rules-", dir=None if WINDOWS else "/tmp")).resolve()
    print("Rules check in", root, flush=True)
    snapshot = ["sh", (HERE / "snapshot-app.sh").as_posix(), root.as_posix()]
    app = sys.argv[1] if len(sys.argv) > 1 else subprocess.check_output(snapshot, text=True).strip()
    ruled, other = Computer(root, "Ruled"), Computer(root, "Other")
    ruled.pairs(other)
    other.pairs(ruled)
    lists = f"{LISTS},ev:wait,ev:shot:{{}},ev:observe,ev:key:escape"
    looks = [
        f"{waits(14)},{lists.format('before')}",
        f"{waits(6)},{dialogs('closed')},{lists.format('closed')}",
        f"{waits(BACK_STEPS)},{dialogs('open')},{lists.format('after')}",
    ]
    with ThreadPoolExecutor() as at_once:
        runs = [at_once.submit(ruled.run, app, ",".join(looks)), at_once.submit(other.run, app, ",".join(looks))]
        until("both windows are up", 20, lambda: ruled.observed() and other.observed())
        until("each is reached from the other", 5, lambda: ruled.was_reached() and other.was_reached())
        assert ruled.ports() and other.ports(), "they listen for each other"
        rule = ruled.rules / "rules.json"

        print("The rule comes", flush=True)
        ruled.rules.mkdir()
        rule.write_text('{ "other_devices": false }')
        until("the ruled one has no way in or out", ENDED_S, lambda: not ruled.ports())
        until("both windows were looked at", 25, lambda: min(len(ruled.observed()), len(other.observed())) >= 4)
        rule.write_text("{ other_devices: true")
        time.sleep(1)
        assert not ruled.ports(), "a rule that can't be read opens nothing"

        print("The rule goes", flush=True)
        rule.unlink()
        ruled.rules.rmdir()
        until("the ruled one listens again", LISTENS_S, ruled.ports)
        for ran in runs:
            ran.result()
    for one in (ruled, other):
        print(one.name)
        for at in one.observed():
            print("  ", json.dumps({name: at[name] for name in ("dialog", "menus")}, ensure_ascii=False))
    _, phone, machine, _, phone_after, machine_after, _ = ruled.observed()
    turned_off = "Turned off by your company"
    wrong = []
    if (phone["dialog"], machine["dialog"]) != (turned_off, turned_off):
        wrong.append(f"closed, the dialogs said {phone['dialog']!r} and {machine['dialog']!r}")
    if turned_off in (phone_after["dialog"], machine_after["dialog"]) or not phone_after["dialog"]:
        wrong.append(f"open again, the dialogs said {phone_after['dialog']!r}")
    for one in (ruled, other):
        if len(one.kept("computers.json")["computers"]) != 1 or len(one.kept("phone-link.json")["devices"]) != 1:
            wrong.append(f"{one.name} is not paired any more")
        if one.looked("closed") == one.looked("before"):
            wrong.append(f"{one.name} still shows the other within reach under the rule")
        if one.looked("after") != one.looked("before"):
            wrong.append(f"{one.name} is not as it was once the rule is gone")
    if re.search(r"panicked", ruled.said() + other.said()):
        wrong.append("a window panicked")
    if wrong:
        sys.exit("FAIL\n" + "\n".join(wrong))
    print("PASS rules")


main()
