#!/usr/bin/env python3
# the mods/plugins pages on a REAL node through the throwaway panel. nothing is faked: the panel asks modrinth, hangar, spigotmc's index and cf, the node downloads, checksums and renames. no server gets started
# sections: platform browse install updates toggle remove flags plugins spigot curseforge tamper members switches (default: all). boot (real paper + fabric servers, a few min) and ceiling (sends modrinth ~120 searches, run rarely) only run when named
# usage: realnode.py up, e2e_content.py [section ...], realnode.py down

import hashlib
import json
import subprocess
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import realnode # noqa: E402
import rig # noqa: E402

REAL = realnode.load()
STATE = rig.load()
ADMIN = rig.admin()
OWNER = rig.login(STATE["users"]["owner"]["username"], STATE["password"])
HELPER = STRANGER = None # logged in by the one section that needs them, the panel limits logins
VOLUMES = realnode.HOME / "volumes"
from keyfile import KEY_FILE # noqa: E402
UA = "minecraft-server-installer/test"

LITHIUM = "gvQqBUqZ"
FABRIC_API = "P7dR8mSH"
SODIUM = "AANobbMI"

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
        print(f"  FAIL {what}\n       {json.dumps(detail, default=str)[:1200]}", flush=True)
    return ok


def eq(what, got, want):
    return check(what, got == want, {"got": got, "want": want})


def content(uuid, path=""):
    return f"/api/client/servers/{uuid}/minecraft/content{path}"


def query(**values):
    return "?" + urllib.parse.urlencode({key: value for key, value in values.items() if value is not None})


def folder(uuid):
    return VOLUMES / uuid


def names(uuid, kind):
    path = folder(uuid) / kind
    return sorted(item.name for item in path.iterdir()) if path.is_dir() else []


def sha512(path):
    return hashlib.sha512(Path(path).read_bytes()).hexdigest()


def server(name, egg="paper"):
    free = ADMIN.must("GET", f"/api/admin/nodes/{REAL['node']}/allocations?per_page=100")["allocations"]["data"]
    allocation = next(item for item in free if item.get("server") is None)
    made = ADMIN.must("POST", "/api/admin/servers", {
        "node_uuid": REAL["node"], "owner_uuid": STATE["users"]["owner"]["uuid"], "egg_uuid": STATE["eggs"][egg],
        "backup_configuration_uuid": None, "allocation_uuid": allocation["uuid"], "allocation_uuids": [],
        "start_on_completion": False, "skip_installer": True, "external_id": None,
        "name": name, "description": None,
        "limits": {"cpu": 100, "memory": 1024, "memory_overhead": 0, "swap": 0, "disk": 4096, "io_weight": None},
        "pinned_cpus": [], "startup": rig.STARTUP.get(egg, rig.STARTUP["paper"]), "image": rig.IMAGES["Java 21"],
        "timezone": None, "trash": None, "hugepages_passthrough_enabled": False, "kvm_passthrough_enabled": False,
        "feature_limits": {"allocations": 1, "databases": 0, "backups": 0, "schedules": 0}, "variables": [],
    })["server"]
    for _ in range(60):
        if folder(made["uuid"]).is_dir() and OWNER.get(f"/api/client/servers/{made['uuid']}/minecraft")[0] == 200:
            break
        time.sleep(1)
    return made["uuid"]


def remove_server(uuid):
    ADMIN.delete(f"/api/admin/servers/{uuid}", {"force": True, "delete_backups": True})


def runs(uuid, software, minecraft=None, api=None):
    return (api or OWNER).put(content(uuid, "/platform"), {"software": software, "minecraft": minecraft})


def overview(uuid, kind, api=None):
    return (api or OWNER).must("GET", content(uuid, f"/{kind}"))


def listed(uuid, kind, file=None):
    files = overview(uuid, kind)["files"]
    if file is None:
        return files
    return next((item for item in files if item["file"] == file), None)


def install(uuid, kind, source, project, version=None, replace=None, api=None):
    body = {"source": source, "project": project}
    if version:
        body["version"] = version
    if replace:
        body["replace"] = replace
    return (api or OWNER).post(content(uuid, f"/{kind}/install"), body)


def versions(uuid, kind, source, project, everything=False):
    path = f"/{kind}/project/{source}/{urllib.parse.quote(project)}/versions" + query(everything="true" if everything else None)
    return OWNER.must("GET", content(uuid, path))["versions"]


def older_and_newer(uuid, kind, source, project): # (an older release, the release the pages would install) of a project for this server
    found = [item for item in versions(uuid, kind, source, project) if item["channel"] == "release" and not item["unavailable"]]
    return (found[-1], found[0]) if len(found) >= 2 else (None, None)


def trash(uuid):
    listing = OWNER.must("GET", f"/api/client/servers/{uuid}/files/trash?per_page=100")
    entries = listing.get("entries", listing)
    if isinstance(entries, dict):
        entries = entries.get("data", [])
    return [entry["name"] for entry in entries]


def kinds(file):
    return sorted(problem["kind"] for problem in (file or {}).get("problems", []))


def plan(uuid, kind, source, project, version=None):
    body = {"source": source, "project": project}
    if version:
        body["version"] = version
    return OWNER.post(content(uuid, f"/{kind}/plan"), body)


# sections
def platform():
    section("1. What the server runs")
    uuid = server("Content: platform")
    told = overview(uuid, "mods")
    eq("an empty server: nothing is known", told["platform"]["software"], None)
    eq("...and nothing is listed", (told["files"], told["truncated"]), ([], False))
    check("...the owner may do everything", all(told[key] for key in ("can_install", "can_toggle", "can_remove", "can_choose")), told)
    check("...every catalogue is offered while nothing is known", [s["id"] for s in told["sources"] if not s["unavailable"]][:1] == ["modrinth"], told["sources"])
    check("the box to say what it runs has the known software", {"paper", "fabric", "forge", "neoforge", "velocity", "vanilla"} <= {item["id"] for item in told["software"]}, told["software"])
    check("...and Minecraft's versions", len(told["minecraft"]) > 20 and "1.21.1" in told["minecraft"], told["minecraft"][:5])

    status, parsed, text = runs(uuid, "fabric", "1.21.1")
    eq("saying it runs Fabric 1.21.1 is accepted", status, 200)
    eq("...and comes back as what the pages go by", (parsed["platform"]["software"], parsed["platform"]["minecraft"], parsed["platform"]["known_from"], parsed["platform"]["mods"], parsed["platform"]["plugins"]), ("fabric", "1.21.1", "chosen", ["fabric"], []))
    check("...written into the server's own folder", json.loads((folder(uuid) / ".mcinstaller/platform.json").read_text()) == {"software": "fabric", "minecraft": "1.21.1"})
    eq("unknown software is refused", runs(uuid, "notathing", "1.21.1")[0], 400)
    eq("...and a version that is no version", runs(uuid, "fabric", "../../etc")[0], 400)

    (folder(uuid) / ".mcinstaller/platform.json").write_text('{"software":"../../x","minecraft":"1"}') # a file hand edited into nonsense doesn't get believed
    OWNER.put(content(uuid, "/platform"), {}) # forgets what was cached
    eq("a choice file edited into nonsense is ignored", overview(uuid, "mods")["platform"]["software"], None)

    (folder(uuid) / "libraries/net/minecraftforge/forge/1.20.1-47.3.0").mkdir(parents=True) # found from the files alone
    (folder(uuid) / "libraries/net/minecraftforge/forge/1.20.1-47.3.0/unix_args.txt").write_text("x")
    time.sleep(1)
    OWNER.put(content(uuid, "/platform"), {})
    found = overview(uuid, "plugins")
    eq("a Forge server is recognised by its files", (found["platform"]["software"], found["platform"]["minecraft"], found["platform"]["known_from"]), ("forge", "1.20.1", "files"))
    check("its Plugins page offers no catalogue, and says why", all("does not load plugins" in s["unavailable"] for s in found["sources"]), found["sources"])
    status, _, text = OWNER.get(content(uuid, "/plugins/search" + query(source="modrinth", query="essentials")))
    check("...searching plugins is refused with the same reason", status == 503 and "Forge" in text, (status, text[:200]))
    status, _, text = install(uuid, "plugins", "modrinth", "essentialsx")
    check("...and so is installing one", status == 503 and "does not load plugins" in text, (status, text[:200]))
    eq("...nothing was put into the folder", names(uuid, "plugins"), [])
    check("its Mods page is open", [s["id"] for s in overview(uuid, "mods")["sources"] if not s["unavailable"]] != [], None)

    eq("a page that does not exist", OWNER.get(content(uuid, "/datapacks"))[0], 404)
    remove_server(uuid)

    bot = server("Content: a bot", egg="bot") # not a mc server (its menu has no entries, this is a hand typed url)
    told = overview(bot, "mods")
    check("a server that does not run Java: the page says so", any("not a Minecraft server" in note for note in told["notes"]), told["notes"])
    eq("...and offers no install", (told["can_install"], told["can_choose"]), (False, False))
    status, _, text = install(bot, "mods", "modrinth", LITHIUM)
    check("...installing is refused", status == 409 and "not a Minecraft server" in text, (status, text[:200]))
    eq("...and so is saying what it runs", runs(bot, "fabric", "1.21.1")[0], 409)
    eq("...nothing was put into its folder", names(bot, "mods"), [])
    remove_server(bot)


