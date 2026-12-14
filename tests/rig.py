#!/usr/bin/env python3
# test rig for the THROWAWAY panel (/opt/calagopus-theme-test). NEVER point it at prod, it creates users, eggs and servers, changes our settings and moves files around
# usage: rig.py up (start the fake node + create what the tests need, once) | restart (same, restarting the fake node after changing fakenode.mjs) | down (remove the fake node container, panel stuff stays) | clean (remove everything up made incl. /opt/mci-sandbox, run realnode.py down first if it's up) | info
# pieces: the panel with the extension at 127.0.0.1:8010, tests/fakenode.mjs as a fake node on real folders under /opt/mci-sandbox/node, and the sandbox.py install sandbox running the script exactly like a node would. other test scripts import this file

import http.cookiejar
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid as uuidlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import sandbox # noqa: E402

PANEL = os.environ.get("MCI_PANEL", "http://127.0.0.1:8010")
PANEL_DIR = Path("/opt/calagopus-theme-test")
FAKE = "http://127.0.0.1:18080"
FAKE_NAME = "mci-fake"
NODE_DIR = Path("/opt/mci-sandbox/node")
STATE = Path("/opt/mci-sandbox/rig.json")
EXT = "/api/admin/extensions/com.foxomy.minecraft/settings"

if "8000" in PANEL or "calagopus-panel" in PANEL:
    sys.exit("refusing to run against what looks like the production panel")

STARTUP = {
    "paper": "java -Xms128M -XX:MaxRAMPercentage=95.0 -jar {{SERVER_JARFILE}}",
    "forge": sandbox.STARTUPS["forge"],
    "neoforge": sandbox.STARTUPS["neoforge"],
    "bot": "node {{SERVER_JARFILE}}",
}
IMAGES = {
    "Java 8": "ghcr.io/pterodactyl/yolks:java_8",
    "Java 11": "ghcr.io/pterodactyl/yolks:java_11",
    "Java 17": "ghcr.io/pterodactyl/yolks:java_17",
    "Java 21": "ghcr.io/pterodactyl/yolks:java_21",
    "Java 25": "ghcr.io/pterodactyl/yolks:java_25",
}


class Api: # logged in panel session
    def __init__(self):
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))

    def call(self, method, path, body=None, base=PANEL):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(base + path, data=data, method=method)
        request.add_header("Accept", "application/json")
        if data is not None:
            request.add_header("Content-Type", "application/json")
        try:
            with self.opener.open(request, timeout=120) as response:
                status, text = response.status, response.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as error:
            status, text = error.code, error.read().decode("utf-8", "replace")
        try:
            parsed = json.loads(text) if text else None
        except ValueError:
            parsed = None
        return status, parsed, text

    def get(self, path):
        return self.call("GET", path)

    def post(self, path, body=None):
        return self.call("POST", path, {} if body is None else body)

    def put(self, path, body):
        return self.call("PUT", path, body)

    def patch(self, path, body):
        return self.call("PATCH", path, body)

    def delete(self, path, body=None):
        return self.call("DELETE", path, {} if body is None else body)

    def must(self, method, path, body=None):
        status, parsed, text = self.call(method, path, body)
        if not 200 <= status < 300:
            raise RuntimeError(f"{method} {path}: {status} {text[:400]}")
        return parsed


def login(user, password):
    api = Api()
    for _ in range(4):
        status, parsed, text = api.post("/api/auth/login", {"user": user, "password": password, "captcha": None})
        if status != 429:
            break
        time.sleep(21) # the panel rate limits logins per ip, wait it out
    if status != 200:
        raise RuntimeError(f"login of {user} failed: {status} {text[:200]}")
    api.user = parsed["user"]
    return api


def admin():
    lines = dict(line.split(": ", 1) for line in (PANEL_DIR / "login.txt").read_text().splitlines() if ": " in line)
    return login(lines["username"], lines["password"])


def fake(hook, **body):
    request = urllib.request.Request(f"{FAKE}/_test/{hook}", data=json.dumps(body).encode(), method="POST")
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.loads(response.read())


def docker(*arguments, check=True):
    return subprocess.run(["docker", *arguments], capture_output=True, text=True, check=check)


