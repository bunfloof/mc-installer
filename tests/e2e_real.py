#!/usr/bin/env python3
# installs on a REAL node through the throwaway panel, then starts the servers for real. nothing is faked: the panel talks to wings, wings runs the install container, the server gets started with the power button
# usage: realnode.py up, e2e_real.py [section ...], realnode.py down

import json
import os
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import realnode # noqa: E402
import rig # noqa: E402

REAL = realnode.load()
STATE = rig.load()
ADMIN = rig.admin()
OWNER = rig.login(STATE["users"]["owner"]["username"], STATE["password"])
VOLUMES = realnode.HOME / "volumes"
UA = "minecraft-server-installer/test"

passed = 0
failures = []


def section(title):
    print(f"\n{title}", flush=True)


def check(what, ok, detail=None):
    global passed
    if ok:
        passed += 1
        print(f"  ok   {what}", flush=True)
    else:
        failures.append(what)
        print(f"  FAIL {what}\n       {json.dumps(detail, default=str)[:900]}", flush=True)
    return ok


def eq(what, got, want):
    return check(what, got == want, {"got": got, "want": want})


def mc(uuid, path=""):
    return f"/api/client/servers/{uuid}/minecraft{path}"


def folder(uuid):
    return VOLUMES / uuid


def server(name, egg="paper", image="Java 21", memory=4096):
    free = ADMIN.must("GET", f"/api/admin/nodes/{REAL['node']}/allocations?per_page=100")["allocations"]["data"]
    allocation = next(item for item in free if item.get("server") is None)
    made = ADMIN.must("POST", "/api/admin/servers", {
        "node_uuid": REAL["node"], "owner_uuid": STATE["users"]["owner"]["uuid"], "egg_uuid": STATE["eggs"][egg],
        "backup_configuration_uuid": None, "allocation_uuid": allocation["uuid"], "allocation_uuids": [],
        "start_on_completion": False, "skip_installer": True, "external_id": None,
        "name": name, "description": None,
        "limits": {"cpu": 400, "memory": memory, "memory_overhead": 0, "swap": 0, "disk": 30720, "io_weight": None},
        "pinned_cpus": [], "startup": rig.STARTUP.get(egg, rig.STARTUP["paper"]), "image": rig.IMAGES[image],
        "timezone": None, "trash": None, "hugepages_passthrough_enabled": False, "kvm_passthrough_enabled": False,
        "feature_limits": {"allocations": 1, "databases": 0, "backups": 0, "schedules": 0}, "variables": [],
    })["server"]
    for _ in range(60):
        if folder(made["uuid"]).is_dir() and OWNER.get(mc(made["uuid"]))[0] == 200:
            break
        time.sleep(1)
    return made["uuid"]


LAST = {}


def remember(uuid): # notes the server's current outcome so the next one can be told apart
    status, parsed, _ = OWNER.get(mc(uuid))
    LAST[uuid] = ((parsed or {}).get("outcome") or {}).get("plan") if status == 200 else None


def wait_install(uuid, timeout=2400): # waits for the panel to report the outcome of the install we just asked for, returns (overview, seconds)
    started = time.time()
    while time.time() - started < timeout:
        told = (OWNER.get(f"/api/client/servers/{uuid}")[1] or {}).get("server", {}).get("status")
        if told == "install_failed":
            check("the server is not locked as a failed install", False, told)
            return None, round(time.time() - started, 1)
        status, parsed, text = OWNER.get(mc(uuid))
        if status == 200 and not parsed.get("busy") and (parsed.get("outcome") or {}).get("plan") not in (None, LAST.get(uuid)):
            return parsed, round(time.time() - started, 1)
        time.sleep(3)
    return None, round(time.time() - started, 1)


def went_well(overview, kind):
    return bool(overview and (overview.get("outcome") or {}).get("successful") and (overview.get("installed") or {}).get("kind") == kind)


def install_log(uuid):
    for path in (realnode.HOME / "logs").rglob("*"):
        if path.is_file() and uuid in str(path):
            return path.read_text(errors="replace").splitlines()
    return []


def telling(lines):
    words = ("Left out", "comes with", "made for", "starts with", "Set aside", "Closed", "is installed", "WARNING", "by hand", "stopped", "not changed", "Asked the panel", "Removed")
    for line in lines:
        if any(word in line for word in words):
            print("      | " + line.strip()[:200], flush=True)


