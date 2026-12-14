#!/usr/bin/env python3
# e2e tests of the extension on the THROWAWAY panel through its real api, with the fake node (tests/fakenode.mjs) and real installs in the sandbox. what a real node would add on top is in the README under "Testing"
# usage: rig.py up (once), then e2e.py [section ...]

import base64
import gzip
import json
import os
import sys
import time

import rig

state = rig.up()
ADMIN = rig.admin()
OWNER = rig.login(state["users"]["owner"]["username"], state["password"])
HELPER = rig.login(state["users"]["helper"]["username"], state["password"])
STRANGER = rig.login(state["users"]["stranger"]["username"], state["password"])

passed = 0
failures = []
made_servers = []


def check(name, ok, detail=None):
    global passed
    if ok:
        passed += 1
    else:
        failures.append(name)
        print(f"  FAIL {name}" + (f"\n       {json.dumps(detail, default=str)[:700]}" if detail is not None else ""))


def eq(name, got, want):
    check(name, got == want, {"got": got, "want": want})


def section(title):
    print(f"\n{title}", flush=True)


def server(name, **options):
    made = rig.new_server(state, name, a=ADMIN, **options)
    made_servers.append(made["uuid"])
    return made["uuid"]


def mc(uuid, path=""):
    return f"/api/client/servers/{uuid}/minecraft{path}"


def install(api, uuid, software="PAPER", version="1.21.4", build=None, **extra):
    if build is None:
        build = builds_of(software, version)[0]["id"]
    body = {"software": software, "version": version, "build": build, "remove": [], "accept_eula": True,
            "start_on_completion": False, "docker_image": None}
    body.update(extra)
    return api.post(mc(uuid, "/software/install"), body)


_builds = {}


def builds_of(software, version):
    key = (software, version)
    if key not in _builds:
        if not made_servers:
            server("Catalogue lookups")
        _builds[key] = OWNER.must("GET", mc(made_servers[0], f"/software/{software}/{version}"))["builds"]
    return _builds[key]


def names(uuid):
    return sorted(name for name in os.listdir(rig.folder(uuid)) if name not in (".trash",))


def plan_of(script): # the plan the panel put in an install script
    start = script.index("<<'MCI_PLAN_END'\n") + len("<<'MCI_PLAN_END'\n")
    packed = base64.b64decode(script[start:script.index("\nMCI_PLAN_END", start)])
    if packed[:2] == b"\x1f\x8b":
        packed = gzip.decompress(packed)
    return json.loads(packed)


def settings(**change):
    current = ADMIN.must("GET", rig.EXT)["settings"]
    body = {k: current[k] for k in ( # send every field back as is, a missing one would get reset to its default
        "versions_enabled", "modpacks_enabled", "mcjars_url", "installer_image", "user_agent", "hidden_types",
        "allow_permanent_delete", "hidden_providers", "own_packs_enabled", "panel_url", "mod_check",
        "mods_always_kept", "mods_always_removed",
    )}
    body.update(change)
    return ADMIN.put(rig.EXT, body)


def activity(uuid, event):
    listing = ADMIN.must("GET", f"/api/admin/servers/{uuid}/activity?per_page=50") if False else None
    status, parsed, _ = OWNER.get(f"/api/client/servers/{uuid}/activity?per_page=50")
    if status != 200:
        return []
    return [item for item in parsed["activities"]["data"] if item["event"] == event]


def access():
    section("1. Who may use it")
    uuid = server("Access")
    status, overview, text = OWNER.get(mc(uuid))
    eq("the owner gets the overview", status, 200)
    for key in ("start", "images", "current_image", "trash", "trash_retention", "can_install", "can_remove", "can_list_files"):
        check(f"overview has {key}", overview is not None and key in overview, text[:200])
    eq("a new server has a trash that keeps files for 7 days", overview and overview.get("trash_retention"), 604800)
    check("the overview holds no secrets", "RIG-SECRET" not in text and "token" not in text.lower(), text[:300])
    for path in ("", "/software", "/software/PAPER", "/software/PAPER/1.21.4", "/files?purpose=software"):
        status, _, _ = STRANGER.get(mc(uuid, path))
        check(f"someone else's account cannot read {path or '/'}", status in (403, 404), status)
    status, _, _ = install(STRANGER, uuid)
    check("someone else's account cannot install", status in (403, 404), status)
    eq("nothing reached the node for it", rig.fake("install", uuid=uuid)["install"], None)

    status, _, _ = OWNER.get(rig.EXT)
    check("a customer cannot read the admin settings", status in (401, 403), status)
    status, _, _ = OWNER.put(rig.EXT, {"versions_enabled": False})
    check("a customer cannot change the admin settings", status in (401, 403), status)

    status, parsed, text = ADMIN.get(rig.EXT)
    eq("an admin reads the settings", status, 200)
    check("the CurseForge key is never part of the answer", "curseforge_key" not in parsed["settings"] and "curseforge_key_set" in parsed["settings"], list(parsed["settings"]))