# setup
def start_fake(force=False): # starts the fake node. leaves a running one alone (another test might be using it) unless force, which you need after changing fakenode.mjs
    NODE_DIR.mkdir(parents=True, exist_ok=True)
    running = docker("inspect", "-f", "{{.State.Running}}", FAKE_NAME, check=False)
    if running.returncode == 0:
        if running.stdout.strip() == "true" and not force:
            return
        docker("rm", "-f", FAKE_NAME)
    docker(
        "run", "-d", "--name", FAKE_NAME, "--network", "calagopus-theme-test_default",
        "--cpus", "1", "--memory", "512m", "-p", "127.0.0.1:18080:8080",
        "-e", "DATA=/data", "-e", "PANEL=http://web:8000",
        "-v", f"{HERE}:/t:ro", "-v", f"{NODE_DIR}:/data",
        "--entrypoint", "node", "calagopus/panel:heavy", "/t/fakenode.mjs",
    )
    for _ in range(40):
        try:
            fake("log")
            return
        except OSError:
            time.sleep(0.25)
    raise RuntimeError("the stand-in node did not start: " + docker("logs", FAKE_NAME, check=False).stderr[-400:])


def egg(name, startup, jar="server.jar", images=None):
    return {
        "name": name,
        "author": "rig@example.test",
        "description": f"{name} (test)",
        "features": [],
        "file_denylist": [],
        "docker_images": images or IMAGES,
        "startup": startup,
        "config": {"files": "{}", "startup": '{"done": "Done"}', "logs": "{}", "stop": "stop"},
        "scripts": {"installation": {"script": "#!/bin/ash\necho stock-install", "container": "alpine:3", "entrypoint": "ash"}},
        "variables": [
            {
                "name": "Server Jar File",
                "description": "The name of the server jarfile to run the server with.",
                "env_variable": "SERVER_JARFILE",
                "default_value": jar,
                "user_viewable": True,
                "user_editable": True,
                "rules": "required|string|max:60",
            },
            {
                "name": "Secret",
                "description": "A variable that must never reach an install.",
                "env_variable": "RIG_SECRET",
                "default_value": "RIG-SECRET-VALUE-5417",
                "user_viewable": False,
                "user_editable": False,
                "rules": "nullable|string",
            },
        ],
    }


def seed():
    a = admin()
    run = uuidlib.uuid4().hex[:6]
    location = a.must("POST", "/api/admin/locations", {"name": f"MCI {run}", "description": None, "flag": None, "backup_configuration_uuid": None})["location"]
    node = a.must("POST", "/api/admin/nodes", {
        "location_uuid": location["uuid"], "backup_configuration_uuid": None, "name": f"mci-{run}",
        "description": "stand-in node for the Minecraft installer tests", "deployment_enabled": True,
        "maintenance_enabled": False, "public_url": None, "url": f"http://{FAKE_NAME}:8080",
        "sftp_host": None, "sftp_port": 2022, "memory": 1099511627776, "disk": 10995116277760,
    })["node"]
    a.must("POST", f"/api/admin/nodes/{node['uuid']}/allocations", {"ip": "10.9.0.1", "ip_alias": None, "ports": list(range(25565, 25665))})
    token = a.must("GET", f"/api/admin/nodes/{node['uuid']}/token")

    nest = a.must("POST", "/api/admin/nests", {"author": "rig@example.test", "name": f"Minecraft {run}", "description": None})["nest"]
    eggs = {}
    for key, value in {
        "paper": egg("Paper", STARTUP["paper"]),
        "forge": egg("Forge", STARTUP["forge"]),
        "neoforge": egg("NeoForge", STARTUP["neoforge"]),
        "bot": egg("Node.js", STARTUP["bot"], jar="index.js", images={"Node 22": "ghcr.io/parkervcp/yolks:nodejs_22"}),
        "java17only": egg("Old Java", STARTUP["paper"], images={"Java 17": IMAGES["Java 17"]}),
    }.items():
        eggs[key] = a.must("POST", f"/api/admin/nests/{nest['uuid']}/eggs/import", value)["egg"]["uuid"]

    state = {"run": run, "node": node["uuid"], "token": token, "nest": nest["uuid"], "eggs": eggs, "users": {}, "password": f"Throwaway-{run}-Pw1"}
    for name in ("owner", "helper", "stranger"):
        user = a.must("POST", "/api/admin/users", {
            "role_uuid": None, "external_id": None, "username": f"{name}{run}", "email": f"{name}{run}@example.test",
            "name_first": name.capitalize(), "name_last": "Test", "password": state["password"],
            "admin": False, "frozen": False, "suspended": False, "language": "en",
        })["user"]
        state["users"][name] = {"uuid": user["uuid"], "username": user["username"], "email": user["email"]}
    STATE.write_text(json.dumps(state, indent=1))
    return state