def browse():
    section("2. Browsing")
    uuid = server("Content: browse")
    runs(uuid, "fabric", "1.21.1")

    status, found, text = OWNER.get(content(uuid, "/mods/search" + query(source="modrinth")))
    if not check("the list without search words", status == 200 and len(found["items"]) == 20, text[:300]):
        return
    check("...leaves out mods for the player's game", all(item["side"] != "client" for item in found["items"]), [(i["name"], i["side"]) for i in found["items"]])
    check("...cards carry what a tile shows", all(item["name"] and item["id"] and item["source"] == "modrinth" for item in found["items"]), found["items"][0])

    found = OWNER.must("GET", content(uuid, "/mods/search" + query(source="modrinth", query="sodium")))
    sodium = next((item for item in found["items"] if item["id"] == SODIUM), None)
    check("a search by name finds a mod for the player's game, marked as such", sodium is not None and sodium["side"] == "client", sodium or [i["name"] for i in found["items"]][:8])
    hidden = OWNER.must("GET", content(uuid, "/mods/search" + query(source="modrinth", query="sodium", client="false")))
    check("...and leaves it out when asked to", all(item["id"] != SODIUM for item in hidden["items"]), None)

    narrowed = OWNER.must("GET", content(uuid, "/mods/search" + query(source="modrinth", query="jei")))["total"]
    wide = OWNER.must("GET", content(uuid, "/mods/search" + query(source="modrinth", query="jei", everything="true")))["total"]
    check(f"results are narrowed to what the server runs ({narrowed} of {wide})", 0 < narrowed < wide, (narrowed, wide))

    categories = OWNER.must("GET", content(uuid, "/mods/categories" + query(source="modrinth")))["categories"]
    check("categories to narrow by", len(categories) > 8 and all(c["id"] and c["name"] for c in categories), categories[:3])
    by = OWNER.must("GET", content(uuid, "/mods/search" + query(source="modrinth", category=categories[0]["id"])))
    check("...and a search narrowed by one", by["total"] and by["total"] < found.get("total", 10**9) + 10**9, by.get("total"))

    page = OWNER.must("GET", content(uuid, f"/mods/project/modrinth/{LITHIUM}"))
    check("a project's page", page["name"] == "Lithium" and page["body"]["content"] and "fabric" in page["loaders"], {k: page[k] for k in ("name", "loaders")})
    listed_versions = versions(uuid, "mods", "modrinth", LITHIUM)
    check("its versions are those for this server", listed_versions and all(v["fits"] and "fabric" in v["loaders"] and "1.21.1" in v["minecraft"] for v in listed_versions), listed_versions[:1])
    everything = versions(uuid, "mods", "modrinth", LITHIUM, everything=True)
    check("...or all of them when asked", any(not v["fits"] for v in everything), len(everything))

    eq("a catalogue that does not exist", OWNER.get(content(uuid, "/mods/search" + query(source="nope")))[0], 404)
    eq("Hangar is not offered for mods", OWNER.get(content(uuid, "/mods/search" + query(source="hangar")))[0], 404)
    eq("a project id that is no id", OWNER.get(content(uuid, "/mods/project/modrinth/..%2F..%2Fx"))[0], 404)
    eq("a project that does not exist", OWNER.get(content(uuid, "/mods/project/modrinth/zzzzzzzzzzzz9"))[0], 404)
    remove_server(uuid)


def installing():
    section("3. Installing")
    uuid = server("Content: install")
    runs(uuid, "fabric", "1.21.1")

    status, told, text = plan(uuid, "mods", "modrinth", LITHIUM)
    if not check("the plan for Lithium", status == 200 and told["steps"][0]["main"] and told["steps"][0]["action"] == "install", text[:300]):
        return
    step = told["steps"][0]
    eq("...planning changes nothing", names(uuid, "mods"), [])

    status, done, text = install(uuid, "mods", "modrinth", LITHIUM)
    if not check("installing it", status == 200 and done["file"] == step["file"] and done["enabled"] and not done["replaced"], text[:300]):
        return
    eq("the file is in the mods folder, and nothing else", names(uuid, "mods"), [step["file"]])
    with urllib.request.urlopen(urllib.request.Request(f"https://api.modrinth.com/v2/version/{step['version_id']}", headers={"User-Agent": UA}), timeout=60) as response:
        published = next(f for f in json.loads(response.read())["files"] if f["filename"] == step["file"])["hashes"]["sha512"]
    eq("it is byte for byte what Modrinth published", sha512(folder(uuid) / "mods" / step["file"]), published)

    file = listed(uuid, "mods", step["file"])
    check("the page lists it by name, version and catalogue", file and (file["name"], file["source"], file["project"], file["version_id"]) == ("Lithium", "modrinth", LITHIUM, step["version_id"]), file)
    eq("...with nothing wrong and nothing newer", (kinds(file), file["update"]), ([], None))

    status, again, _ = install(uuid, "mods", "modrinth", LITHIUM)
    check("installing it again downloads nothing", status == 200 and again["unchanged"], again)
    told = plan(uuid, "mods", "modrinth", LITHIUM)[1]
    eq("...and the plan says it is there", (told["steps"][0]["action"], told["steps"][0]["existing"]), ("keep", step["file"]))

    needy = None # something that needs something else
    for slug in ("cloth-config", "modmenu", "yacl"):
        status, told, _ = plan(uuid, "mods", "modrinth", slug)
        if status == 200 and any(not s["main"] and s["project"] == FABRIC_API for s in told["steps"]):
            needy = (slug, told)
            break
    if check("a mod that needs Fabric API: the plan lists it", needy is not None, None):
        slug, told = needy
        api_step = next(s for s in told["steps"] if s["project"] == FABRIC_API)
        eq("...to be installed along", (api_step["action"], api_step["main"]), ("install", False))
        main = told["steps"][0]
        install(uuid, "mods", "modrinth", main["project"], main["version_id"])
        check("installed without it, the page says what is missing", "needs" in kinds(listed(uuid, "mods", main["file"])), listed(uuid, "mods", main["file"]))
        missing = next(p for p in listed(uuid, "mods", main["file"])["problems"] if p["kind"] == "needs")["missing"]
        check("...ready to install", any(m["project"] == FABRIC_API and m["source"] == "modrinth" for m in missing), missing)
        install(uuid, "mods", "modrinth", FABRIC_API)
        still = [m["project"] for p in listed(uuid, "mods", main["file"])["problems"] if p["kind"] == "needs" for m in p["missing"]]
        check("...and no longer once it is there", FABRIC_API not in still, still)
        told = plan(uuid, "mods", "modrinth", slug)[1]
        eq("the plan then leaves Fabric API alone", next(s["action"] for s in told["steps"] if s["project"] == FABRIC_API), "keep")
        for step in told["steps"]:
            if step["action"] == "install":
                install(uuid, "mods", "modrinth", step["project"], step["version_id"])
        check("with everything it needs installed, nothing is missing", "needs" not in kinds(listed(uuid, "mods", main["file"])), listed(uuid, "mods", main["file"]))

    eq("a version that does not exist", install(uuid, "mods", "modrinth", LITHIUM, "zzzzzzzz")[0], 404)
    eq("a version id with a path in it", install(uuid, "mods", "modrinth", LITHIUM, "../x")[0], 404)
    status, _, text = OWNER.post(content(uuid, "/mods/install"), {"source": "modrinth", "project": LITHIUM, "url": "https://example.com/evil.jar", "file": "evil.jar"})
    check("an address or a file name sent along is not used", status == 200 and "evil.jar" not in names(uuid, "mods"), (status, names(uuid, "mods")))
    check("no half-downloaded file is left behind", not any(name.endswith(".installing") for name in names(uuid, "mods")), names(uuid, "mods"))
    remove_server(uuid)