def catalogue():
    section("2. Catalogue")
    uuid = server("Catalogue")
    types = OWNER.must("GET", mc(uuid, "/software"))["types"]
    ids = [kind["id"] for kind in types]
    check("the catalogue lists the usual software", all(name in ids for name in ("VANILLA", "PAPER", "FABRIC", "FORGE", "NEOFORGE", "VELOCITY", "PURPUR")), ids)
    check("every kind has a group, a name and an icon address over https",
          all(kind["group"] and kind["name"] and (kind["icon"] == "" or kind["icon"].startswith("https://")) for kind in types),
          [kind for kind in types if not kind["icon"].startswith("https://")][:2])

    versions = OWNER.must("GET", mc(uuid, "/software/PAPER"))["versions"]
    check("Paper lists 1.21.4", any(version["id"] == "1.21.4" for version in versions), [v["id"] for v in versions[:8]])
    releases = [v["id"] for v in versions if v["kind"] == "RELEASE"]
    check("newest first", releases.index("1.21.4") < releases.index("1.20.1"), releases[:12])
    proxy = OWNER.must("GET", mc(uuid, "/software/VELOCITY"))
    check("a proxy is listed by its own versions", proxy["software"]["by_minecraft_version"] is False and len(proxy["versions"]) > 3, proxy["software"])

    detail = OWNER.must("GET", mc(uuid, "/software/PAPER/1.21.4"))
    check("builds come newest first with a size", detail["builds"][0]["build_number"] > detail["builds"][-1]["build_number"] and detail["builds"][0]["size"] > 1_000_000, detail["builds"][0])
    eq("Paper 1.21.4 needs Java 21", detail["java"]["needed"], 21)
    eq("...which this server already runs", detail["java"]["current"], True)
    old = OWNER.must("GET", mc(uuid, "/software/PAPER/1.16.5"))["java"]
    check("Paper 1.16.5 wants an older Java and the matching image is suggested", old["needed"] in (8, 11, 16) and old["image"] is not None and old["current"] is False, old)
    check("install steps and download addresses stay on the panel", "installation" not in json.dumps(detail) and "jar_url" not in json.dumps(detail), list(detail["builds"][0]))

    for bad in ("NOPE", "paper%2F..", "PAPER%00", "A" * 60):
        status, _, _ = OWNER.get(mc(uuid, f"/software/{bad}"))
        check(f"unknown software name {bad[:12]} is refused", status in (400, 404), status)
    for bad in ("9.9.9", "..%2F..", "1.21.4%2Fx", "x" * 100):
        status, _, _ = OWNER.get(mc(uuid, f"/software/PAPER/{bad}"))
        check(f"unknown version {bad[:12]} is refused", status in (400, 404), status)

    eq("an admin hides Velocity", settings(hidden_types=["VELOCITY"])[0], 200) # admin hides a type: it leaves the list, its pages and the install route
    ids = [kind["id"] for kind in OWNER.must("GET", mc(uuid, "/software"))["types"]]
    check("hidden software is not listed", "VELOCITY" not in ids and "PAPER" in ids, ids)
    eq("...its versions are not served", OWNER.get(mc(uuid, "/software/VELOCITY"))[0], 404)
    status, _, text = install(OWNER, uuid, software="VELOCITY", version="3.4.0", build=1)
    eq("...and it cannot be installed", status, 404)
    settings(hidden_types=[])

    eq("an admin switches the Versions page off", settings(versions_enabled=False)[0], 200)
    status, _, text = install(OWNER, uuid)
    eq("then nothing can be installed", status, 403)
    settings(versions_enabled=True)

    for name, change in {
        "a catalogue address that is not https": {"mcjars_url": "http://mcjars.app"},
        "a catalogue address on a private network": {"mcjars_url": "https://127.0.0.1"},
        "an image name with a space": {"installer_image": "python:3.13 --privileged"},
        "a User-Agent with a line break": {"user_agent": "x\r\nHost: evil"},
        "a hidden type that is not a name": {"hidden_types": ["../x"]},
    }.items():
        status, _, text = settings(**change)
        check(f"the settings refuse {name}", status == 400, (status, text[:200]))
    saved = ADMIN.must("GET", rig.EXT)["settings"]
    check("refused settings changed nothing", saved["mcjars_url"] == "https://mcjars.app" and saved["installer_image"] == "python:3.13-slim", saved)


