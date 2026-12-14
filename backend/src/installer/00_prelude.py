#!/usr/bin/env python3
# Minecraft installer for the Calagopus panel (com.foxomy.minecraft).
#
# Where this runs: on the game node, inside a short-lived container that the node software
# (Wings) starts for one server. The only thing of the server it can see is that server's own
# folder, mounted at /mnt/server. It has no panel login, no API keys and no other server's
# files. The panel decides WHAT to install and hands it over as a "plan" (a JSON document);
# this script only carries the plan out.
#
# The parts of this script are separate files in backend/src/installer/ and are joined in
# file-name order into one script when the extension is built (see backend/src/script.rs).
# They share one namespace, so a later part can use everything an earlier part defines.
#
# Rules every part follows:
#   - Nothing in the server folder is changed until everything needed has been downloaded
#     and checked. Downloads and unpacking happen in a private work folder first.
#   - Only the files the plan lists (and the customer saw on screen) are ever removed.
#   - Every path that comes from a pack, an archive or the plan is checked before use.
#   - Downloads only go to https addresses on the public internet, and platform files only
#     to the platform's own hosts.
#   - Standard library only: the container image needs nothing but Python 3.11 or newer.

import base64
import concurrent.futures
import contextlib
import fnmatch
import gzip
import hashlib
import http.client
import io
import ipaddress
import json
import os
import re
import shutil
import socket
import ssl
import stat
import struct
import subprocess
import sys
import tarfile
import threading
import time
import tomllib
import urllib.parse
import zipfile
from pathlib import Path, PurePosixPath

os.umask(0o022) # normal perms for what we create (the wrapper used a private umask for the script + plan)

ROOT = Path(os.environ.get("MCI_ROOT", "/mnt/server")) # tests point MCI_ROOT elsewhere

WORK_NAME = ".mcinstaller" # our folder in the server: install record, last report, and the work dir while installing. packs/archives never get to write here
WORK = ROOT / WORK_NAME
STATE_FILE = WORK / "state.json"
REPORT_FILE = WORK / "last-install.json"
CACHE_DIR = WORK / "cache"

RESERVED_TOP = {WORK_NAME, ".trash"} # ours and the panel's

USER_AGENT = os.environ.get("MCI_USER_AGENT", "minecraft-server-installer")

PROGRESS_FILE = os.environ.get("INSTALL_PROGRESS_FILE", "") # wings tells us where to write progress + the failure reason
STATUS_FILE = os.environ.get("INSTALL_STATUS_FILE", "")

KB = 1024
MB = 1024 * KB
GB = 1024 * MB


class Fail(Exception):
    """Message gets shown to the customer."""


class Unsafe(Fail):
    """Path, link or address that isn't allowed."""


_print_lock = threading.Lock()


def say(message=""): # one console line
    with _print_lock:
        print(message, flush=True)


def note(message):
    say(f"  {message}")


def warn(message):
    say(f"  ! {message}")
    REPORT["warnings"].append(str(message))


def heading(message):
    say("")
    say(f"== {message}")


def human_size(count):
    count = float(max(0, count))
    for unit in ("bytes", "KB", "MB", "GB"):
        if count < 1024 or unit == "GB":
            if unit == "bytes":
                return f"{int(count)} bytes"
            return f"{count:.1f} {unit}" if count < 100 else f"{count:.0f} {unit}"
        count /= 1024
    return f"{count:.1f} GB"


def plural(count, word, many=None):
    return f"{count:,} {word if count == 1 else (many or word + 's')}"


REPORT = {"phase": "preparing", "warnings": [], "missing": [], "client_mods": [], "notes": [], "failure": None} # goes to REPORT_FILE. phase = how far a failed install got: 'preparing' = server folder untouched (panel restores the trash), 'applying' = files are changing


class Progress: # progress bar above the console. stage() starts a stage (each gets a share of the bar), update() moves within it. wings reads the last line twice a second so we only write a few times a sec
    def __init__(self):
        self._stages = []
        self._index = -1
        self._last_write = 0.0
        self._last_line = ""
        self._lock = threading.Lock()

    def plan(self, stages): # stages = [(name, weight)], weights are relative
        total = float(sum(weight for _, weight in stages)) or 1.0
        start = 0.0
        self._stages = []
        for name, weight in stages:
            self._stages.append((name, start / total, weight / total))
            start += weight
        self._index = -1

    def stage(self, name, label):
        for index, (stage_name, _, _) in enumerate(self._stages):
            if stage_name == name:
                self._index = index
                break
        self.update(0.0, label, force=True)

    def update(self, fraction, label, force=False):
        if not PROGRESS_FILE or self._index < 0:
            return
        _, start, share = self._stages[self._index]
        percent = int(round((start + share * min(1.0, max(0.0, fraction))) * 100))
        line = f"{min(100, max(0, percent))} {_one_line(label, 200)}"
        now = time.monotonic()
        with self._lock:
            if line == self._last_line or (not force and now - self._last_write < 0.3):
                return
            self._last_write = now
            self._last_line = line
            try:
                with open(PROGRESS_FILE, "w", encoding="utf-8") as handle:
                    handle.write(line + "\n")
            except OSError:
                pass

    def done(self, label):
        if PROGRESS_FILE:
            try:
                with open(PROGRESS_FILE, "w", encoding="utf-8") as handle:
                    handle.write(f"100 {_one_line(label, 200)}\n")
            except OSError:
                pass


PROGRESS = Progress()


def _one_line(text, limit):
    text = "".join(ch if ch.isprintable() else " " for ch in str(text))
    return " ".join(text.split())[:limit]


def report_failure(reason): # the panel shows this line to the customer
    if not STATUS_FILE:
        return
    try:
        with open(STATUS_FILE, "w", encoding="utf-8") as handle:
            handle.write(_one_line(reason, 250) + "\n")
    except OSError:
        pass