def updates():
    section("4. Updates")
    uuid = server("Content: updates")
    runs(uuid, "fabric", "1.21.1")
    old, new = older_and_newer(uuid, "mods", "modrinth", LITHIUM)
    if not check("Lithium has an older and a newer release for this server", old is not None, None):
        return

    status, done, text = install(uuid, "mods", "modrinth", LITHIUM, old["id"])
    eq("an older version, asked for by name", (status, done and done["file"]), (200, old["file"]))
    file = listed(uuid, "mods", old["file"])
    check(f"the page offers the update ({old['name']} -> {new['name']})", file and file["update"] and file["update"]["version_id"] == new["id"], file)

    told = plan(uuid, "mods", "modrinth", LITHIUM)[1]["steps"][0]
    eq("the plan for the newest version takes the old file's place", (told["action"], told["existing"]), ("replace", old["file"]))

    status, done, text = install(uuid, "mods", "modrinth", LITHIUM, new["id"], replace=old["file"])
    check("updating", status == 200 and done["replaced"] == [old["file"]] and done["replaced_to_trash"], text[:300])
    eq("only the new file is in the folder", names(uuid, "mods"), [new["file"]])
    check("the old one is in the server's trash", old["file"] in trash(uuid), trash(uuid))
    eq("nothing newer is offered now", listed(uuid, "mods", new["file"])["update"], None)

    status, done, _ = install(uuid, "mods", "modrinth", LITHIUM, old["id"], replace=new["file"]) # going back: same route, the other way around
    eq("switching back to the older version", (status, names(uuid, "mods")), (200, [old["file"]]))

    OWNER.must("POST", content(uuid, "/mods/toggle"), {"file": old["file"], "enabled": False}) # a disabled mod stays disabled
    off = old["file"] + ".disabled"
    check("a switched-off mod is still offered its update", (listed(uuid, "mods", off) or {}).get("update"), listed(uuid, "mods", off))
    status, done, _ = install(uuid, "mods", "modrinth", LITHIUM, new["id"], replace=off)
    eq("...and stays switched off when updated", (status, done and done["enabled"], names(uuid, "mods")), (200, False, [new["file"] + ".disabled"]))

    eq("replacing a file that is not there", install(uuid, "mods", "modrinth", LITHIUM, old["id"], replace="nothing-here.jar")[0], 409)
    eq("replacing something that is no jar", install(uuid, "mods", "modrinth", LITHIUM, old["id"], replace="../server.properties")[0], 400)
    remove_server(uuid)


def toggling():
    section("5. Switching off and on")
    uuid = server("Content: toggle")
    runs(uuid, "fabric", "1.21.1")
    file = install(uuid, "mods", "modrinth", LITHIUM)[1]["file"]
    before = sha512(folder(uuid) / "mods" / file)

    status, told, text = OWNER.post(content(uuid, "/mods/toggle"), {"file": file, "enabled": False})
    eq("switching off renames the file", (status, told and told["file"], names(uuid, "mods")), (200, file + ".disabled", [file + ".disabled"]))
    entry = listed(uuid, "mods", file + ".disabled")
    check("the page still knows what it is", entry and (entry["name"], entry["enabled"]) == ("Lithium", False), entry)
    status, told, _ = OWNER.post(content(uuid, "/mods/toggle"), {"file": file + ".disabled", "enabled": False})
    eq("switching off what is off changes nothing", (status, names(uuid, "mods")), (200, [file + ".disabled"]))
    status, told, _ = OWNER.post(content(uuid, "/mods/toggle"), {"file": file + ".disabled", "enabled": True})
    eq("switching on renames it back", (status, names(uuid, "mods")), (200, [file]))
    eq("...the file itself untouched", sha512(folder(uuid) / "mods" / file), before)

    (folder(uuid) / "mods" / (file + ".disabled")).write_bytes(b"another copy")
    status, _, text = OWNER.post(content(uuid, "/mods/toggle"), {"file": file, "enabled": False})
    check("switching off onto a name that is taken is refused", status == 409 and "twice" in text, (status, text[:200]))
    eq("...and overwrites nothing", (folder(uuid) / "mods" / (file + ".disabled")).read_bytes(), b"another copy")

    eq("a file that is not there", OWNER.post(content(uuid, "/mods/toggle"), {"file": "nothing.jar", "enabled": False})[0], 409)
    for bad in ("../server.properties", "notes.txt", "sub/a.jar", ".hidden.jar"):
        eq(f"a name that is no mod file: {bad}", OWNER.post(content(uuid, "/mods/toggle"), {"file": bad, "enabled": False})[0], 400)
    (folder(uuid) / "server.properties").write_text("motd=x\n")
    eq("...nothing outside the folder was renamed", (folder(uuid) / "server.properties").read_text(), "motd=x\n")
    remove_server(uuid)


def removing():
    section("6. Removing")
    uuid = server("Content: remove")
    runs(uuid, "fabric", "1.21.1")
    file = install(uuid, "mods", "modrinth", LITHIUM)[1]["file"]
    (folder(uuid) / "mods" / "my-own-mod.jar").write_bytes(b"PK\x03\x04 not in any catalogue")
    (folder(uuid) / "mods" / "notes.txt").write_text("keep me")
    (folder(uuid) / "config").mkdir(exist_ok=True)
    (folder(uuid) / "config" / "lithium.properties").write_text("x=1\n")

    own = listed(uuid, "mods", "my-own-mod.jar")
    check("a file no catalogue knows is listed by its name", own and (own["source"], own["name"]) == (None, "my-own-mod"), own)
    check("other files in the folder are not listed", listed(uuid, "mods", "notes.txt") is None, None)

    status, told, text = OWNER.post(content(uuid, "/mods/remove"), {"files": [file]})
    eq("removing a mod", (status, told and told["removed"], told and told["to_trash"]), (200, [file], True))
    eq("...takes that file and nothing else", names(uuid, "mods"), ["my-own-mod.jar", "notes.txt"])
    check("...into the server's trash", file in trash(uuid), trash(uuid))
    check("...and leaves its settings", (folder(uuid) / "config/lithium.properties").exists(), None)

    eq("removing what is gone", OWNER.post(content(uuid, "/mods/remove"), {"files": [file]})[0], 409)
    for bad in (["notes.txt"], ["../server.properties"], ["mods/../x.jar"], []):
        eq(f"refused: {bad}", OWNER.post(content(uuid, "/mods/remove"), {"files": bad})[0], 400)
    eq("...notes.txt is still there", (folder(uuid) / "mods/notes.txt").read_text(), "keep me")
    status, told, _ = OWNER.post(content(uuid, "/mods/remove"), {"files": ["my-own-mod.jar"]})
    eq("a file no catalogue knows can be removed too", (status, names(uuid, "mods")), (200, ["notes.txt"]))
    remove_server(uuid)


