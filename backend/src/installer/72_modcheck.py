# which mods are client only? no single source is reliable so we weigh several: the mod's own files (certain), modrinth + cf by checksum, community lists. a dep check runs first so nothing that stays loses a mod it needs. flagged mods move to client-only-mods/ with a list saying why, nothing gets deleted. launcher format packs only

PARKED_FOLDER = "client-only-mods"
_SKIP_IDS = frozenset({"minecraft", "java", "fabricloader", "fabric-loader", "quilt_loader", "quilt_base", "forge", "neoforge", "fml", "mcp", "fabric", "quilted_fabric_api"})
_MODRINTH_SERVER = frozenset(
    {
        "client_and_server",
        "server_only",
        "server_only_client_optional",
        "dedicated_server_only",
        "client_or_server",
        "client_or_server_prefers_both",
        "client_only_server_optional",
    }
)
_MODRINTH_CLIENT = frozenset({"client_only", "singleplayer_only"})


class Mod:
    def __init__(self, path):
        self.path = path
        self.file = path.name
        self.name = None
        self.ids = set()
        self.needs = set()
        self.declared = None # 'client' or 'server', what the loader itself enforces
        self.declared_how = ""
        self.jar_vote = "" # strong hint in the jar, not enforced
        self.hints = []
        self.has_data = False
        self.sha1 = None
        self.modrinth = None # modrinth's label for the file
        self.modrinth_project = None
        self.modrinth_needs = set()
        self.curseforge = None # 'client', 'server', 'both', 'unknown'
        self.curseforge_project = None
        self.curseforge_needs = set()
        self.slug = None
        self.listed = ""
        self.verdict = "keep"
        self.confidence = ""
        self.why = ""


# reading a mod's own files


def _loose_json(data):
    try:
        return json.loads(data.decode("utf-8-sig", "replace"), strict=False)
    except ValueError:
        return None


def _class_annotations(data): # @Mod annotations of one compiled class: [{element: value}]. forge <=1.12.2 and neoforge put the side in code as an annotation on the main class so that's where we have to read it
    found = []
    try:
        if data[:4] != b"\xca\xfe\xba\xbe":
            return found
        count = struct.unpack_from(">H", data, 8)[0]
        pool = [None] * count
        position = 10
        index = 1
        while index < count:
            tag = data[position]
            if tag == 1:
                length = struct.unpack_from(">H", data, position + 1)[0]
                pool[index] = data[position + 3 : position + 3 + length]
                position += 3 + length
            elif tag in (3, 4):
                pool[index] = struct.unpack_from(">i", data, position + 1)[0]
                position += 5
            elif tag in (5, 6):
                position += 9
                index += 1
            elif tag in (7, 8, 16, 19, 20):
                position += 3
            elif tag in (9, 10, 11, 12, 17, 18):
                position += 5
            elif tag == 15:
                position += 4
            else:
                return found
            index += 1
        position += 6
        position += 2 + 2 * struct.unpack_from(">H", data, position)[0]
        for _members in range(2): # fields, then methods
            members = struct.unpack_from(">H", data, position)[0]
            position += 2
            for _ in range(members):
                attributes = struct.unpack_from(">H", data, position + 6)[0]
                position += 8
                for _ in range(attributes):
                    position += 6 + struct.unpack_from(">I", data, position + 2)[0]

        def text(number):
            value = pool[number]
            return value.decode("utf-8", "replace") if isinstance(value, bytes) else ""

        def value_at(at):
            tag = chr(data[at])
            if tag in "BCDFIJSZs":
                number = struct.unpack_from(">H", data, at + 1)[0]
                entry = pool[number]
                if tag == "s":
                    return text(number), at + 3
                if tag == "Z":
                    return bool(entry), at + 3
                return entry, at + 3
            if tag == "e":
                return text(struct.unpack_from(">H", data, at + 3)[0]), at + 5
            if tag == "c":
                return text(struct.unpack_from(">H", data, at + 1)[0]), at + 3
            if tag == "@":
                _kind, values, after = annotation_at(at + 1)
                return values, after
            if tag == "[":
                amount = struct.unpack_from(">H", data, at + 1)[0]
                at += 3
                items = []
                for _ in range(amount):
                    item, at = value_at(at)
                    items.append(item)
                return items, at
            raise ValueError("unknown annotation value")

        def annotation_at(at):
            kind = text(struct.unpack_from(">H", data, at)[0])
            pairs = struct.unpack_from(">H", data, at + 2)[0]
            at += 4
            values = {}
            for _ in range(pairs):
                name = text(struct.unpack_from(">H", data, at)[0])
                values[name], at = value_at(at + 2)
            return kind, values, at

        attributes = struct.unpack_from(">H", data, position)[0]
        position += 2
        for _ in range(attributes):
            name = text(struct.unpack_from(">H", data, position)[0])
            length = struct.unpack_from(">I", data, position + 2)[0]
            if name == "RuntimeVisibleAnnotations":
                at = position + 8
                for _ in range(struct.unpack_from(">H", data, position + 6)[0]):
                    kind, values, at = annotation_at(at)
                    if kind.endswith("fml/common/Mod;"):
                        found.append(values)
            position += 6 + length
    except (struct.error, IndexError, ValueError, TypeError, RecursionError):
        pass
    return found