def load():
    if not STATE.exists():
        raise SystemExit("run `rig.py up` first")
    return json.loads(STATE.read_text())


def node_token(state):
    token = state["token"]
    if isinstance(token, dict):
        return f"{token.get('token_id')}.{token.get('token')}" # the panel hands out two halves, a node sends them joined by a dot
    return token


def up(force=False):
    start_fake(force)
    state = json.loads(STATE.read_text()) if STATE.exists() else seed()
    fake("token", token=node_token(state))
    return state


# servers
_ports = iter(range(25565, 25665))


def new_server(state, name, egg="paper", image="Java 21", owner="owner", trash=None, a=None):
    a = a or admin()
    images = {"bot": "ghcr.io/parkervcp/yolks:nodejs_22", "java17only": IMAGES["Java 17"]}
    free = a.must("GET", f"/api/admin/nodes/{state['node']}/allocations?per_page=100")["allocations"]["data"]
    allocation = next(item for item in free if item.get("server") is None)
    made = a.must("POST", "/api/admin/servers", {
        "node_uuid": state["node"], "owner_uuid": state["users"][owner]["uuid"], "egg_uuid": state["eggs"][egg],
        "backup_configuration_uuid": None, "allocation_uuid": allocation["uuid"], "allocation_uuids": [],
        "start_on_completion": False, "skip_installer": True, "external_id": None,
        "name": name, "description": None,
        "limits": {"cpu": 400, "memory": 4096, "memory_overhead": 0, "swap": 0, "disk": 20480, "io_weight": None},
        "pinned_cpus": [], "startup": STARTUP.get(egg, STARTUP["paper"]), "image": images.get(egg, IMAGES[image]),
        "timezone": None, "trash": trash, "hugepages_passthrough_enabled": False, "kvm_passthrough_enabled": False,
        "feature_limits": {"allocations": 1, "databases": 0, "backups": 0, "schedules": 0}, "variables": [],
    })["server"]
    folder(made["uuid"]).mkdir(parents=True, exist_ok=True)
    fake("server", uuid=made["uuid"], state="offline", trash=not (trash and trash.get("retention") == 0))
    return made


def folder(uuid):
    return NODE_DIR / uuid


def write(uuid, relative, content=b"", size=None): # puts a file in a server's folder, size fills it with that many bytes
    path = folder(uuid) / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    if size is not None:
        chunk = os.urandom(1 << 16)
        with open(path, "wb") as handle:
            left = size
            while left > 0:
                handle.write(chunk[:left])
                left -= min(left, len(chunk))
    else:
        path.write_bytes(content if isinstance(content, bytes) else content.encode())
    return path