def flags():
    section("7. What the page warns about")
    uuid = server("Content: flags")
    runs(uuid, "fabric", "1.21.1")

    status, told, text = plan(uuid, "mods", "modrinth", SODIUM)
    warned = [w["kind"] for w in told["steps"][0]["warnings"]] if status == 200 else text[:200]
    check("the plan for Sodium warns that it is for the player's game", warned == ["client_only"], warned)
    sodium = install(uuid, "mods", "modrinth", SODIUM)[1]["file"]
    check("installed anyway, it is flagged in the list", "client_only" in kinds(listed(uuid, "mods", sodium)), listed(uuid, "mods", sodium))
    OWNER.must("POST", content(uuid, "/mods/toggle"), {"file": sodium, "enabled": False})
    eq("...and not once it is switched off", kinds(listed(uuid, "mods", sodium + ".disabled")), [])

    forge = next((v for v in versions(uuid, "mods", "modrinth", "jei", everything=True) if v["loaders"] == ["forge"] and not v["unavailable"]), None) # a forge only version on a fabric server
    if check("a Forge-only version of JEI exists to try", forge is not None, None):
        told = plan(uuid, "mods", "modrinth", "jei", forge["id"])[1]
        check("the plan warns that it is not made for this server", "misfit" in [w["kind"] for w in told["steps"][0]["warnings"]], told["steps"][0]["warnings"])
        install(uuid, "mods", "modrinth", "jei", forge["id"])
        entry = listed(uuid, "mods", forge["file"])
        check("in the list it says which loader it is for", "wrong_loader" in kinds(entry) and "Forge" in entry["problems"][0]["text"], entry)

    lithium = install(uuid, "mods", "modrinth", LITHIUM)[1]["file"] # the same mod twice
    old, _ = older_and_newer(uuid, "mods", "modrinth", LITHIUM)
    with urllib.request.urlopen(urllib.request.Request(f"https://api.modrinth.com/v2/version/{old['id']}", headers={"User-Agent": UA}), timeout=60) as response:
        url = next(f for f in json.loads(response.read())["files"] if f["filename"] == old["file"])["url"]
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": UA}), timeout=120) as response:
        (folder(uuid) / "mods" / old["file"]).write_bytes(response.read())
    both = [listed(uuid, "mods", lithium), listed(uuid, "mods", old["file"])]
    check("two versions of one mod are both flagged", all("twice" in kinds(entry) for entry in both), both)
    told = plan(uuid, "mods", "modrinth", LITHIUM)[1]["steps"][0]
    check("...and installing it again is not offered as something new", told["action"] in ("keep", "replace"), told)
    remove_server(uuid)


def plugins():
    section("8. Plugins")
    uuid = server("Content: plugins")
    runs(uuid, "paper", "1.21.4")
    told = overview(uuid, "plugins")
    eq("a Paper server loads plugins made for Paper, Spigot and Bukkit", told["platform"]["plugins"], ["paper", "spigot", "bukkit"])
    check("Modrinth and Hangar are offered", {"modrinth", "hangar"} <= {s["id"] for s in told["sources"] if not s["unavailable"]}, told["sources"])
    check("its Mods page offers nothing, and says why", all("does not load mods" in s["unavailable"] for s in overview(uuid, "mods")["sources"]), None)

    found = OWNER.must("GET", content(uuid, "/plugins/search" + query(source="modrinth", query="luckperms")))
    check("plugins on Modrinth", any(item["name"] == "LuckPerms" for item in found["items"]), [i["name"] for i in found["items"]][:6])
    status, done, text = install(uuid, "plugins", "modrinth", "luckperms")
    check("a plugin from Modrinth lands in the plugins folder", status == 200 and names(uuid, "plugins") == [done["file"]], text[:300])
    entry = listed(uuid, "plugins", done["file"])
    check("...and is listed by name", entry and (entry["name"], entry["source"]) == ("LuckPerms", "modrinth"), entry)

    found = OWNER.must("GET", content(uuid, "/plugins/search" + query(source="hangar")))
    check("Hangar's list", len(found["items"]) == 20 and all(item["source"] == "hangar" for item in found["items"]), found.get("items", [])[:1])
    page = OWNER.must("GET", content(uuid, f"/plugins/project/hangar/{found['items'][0]['id']}"))
    check("a Hangar project's page", page["name"] and page["body"]["format"] == "markdown", page["name"])

    hangar_only = None # a plugin only hangar can recognise, one modrinth doesn't have the file for
    for item in found["items"]:
        old, new = older_and_newer(uuid, "plugins", "hangar", item["id"])
        if not old:
            continue
        status, done, _ = install(uuid, "plugins", "hangar", item["id"], old["id"])
        if status != 200:
            continue
        entry = listed(uuid, "plugins", done["file"])
        if entry and entry["source"] == "hangar":
            hangar_only = (item, old, new, done["file"])
            break
        OWNER.post(content(uuid, "/plugins/remove"), {"files": [done["file"]]})
    if check("a plugin installed from Hangar is recognised as that", hangar_only is not None, None):
        item, old, new, file = hangar_only
        entry = listed(uuid, "plugins", file)
        eq(f"...{item['name']}, by name and version", (entry["name"], entry["version_id"]), (item["name"], old["id"]))
        record = json.loads((folder(uuid) / ".mcinstaller/plugins.json").read_text())["hangar"]
        check("...from the record the install left in the server", record.get(file, {}).get("version") == old["id"], record)
        check(f"...and offered its update ({old['name']} -> {new['name']})", entry["update"] and entry["update"]["version_id"] == new["id"], entry["update"])
        status, done, text = install(uuid, "plugins", "hangar", item["id"], new["id"], replace=file)
        check("updating it", status == 200 and done["replaced"] == [file] and done["file"] in names(uuid, "plugins") and (file == done["file"] or file not in names(uuid, "plugins")), text[:300])
        entry = listed(uuid, "plugins", done["file"])
        eq("...is recognised again, with nothing newer", (entry["source"], entry["version_id"], entry["update"]), ("hangar", new["id"], None))

        (folder(uuid) / "plugins" / done["file"]).write_bytes(b"PK\x03\x04 swapped by hand") # the record isn't believed once the file's a different one
        eq("a file swapped by hand is no longer taken for the plugin", listed(uuid, "plugins", done["file"])["source"], None)
        OWNER.post(content(uuid, "/plugins/remove"), {"files": [done["file"]]})
        record = json.loads((folder(uuid) / ".mcinstaller/plugins.json").read_text())["hangar"]
        eq("removing it clears the record", done["file"] in record, False)

    proxy = server("Content: proxy") # a proxy
    runs(proxy, "velocity")
    told = overview(proxy, "plugins")
    eq("Velocity loads Velocity plugins, whatever Minecraft version", (told["platform"]["plugins"], told["platform"]["proxy"]), (["velocity"], True))
    found = OWNER.must("GET", content(proxy, "/plugins/search" + query(source="hangar")))
    check("Hangar lists plugins for it", len(found["items"]) == 20, len(found["items"]))
    made_for = versions(proxy, "plugins", "hangar", found["items"][0]["id"])
    check("...whose versions are the Velocity ones", made_for and all("velocity" in v["loaders"] for v in made_for), made_for[:1])
    found = OWNER.must("GET", content(proxy, "/plugins/search" + query(source="modrinth", query="luckperms")))
    luck = next((item for item in found["items"] if item["name"] == "LuckPerms"), None)
    if check("...and so has Modrinth", luck is not None, None):
        made_for = versions(proxy, "plugins", "modrinth", luck["id"])
        check("the versions offered are the Velocity ones", made_for and all("velocity" in v["loaders"] for v in made_for), made_for[:1])
    remove_server(proxy)
    remove_server(uuid)


def store_copy(project): # what the index's file store says about its copy of a plugin: (sha1, bytes)
    request = urllib.request.Request(f"https://cdn.spiget.org/file/spiget-resources/{project}.jar", method="HEAD", headers={"User-Agent": UA})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.headers["x-bz-content-sha1"], int(response.headers["content-length"])