def _scan_mod_classes(archive, deadline): # all @Mod annotations in a jar, bails early when it runs out of time
    found = []
    seen = 0
    for info in archive.infolist():
        if not info.filename.endswith(".class") or info.file_size > 256 * KB or info.file_size < 200:
            continue
        seen += 1
        if seen > 6000 or time.monotonic() > deadline:
            break
        try:
            data = archive.read(info)
        except (OSError, zipfile.BadZipFile, RuntimeError, NotImplementedError):
            continue
        if b"fml/common/Mod;" in data:
            found += _class_annotations(data)
    return found


def _toml(data):
    text = data.decode("utf-8-sig", "replace")
    try:
        return tomllib.loads(text)
    except (tomllib.TOMLDecodeError, RecursionError):
        loose = {"mods": [{"modId": name} for name in re.findall(r"(?m)^[ \t]*modId[ \t]*=[ \t]*[\"']([^\"'\n]{1,100})[\"']", text)[:1]]} # lots of mods.toml files aren't quite valid, just grab the two things that matter. spaces within one line only, see the regex note in 55_detect.py
        if re.search(r"(?m)^[ \t]*clientSideOnly[ \t]*=[ \t]*true", text):
            loose["clientSideOnly"] = True
        return loose


def _read_nested(archive, name, loader, mod, depth):
    data = _member(archive, name, 48 * MB)
    if not data:
        return
    try:
        with open_zip(io.BytesIO(data)) as nested:
            inner = Mod(mod.path)
            _read_descriptors(nested, loader, inner, depth + 1, 0)
            mod.ids |= inner.ids
    except (zipfile.BadZipFile, OSError, RuntimeError):
        pass


