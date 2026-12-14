#!/usr/bin/env python3
# e2e tests for the modpack side on the THROWAWAY panel: its real api, the fake node, real installs in the sandbox, and the live catalogues. installs run on the test panel's own docker network so the script can ask the panel about cf files with its ticket like it would from a node
# usage: e2e_packs.py [section ...]

import json
import os
import sys
import time
import urllib.request
from pathlib import Path

import e2e_plan
import rig
import sandbox

NETWORK = "calagopus-theme-test_default"
from keyfile import KEY_FILE # noqa: E402
KEY = KEY_FILE.read_text().strip()
LOOKUP = "/api/minecraft-installer/lookup"
AGENT = "minecraft-server-installer/test"

state = rig.up()
ADMIN = rig.admin()
OWNER = rig.login(state["users"]["owner"]["username"], state["password"])
HELPER = rig.login(state["users"]["helper"]["username"], state["password"])
STRANGER = rig.login(state["users"]["stranger"]["username"], state["password"])

passed = 0
failures = []


def check(name, ok, detail=None):
    global passed
    if ok:
        passed += 1
    else:
        failures.append(name)
        print(f"  FAIL {name}" + (f"\n       {json.dumps(detail, default=str)[:700]}" if detail is not None else ""), flush=True)
    return ok


def eq(name, got, want):
    return check(name, got == want, {"got": got, "want": want})


def section(title):
    print(f"\n{title}", flush=True)


def server(name, **options):
    return rig.new_server(state, name, a=ADMIN, **options)["uuid"]


def mc(uuid, path=""):
    return f"/api/client/servers/{uuid}/minecraft{path}"


def names(uuid):
    return sorted(name for name in os.listdir(rig.folder(uuid)) if name not in (".trash",))


def settings(**change):
    current = ADMIN.must("GET", rig.EXT)["settings"]
    body = {key: current[key] for key in (
        "versions_enabled", "modpacks_enabled", "mcjars_url", "installer_image", "user_agent", "hidden_types",
        "allow_permanent_delete", "hidden_providers", "own_packs_enabled", "panel_url", "mod_check",
        "mods_always_kept", "mods_always_removed",
    )}
    body.update(change)
    return ADMIN.put(rig.EXT, body)


def install(api, uuid, **body):
    payload = {"remove": [], "accept_eula": True, "start_on_completion": False, "docker_image": None}
    payload.update(body)
    return api.post(mc(uuid, "/packs/install"), payload)


def catalogue(api, uuid, provider, pack, version, **extra):
    return install(api, uuid, **{"from": "catalogue", "provider": provider, "pack": pack, "version": version, **extra})


def waiting(uuid):
    return rig.fake("install", uuid=uuid)["install"]


def lookup(body):
    status, parsed, text = rig.Api().post(LOOKUP, body)
    return status, parsed, text


def activity(uuid, event):
    status, parsed, _ = OWNER.get(f"/api/client/servers/{uuid}/activity?per_page=50")
    return [item for item in parsed["activities"]["data"] if item["event"] == event] if status == 200 else []


