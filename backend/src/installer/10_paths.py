# every outside path (plan, pack file lists, archive names) goes through rel_path() first. nothing here follows a symlink out of the folder it's working in

_DRIVE = re.compile(r"^[A-Za-z]:")


def rel_path(value, what="path"): # refuses absolute paths, drive letters, .., empty parts, control chars. backslashes count as separators since lots of packs get zipped on windows
    if not isinstance(value, str) or not value or len(value) > 1000:
        raise Unsafe(f"The {what} is not usable.")
    cleaned = value.replace("\\", "/")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in cleaned):
        raise Unsafe(f"The {what} {value!r} contains characters that are not allowed.")
    if cleaned.startswith("/") or _DRIVE.match(cleaned):
        raise Unsafe(f"The {what} {value!r} points outside the server folder.")
    while cleaned.startswith("./"):
        cleaned = cleaned[2:]
    parts = cleaned.rstrip("/").split("/")
    for part in parts:
        if part in ("", ".", "..") or len(part.encode("utf-8", "surrogatepass")) > 255:
            raise Unsafe(f"The {what} {value!r} points outside the server folder.")
    return PurePosixPath(*parts)


def is_reserved(rel): # inside our folders or the panel's
    return rel.parts[0] in RESERVED_TOP


def under(base, rel): # refuses symlinks along the way. can't escape the container anyway but it could still drop a file somewhere the customer doesn't expect
    current = base
    for part in rel.parts[:-1]:
        current = current / part
        if current.is_symlink():
            raise Unsafe(f"'{current.relative_to(base)}' is a link, not a real folder.")
    return base / rel


def in_server(value, what="path"): # checked server path that isn't reserved
    rel = value if isinstance(value, PurePosixPath) else rel_path(value, what)
    if is_reserved(rel):
        raise Unsafe(f"The {what} '{rel}' is reserved.")
    return under(ROOT, rel)


def exists(path): # dangling links count too
    return os.path.lexists(path)


def delete(path): # links get removed, never followed
    if not exists(path):
        return
    if path.is_symlink() or not path.is_dir():
        path.unlink()
        return

    def retry(function, target, _error):
        try: # read-only file/folder, chmod it and try once more
            os.chmod(target, stat.S_IRWXU)
            parent = os.path.dirname(target)
            if parent:
                os.chmod(parent, stat.S_IRWXU)
            function(target)
        except OSError:
            pass

    shutil.rmtree(path, onerror=retry)
    if exists(path):
        raise Fail(f"Could not remove '{path.name}'.")


def tree_size(path): # (bytes, file count), doesn't follow links
    if path.is_symlink() or not path.is_dir():
        try:
            return path.lstat().st_size, 1
        except OSError:
            return 0, 0
    total = 0
    count = 0
    for folder, _dirs, files in os.walk(path, followlinks=False):
        for name in files:
            try:
                total += os.lstat(os.path.join(folder, name)).st_size
                count += 1
            except OSError:
                pass
    return total, count


def write_text(path, text): # atomic write. the temp file is always new and never opened through a link, someone with file access could guess the name and plant a link there first
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".mci-tmp")
    delete(temporary)
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    try:
        descriptor = os.open(temporary, flags, 0o666)
    except FileExistsError:
        raise Fail(f"Could not write '{path.name}': something else is writing to this folder at the same time.") from None
    with os.fdopen(descriptor, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
    os.replace(temporary, path)


def read_text(path, limit=4 * MB): # '' if missing, a link, or too big
    try:
        if path.is_symlink() or not path.is_file() or path.stat().st_size > limit:
            return ""
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def read_json(path, limit=8 * MB):
    text = read_text(path, limit)
    if not text:
        return None
    try:
        return json.loads(text)
    except ValueError:
        return None


def merge_into(source, destination, keep_existing=frozenset(), _prefix=PurePosixPath(), onto_server=False): # merges folders, a file replaces the same-name file unless it's in keep_existing and already there. onto_server: a file never replaces a folder (would wipe a world nobody was shown) or vice versa, and RESERVED_TOP is skipped. clashes() already refuses those up front, this is just the last line of defense
    moved = 0
    destination.mkdir(parents=True, exist_ok=True)
    for entry in sorted(os.scandir(source), key=lambda item: item.name):
        rel = _prefix / entry.name
        target = destination / entry.name
        if onto_server and len(rel.parts) == 1 and entry.name in RESERVED_TOP:
            continue
        there = exists(target) and not target.is_symlink()
        if entry.is_dir(follow_symlinks=False):
            if onto_server and there and not target.is_dir():
                warn(f"Left out the folder '{rel}': the server has a file of that name, which was kept.")
                continue
            if target.is_symlink() or (exists(target) and not target.is_dir()):
                delete(target)
            if not exists(target):
                os.rename(entry.path, target)
                moved += tree_size(target)[1]
            else:
                moved += merge_into(Path(entry.path), target, keep_existing, rel, onto_server)
        else:
            if onto_server and there and target.is_dir():
                warn(f"Left out the file '{rel}': the server has a folder of that name, which was kept.")
                continue
            if exists(target):
                if rel.as_posix() in keep_existing and target.is_file() and not target.is_symlink():
                    continue
                delete(target)
            os.rename(entry.path, target)
            moved += 1
    return moved


def clashes(source, destination, going=frozenset(), _prefix=PurePosixPath()): # where merging would swap a folder for a file or vice versa: [(path, "folder"|"file")] by what the destination has. going = paths removed before the merge anyway. links at the destination don't count, the merge removes them without following
    found = []
    for entry in sorted(os.scandir(source), key=lambda item: item.name):
        rel = _prefix / entry.name
        target = destination / entry.name
        if rel.as_posix() in going or target.is_symlink() or not exists(target):
            continue
        if entry.is_dir(follow_symlinks=False):
            if target.is_dir():
                found += clashes(Path(entry.path), target, going, rel)
            else:
                found.append((rel, "file"))
        elif target.is_dir():
            found.append((rel, "folder"))
    return found


STAGE = WORK / "stage"
DOWNLOADS = STAGE / "downloads"
TREE = STAGE / "tree" # new content laid out exactly like it'll sit in the server folder, fully built before we touch the server, then merged in
SOFT = STAGE / "software" # server software (jar, libraries) gets prepped here before joining TREE


def open_work_folder(): # makes our folder + a clean work dir, leftovers from a cancelled install get wiped
    if WORK.is_symlink() or (exists(WORK) and not WORK.is_dir()):
        delete(WORK)
    WORK.mkdir(exist_ok=True)
    for own in (STATE_FILE, REPORT_FILE):
        if own.is_symlink() or own.is_dir(): # we write this at the end, a link or folder with that name would block it
            delete(own)
    delete(STAGE)
    for folder in (STAGE, DOWNLOADS, TREE, SOFT):
        folder.mkdir()


def close_work_folder():
    with contextlib.suppress(Exception):
        delete(STAGE)


def free_space():
    try:
        return shutil.disk_usage(ROOT).free
    except OSError:
        return None


def need_space(amount, what): # bail early with a clear message if the disk can't fit what's coming
    free = free_space()
    if free is not None and amount + 256 * MB > free:
        raise Fail(
            f"Not enough free disk space on the node for {what}: "
            f"{human_size(amount)} needed, {human_size(free)} free."
        )


def remove_from_server(rel): # deletes for good, returns (bytes, files). only for confirmed files when the trash is off (otherwise the panel already moved them) and our own stale start files
    source = under(ROOT, rel)
    if not exists(source):
        return 0, 0
    size, files = tree_size(source)
    delete(source)
    return size, files