def _read_descriptors(archive, loader, mod, depth, deadline):
    names = set(archive.namelist()) if len(archive.filelist) < 80_000 else set()
    if depth == 0:
        mod.has_data = any(name.startswith("data/") for name in names)
    order = {
        "fabric": ("fabric",),
        "legacy_fabric": ("fabric",),
        "quilt": ("quilt", "fabric"),
        "forge": ("forge", "oldforge"),
        "neoforge": ("neoforge", "forge"),
    }.get(loader, ("fabric", "quilt", "neoforge", "forge", "oldforge"))
    for kind in order:
        if kind == "fabric" and "fabric.mod.json" in names:
            data = _loose_json(_member(archive, "fabric.mod.json") or b"")
            if not isinstance(data, dict):
                continue
            if isinstance(data.get("id"), str):
                mod.ids.add(data["id"].lower())
            mod.name = mod.name or (data.get("name") if isinstance(data.get("name"), str) else None)
            provides = data.get("provides")
            mod.ids |= {item.lower() for item in provides if isinstance(item, str)} if isinstance(provides, list) else set()
            if isinstance(data.get("depends"), dict):
                mod.needs |= {name.lower() for name in data["depends"]}
            if depth == 0:
                environment = data.get("environment")
                if environment == "client":
                    mod.declared, mod.declared_how = "client", "the mod says so itself"
                elif environment == "server":
                    mod.declared = "server"
                points = data.get("entrypoints") if isinstance(data.get("entrypoints"), dict) else {}
                if points and not ({"main", "server", "preLaunch"} & set(points)) and not data.get("mixins"):
                    mod.hints.append("it only has parts that run in the game window")
            if depth < 1:
                for item in (data.get("jars") or [])[:60]:
                    if isinstance(item, dict) and isinstance(item.get("file"), str):
                        _read_nested(archive, item["file"], loader, mod, depth)
            return
        if kind == "quilt" and "quilt.mod.json" in names:
            data = _loose_json(_member(archive, "quilt.mod.json") or b"")
            if not isinstance(data, dict) or not isinstance(data.get("quilt_loader"), dict):
                continue
            part = data["quilt_loader"]
            if isinstance(part.get("id"), str):
                mod.ids.add(part["id"].lower())
            for item in part.get("provides") or []:
                name = item if isinstance(item, str) else item.get("id") if isinstance(item, dict) else None
                if isinstance(name, str):
                    mod.ids.add(name.lower())
            for item in part.get("depends") or []:
                if isinstance(item, str):
                    mod.needs.add(item.lower())
                elif isinstance(item, dict) and isinstance(item.get("id"), str) and not item.get("optional") and not item.get("unless"):
                    mod.needs.add(item["id"].lower())
            if depth == 0:
                environment = (data.get("minecraft") or {}).get("environment") if isinstance(data.get("minecraft"), dict) else None
                if environment == "client":
                    mod.declared, mod.declared_how = "client", "the mod says so itself"
                elif environment == "dedicated_server":
                    mod.declared = "server"
            if depth < 1:
                for item in (part.get("jars") or [])[:60]:
                    if isinstance(item, str):
                        _read_nested(archive, item, loader, mod, depth)
            return
        descriptor = {"neoforge": "META-INF/neoforge.mods.toml", "forge": "META-INF/mods.toml"}.get(kind)
        if descriptor and descriptor in names:
            data = _toml(_member(archive, descriptor) or b"")
            listed = [item for item in data.get("mods") or [] if isinstance(item, dict) and isinstance(item.get("modId"), str)]
            own = {item["modId"].lower() for item in listed}
            mod.ids |= own
            if listed and not mod.name and isinstance(listed[0].get("displayName"), str):
                mod.name = listed[0]["displayName"]
            if depth == 0:
                if data.get("clientSideOnly") is True:
                    mod.declared, mod.declared_how = "client", "the mod says so itself"
                platform_client = False
                for owner, wanted in (data.get("dependencies") or {}).items() if isinstance(data.get("dependencies"), dict) else ():
                    for item in wanted if isinstance(wanted, list) else ():
                        if not isinstance(item, dict) or not isinstance(item.get("modId"), str):
                            continue
                        target = item["modId"].lower()
                        side = str(item.get("side") or "").upper()
                        if target in ("minecraft", "forge", "neoforge") and side == "CLIENT":
                            platform_client = True
                        required = item.get("mandatory") is True if kind == "forge" else str(item.get("type") or "required").lower() == "required"
                        if required and side != "CLIENT" and str(owner).lower() in own:
                            mod.needs.add(target)
                if platform_client:
                    mod.jar_vote = "its own files say it needs the game window"
                if any(str(item.get("displayTest") or "") == "IGNORE_ALL_VERSION" for item in listed):
                    mod.hints.append("it tells the server list it is not needed on the server")
                if kind == "neoforge" and deadline and not mod.declared:
                    sides = [values.get("dist") for values in _scan_mod_classes(archive, deadline)]
                    if sides and all(isinstance(side, list) and side == ["CLIENT"] for side in sides):
                        mod.jar_vote = "its code is marked to load in the game window only"
                    elif sides and all(isinstance(side, list) and side == ["DEDICATED_SERVER"] for side in sides):
                        mod.declared = "server"
            if depth < 1:
                meta = _loose_json(_member(archive, "META-INF/jarjar/metadata.json") or b"")
                for item in ((meta or {}).get("jars") or [])[:60] if isinstance(meta, dict) else ():
                    if isinstance(item, dict) and isinstance(item.get("path"), str):
                        _read_nested(archive, item["path"], loader, mod, depth)
            return
        if kind == "oldforge":
            info = _member(archive, "mcmod.info", 1 * MB)
            if info:
                text = info.decode("utf-8-sig", "replace")
                mod.ids |= {name.lower() for name in re.findall(r"\"modid\"\s*:\s*\"([^\"]+)\"", text)}
                name = re.search(r"\"name\"\s*:\s*\"([^\"]+)\"", text)
                mod.name = mod.name or (name.group(1) if name else None)
            if depth == 0 and deadline:
                for values in _scan_mod_classes(archive, deadline):
                    if isinstance(values.get("modid"), str):
                        mod.ids.add(values["modid"].lower())
                    if values.get("clientSideOnly") is True:
                        mod.declared, mod.declared_how = "client", "the mod says so itself"
                    elif values.get("serverSideOnly") is True:
                        mod.declared = "server"
                    wanted = values.get("dependencies")
                    if isinstance(wanted, str):
                        for part in wanted.split(";"): # "required-after:modid@[1.0,);after:other"
                            rule, _, target = part.strip().partition(":")
                            if rule.startswith("required") and target:
                                mod.needs.add(target.split("@")[0].strip().lower())
            if mod.ids or info:
                return


