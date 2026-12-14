#!/usr/bin/env python3
# installs a bunch of server software in the sandbox and boots each one with one or more of our eggs' start cmds, waits for "Done". prints a table and writes /opt/mci-sandbox/software-matrix.json
# usage: software_matrix.py [case ...] (no names = all)

import json
import shutil
import sys
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sandbox # noqa: E402

BASE = Path("/opt/mci-sandbox/matrix")
UA = "minecraft-server-installer/dev"


def mcjars_build(kind, version, name=None):
    request = urllib.request.Request(
        f"https://mcjars.app/api/v2/builds/{kind}/{version}", headers={"User-Agent": UA}
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        builds = json.load(response)["builds"]
    build = next((item for item in builds if name is None or item["name"] == name), None)
    assert build, f"mcjars has no {kind} {version} {name}"
    return {
        "type": build["type"],
        "minecraft": build["versionId"],
        "project_version": build["projectVersionId"],
        "java": None,
        "installation": build["installation"],
    }


# name: (spec or a callable returning one, java, [(start cmd name, start settings)])
JAR = {"jar": "server.jar", "args_file": "never", "serverjar_file": False}
FORGE_EGG = {"jar": "server.jar", "args_file": "if_present", "serverjar_file": False}
NEOFORGE_EGG = {"jar": None, "args_file": "always", "serverjar_file": False}
CURSEFORGE_EGG = {"jar": None, "args_file": "if_present", "serverjar_file": True}

CASES = {
    "vanilla-1.21.4": ({"loader": "vanilla", "minecraft": "1.21.4"}, 21, [("vanilla", JAR)]),
    "paper-mcjars-1.21.4": (lambda: {"loader": "paper", "mcjars": mcjars_build("PAPER", "1.21.4")}, 21, [("vanilla", JAR)]),
    "fabric-1.20.1": ({"loader": "fabric", "minecraft": "1.20.1"}, 17, [("vanilla", JAR), ("neoforge", NEOFORGE_EGG)]),
    "quilt-1.20.1": ({"loader": "quilt", "minecraft": "1.20.1"}, 17, [("vanilla", JAR)]),
    "neoforge-21.1.268": (
        {"loader": "neoforge", "minecraft": "1.21.1", "version": "21.1.268"},
        21,
        [("vanilla", JAR), ("forge", FORGE_EGG), ("neoforge", NEOFORGE_EGG), ("curseforge", CURSEFORGE_EGG)],
    ),
    "neoforge-mcjars-21.1.268": (
        lambda: {"loader": "neoforge", "minecraft": "1.21.1", "version": "21.1.268", "mcjars": mcjars_build("NEOFORGE", "1.21.1", "21.1.268")},
        21,
        [("vanilla", JAR), ("forge", FORGE_EGG)],
    ),
    "forge-1.20.1-47.4.10": (
        {"loader": "forge", "minecraft": "1.20.1", "version": "47.4.10"},
        17,
        [("vanilla", JAR), ("forge", FORGE_EGG), ("curseforge", CURSEFORGE_EGG)],
    ),
    "forge-1.18.2-40.3.0": ({"loader": "forge", "minecraft": "1.18.2", "version": "40.3.0"}, 17, [("vanilla", JAR), ("forge", FORGE_EGG)]),
    "forge-1.16.5-36.2.39": ({"loader": "forge", "minecraft": "1.16.5", "version": "36.2.39"}, 8, [("vanilla", JAR), ("curseforge", CURSEFORGE_EGG)]),
    "forge-1.12.2-14.23.5.2860": ({"loader": "forge", "minecraft": "1.12.2", "version": "14.23.5.2860"}, 8, [("vanilla", JAR), ("forge", FORGE_EGG)]),
    "forge-1.7.10-10.13.4.1614": ({"loader": "forge", "minecraft": "1.7.10", "version": "10.13.4.1614"}, 8, [("vanilla", JAR)]),
    "neoforge-1.20.1-47.1.106": ({"loader": "neoforge", "minecraft": "1.20.1", "version": "47.1.106"}, 17, [("vanilla", JAR), ("neoforge", NEOFORGE_EGG)]),
}


def run_case(name):
    spec, java, starts = CASES[name]
    if callable(spec):
        spec = spec()
    rows = []
    for index, (startup, settings) in enumerate(starts):
        server = BASE / f"{name}--{startup}"
        shutil.rmtree(server, ignore_errors=True)
        server.mkdir(parents=True)
        plan = {
            "version": 1,
            "id": f"matrix-{index}-{abs(hash(name)) % 10**8:08d}",
            "title": name,
            "source": {"kind": "software", "software": spec},
            "remove": [],
            "start": settings,
            "eula": True,
            "user_agent": UA,
        }
        installed = sandbox.run_install(plan, server, "2g", quiet=True)
        row = {
            "case": name,
            "startup": startup,
            "install_exit": installed["exit"],
            "install_seconds": installed["seconds"],
            "status": installed["status"],
        }
        if installed["exit"] != 0:
            row["install_tail"] = installed["output"][-30:]
        else:
            booted = sandbox.run_boot(server, java, startup, "3g", 420, quiet=True)
            row.update(boot_done=booted["done"], boot_seconds=booted["seconds"])
            if not booted["done"]:
                row["boot_tail"] = booted["tail"]
            row["top_level"] = sorted(path.name for path in server.iterdir())
        rows.append(row)
        print(json.dumps({k: v for k, v in row.items() if not k.endswith("tail")}), flush=True)
        if row.get("install_tail") or row.get("boot_tail"):
            print("\n".join((row.get("install_tail") or row.get("boot_tail"))[-25:]), flush=True)
        shutil.rmtree(server, ignore_errors=True)
    return rows


def main():
    names = sys.argv[1:] or list(CASES)
    BASE.mkdir(parents=True, exist_ok=True)
    results = []
    for name in names:
        try:
            results.extend(run_case(name))
        except Exception as error: # keep going, one broken case shouldn't hide the rest
            results.append({"case": name, "error": f"{type(error).__name__}: {error}"})
            print(json.dumps(results[-1]), flush=True)
    Path("/opt/mci-sandbox/software-matrix.json").write_text(json.dumps(results, indent=1))
    failed = [row for row in results if row.get("error") or row.get("install_exit") or not row.get("boot_done")]
    print(f"\n{len(results) - len(failed)} of {len(results)} passed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
