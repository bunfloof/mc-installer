#!/usr/bin/env python3
# runs the installer like wings does, no node needed. install: the same script the panel would send, in a throwaway container that only sees /mnt/server + /mnt/install, same layout/limits/tmpfs as wings 1.2.11 (setup_installation_process). boot: starts the result in a java image with an egg's start cmd and waits for "Done". keep server folders under /opt/mci-sandbox, never /tmp (ram)
# usage: sandbox.py install <plan.json> <server folder> [--memory 2g] | sandbox.py boot <server folder> --java 21 [--startup '<start command>'] [--memory 4g]

import argparse
import base64
import gzip
import json
import os
import shlex
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
PARTS = HERE.parent / "backend" / "src" / "installer"

SANDBOX_IMAGE = os.environ.get("MCI_SANDBOX_IMAGE", "ghcr.io/ptero-eggs/installers:debian") # default image is python:3.13-slim, until that's on this host we borrow the host's python inside an image that's already here
BORROW_HOST_PYTHON = os.environ.get("MCI_SANDBOX_IMAGE") is None


def installer_source(): # all parts joined in file name order, same as backend/src/script.rs
    return "\n".join(path.read_text() for path in sorted(PARTS.glob("*.py")))


def wrapper(plan): # the shell script wings runs, mirrors backend/src/script.rs
    packed = base64.b64encode(gzip.compress(json.dumps(plan).encode())).decode()
    lines = "\n".join(packed[i : i + 76] for i in range(0, len(packed), 76))
    source = installer_source()
    assert "MCI_SCRIPT_END" not in source
    return (
        "#!/bin/sh\n"
        "set -e\n"
        "umask 077\n"
        "mkdir -p /mci\n"
        "cat > /mci/installer.py <<'MCI_SCRIPT_END'\n"
        f"{source}\n"
        "MCI_SCRIPT_END\n"
        "cat > /mci/plan <<'MCI_PLAN_END'\n"
        f"{lines}\n"
        "MCI_PLAN_END\n"
        "exec env -i PATH=\"$PATH\" MCI_PLAN_FILE=/mci/plan "
        "INSTALL_STATUS_FILE=\"$INSTALL_STATUS_FILE\" INSTALL_PROGRESS_FILE=\"$INSTALL_PROGRESS_FILE\" "
        "python3 -I /mci/installer.py\n"
    )


def run_install(plan, server, memory="2g", environment=None, quiet=False):
    server = Path(server).resolve()
    server.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix="mci-install-", dir="/opt/mci-sandbox"))
    os.chmod(staging, 0o755)
    (staging / "install.sh").write_text(wrapper(plan))
    for name in ("status", "progress"):
        (staging / name).write_text("")
        os.chmod(staging / name, 0o666)
    name = "mci-sbx-" + uuid.uuid4().hex[:8]
    command = [
        "docker", "run", "--rm", "--name", name, "--hostname", "installer",
        "--memory", memory, "--cpus", "3", "--pids-limit", "2048",
        "--security-opt", "no-new-privileges",
        "--tmpfs", "/tmp:rw,exec,nosuid,size=100M",
        "--tmpfs", "/mnt/server/.trash:ro,nosuid,nodev,noexec,size=1k",
        "-v", f"{server}:/mnt/server", "-v", f"{staging}:/mnt/install",
        "-e", "INSTALL_STATUS_FILE=/mnt/install/status",
        "-e", "INSTALL_PROGRESS_FILE=/mnt/install/progress",
    ]
    for key, value in (environment or {}).items():
        command += ["-e", f"{key}={value}"]
    if BORROW_HOST_PYTHON:
        command += ["-v", "/usr:/usr:ro", "-v", "/etc/ssl:/etc/ssl:ro"]
    command += [SANDBOX_IMAGE, "/bin/sh", "/mnt/install/install.sh"]
    started = time.time()
    output = []
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    for line in process.stdout:
        output.append(line.rstrip("\n"))
        if not quiet:
            print(line, end="", flush=True)
    code = process.wait()
    result = {
        "exit": code,
        "seconds": round(time.time() - started, 1),
        "status": (staging / "status").read_text().strip(),
        "progress": (staging / "progress").read_text().strip(),
        "output": output,
    }
    subprocess.run(["rm", "-rf", str(staging)])
    return result


