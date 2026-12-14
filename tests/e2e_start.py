#!/usr/bin/env python3
# servers started by a script or a hand typed line, and the admin's egg pick, on a REAL node through the throwaway panel. an install there resets to the egg's own start cmd once it goes through, a failed one or a line we can serve leaves the cmd alone
# usage: realnode.py up, e2e_start.py [section ...], realnode.py down

import json
import sys
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import e2e_real as real # noqa: E402
import rig # noqa: E402
from e2e_real import ADMIN, OWNER, STATE, check, eq, folder, mc, section # noqa: E402

PAPER = rig.STARTUP["paper"]
FORGE = rig.STARTUP["forge"]
SCRIPT = "./run.sh"
FIXED = "java @user_jvm_args.txt @libraries/net/minecraftforge/forge/1.20.1-47.2.0/unix_args.txt nogui"
OWN_LINE = "java -Xmx1G -jar server.jar nogui"
NOT_OFFERED = "not switched on for this server's type"


def settings(**change):
    current = ADMIN.must("GET", rig.EXT)["settings"]
    body = {key: current[key] for key in (
        "versions_enabled", "modpacks_enabled", "mods_enabled", "plugins_enabled", "spigot_enabled", "eggs", "mcjars_url",
        "installer_image", "user_agent", "hidden_types", "allow_permanent_delete", "hidden_providers", "own_packs_enabled",
        "panel_url", "mod_check", "mods_always_kept", "mods_always_removed",
    )}
    body.update(change)
    return ADMIN.put(rig.EXT, body)


def command(uuid, text=None): # sets the start cmd like an admin would, or reads it
    if text is not None:
        status, _, body = ADMIN.patch(f"/api/admin/servers/{uuid}", {"startup": text})
        if status != 200:
            raise SystemExit(f"could not set the start command: {status} {body[:300]}")
    return OWNER.must("GET", f"/api/client/servers/{uuid}")["server"]["startup"]


def overview(uuid, api=OWNER):
    return api.must("GET", mc(uuid))


def activity(uuid, event):
    status, parsed, _ = OWNER.get(f"/api/client/servers/{uuid}/activity?per_page=50")
    return [item for item in (parsed or {}).get("activities", {}).get("data", []) if item.get("event") == event] if status == 200 else []


def started_with(uuid): # the start cmd wings gave the server's container
    out = real.docker("inspect", "-f", "{{json .Config.Env}}", uuid).stdout.strip()
    try:
        return next((item[len("STARTUP="):] for item in json.loads(out) if item.startswith("STARTUP=")), None)
    except ValueError:
        return None


def paper(uuid, api=OWNER, start=False):
    build = OWNER.must("GET", mc(uuid, "/software/PAPER/1.21.4"))["builds"][0]["id"]
    real.remember(uuid)
    return api.post(mc(uuid, "/software/install"), {
        "software": "PAPER", "version": "1.21.4", "build": build, "remove": [],
        "accept_eula": True, "start_on_completion": start, "docker_image": None,
    })


