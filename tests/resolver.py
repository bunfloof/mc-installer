#!/usr/bin/env python3
# stand-in for the panel's cf lookup so pack installs run in the sandbox without a panel. same tiny protocol as the panel's route (see backend/src/packs/resolve.rs): the script posts {ticket, action, ...} and gets file facts back. key comes from keyfile.py, never printed. tests/packs.py starts/stops it on its own
# usage: resolver.py (listens on 172.17.0.1:18091 until stopped)

import json
import sys
import threading
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
from keyfile import KEY_FILE # noqa: E402
ADDRESS = ("172.17.0.1", 18091)
TICKET = "sandbox-ticket"
UA = "minecraft-server-installer/dev"
KINDS = {6: "mod", 12: "resourcepack", 6552: "shader", 6945: "datapack", 17: "world"}


def curseforge(path, body):
    request = urllib.request.Request(
        "https://api.curseforge.com" + path,
        data=json.dumps(body).encode(),
        headers={"x-api-key": KEY_FILE.read_text().strip(), "Content-Type": "application/json", "Accept": "application/json", "User-Agent": UA},
    )
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)["data"]


def sides(game_versions):
    client, server = "Client" in game_versions, "Server" in game_versions
    return "both" if client and server else "client" if client else "server" if server else "unknown"


def describe(file, project):
    project = project or {}
    sha1 = next((item["value"] for item in file.get("hashes") or [] if item.get("algo") == 1), None)
    site = (project.get("links") or {}).get("websiteUrl")
    return {
        "project": file["modId"],
        "file": file["id"],
        "name": file.get("fileName"),
        "url": file.get("downloadUrl") or None,
        "sha1": sha1,
        "size": file.get("fileLength"),
        "kind": KINDS.get(project.get("classId"), "other"),
        "sides": sides(file.get("gameVersions") or []),
        "slug": project.get("slug"),
        "title": project.get("name"),
        "page": f"{site}/files/{file['id']}" if site else None,
        "needs": [item["modId"] for item in file.get("dependencies") or [] if item.get("relationType") == 3],
    }


def projects_of(ids):
    found = {}
    ids = sorted(set(ids))
    for start in range(0, len(ids), 1000):
        for item in curseforge("/v1/mods", {"modIds": ids[start : start + 1000], "filterPcOnly": True}):
            found[item["id"]] = item
    return found


def answer(request):
    if request.get("ticket") != TICKET:
        return 403, {"errors": ["this install's ticket is not valid (any more)"]}
    if request.get("action") == "files":
        pairs = [(int(project), int(file)) for project, file in request.get("files") or []][:500]
        files = curseforge("/v1/mods/files", {"fileIds": [file for _project, file in pairs]}) if pairs else []
        projects = projects_of([file["modId"] for file in files])
        known = {file["id"] for file in files}
        return 200, {
            "files": [describe(file, projects.get(file["modId"])) for file in files],
            "missing": [[project, file] for project, file in pairs if file not in known],
        }
    if request.get("action") == "fingerprints":
        prints = [int(value) for value in request.get("fingerprints") or []][:200]
        matches = curseforge("/v1/fingerprints/432", {"fingerprints": prints}).get("exactMatches") or [] if prints else []
        projects = projects_of([match["file"]["modId"] for match in matches])
        return 200, {
            "files": [
                {**describe(match["file"], projects.get(match["file"]["modId"])), "fingerprint": match["file"].get("fileFingerprint")}
                for match in matches
            ]
        }
    return 400, {"errors": ["unknown action"]}


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        try:
            body = json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)))
            status, result = answer(body)
        except Exception as error: # test helper, just say what broke
            status, result = 500, {"errors": [f"resolver: {type(error).__name__}: {error}"]}
        data = json.dumps(result).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass


def start(): # starts it in the background, returns what a plan's "panel" entry needs
    server = ThreadingHTTPServer(ADDRESS, Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return {"url": f"http://{ADDRESS[0]}:{ADDRESS[1]}/", "ticket": TICKET}


if __name__ == "__main__":
    print(start(), file=sys.stderr)
    threading.Event().wait()
