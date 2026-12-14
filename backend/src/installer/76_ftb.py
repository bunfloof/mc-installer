# ftb's own server installer handles every era of ftb pack so we just use it. fetched from their releases, checksum checked, and pointed at our work dir so it never writes into the server's files. its start scripts get ignored

FTB_HOSTS = Hosts("api.feed-the-beast.com", "cdn.feed-the-beast.com") + GITHUB_HOSTS


def fetch_ftb_installer():
    arm = _machine() == "aarch64"
    name = "ftb-server-linux-arm64" if arm else "ftb-server-linux-amd64"
    release = "https://github.com/FTBTeam/FTB-Server-Installer/releases/latest/download/"
    target = STAGE / "ftb-server-installer"
    try:
        listed = get_bytes(release + name + ".sha256", FTB_HOSTS, limit=4 * KB, what="the checksum of FTB's installer").decode("ascii", "replace").split()
        if not listed or not re.fullmatch(r"[0-9a-fA-F]{64}", listed[0]):
            raise Fail("the published checksum of FTB's installer is not readable")
        download(release + name, target, FTB_HOSTS, None, {"sha256": listed[0]}, 64 * MB, None, "FTB's server installer")
    except Fail as failure:
        note(f"FTB's installer could not be fetched from its release page ({failure}); fetching it from FTB's own server") # ftb's own url serves the same program but without a checksum
        path = "/server/arm/linux" if arm else "/server/linux"
        download("https://api.feed-the-beast.com/v1/modpacks/public/modpack/0/0" + path, target, FTB_HOSTS, None, None, 64 * MB, None, "FTB's server installer")
    with open(target, "rb") as handle:
        if handle.read(4) != b"\x7fELF":
            raise Fail("What FTB sent as its server installer is not a program.")
    os.chmod(target, 0o755)
    return target


def source_ftb(plan):
    source = plan["source"]
    pack, version = source.get("pack"), source.get("version")
    if not isinstance(pack, int) or not isinstance(version, int) or pack < 1 or version < 1:
        raise Fail("The plan does not say which FTB pack to install.")
    hints = source.get("hints") if isinstance(source.get("hints"), dict) else {}
    PROGRESS.stage("fetch", "Fetching FTB's server installer")
    installer = fetch_ftb_installer()
    java = ensure_java(max(21, java_for_minecraft(str(hints.get("minecraft") or "")))) # the pack's loader installer is java too, so tell ftb's installer to use the java we put on PATH instead of downloading one into the server
    scratch = STAGE / "ftb"
    scratch.mkdir(exist_ok=True)
    java_home = java.parent.parent
    environment = {
        "PATH": f"{java_home}/bin:/usr/local/bin:/usr/bin:/bin",
        "JAVA_HOME": str(java_home),
        "HOME": str(scratch),
        "LANG": "C.UTF-8",
        "TMPDIR": str(scratch),
    }
    command = [str(installer), "-pack", str(pack), "-version", str(version), "-auto", "-force", "-no-java", "-no-colours", "-threads", "4", "-dir", str(TREE)]
    note("Running FTB's server installer (it downloads the pack's files and installs the mod loader)")
    PROGRESS.stage("files", "FTB's installer is downloading the pack")
    tail = []
    started = time.monotonic()
    try:
        process = subprocess.Popen(
            command, cwd=scratch, env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace"
        )
    except OSError as error:
        raise Fail(f"FTB's installer could not be started on this node ({error}).") from None
    timer = threading.Timer(45 * 60, process.kill)
    timer.start()
    hidden, shown_step = 0, -1 # the loader installer prints thousands of lines, show ftb's own lines + the download count in steps and keep the rest in case it fails
    try:
        for line in process.stdout:
            line = _one_line(re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", line), 300)
            if not line:
                continue
            tail = (tail + [line])[-25:]
            count = re.match(r"Download(?:ing\.\.\.| complete) (\d+)\s*/\s*(\d+)", line)
            if count and int(count.group(2)) > 0:
                done, total = int(count.group(1)), int(count.group(2))
                PROGRESS.update(min(1.0, done / total), "FTB's installer is downloading the pack")
                step = done * 10 // total
                if step != shown_step:
                    shown_step = step
                    say(f"  ftb | Downloaded {done:,} of {total:,} files")
            elif re.match(r"(INFO|SUCCESS|WARN|WARNING|ERROR|FATAL):|(Name|Version|ModLoader): ", line):
                if line.startswith("INFO: Running"):
                    PROGRESS.stage("loader", "FTB's installer is installing the mod loader")
                say("  ftb | " + line)
            else:
                hidden += 1
        code = process.wait()
    finally:
        timer.cancel()
    if hidden:
        say(f"  ftb | ({plural(hidden, 'line')} of detail from the mod loader's installer left out)")
    if code != 0:
        if time.monotonic() - started > 44 * 60:
            raise Fail("FTB's installer did not finish within 45 minutes.")
        say("  The last lines FTB's installer printed:")
        for line in tail:
            say("  ftb | " + line)
        reason = next((line for line in reversed(tail) if re.search(r"(?i)fatal|error|not found|failed", line)), tail[-1] if tail else "no output")
        raise Fail(f"FTB's installer stopped with an error: {reason}")
    if not entries(TREE):
        raise Fail("FTB's installer finished but installed nothing.")
    note(f"FTB's installer finished ({plural(tree_size(TREE)[1], 'file')}, {human_size(tree_size(TREE)[0])})")
    with contextlib.suppress(OSError):
        installer.unlink()
    tidy_pack(TREE)
    PROGRESS.stage("loader", "Setting up how the server starts")
    launch = prepare_server_pack(TREE, hints)
    return finish_pack(launch, False)