def docker(*arguments):
    return subprocess.run(["docker", *arguments], capture_output=True, text=True)


def running(uuid):
    return docker("inspect", "-f", "{{.State.Running}}", uuid).stdout.strip() == "true"


def console(uuid):
    out = docker("logs", "--tail", "4000", uuid)
    return (out.stdout + out.stderr).splitlines()


def wait_done(uuid, timeout=900): # waits for the server to print that it's ready, returns seconds or None
    started = time.time()
    while time.time() - started < timeout:
        lines = console(uuid)
        if any('For help, type "help"' in line or ("Done (" in line and "help" in line) for line in lines):
            return round(time.time() - started, 1)
        if time.time() - started > 45 and not running(uuid):
            return None
        time.sleep(3)
    return None


def power(uuid, action):
    return OWNER.post(f"/api/client/servers/{uuid}/power", {"action": action})


def stop(uuid):
    power(uuid, "stop")
    for _ in range(40):
        if not running(uuid):
            return True
        time.sleep(3)
    power(uuid, "kill")
    time.sleep(5)
    return not running(uuid)


def start_and_wait(uuid, timeout=900):
    status, _, text = power(uuid, "start")
    if not check("the panel's Start is accepted", status in (200, 202, 204), text[:200]):
        return
    seconds = wait_done(uuid, timeout)
    if not check(f"the server reaches 'Done' on the real node ({seconds} s)", seconds is not None, console(uuid)[-14:]):
        return
    check("it stops again on request", stop(uuid))


def image_of(uuid):
    return OWNER.must("GET", mc(uuid))["current_image"]


def removable(uuid, kinds=("software", "mods")):
    entries = OWNER.must("GET", mc(uuid, "/files"))["entries"]
    return [entry["name"] for entry in entries if entry["kind"] in kinds and not entry.get("replaced")]


def pack(uuid, **body):
    payload = {"remove": [], "accept_eula": True, "start_on_completion": False, "docker_image": None}
    payload.update(body)
    remember(uuid)
    return OWNER.post(mc(uuid, "/packs/install"), payload)


def release_of(uuid, provider, slug, pick=None):
    releases = OWNER.must("GET", mc(uuid, f"/packs/{provider}/{slug}/versions"))["releases"]
    return next(item for item in releases if item["method"] != "unavailable" and (pick is None or pick(item)))


def modrinth_file(slug, minecraft):
    request = urllib.request.Request(f"https://api.modrinth.com/v2/project/{slug}/version", headers={"User-Agent": UA})
    with urllib.request.urlopen(request, timeout=60) as response:
        versions = json.loads(response.read())
    version = next(item for item in versions if minecraft in item["game_versions"])
    file = next(item for item in version["files"] if item["primary"])
    return file["url"], file["filename"], file["size"]


# sections


def software():
    section("R1. Server software on a real node, started by the node when the install ends")
    uuid = server("Real: Paper")
    build = OWNER.must("GET", mc(uuid, "/software/PAPER/1.21.4"))["builds"][0]["id"]
    remember(uuid)
    status, _, text = OWNER.post(mc(uuid, "/software/install"), {
        "software": "PAPER", "version": "1.21.4", "build": build, "remove": [],
        "accept_eula": True, "start_on_completion": True, "docker_image": None,
    })
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return None
    overview, seconds = wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", went_well(overview, "software"), overview and {k: overview.get(k) for k in ("outcome", "installed")}):
        print("\n".join(install_log(uuid)[-30:]))
        return None
    eq("the panel knows what is installed", (overview["installed"]["origin"].get("software"), overview["installed"].get("minecraft")), ("PAPER", "1.21.4"))
    seconds = wait_done(uuid)
    check(f"the panel started the server once the install had gone through, and it reaches 'Done' ({seconds} s)", seconds is not None, console(uuid)[-12:])
    check("it stops again on request", stop(uuid))
    return uuid