STARTUPS = {
    "vanilla": "java -Xms128M -XX:MaxRAMPercentage=95.0 -jar {{SERVER_JARFILE}}", # start cmds of our mc eggs (copied from prod 2026-12-10)
    "forge": 'java -Xms128M -XX:MaxRAMPercentage=95.0 -Dterminal.jline=false -Dterminal.ansi=true $( [[  ! -f unix_args.txt ]] && printf %s "-jar {{SERVER_JARFILE}}" || printf %s "@unix_args.txt" )',
    "neoforge": "java -Xms128M -XX:MaxRAMPercentage=95.0 -Dterminal.jline=false -Dterminal.ansi=true @unix_args.txt",
    "curseforge": 'java $([[ -f user_jvm_args.txt ]] && printf %s "@user_jvm_args.txt") -Xms128M -Xmx{{SERVER_MEMORY}}M -Dterminal.jline=false -Dterminal.ansi=true $([[ ! -f unix_args.txt ]] && printf %s "-jar `cat .serverjar`" || printf %s "@unix_args.txt")',
}


def run_boot(server, java, startup="vanilla", memory="4g", timeout=600, jar="server.jar", quiet=False): # starts the server like the panel would and waits for 'Done', returns a result dict
    server = Path(server).resolve()
    (server / "eula.txt").write_text("eula=true\n")
    subprocess.run(["chown", "-R", "1000:1000", str(server)], check=True)
    command_line = STARTUPS.get(startup, startup)
    megabytes = int(memory[:-1]) * 1024 if memory.endswith("g") else int(memory[:-1])
    command_line = command_line.replace("{{SERVER_JARFILE}}", jar).replace("{{SERVER_MEMORY}}", str(megabytes))
    name = "mci-boot-" + uuid.uuid4().hex[:8]
    command = [
        "docker", "run", "--rm", "-i", "--name", name, "--memory", memory, "--cpus", "4",
        "--pids-limit", "4096", "--security-opt", "no-new-privileges", "--cap-drop", "ALL",
        "-u", "1000:1000", "-e", "HOME=/home/container", "-w", "/home/container",
        "-v", f"{server}:/home/container",
        "--entrypoint", "/bin/bash", f"ghcr.io/pterodactyl/yolks:java_{java}",
        "-c", command_line,
    ]
    started = time.time()
    lines = []
    done = False
    process = subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace"
    )
    os.set_blocking(process.stdout.fileno(), False)
    buffer = ""
    while True:
        if process.poll() is not None:
            break
        if time.time() - started > timeout:
            break
        try:
            chunk = process.stdout.read()
        except (BlockingIOError, TypeError):
            chunk = None
        if not chunk:
            time.sleep(0.5)
            continue
        buffer += chunk
        while "\n" in buffer:
            line, buffer = buffer.split("\n", 1)
            lines.append(line)
            if not quiet:
                print(line, flush=True)
            if 'For help, type "help"' in line or ("Done (" in line and "help" in line):
                done = True
        if done:
            break
    seconds = round(time.time() - started, 1)
    if process.poll() is None:
        try:
            process.stdin.write("stop\n")
            process.stdin.flush()
            process.wait(timeout=60)
        except Exception:
            pass
    subprocess.run(["docker", "rm", "-f", name], capture_output=True)
    return {"done": done, "seconds": seconds, "exit": process.poll(), "tail": lines[-40:], "command": command_line}


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="action", required=True)
    install = sub.add_parser("install")
    install.add_argument("plan")
    install.add_argument("server")
    install.add_argument("--memory", default="2g")
    boot = sub.add_parser("boot")
    boot.add_argument("server")
    boot.add_argument("--java", required=True)
    boot.add_argument("--startup", default="vanilla")
    boot.add_argument("--memory", default="4g")
    boot.add_argument("--timeout", type=int, default=600)
    boot.add_argument("--jar", default="server.jar")
    arguments = parser.parse_args()
    if arguments.action == "install":
        plan = json.loads(Path(arguments.plan).read_text())
        result = run_install(plan, arguments.server, arguments.memory)
        print(json.dumps({key: value for key, value in result.items() if key != "output"}, indent=1))
        sys.exit(0 if result["exit"] == 0 else 1)
    result = run_boot(arguments.server, arguments.java, arguments.startup, arguments.memory, arguments.timeout, arguments.jar)
    print(json.dumps({key: value for key, value in result.items() if key != "tail"}, indent=1))
    if not result["done"]:
        print("\n".join(result["tail"]))
    sys.exit(0 if result["done"] else 1)


if __name__ == "__main__":
    main()