def eggs():
    section("S1. The server types the pages are for")
    told = ADMIN.must("GET", rig.EXT)
    ours = {egg["uuid"]: egg for egg in told["eggs"]}
    paper_egg, forge_egg, bot_egg = (STATE["eggs"][name] for name in ("paper", "forge", "bot"))
    check("the settings list every server type with its group", all(egg in ours and ours[egg]["nest"] for egg in (paper_egg, forge_egg, bot_egg)), list(ours)[:5])
    eq("...and say which ones start Java", (ours[paper_egg]["java"], ours[forge_egg]["java"], ours[bot_egg]["java"]), (True, True, False))
    eq("nothing is chosen to begin with", told["settings"]["eggs"], [])

    on_paper = real.server("Start: on Paper")
    on_forge = real.server("Start: on Forge", egg="forge", image="Java 17")
    on_bot = real.server("Start: a bot", egg="bot")

    eq("something that is not a server type is refused", settings(eggs=["not-an-egg"])[0], 400)
    try:
        eq("nothing chosen: a Java server type is served", overview(on_paper)["start_problem"], None)
        eq("...and a bot is told its server type does not run Java", overview(on_bot)["start_problem"], {"problem": "not_java"})

        status, saved, text = settings(eggs=[paper_egg])
        check("one server type is chosen", status == 200 and saved["settings"]["eggs"] == [paper_egg], text[:200])
        with urllib.request.urlopen(rig.PANEL + "/", timeout=30) as response:
            html = response.read().decode("utf-8", "replace")
        check("the page is told the choice, for the menu", paper_egg in html and forge_egg not in html)

        told = overview(on_paper)
        check("a server of that type is served as before", told["start_problem"] is None and told["start"]["jar"] == "server.jar", told)
        eq("a server of another type is told the installer is not for it", overview(on_forge)["start_problem"], {"problem": "not_offered"})
        status, _, text = paper(on_forge)
        check("...an install there is refused", status == 422 and NOT_OFFERED in text, (status, text[:200]))
        status, _, text = real.pack(on_forge, **{"from": "link", "url": "https://cdn.modrinth.com/data/x/pack.mrpack"})
        check("...a pack too", status == 422 and NOT_OFFERED in text, (status, text[:200]))
        status, mods, text = OWNER.get(mc(on_forge, "/content/mods"))
        check("...the Mods page says so", status == 200 and NOT_OFFERED in (mods["notes"] or [""])[0] and not mods["can_install"], text[:300])
        status, _, text = OWNER.post(mc(on_forge, "/content/mods/install"), {"source": "modrinth", "project": "P7dR8mSH", "version": None})
        check("...and installs nothing", status == 409 and NOT_OFFERED in text, (status, text[:200]))
        eq("nothing was written to that server", sorted(p.name for p in folder(on_forge).iterdir() if p.name not in (".mcinstaller", ".trash")), [])

        status, _, text = settings(eggs=[bot_egg, forge_egg])
        check("two server types are chosen", status == 200, text[:200])
        eq("a chosen server type that starts no Java: said plainly", overview(on_bot)["start_problem"], {"problem": "not_java"})
        eq("...the Forge one is served", overview(on_forge)["start_problem"], None)
        eq("...and Paper no longer", overview(on_paper)["start_problem"], {"problem": "not_offered"})
    finally:
        status, saved, text = settings(eggs=[])
        check("the choice is cleared again", status == 200 and saved["settings"]["eggs"] == [], text[:200])
    eq("...and everything that starts Java is served again", (overview(on_paper)["start_problem"], overview(on_forge)["start_problem"]), (None, None))


def script():
    section("S2. A server started by a script: a pack install puts it back on the standard command")
    uuid = real.server("Start: run.sh")
    (folder(uuid) / "run.sh").write_text("#!/bin/sh\njava -jar forge.jar\n")
    eq("the start command is the customer's script", command(uuid, SCRIPT), SCRIPT)

    told = overview(uuid)
    eq("the pages serve it: no problem is reported", told["start_problem"], None)
    eq("...and say an install sets the standard command", told["start_reset"], {"current": SCRIPT, "name": "Default", "command": PAPER, "allowed": True})
    eq("...whose files an install will leave", told["start"]["jar"], "server.jar")
    status, mods, _ = OWNER.get(mc(uuid, "/content/mods"))
    check("the Mods page counts it as a Minecraft server", status == 200 and not any("not a Minecraft server" in note for note in mods["notes"]), mods and mods["notes"])

    helper = rig.login(STATE["users"]["helper"]["username"], STATE["password"]) # a member who can install but can't change the start cmd
    rights = ["minecraft.read", "minecraft.install", "settings.install", "files.read", "files.delete", "control.start"]
    made = OWNER.post(f"/api/client/servers/{uuid}/subusers", {"email": STATE["users"]["helper"]["email"], "permissions": rights, "ignored_files": [], "captcha": None})
    if check("a member is added", made[0] == 200, made[2][:200]):
        eq("a member without the right to change the start command is told", overview(uuid, api=helper)["start_reset"]["allowed"], False)
        status, _, text = paper(uuid, api=helper)
        check("...and their install is refused", status == 403 and "may not change the start command" in text, (status, text[:200]))
        time.sleep(3)
        eq("...with nothing changed", (command(uuid), overview(uuid)["busy"], overview(uuid)["installed"]), (SCRIPT, False, None))

    release = real.release_of(uuid, "modrinth", "cobblemon-fabric")
    status, _, text = real.pack(uuid, **{"from": "catalogue", "provider": "modrinth", "pack": "cobblemon-fabric", "version": release["id"], "start_on_completion": True})
    if not eq("the owner's install starts", status, 202):
        print("      ", text[:300])
        return
    eq("while it runs, the start command is still the script", command(uuid), SCRIPT)
    told, seconds = real.wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", real.went_well(told, "modpack"), told and told.get("outcome")):
        print("\n".join(real.install_log(uuid)[-30:]))
        return
    eq("the server is on its server type's own start command", command(uuid), PAPER)
    eq("the page no longer announces a change", told["start_reset"], None)
    eq("the server's record keeps the command it had", told["installed"]["origin"].get("start_before"), SCRIPT)
    logged = activity(uuid, "server:minecraft.install-startup")
    check("...and so does the activity log", len(logged) == 1 and logged[0]["data"].get("command_before") == SCRIPT and logged[0]["data"].get("command") == PAPER, logged)
    seconds = real.wait_done(uuid)
    check(f"the panel started the server and it reaches 'Done' ({seconds} s)", seconds is not None, real.console(uuid)[-12:])
    given = started_with(uuid) or ""
    check("the node started it with the standard command", given.startswith("java -Xms128M") and "run.sh" not in given, given)
    check("it stops again on request", real.stop(uuid))