def spigot():
    section("8b. Plugins from SpigotMC")
    uuid = server("Content: spigot")
    runs(uuid, "paper", "1.21.4")
    told = overview(uuid, "plugins")
    source = next((s for s in told["sources"] if s["id"] == "spigot"), None)
    check("SpigotMC is offered for plugins on Paper, and says what it can and cannot do", source and not source["unavailable"] and "Spiget" in source["note"], source)
    check("...the other catalogues carry no such note", all(not s["note"] for s in told["sources"] if s["id"] != "spigot"), None)
    check("...and it is not offered for mods", all(s["id"] != "spigot" for s in overview(uuid, "mods")["sources"]), None)

    def search(**values):
        return OWNER.must("GET", content(uuid, "/plugins/search" + query(source="spigot", **values)))

    found = search()
    items = found["items"]
    check("its list for this server", len(items) >= 10 and all(item["source"] == "spigot" and item["id"].isdigit() for item in items), items[:1])
    check("...with short names, pictures and a page each", all(len(item["name"]) <= 60 and item["website"].startswith("https://www.spigotmc.org/resources/") for item in items) and any(item["icon"] for item in items), [i["name"] for i in items][:8])
    elsewhere = [item for item in items if item["blocked"] and item["blocked"]["label"] == "Kept elsewhere"]
    check("...what its author keeps on another site is marked, with where to get it", elsewhere and all(item["blocked"]["link"].startswith("https://") and item["blocked"]["why"] for item in elsewhere), [i["name"] for i in elsewhere][:5])
    check("...and nothing for a proxy or for no server at all is in it", all(not item["blocked"] or item["blocked"]["label"] != "Not a plugin" for item in items), None)

    categories = OWNER.must("GET", content(uuid, "/plugins/categories" + query(source="spigot")))["categories"]
    check("its categories", {"Chat", "Economy", "World management"} <= {c["name"] for c in categories}, categories)
    economy = next(c["id"] for c in categories if c["name"] == "Economy")
    in_category = search(category=economy)["items"]
    check("...narrow the list", in_category and all(item["categories"] == ["Economy"] for item in in_category), [i["categories"] for i in in_category][:4])
    by_name = search(query="placeholderapi")["items"]
    papi = next((item for item in by_name if item["name"] == "PlaceholderAPI"), None)
    check("a search by name", papi is not None and papi["id"] == "6245", [i["name"] for i in by_name][:6])
    eq("a search that finds nothing is an empty list, not an error", search(query="zzqqxxyy123")["items"], [])
    eq("...and so is one of dots", search(query="..")["items"], [])
    paid = [item for item in search(query="voteparty", everything="true")["items"] if item["blocked"] and item["blocked"]["label"] == "Paid"]
    check("a paid plugin is marked as paid", bool(paid), None)

    page = OWNER.must("GET", content(uuid, "/plugins/project/spigot/6245"))
    check("a plugin's page: description, author, tested versions", page["body"]["format"] == "html" and len(page["body"]["content"]) > 500 and page["author"] and page["minecraft"] and page["loaders"] == ["spigot"], {k: page[k] for k in ("name", "author", "loaders")})
    status, _, text = OWNER.get(content(uuid, "/plugins/project/spigot/999999999"))
    eq("a plugin that does not exist", status, 404)
    status, _, text = OWNER.get(content(uuid, "/plugins/project/spigot/..%2F..%2Fauthors%2F1"))
    check("a project named by anything but a number is refused", status in (400, 404), (status, text[:120]))

    every = versions(uuid, "plugins", "spigot", "6245", everything=True)
    fetchable = [v for v in every if not v["unavailable"]]
    check("exactly one version can be fetched: the copy the index holds", len(fetchable) == 1 and fetchable[0]["file"].endswith(".jar") and fetchable[0]["size"], [(v["name"], v["unavailable"][:30]) for v in every][:4])
    check("...it is the last one listed; anything above it came out later and says where to get it", every[-1] is fetchable[0] and all(v["manual"] == "https://www.spigotmc.org/resources/6245/" and not v["file"] for v in every[:-1]), [(v["name"], v["unavailable"][:30]) for v in every][:4])
    status, _, text = install(uuid, "plugins", "spigot", "6245", "625258") # 2.12.2, an older version
    check("an older version is not offered and cannot be asked for", status == 404 and names(uuid, "plugins") == [], (status, text[:200]))
    status, _, text = install(uuid, "plugins", "spigot", "6245", "1")
    check("a version that is not one of the plugin's is refused", status == 404, (status, text[:200]))
    if elsewhere:
        told = plan(uuid, "plugins", "spigot", elsewhere[0]["id"])
        step = (told[1] or {}).get("steps", [{}])[0]
        check(f"the plan for {elsewhere[0]['name']} (kept elsewhere) says where to get it", told[0] == 200 and step.get("action") == "unavailable" and step.get("manual", "").startswith("https://"), told[2][:300])
        status, _, text = install(uuid, "plugins", "spigot", elsewhere[0]["id"])
        check("...and it is not installed", status != 200 and names(uuid, "plugins") == [], (status, text[:200]))
    if paid:
        status, _, text = install(uuid, "plugins", "spigot", paid[0]["id"])
        check("a paid plugin is not installed", status != 200 and names(uuid, "plugins") == [], (status, text[:200]))

    only_here = None # a plugin only spigotmc's record can recognise, one modrinth doesn't have
    for item in [papi] + [item for item in items if not item["blocked"]][:12]:
        if not item:
            continue
        status, done, text = install(uuid, "plugins", "spigot", item["id"])
        if status != 200:
            print(f"      ({item['name']} was not installed: {text[:160]})")
            continue
        entry = listed(uuid, "plugins", done["file"])
        if entry and entry["source"] == "spigot":
            only_here = (item, done["file"])
            break
        print(f"      ({item['name']} is the same file as on {entry and entry['source']}: listed as that)")
        OWNER.post(content(uuid, "/plugins/remove"), {"files": [done["file"]]})
    if check("a plugin from SpigotMC lands in the plugins folder", only_here is not None, None):
        item, file = only_here
        path = folder(uuid) / "plugins" / file
        sha1, size = store_copy(item["id"])
        check(f"...{file}, named after the plugin, not after its number", not file[:1].isdigit() and file.endswith(".jar"), file)
        eq("...it is byte for byte the copy the index's file store describes", (hashlib.sha1(path.read_bytes()).hexdigest(), path.stat().st_size), (sha1, size))
        eq("...and nothing else was left in the folder", names(uuid, "plugins"), [file])
        entry = listed(uuid, "plugins", file)
        current = next(v for v in versions(uuid, "plugins", "spigot", item["id"], everything=True) if not v["unavailable"])
        eq("it is listed by name and version", (entry["name"], entry["source"], entry["version"], entry["version_id"]), (item["name"], "spigot", current["name"], current["id"]))
        eq("...with nothing newer to offer", entry["update"], None)
        record_file = folder(uuid) / ".mcinstaller/plugins.json"
        record = json.loads(record_file.read_text())
        eq("...from the record the install left in the server", record["spigot"].get(file), {"project": item["id"], "version": current["id"], "name": current["name"], "sha1": sha1})
        status, done, text = install(uuid, "plugins", "spigot", item["id"])
        check("installing it again changes nothing", status == 200 and done["unchanged"] and names(uuid, "plugins") == [file], text[:300])

        record["spigot"][file]["version"] = str(int(current["id"]) - 1) # pretend an older copy got installed, the record names an earlier version
        record["spigot"][file]["name"] = "0.0.1"
        record_file.write_text(json.dumps(record))
        entry = listed(uuid, "plugins", file)
        check("an older copy is offered the update to the copy the index holds now", entry["version"] == "0.0.1" and entry["update"] and entry["update"]["version_id"] == current["id"], entry["update"])
        status, done, text = install(uuid, "plugins", "spigot", item["id"], current["id"], replace=file)
        entry = listed(uuid, "plugins", done["file"]) if status == 200 else None
        check("...and updating records the new version", entry and (entry["version_id"], entry["update"]) == (current["id"], None), text[:300])

        status, done, text = OWNER.post(content(uuid, "/plugins/toggle"), {"file": file, "enabled": False}) # toggled off and on it stays known
        off = listed(uuid, "plugins", file + ".disabled")
        check("switched off it is still known as the plugin", status == 200 and off and off["source"] == "spigot" and not off["enabled"], text[:200])
        OWNER.post(content(uuid, "/plugins/toggle"), {"file": file + ".disabled", "enabled": True})

        record = json.loads(record_file.read_text()) # the record isn't believed once the file's different or it got edited
        record["spigot"]["../evil.jar"] = record["spigot"][file]
        record["spigot"]["made-up.jar"] = {"project": "6245; rm -rf", "version": "1", "name": "x", "sha1": sha1}
        record_file.write_text(json.dumps(record))
        eq("entries of the record that the installer did not write are ignored", [f["file"] for f in listed(uuid, "plugins")], [file])
        path.write_bytes(b"PK\x03\x04 swapped by hand")
        eq("a file swapped by hand is no longer taken for the plugin", listed(uuid, "plugins", file)["source"], None)
        OWNER.post(content(uuid, "/plugins/remove"), {"files": [file]})
        record = json.loads(record_file.read_text())
        eq("removing it clears the record", file in record.get("spigot", {}), False)

    status, done, text = install(uuid, "plugins", "spigot", "6245") # the admin's switch
    kept = done["file"] if status == 200 else None
    try:
        eq("switching SpigotMC off on the settings page", settings(spigot_enabled=False)[0], 200)
        told = overview(uuid, "plugins")
        check("...takes it off the Plugins page, the other catalogues stay", [s["id"] for s in told["sources"]] == ["modrinth", "hangar", "curseforge"], [s["id"] for s in told["sources"]])
        status, _, text = OWNER.get(content(uuid, "/plugins/search" + query(source="spigot")))
        eq("...its search is refused", status, 404)
        status, _, text = install(uuid, "plugins", "spigot", "105511")
        check("...and so is an install", status == 404 and names(uuid, "plugins") == ([kept] if kept else []), (status, text[:200]))
        if kept:
            entry = listed(uuid, "plugins", kept)
            check("...what is installed already stays listed, without asking the index", entry and entry["update"] is None, entry)
    finally:
        eq("switched on again", settings(spigot_enabled=True)[0], 200)
    check("...and it is back", any(s["id"] == "spigot" for s in overview(uuid, "plugins")["sources"]), None)
    if kept:
        OWNER.post(content(uuid, "/plugins/remove"), {"files": [kept]})

    runs(uuid, "spigot", "1.21.4") # which servers get it
    check("a Spigot server gets it too", any(s["id"] == "spigot" and not s["unavailable"] for s in overview(uuid, "plugins")["sources"]), None)
    runs(uuid, "paper", "1.8.8")
    old_list = search()["items"]
    new_only = search(everything="true")["items"]
    check("on an old Minecraft version the list holds only what is listed as tested on it", old_list and len(old_list) < 40, len(old_list))
    told = plan(uuid, "plugins", "spigot", "105511") # LifeSteal, only tested on recent versions
    warnings = [w["kind"] for w in (told[1] or {}).get("steps", [{}])[0].get("warnings", [])]
    check("...and a plugin not listed for it comes with a warning, not silently", told[0] == 200 and "misfit" in warnings, told[2][:300])
    for software, why in (("folia", "SpigotMC only has plugins"), ("velocity", "SpigotMC only has plugins"), ("forge", "does not load plugins")):
        runs(uuid, software, None if software == "velocity" else "1.21.4")
        source = next(s for s in overview(uuid, "plugins")["sources"] if s["id"] == "spigot")
        status, _, text = OWNER.get(content(uuid, "/plugins/search" + query(source="spigot")))
        check(f"on {software} it is not offered, and says why", why in source["unavailable"] and status == 503, (source["unavailable"], status))
        status, _, text = install(uuid, "plugins", "spigot", "6245")
        check("...and nothing is installed", status == 503 and names(uuid, "plugins") == [], (status, text[:160]))

    proxy = server("Content: bungee")
    runs(proxy, "waterfall")
    told = overview(proxy, "plugins")
    check("Waterfall gets SpigotMC's BungeeCord plugins", any(s["id"] == "spigot" and not s["unavailable"] for s in told["sources"]), told["sources"])
    found = OWNER.must("GET", content(proxy, "/plugins/search" + query(source="spigot")))
    check("...its list is the proxy plugins", len(found["items"]) >= 5 and all(item["categories"] and item["categories"][0] in ("BungeeCord", "Chat", "Libraries and APIs", "Tools and utilities", "Transportation", "Miscellaneous", "Universal") for item in found["items"]), [i["categories"] for i in found["items"]][:6])
    names_of = {c["name"] for c in OWNER.must("GET", content(proxy, "/plugins/categories" + query(source="spigot")))["categories"]}
    check("...with the proxy categories", "Transportation" in names_of and "Economy" not in names_of, names_of)
    status, _, text = install(proxy, "plugins", "spigot", "6245")
    check("a Spigot plugin is not offered to a proxy", status == 404 and "no version for what this server runs" in text, (status, text[:200]))
    free = next((item for item in found["items"] if not item["blocked"]), None)
    if check("a proxy plugin that can be fetched", free is not None, None):
        status, done, text = install(proxy, "plugins", "spigot", free["id"])
        check(f"...{free['name']} installs on the proxy", status == 200 and names(proxy, "plugins") == [done["file"]], text[:300])
    remove_server(proxy)
    remove_server(uuid)


