"""Check a web tab in the real window, on macOS.

Run after building the app and the bridge's stand-in-agent example. A web server on this
computer stands in for the web, and says which pages were asked for. A press on the address
field must give it the keys, and what is typed there must open; the row's Back, Forward and
Reload must do so, and its last button must stop a page that never ends. What a page asks must
wait over the page, take Return, Escape and what is typed, and leave the rest of the window
alone. A web address typed in the start box must open its page, and start no session. A page
in a tab behind that changes its title must change its tab's. The three cases run at once, each
in an app of its own. It needs a desktop session, and keeps its pictures and logs under the
printed scratch directory.
"""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
# Points of the 1280 x 800 window. The tab is 1040 x 758 at (240, 42), its address row 40 tall.
BACK, FORWARD, RELOAD = "262:62", "292:62", "322:62"
FIELD = "760:62"
IN_PAGE = "900:600"
START_BOX = "700:762"
# How long each app runs. Every wait below is half a second, and a picture of a page that waits
# for an answer takes some seconds.
SECONDS = "35"

PAGES = {
    "/one": "<title>One</title><p>One",
    "/two": "<title>Two</title><p>Two",
    "/box": "<title>Box</title><p>From the start box",
    # Changes its own title once, three seconds in, with no navigation.
    "/later": "<title>Before</title><script>"
    "setTimeout(() => { document.title = 'After'; }, 3000)</script>",
    "/asks": "<title>Asks</title><script>setTimeout(() => {"
    "const yes = confirm('Delete the draft?\\nIt can not be brought back.');"
    "const no = confirm('And the copy?');"
    "const name = prompt('What is it called?', 'Draft');"
    "fetch(`/answered-${yes}-${no}-${name}`);"
    "}, 100)</script>",
}


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.asked.append(self.path)
        if self.path == "/slow":
            time.sleep(60)
            return
        body = ("<!doctype html>" + PAGES.get(self.path, "")).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def serve():
    site = ThreadingHTTPServer(("127.0.0.1", 0), Site)
    site.daemon_threads = True
    site.asked = []
    threading.Thread(target=site.serve_forever, daemon=True).start()
    return site, f"127.0.0.1:{site.server_address[1]}"