def lived_in(uuid, level="world", bukkit=True): # makes a server folder look used: worlds, plugins, configs, logs, random files
    write(uuid, "server.properties", f"level-name={level}\nmotd=A Minecraft Server\nserver-port=25565\n")
    write(uuid, "eula.txt", "eula=true\n")
    write(uuid, "ops.json", "[]")
    write(uuid, "whitelist.json", "[]")
    write(uuid, "banned-players.json", "[]")
    write(uuid, "banned-ips.json", "[]")
    write(uuid, "usercache.json", "[]")
    write(uuid, f"{level}/level.dat", size=2300)
    write(uuid, f"{level}/region/r.0.0.mca", size=7 * 1024 * 1024)
    write(uuid, f"{level}/region/r.0.-1.mca", size=5 * 1024 * 1024)
    write(uuid, f"{level}/playerdata/069a79f4-44e9-4726-a5be-fca90e38aaf5.dat", size=4100)
    if bukkit:
        write(uuid, f"{level}_nether/level.dat", size=2300)
        write(uuid, f"{level}_nether/DIM-1/region/r.0.0.mca", size=3 * 1024 * 1024)
        write(uuid, f"{level}_the_end/level.dat", size=2300)
        write(uuid, f"{level}_the_end/DIM1/region/r.0.0.mca", size=1024 * 1024)
        write(uuid, "plugins/EssentialsX-2.21.0.jar", size=1_400_000)
        write(uuid, "plugins/LuckPerms-Bukkit-5.4.150.jar", size=1_500_000)
        write(uuid, "plugins/Essentials/config.yml", "ops-name-color: '4'\n")
        write(uuid, "plugins/LuckPerms/luckperms-h2-v2.mv.db", size=180_000)
        write(uuid, "bukkit.yml", "settings:\n  allow-end: true\n")
        write(uuid, "spigot.yml", "settings:\n  bungeecord: false\n")
        write(uuid, "config/paper-global.yml", "_version: 29\n")
    write(uuid, "logs/latest.log", "[12:00:00] [Server thread/INFO]: Done (11.2s)!\n" * 400)
    write(uuid, "logs/2026-12-01-1.log.gz", size=48_000)
    write(uuid, "crash-reports/crash-2026-11-30_19.02.11-server.txt", "---- Minecraft Crash Report ----\n")
    write(uuid, "notes.txt", "seed 8091667 has a village at spawn\n")
    write(uuid, "world-backup-november.zip", size=6 * 1024 * 1024)
    subprocess.run(["chown", "-R", "1000:1000", str(folder(uuid))], check=False)


# installs
def run_install(uuid, network=True, report=True, memory="2g"): # runs the install the panel last sent to the fake node for this server like a node would, then has the fake node report the result. returns the script's exit code + output, or None if no install is waiting
    install = fake("install", uuid=uuid)["install"]
    if not install or not install.get("installation_script"):
        return None
    script = install["installation_script"]
    staging = Path("/opt/mci-sandbox") / ("rig-install-" + uuidlib.uuid4().hex[:8])
    staging.mkdir(mode=0o755)
    (staging / "install.sh").write_text(script["script"])
    for name in ("status", "progress"):
        (staging / name).write_text("")
        os.chmod(staging / name, 0o666)
    command = [
        "docker", "run", "--rm", "--name", "mci-rig-" + uuidlib.uuid4().hex[:8], "--hostname", "installer",
        "--memory", memory, "--cpus", "3", "--pids-limit", "2048", "--security-opt", "no-new-privileges",
        "--tmpfs", "/tmp:rw,exec,nosuid,size=100M",
        "--tmpfs", "/mnt/server/.trash:ro,nosuid,nodev,noexec,size=1k",
        "-v", f"{folder(uuid)}:/mnt/server", "-v", f"{staging}:/mnt/install",
        "-e", "INSTALL_STATUS_FILE=/mnt/install/status", "-e", "INSTALL_PROGRESS_FILE=/mnt/install/progress",
    ]
    if not network:
        command += ["--network", "none"]
    elif isinstance(network, str):
        command += ["--network", network] # a named network, the test panel's own, for installs that ask the panel stuff
    for key, value in (script.get("environment") or {}).items():
        command += ["-e", f"{key}={value}"]
    if sandbox.BORROW_HOST_PYTHON:
        command += ["-v", "/usr:/usr:ro", "-v", "/etc/ssl:/etc/ssl:ro", sandbox.SANDBOX_IMAGE] # until the real install image is on this host: one that is, with the host's python
    else:
        command += [script["container_image"]]
    command += [script["entrypoint"], "/mnt/install/install.sh"]
    started = time.time()
    done = subprocess.run(command, capture_output=True, text=True, errors="replace")
    result = {
        "exit": done.returncode,
        "seconds": round(time.time() - started, 1),
        "output": (done.stdout + done.stderr).splitlines(),
        "status": (staging / "status").read_text().strip(),
        "image": script["container_image"],
        "entrypoint": script["entrypoint"],
        "environment": script.get("environment") or {},
        "script": script["script"],
        "start_on_completion": install["start_on_completion"],
        "truncate_directory": install["truncate_directory"],
    }
    subprocess.run(["rm", "-rf", str(staging)])
    if report:
        result["reported"] = fake("finish", uuid=uuid, successful=done.returncode == 0)
        time.sleep(0.6) # the panel acts on the report in the background
    return result


