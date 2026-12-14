#!/usr/bin/env python3
"""Installs real modpacks in the sandbox, from the live catalogues, and optionally boots them.

    packs.py modrinth <slug> [version number]        a Modrinth pack
    packs.py curseforge <project id> [file id]       a CurseForge pack (server pack if it has one)
    packs.py curseforge-client <project id> [file]   the same, built from the client files
    packs.py ftb <pack id> [version id]              a Feed The Beast pack
    packs.py url <https link>                        any pack archive behind a link
    packs.py file <zip on this machine>              a pack archive as if uploaded to the server
    options: --boot   start the result and wait for "Done"
             --egg vanilla|forge|neoforge|curseforge   which server type's start command (default vanilla)
             --keep   keep the server folder (/opt/mci-sandbox/packs/<name>)
             --into <folder name>   install over an existing sandbox folder

The CurseForge key is only used by tests/resolver.py, which stands in for the panel.
"""

import json
import re
import shutil
import sys
import urllib.parse
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import resolver # noqa: E402
import sandbox # noqa: E402

BASE = Path("/opt/mci-sandbox/packs")
UA = "minecraft-server-installer/dev"
EGGS = {
    "vanilla": {"jar": "server.jar", "args_file": "never", "serverjar_file": False},
    "forge": {"jar": "server.jar", "args_file": "if_present", "serverjar_file": False},
    "neoforge": {"jar": None, "args_file": "always", "serverjar_file": False},
    "curseforge": {"jar": None, "args_file": "if_present", "serverjar_file": True},
}


def get(url, headers=None):
    request = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "application/json", **(headers or {})})
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def curseforge(path):
    return get("https://api.curseforge.com" + path, {"x-api-key": resolver.KEY_FILE.read_text().strip()})["data"]


def cf_file(file):
    return {
        "url": file["downloadUrl"],
        "sha1": next((item["value"] for item in file["hashes"] if item["algo"] == 1), None),
        "size": file["fileLength"],
    }


def source_for(kind, argument, extra):
    if kind == "modrinth":
        versions = get(f"https://api.modrinth.com/v2/project/{argument}/version?include_changelog=false")
        version = next(item for item in versions if extra is None or item["version_number"] == extra)
        file = next(item for item in version["files"] if item["primary"])
        title = f"{argument} {version['version_number']}"
        return title, {"kind": "mrpack", "file": {"url": file["url"], "sha512": file["hashes"]["sha512"], "size": file["size"]}, "hints": {"minecraft": version["game_versions"][0]}}
    if kind in ("curseforge", "curseforge-client"):
        project = curseforge(f"/v1/mods/{argument}")
        files = curseforge(f"/v1/mods/{argument}/files?pageSize=50")
        file = next(item for item in files if extra is None or str(item["id"]) == str(extra)) if extra is None else curseforge(f"/v1/mods/{argument}/files/{extra}")
        loaders = [name.lower() for name in file["gameVersions"] if name.lower() in ("forge", "neoforge", "fabric", "quilt")]
        minecraft = next((name for name in file["gameVersions"] if re.fullmatch(r"\d+\.\d+(\.\d+)?", name)), None)
        source = {"kind": "curseforge", "name": project["name"], "client": cf_file(file), "hints": {"minecraft": minecraft, "loader": loaders[0] if len(loaders) == 1 else None}}
        if kind == "curseforge" and file.get("serverPackFileId"):
            source["server_pack"] = cf_file(curseforge(f"/v1/mods/{argument}/files/{file['serverPackFileId']}"))
        return f"{project['name']} {file['displayName']}", source
    if kind == "ftb":
        pack = get(f"https://api.feed-the-beast.com/v1/modpacks/public/modpack/{argument}")
        releases = [item for item in pack["versions"] if item["type"].lower() == "release"]
        version = next(item for item in pack["versions"] if str(item["id"]) == str(extra)) if extra else max(releases, key=lambda item: item["id"])
        details = get(f"https://api.feed-the-beast.com/v1/modpacks/public/modpack/{argument}/{version['id']}")
        targets = {item["type"]: item for item in details.get("targets") or []}
        hints = {"minecraft": (targets.get("game") or {}).get("version"), "loader": (targets.get("modloader") or {}).get("name"), "loader_version": (targets.get("modloader") or {}).get("version")}
        return f"{pack['name']} {version['name']}", {"kind": "ftb", "pack": int(argument), "version": version["id"], "hints": hints}
    if kind == "url":
        return urllib.parse.urlsplit(argument).path.rsplit("/", 1)[-1] or "pack", {"kind": "archive", "file": {"url": argument}}
    if kind == "file":
        return Path(argument).name, {"kind": "archive", "file": {"path": Path(argument).name}}
    raise SystemExit(__doc__)


def main():
    arguments = sys.argv[1:]
    boot = "--boot" in arguments
    keep = "--keep" in arguments or boot
    egg = arguments[arguments.index("--egg") + 1] if "--egg" in arguments else "vanilla"
    into = arguments[arguments.index("--into") + 1] if "--into" in arguments else None
    plain = [item for index, item in enumerate(arguments) if not item.startswith("--") and (index == 0 or arguments[index - 1] not in ("--egg", "--into"))]
    if len(plain) < 2:
        raise SystemExit(__doc__)
    kind, argument, extra = plain[0], plain[1], plain[2] if len(plain) > 2 else None
    title, source = source_for(kind, argument, extra)
    name = into or re.sub(r"[^a-z0-9]+", "-", f"{kind}-{title}".lower()).strip("-")[:60]
    server = BASE / name
    if not into:
        shutil.rmtree(server, ignore_errors=True)
    server.mkdir(parents=True, exist_ok=True)
    if kind == "file":
        shutil.copyfile(argument, server / Path(argument).name)
    plan = {
        "version": 1,
        "id": "sandbox-" + name[:40],
        "title": title,
        "source": source,
        "start": EGGS[egg],
        "remove": [],
        "trashed": [],
        "eula": True,
        "user_agent": UA,
        "origin": {"provider": kind, "project": str(argument)},
        "panel": {**resolver.start(), "mod_check": {"mode": "normal"}},
    }
    print(f"== {title} -> {server}")
    result = sandbox.run_install(plan, server, memory="3g")
    print(f"== exit {result['exit']} in {result['seconds']} s; status: {result['status']!r}; progress: {result['progress']!r}")
    report = json.loads((server / ".mcinstaller/last-install.json").read_text()) if (server / ".mcinstaller/last-install.json").is_file() else {}
    state = json.loads((server / ".mcinstaller/state.json").read_text()).get("installed", {}) if (server / ".mcinstaller/state.json").is_file() else {}
    print("== installed:", {key: state.get(key) for key in ("minecraft", "loader", "loader_version", "java", "start", "mods")})
    print("== report:", {"phase": report.get("phase"), "ok": report.get("ok"), "parked": sum(1 for item in report.get("client_mods", []) if item["action"] == "parked"), "missing": len(report.get("missing", [])), "warnings": report.get("warnings")})
    print("== top level:", sorted(path.name + ("/" if path.is_dir() else "") for path in server.iterdir()))
    code = result["exit"]
    if code == 0 and boot:
        booted = sandbox.run_boot(server, state["java"], egg, memory="6g", timeout=900, quiet=True)
        print(f"== boot: {'Done' if booted['done'] else 'FAILED'} in {booted['seconds']} s")
        if not booted["done"]:
            print("\n".join(booted["tail"]))
            code = 1
    if not keep:
        shutil.rmtree(server, ignore_errors=True)
    return code


if __name__ == "__main__":
    sys.exit(main())