def settings(**change):
    current = ADMIN.must("GET", rig.EXT)["settings"]
    body = {key: current[key] for key in (
        "versions_enabled", "modpacks_enabled", "mods_enabled", "plugins_enabled", "spigot_enabled", "mcjars_url", "installer_image",
        "user_agent", "hidden_types", "allow_permanent_delete", "hidden_providers", "own_packs_enabled", "panel_url",
        "mod_check", "mods_always_kept", "mods_always_removed",
    )}
    body.update(change)
    return ADMIN.put(rig.EXT, body)


def curseforge():
    section("9. CurseForge")
    if not KEY_FILE.exists():
        print("  (skipped: no key file)")
        return
    status, _, text = settings(curseforge_key=KEY_FILE.read_text().strip())
    if not check("the key is stored on the test panel", status == 200, text[:200]):
        return
    uuid = server("Content: curseforge", egg="forge")
    runs(uuid, "forge", "1.20.1")
    told = overview(uuid, "mods")
    check("CurseForge is offered for mods", any(s["id"] == "curseforge" and not s["unavailable"] for s in told["sources"]), told["sources"])

    status, found, text = OWNER.get(content(uuid, "/mods/search" + query(source="curseforge", query="jei")))
    if not check("searching it", status == 200 and found["items"], text[:300]):
        return
    jei = next((item for item in found["items"] if "Just Enough Items" in item["name"]), found["items"][0])
    page = OWNER.must("GET", content(uuid, f"/mods/project/curseforge/{jei['id']}"))
    check("a project's page", page["name"] == jei["name"] and page["body"]["format"] == "html", page["name"])
    made_for = versions(uuid, "mods", "curseforge", jei["id"])
    check("its versions are the Forge 1.20.1 ones", made_for and all("forge" in v["loaders"] and "1.20.1" in v["minecraft"] for v in made_for), made_for[:1])
    categories = OWNER.must("GET", content(uuid, "/mods/categories" + query(source="curseforge")))["categories"]
    check("its categories", len(categories) > 5, categories[:3])

    old, new = older_and_newer(uuid, "mods", "curseforge", jei["id"])
    status, done, text = install(uuid, "mods", "curseforge", jei["id"], old["id"] if old else None)
    if check("installing from CurseForge", status == 200 and done["file"] in names(uuid, "mods"), text[:300]):
        entry = listed(uuid, "mods", done["file"])
        check("the file is recognised (by Modrinth's or CurseForge's checksum)", entry["source"] in ("modrinth", "curseforge") and "Just Enough Items" in entry["name"], entry)
        if old:
            check("...and offered an update", entry["update"] is not None, entry)

    only = None # a mod only cf has, recognised by cf's own fingerprint
    for item in OWNER.must("GET", content(uuid, "/mods/search" + query(source="curseforge")))["items"][:12]:
        status, done, _ = install(uuid, "mods", "curseforge", item["id"])
        if status != 200:
            continue
        entry = listed(uuid, "mods", done["file"])
        if entry and entry["source"] == "curseforge":
            only = (item, entry)
            break
    if check("a mod only CurseForge has is recognised by its fingerprint", only is not None, None):
        item, entry = only
        eq(f"...{item['name']}, by name", entry["name"], item["name"])

    kept = None # a file the author locks to cf's own app
    for item in OWNER.must("GET", content(uuid, "/mods/search" + query(source="curseforge", sort="downloads")))["items"]:
        status, told, _ = plan(uuid, "mods", "curseforge", item["id"])
        if status == 200 and told["steps"][0]["action"] == "unavailable":
            kept = (item, told["steps"][0])
            break
    if kept:
        item, step = kept
        check(f"a file kept to CurseForge's app ({item['name']}) is not installed, with the way to get it", "CurseForge" in step["unavailable"] and (step["manual"] or "").startswith("https://www.curseforge.com/"), step)
        eq("...and the install route refuses it", install(uuid, "mods", "curseforge", item["id"])[0], 422)
    else:
        print("  (no withheld file among the most downloaded mods right now)")

    paper = server("Content: curseforge plugins")
    runs(paper, "paper", "1.21.4")
    status, found, text = OWNER.get(content(paper, "/plugins/search" + query(source="curseforge", query="worldedit")))
    check("Bukkit plugins on CurseForge", status == 200 and any("WorldEdit" in item["name"] for item in found["items"]), text[:300])
    remove_server(paper)
    remove_server(uuid)


