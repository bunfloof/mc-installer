#!/usr/bin/env python3
# runs tests/browser_start.mjs: a script started server, a bot and a forge server on the real node, then a headless browser walk (notice + install dialog on the script server, the admin's egg picker, the menu on servers of an unpicked egg). screenshots go to /opt/mci-sandbox/shots
# usage: realnode.py up, then browser_start.py, then realnode.py down

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import e2e_start as s # noqa: E402
import rig # noqa: E402
from browser_content import browser, short # noqa: E402

real = s.real
browser()
script = real.server("Run script server")
(real.folder(script) / "run.sh").write_text("#!/bin/sh\njava -jar forge.jar\n")
s.command(script, s.SCRIPT)
forge = real.server("Forge server", egg="forge", image="Java 17")
bot = real.server("Discord bot", egg="bot")

lines = dict(line.split(": ", 1) for line in (rig.PANEL_DIR / "login.txt").read_text().splitlines() if ": " in line)
told = json.dumps({
    "user": real.STATE["users"]["owner"]["username"], "password": real.STATE["password"],
    "admin": lines["username"], "admin_password": lines["password"],
    "script": {"uuid": script, "short": short(script)}, "forge": {"uuid": forge, "short": short(forge)},
    "bot": {"uuid": bot, "short": short(bot)}, "forge_egg": real.STATE["eggs"]["forge"],
    "standard": s.PAPER,
})
try:
    subprocess.run(["docker", "exec", "mci-browser", "sh", "-c", "cp /t/browser_start.mjs /b/browser_start.mjs"], check=True)
    done = subprocess.run(["docker", "exec", "-w", "/b", "-e", f"START={told}", "mci-browser", "node", "browser_start.mjs"])
finally:
    s.settings(eggs=[])
sys.exit(done.returncode)