def describe_mod(path, loader, deadline):
    mod = Mod(path)
    try:
        if path.stat().st_size > 512 * MB:
            return mod
        with open_zip(path) as archive:
            _read_descriptors(archive, loader, mod, 0, deadline)
    except (zipfile.BadZipFile, OSError, RuntimeError):
        pass # an unreadable mod tells us nothing, never treated as client only
    mod.needs -= _SKIP_IDS | mod.ids
    return mod


# asking the platforms

_STRIP = bytes([9, 10, 13, 32])


def curseforge_fingerprint(path): # cf's own checksum: murmurhash2 over the bytes minus whitespace
    data = path.read_bytes().translate(None, _STRIP)
    m = 0x5BD1E995
    length = len(data)
    h = (1 ^ length) & 0xFFFFFFFF
    blocks = length // 4
    for (k,) in struct.iter_unpack("<I", data[: blocks * 4]):
        k = (k * m) & 0xFFFFFFFF
        k ^= k >> 24
        k = (k * m) & 0xFFFFFFFF
        h = ((h * m) & 0xFFFFFFFF) ^ k
    tail = data[blocks * 4 :]
    if len(tail) == 3:
        h ^= tail[2] << 16
    if len(tail) >= 2:
        h ^= tail[1] << 8
    if len(tail) >= 1:
        h ^= tail[0]
        h = (h * m) & 0xFFFFFFFF
    h ^= h >> 13
    h = (h * m) & 0xFFFFFFFF
    h ^= h >> 15
    return h


def _ask_modrinth(mods):
    by_hash = {mod.sha1: mod for mod in mods if mod.sha1}
    hashes = list(by_hash)
    projects = set()
    for start in range(0, len(hashes), 300):
        try:
            answer = post_json(
                "https://api.modrinth.com/v2/version_files",
                MODRINTH_API,
                {"hashes": hashes[start : start + 300], "algorithm": "sha1"},
                what="Modrinth's file lookup",
            )
        except Fail as failure:
            warn(f"Modrinth could not be asked about the mods ({failure})")
            return
        for sha1, version in (answer or {}).items():
            mod = by_hash.get(sha1)
            if mod is None or not isinstance(version, dict):
                continue
            mod.modrinth = version.get("environment") if isinstance(version.get("environment"), str) else None
            mod.modrinth_project = version.get("project_id")
            mod.modrinth_needs = {
                item.get("project_id")
                for item in version.get("dependencies") or []
                if isinstance(item, dict) and item.get("dependency_type") == "required" and item.get("project_id")
            }
            if mod.modrinth_project:
                projects.add(mod.modrinth_project)
    names = {} # project slugs, for the lists
    projects = sorted(projects)
    for start in range(0, len(projects), 200):
        try:
            answer = get_json(
                "https://api.modrinth.com/v2/projects?ids=" + urllib.parse.quote(json.dumps(projects[start : start + 200])),
                MODRINTH_API,
                what="Modrinth's project names",
            )
        except Fail:
            break
        for item in answer or []:
            if isinstance(item, dict):
                names[item.get("id")] = (item.get("slug"), item.get("title"))
    for mod in mods:
        slug, title = names.get(mod.modrinth_project, (None, None))
        mod.slug = mod.slug or slug
        mod.name = mod.name or title


