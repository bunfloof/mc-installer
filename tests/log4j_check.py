#!/usr/bin/env python3
# proves an install closes log4shell on old mc and the server still boots. starts it with -verbose:class and types the attacker's chat line into the console, pointed at the container's own discard port. open hole = jndi lookup classes load, closed = none. "control" cases run mojang's untouched jar and must show the lookup so we know the probe works. no ports exposed
# usage: log4j_check.py [case ...]

import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request
import uuid
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sandbox # noqa: E402

BASE = Path("/opt/mci-sandbox/log4j")
UA = "minecraft-server-installer/test"
PROBE = "say ${jndi:ldap://127.0.0.1:9/mci}"
LOOKUP = re.compile(r"com\.sun\.jndi\.(url\.)?ldap|javax\.naming\.InitialContext")
JNDI = "org/apache/logging/log4j/core/lookup/JndiLookup.class"
VANILLA_START = {"jar": "server.jar", "args_file": "never", "serverjar_file": False} # egg that starts "java -jar server.jar"

CASES = { # name: (what to install or None for mojang's untouched jar, mc, java, hole expected open)
    "vanilla-1.7.10": ({"loader": "vanilla", "minecraft": "1.7.10"}, "1.7.10", 8, False),
    "forge-1.7.10": ({"loader": "forge", "minecraft": "1.7.10", "version": "10.13.4.1614"}, "1.7.10", 8, False),
    "vanilla-1.8.9": ({"loader": "vanilla", "minecraft": "1.8.9"}, "1.8.9", 8, False),
    "vanilla-1.12.2": ({"loader": "vanilla", "minecraft": "1.12.2"}, "1.12.2", 8, False),
    "vanilla-1.16.5": ({"loader": "vanilla", "minecraft": "1.16.5"}, "1.16.5", 8, False),
    "vanilla-1.17.1": ({"loader": "vanilla", "minecraft": "1.17.1"}, "1.17.1", 17, False),
    "forge-1.12.2": ({"loader": "forge", "minecraft": "1.12.2", "version": "14.23.5.2860"}, "1.12.2", 8, False),
    "forge-1.16.5": ({"loader": "forge", "minecraft": "1.16.5", "version": "36.2.39"}, "1.16.5", 8, False),
    "forge-1.17.1": ({"loader": "forge", "minecraft": "1.17.1", "version": "37.1.1"}, "1.17.1", 17, False),
    "control-1.7.10": (None, "1.7.10", 8, True),
    "control-1.12.2": (None, "1.12.2", 8, True),
}


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(request, timeout=120) as answer:
        return answer.read()


def mojang_jar(minecraft, target):
    listing = json.loads(fetch("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"))
    entry = next(version for version in listing["versions"] if version["id"] == minecraft)
    target.write_bytes(fetch(json.loads(fetch(entry["url"]))["downloads"]["server"]["url"]))


def library_state(server): # what each jar carrying log4j holds in place of the lookup class
    inert = sandbox_inert()
    found = {}
    jars = sorted(server.glob("*.jar")) + sorted((server / "libraries").rglob("*.jar"))
    for jar in jars:
        try:
            with zipfile.ZipFile(jar) as archive:
                names = archive.namelist()
                if "org/apache/logging/log4j/core/lookup/Interpolator.class" not in names:
                    continue
                if JNDI not in names:
                    found[jar.name] = "removed"
                elif archive.read(JNDI) == inert:
                    found[jar.name] = "inert stand-in"
                else:
                    found[jar.name] = "ORIGINAL"
        except zipfile.BadZipFile:
            found[jar.name] = "unreadable"
    return found


def sandbox_inert():
    import struct

    source = (sandbox.PARTS / "70_packs.py").read_text()
    body = source[source.index("def _inert_jndi_class") : source.index("def close_log4j_hole")]
    space = {"struct": struct}
    exec(body, space) # the engine's own builder, so we compare against exactly what it writes
    return space["_inert_jndi_class"]()


