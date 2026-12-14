#!/usr/bin/env python3
# installs a pack shared from the cf app (profile code or share link) through the throwaway panel, runs it in the sandbox and optionally boots it. codes expire after a few days so it's not in the fixed suites, run it by hand with a fresh one
# usage: python3 tests/e2e_profile.py <code or share link> [--boot] [--memory 8g] [--keep]

import json
import sys

import e2e_packs as packs
import e2e_plan
import rig
import sandbox


def main():
    arguments = [item for item in sys.argv[1:] if not item.startswith("--")]
    options = [item for item in sys.argv[1:] if item.startswith("--")]
    pasted = arguments[0]
    memory = arguments[1] if "--memory" in options and len(arguments) > 1 else "8g"
    uuid = packs.server("Profile code", egg="forge")
    try:
        status, _started, text = packs.install(packs.OWNER, uuid, **({"from": "link", "url": pasted} if "://" in pasted else {"from": "profile", "code": pasted}))
        print("install request:", status, text[:300] if status != 202 else "")
        if status != 202:
            return 1
        plan = e2e_plan.plan_of(packs.waiting(uuid)["installation_script"]["script"])
        print("plan source:", json.dumps(plan["source"]))
        result = rig.run_install(uuid, network=packs.NETWORK, memory="4g")
        print(f"script exit {result['exit']} in {result['seconds']} s")
        for line in result["output"]:
            print("  | " + line.rstrip()[:260])
        folder = rig.folder(uuid)
        report = json.loads((folder / ".mcinstaller" / "last-install.json").read_text())
        print("report:", json.dumps({key: report.get(key) for key in ("ok", "phase", "failure")}))
        print("missing:", json.dumps(report.get("missing"), indent=1)[:3000])
        print("set aside:", json.dumps(report.get("client_mods"), indent=1)[:6000])
        print("warnings:", json.dumps(report.get("warnings"), indent=1)[:3000])
        if result["exit"] != 0 or report.get("ok") is False:
            return 1
        installed = packs.OWNER.must("GET", packs.mc(uuid))["installed"] or {}
        print("installed:", json.dumps({key: installed.get(key) for key in ("minecraft", "loader", "loader_version", "java", "title")}))
        mods = sorted(path.name for path in (folder / "mods").glob("*.jar")) if (folder / "mods").is_dir() else []
        print(f"mods kept: {len(mods)}")
        if "--boot" in options:
            booted = sandbox.run_boot(folder, installed.get("java") or 21, startup="forge", memory=memory, timeout=900, quiet=True)
            print(f"boot: {'Done' if booted['done'] else 'NOT done'} after {booted['seconds']} s (exit {booted['exit']})")
            if not booted["done"]:
                for line in booted["tail"]:
                    print("  > " + line[:300])
                crashes = sorted((folder / "crash-reports").glob("*.txt")) if (folder / "crash-reports").is_dir() else []
                if crashes:
                    print("crash report:", crashes[-1].name)
                    for line in crashes[-1].read_text(errors="replace").splitlines()[:60]:
                        print("  # " + line[:300])
        return 0
    finally:
        if "--keep" in options:
            print("kept server", uuid, "at", rig.folder(uuid))
        else:
            packs.ADMIN.delete(f"/api/admin/servers/{uuid}", {"force": True, "delete_backups": True})


if __name__ == "__main__":
    sys.exit(main())