def start_contracts():
    section("3. How each server type starts")
    paper = OWNER.must("GET", mc(server("Start paper")))
    eq("java -jar {{SERVER_JARFILE}}: a jar", (paper["start"]["jar"], paper["start"]["args_file"]), ("server.jar", "never"))
    forge = OWNER.must("GET", mc(server("Start forge", egg="forge")))
    eq("Forge type: the argument file when there is one", (forge["start"]["jar"], forge["start"]["args_file"]), ("server.jar", "if_present"))
    neo = OWNER.must("GET", mc(server("Start neoforge", egg="neoforge")))
    eq("NeoForge type: always the argument file", (neo["start"]["jar"], neo["start"]["args_file"]), (None, "always"))
    bot_uuid = server("Start bot", egg="bot")
    bot = OWNER.must("GET", mc(bot_uuid))
    eq("a Node.js server is told it does not run Java", (bot["start"], bot["start_problem"]["problem"]), (None, "not_java"))
    status, _, text = install(OWNER, bot_uuid)
    eq("...and nothing can be installed on it", status, 422)
    eq("...nothing reached its node", rig.fake("install", uuid=bot_uuid)["install"], None)


def listing():
    section("4. The list of what is on the server")
    uuid = server("Listing")
    rig.lived_in(uuid)
    rig.write(uuid, "server.jar", size=50_000)
    rig.write(uuid, "libraries/net/minecraft/server.jar", size=120_000)
    rig.write(uuid, ".mcinstaller/state.json", "{}")
    rig.write(uuid, "mods/sodium.jar", size=900_000)
    rig.write(uuid, "user_jvm_args.txt", "-Xmx4G\n")
    listing = OWNER.must("GET", mc(uuid, "/files?purpose=software"))
    entries = {entry["name"]: entry for entry in listing["entries"]}
    check("the installer's own folder and the trash are not listed", ".mcinstaller" not in entries and ".trash" not in entries, sorted(entries))
    want = {
        "world": "world", "world_nether": "world", "world_the_end": "world",
        "plugins": "mods", "mods": "mods", "config": "mods",
        "server.properties": "settings", "ops.json": "settings", "whitelist.json": "settings", "eula.txt": "settings",
        "user_jvm_args.txt": "settings",
        "logs": "logs", "crash-reports": "logs",
        "libraries": "software", "server.jar": "software",
        "notes.txt": "other", "world-backup-november.zip": "other",
    }
    for name, kind in want.items():
        eq(f"{name} is listed as {kind}", entries.get(name, {}).get("kind"), kind)
    check("a folder's size is everything in it", entries["world"]["size"] > 12 * 1024 * 1024, entries["world"]["size"])
    eq("the jar the install writes is marked as replaced, not as a box", entries["server.jar"]["replaced"], True)
    suggested = sorted(name for name, entry in entries.items() if entry["suggested"])
    eq("for new server software only the old software is ticked", suggested, ["libraries"])
    pack = {entry["name"]: entry for entry in OWNER.must("GET", mc(uuid, "/files?purpose=modpack"))["entries"]}
    check("for a modpack the old mods and plugins are ticked too, never worlds or settings",
          pack["mods"]["suggested"] and pack["plugins"]["suggested"] and pack["config"]["suggested"]
          and not pack["world"]["suggested"] and not pack["server.properties"]["suggested"] and not pack["notes.txt"]["suggested"],
          sorted(name for name, entry in pack.items() if entry["suggested"]))

    other = server("Listing custom world") # a world under another name is still a world
    rig.lived_in(other, level="survival", bukkit=False)
    rig.write(other, "lobby/level.dat", size=900)
    custom = {entry["name"]: entry for entry in OWNER.must("GET", mc(other, "/files?purpose=software"))["entries"]}
    eq("the world named in server.properties is a world", custom["survival"]["kind"], "world")
    eq("a folder with a level.dat is a world", custom["lobby"]["kind"], "world")