def failed():
    section("S3. An install that fails leaves the start command alone")
    uuid = real.server("Start: fails")
    custom = "bash start-server.sh"
    command(uuid, custom)
    eq("an install would set the standard command", (overview(uuid)["start_reset"] or {}).get("command"), PAPER)
    status, _, text = real.pack(uuid, **{"from": "link", "url": "https://cdn.modrinth.com/data/does-not-exist/pack.mrpack"})
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    told, seconds = real.wait_install(uuid)
    check(f"the install does not go through ({seconds} s)", ((told or {}).get("outcome") or {}).get("successful") is False, told and told.get("outcome"))
    time.sleep(5)
    eq("the start command is still the customer's", command(uuid), custom)
    eq("nothing is in the activity log about a change", activity(uuid, "server:minecraft.install-startup"), [])
    eq("the page still announces the change for the next install", (overview(uuid)["start_reset"] or {}).get("current"), custom)


def fixed():
    section("S4. A line with a fixed path to one Forge version: back to the standard command")
    uuid = real.server("Start: fixed path", egg="forge", image="Java 17")
    eq("the start command is the copied line", command(uuid, FIXED), FIXED)
    told = overview(uuid)
    eq("an install would set the server type's command", (told["start_reset"] or {}).get("command"), FORGE)
    eq("...and leave the files that command starts", told["start"]["args_file"], "if_present")

    build = OWNER.must("GET", mc(uuid, "/software/FORGE/1.20.1"))["builds"][0]["id"]
    real.remember(uuid)
    status, _, text = OWNER.post(mc(uuid, "/software/install"), {
        "software": "FORGE", "version": "1.20.1", "build": build, "remove": [],
        "accept_eula": True, "start_on_completion": False, "docker_image": None,
    })
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    told, seconds = real.wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", real.went_well(told, "software"), told and told.get("outcome")):
        print("\n".join(real.install_log(uuid)[-30:]))
        return
    eq("the server is on its server type's own start command", command(uuid), FORGE)
    eq("the record keeps the line it had", told["installed"]["origin"].get("start_before"), FIXED)
    check("the file the standard command starts is there", (folder(uuid) / "unix_args.txt").exists(), sorted(p.name for p in folder(uuid).iterdir()))
    real.start_and_wait(uuid)


def own():
    section("S5. A line of the customer's own that an install can serve is left alone")
    uuid = real.server("Start: own line")
    command(uuid, OWN_LINE)
    told = overview(uuid)
    eq("no change is announced", (told["start_problem"], told["start_reset"], told["start"]["jar"]), (None, None, "server.jar"))
    status, _, text = paper(uuid, start=True)
    if not eq("the install starts", status, 202):
        print("      ", text[:300])
        return
    told, seconds = real.wait_install(uuid)
    if not check(f"the node finishes the install ({seconds} s)", real.went_well(told, "software"), told and told.get("outcome")):
        return
    eq("the start command is still the customer's line", command(uuid), OWN_LINE)
    eq("nothing about the start command is in the record", told["installed"]["origin"].get("start_before"), None)
    seconds = real.wait_done(uuid)
    check(f"the server starts with it and reaches 'Done' ({seconds} s)", seconds is not None, real.console(uuid)[-12:])
    check("it stops again on request", real.stop(uuid))


SECTIONS = {"eggs": eggs, "script": script, "failed": failed, "fixed": fixed, "own": own}

if __name__ == "__main__":
    for name in sys.argv[1:] or list(SECTIONS):
        SECTIONS[name]()
    print(f"\n{real.passed} passed, {len(real.failures)} failed")
    for failure_name in real.failures:
        print("  - " + failure_name)
    sys.exit(1 if real.failures else 0)