def clean(): # undoes everything the suites made on the throwaway panel and this machine
    import shutil

    if (NODE_DIR.parent / "wings" / "state.json").exists():
        raise SystemExit("the private Wings is still up: run `python3 tests/realnode.py down` first")
    if STATE.exists():
        state = json.loads(STATE.read_text())
        a = admin()

        def gone(what, status, text):
            print(f"  {what}: {'removed' if status in (200, 204, 404) else f'{status} {text[:160]}'}")

        removed = 0
        for _ in range(50): # a page at a time until there's none left
            listed = a.get(f"/api/admin/nodes/{state['node']}/servers?per_page=100")[1] or {}
            servers = (listed.get("servers") or {}).get("data", [])
            if not servers:
                break
            for server in servers:
                status, _, text = a.delete(f"/api/admin/servers/{server['uuid']}", {"force": True, "delete_backups": True})
                if status in (200, 204, 404):
                    removed += 1
                else:
                    print(f"  server {server['name']}: {status} {text[:160]}")
            time.sleep(1)
        print(f"  servers on the stand-in node: {removed} removed")
        status, _, text = a.delete(f"/api/admin/nodes/{state['node']}")
        gone("stand-in node", status, text)
        locations = (a.get("/api/admin/locations?per_page=100")[1] or {}).get("locations", {}).get("data", [])
        for location in locations:
            if location.get("name") == f"MCI {state['run']}":
                status, _, text = a.delete(f"/api/admin/locations/{location['uuid']}")
                gone("location", status, text)
        for name, uuid in state["eggs"].items():
            status, _, text = a.delete(f"/api/admin/nests/{state['nest']}/eggs/{uuid}")
            gone(f"server type {name}", status, text)
        status, _, text = a.delete(f"/api/admin/nests/{state['nest']}")
        gone("server type group", status, text)
        for name, user in state["users"].items():
            status, _, text = a.delete(f"/api/admin/users/{user['uuid']}")
            gone(f"user {name}", status, text)
        current = (a.get(EXT)[1] or {}).get("settings") # whatever the suites stored in our settings
        if current:
            body = {key: current[key] for key in (
                "versions_enabled", "modpacks_enabled", "mods_enabled", "plugins_enabled", "mcjars_url",
                "installer_image", "user_agent", "hidden_types", "allow_permanent_delete", "hidden_providers",
                "own_packs_enabled", "mod_check", "mods_always_kept", "mods_always_removed",
            ) if key in current}
            body.update({"curseforge_key": "", "panel_url": ""}) # empty key removes the stored one
            status, _, text = a.put(EXT, body)
            print(f"  stored CurseForge key and panel address: {'cleared' if status == 200 else f'{status} {text[:200]}'}")
    for name in (FAKE_NAME, "mci-browser", "mci-dev"):
        if docker("rm", "-f", name, check=False).returncode == 0:
            print(f"  container {name}: removed")
    shutil.rmtree(NODE_DIR.parent, ignore_errors=True)
    print(f"  {NODE_DIR.parent}: {'still there' if NODE_DIR.parent.exists() else 'removed'}")


if __name__ == "__main__":
    command = sys.argv[1] if len(sys.argv) > 1 else "info"
    if command == "clean":
        clean()
        sys.exit(0)
    if command in ("up", "restart"):
        made = up(force=command == "restart")
        print(json.dumps({k: v for k, v in made.items() if k not in ("token", "password")}, indent=1))
    elif command == "down":
        docker("rm", "-f", FAKE_NAME, check=False)
    else:
        made = load()
        print(json.dumps({k: v for k, v in made.items() if k not in ("token", "password")}, indent=1))