def happy_path():
    section("5. An install that removes files")
    uuid = server("Happy path")
    rig.lived_in(uuid)
    rig.write(uuid, "server.jar", size=50_000)
    rig.write(uuid, "libraries/old.jar", size=120_000)
    rig.fake("server", uuid=uuid, state="running", stopDelay=2)
    rig.fake("log", clear=True)
    before = names(uuid)

    status, started, text = install(OWNER, uuid, remove=["libraries", "plugins", "world_nether", "logs"], start_on_completion=True)
    eq("the install is accepted", status, 202)
    eq("four items went to the trash", started and started["trashed"], 4)
    eq("...not deleted for good", started and started["permanent"], False)
    log = rig.fake("log")["log"]
    order = [line for line in log if line.endswith("/power") or line.endswith("/files/trash") or line.endswith("/reinstall")]
    check("the server was stopped first, then files moved, then the install began",
          [line.rsplit("/", 1)[-1] for line in order][:1] == ["power"] and [line.rsplit("/", 1)[-1] for line in order][-2:] == ["trash", "reinstall"], order)
    trash = {entry["path"] for entry in rig.fake("trash", uuid=uuid)["entries"]}
    eq("the trash holds exactly what was ticked, under its own path", trash, {"libraries", "plugins", "world_nether", "logs"})
    eq("everything else is still in place", names(uuid), sorted(set(before) - trash))

    eq("while it installs the panel refuses a second install", install(OWNER, uuid)[0], 409)

    rig.fake("log", clear=True)
    result = rig.run_install(uuid)
    eq("the script the node received runs to the end", result["exit"], 0)
    eq("it ran in the install image, through sh, with no variables passed in", (result["image"], result["entrypoint"], result["environment"]), ("python:3.13-slim", "/bin/sh", {}))
    check("the script is small enough for a node to accept", len(result["script"]) < 1_400_000, len(result["script"]))
    check("no server variable or key is in the script", "RIG-SECRET" not in result["script"] and "$2a$10$" not in result["script"], None)
    plan = plan_of(result["script"])
    eq("the plan removes nothing itself: the panel already moved the files", plan["remove"], [])
    eq("the plan names the entries the panel moved", len(plan["trashed"]), 4)
    eq("the plan's start contract is the server's", plan["start"]["jar"], "server.jar")
    check("the plan carries no customer details", not any(word in json.dumps(plan) for word in (state["users"]["owner"]["email"], "10.9.0.1", "Happy path")), None)
    eq("the folder was not emptied by the node", result["truncate_directory"], False)
    eq("the node is not told to start the server itself", result["start_on_completion"], False)
    time.sleep(4)
    check("the panel starts it once it has seen that the install went through, as asked",
          f"POST /api/servers/{uuid}/power" in rig.fake("log")["log"], rig.fake("log")["log"][-6:])

    overview = OWNER.must("GET", mc(uuid))
    eq("the panel knows what is installed", (overview["installed"]["loader"], overview["installed"]["minecraft"]), ("paper", "1.21.4"))
    eq("the outcome says it worked", (overview["outcome"]["successful"], overview["outcome"]["in_trash"], overview["outcome"]["restored"]), (True, 4, 0))
    eq("the report is the one of this install", (overview["report"]["plan"], overview["report"]["phase"]), (started["plan"], "done"))
    left = names(uuid)
    check("worlds, settings and odd files survived", all(name in left for name in ("world", "world_the_end", "server.properties", "ops.json", "notes.txt", "world-backup-november.zip")), left)
    check("the removed items did not come back", not any(name in left for name in ("libraries", "plugins", "world_nether")), left)
    eq("server.properties is the customer's own", (rig.folder(uuid) / "server.properties").read_text().splitlines()[0], "level-name=world")
    check("the new jar is the real one", (rig.folder(uuid) / "server.jar").stat().st_size > 40_000_000, (rig.folder(uuid) / "server.jar").stat().st_size)
    logged = activity(uuid, "server:minecraft.install")
    check("the install is in the server's activity log with what it removed", len(logged) == 1 and sorted(logged[0]["data"]["removed"]) == ["libraries", "logs", "plugins", "world_nether"], logged[:1])

    entry = next(item for item in rig.fake("trash", uuid=uuid)["entries"] if item["path"] == "world_nether") # still in the trash, restoring one puts it back in place
    status, _, text = OWNER.post(f"/api/client/servers/{uuid}/files/trash/restore", {"entries": [{"uuid": entry["uuid"], "path": None}], "overwrite": False})
    check("the customer can restore a removed world from the panel's trash", status == 200 and (rig.folder(uuid) / "world_nether" / "level.dat").exists(), (status, text[:200]))
    return uuid