def modrinth(uuid=None):
    section("R2. A Modrinth pack over a server that has been played on: files go to the real trash")
    uuid = uuid or software()
    if uuid is None:
        return
    before = sorted(os.listdir(folder(uuid)))
    remove = removable(uuid)
    print(f"      on the server: {', '.join(before)[:300]}")
    print(f"      ticked for removal: {', '.join(remove)}")
    release = release_of(uuid, "modrinth", "cobblemon-fabric")
    status, _, text = pack(uuid, **{"from": "catalogue", "provider": "modrinth", "pack": "cobblemon-fabric", "version": release["id"], "remove": remove})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    overview, seconds = wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", went_well(overview, "modpack"), overview and overview.get("outcome")):
        print("\n".join(install_log(uuid)[-30:]))
        return
    telling(install_log(uuid))
    after = set(os.listdir(folder(uuid)))
    eq("what was ticked is no longer in the server's folder", sorted(name for name in remove if name in after and name not in ("server.jar", "libraries", "mods", "config")), [])
    check("the world was not touched", (folder(uuid) / "world" / "level.dat").is_file())
    status, trash, text = OWNER.get(f"/api/client/servers/{uuid}/files/trash?per_page=100")
    listed = json.dumps(trash)[:20000] if trash else text
    check("the removed items are in the server's trash, where they can be restored", status == 200 and all(name in listed for name in remove if name not in ("server.jar",)), listed[:600])
    eq("the pack needs Java 21 and the server has it", (overview["installed"].get("java"), image_of(uuid)), (21, rig.IMAGES["Java 21"]))
    start_and_wait(uuid)
    return uuid


def failure(uuid=None):
    section("R3. An install that fails before changing anything: the panel puts the files back")
    uuid = uuid or software()
    if uuid is None:
        return
    remove = removable(uuid, kinds=("software", "mods", "world"))
    before = sorted(os.listdir(folder(uuid)))
    status, _, text = pack(uuid, **{"from": "link", "url": "https://cdn.modrinth.com/data/does-not-exist/pack.mrpack", "remove": remove})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    overview, seconds = wait_install(uuid)
    outcome = (overview or {}).get("outcome") or {}
    check(f"the page says the install did not go through ({seconds} s)", outcome.get("successful") is False, outcome)
    check("...and that the panel put the files back", (outcome.get("restored") or 0) >= len(remove), outcome)
    reason = ((overview or {}).get("report") or {}).get("failure")
    check("...and why", bool(reason), (overview or {}).get("report"))
    print(f"      reason shown: {reason}")
    eq("the server is not locked: the customer can go on using it", (OWNER.get(f"/api/client/servers/{uuid}")[1] or {}).get("server", {}).get("status"), None)
    telling(install_log(uuid))
    time.sleep(5)
    after = sorted(os.listdir(folder(uuid)))
    eq("every file and folder is back where it was", [name for name in before if name not in after], [])
    check("the world is back", (folder(uuid) / "world" / "level.dat").is_file())
    time.sleep(6)
    check("the panel did not start a server whose install did not happen", not running(uuid))
    start_and_wait(uuid)


def curseforge():
    section("R4. A CurseForge pack built from the players' pack: the real install container asks the panel")
    uuid = server("Real: CurseForge", egg="neoforge")
    release = release_of(uuid, "curseforge", "389615")
    print(f"      version: {release['name']} ({release['method']})")
    status, _, text = pack(uuid, **{"from": "catalogue", "provider": "curseforge", "pack": "389615", "version": release["id"], "from_client_pack": True})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    overview, seconds = wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", went_well(overview, "modpack"), overview and overview.get("outcome")):
        print("\n".join(install_log(uuid)[-40:]))
        return
    telling(install_log(uuid))
    from keyfile import KEY_FILE # kept outside the project folder, see keyfile.py
    key = KEY_FILE.read_text().strip()
    log = "\n".join(install_log(uuid))
    check("the CurseForge key is not in the install log", key not in log)
    hits = subprocess.run(["grep", "-rlF", key, str(folder(uuid) / ".mcinstaller")], capture_output=True, text=True).stdout.strip()
    eq("...nor in anything the install left on the server", hits, "")
    start_and_wait(uuid)


