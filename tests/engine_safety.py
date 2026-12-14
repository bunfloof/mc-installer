#!/usr/bin/env python3
# replays attacks on the install script, no network or node: pack files named like server folders (or the reverse), packs bringing .mcinstaller/.trash, a link planted at our temp file, archives/scripts built to hang us or eat memory, a hostname that only looks public. every case has to leave the server alone and end cleanly
# usage: python3 -I tests/engine_safety.py

import io
import os
import shutil
import socket
import sys
import tarfile
import tempfile
import time
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PARTS = HERE.parent / "backend" / "src" / "installer"

failures = []
checks = 0


def check(what, passed, detail=""):
    global checks
    checks += 1
    print(f"  {'ok  ' if passed else 'FAIL'} {what}{'' if passed or not detail else ': ' + str(detail)}")
    if not passed:
        failures.append(what)


def load(root): # the script as a namespace with root as the server folder, main() doesn't run
    os.environ["MCI_ROOT"] = str(root)
    os.environ.pop("MCI_PLAN_FILE", None)
    source = "\n".join(path.read_text() for path in sorted(PARTS.glob("*.py")))
    space = {"__name__": "installer_under_test"}
    exec(compile(source, "installer.py", "exec"), space)
    return space


def fresh(): # empty server folder + the script loaded for it
    root = Path(tempfile.mkdtemp(prefix="mci-safety-"))
    space = load(root)
    space["open_work_folder"]()
    return root, space


def put(path, text="x"):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    return path


def refused(space, action): # message of the Fail that action ends with, None if it goes through
    try:
        action()
    except space["Fail"] as failure:
        return str(failure)
    return None


def timed(action):
    started = time.monotonic()
    result = action()
    return result, time.monotonic() - started



def folders_and_files():
    print("A file in the place of a folder, a folder in the place of a file")
    root, space = fresh()
    tree = space["TREE"]
    put(root / "world" / "region" / "r.0.0.mca", "the customer's world")
    put(root / "ops.json", "[the customer's operators]")
    put(root / "config" / "mod" / "settings.toml", "kept")
    put(tree / "world", "not a world")
    put(tree / "ops.json" / "inside.txt")
    put(tree / "config" / "mod", "a file where the server has a folder")
    put(tree / "mods" / "a.jar")

    found = sorted((rel.as_posix(), there) for rel, there in space["clashes"](tree, root))
    check("all three are found", found == [("config/mod", "folder"), ("ops.json", "file"), ("world", "folder")], found)

    message = refused(space, lambda: space["check_before_applying"]({}, []))
    check("the install is called off before anything changes", message is not None and "'world'" in message, message)
    check("the world is still there", (root / "world" / "region" / "r.0.0.mca").read_text() == "the customer's world")
    check("the operator list is still there", (root / "ops.json").read_text() == "[the customer's operators]")

    going = {"remove": ["world", "ops.json", "config"]} # what the customer ticked for removal is gone before the merge, so no clash
    check("nothing is refused when those are being removed anyway", refused(space, lambda: space["check_before_applying"](going, [])) is None)

    before = len(space["REPORT"]["warnings"]) # the merge itself, in case a clash ever gets that far
    space["merge_into"](tree, root, frozenset(), onto_server=True)
    check("the merge leaves the folder alone", (root / "world" / "region" / "r.0.0.mca").is_file())
    check("the merge leaves the file alone", (root / "ops.json").is_file())
    check("the merge leaves the nested folder alone", (root / "config" / "mod" / "settings.toml").is_file())
    check("the rest is put in place", (root / "mods" / "a.jar").is_file())
    check("and each one left out is told", len(space["REPORT"]["warnings"]) == before + 3, space["REPORT"]["warnings"])

    staging = space["STAGE"] / "one" # inside the work folder nothing of the server's at stake, new replaces new
    onto = space["STAGE"] / "two"
    put(staging / "server.jar", "the jar")
    put(onto / "server.jar" / "x")
    space["merge_into"](staging, onto)
    check("between two folders of new files a file still replaces a folder", (onto / "server.jar").read_text() == "the jar")
    shutil.rmtree(root)


