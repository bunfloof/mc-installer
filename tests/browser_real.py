#!/usr/bin/env python3
# runs tests/browser_real.mjs: makes a server on the real node (realnode.py up), drops a pack file where the browser can pick it, walks the pages, stops the server

import json
import subprocess
import sys
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import e2e_real as real # noqa: E402
import rig # noqa: E402

SHOTS = Path("/opt/mci-sandbox/shots")
HERE = Path(__file__).resolve().parent

uuid = real.server("Real: browser walk", egg="paper", image="Java 21")
short = real.ADMIN.must("GET", f"/api/admin/servers/{uuid}")["server"]["uuid_short"]
short = short if isinstance(short, str) else format(short, "08x")
url, name, size = real.modrinth_file("cobblemon-fabric", "1.20.1")
picked = SHOTS / name
with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": real.UA}), timeout=300) as response:
    picked.write_bytes(response.read())
try:
    subprocess.run(["docker", "exec", "mci-browser", "sh", "-c", "cp /t/browser_real.mjs /b/browser_real.mjs"], check=True)
    told = json.dumps({"user": real.STATE["users"]["owner"]["username"], "password": real.STATE["password"], "uuid": uuid, "short": short, "file": name})
    done = subprocess.run(["docker", "exec", "-w", "/b", "-e", f"REAL={told}", "mci-browser", "node", "browser_real.mjs"])
finally:
    picked.unlink(missing_ok=True)
    real.stop(uuid)
sys.exit(done.returncode)
