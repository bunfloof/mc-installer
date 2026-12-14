#!/usr/bin/env python3
# a private real wings for the throwaway panel. lives under /opt/mci-sandbox/wings, runs a COPY of the wings binary (the test panel must never be able to replace prod's), only listens on the test panel's docker bridge, no sftp, containers on the test network only
# usage: realnode.py up (registers a node + starts wings) | realnode.py down (deletes its servers + the node, stops wings, removes everything it brought)

import json
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rig # noqa: E402

HOME = Path("/opt/mci-sandbox/wings")
STATE = HOME / "state.json"
UNIT = "mci-test-wings"
NETWORK = "calagopus-theme-test_default"
PORT = 18082
PORTS = list(range(35565, 35575))


def run(*command, check=True):
    return subprocess.run(command, capture_output=True, text=True, check=check)


def bridge_address():
    out = run("docker", "network", "inspect", NETWORK, "--format", "{{range .IPAM.Config}}{{.Gateway}}{{end}}").stdout.strip()
    if not out:
        raise SystemExit(f"the Docker network {NETWORK} has no gateway address")
    return out


def images():
    out = run("docker", "images", "--format", "{{.Repository}}:{{.Tag}}").stdout.split()
    return sorted(set(name for name in out if "<none>" not in name))


def load():
    return json.loads(STATE.read_text())


def up():
    if STATE.exists():
        raise SystemExit("already up; run 'down' first")
    state = rig.up()
    a = rig.admin()
    address = bridge_address()
    HOME.mkdir(parents=True, exist_ok=True)
    (HOME / "images-before.json").write_text(json.dumps(images()))
    shutil.copy2("/usr/local/bin/wings", HOME / "wings")

    location = a.must("POST", "/api/admin/locations", {"name": "MCI real node", "description": None, "flag": None, "backup_configuration_uuid": None})["location"]
    node = a.must("POST", "/api/admin/nodes", {
        "location_uuid": location["uuid"], "backup_configuration_uuid": None, "name": "mci-real-wings",
        "description": "private Wings for the Minecraft installer tests", "deployment_enabled": True,
        "maintenance_enabled": False, "public_url": None, "url": f"http://{address}:{PORT}",
        "sftp_host": None, "sftp_port": 2029, "memory": 68719476736, "disk": 214748364800,
    })["node"]
    a.must("POST", f"/api/admin/nodes/{node['uuid']}/allocations", {"ip": address, "ip_alias": None, "ports": PORTS})
    STATE.write_text(json.dumps({"node": node["uuid"], "location": location["uuid"], "address": address, "rig": state["run"]}, indent=1))
    token = a.must("GET", f"/api/admin/nodes/{node['uuid']}/token")
    token_id, secret = token["token_id"], token["token"]

    config = HOME / "config.yml"
    config.write_text(f"""debug: false
uuid: {node['uuid']}
token_id: {token_id}
token: {secret}
api:
  host: "{address}"
  port: {PORT}
  ssl:
    enabled: false
system:
  root_directory: {HOME}/root
  log_directory: {HOME}/logs
  data: {HOME}/volumes
  archive_directory: {HOME}/archives
  backup_directory: {HOME}/backups
  tmp_directory: {HOME}/tmp
  username: pterodactyl
  timezone: US/Central
  passwd:
    enabled: false
    directory: {HOME}/etc
  sftp:
    enabled: false
    bind_address: "127.0.0.1"
    bind_port: 2029
docker:
  network:
    interface: "{address}"
    name: {NETWORK}
    mode: {NETWORK}
  firewall:
    backend: disabled
remote: http://127.0.0.1:8010
allowed_origins:
- http://web:8000
- http://127.0.0.1:8010
ignore_panel_config_updates: true
ignore_panel_wings_upgrades: true
""")
    config.chmod(0o600)

    run("systemd-run", "--unit", UNIT, "--collect", "--property=KillMode=process", "--property=LimitNOFILE=4096",
        str(HOME / "wings"), "--config", str(config), "--no-setup")
    for _ in range(60):
        time.sleep(1)
        try:
            request = urllib.request.Request(f"http://{address}:{PORT}/api/system", headers={"Authorization": f"Bearer {secret}"})
            with urllib.request.urlopen(request, timeout=3) as response:
                told = json.loads(response.read())
                print("Wings is up:", told.get("version"), "on", f"{address}:{PORT}")
                return
        except Exception as error: # noqa: BLE001
            last = error
    print(run("journalctl", "-u", UNIT, "-n", "30", "--no-pager", check=False).stdout[-3000:])
    raise SystemExit(f"Wings did not come up: {last}")


def down():
    a = rig.admin()
    state = load() if STATE.exists() else None
    uuids = []
    if state:
        listed = a.must("GET", f"/api/admin/nodes/{state['node']}/servers?per_page=100")["servers"]["data"]
        for server in listed:
            uuids.append(server["uuid"])
            status, _, text = a.delete(f"/api/admin/servers/{server['uuid']}", {"force": True, "delete_backups": True})
            print("deleted server", server["name"], status, "" if status == 200 else text[:200])
        time.sleep(3)
    run("systemctl", "stop", UNIT, check=False)
    for uuid in uuids:
        for name in (uuid, f"{uuid}_installer"):
            run("docker", "rm", "-f", name, check=False)
    if state:
        status, _, text = a.delete(f"/api/admin/nodes/{state['node']}")
        print("deleted node", status, "" if status == 200 else text[:200])
        status, _, text = a.delete(f"/api/admin/locations/{state['location']}")
        print("deleted location", status, "" if status == 200 else text[:200])
    before = HOME / "images-before.json"
    if before.exists():
        for name in sorted(set(images()) - set(json.loads(before.read_text()))):
            print("removing image", name, run("docker", "rmi", name, check=False).returncode)
    shutil.rmtree(HOME, ignore_errors=True)
    print("left under", HOME, ":", HOME.exists())


if __name__ == "__main__":
    {"up": up, "down": down}[sys.argv[1]]()