def own_file():
    section("R5. An own pack from a file: Java matched by the panel, which then starts the server itself")
    uuid = server("Real: own pack", egg="paper", image="Java 21")
    url, name, size = modrinth_file("cobblemon-fabric", "1.20.1")
    request = urllib.request.Request(url, headers={"User-Agent": UA})
    target = folder(uuid) / name
    with urllib.request.urlopen(request, timeout=300) as response:
        target.write_bytes(response.read())
    os.chown(target, 998, 997)
    listed = OWNER.must("GET", mc(uuid, "/files?purpose=modpack"))["entries"]
    check("the pack file is listed", any(entry["name"] == name for entry in listed), [entry["name"] for entry in listed])
    status, _, text = pack(uuid, **{"from": "file", "path": name, "remove_file": True, "match_image": True, "start_on_completion": True})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    overview, seconds = wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", went_well(overview, "modpack"), overview and overview.get("outcome")):
        print("\n".join(install_log(uuid)[-40:]))
        return
    telling(install_log(uuid))
    eq("the pack is recognised from its content", (overview["installed"].get("minecraft"), overview["installed"].get("loader"), overview["installed"].get("java")), ("1.20.1", "fabric", 17))
    eq("the pack file is gone, as asked", target.exists(), False)
    for _ in range(20):
        if image_of(uuid) == rig.IMAGES["Java 17"]:
            break
        time.sleep(2)
    eq("the panel switched the server to the Java 17 image", image_of(uuid), rig.IMAGES["Java 17"])
    seconds = wait_done(uuid)
    check(f"the panel started the server afterwards and it reaches 'Done' ({seconds} s)", seconds is not None, console(uuid)[-14:])
    used = docker("inspect", "-f", "{{.Config.Image}}", uuid).stdout.strip()
    eq("...in a container of the Java 17 image", used, rig.IMAGES["Java 17"])
    check("it stops again on request", stop(uuid))


def catalogue_pack(title, provider, slug, egg, memory, expect=None, timeout=900, **extra):
    section(title)
    uuid = server("Real: " + title.split(".")[0], egg=egg, image="Java 21", memory=memory)
    release = release_of(uuid, provider, slug)
    print(f"      version: {release['name']} ({release['method']}, Java {release['java']})")
    image = OWNER.must("GET", mc(uuid))
    wanted = next((item["image"] for item in image.get("images", []) if item.get("java") == release["java"]), None) if release["java"] else None
    status, _, text = pack(uuid, **{"from": "catalogue", "provider": provider, "pack": slug, "version": release["id"], "docker_image": wanted if wanted != image.get("current_image") else None, **extra})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    overview, seconds = wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", went_well(overview, "modpack"), overview and overview.get("outcome")):
        print("\n".join(install_log(uuid)[-40:]))
        return
    telling(install_log(uuid))
    if expect:
        eq("it is set up for the right software", (overview["installed"].get("minecraft"), overview["installed"].get("loader"), overview["installed"].get("java")), expect)
    print(f"      image now: {image_of(uuid)}")
    start_and_wait(uuid, timeout)


def ftb():
    catalogue_pack("R6. A Feed The Beast pack (FTB's installer inside the real install container)", "ftb", "35", "forge", 6144, expect=("1.12.2", "forge", 8))


def technic():
    catalogue_pack("R7. A Technic pack", "technic", "tekkit-2", "forge", 4096, expect=("1.12.2", "forge", 8))


def voidswrath():
    catalogue_pack("R8. A Voids Wrath pack (Minecraft 1.4.7, Forge inside its own server jar)", "voidswrath", "voids-wrath", "forge", 4096)


def atm10():
    catalogue_pack("R9. All the Mods 10 from its authors' server files", "curseforge", "925200", "neoforge", 10240, expect=("1.21.1", "neoforge", 21), timeout=1500)


def chain():
    uuid = software()
    if uuid:
        modrinth(uuid)
        failure(uuid)


SECTIONS = {
    "chain": chain, "software": software, "curseforge": curseforge, "own_file": own_file,
    "ftb": ftb, "technic": technic, "voidswrath": voidswrath, "atm10": atm10,
}

if __name__ == "__main__":
    for name in sys.argv[1:] or ["chain", "curseforge", "own_file"]:
        SECTIONS[name]()
    print(f"\n{passed} passed, {len(failures)} failed")
    for failure_name in failures:
        print("  - " + failure_name)
    sys.exit(1 if failures else 0)