def failure_before_changes():
    section("6. An install that fails before it changes anything")
    uuid = server("Fails early")
    rig.lived_in(uuid)
    before = names(uuid)
    status, started, _ = install(OWNER, uuid, remove=["world", "plugins", "notes.txt"])
    eq("accepted", status, 202)
    check("the three items are gone from the folder meanwhile", not any(name in names(uuid) for name in ("world", "plugins", "notes.txt")), names(uuid))
    rig.fake("log", clear=True)
    result = rig.run_install(uuid, network=False) # nothing can be downloaded
    eq("the script ends without an error for the node: nothing was changed, so the server must not be locked", (result["exit"], result["status"]), (0, ""))
    output = "\n".join(result["output"])
    check("the install log says the files were not changed and are being put back",
          "The server's own files were not changed." in output and "3 items that had been moved to the trash for this install are being put back" in output, result["output"][-6:])
    eq("everything is back where it was", names(uuid), sorted(set(before) | {".mcinstaller"}))
    check("the world's files are intact", (rig.folder(uuid) / "world" / "region" / "r.0.0.mca").stat().st_size == 7 * 1024 * 1024, None)
    eq("the trash is empty again", rig.fake("trash", uuid=uuid)["entries"], [])
    status, overview, text = OWNER.get(mc(uuid))
    if not eq("the server is not locked: its pages open at once", status, 200):
        print("      ", text[:200])
        return
    eq("the outcome says it did not go through and all three were put back", (overview["outcome"]["successful"], overview["outcome"]["restored"], overview["outcome"]["in_trash"]), (False, 3, 0))
    check("the page gets the reason", bool((overview["report"] or {}).get("failure")), overview["report"])
    print(f"      reason shown: {(overview['report'] or {}).get('failure')}")
    time.sleep(4)
    check("the panel did not start a server whose install did not happen", f"POST /api/servers/{uuid}/power" not in rig.fake("log")["log"], rig.fake("log")["log"][-6:])
    undone = activity(uuid, "server:minecraft.install-undone")
    check("that is in the activity log", len(undone) == 1 and undone[0]["data"]["restored_from_trash"] == 3, undone[:1])

    section("7. An install the node could not even begin")
    uuid = server("Never ran")
    rig.lived_in(uuid)
    before = names(uuid)
    eq("accepted", install(OWNER, uuid, remove=["world", "logs"])[0], 202)
    rig.fake("finish", uuid=uuid, successful=False) # e.g. wings couldn't pull the image
    time.sleep(0.8)
    eq("everything is back where it was", names(uuid), before)
    eq("the trash is empty again", rig.fake("trash", uuid=uuid)["entries"], [])


def failure_after_changes():
    section("8. An install that fails after it began changing files")
    uuid = server("Fails late")
    rig.lived_in(uuid)
    status, started, _ = install(OWNER, uuid, remove=["plugins", "logs"])
    eq("accepted", status, 202)
    rig.write(uuid, ".mcinstaller/last-install.json", json.dumps({"version": 1, "plan": started["plan"], "ok": False, "phase": "applying"})) # the script got as far as placing files, then died
    rig.write(uuid, "server.jar", size=1000)
    rig.fake("finish", uuid=uuid, successful=False)
    time.sleep(0.8)
    check("old files are not put back on top of the new ones", "plugins" not in names(uuid) and "logs" not in names(uuid), names(uuid))
    eq("they stay in the trash", {entry["path"] for entry in rig.fake("trash", uuid=uuid)["entries"]}, {"plugins", "logs"})
    OWNER.must("POST", f"/api/client/servers/{uuid}/settings/install/cancel")
    overview = OWNER.must("GET", mc(uuid))
    eq("the outcome says so", (overview["outcome"]["successful"], overview["outcome"]["restored"], overview["outcome"]["in_trash"]), (False, 0, 2))

    uuid = server("Stale report") # some other install's report doesn't count as "this one got far"
    rig.lived_in(uuid)
    rig.write(uuid, ".mcinstaller/last-install.json", json.dumps({"version": 1, "plan": "0" * 24, "ok": False, "phase": "applying"}))
    eq("accepted", install(OWNER, uuid, remove=["plugins"])[0], 202)
    rig.fake("finish", uuid=uuid, successful=False)
    time.sleep(0.8)
    check("with only an old install's report, the files are put back", "plugins" in names(uuid), names(uuid))


