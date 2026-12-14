#!/usr/bin/env python3
# makes a few servers on the throwaway panel to look at the pages in a browser, prints what tests/browser.mjs needs as one json line at the end

import json

import rig

state = rig.up()
admin = rig.admin()
owner = rig.login(state["users"]["owner"]["username"], state["password"])


def mc(uuid, path=""):
    return f"/api/client/servers/{uuid}/minecraft{path}"


def install(uuid, software, version, remove=(), run=True, network=True):
    build = owner.must("GET", mc(uuid, f"/software/{software}/{version}"))["builds"][0]["id"]
    owner.must("POST", mc(uuid, "/software/install"), {
        "software": software, "version": version, "build": build, "remove": list(remove),
        "accept_eula": True, "start_on_completion": False, "docker_image": None,
    })
    return rig.run_install(uuid, network=network) if run else None


survival = rig.new_server(state, "Survival", a=admin) # played on survival server, paper 1.21.4 installed from here
install(survival["uuid"], "PAPER", "1.21.4")
rig.lived_in(survival["uuid"])
rig.write(survival["uuid"], "libraries/com/example/lib.jar", size=4_300_000)
rig.write(survival["uuid"], "versions/1.21.4/paper-1.21.4.jar", size=48_000_000)
rig.write(survival["uuid"], "cache/mojang_1.21.4.jar", size=57_000_000)
rig.fake("server", uuid=survival["uuid"], state="running")

uploaded = rig.new_server(state, "Uploaded by hand", a=admin) # someone uploaded a jar by hand (recognised from the jar)
rig.write(uploaded["uuid"], "server.jar", (rig.folder(survival["uuid"]) / "server.jar").read_bytes())
rig.lived_in(uploaded["uuid"], bukkit=False)

fresh = rig.new_server(state, "Brand new", egg="forge", a=admin) # brand new empty forge server

failed = rig.new_server(state, "Install failed", a=admin) # last install failed before changing anything (files got put back)
rig.lived_in(failed["uuid"])
install(failed["uuid"], "FABRIC", "1.21.4", remove=["plugins", "world_nether"], network=False)
owner.post(f"/api/client/servers/{failed['uuid']}/settings/install/cancel")

no_trash = rig.new_server(state, "No trash", trash={"retention": 0, "usage_threshold": 0}, a=admin) # no trash, and one that doesn't run java
rig.lived_in(no_trash["uuid"])
bot = rig.new_server(state, "Discord bot", egg="bot", a=admin)

print(json.dumps({
    "user": state["users"]["owner"]["username"],
    "password": state["password"],
    "servers": {
        name: {"uuid": made["uuid"], "short": made["uuid_short"]}
        for name, made in {"survival": survival, "uploaded": uploaded, "fresh": fresh, "failed": failed, "no_trash": no_trash, "bot": bot}.items()
    },
}))