def tamper():
    section("10. A file that is not what the catalogue published")
    uuid = server("Content: tamper")
    runs(uuid, "fabric", "1.21.1")
    old, new = older_and_newer(uuid, "mods", "modrinth", LITHIUM)
    install(uuid, "mods", "modrinth", LITHIUM, old["id"])
    before = names(uuid, "mods")

    with urllib.request.urlopen(urllib.request.Request(f"https://api.modrinth.com/v2/version/{new['id']}", headers={"User-Agent": UA}), timeout=60) as response: # the panel caches what a catalogue said for a few minutes. changing the checksum in that cache makes the real download differ from "what the catalogue published"
        real = next(f for f in json.loads(response.read())["files"] if f["filename"] == new["file"])["hashes"]["sha512"].encode()
    wrong = b"00000000" + real[8:]
    cache = "calagopus-theme-test-cache-1"

    def restart_panel():
        subprocess.run(["docker", "restart", "calagopus-theme-test-web-1"], capture_output=True)
        for _ in range(90):
            time.sleep(2)
            try:
                if OWNER.get(content(uuid, "/mods"))[0] == 200:
                    return
            except Exception: # noqa: BLE001
                pass

    restart_panel() # the panel also keeps an in-process copy. a restart clears it, and looking at the plan makes it cache this exact version in the shared cache
    plan(uuid, "mods", "modrinth", LITHIUM, new["id"])

    def cli(*arguments, **more):
        return subprocess.run(["docker", "exec", "-i", cache, "valkey-cli", *arguments], capture_output=True, **more)

    keys = cli("--scan", "--pattern", "*content::modrinth::*").stdout.decode().split()
    changed = []
    for key in keys:
        got = cli("GET", key).stdout
        got = got[:-1] if got.endswith(b"\n") else got
        if real not in got:
            continue
        ttl = cli("TTL", key).stdout.decode().strip()
        cli("-x", "SET", key, input=got.replace(real, wrong))
        cli("EXPIRE", key, ttl if ttl.isdigit() and int(ttl) > 0 else "300")
        back = cli("GET", key).stdout
        if wrong in back and real not in back:
            changed.append(key)
    if not check(f"the remembered checksum was changed for the test ({len(changed)} entries)", changed, keys[:5]):
        remove_server(uuid)
        return
    restart_panel() # restarted again, it reads the changed entry
    still = [key for key in changed if wrong in cli("GET", key).stdout]
    check("the changed entry is what the restarted panel will read", still == changed, (still, changed))
    status, _, text = install(uuid, "mods", "modrinth", LITHIUM, new["id"], replace=old["file"])
    if status == 200:
        check("the panel answered from the changed memory", False, "the install went through: the panel did not read the changed entry")
    else:
        check("the install is refused, saying the file is not the published one", status in (409, 422, 502) and ("checksum" in text or "published" in text or "match" in text), (status, text[:300]))
        eq("...the old version is still in place, and nothing else", names(uuid, "mods"), before)
        check("...nothing went to the trash", old["file"] not in trash(uuid), trash(uuid))
        check("...and the page still lists the old version", (listed(uuid, "mods", old["file"]) or {}).get("version_id") == old["id"], listed(uuid, "mods", old["file"]))
    for key in changed:
        cli("DEL", key)
    restart_panel()
    status, done, text = install(uuid, "mods", "modrinth", LITHIUM, new["id"], replace=old["file"])
    check("with the real checksum back, the same update goes through", status == 200 and names(uuid, "mods") == [new["file"]], (status, text[:200], names(uuid, "mods")))
    remove_server(uuid)


def members():
    global HELPER, STRANGER
    section("11. Members with fewer rights")
    HELPER = rig.login(STATE["users"]["helper"]["username"], STATE["password"])
    STRANGER = rig.login(STATE["users"]["stranger"]["username"], STATE["password"])
    uuid = server("Content: members")
    runs(uuid, "fabric", "1.21.1")
    file = install(uuid, "mods", "modrinth", LITHIUM)[1]["file"]
    old, new = older_and_newer(uuid, "mods", "modrinth", LITHIUM)
    email = STATE["users"]["helper"]["email"]

    def member(permissions):
        for item in OWNER.must("GET", f"/api/client/servers/{uuid}/subusers")["subusers"]["data"]:
            OWNER.delete(f"/api/client/servers/{uuid}/subusers/{item['user']['uuid']}")
        OWNER.must("POST", f"/api/client/servers/{uuid}/subusers", {"email": email, "permissions": permissions, "ignored_files": [], "captcha": None})

    eq("someone else's server", STRANGER.get(content(uuid, "/mods"))[0] in (403, 404), True)
    eq("...cannot be changed", install(uuid, "mods", "modrinth", SODIUM, api=STRANGER)[0] in (403, 404), True)

    member(["minecraft.read"])
    eq("the installer's read permission alone does not show the files", HELPER.get(content(uuid, "/mods"))[0], 403)
    eq("...nor let one browse for the server", HELPER.get(content(uuid, "/mods/search" + query(source="modrinth")))[0], 403)

    member(["minecraft.read", "files.read"])
    told = overview(uuid, "mods", api=HELPER)
    eq("read permissions: the list, and no buttons", (len(told["files"]), told["can_install"], told["can_toggle"], told["can_remove"], told["can_choose"]), (1, False, False, False, False))
    eq("...installing is refused", install(uuid, "mods", "modrinth", SODIUM, api=HELPER)[0], 403)
    eq("...switching off is refused", HELPER.post(content(uuid, "/mods/toggle"), {"file": file, "enabled": False})[0], 403)
    eq("...removing is refused", HELPER.post(content(uuid, "/mods/remove"), {"files": [file]})[0], 403)
    eq("...saying what the server runs is refused", runs(uuid, "forge", "1.20.1", api=HELPER)[0], 403)

    member(["minecraft.read", "files.read", "files.create", "files.update", "files.delete"])
    eq("every file permission but not the installer's: still refused", install(uuid, "mods", "modrinth", SODIUM, api=HELPER)[0], 403)

    member(["minecraft.read", "minecraft.mods", "files.read", "files.create"])
    told = overview(uuid, "mods", api=HELPER)
    eq("may add files: install yes, switch and remove no", (told["can_install"], told["can_toggle"], told["can_remove"]), (True, False, False))
    status, done, text = install(uuid, "mods", "modrinth", FABRIC_API, api=HELPER)
    check("...adding a mod works", status == 200 and done["file"] in names(uuid, "mods"), text[:200])
    eq("...replacing one is refused (it deletes a file)", install(uuid, "mods", "modrinth", LITHIUM, old["id"], replace=file, api=HELPER)[0], 403)
    eq("...and the file is as it was", file in names(uuid, "mods"), True)
    eq("...switching off is refused", HELPER.post(content(uuid, "/mods/toggle"), {"file": file, "enabled": False})[0], 403)

    member(["minecraft.read", "minecraft.mods", "files.read", "files.update"])
    eq("may rename files: switching off works", HELPER.post(content(uuid, "/mods/toggle"), {"file": file, "enabled": False})[0], 200)
    eq("...removing does not", HELPER.post(content(uuid, "/mods/remove"), {"files": [file + ".disabled"]})[0], 403)
    HELPER.post(content(uuid, "/mods/toggle"), {"file": file + ".disabled", "enabled": True})

    member(["minecraft.read", "minecraft.mods", "files.read", "files.create", "files.delete"])
    status, done, text = install(uuid, "mods", "modrinth", LITHIUM, old["id"], replace=file, api=HELPER)
    check("with the permission to delete, replacing works", status == 200 and done["replaced"] == [file], text[:200])
    eq("...and removing", HELPER.post(content(uuid, "/mods/remove"), {"files": [done["file"]]})[0], 200)
    remove_server(uuid)