def providers():
    spec = importlib.util.spec_from_file_location("providers", HERE / "provider-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def start(folder, app, steps):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("NR_", "STAND_IN_"))}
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
    run = ["sh", HERE / "native-run.sh", SECONDS, folder / "app.log"]
    subprocess.run(run, env=env, check=True)
    return (folder / "app.log").read_text()


def probes(log):
    """What each `webprobe` step said the open page shows, in order."""
    lines = [line.split("\t", 1)[1] for line in log.splitlines() if line.startswith("web\t")]
    return [json.loads(line) if line.startswith("{") else line for line in lines]


def check_row(folder, app):
    site, at = serve()
    log = start(
        folder,
        app,
        f"ev:wait,ev:wait,web:http://{at}/one,ev:wait,ev:wait,ev:wait,webprobe,ev:wait,ev:shot:row,"
        f"ev:click:{FIELD},ev:wait,ev:say,ev:shot:typing,ev:text:{at}/two,ev:key:return,"
        "ev:wait,ev:wait,webprobe,ev:wait,"
        f"ev:click:{BACK},ev:wait,ev:wait,webprobe,ev:wait,"
        f"ev:click:{FORWARD},ev:wait,ev:wait,webprobe,ev:wait,ev:shot:forward,"
        f"ev:click:{RELOAD},ev:wait,ev:wait,"
        f"ev:click:{FIELD},ev:wait,ev:text:{at}/slow,ev:key:return,ev:wait,ev:wait,ev:shot:loading,"
        f"ev:click:{RELOAD},ev:wait,ev:wait,webprobe,ev:wait,ev:shot:stopped",
    )
    if "keys Workspace WebAddress" not in log:
        raise ValueError("a press on the address field did not give it the keys")
    shown = [page["address"].rsplit("/", 1)[1] for page in probes(log)]
    if shown[:4] != ["one", "two", "one", "two"]:
        raise ValueError(f"the row did not go where it was sent: {shown}")
    if site.asked.count("/two") < 2:
        raise ValueError(f"Reload did not ask for the page again: {site.asked}")
    if "/slow" not in site.asked or probes(log)[4]["loading"]:
        raise ValueError(f"the page that never ends did not stop: {site.asked}")


def check_questions(folder, app):
    site, at = serve()
    # Over a skin's picture, where the page stands in glass.
    settings = {"appearance": {"theme": "dark", "skin": "glasshouse"}}
    (folder / "metadata/settings.json").write_text(json.dumps(settings))
    log = start(
        folder,
        app,
        f"ev:wait,ev:wait,web:http://{at}/asks,ev:wait,ev:wait,ev:wait,ev:say,ev:shot:asks,"
        # The page has no press while it asks; Return says yes, and Escape no.
        f"ev:click:{IN_PAGE},ev:wait,ev:key:return,ev:wait,ev:wait,ev:shot:again,"
        # The address field gives the keys back to the question, not to the page it holds still.
        f"ev:click:{FIELD},ev:wait,ev:key:escape,ev:wait,ev:say,"
        "ev:key:escape,ev:wait,ev:wait,ev:shot:prompt,"
        "ev:key:a:cmd,ev:text:Plan,ev:wait,ev:key:return,ev:wait,ev:wait,ev:shot:answered,ev:say",
    )
    answers = [path for path in site.asked if path.startswith("/answered")]
    if answers != ["/answered-true-false-Plan"]:
        raise ValueError(f"the page did not get what was answered: {site.asked}")
    said = [line for line in log.splitlines() if "keys Workspace " in line]
    keys = [line.split("keys Workspace ")[1].split("\t")[0] for line in said]
    if keys != ["WebQuestion", "WebQuestion", "WebView"]:
        raise ValueError(f"the keys were not the question's, then the page's: {keys}")


def check_start_box(folder, app):
    site, at = serve()
    log = start(
        folder,
        app,
        f"ev:wait,ev:wait,ev:wait,ev:click:{START_BOX},ev:wait,ev:shot:empty,ev:text:{at}/box,"
        "ev:wait,ev:shot:row,ev:key:return,ev:wait,ev:wait,ev:wait,webprobe,ev:wait,ev:shot:box,"
        f"web:http://{at}/later,ev:wait,ev:wait,ev:state,ev:key:t:cmd,ev:wait,ev:shot:before,"
        "ev:wait,ev:wait,ev:wait,ev:wait,ev:wait,ev:state,ev:shot:after",
    )
    if [page["address"].rsplit("/", 1)[1] for page in probes(log)] != ["box"]:
        raise ValueError(f"the start box did not open the page: {site.asked}")
    if list((folder / "support/agents").glob("conversations/*.jsonl")):
        raise ValueError("a web address started a session")
    before, after = (line for line in log.splitlines() if line.startswith("state"))
    if "Before" not in before or "After" not in after:
        raise ValueError(f"the tab behind did not take its page's new title: {after}")


def main():
    module = providers()
    if sys.platform != "darwin":
        sys.exit("Web tabs are a Mac's only.")
    if not module.EXAMPLE.is_file():
        sys.exit("Build the bridge's stand-in-agent example first.")
    root = Path(tempfile.mkdtemp(prefix="nr-web-tab-")).resolve()
    print("Web tab checks in", root, flush=True)
    snapshot = ["sh", HERE / "snapshot-app.sh", root]
    app = os.environ.get("NR_APP") or subprocess.check_output(snapshot, text=True).strip()
    checks = {"row": check_row, "questions": check_questions, "start box": check_start_box}

    def run(name):
        folder = root / name.replace(" ", "-")
        try:
            module.prepare(folder, "claude", "claude-acp")
            checks[name](folder, app)
        except (OSError, ValueError, LookupError, TypeError, subprocess.SubprocessError) as error:
            print("FAIL", name, error, flush=True)
            return False
        print("PASS", name, flush=True)
        return True

    with ThreadPoolExecutor(len(checks)) as pool:
        return not all(pool.map(run, checks))


if __name__ == "__main__":
    sys.exit(main())