def _ask_curseforge(mods): # cf side labels via the panel, for mods modrinth doesn't know
    unknown = [mod for mod in mods if mod.curseforge is None and mod.modrinth is None]
    unknown = [mod for mod in unknown if mod.path.stat().st_size <= 24 * MB][:60]
    if not unknown or not _PANEL.get("url"):
        return
    prints = {}
    for mod in unknown:
        with contextlib.suppress(OSError):
            prints[curseforge_fingerprint(mod.path)] = mod
    try:
        answer = ask_panel("fingerprints", {"fingerprints": list(prints)})
    except Fail as failure:
        warn(f"CurseForge could not be asked about the mods ({failure})")
        return
    for item in answer.get("files") or []:
        mod = prints.get(item.get("fingerprint")) if isinstance(item, dict) else None
        if mod is not None:
            mod.curseforge = item.get("sides") or "unknown"
            mod.curseforge_project = item.get("project")
            mod.curseforge_needs = {number for number in item.get("needs") or [] if isinstance(number, int)}
            mod.slug = mod.slug or item.get("slug")
            mod.name = mod.name or item.get("title")


# weighing


def _listed(mod, needed_here): # whether the community lists name this mod: 'client', 'needed' or ''
    names = {list_key(name) for name in mod.ids | {mod.slug or ""}} - {""}
    if names & (LISTED_NEEDED | needed_here):
        return "needed"
    if names & LISTED_CLIENT_ONLY:
        return "client"
    lower = mod.file.lower()
    if lower.startswith(LISTED_CLIENT_FILE_STARTS):
        return "client"
    return ""


def _matches(mod, patterns):
    for pattern in patterns:
        pattern = str(pattern).strip().lower()
        if pattern and (pattern in mod.ids or fnmatch.fnmatch(mod.file.lower(), pattern) or pattern == (mod.slug or "").lower()):
            return True
    return False


def _judge(mod, rules, needed_here):
    if _matches(mod, rules.get("exclude") or []):
        mod.verdict, mod.confidence, mod.why = "park", "set", "your administrator's list says to leave it out"
        return
    mod.listed = _listed(mod, needed_here)
    if _matches(mod, rules.get("include") or []) or mod.listed == "needed":
        mod.why = "kept: on the list of mods a server needs"
        return
    if mod.declared == "client":
        mod.verdict, mod.confidence, mod.why = "park", "certain", mod.declared_how
        return
    if mod.declared == "server":
        return
    votes = []
    if mod.modrinth in _MODRINTH_CLIENT:
        votes.append("Modrinth lists this file as client-only")
    if mod.curseforge == "client":
        votes.append("CurseForge lists this file as client-only")
    if mod.jar_vote:
        votes.append(mod.jar_vote)
    if mod.listed == "client":
        votes.append("it is on community lists of client-only mods")
    server = mod.modrinth in _MODRINTH_SERVER
    if votes and not server:
        mod.verdict = "park"
        mod.confidence = "high" if len(votes) >= 2 else "medium"
        mod.why = "; ".join(votes)
    elif server and (len(votes) >= 2 or mod.jar_vote or mod.curseforge == "client"):
        mod.why = "kept, but sources disagree: Modrinth lists it for servers, while " + "; ".join(votes) # a list alone vs modrinth's own label isn't worth a line, two voices are


