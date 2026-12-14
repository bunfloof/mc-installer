# zips (.mrpack is a zip too), sometimes tars. archives are never trusted: names checked, links/special files skipped, unpacked size + file count capped so a tiny file can't fill the disk

MAX_ENTRIES = 120_000
MAX_UNPACKED = 24 * GB
MAX_RATIO = 400 # one big member claiming to shrink more than this = zip bomb
RATIO_FROM = 64 * MB

_JUNK_NAMES = {".ds_store", "thumbs.db", "desktop.ini"}
_JUNK_FOLDERS = {"__macosx"}


def archive_type(path): # 'zip', 'tar', '7z', 'rar' or None, from the magic bytes
    try:
        with open(path, "rb") as handle:
            start = handle.read(264)
    except OSError:
        return None
    if start[:4] in (b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"):
        return "zip"
    if start[:6] == b"7z\xbc\xaf\x27\x1c":
        return "7z"
    if start[:4] == b"Rar!":
        return "rar"
    if start[:2] == b"\x1f\x8b" or start[:6] == b"\xfd7zXZ\x00" or start[:3] == b"BZh":
        return "tar"
    if start[257:262] == b"ustar":
        return "tar"
    return None


MAX_ZIP_DIRECTORY = 24 * MB # python reads a zip's whole central directory into memory on open, a few hundred bytes per entry. the biggest real pack we take has ~20MB of it, a file of a few MB can claim hundreds


def _zip_directory_size(source): # central directory size, None if we can't tell
    try:
        handle = source if isinstance(source, io.BytesIO) else open(source, "rb")
        try:
            handle.seek(0, os.SEEK_END)
            end = handle.tell()
            back = min(end, 22 + 65_535 + 20) # end record + its longest possible comment + the zip64 locator that >4GB or >65535 file zips have before it
            handle.seek(end - back)
            tail = handle.read(back)
            at = tail.rfind(b"PK\x05\x06")
            if at < 0 or len(tail) - at < 22:
                return None
            size = struct.unpack_from("<L", tail, at + 12)[0]
            if at >= 20 and tail[at - 20 : at - 16] == b"PK\x06\x07":
                handle.seek(struct.unpack_from("<Q", tail, at - 12)[0])
                record = handle.read(56)
                if len(record) == 56 and record[:4] == b"PK\x06\x06":
                    size = max(size, struct.unpack_from("<Q", record, 40)[0])
            return size
        finally:
            if handle is source:
                handle.seek(0)
            else:
                handle.close()
    except (OSError, ValueError, struct.error):
        return None


def open_zip(source): # refuses zips whose file list is bigger than any real one
    size = _zip_directory_size(source)
    if size is not None and size > MAX_ZIP_DIRECTORY:
        raise zipfile.BadZipFile("its list of files is larger than that of any pack or mod")
    return zipfile.ZipFile(source)


def _is_junk(rel):
    return rel.name.lower() in _JUNK_NAMES or any(part.lower() in _JUNK_FOLDERS for part in rel.parts)


class ZipPack: # zip opened for reading with every name checked. files = checked path -> entry, regular files only (no folders, links, macos/windows junk, empty names)
    def __init__(self, path, what="archive"):
        self.path = path
        self.what = what
        try:
            self.zip = open_zip(path)
            entries = self.zip.infolist()
        except (zipfile.BadZipFile, OSError, ValueError) as error:
            raise Fail(f"The {what} is not a readable zip file ({error}).") from None
        if len(entries) > MAX_ENTRIES:
            raise Fail(f"The {what} holds more than {MAX_ENTRIES:,} files.")
        self.files = {}
        self.skipped_links = 0
        total = 0
        for info in entries:
            if info.is_dir() or not info.filename.strip("/\\"):
                continue
            if info.flag_bits & 0x1:
                raise Fail(f"The {what} is password protected.")
            kind = (info.external_attr >> 16) & 0o170000
            if kind and kind not in (stat.S_IFREG, stat.S_IFDIR):
                self.skipped_links += 1 # symlink or device node stored in the zip
                continue
            try:
                rel = rel_path(info.filename, "file name in the " + what)
            except Unsafe:
                raise Unsafe(
                    f"The {what} contains a file that points outside the server folder "
                    f"({info.filename[:120]!r}). It was not installed."
                ) from None
            if _is_junk(rel):
                continue
            if (
                info.file_size >= RATIO_FROM
                and info.compress_size > 0
                and info.file_size / info.compress_size > MAX_RATIO
            ):
                raise Fail(f"The {what} looks like a decompression bomb and was not unpacked.")
            total += info.file_size
            self.files[rel] = info
        if total > MAX_UNPACKED:
            raise Fail(
                f"The {what} unpacks to {human_size(total)}, more than the "
                f"{human_size(MAX_UNPACKED)} this installer accepts."
            )
        self.unpacked_size = total

    def close(self):
        with contextlib.suppress(Exception):
            self.zip.close()

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        self.close()

    def has(self, name):
        return PurePosixPath(name) in self.files

    def read(self, name, limit=32 * MB): # one small member's content, None if missing
        info = self.files.get(PurePosixPath(name))
        if info is None:
            return None
        if info.file_size > limit:
            raise Fail(f"'{name}' in the {self.what} is larger than expected.")
        try:
            with self.zip.open(info) as source:
                return source.read(limit + 1)[:limit]
        except (zipfile.BadZipFile, OSError, NotImplementedError, RuntimeError) as error:
            raise Fail(f"'{name}' in the {self.what} could not be read ({error}).") from None

    def read_json(self, name, limit=32 * MB):
        data = self.read(name, limit)
        if data is None:
            return None
        try:
            return json.loads(data.decode("utf-8-sig", "replace"))
        except ValueError:
            raise Fail(f"'{name}' in the {self.what} is not valid JSON.") from None

    def wrapper(self): # the one folder everything sits in if it was zipped that way (MyPack-Server-1.2/...). None if files are at the top or spread over several folders
        first = None
        for rel in self.files:
            if len(rel.parts) < 2:
                return None
            if first is None:
                first = rel.parts[0]
            elif rel.parts[0] != first:
                return None
        return PurePosixPath(first) if first else None

    def unpack(self, destination, prefix=None, wanted=None, tick=None): # unpacks files under prefix (everything if None) into destination. wanted(rel) -> path to unpack to or None to skip, rel has the prefix stripped. returns (files, bytes)
        count = 0
        size = 0
        made = set()
        for rel, info in self.files.items():
            if prefix is not None:
                if rel.parts[: len(prefix.parts)] != prefix.parts or len(rel.parts) == len(prefix.parts):
                    continue
                rel = PurePosixPath(*rel.parts[len(prefix.parts) :])
            target_rel = wanted(rel) if wanted else rel
            if target_rel is None:
                continue
            target = under(destination, target_rel)
            if target.parent not in made:
                target.parent.mkdir(parents=True, exist_ok=True)
                made.add(target.parent)
            try:
                with self.zip.open(info) as source, open(target, "wb") as output:
                    remaining = info.file_size
                    while remaining > 0:
                        block = source.read(min(1 * MB, remaining))
                        if not block:
                            break
                        output.write(block)
                        remaining -= len(block)
                        if tick:
                            tick(len(block))
            except NotImplementedError:
                raise Fail(
                    f"The {self.what} uses a compression method Python cannot read "
                    "(usually 'Deflate64' from the Windows zip tool on very large files). "
                    "Zip it again with 7-Zip using the normal 'Deflate' method."
                ) from None
            except (zipfile.BadZipFile, OSError, RuntimeError, EOFError) as error:
                raise Fail(f"The {self.what} is damaged: '{rel}' could not be unpacked ({error}).") from None
            mode = 0o755 if ((info.external_attr >> 16) & 0o111 or target.suffix == ".sh") else 0o644
            with contextlib.suppress(OSError):
                os.chmod(target, mode)
            count += 1
            size += info.file_size
        return count, size


def unpack_tar(path, destination, what="archive"): # plain, .gz, .xz, .bz2. returns (files, bytes)
    count = 0
    size = 0
    members = 0
    try:
        with tarfile.open(path, "r:*") as archive:
            for member in archive:
                members += 1 # count everything incl. skipped stuff, a tiny archive can hold millions of folder entries and reading those takes time
                if members > 2 * MAX_ENTRIES:
                    raise Fail(f"The {what} is larger than this installer accepts.")
                if not member.isfile():
                    continue # folders get made as needed, links/devices skipped
                try:
                    rel = rel_path(member.name, "file name in the " + what)
                except Unsafe:
                    raise Unsafe(
                        f"The {what} contains a file that points outside the server folder. "
                        "It was not installed."
                    ) from None
                if _is_junk(rel):
                    continue
                count += 1
                size += member.size
                if count > MAX_ENTRIES or size > MAX_UNPACKED:
                    raise Fail(f"The {what} is larger than this installer accepts.")
                target = under(destination, rel)
                target.parent.mkdir(parents=True, exist_ok=True)
                source = archive.extractfile(member)
                if source is None:
                    continue
                with source, open(target, "wb") as output:
                    shutil.copyfileobj(source, output, 1 * MB)
                with contextlib.suppress(OSError):
                    os.chmod(target, 0o755 if (member.mode & 0o111 or target.suffix == ".sh") else 0o644)
    except (tarfile.TarError, EOFError, OSError) as error:
        raise Fail(f"The {what} is not a readable tar file ({error}).") from None
    return count, size


def unpack_archive(path, destination, what="archive", tick=None): # zip or tar, returns (files, bytes)
    kind = archive_type(path)
    if kind == "zip":
        with ZipPack(path, what) as pack:
            need_space(pack.unpacked_size, "unpacking the " + what)
            return pack.unpack(destination, tick=tick)
    if kind == "tar":
        return unpack_tar(path, destination, what)
    if kind in ("7z", "rar"):
        raise Fail(
            f"The {what} is a .{kind} file, which cannot be unpacked here. "
            "Unpack it on your computer and zip the folder as a normal .zip file."
        )
    raise Fail(f"The {what} is not a zip file.")


def entries(folder): # non-junk names in a folder, sorted. empty if it's not a folder
    try:
        return sorted(
            entry.name
            for entry in os.scandir(folder)
            if entry.name.lower() not in _JUNK_NAMES and entry.name.lower() not in _JUNK_FOLDERS
        )
    except OSError:
        return []


def descend_wrappers(folder, limit=3): # steps into folders that just wrap another folder (Pack-1.0/Pack-1.0/mods/...)
    for _ in range(limit):
        names = entries(folder)
        if len(names) != 1:
            break
        only = folder / names[0]
        if only.is_symlink() or not only.is_dir():
            break
        folder = only
    return folder
