"""Exercise the desktop session menu with a local stand-in, on macOS or Linux.

Run after building the app and the bridge's stand-in-agent example. The test
keeps the screenshots and bridge logs under the printed scratch directory.
"""

import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXAMPLE = HERE.parent / "crates/northroom-bridge/target/release/examples/stand-in-agent"
PROVIDERS = {
    "claude": "claude-acp",
    "codex": "codex-acp",
    "agy": "antigravity-acp",
    "opencode": "opencode",
    "gemini": "gemini",
    "grok": "grok-build",
    "agent": None,  # Cursor runs directly in the terminal.
}


def program(path, script):
    path.write_text("#!/bin/sh\n" + script + "\n")
    path.chmod(0o700)


def prepare(folder, command, agent):
    for name in ["home/bin", "drive", "support/agents", "metadata", "trash", "shots"]:
        (folder / name).mkdir(parents=True)
    # Only this command is discoverable. Never use the account's shell profile.
    tools = folder / "home/bin"
    program(
        tools / "bash",
        '''export PATH="$HOME/bin:/usr/bin:/bin"
if [ "$1" = "-l" ]; then shift; fi
exec /bin/bash --noprofile --norc "$@"''',
    )
    if not agent:
        program(tools / command, 'read -r line && echo "$line" > terminal.txt')
        return
    program(tools / command, "exit 1")
    store = folder / "support/agents"
    installed = store / "programs" / agent / "1"
    installed.mkdir(parents=True)
    shutil.copy(EXAMPLE, installed / "stand")
    machine = platform.machine().replace("arm64", "aarch64")
    target = f"{sys.platform}-{machine}"
    binary = {
        "archive": "https://example.invalid/unused",
        "cmd": "./stand",
        "sha256": "unused",
    }
    entry = {
        "id": agent,
        "name": agent,
        "version": "1",
        "distribution": {"binary": {target: binary}},
    }
    (store / "registry.json").write_text(json.dumps({"agents": [entry]}))


def verify_bridge(folder, agent):
    (log,) = (folder / "support/agents/conversations").glob("*.jsonl")
    lines = [json.loads(line) for line in log.read_text().splitlines()]
    if lines[0]["note"]["opened"]["agent"] != agent:
        raise ValueError("the wrong provider opened")
    calls = [line["sent"] for line in lines if "sent" in line]
    settings = [
        call["params"]
        for call in calls
        if call["method"] == "session/set_config_option"
    ]
    prompts = [
        call["params"]["prompt"][0]["text"]
        for call in calls
        if call["method"] == "session/prompt"
    ]
    changes = [(item["configId"], item["value"]) for item in settings]
    if changes != [("effort", "high")] or prompts != ["/review"]:
        raise ValueError("the setting or review command was misrouted")
    updates = [
        line["got"].get("params", {}).get("update", {})
        for line in lines
        if "got" in line
    ]
    reply = "".join(
        update["content"]["text"]
        for update in updates
        if update.get("sessionUpdate") == "agent_message_chunk"
    )
    if "You said: /review" not in reply or "high effort" not in reply:
        raise ValueError("the agent did not confirm the command and effort change")


def check(folder, app, command):
    agent = PROVIDERS[command]
    prepare(folder, command, agent)
    # The only provider is directly above Terminal in the 1280 x 800 test window.
    steps = "ev:wait,ev:click:80:777,ev:shot:menu,ev:click:120:728,ev:wait,ev:wait,ev:wait,ev:state,"
    if agent:
        steps += (
            "ev:click:680:760,ev:text:/effort_high,ev:shot:slash,ev:key:return,"
            "ev:wait,ev:text:/review,ev:key:return,ev:wait,ev:wait,ev:shot:reply,ev:state"
        )
    else:
        steps += "ev:text:/review,ev:key:return,ev:wait,ev:shot:reply,ev:state"
    env = {
        k: v for k, v in os.environ.items() if not k.startswith(("NR_", "STAND_IN_"))
    }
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
    subprocess.run(
        ["sh", HERE / "native-run.sh", "14", folder / "app.log"], env=env, check=True
    )
    if not (folder / "shots/reply.png").exists():
        raise ValueError("the session did not finish drawing")
    if not agent:
        if (folder / "drive/terminal.txt").read_text().strip() != "/review":
            raise ValueError("the terminal did not receive the typed text")
        return
    verify_bridge(folder, agent)


def main():
    commands = sys.argv[1:] or list(PROVIDERS)
    if not set(commands) <= PROVIDERS.keys():
        sys.exit("Choose from " + ", ".join(PROVIDERS))
    if not EXAMPLE.is_file():
        sys.exit("Build the bridge's stand-in-agent example first.")
    root = Path(tempfile.mkdtemp(prefix="nr-provider-")).resolve()
    print("Session checks in", root, flush=True)
    app = (
        os.environ.get("NR_APP")
        or subprocess.check_output(
            ["sh", HERE / "snapshot-app.sh", root], text=True
        ).strip()
    )
    if not Path(app).with_name("northroom-bridge").is_file():
        sys.exit("Build the app and its bridge first.")
    failed = []
    for command in commands:
        try:
            check(root / command, app, command)
            print("PASS", command, flush=True)
        except (
            OSError,
            ValueError,
            KeyError,
            IndexError,
            subprocess.CalledProcessError,
        ) as error:
            print("FAIL", command, error, flush=True)
            failed.append(command)
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())