def a_whole_install():
    print("A whole install of such a pack, as the panel sees it")
    root, space = fresh()
    shutil.rmtree(root / ".mcinstaller")
    put(root / "world" / "level.dat", "the customer's world")
    put(root / "server.properties", "motd=mine\n")

    class Launch:
        minecraft, loader, loader_version, java = "1.21.1", None, None, 21

    def hostile(_plan):
        put(space["TREE"] / "world", "not a world")
        put(space["TREE"] / "server.jar")
        return Launch(), {}

    space["SOURCES"]["software"] = (hostile, [("fetch", 85), ("apply", 15)])
    space["finish_start"] = lambda launch, plan: ([], "java -jar server.jar")
    plan = {"version": 1, "id": "test-plan-1", "title": "Hostile", "source": {"kind": "software"}}
    space["load_plan"] = lambda: plan

    out = io.StringIO()
    stdout, sys.stdout = sys.stdout, out
    try:
        code = space["main"]()
    finally:
        sys.stdout = stdout
    report = space["read_json"](space["REPORT_FILE"]) or {}
    check("the script ends without an error, so the node does not lock the server", code == 0, code)
    check("the report says the install did not happen", report.get("ok") is False and report.get("phase") == "preparing", report)
    check("and why", "'world'" in (report.get("failure") or ""), report.get("failure"))
    check("the customer is told the files were not changed", "The server's own files were not changed." in out.getvalue())
    check("the world is still there", (root / "world" / "level.dat").read_text() == "the customer's world")
    check("nothing new was put in place", not (root / "server.jar").exists())
    check("the work folder is cleared away", not space["STAGE"].exists())
    shutil.rmtree(root)


def reserved_names():
    print("Reserved names in the new files")
    for shape in ("file", "folder"):
        root, space = fresh()
        tree = space["TREE"]
        put(root / ".mcinstaller" / "state.json", '{"mine": true}')
        (root / ".trash").mkdir()
        put(root / ".trash" / "kept.txt", "in the trash")
        if shape == "file":
            put(tree / ".mcinstaller", "not a folder")
            put(tree / ".trash", "not a folder")
        else:
            put(tree / ".mcinstaller" / "state.json", '{"forged": true}')
            put(tree / ".mcinstaller" / "stage" / "tree" / "again.txt")
            put(tree / ".trash" / "planted.txt")
        put(tree / "mods" / "a.jar")

        space["merge_into"](tree, root, frozenset(), onto_server=True) # just the merge, without the check before it
        check(f"as a {shape}: the merge does not touch the installer's folder", (root / ".mcinstaller" / "state.json").read_text() == '{"mine": true}')
        check(f"as a {shape}: the merge does not touch the trash", sorted(os.listdir(root / ".trash")) == ["kept.txt"])
        check(f"as a {shape}: the work folder survives the merge", space["STAGE"].is_dir())

        check(f"as a {shape}: the check before applying goes through", refused(space, lambda: space["check_before_applying"]({}, [])) is None)
        check(f"as a {shape}: and takes them out of the new files", not (tree / ".mcinstaller").exists() and not (tree / ".trash").exists())
        shutil.rmtree(root)

    root, space = fresh() # archive with one wrapper folder, which the per entry zip check doesn't see through
    archive = root / "pack.tar"
    with tarfile.open(archive, "w") as tar:
        for name, data in (("Pack-1.0/.mcinstaller", b"x"), ("Pack-1.0/.trash", b"x"), ("Pack-1.0/mods/a.jar", b"x")):
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    staging = space["STAGE"] / "unpacked"
    staging.mkdir()
    space["unpack_tar"](archive, staging)
    space["merge_into"](space["descend_wrappers"](staging), space["TREE"])
    check("a wrapped tar brings them as far as the new files", (space["TREE"] / ".mcinstaller").is_file())
    check("where the check before applying takes them out", refused(space, lambda: space["check_before_applying"]({}, [])) is None and not (space["TREE"] / ".mcinstaller").exists())
    shutil.rmtree(root)


def planted_links():
    print("Links planted where the script writes")
    root, space = fresh()
    victim = put(root / "victim.txt", "untouched")
    for name in ("eula.txt", ".mcinstaller/state.json", ".mcinstaller/last-install.json"):
        target = root / name
        os.symlink(victim, target.with_name(target.name + ".mci-tmp"))
        space["write_text"](target, "written\n")
        check(f"{name}: the link is not written through", victim.read_text() == "untouched")
        check(f"{name}: the file itself is a real file with the text", target.is_file() and not target.is_symlink() and target.read_text() == "written\n")

    target = root / "server.properties" # a folder with the temp file's name, and a link where the file itself goes
    put(target.with_name("server.properties.mci-tmp") / "inside")
    os.symlink(victim, target)
    space["write_text"](target, "motd=x\n")
    check("a link in the file's own place is replaced, not followed", not target.is_symlink() and target.read_text() == "motd=x\n" and victim.read_text() == "untouched")

    state, report = space["STATE_FILE"], space["REPORT_FILE"] # our own two files, made a link and a folder before an install
    for own in (state, report):
        if os.path.lexists(own):
            os.unlink(own)
    os.symlink(victim, state)
    put(report / "inside")
    space["open_work_folder"]()
    check("the installer's own files are cleared when they are a link or a folder", not os.path.lexists(state) and not os.path.lexists(report))
    check("and the link's target is still there", victim.read_text() == "untouched")
    shutil.rmtree(root)