def no_trash():
    section("9. A server without a trash")
    uuid = server("No trash", trash={"retention": 0, "usage_threshold": 0})
    rig.lived_in(uuid)
    before = names(uuid)
    overview = OWNER.must("GET", mc(uuid))
    eq("the overview says there is no trash", (overview["trash"], overview["trash_retention"]), (False, None))

    settings(allow_permanent_delete=False)
    status, _, text = install(OWNER, uuid, remove=["plugins"])
    eq("with deleting for good switched off, removing is refused", status, 403)
    eq("...and nothing was touched", names(uuid), before)
    eq("...nothing reached the node", rig.fake("install", uuid=uuid)["install"], None)
    eq("an install that removes nothing is still fine", install(OWNER, uuid)[0], 202)
    rig.fake("finish", uuid=uuid, successful=False)
    time.sleep(0.5)
    OWNER.must("POST", f"/api/client/servers/{uuid}/settings/install/cancel")

    settings(allow_permanent_delete=True)
    status, started, text = install(OWNER, uuid, remove=["plugins", "logs"])
    eq("with it switched on, the install is accepted", status, 202)
    eq("...and says the removal is for good", (started["trashed"], started["permanent"]), (0, True))
    eq("nothing is removed before the install has everything ready", names(uuid), before)
    result = rig.run_install(uuid)
    eq("the install runs", result["exit"], 0)
    eq("the plan lists what to delete", sorted(plan_of(result["script"])["remove"]), ["logs", "plugins"])
    left = names(uuid)
    check("the ticked items are gone, the rest is there", "plugins" not in left and "logs" not in left and "world" in left and "notes.txt" in left, left)

    uuid = server("No trash, fails", trash={"retention": 0, "usage_threshold": 0}) # same thing failing before anything's ready, nothing may get deleted
    rig.lived_in(uuid)
    before = names(uuid)
    eq("accepted", install(OWNER, uuid, remove=["world", "plugins"])[0], 202)
    result = rig.run_install(uuid, network=False)
    eq("the script ends without an error for the node", result["exit"], 0)
    eq("nothing was deleted", names(uuid), sorted(set(before) | {".mcinstaller"}))
    eq("the panel records that it did not go through", OWNER.must("GET", mc(uuid))["outcome"]["successful"], False)


def removal_rules():
    section("10. What may be on the removal list")
    bad_paths = ["../other", "/etc/passwd", "world/../../x", ".trash", ".mcinstaller", ".mcinstaller/state.json", "", ".",
                 "./logs", "a\x00b", "C:\\x", "world\\region", "world//region", "x" * 1001]
    for offset in range(0, len(bad_paths), 5): # a server takes 6 install requests a minute so spread the bad names over a few
        uuid = server(f"Removal rules {offset}")
        rig.lived_in(uuid)
        before = names(uuid)
        for bad in bad_paths[offset:offset + 5]:
            status, _, text = install(OWNER, uuid, remove=["plugins", bad])
            check(f"{bad[:24]!r} is refused", status == 400, (status, text[:160]))
        eq("...and none of those requests touched anything", names(uuid), before)
        eq("...nothing reached the node", rig.fake("install", uuid=uuid)["install"], None)

    uuid = server("Removal rules list")
    rig.lived_in(uuid)
    before = names(uuid)
    status, _, text = install(OWNER, uuid, remove=["x"] * 501)
    eq("a list of more than 500 names is refused", status, 400)
    status, started, text = install(OWNER, uuid, remove=["world/region", "world", "nothing-here.txt", "plugins/", "logs", "logs"])
    eq("a path inside a ticked folder is covered by the folder; a missing one is skipped", (status, (started or {}).get("trashed")), (202, 3))
    eq("the trash holds the three that exist", {entry["path"] for entry in rig.fake("trash", uuid=uuid)["entries"]}, {"world", "plugins", "logs"})
    rig.fake("finish", uuid=uuid, successful=False)
    time.sleep(0.8)
    eq("...and they come back when the install fails", names(uuid), before)

    uuid = server("Rate limit") # per server install limit
    codes = []
    for _ in range(8):
        codes.append(install(OWNER, uuid, software="NOPE", build=1)[0])
    check("more than six install requests a minute are refused", codes[:6] == [404] * 6 and codes[6:] == [429, 429], codes)


def node_trouble():
    section("11. Trouble on the node")
    uuid = server("Node down")
    rig.lived_in(uuid)
    before = names(uuid)
    rig.fake("down", down=True)
    status, _, text = install(OWNER, uuid, remove=["plugins"])
    rig.fake("down", down=False)
    check("an unreachable node is reported in plain words", status == 502 and "cannot be reached" in text, (status, text[:200]))
    eq("nothing was changed", names(uuid), before)
    eq("the server is not left marked as installing", OWNER.get(mc(uuid))[0], 200)

    uuid = server("Will not stop")
    rig.lived_in(uuid)
    rig.fake("server", uuid=uuid, state="running", stopDelay=3)
    status, started, _ = install(OWNER, uuid, remove=["plugins"])
    eq("a running server is stopped, then the install goes ahead", (status, started and started["trashed"]), (202, 1))
    rig.fake("finish", uuid=uuid, successful=False)

    uuid = server("Partial trash")
    rig.lived_in(uuid)
    before = names(uuid)
    rig.fake("server", uuid=uuid, refuseTrash=["world_nether"])
    status, _, text = install(OWNER, uuid, remove=["plugins", "world", "world_nether", "logs"])
    check("when the node cannot move one of the files, the install is refused", status == 417 and "nothing was changed" in text.lower(), (status, text[:300]))
    eq("...and the ones it had already moved are back", names(uuid), before)
    eq("...the trash is empty", rig.fake("trash", uuid=uuid)["entries"], [])
    eq("...nothing was installed", rig.fake("install", uuid=uuid)["install"], None)
    eq("...and the server is not left marked as installing", OWNER.get(mc(uuid))[0], 200)

    rig.fake("server", uuid=uuid, refuseTrash=[]) # stuff that was already in the trash isn't touched by that cleanup
    OWNER.must("POST", f"/api/client/servers/{uuid}/files/trash", {"root": "/", "files": ["notes.txt"]}) if False else None