def boot_and_probe(server, java, timeout=300):
    (server / "eula.txt").write_text("eula=true\n")
    subprocess.run(["chown", "-R", "1000:1000", str(server)], check=True)
    name = "mci-boot-" + uuid.uuid4().hex[:8]
    command = [
        "docker", "run", "--rm", "-i", "--name", name, "--memory", "2g", "--cpus", "4",
        "--pids-limit", "4096", "--security-opt", "no-new-privileges", "--cap-drop", "ALL",
        "-u", "1000:1000", "-e", "HOME=/home/container", "-w", "/home/container",
        "-v", f"{server}:/home/container",
        "--entrypoint", "/bin/bash", f"ghcr.io/pterodactyl/yolks:java_{java}",
        "-c", "java -verbose:class -Xms128M -Xmx1500M -jar server.jar nogui",
    ] # fmt: skip
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    os.set_blocking(process.stdout.fileno(), False)
    started = time.time()
    lines, buffer, done, probed_at, after = [], "", False, None, []
    while process.poll() is None and time.time() - started < timeout:
        try:
            chunk = process.stdout.read()
        except (BlockingIOError, TypeError):
            chunk = None
        if chunk:
            buffer += chunk
            while "\n" in buffer:
                line, buffer = buffer.split("\n", 1)
                lines.append(line)
                if probed_at is not None:
                    after.append(line)
                if not done and ('For help, type "help"' in line or ("Done (" in line and "help" in line)):
                    done = True
        else:
            time.sleep(0.3)
        if done and probed_at is None:
            time.sleep(2)
            process.stdin.write(PROBE + "\n")
            process.stdin.flush()
            probed_at = time.time()
        if probed_at is not None and time.time() - probed_at > 8:
            break
    if process.poll() is None:
        try:
            process.stdin.write("stop\n")
            process.stdin.flush()
            process.wait(timeout=60)
        except Exception:
            pass
    subprocess.run(["docker", "rm", "-f", name], capture_output=True)
    before = lines[: len(lines) - len(after)]
    return {
        "done": done,
        "seconds": round(time.time() - started, 1),
        "said": any("jndi:ldap" in line and "class,load" not in line and "[Loaded" not in line for line in after),
        "lookup_classes": sorted({match.group(0) for line in after for match in [LOOKUP.search(line)] if match}),
        "lookup_before_probe": any(LOOKUP.search(line) for line in before),
        "tail": [line for line in lines if "[Loaded" not in line and "class,load" not in line][-25:],
    }


def run_case(name):
    spec, minecraft, java, open_expected = CASES[name]
    server = BASE / name
    shutil.rmtree(server, ignore_errors=True)
    server.mkdir(parents=True)
    row = {"case": name}
    try:
        if spec is None:
            mojang_jar(minecraft, server / "server.jar")
        else:
            plan = {
                "version": 1, "id": f"log4j-{uuid.uuid4().hex[:8]}", "title": name,
                "source": {"kind": "software", "software": spec}, "remove": [],
                "start": dict(VANILLA_START),
                "eula": True, "user_agent": UA,
            } # fmt: skip
            installed = sandbox.run_install(plan, server, "2g", quiet=True)
            row["install_exit"] = installed["exit"]
            row["said_closed"] = any("Log4Shell" in line for line in installed["output"])
            if installed["exit"] != 0:
                row["install_tail"] = installed["output"][-20:]
                return row
        row["library"] = library_state(server)
        probe = boot_and_probe(server, java)
        row.update({key: probe[key] for key in ("done", "seconds", "said", "lookup_classes", "lookup_before_probe")})
        hole_open = bool(probe["lookup_classes"])
        row["hole"] = "OPEN" if hole_open else "closed"
        row["ok"] = probe["done"] and probe["said"] and hole_open == open_expected and (
            spec is None or (row["said_closed"] and "ORIGINAL" not in row["library"].values())
        )
        if not row["ok"]:
            row["tail"] = probe["tail"]
        return row
    finally:
        shutil.rmtree(server, ignore_errors=True)


def main():
    names = sys.argv[1:] or list(CASES)
    BASE.mkdir(parents=True, exist_ok=True)
    rows = []
    for name in names:
        row = run_case(name)
        rows.append(row)
        print(json.dumps({key: value for key, value in row.items() if not key.endswith("tail")}), flush=True)
        for line in row.get("install_tail") or row.get("tail") or []:
            print("    " + line, flush=True)
    shutil.rmtree(BASE, ignore_errors=True)
    passed = sum(1 for row in rows if row.get("ok"))
    print(f"\n{passed} of {len(rows)} as expected")
    sys.exit(0 if passed == len(rows) else 1)


if __name__ == "__main__":
    main()
