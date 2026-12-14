#!/usr/bin/env python3
# runs tests/browser_content.mjs: makes servers on the real node (realnode.py up), puts mods and plugins on them through the panel, walks the mods/plugins pages in a headless browser, screenshots go to /opt/mci-sandbox/shots. ONLY=list,browse ... runs just some parts, KEEP=1 leaves the servers around to poke at by hand
# usage: realnode.py up, browser_content.py, realnode.py down

import json
import os
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import e2e_content as c # noqa: E402
import rig # noqa: E402

HERE = Path(__file__).resolve().parent
SHOTS = Path("/opt/mci-sandbox/shots")
PANEL_DIR = Path("/opt/calagopus-theme-test")


def browser(): # the helper container tests/browser.sh makes, made the same way
    SHOTS.mkdir(parents=True, exist_ok=True)
    if subprocess.run(["docker", "inspect", "mci-browser"], capture_output=True).returncode == 0:
        return
    subprocess.run([
        "docker", "run", "-d", "--name", "mci-browser", "--network", "calagopus-theme-test_default", "--cpus", "2",
        "--memory", "3g", "-v", f"{SHOTS}:/shots", "-v", f"{HERE}:/t:ro", "--entrypoint", "sleep",
        "calagopus/panel:heavy", "infinity",
    ], check=True, capture_output=True)
    subprocess.run(["docker", "exec", "mci-browser", "sh", "-c",
                    "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq chromium >/dev/null "
                    "&& mkdir -p /b && cd /b && npm init -y >/dev/null && npm install --silent playwright-core"], check=True)


def short(uuid):
    value = c.ADMIN.must("GET", f"/api/admin/servers/{uuid}")["server"]["uuid_short"]
    return value if isinstance(value, str) else format(value, "08x")


def must(answer):
    status, parsed, text = answer
    if status != 200:
        raise SystemExit(f"setting up failed: {status} {text[:300]}")
    return parsed


def main():
    browser()
    made = {}

    fabric = c.server("Fabric survival") # modded server with a bit of everything
    made["fabric"] = fabric
    must(c.runs(fabric, "fabric", "1.21.1"))
    old, new = c.older_and_newer(fabric, "mods", "modrinth", c.LITHIUM)
    must(c.install(fabric, "mods", "modrinth", c.LITHIUM, old["id"]))
    must(c.install(fabric, "mods", "modrinth", c.FABRIC_API))
    must(c.install(fabric, "mods", "modrinth", c.SODIUM))
    must(c.install(fabric, "mods", "modrinth", "modmenu"))
    ferrite = must(c.install(fabric, "mods", "modrinth", "ferrite-core"))["file"]
    must(c.OWNER.post(c.content(fabric, "/mods/toggle"), {"file": ferrite, "enabled": False}))
    (c.folder(fabric) / "mods" / "my-own-mod.jar").write_bytes(b"PK\x03\x04 written by the server's owner")
    needy = None # a mod that pulls in others, for the install dialog
    for slug in ("waystones", "roughly-enough-items", "farmers-delight-refabricated", "travelersbackpack", "yigd"):
        status, told, _ = c.plan(fabric, "mods", "modrinth", slug)
        if status == 200 and told["steps"][0]["action"] == "install" and any(not s["main"] and s["action"] == "install" for s in told["steps"]):
            needy = {"id": told["steps"][0]["project"], "name": told["steps"][0]["name"], "files": 1 + sum(1 for s in told["steps"] if not s["main"] and s["action"] == "install")}
            break

    paper = c.server("Paper lobby") # plugin server
    made["paper"] = paper
    must(c.runs(paper, "paper", "1.21.4"))
    must(c.install(paper, "plugins", "modrinth", "luckperms"))
    hangar = None
    for item in c.OWNER.must("GET", c.content(paper, "/plugins/search" + c.query(source="hangar")))["items"]:
        older, newer = c.older_and_newer(paper, "plugins", "hangar", item["id"])
        if not older:
            continue
        done = must(c.install(paper, "plugins", "hangar", item["id"], older["id"]))
        if (c.listed(paper, "plugins", done["file"]) or {}).get("source") == "hangar":
            hangar = {"name": item["name"], "file": done["file"]}
            break
        c.OWNER.post(c.content(paper, "/plugins/remove"), {"files": [done["file"]]})

    forge = c.server("Forge with friends", egg="forge") # forge server known from its files alone, where a customer dropped a plugin
    made["forge"] = forge
    library = c.folder(forge) / "libraries/net/minecraftforge/forge/1.20.1-47.3.0"
    library.mkdir(parents=True)
    (library / "unix_args.txt").write_text("x")
    (c.folder(forge) / "plugins").mkdir()
    (c.folder(forge) / "plugins" / "EssentialsX-2.20.1.jar").write_bytes(b"PK\x03\x04 a plugin that does nothing here")

    empty = c.server("Brand new") # server we know nothing about
    made["empty"] = empty

    real = None # a running server for the restart hint (skip with RUNNING=0)
    if os.environ.get("RUNNING") != "0":
        rig.admin = lambda: c.ADMIN
        rig.login = lambda *_: c.OWNER
        import e2e_real as real # noqa: PLC0415
        running = real.server("Paper, running")
        made["running"] = running
        build = c.OWNER.must("GET", real.mc(running, "/software/PAPER/1.21.4"))["builds"][0]["id"]
        real.remember(running)
        c.OWNER.must("POST", real.mc(running, "/software/install"), {
            "software": "PAPER", "version": "1.21.4", "build": build, "remove": [],
            "accept_eula": True, "start_on_completion": False, "docker_image": None,
        })
        told, _ = real.wait_install(running)
        if not real.went_well(told, "software"):
            raise SystemExit("setting up failed: Paper did not install")
        must(c.install(running, "plugins", "modrinth", "luckperms"))
        real.power(running, "start")
        if real.wait_done(running) is None:
            raise SystemExit("setting up failed: Paper did not start")

    told = {
        "user": c.STATE["users"]["owner"]["username"], "password": c.STATE["password"],
        "servers": {name: {"uuid": uuid, "short": short(uuid)} for name, uuid in made.items()},
        "lithium": {"id": c.LITHIUM, "old": old["name"], "new": new["name"], "oldFile": old["file"], "newFile": new["file"]},
        "ferrite": ferrite, "needy": needy, "hangar": hangar,
    }
    lines = dict(line.split(": ", 1) for line in (PANEL_DIR / "login.txt").read_text().splitlines() if ": " in line)
    try:
        subprocess.run(["docker", "exec", "mci-browser", "sh", "-c", "cp /t/browser_content.mjs /b/browser_content.mjs"], check=True)
        done = subprocess.run([
            "docker", "exec", "-w", "/b", "-e", f"WALK={json.dumps(told)}", "-e", f"ONLY={os.environ.get('ONLY', '')}",
            "-e", f"ADMIN_USER={lines['username']}", "-e", f"ADMIN_PASS={lines['password']}",
            "mci-browser", "node", "browser_content.mjs",
        ])
    finally:
        if real and "running" in made:
            real.stop(made["running"])
        if os.environ.get("KEEP") != "1":
            for uuid in made.values():
                c.remove_server(uuid)
    print("screenshots:", SHOTS)
    sys.exit(done.returncode)


if __name__ == "__main__":
    main()