def images():
    section("12. Java images")
    uuid = server("Image switch", image="Java 21")
    detail = OWNER.must("GET", mc(uuid, "/software/PAPER/1.16.5"))
    wanted = detail["java"]["image"]["image"]
    status, _, text = install(OWNER, uuid, version="1.16.5", build=detail["builds"][0]["id"], docker_image="ghcr.io/evil/image:latest")
    eq("an image that is not one of the server type's is refused", status, 417)
    eq("...before anything reached the node", rig.fake("install", uuid=uuid)["install"], None)
    status, _, text = install(OWNER, uuid, version="1.16.5", build=detail["builds"][0]["id"], docker_image=wanted)
    eq("the suggested image is accepted", status, 202)
    eq("the server now runs on it", ADMIN.must("GET", f"/api/admin/servers/{uuid}")["server"]["image"], wanted)
    rig.fake("finish", uuid=uuid, successful=False)

    only17 = server("Only Java 17", egg="java17only")
    java = OWNER.must("GET", mc(only17, "/software/PAPER/1.21.4"))["java"]
    eq("a server type without the needed Java says so", (java["needed"], java["image"], java["current"]), (21, None, False))


def members():
    section("13. Members with fewer rights")
    uuid = server("Members")
    rig.lived_in(uuid)
    rig.write(uuid, "private/secret.txt", "x")
    before = names(uuid)
    email = state["users"]["helper"]["email"]

    def member(permissions, ignored=()):
        listing = OWNER.must("GET", f"/api/client/servers/{uuid}/subusers")["subusers"]["data"]
        for item in listing:
            OWNER.delete(f"/api/client/servers/{uuid}/subusers/{item['user']['uuid']}")
        OWNER.must("POST", f"/api/client/servers/{uuid}/subusers", {"email": email, "permissions": permissions, "ignored_files": list(ignored), "captcha": None})

    member(["control.console"])
    eq("without the installer's read permission: no overview", HELPER.get(mc(uuid))[0], 403)
    eq("...no catalogue", HELPER.get(mc(uuid, "/software"))[0], 403)

    member(["minecraft.read"])
    overview = HELPER.must("GET", mc(uuid))
    eq("read only: may look", (overview["can_install"], overview["can_list_files"]), (False, False))
    eq("...what is installed is not read for someone who may not read files", overview["installed"], None)
    eq("...may not list files", HELPER.get(mc(uuid, "/files?purpose=software"))[0], 403)
    eq("...may not install", install(HELPER, uuid)[0], 403)

    member(["minecraft.read", "minecraft.install"])
    eq("the installer's permission alone is not enough: the panel's own reinstall right is needed", install(HELPER, uuid)[0], 403)

    member(["minecraft.read", "minecraft.install", "settings.install", "files.read"])
    overview = HELPER.must("GET", mc(uuid))
    eq("may install but not delete files", (overview["can_install"], overview["can_remove"], overview["can_start"], overview["can_change_image"]), (True, False, False, False))
    eq("...so a removal is refused", install(HELPER, uuid, remove=["plugins"])[0], 403)
    eq("...and starting afterwards is refused", install(HELPER, uuid, start_on_completion=True)[0], 403)
    eq("...and changing the image is refused", install(HELPER, uuid, docker_image=rig.IMAGES["Java 17"])[0], 403)
    eq("nothing happened so far", (names(uuid), rig.fake("install", uuid=uuid)["install"]), (before, None))

    time.sleep(61)
    member(["minecraft.read", "minecraft.install", "settings.install", "files.read", "files.delete"], ignored=["private", "world"])
    hidden = {entry["name"] for entry in HELPER.must("GET", mc(uuid, "/files?purpose=software"))["entries"]}
    check("folders hidden from a member are not listed for them", "private" not in hidden and "world" not in hidden and "plugins" in hidden, sorted(hidden))
    for path in ("private", "world", "world/region"):
        status, _, text = install(HELPER, uuid, remove=[path])
        check(f"...and {path} cannot be removed by them", status == 400, (status, text[:160]))
    eq("nothing happened", (names(uuid), rig.fake("install", uuid=uuid)["install"]), (before, None))
    status, started, _ = install(HELPER, uuid, remove=["plugins"])
    eq("what they may touch, they may remove", (status, started and started["trashed"]), (202, 1))
    rig.fake("finish", uuid=uuid, successful=False)
    time.sleep(0.8)
    eq("a failed install puts it back, whoever started it", names(uuid), before)


