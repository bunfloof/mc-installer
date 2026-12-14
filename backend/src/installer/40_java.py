# forge/neoforge/quilt installers are java programs and the install container has none, so we pull a temurin runtime into the container. never goes in the server folder

JAVA_HOSTS = Hosts(
    "api.adoptium.net",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
)

_java_homes = {}
_java_lock = threading.Lock()


def java_release_for(wanted): # temurin release to fetch for a wanted version (only some have builds)
    for release in (8, 11, 17, 21, 25):
        if wanted <= release:
            return release
    return 25


def java_for_minecraft(version): # java a mc version needs, by version number
    numbers = [int(part) for part in re.findall(r"\d+", version or "")[:3]]
    if not numbers:
        return 21
    if numbers[0] != 1:
        return 25 # the year versions after 1.21 (26.1, 26.2...) need java 25
    minor = numbers[1] if len(numbers) > 1 else 0
    patch = numbers[2] if len(numbers) > 2 else 0
    if minor <= 16:
        return 8
    if minor == 17:
        return 17 # needs 16 but nobody publishes 16 runtimes anymore and 17 runs it
    if minor < 20 or (minor == 20 and patch <= 4):
        return 17
    return 21


def _machine():
    name = os.uname().machine.lower()
    if name in ("x86_64", "amd64"):
        return "x64"
    if name in ("aarch64", "arm64"):
        return "aarch64"
    raise Fail(f"No Java runtime is available for this node's processor type ({name}).")


def _is_musl():
    return any(Path("/lib").glob("ld-musl-*")) if Path("/lib").is_dir() else False


def _memory_limit_mb(): # container memory limit in MB, None if unlimited
    for path in ("/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/memory/memory.limit_in_bytes"):
        try:
            text = Path(path).read_text().strip()
            if text.isdigit() and int(text) < 1 << 50:
                return int(text) // MB
        except OSError:
            continue
    return None


def ensure_java(wanted): # path to a java of at least the wanted release
    release = java_release_for(wanted)
    with _java_lock:
        if release in _java_homes:
            return _java_homes[release]

        note(f"Fetching Java {release} for the installer (not kept on the server)")
        system = "alpine-linux" if _is_musl() else "linux"
        listing = get_json(
            f"https://api.adoptium.net/v3/assets/latest/{release}/hotspot"
            f"?architecture={_machine()}&image_type=jre&os={system}&vendor=eclipse",
            JAVA_HOSTS,
            what=f"the Java {release} download list",
        )
        try:
            package = listing[0]["binary"]["package"]
            link, checksum, size = package["link"], package["checksum"], int(package["size"])
        except (IndexError, KeyError, TypeError, ValueError):
            raise Fail(f"No Java {release} runtime is published for this node.") from None

        home = None
        for base in (Path("/var/tmp"), Path("/opt"), STAGE):
            candidate = base / f"mci-java-{release}"
            try:
                delete(candidate)
                candidate.mkdir(parents=True)
                home = candidate
                break
            except OSError:
                continue
        if home is None:
            raise Fail("There is nowhere in the install container to unpack Java.")

        archive = home / "java.tar.gz"
        download(link, archive, JAVA_HOSTS, size, {"sha256": checksum}, 400 * MB, what=f"Java {release}")
        try:
            with tarfile.open(archive, "r:gz") as tar:
                tar.extractall(home, filter="tar")
        except (tarfile.TarError, OSError) as error:
            raise Fail(f"The Java {release} download could not be unpacked ({error}).") from None
        archive.unlink()
        found = sorted(home.glob("*/bin/java"))
        if not found:
            raise Fail(f"The Java {release} download did not contain a java program.")
        _java_homes[release] = found[0]
        return found[0]


def run_java(java, arguments, cwd, what, timeout=1200, quiet=True): # runs a java program in cwd and returns its output lines, raises Fail if it fails. clean env (none of the server's vars), no stdin, time limit. quiet=True only shows output on failure
    limit = _memory_limit_mb()
    heap = 1536 if limit is None else max(384, min(3072, int(limit * 0.65)))
    java_home = java.parent.parent
    environment = {
        "PATH": f"{java_home}/bin:/usr/local/bin:/usr/bin:/bin",
        "JAVA_HOME": str(java_home),
        "HOME": str(cwd),
        "LANG": "C.UTF-8",
        "TMPDIR": str(cwd),
    }
    command = [str(java), f"-Xmx{heap}m", "-Djava.awt.headless=true", f"-Duser.home={cwd}"]
    command += [str(argument) for argument in arguments]
    lines = []
    try:
        process = subprocess.Popen(
            command,
            cwd=cwd,
            env=environment,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
        )
    except OSError as error:
        raise Fail(f"Could not start {what} ({error}).") from None

    timer = threading.Timer(timeout, process.kill)
    timer.start()
    try:
        for line in process.stdout:
            line = _one_line(line, 300)
            if not line:
                continue
            lines.append(line)
            if len(lines) > 4000:
                del lines[:2000]
            if not quiet:
                note(line)
        code = process.wait()
    finally:
        timer.cancel()
    if code != 0:
        for line in lines[-25:]:
            note(line)
        if code in (-9, 137):
            raise Fail(f"{what} was stopped: it ran out of time or memory.")
        raise Fail(f"{what} failed (exit code {code}). The lines above are its last output.")
    return lines