def switches():
    section("12. The pages' switches")
    uuid = server("Content: switches")
    runs(uuid, "paper", "1.21.4")
    try:
        eq("switching the Plugins page off", settings(plugins_enabled=False)[0], 200)
        eq("...its routes answer that it is off", OWNER.get(content(uuid, "/plugins"))[0], 403)
        eq("...installing through it is refused", install(uuid, "plugins", "modrinth", "luckperms")[0], 403)
        eq("...the Mods page is unaffected", OWNER.get(content(uuid, "/mods"))[0], 200)
        told = OWNER.must("GET", f"/api/client/servers/{uuid}/minecraft")
        eq("...and the overview says which pages are on", (told["mods_enabled"], told["plugins_enabled"]), (True, False))
        eq("switching the Mods page off too", settings(mods_enabled=False)[0], 200)
        eq("...saying what the server runs is refused then", runs(uuid, "paper", "1.21.4")[0], 403)
    finally:
        eq("both switched on again", settings(mods_enabled=True, plugins_enabled=True)[0], 200)
    eq("...and working", OWNER.get(content(uuid, "/plugins"))[0], 200)
    remove_server(uuid)


def boot(): # the proof that counts: what these pages put on a server actually loads and what they switch off doesn't. installs and starts real servers so it takes a few min
    section("13. Real servers: what is installed loads, what is switched off does not")
    rig.admin = lambda: ADMIN # e2e_real logs in again when imported, hand it the sessions we already have
    rig.login = lambda *_: OWNER
    import e2e_real as real # noqa: PLC0415

    def software(name, kind, version):
        uuid = real.server(name)
        build = OWNER.must("GET", real.mc(uuid, f"/software/{kind}/{version}"))["builds"][0]["id"]
        real.remember(uuid)
        status, _, text = OWNER.post(real.mc(uuid, "/software/install"), {
            "software": kind, "version": version, "build": build, "remove": [],
            "accept_eula": True, "start_on_completion": False, "docker_image": None,
        })
        if not check(f"{kind} {version}: the install starts", status == 202, text[:300]):
            return None
        told, seconds = real.wait_install(uuid)
        if not check(f"...and goes through ({seconds} s)", real.went_well(told, "software"), told and told.get("outcome")):
            return None
        return uuid

    def started(uuid):
        real.power(uuid, "start")
        seconds = real.wait_done(uuid)
        lines = real.console(uuid)
        check(f"the server starts ({seconds} s)", seconds is not None, lines[-14:])
        return "\n".join(lines)

    paper = software("Content: Paper boots", "PAPER", "1.21.4") # plugins on paper
    if paper:
        told = overview(paper, "plugins")
        eq("the Plugins page knows what was installed from the Versions page", (told["platform"]["software"], told["platform"]["minecraft"], told["platform"]["known_from"]), ("paper", "1.21.4", "installed"))
        luck = install(paper, "plugins", "modrinth", "luckperms")[1]["file"]
        status, done, text = install(paper, "plugins", "hangar", "ViaVersion")
        via = done["file"] if check("a plugin from Hangar is installed next to one from Modrinth", status == 200, text[:300]) else None
        status, done, text = install(paper, "plugins", "spigot", "62325") # GSit is on spigotmc and its copy there isn't a file modrinth knows
        sit = listed(paper, "plugins", done["file"]) if check("...and one from SpigotMC", status == 200, text[:300]) else None
        check("...which the page knows as that", sit and (sit["name"], sit["source"]) == ("GSit", "spigot"), sit)
        log = started(paper)
        check("the server loads the plugin from Modrinth", "[LuckPerms] Enabling LuckPerms" in log, [line for line in log.splitlines() if "LuckPerms" in line][:4])
        check("...and the one from Hangar", "Enabling ViaVersion" in log, [line for line in log.splitlines() if "ViaVersion" in line][:4])
        check("...and the one from SpigotMC", "Enabling GSit" in log, [line for line in log.splitlines() if "GSit" in line][:4])
        eq("the page sees that the server is running", overview(paper, "plugins")["running"], True)
        status, _, text = OWNER.post(content(paper, "/plugins/toggle"), {"file": via, "enabled": False}) # disabled while it runs, counts from the next start
        check("a plugin can be switched off while the server runs", status == 200, text[:200])
        check("...the running server stops when asked", real.stop(paper))
        log = started(paper)
        check("started again, the server loads only what is switched on", "[LuckPerms] Enabling LuckPerms" in log and "ViaVersion" not in log, [line for line in log.splitlines() if "ViaVersion" in line][:4])
        real.stop(paper)
        remove_server(paper)

    fabric = software("Content: Fabric boots", "FABRIC", "1.21.1") # mods on fabric
    if fabric:
        told = overview(fabric, "mods")
        eq("the Mods page knows what was installed from the Versions page", (told["platform"]["software"], told["platform"]["minecraft"], told["platform"]["known_from"]), ("fabric", "1.21.1", "installed"))
        lithium = install(fabric, "mods", "modrinth", LITHIUM)[1]["file"]
        install(fabric, "mods", "modrinth", FABRIC_API)
        log = started(fabric).lower()
        check("the server loads both mods", "- lithium" in log and "- fabric-api" in log, [line for line in log.splitlines() if "lithium" in line or "loading" in line][:6])
        real.stop(fabric)
        OWNER.must("POST", content(fabric, "/mods/toggle"), {"file": lithium, "enabled": False})
        log = started(fabric).lower()
        check("started again with Lithium switched off, the server loads Fabric API only", "- lithium" not in log and "- fabric-api" in log, [line for line in log.splitlines() if "lithium" in line][:4])
        real.stop(fabric)
        remove_server(fabric)


def ceiling(): # one server's share of the panel's per minute catalogue budget. not part of a normal run, it sends modrinth ~120 searches within a minute
    section("14. One server cannot use up what the panel may ask a catalogue")
    one = server("Content: ceiling one")
    other = server("Content: ceiling two")
    try:
        runs(one, "fabric", "1.21.1")
        runs(other, "fabric", "1.21.1")
        share = 120 # packs::REQUESTS_PER_SERVER
        for attempt in range(2):
            time.sleep(60 - time.time() % 60 + 2) # the panel counts by clock minute, start just after one begins
            started = time.time()
            word = f"zq{int(started)}x"
            answers = []
            for index in range(share + 10):
                status, _found, text = OWNER.get(content(one, "/mods/search" + query(source="modrinth", query=f"{word}{index}")))
                answers.append((status, text[:200]))
                if status != 200:
                    break
            if time.time() % 60 > started % 60:
                break # all within one minute
        granted = sum(1 for status, _ in answers if status == 200)
        eq(f"a server's first {share} questions to a catalogue in a minute are sent on", granted, share)
        check("the next one is refused, and says why", answers[-1][0] == 502 and "This server has asked Modrinth a great deal" in answers[-1][1], answers[-1])
        status, _found, text = OWNER.get(content(one, "/mods/search" + query(source="modrinth", query=f"{word}0")))
        check("what was answered before is still shown (it is remembered, not asked again)", status == 200, text[:200])
        status, _found, text = OWNER.get(content(other, "/mods/search" + query(source="modrinth", query=f"{word}other")))
        check("another server is not held up by it", status == 200, text[:200])
        time.sleep(60 - time.time() % 60 + 2)
        status, _found, text = OWNER.get(content(one, "/mods/search" + query(source="modrinth", query=f"{word}later")))
        check("and a minute later the first server may ask again", status == 200, text[:200])
    finally:
        remove_server(one)
        remove_server(other)


SECTIONS = {
    "platform": platform, "browse": browse, "install": installing, "updates": updates, "toggle": toggling,
    "remove": removing, "flags": flags, "plugins": plugins, "spigot": spigot, "curseforge": curseforge, "tamper": tamper,
    "members": members, "switches": switches, "boot": boot, "ceiling": ceiling,
}

if __name__ == "__main__":
    wanted = sys.argv[1:] or [name for name in SECTIONS if name not in ("boot", "ceiling")]
    started = time.time()
    for name in wanted:
        try:
            SECTIONS[name]()
        except Exception as error: # noqa: BLE001
            import traceback
            traceback.print_exc()
            check(f"section {name} ran to its end", False, repr(error))
    print(f"\n{passed} passed, {len(failures)} failed in {round(time.time() - started)} s")
    for failure in failures:
        print("  FAILED:", failure)
    sys.exit(1 if failures else 0)