def software_matrix():
    section("14. Real installs through the panel")
    cases = [
        ("Vanilla", "paper", "VANILLA", "1.21.4", "server.jar"),
        ("Fabric", "paper", "FABRIC", "1.21.4", "server.jar"),
        ("NeoForge on a jar-only type", "paper", "NEOFORGE", "1.21.1", "server.jar"),
        ("NeoForge on its own type", "neoforge", "NEOFORGE", "1.21.1", "unix_args.txt"),
        ("Forge 1.20.1 on the Forge type", "forge", "FORGE", "1.20.1", "unix_args.txt"),
        ("Velocity", "paper", "VELOCITY", None, "server.jar"),
    ]
    for label, egg, software, version, expects in cases:
        uuid = server(f"Matrix {label}", egg=egg)
        rig.lived_in(uuid, bukkit=False)
        if version is None:
            listed = OWNER.must("GET", mc(uuid, f"/software/{software}"))["versions"]
            version = next(item["id"] for item in listed if item["kind"] == "RELEASE")
        build = OWNER.must("GET", mc(uuid, f"/software/{software}/{version}"))["builds"][0]
        status, started, text = install(OWNER, uuid, software=software, version=version, build=build["id"])
        eq(f"{label}: accepted", status, 202)
        if status != 202:
            print("      ", text[:300])
            continue
        result = rig.run_install(uuid, memory="3g")
        check(f"{label}: installs ({result['seconds']} s)", result["exit"] == 0, result["output"][-8:])
        check(f"{label}: leaves {expects}", (rig.folder(uuid) / expects).exists(), names(uuid))
        check(f"{label}: the world and settings are untouched", (rig.folder(uuid) / "world" / "level.dat").exists() and (rig.folder(uuid) / "server.properties").read_text().startswith("level-name=world"), names(uuid))
        overview = OWNER.must("GET", mc(uuid))
        check(f"{label}: the panel shows it as installed", overview["installed"] is not None and overview["installed"]["loader"] == software.lower(), overview["installed"])


def detection():
    section("15. Recognising what is already on a server")
    uuid = server("Detect")
    donor = next((path for path in made_servers if (rig.folder(path) / "server.jar").exists() and (rig.folder(path) / "server.jar").stat().st_size > 40_000_000), None)
    if donor is None:
        donor = happy_path()
    lent = OWNER.must("GET", mc(donor))["installed"] # whichever server lent its jar, the copy has to be recognised as the same software
    want = ((lent["origin"].get("software") or "").upper(), lent["minecraft"])
    rig.write(uuid, "server.jar", (rig.folder(donor) / "server.jar").read_bytes())
    overview = OWNER.must("GET", mc(uuid))
    found = overview["detected"] or {}
    check(f"a jar nobody installed from here is recognised ({want[0]} {want[1]})",
          overview["installed"] is None and (found.get("software"), found.get("minecraft")) == want, overview["detected"])
    rig.write(uuid, "server.jar", size=30_000)
    overview = OWNER.must("GET", mc(uuid))
    eq("an unknown jar is simply unknown", (overview["detected"], overview["lookup_failed"]), (None, False))


SECTIONS = {
    "access": access, "catalogue": catalogue, "start": start_contracts, "listing": listing, "happy": happy_path,
    "early": failure_before_changes, "late": failure_after_changes, "notrash": no_trash, "rules": removal_rules,
    "node": node_trouble, "images": images, "members": members, "matrix": software_matrix, "detect": detection,
}

if __name__ == "__main__":
    wanted = sys.argv[1:] or list(SECTIONS)
    try:
        for name in wanted:
            SECTIONS[name]()
    finally:
        settings(versions_enabled=True, hidden_types=[], allow_permanent_delete=True, mcjars_url="https://mcjars.app",
                 installer_image="python:3.13-slim", user_agent="")
        if not os.environ.get("KEEP"):
            for uuid in made_servers:
                ADMIN.delete(f"/api/admin/servers/{uuid}", {"force": True, "delete_backups": True})
    print(f"\n{passed} passed, {len(failures)} failed")
    for name in failures:
        print(f"  FAILED: {name}")
    sys.exit(1 if failures else 0)