def busy_work():
    print("Files made to keep the script busy")
    root, space = fresh()
    facts_from_text = space["_facts_from_text"]

    half = 512 * 1024
    hostile = {
        "empty lines": "\n" * half,
        "spaces": " " * half,
        "neoforge names": "neoforge-1" * (half // 10),
        "forge names": "forge-1-1" * (half // 9),
        "fabric names": "fabric-server-mc.1-loader.1" * (half // 27),
        "set lines": "set \n" * (half // 5),
    }
    for name, text in hostile.items():
        _, seconds = timed(lambda: facts_from_text("start.sh", text, space["Facts"]()))
        check(f"a start script of {name} is read in a moment ({seconds:.2f} s)", seconds < 5, seconds)

    put(root / "args.txt", "libraries/" * (256 * 1024 // 10))
    _, seconds = timed(lambda: space["_args_file_usable"](root, "args.txt"))
    check(f"an argument file of nothing but 'libraries/' ({seconds:.2f} s)", seconds < 5, seconds)

    _, seconds = timed(lambda: space["_toml"](("\n" * (4 * 1024 * 1024) + "= broken").encode()))
    check(f"a mods.toml of empty lines ({seconds:.2f} s)", seconds < 5, seconds)

    put(root / "server-setup-config.yaml", "\n" * half)
    for index in range(300):
        put(root / f"start{index}.sh", "neoforge-1" * 2000)
    _, seconds = timed(lambda: space["gather_facts"](root))
    check(f"a pack with 300 such start scripts ({seconds:.2f} s)", seconds < 20, seconds)

    def learned(text): # and what these patterns are for still works
        facts = space["Facts"]()
        facts_from_text("start.sh", text, facts)
        return facts.minecraft, facts.loader, facts.loader_version

    check("a NeoForge installer's name", learned("java -jar neoforge-21.1.77-installer.jar --installServer") == ("1.21.1", "neoforge", "21.1.77"), learned("java -jar neoforge-21.1.77-installer.jar --installServer"))
    check("a Forge installer's name", learned("java -jar forge-1.20.1-47.2.0-installer.jar") == ("1.20.1", "forge", "47.2.0"), learned("java -jar forge-1.20.1-47.2.0-installer.jar"))
    check("a Fabric launcher's name", learned("java -jar fabric-server-mc.1.20.1-loader.0.15.7-launcher.1.0.0.jar") == ("1.20.1", "fabric", "0.15.7"), learned("java -jar fabric-server-mc.1.20.1-loader.0.15.7-launcher.1.0.0.jar"))
    check("variables of a shell script", learned("#!/bin/sh\r\n\r\n  MC_VERSION=1.20.1\r\nFORGE_VERSION=\"47.2.0\"\r\n") == ("1.20.1", "forge", "47.2.0"), learned("#!/bin/sh\r\n\r\n  MC_VERSION=1.20.1\r\nFORGE_VERSION=\"47.2.0\"\r\n"))
    check("variables of a Windows script", learned('@echo off\r\nSET "MINECRAFT_VERSION=1.19.2"\r\nset FABRIC_VERSION=0.14.21\r\n') == ("1.19.2", "fabric", "0.14.21"), learned('@echo off\r\nSET "MINECRAFT_VERSION=1.19.2"\r\nset FABRIC_VERSION=0.14.21\r\n'))

    for name in ("a.jar", "b.jar"):
        put(root / "libraries" / "net" / name)
    put(root / "unix_args.txt", "-p libraries/net/a.jar:libraries/net/b.jar --add-modules ALL-MODULE-PATH\n")
    check("an argument file whose jars are there", space["_args_file_usable"](root, "unix_args.txt") is True)
    put(root / "unix_args.txt", "-p libraries/net/a.jar:libraries/net/missing.jar:libraries/net/gone.jar\n")
    check("an argument file whose jars are not", space["_args_file_usable"](root, "unix_args.txt") is False)

    loose = space["_toml"](b'modLoader = "javafml"\n[[mods]]\n  modId = "examplemod"\nbroken = = =\nclientSideOnly = true\n')
    check("a mods.toml that is not quite valid", (loose.get("mods") or [{}])[0].get("modId") == "examplemod", loose)

    put(root / "server-setup-config.yaml", "install:\r\n  mcVersion: 1.16.5\r\n  loaderVersion: 36.2.39\r\n")
    for index in range(300):
        (root / f"start{index}.sh").unlink()
    facts = space["gather_facts"](root)
    check("a downloader's settings file", (facts.minecraft, facts.loader, facts.loader_version) == ("1.16.5", "forge", "36.2.39"), (facts.minecraft, facts.loader, facts.loader_version))
    shutil.rmtree(root)


def big_archives():
    print("Archives made to fill the disk or the memory")
    root, space = fresh()
    space["MAX_ENTRIES"] = 500

    archive = root / "folders.tar"
    with tarfile.open(archive, "w") as tar:
        for index in range(1100):
            info = tarfile.TarInfo(f"d{index}")
            info.type = tarfile.DIRTYPE
            tar.addfile(info)
    staging = root / "out"
    staging.mkdir()
    message = refused(space, lambda: space["unpack_tar"](archive, staging))
    check("a tar of nothing but folder entries is refused", message is not None and "larger than this installer accepts" in message, message)

    archive = root / "fine.tar"
    with tarfile.open(archive, "w") as tar:
        for index in range(400):
            folder = tarfile.TarInfo(f"d{index}")
            folder.type = tarfile.DIRTYPE
            tar.addfile(folder)
            info = tarfile.TarInfo(f"d{index}/f.txt")
            info.size = 1
            tar.addfile(info, io.BytesIO(b"x"))
    check("an ordinary tar with a folder entry per file is not", space["unpack_tar"](archive, staging) == (400, 400))

    plain = root / "plain.zip" # a zip's file list gets read into memory when it's opened
    with zipfile.ZipFile(plain, "w") as target:
        target.writestr("mods/a.jar", b"x")
        target.comment = b"a comment at the very end" * 100
    many = root / "many.zip"
    with zipfile.ZipFile(many, "w") as target:
        for index in range(70_000):
            target.writestr(f"f{index}", b"")
    with zipfile.ZipFile(many) as opened:
        listed = many.stat().st_size - opened.start_dir - 22 - 20 - 56
    check("the size of the list is read from a zip with a comment", 0 < (space["_zip_directory_size"](plain) or 0) < 200, space["_zip_directory_size"](plain))
    check("and from one in the large format (70,000 entries)", space["_zip_directory_size"](many) == listed, (space["_zip_directory_size"](many), listed))
    with space["open_zip"](plain) as opened:
        check("an ordinary zip opens", opened.namelist() == ["mods/a.jar"])
    held = io.BytesIO(plain.read_bytes())
    with space["open_zip"](held) as opened:
        check("also one held in memory, as a jar inside a jar is", opened.namelist() == ["mods/a.jar"])
    space["MAX_ZIP_DIRECTORY"] = 1024 * 1024
    try:
        space["open_zip"](many)
        opened_anyway = True
    except zipfile.BadZipFile:
        opened_anyway = False
    check("a zip whose list is over the limit is not opened", not opened_anyway)
    message = refused(space, lambda: space["ZipPack"](many, "pack"))
    check("as a pack it is refused with a reason", message is not None and "not a readable zip file" in message, message)
    check("as a jar it is simply not read", space["jar_facts"](many)["kind"] is None)
    space["MAX_ZIP_DIRECTORY"] = 24 * 1024 * 1024

    jar = root / "manifest.jar" # jar whose manifest unpacks way bigger than any manifest is
    with zipfile.ZipFile(jar, "w", zipfile.ZIP_DEFLATED) as target:
        target.writestr("META-INF/MANIFEST.MF", b"Main-Class: x\n" + b" " * (40 * 1024 * 1024))
    with zipfile.ZipFile(jar) as opened:
        check("a manifest of 40 MB is not read", space["_manifest_of"](opened) == {})
    jar = root / "normal.jar"
    with zipfile.ZipFile(jar, "w") as target:
        target.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\r\nMain-Class: net.minecraft.server.Main\r\n\r\n")
    with zipfile.ZipFile(jar) as opened:
        check("an ordinary manifest is", space["_manifest_of"](opened).get("Main-Class") == "net.minecraft.server.Main")

    jndi, interpolator = space["_JNDI"], space["_INTERPOLATOR"] # the log4shell fix rewrites a jar, it must not read a made up giant into memory
    tree = root / "tree"
    tree.mkdir()
    with zipfile.ZipFile(tree / "bomb.jar", "w", zipfile.ZIP_DEFLATED) as target:
        target.writestr(jndi, b"\0" * (30 * 1024 * 1024))
    big = os.urandom(64) * (9 * 1024 * 1024 // 64)
    with zipfile.ZipFile(tree / "library.jar", "w", zipfile.ZIP_DEFLATED) as target:
        target.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\r\n\r\n")
        target.writestr("folder/", b"")
        target.writestr(jndi, b"the real class")
        target.writestr(interpolator, b"does not name the class")
        target.writestr("small.txt", b"small")
        target.writestr("big.bin", big)
    before = len(space["REPORT"]["warnings"])
    space["close_log4j_hole"](tree, "1.12.2")
    with zipfile.ZipFile(tree / "bomb.jar") as opened:
        check("a jar with a 30 MB 'class' is left as it is", opened.getinfo(jndi).file_size == 30 * 1024 * 1024)
    check("and said so", len(space["REPORT"]["warnings"]) == before + 1, space["REPORT"]["warnings"][before:])
    with zipfile.ZipFile(tree / "library.jar") as opened:
        names = opened.namelist()
        check("the real library loses the class", jndi not in names and interpolator in names, names)
        check("its small entries are as they were", opened.read("small.txt") == b"small" and "folder/" in names)
        check("its large entry is as it was", opened.read("big.bin") == big)
        check("and the jar is sound", opened.testzip() is None)
    check("no temporary file is left", sorted(os.listdir(tree)) == ["bomb.jar", "library.jar"], os.listdir(tree))
    shutil.rmtree(root)


def addresses():
    print("Host names that point somewhere private")
    root, space = fresh()
    real = socket.getaddrinfo

    def resolves_to(*found):
        def fake(_host, _port, **_kwargs):
            return [
                (socket.AF_INET6 if ":" in address else socket.AF_INET, socket.SOCK_STREAM, 6, "", (address, 443))
                for address in found
            ]

        socket.getaddrinfo = fake

    try:
        for address, why in (
            ("127.0.0.1", "this machine"),
            ("10.0.0.5", "a private network"),
            ("169.254.169.254", "a cloud's settings service"),
            ("::1", "this machine"),
            ("fe80::1", "the local link"),
            ("::ffff:127.0.0.1", "this machine, written as IPv6"),
            ("64:ff9b::7f00:1", "this machine, through a NAT64 gateway"),
            ("64:ff9b::a00:5", "a private network, through a NAT64 gateway"),
            ("64:ff9b::a9fe:a9fe", "a cloud's settings service, through a NAT64 gateway"),
            ("::7f00:1", "this machine, in the old IPv4-compatible form"),
            ("::808:808", "any address in that old form"),
            ("2002:7f00:1::", "this machine, through 6to4"),
            ("2001:0:4136:e378:8000:63bf:3fff:fdd2", "a Teredo address"),
        ):
            resolves_to(address)
            message = refused(space, lambda: space["_public_addresses"]("files.example"))
            check(f"{address} ({why}) is refused", message is not None and "private network" in message, message)

        resolves_to("1.1.1.1", "10.0.0.5")
        check("one private address among public ones is enough to refuse", refused(space, lambda: space["_public_addresses"]("files.example")) is not None)

        for address, why in (
            ("1.1.1.1", "a public address"),
            ("2606:4700::1111", "a public IPv6 address"),
            ("64:ff9b::808:808", "a public address through a NAT64 gateway"),
        ):
            resolves_to(address)
            check(f"{address} ({why}) is allowed", space["_public_addresses"]("files.example") == [address])
    finally:
        socket.getaddrinfo = real
    shutil.rmtree(root)


def main():
    for section in (folders_and_files, a_whole_install, reserved_names, planted_links, busy_work, big_archives, addresses):
        section()
        print()
    if failures:
        print(f"{len(failures)} of {checks} checks FAILED:")
        for name in failures:
            print(f"  - {name}")
        return 1
    print(f"all {checks} checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
