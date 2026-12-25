"""Check in the real window, on macOS, that a page that breaks says so and an agent can fix it,
and that a web address another program hands the app opens in a web tab (ADR-0033).

Run after building the app, the bridge and its stand-in-agent example. A press on a widget's
button that throws must show the notice at the widget's foot, on a plain skin and on one with a
picture, and Fix must start a session whose first words name the page, the error and the button.
Once the file is written over, the page is another: its notice must be gone, and come at a new error.
A page in a tab that throws as it loads must show none, one that throws at a press must, and its
mark must put it away for good. The app launched with a web address must show that page. It needs
FFmpeg, and keeps its pictures and logs under the printed scratch directory. The checks run side
by side, each on files of its own.

Usage: faults-check.py [app]    (a copy from snapshot-app.sh; without one the build is copied)
"""

import importlib.util
import json
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
GROUND = (0x26, 0x36, 0x4A)
PAGE = """<!doctype html><title>{name}</title>
<style>body{{margin:0;height:100vh;background:#26364a;color:#fff;font:15px system-ui}}
button{{position:absolute;left:20px;top:20px;width:200px;height:60px}}</style>
<button onclick="{does}">{name}</button><script>{runs}</script>"""
# Points of the 1280 x 800 window: the button of a page, the second row of the tree, and across
# the notice, which is in the middle of the page's foot, its ground, its title, Fix and the mark.
BUTTON = "360:110"
SECOND = "100:91"
WIDGET_Y, TAB_Y = 703, 772
CLEAR, TITLE, FIX, AWAY = 656, 730, 821, 856
SETTLES = "ev:wait,ev:wait,ev:wait"


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


BEGIN = load("begin-check")


def prepare(folder, skin=None):
    BEGIN.providers().prepare(folder, "claude", "claude-acp")
    drive = folder / "drive"
    (drive / "Money.html").write_text(PAGE.format(name="Connect", does="missing()", runs=""))
    (drive / "Tab.html").write_text(PAGE.format(name="Save", does="gone()", runs="atLoad()"))
    cells = {"x": 0, "y": 0, "width": 48, "height": 32}
    pages = [{"path": str((drive / "Money.html").resolve()), "cells": cells}]
    (folder / "metadata/view.json").write_text(json.dumps({"widgets": {"pages": pages}}))
    settings = {"appearance": {"theme": "dark", "skin": skin}} if skin else {}
    (folder / "metadata/settings.json").write_text(json.dumps(settings))


def says(folder, shot, y):
    """Whether the notice shows in `shot`: its ground, and not the page's, is there."""
    seen = BEGIN.colour(folder / f"shots/{shot}.png", (CLEAR, y))
    return BEGIN.apart(seen, GROUND) > 12


def expect(folder, y, shots):
    for shot, shows in shots.items():
        if says(folder, shot, y) != shows:
            raise ValueError(f"{shot}: the notice {'does not show' if shows else 'shows'}")


def write_after(folder, shot, name):
    """Writes the page over once the picture `shot` is there, as an agent asked to mend it does,
    with another error in it."""
    while not (folder / f"shots/{shot}.png").exists():
        time.sleep(0.05)
    (folder / "drive/Money.html").write_text(PAGE.format(name=name, does="other()", runs=""))


def check_widget(folder, app, skin=None):
    prepare(folder, skin)
    threading.Thread(target=write_after, args=(folder, "after", "Again"), daemon=True).start()
    steps = (
        f"{SETTLES},ev:shot:home,ev:click:{BUTTON},ev:wait,ev:wait,ev:shot:broken,"
        f"ev:move:{TITLE}:{WIDGET_Y},ev:wait,ev:wait,ev:shot:told,"
        f"ev:click:{FIX}:{WIDGET_Y},{SETTLES},ev:wait,ev:shot:asked,ev:key:t:cmd,ev:wait,ev:shot:after,"
        f"{SETTLES},{SETTLES},ev:shot:mended,ev:click:{BUTTON},ev:wait,ev:wait,ev:shot:again"
    )
    BEGIN.start(folder, app, steps)
    shots = {"home": False, "broken": True, "after": False, "mended": False, "again": True}
    expect(folder, WIDGET_Y, shots)
    (said,) = BEGIN.prompts_of(BEGIN.told(folder)[0])
    for part in ["/drive/Money.html", "> ReferenceError", "missing", "Connect"]:
        if part not in said:
            raise ValueError(f"the agent was not told {part!r}: {said}")
    print(f"--- what the agent was told\n{said}\n---", flush=True)


def check_tab(folder, app):
    prepare(folder)
    steps = (
        f"{SETTLES},ev:click:{SECOND},{SETTLES},ev:shot:loaded,"
        f"ev:click:{BUTTON},ev:wait,ev:wait,ev:shot:pressed,"
        f"ev:click:{AWAY}:{TAB_Y},ev:wait,ev:shot:away,"
        f"ev:click:{BUTTON},ev:wait,ev:wait,ev:shot:again"
    )
    BEGIN.start(folder, app, steps)
    expect(folder, TAB_Y, {"loaded": False, "pressed": True, "away": False, "again": False})


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        body = b"<!doctype html><title>Connect accounts</title><body style='background:#c33'>"
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def check_address(folder, app):
    """The app is launched with the address, as `northroom <address>`."""
    prepare(folder)
    site = HTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    launched = folder / "launched"
    launched.write_text(f'#!/bin/sh\nexec "{app}" http://localhost:{site.server_port}/\n')
    launched.chmod(0o755)
    BEGIN.start(folder, launched, f"{SETTLES},{SETTLES},ev:observe,ev:shot:page")
    site.shutdown()
    lines = (folder / "app.log").read_text().splitlines()
    (seen,) = [json.loads(line[8:]) for line in lines if line.startswith("observe\t")]
    if seen["tabs"] != ["Connect accounts"]:
        raise ValueError(f"the page is in no tab: {seen['tabs']}")


CHECKS = {
    "widget": check_widget,
    "picture": lambda folder, app: check_widget(folder, app, "glasshouse"),
    "tab": check_tab,
    "address": check_address,
}


def main():
    root = Path(tempfile.mkdtemp(prefix="nr-faults-")).resolve()
    print("Page fault checks in", root, flush=True)
    snapshot = ["sh", HERE / "snapshot-app.sh", root]
    given = sys.argv[1:2]
    app = given[0] if given else subprocess.check_output(snapshot, text=True).strip()

    def run(name):
        try:
            CHECKS[name](root / name, app)
            print("PASS", name, flush=True)
            return True
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
            print("FAIL", name, error, flush=True)
            return False

    with ThreadPoolExecutor(2) as pool:
        return not all(list(pool.map(run, CHECKS)))


if __name__ == "__main__":
    sys.exit(main())