def check_client_mods(folder, loader, minecraft, pack_name=""): # sets aside the client only mods of the pack in folder
    rules = _PANEL.get("mod_check") if isinstance(_PANEL.get("mod_check"), dict) else {}
    mode = rules.get("mode") if rules.get("mode") in ("off", "careful", "normal") else "normal"
    paths = sorted(path for path in (folder / "mods").glob("*.jar") if path.is_file() and not path.is_symlink())
    if mode == "off" or not paths:
        return
    note(f"Checking {plural(len(paths), 'mod')} for ones that only work in a player's own game")
    deadline = time.monotonic() + 90
    mods = []
    for number, path in enumerate(paths, 1):
        mod = describe_mod(path, loader, deadline)
        with contextlib.suppress(OSError):
            mod.sha1 = file_hashes(path, ["sha1"])["sha1"]
        known = EVIDENCE.get(path.name) or {}
        if known.get("curseforge"):
            mod.curseforge = known["curseforge"]
            mod.curseforge_project = known.get("project")
            mod.curseforge_needs = set(known.get("needs") or [])
            mod.slug = known.get("slug")
            mod.name = mod.name or known.get("title")
        mods.append(mod)
        PROGRESS.update(number / len(paths) * 0.6, f"Checking the mods: {number} of {len(paths)}")
    _ask_modrinth(mods)
    PROGRESS.update(0.8, "Checking the mods: asking CurseForge")
    _ask_curseforge(mods)

    needed_here = LISTED_NEEDED_IN_PACK.get(pack_name or "", frozenset())
    for mod in mods:
        _judge(mod, rules, needed_here)
        if mod.verdict == "park" and mod.confidence == "medium" and mode == "careful":
            mod.verdict, mod.why = "keep", "kept, possibly client-only: " + mod.why
        if mod.verdict == "park" and mod.confidence in ("high", "medium") and mod.has_data:
            mod.verdict, mod.why = "keep", "kept, because it also carries game data (recipes or tags), although " + mod.why # it carries recipes/tags/loot tables, which the server reads even without the code

    changed = True # nothing that stays may be left without a mod it needs
    while changed:
        changed = False
        staying = [mod for mod in mods if mod.verdict == "keep"]
        for candidate in mods:
            if candidate.verdict != "park" or candidate.confidence == "set":
                continue
            for other in staying:
                if (
                    (candidate.ids & other.needs)
                    or (candidate.modrinth_project and candidate.modrinth_project in other.modrinth_needs)
                    or (candidate.curseforge_project and candidate.curseforge_project in other.curseforge_needs)
                ):
                    candidate.verdict = "keep"
                    candidate.why = f"kept, because {other.name or other.file} needs it, although " + candidate.why
                    changed = True
                    break

    parked = [mod for mod in mods if mod.verdict == "park"]
    flagged = [mod for mod in mods if mod.verdict == "keep" and mod.why.startswith("kept,")]
    if parked:
        target = folder / PARKED_FOLDER
        target.mkdir(exist_ok=True)
        for mod in parked:
            os.rename(mod.path, target / mod.file)
        index = [
            {"file": mod.file, "name": mod.name, "ids": sorted(mod.ids), "sha1": mod.sha1, "confidence": mod.confidence, "why": mod.why, "from": "mods"}
            for mod in parked
        ]
        write_text(target / "index.json", json.dumps({"version": 1, "mods": index}, indent=1))
        write_text(
            target / "README.txt",
            "These mods came with the modpack but only do something in a player's own game\n"
            "(menus, shaders, maps, sounds). The installer moved them here so the server does\n"
            "not load them. Nothing was deleted.\n\n"
            "If the server needs one of them after all, move its file back into the mods folder\n"
            "and restart. index.json says why each one was set aside.\n",
        )
        note(f"Set aside {plural(len(parked), 'client-only mod')} in the folder {PARKED_FOLDER} (nothing was deleted):")
        for mod in parked[:60]:
            note(f"  {mod.file}: {mod.why}")
        if len(parked) > 60:
            note(f"  ... and {len(parked) - 60} more, listed in {PARKED_FOLDER}/index.json")
    else:
        note("No client-only mods found")
    for mod in flagged[:40]:
        note(f"  {mod.file}: {mod.why}")
    REPORT["client_mods"] = [
        {"file": mod.file, "name": _one_line(mod.name or "", 80), "action": "parked" if mod.verdict == "park" else "kept", "confidence": mod.confidence, "why": _one_line(mod.why, 300)}
        for mod in (parked + flagged)[:400]
    ]