def modrinth_file(slug, minecraft): # a real .mrpack for one mc version: (url, name, size)
    request = urllib.request.Request(
        f"https://api.modrinth.com/v2/project/{slug}/version?game_versions=%5B%22{minecraft}%22%5D",
        headers={"User-Agent": AGENT},
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        versions = json.loads(response.read())
    file = next(file for file in versions[0]["files"] if file["filename"].endswith(".mrpack"))
    return file["url"], file["filename"], file["size"]


def fetch(url, target):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    with urllib.request.urlopen(request, timeout=120) as response, open(target, "wb") as handle:
        while chunk := response.read(1 << 20):
            handle.write(chunk)
    os.chown(target, 1000, 1000)


def refusals():
    section("1. What the install route refuses")
    used = [] # the route takes 6 install requests a minute per server (panel's anti hammering limit), so the checks get spread over a few servers

    def attempt(api, **body):
        if not used or used[-1][1] >= 5:
            made = server(f"Pack refusals {len(used) + 1}")
            rig.lived_in(made)
            used.append([made, 0, names(made)])
        used[-1][1] += 1
        return install(api, used[-1][0], **body)

    for name, body, want in (
        ("an unknown way of installing", {"from": "torrent"}, (400,)),
        ("a catalogue pack without its names", {"from": "catalogue", "provider": "modrinth"}, (400,)),
        ("an unknown catalogue", {"from": "catalogue", "provider": "nope", "pack": "x", "version": "y"}, (404,)),
        ("a pack id with a path in it", {"from": "catalogue", "provider": "modrinth", "pack": "../x", "version": "y"}, (404,)),
        ("a version of another project", {"from": "catalogue", "provider": "curseforge", "pack": "285109", "version": "7454490"}, (404,)),
        ("a mod instead of a pack", {"from": "catalogue", "provider": "curseforge", "pack": "238222", "version": "1"}, (404,)),
        ("a link without https", {"from": "link", "url": "http://example.com/pack.zip"}, (400,)),
        ("a link to this machine", {"from": "link", "url": "https://localhost/pack.zip"}, (400,)),
        ("a link to a private address", {"from": "link", "url": "https://10.0.0.5/pack.zip"}, (400,)),
        ("a link to the cloud metadata address", {"from": "link", "url": "https://169.254.169.254/latest/pack.zip"}, (400,)),
        ("a link with a login in it", {"from": "link", "url": "https://user:pw@example.com/pack.zip"}, (400,)),
        ("a file link", {"from": "link", "url": "file:///etc/passwd"}, (400,)),
        ("a file outside the server", {"from": "file", "path": "../other/pack.zip"}, (400,)),
        ("an absolute path elsewhere", {"from": "file", "path": "/etc/pack.zip"}, (400, 404)),
        ("a file that is not an archive", {"from": "file", "path": "server.properties"}, (400,)),
        ("a file that is not there", {"from": "file", "path": "nothing-here.zip"}, (404,)),
        ("a pack file that is ticked for removal", {"from": "file", "path": "world-backup-november.zip", "remove": ["world-backup-november.zip"]}, (400,)),
        ("a profile code with odd characters", {"from": "profile", "code": "abc/../def"}, (400,)),
        ("removing a path outside the server", {"from": "link", "url": "https://example.com/pack.zip", "remove": ["../x"]}, (400,)),
        ("removing the trash", {"from": "link", "url": "https://example.com/pack.zip", "remove": [".trash"]}, (400,)),
        ("an image that is not this server type's", {"from": "link", "url": "https://example.com/pack.zip", "docker_image": "docker.io/library/alpine:3"}, (417,)),
    ):
        status, _, text = attempt(OWNER, **body)
        check(f"refused: {name} ({status})", status in want, text[:200])
    eq("nothing reached the node", [waiting(made) for made, _, _ in used], [None] * len(used))
    eq("nothing changed on the servers", [names(made) for made, _, _ in used], [before for _, _, before in used])
    uuid = used[-1][0]

    status, _, _ = install(STRANGER, uuid, **{"from": "link", "url": "https://example.com/pack.zip"})
    check("someone else's account cannot install a pack", status in (403, 404), status)
    for path in ("/packs", "/packs/modrinth", "/packs/modrinth/cobblemon-fabric", "/packs/modrinth/cobblemon-fabric/versions"):
        status, _, _ = STRANGER.get(mc(uuid, path))
        check(f"someone else's account cannot read {path}", status in (403, 404), status)

    settings(own_packs_enabled=False)
    for body in ({"from": "link", "url": "https://example.com/pack.zip"}, {"from": "file", "path": "world-backup-november.zip"}, {"from": "profile", "code": "abcd1234"}):
        eq(f"own packs switched off: {body['from']} is refused", attempt(OWNER, **body)[0], 403)
    listing = OWNER.must("GET", mc(uuid, "/packs"))
    eq("...and the page is told", (listing["own_packs"], listing["profile_codes"]), (False, False))
    eq("...and the overview says so", OWNER.must("GET", mc(uuid))["own_packs_enabled"], False)
    settings(own_packs_enabled=True, hidden_providers=["technic"])
    eq("a hidden catalogue is not listed", "technic" in [item["id"] for item in OWNER.must("GET", mc(uuid, "/packs"))["providers"]], False)
    check("...cannot be browsed", OWNER.get(mc(uuid, "/packs/technic"))[0] in (403, 404))
    check("...and cannot be installed from", attempt(OWNER, **{"from": "catalogue", "provider": "technic", "pack": "tekkit-2", "version": "current"})[0] in (403, 404))
    settings(hidden_providers=[], modpacks_enabled=False)
    eq("modpacks switched off: browsing is refused", OWNER.get(mc(uuid, "/packs"))[0], 403)
    eq("...and installing", attempt(OWNER, **{"from": "link", "url": "https://example.com/pack.zip"})[0], 403)
    settings(modpacks_enabled=True)
    eq("still nothing reached the node", [waiting(made) for made, _, _ in used], [None] * len(used))

    made = server("Pack limit") # and the limit itself
    answers = [install(OWNER, made, **{"from": "link", "url": "http://example.com/pack.zip"})[0] for _ in range(8)]
    eq("a seventh install request within a minute is turned away", (answers[:6], answers[6:]), ([400] * 6, [429] * 2))


def members():
    section("2. Members with fewer rights")
    uuid = server("Pack members")
    rig.lived_in(uuid)
    email = state["users"]["helper"]["email"]
    link = {"from": "link", "url": "https://example.com/pack.zip"}

    def member(permissions):
        for item in OWNER.must("GET", f"/api/client/servers/{uuid}/subusers")["subusers"]["data"]:
            OWNER.delete(f"/api/client/servers/{uuid}/subusers/{item['user']['uuid']}")
        OWNER.must("POST", f"/api/client/servers/{uuid}/subusers", {"email": email, "permissions": permissions, "ignored_files": [], "captcha": None})

    member(["control.console"])
    eq("without the installer's read permission: no catalogue", HELPER.get(mc(uuid, "/packs"))[0], 403)
    eq("...no search", HELPER.get(mc(uuid, "/packs/modrinth"))[0], 403)
    member(["minecraft.read"])
    eq("read only: may browse", HELPER.get(mc(uuid, "/packs/voidswrath"))[0], 200)
    eq("...may not install", install(HELPER, uuid, **link)[0], 403)
    member(["minecraft.read", "minecraft.install", "settings.install"])
    eq("may install but not read files: a pack file is refused", install(HELPER, uuid, **{"from": "file", "path": "world-backup-november.zip"})[0], 403)
    eq("...changing the image afterwards is refused", install(HELPER, uuid, match_image=True, **link)[0], 403)
    eq("...starting afterwards is refused", install(HELPER, uuid, start_on_completion=True, **link)[0], 403)
    eq("...removing is refused", install(HELPER, uuid, remove=["plugins"], **link)[0], 403)
    member(["minecraft.read", "minecraft.install", "settings.install", "files.read"])
    eq("may read files but not delete: removing the pack file afterwards is refused", install(HELPER, uuid, **{"from": "file", "path": "world-backup-november.zip", "remove_file": True})[0], 403)
    eq("nothing reached the node", waiting(uuid), None)


def lookups():
    section("3. The question line between an install and the panel")
    eq("no ticket: refused", lookup({"action": "files", "files": [[238222, 5101366]]})[0] in (400, 403), True)
    eq("a made-up ticket: refused", lookup({"ticket": "a" * 64, "action": "files", "files": [[238222, 5101366]]})[0], 403)
    eq("a malformed ticket: refused", lookup({"ticket": "../../x", "action": "files", "files": []})[0] in (400, 403), True)
    status, _, text = lookup({"ticket": "a" * 64, "action": "fingerprints", "fingerprints": [1, 2, 3]})
    eq("fingerprints without a ticket: refused", status, 403)
    check("refusals do not contain the key", KEY not in text)


def modrinth():
    section("4. A Modrinth pack from the catalogue (built from the players' pack)")
    uuid = server("Modrinth pack", egg="forge")
    releases = OWNER.must("GET", mc(uuid, "/packs/modrinth/cobblemon-fabric/versions"))["releases"]
    release = next(item for item in releases if item["channel"] == "release" and item["method"] != "unavailable")
    status, started, text = catalogue(OWNER, uuid, "modrinth", "cobblemon-fabric", release["id"])
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    sent = waiting(uuid)
    script = sent["installation_script"]["script"]
    check("the script holds no CurseForge key", KEY not in script)
    check("...and no variable of the server type", "RIG-SECRET" not in script)
    result = rig.run_install(uuid, network=NETWORK, memory="3g")
    if not eq("the install script succeeds", result["exit"], 0):
        print("\n".join(result["output"][-25:]))
        return
    print(f"      installed in {result['seconds']} s")
    overview = OWNER.must("GET", mc(uuid))
    installed = overview["installed"] or {}
    eq("the server's record names the pack", (installed.get("kind"), installed["origin"]["provider"], installed.get("loader")), ("modpack", "modrinth", "fabric"))
    check("...its project and version", installed["origin"]["project"] and installed["origin"]["release"] == release["id"], installed["origin"])
    check("...and how many mods it has", (installed.get("mods") or 0) > 20 and installed.get("mods_checked") is True, installed)
    report = overview["report"] or {}
    parked = [mod for mod in report.get("client_mods", []) if mod["action"] == "parked"]
    check("mods that only work in a player's game were set aside", len(parked) >= 1 and all(mod["why"] for mod in parked), report.get("client_mods"))
    check("...into their own folder, not deleted", all((rig.folder(uuid) / "client-only-mods" / mod["file"]).is_file() for mod in parked), [mod["file"] for mod in parked])
    eq("the outcome is a success", (overview["outcome"] or {}).get("successful"), True)
    eq("the activity log has it", len(activity(uuid, "server:minecraft.install")), 1)


def curseforge():
    section("5. A CurseForge pack, with the panel answering for CurseForge")
    uuid = server("CurseForge pack", egg="forge")
    releases = OWNER.must("GET", mc(uuid, "/packs/curseforge/389615/versions"))["releases"] # pixelmon has server files, built from the client pack here on purpose
    release = next(item for item in releases if item["client_pack_possible"])
    status, started, text = catalogue(OWNER, uuid, "curseforge", "389615", release["id"], from_client_pack=True)
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    sent = waiting(uuid)
    script = sent["installation_script"]["script"]
    check("the script holds no CurseForge key", KEY not in script and "$2a$" not in script)
    plan = e2e_plan.plan_of(script)
    panel = plan.get("panel") or {}
    eq("the plan points the script at the panel", panel.get("url"), "http://web:8000" + LOOKUP)
    ticket = panel.get("ticket") or ""
    check("...with a ticket", len(ticket) == 64 and ticket.isalnum(), ticket[:8])
    eq("the plan is for the players' pack", (plan["source"]["kind"], plan["source"].get("server_pack")), ("curseforge", None))

    status, answer, text = lookup({"ticket": ticket, "action": "files", "files": [[238222, 5101366], [238222, 1]]})
    eq("the ticket gets answers", status, 200)
    check("...a file under its own project is found", any(item["project"] == 238222 and item["file"] == 5101366 for item in (answer or {}).get("files", [])), text[:300])
    check("...a file that does not exist is reported missing", [238222, 1] in (answer or {}).get("missing", []), text[:300])
    check("...and never the key", KEY not in text)
    status, _, _ = lookup({"ticket": ticket, "action": "files", "files": [[1, 1]] * 401})
    check("too many files in one question are refused", status in (400, 413, 422), status)
    status, _, _ = lookup({"ticket": ticket, "action": "delete-everything"})
    eq("an unknown question is refused", status, 400)

    result = rig.run_install(uuid, network=NETWORK, memory="3g")
    if not eq("the install script succeeds", result["exit"], 0):
        print("\n".join(result["output"][-30:]))
        return
    print(f"      installed in {result['seconds']} s")
    check("the install log never shows the ticket or the key", ticket not in "\n".join(result["output"]) and KEY not in "\n".join(result["output"]))
    overview = OWNER.must("GET", mc(uuid))
    installed = overview["installed"] or {}
    eq("the server's record names the pack", (installed.get("kind"), installed["origin"]["provider"], installed["origin"]["project"]), ("modpack", "curseforge", "389615"))
    check("...and its mods", (installed.get("mods") or 0) >= 1, installed)
    eq("after the install the ticket is worth nothing", lookup({"ticket": ticket, "action": "files", "files": [[238222, 5101366]]})[0], 403)
    for name in ("state.json", "last-install.json"):
        check(f"the ticket is not left in .mcinstaller/{name}", ticket not in (rig.folder(uuid) / ".mcinstaller" / name).read_text())


def own_file():
    section("6. An own pack from a file, with the Java image matched afterwards")
    uuid = server("Own pack file", egg="forge", image="Java 21")
    rig.lived_in(uuid, bukkit=False)
    url, name, size = modrinth_file("cobblemon-fabric", "1.20.1")
    fetch(url, rig.folder(uuid) / name)
    print(f"      pack file: {name} ({size // 1024} KB)")
    listed = OWNER.must("GET", mc(uuid, "/files?purpose=modpack"))["entries"]
    check("the pack file is listed", any(entry["name"] == name for entry in listed), [entry["name"] for entry in listed])

    status, started, text = install(OWNER, uuid, **{"from": "file", "path": name, "remove_file": True, "match_image": True, "start_on_completion": True})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    sent = waiting(uuid)
    plan = e2e_plan.plan_of(sent["installation_script"]["script"])
    eq("the plan reads the pack from the server's files", plan["source"], {"kind": "archive", "file": {"path": name, "remove_after": True}})
    eq("the node is told not to start the server itself (the panel does, after setting the image)", sent["start_on_completion"], False)
    rig.fake("log", clear=True)
    result = rig.run_install(uuid, network=NETWORK, memory="3g")
    if not eq("the install script succeeds", result["exit"], 0):
        print("\n".join(result["output"][-30:]))
        return
    print(f"      installed in {result['seconds']} s")
    time.sleep(4)
    overview = OWNER.must("GET", mc(uuid))
    installed = overview["installed"] or {}
    eq("the pack is recognised from its content", (installed.get("minecraft"), installed.get("loader"), installed.get("java")), ("1.20.1", "fabric", 17))
    eq("its origin is an upload", installed["origin"]["provider"], "upload")
    eq("the pack file is gone, as asked", (rig.folder(uuid) / name).exists(), False)
    eq("the worlds are still there", (rig.folder(uuid) / "world" / "level.dat").is_file(), True)
    eq("the server was switched to the Java 17 image", overview["current_image"], rig.IMAGES["Java 17"])
    eq("...and that is in the activity log", len(activity(uuid, "server:minecraft.install-image")), 1)
    log = rig.fake("log")["log"]
    check("the panel then started the server", f"POST /api/servers/{uuid}/power" in log, log[-8:])


def own_link():
    section("7. An own pack from a link")
    uuid = server("Own pack link", egg="forge", image="Java 21")
    url, name, _ = modrinth_file("cobblemon-fabric", "1.21.1")
    status, started, text = install(OWNER, uuid, **{"from": "link", "url": url})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    plan = e2e_plan.plan_of(waiting(uuid)["installation_script"]["script"])
    eq("the plan hands the link to the node; the panel did not open it", plan["source"], {"kind": "archive", "file": {"url": url}})
    result = rig.run_install(uuid, network=NETWORK, memory="3g")
    if not eq("the install script succeeds", result["exit"], 0):
        print("\n".join(result["output"][-30:]))
        return
    print(f"      installed in {result['seconds']} s")
    overview = OWNER.must("GET", mc(uuid))
    installed = overview["installed"] or {}
    eq("the pack is recognised from its content", (installed.get("minecraft"), installed.get("loader"), installed.get("java")), ("1.21.1", "fabric", 21))
    eq("its origin is a link", installed["origin"]["provider"], "link")
    eq("the image was left alone (nobody asked to match it)", overview["current_image"], rig.IMAGES["Java 21"])


def through_panel(title, provider, pack, egg, startup, memory="4g", boot_memory="4g", pick=None, expect=None, **extra): # installs the newest installable version of a catalogue pack through the panel and boots it with one of prod's start cmds
    section(title)
    uuid = server(title[:40], egg=egg)
    releases = OWNER.must("GET", mc(uuid, f"/packs/{provider}/{pack}/versions"))["releases"]
    release = next(item for item in releases if item["method"] != "unavailable" and (pick is None or pick(item)))
    print(f"      version: {release['name']} ({release['method']}, Java {release['java']})")
    status, started, text = catalogue(OWNER, uuid, provider, pack, release["id"], **extra)
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    plan = e2e_plan.plan_of(waiting(uuid)["installation_script"]["script"])
    print(f"      plan source: {json.dumps(plan['source'])[:260]}")
    result = rig.run_install(uuid, network=NETWORK, memory=memory)
    if not eq("the install script succeeds", result["exit"], 0):
        print("\n".join(result["output"][-40:]))
        return
    print(f"      installed in {result['seconds']} s")
    for line in result["output"]:
        if any(word in line for word in ("Left out", "comes with", "made for", "starts with", "Set aside", "Closed", "is installed", "WARNING", "by hand")):
            print("      | " + line.strip()[:200])
    installed = (OWNER.must("GET", mc(uuid))["installed"] or {})
    check("the server's record names the pack", installed.get("kind") == "modpack" and installed["origin"]["provider"] == provider, installed)
    if expect:
        eq("it is set up for the right software", (installed.get("minecraft"), installed.get("loader"), installed.get("java")), expect)
    booted = sandbox.run_boot(rig.folder(uuid), installed.get("java") or release["java"], startup=startup, memory=boot_memory, timeout=900, quiet=True)
    if check(f"the server boots to 'Done' ({booted['seconds']} s)", booted["done"], booted["tail"][-12:]):
        print(f"      booted in {booted['seconds']} s with: {booted['command'][:110]}")


def technic():
    through_panel("8. A Technic pack (its server files, from Technic's own link)", "technic", "tekkit-2", "forge", "forge", expect=("1.12.2", "forge", 8))


def voidswrath():
    through_panel("9. A Voids Wrath pack (its server files)", "voidswrath", "voids-wrath", "forge", "forge")


def atm10():
    through_panel(
        "10. All the Mods 10 from its authors' server files (the largest popular pack)", "curseforge", "925200", "forge", "neoforge",
        memory="4g", boot_memory="10g", expect=("1.21.1", "neoforge", 21),
    )


def ftb():
    through_panel("11. A Feed The Beast pack through the panel", "ftb", "35", "forge", "forge", boot_memory="6g", expect=("1.12.2", "forge", 8)) # 6 GB, with 4 the kernel kills java while the world generates (ftb itself asks for more)


SECTIONS = {
    "refusals": refusals,
    "members": members,
    "lookups": lookups,
    "modrinth": modrinth,
    "curseforge": curseforge,
    "own_file": own_file,
    "own_link": own_link,
    "technic": technic,
    "voidswrath": voidswrath,
    "atm10": atm10,
    "ftb": ftb,
}

if __name__ == "__main__":
    wanted = sys.argv[1:] or list(SECTIONS)
    status, parsed, text = settings(curseforge_key=KEY, modpacks_enabled=True, own_packs_enabled=True, hidden_providers=[], panel_url="http://web:8000")
    check("settings for the tests are stored", status == 200 and KEY not in text, text[:200])
    try:
        for name in wanted:
            SECTIONS[name]()
    finally:
        settings(modpacks_enabled=True, own_packs_enabled=True, hidden_providers=[])
    print(f"\n{passed} passed, {len(failures)} failed")
    for failure in failures:
        print("  - " + failure)
    sys.exit(1 if failures else 0)
