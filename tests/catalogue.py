#!/usr/bin/env python3
# checks the throwaway panel's modpack catalogue routes against the live catalogues, one line per check. the cf key goes to the test panel's settings route and never gets printed
# usage: catalogue.py (all checks) | catalogue.py setkey (just stores the cf key from keyfile.py in the test panel)

import json
import sys
import urllib.parse
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rig # noqa: E402

from keyfile import KEY_FILE # noqa: E402
PASSED = FAILED = 0


def check(name, ok, detail=""):
    global PASSED, FAILED
    if ok:
        PASSED += 1
    else:
        FAILED += 1
    print(f"{'ok  ' if ok else 'FAIL'} {name}{'' if ok or not detail else ' -> ' + str(detail)[:300]}", flush=True)
    return ok


def settings(admin, **changes):
    current = admin.must("GET", rig.EXT)["settings"]
    body = {key: current[key] for key in (
        "versions_enabled", "modpacks_enabled", "mcjars_url", "installer_image", "user_agent", "hidden_types",
        "allow_permanent_delete", "hidden_providers", "own_packs_enabled", "panel_url", "mod_check",
        "mods_always_kept", "mods_always_removed",
    )}
    body.update(changes)
    return admin.call("PUT", rig.EXT, body)


def main():
    admin = rig.admin()
    state = json.loads(rig.STATE.read_text())
    status, parsed, text = settings(admin, curseforge_key=KEY_FILE.read_text().strip(), modpacks_enabled=True, hidden_providers=[], own_packs_enabled=True)
    check("the key is stored", status == 200 and parsed["settings"]["curseforge_key_set"] is True, text)
    check("the key is not in the answer", KEY_FILE.read_text().strip() not in text)
    if sys.argv[1:] == ["setkey"]:
        return 0
    status, parsed, text = admin.post("/api/admin/extensions/com.foxomy.minecraft/curseforge-key-check")
    check("CurseForge accepts the key", status == 200 and parsed.get("works") is True, text)

    demo = json.loads(Path("/opt/mci-sandbox/demo.json").read_text())
    uuid = demo["servers"]["survival"]["uuid"]
    base = f"/api/client/servers/{uuid}/minecraft/packs"

    status, parsed, text = admin.get(base)
    names = [item["id"] for item in (parsed or {}).get("providers", [])]
    check("five catalogues are offered", names == ["modrinth", "curseforge", "ftb", "technic", "voidswrath"], text)
    check("none is unavailable", all(item["unavailable"] == "" for item in parsed["providers"]), text)
    check("own packs and profile codes are on", parsed.get("own_packs") is True and parsed.get("profile_codes") is True)

    picks = {}
    for provider, query in (("modrinth", ""), ("modrinth", "cobblemon"), ("curseforge", ""), ("curseforge", "all the mods"), ("ftb", ""), ("ftb", "stoneblock"), ("technic", ""), ("technic", "tekxit"), ("voidswrath", "")):
        status, parsed, text = admin.get(f"{base}/{provider}?query={urllib.parse.quote(query)}")
        packs = (parsed or {}).get("packs") or []
        ok = status == 200 and len(packs) > 0 and all(pack["provider"] == provider and pack["id"] and pack["name"] for pack in packs)
        check(f"{provider}: search {query!r} gives packs ({len(packs)}, pages {parsed.get('pages') if parsed else '-'})", ok, text)
        if packs:
            picks.setdefault(provider, packs[0])
            check(f"{provider}: every picture is https", all((pack["icon"] or "https://").startswith("https://") for pack in packs))

    status, parsed, text = admin.get(f"{base}/modrinth?query=&minecraft=1.20.1&loader=fabric&sort=downloads&page=2")
    check("modrinth: filters and paging", status == 200 and parsed["page"] == 2 and all("fabric" in pack["loaders"] for pack in parsed["packs"]), text)
    status, parsed, text = admin.get(f"{base}/curseforge?query=&minecraft=1.12.2&loader=forge&sort=downloads")
    check("curseforge: filters", status == 200 and len(parsed["packs"]) > 0 and parsed["packs"][0]["name"] != "", text)
    status, parsed, text = admin.get(f"{base}/ftb?loader=fabric")
    check("ftb: loader filter", status == 200 and 0 < len(parsed["packs"]) < 20 and all("fabric" in pack["loaders"] for pack in parsed["packs"]), text)

    for provider, pack in picks.items():
        ident = urllib.parse.quote(pack["id"])
        status, page, text = admin.get(f"{base}/{provider}/{ident}")
        ok = status == 200 and page["pack"]["id"] == pack["id"] and page["body"]["format"] in ("markdown", "html", "text")
        check(f"{provider}: page of {pack['name']!r} ({len(page['body']['content']) if page else 0} chars, {len(page['gallery']) if page else 0} pictures)", ok, text)
        status, releases, text = admin.get(f"{base}/{provider}/{ident}/versions")
        listed = (releases or {}).get("releases") or []
        check(f"{provider}: versions ({len(listed)}; first: {listed[0]['name'] if listed else '-'}; {listed[0]['method'] if listed else '-'}; Java {listed[0]['java'] if listed else '-'})", status == 200 and len(listed) > 0, text)
        if listed and listed[0]["has_changelog"]:
            status, body, text = admin.get(f"{base}/{provider}/{ident}/versions/{listed[0]['id']}/changelog")
            check(f"{provider}: change notes ({len(body['content']) if body else 0} chars)", status == 200 and "content" in body, text)

    for name, path, want in ( # stuff that must not work
        ("an unknown catalogue", f"{base}/nope", 404),
        ("an id with a path in it", f"{base}/modrinth/..%2F..%2Fuser", 404),
        ("an unknown pack", f"{base}/curseforge/999999999", 404),
        ("a mod is not a pack (Modrinth: sodium)", f"{base}/modrinth/AANobbMI", 404),
        ("a mod is not a pack (CurseForge: JEI 238222)", f"{base}/curseforge/238222", 404),
        ("a version of another pack", f"{base}/curseforge/285109/versions/7454490/changelog", 404),
    ):
        status, parsed, text = admin.get(path)
        check(f"refused: {name} ({status})", status == want, text)

    print(f"\n{PASSED} passed, {FAILED} failed")
    return 1 if FAILED else 0


if __name__ == "__main__":
    sys.exit(main())
