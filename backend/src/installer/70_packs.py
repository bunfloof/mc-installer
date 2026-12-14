# three shapes, told apart by content never by name: server pack (read in 55_detect), modrinth .mrpack, curseforge manifest. the last two are client packs so they get the client-only check (72_modcheck), server packs go in as the author made them

MODRINTH_API = Hosts("api.modrinth.com")
MODRINTH_HOSTS = Hosts("cdn.modrinth.com", "github.com", "raw.githubusercontent.com", "gitlab.com") + GITHUB_HOSTS
CURSEFORGE_API = Hosts("api.curseforge.com")
CURSEFORGE_CDN = Hosts("edge.forgecdn.net", "mediafilez.forgecdn.net", "mediafiles.forgecdn.net")
CURSEFORGE_SHARED = Hosts("shared-profile-media.forgecdn.net") # where cf keeps packs its app shares by profile code (the api points downloads there)

_CLIENT_ONLY_TOP = frozenset( # top level names in a client pack a server has no use for
    {
        "shaderpacks",
        "resourcepacks",
        "texturepacks",
        "screenshots",
        "saves",
        "options.txt",
        "optionsof.txt",
        "optionsshaders.txt",
        "servers.dat",
        "servers.dat_old",
        "launcher_profiles.json",
        "minecraftinstance.json",
        ".curseclient",
        "essential",
    }
)
_WINDOWS_SCRIPTS = (".bat", ".cmd", ".ps1", ".command", ".exe")
_PLAYER_LISTS = frozenset(
    {
        "ops.json",
        "whitelist.json",
        "banned-players.json",
        "banned-ips.json",
        "usercache.json",
        "ops.txt",
        "white-list.txt",
        "banned-players.txt",
        "banned-ips.txt",
    }
)

AFTER_APPLY = [] # stuff done to the server folder right after the new files land
EVIDENCE = {} # what the sources learned about each mod file, for the mod check: file name -> facts
_PANEL = {}


def use_plan(plan):
    _PANEL.clear()
    _PANEL.update(plan.get("panel") or {})
    _PANEL["remove"] = frozenset(str(name).strip("/") for name in plan.get("remove") or [])


def stays_on_server(name): # whether the server's own file/folder name survives this install
    return exists(ROOT / name) and name not in _PANEL.get("remove", frozenset())



def ask_panel(action, payload): # cf lookups go through the panel since the key stays there, we just get the panel url + a ticket for this install. the url is the admin's so it's allowed to be private
    address, ticket = _PANEL.get("url"), _PANEL.get("ticket")
    if not isinstance(address, str) or not isinstance(ticket, str):
        raise Fail(
            "This pack's files have to be looked up on CurseForge, and this panel has no CurseForge API key set. "
            "Ask your host's support to add one in the Minecraft installer's settings."
        )
    parts = urllib.parse.urlsplit(address)
    if parts.scheme not in ("https", "http") or not parts.hostname:
        raise Fail("The panel's own address in the plan is not usable.")
    body = json.dumps({"ticket": ticket, "action": action, **payload}).encode("utf-8")
    headers = {"Content-Type": "application/json", "Accept": "application/json", "User-Agent": USER_AGENT, "Connection": "close"}

    def once():
        if parts.scheme == "https":
            connection = http.client.HTTPSConnection(parts.hostname, parts.port or 443, timeout=90, context=_TLS)
        else:
            connection = http.client.HTTPConnection(parts.hostname, parts.port or 80, timeout=90)
        try:
            connection.request("POST", parts.path or "/", body=body, headers=headers)
            response = connection.getresponse()
            data = response.read(64 * MB + 1)
        except (OSError, http.client.HTTPException) as error:
            raise _TryAgain(f"the panel did not answer ({error})") from None
        finally:
            connection.close()
        if response.status in (429, 500, 502, 503, 504):
            raise _TryAgain(f"the panel answered with status {response.status}")
        try:
            answer = json.loads(data)
        except ValueError:
            answer = None
        if response.status != 200 or not isinstance(answer, dict):
            reason = ""
            if isinstance(answer, dict) and isinstance(answer.get("errors"), list) and answer["errors"]:
                reason = _one_line(answer["errors"][0], 300)
            raise Fail(reason or f"The panel refused to look up this pack's files (status {response.status}).")
        return answer

    return _with_retries(once, "the pack's file list from the panel")



def fetch_pack_file(spec, hosts, what="the pack"): # the pack archive as a local file: downloaded, or one already in the server folder
    if not isinstance(spec, dict):
        raise Fail("The plan does not say where the pack is.")
    if spec.get("path"):
        path = in_server(spec["path"], "pack file")
        if path.is_symlink() or not path.is_file():
            raise Fail(f"'{spec['path']}' is not in the server's files (any more).")
        note(f"Using {spec['path']} from the server's files ({human_size(path.stat().st_size)})")
        if spec.get("remove_after") is True:

            def remove_pack_file():
                with contextlib.suppress(OSError): # only once the pack's in place, until then that file is the only copy
                    path.unlink()
                    note(f"Removed {spec['path']}: its content is installed now")

            AFTER_APPLY.append(remove_pack_file)
        return path
    url = direct_link(spec.get("url"))
    size = spec.get("size") if isinstance(spec.get("size"), int) and spec.get("size") > 0 else None
    if size:
        need_space(size * 3, what)
    target = DOWNLOADS / "pack.zip"
    done = [0]

    def tick(amount):
        done[0] += amount
        if size:
            PROGRESS.update(done[0] / size, f"Downloading {what}: {human_size(done[0])} of {human_size(size)}")
        else:
            PROGRESS.update(0.0, f"Downloading {what}: {human_size(done[0])}")

    hashes = {name: spec.get(name) for name in ("sha512", "sha256", "sha1", "md5") if spec.get(name)}
    download(url, target, hosts, size, hashes, 8 * GB, tick, what)
    note(f"Downloaded {what} ({human_size(target.stat().st_size)})")
    return target


def direct_link(url): # share links of two common file hosts -> their download links
    if not isinstance(url, str):
        raise Fail("The plan does not say where the pack is.")
    parts = urllib.parse.urlsplit(url.strip())
    host = (parts.hostname or "").lower()
    if host in ("www.dropbox.com", "dropbox.com"):
        query = [(key, value) for key, value in urllib.parse.parse_qsl(parts.query) if key != "dl"] + [("dl", "1")]
        return urllib.parse.urlunsplit(parts._replace(query=urllib.parse.urlencode(query)))
    if host == "drive.google.com":
        found = re.search(r"/file/d/([A-Za-z0-9_\-]{10,})", parts.path) or re.search(r"(?:^|&)id=([A-Za-z0-9_\-]{10,})", parts.query)
        if found:
            return f"https://drive.usercontent.google.com/download?id={found.group(1)}&export=download&confirm=t"
    return url.strip()


def open_pack(path, what="pack"): # ('mrpack' | 'curseforge' | 'server', zip or None, folder inside)
    kind = archive_type(path)
    if kind == "tar":
        return "server", None, None
    if kind in ("7z", "rar"):
        raise Fail(f"The {what} is a .{kind} file, which cannot be unpacked here. Unpack it on your computer and zip the folder as a normal .zip file.")
    if kind != "zip":
        start = b""
        with contextlib.suppress(OSError), open(path, "rb") as handle:
            start = handle.read(512).lstrip().lower()
        if start.startswith((b"<!doctype", b"<html", b"<head", b"<?xml")):
            raise Fail(
                f"The link did not lead to the {what} itself but to a web page (a download page or a login). "
                "Use the direct download link, or upload the file to the server and choose it there."
            )
        raise Fail(f"The {what} is not a zip file.")
    pack = ZipPack(path, what)
    prefix = pack.wrapper()
    inside = (lambda name: (prefix / name) if prefix else PurePosixPath(name))
    if pack.has(inside("modrinth.index.json")):
        return "mrpack", pack, prefix
    manifest = None
    if pack.has(inside("manifest.json")):
        with contextlib.suppress(Fail):
            manifest = pack.read_json(inside("manifest.json"), 16 * MB)
    if isinstance(manifest, dict) and manifest.get("manifestType") == "minecraftModpack":
        mods = inside("mods")
        bundled = sum(1 for rel in pack.files if rel.parts[: len(mods.parts)] == mods.parts and rel.suffix.lower() == ".jar")
        if bundled < 3: # a server pack might carry the launcher's manifest next to its real mods, then the zip's mods are the pack and we never download from the manifest
            return "curseforge", pack, prefix
    return "server", pack, prefix


def unpack_overrides(pack, prefix, destination, label): # copies one of a client pack's folders over the new server files, returns the count
    skipped = set()

    def wanted(rel):
        if rel.parts[0].lower() in _CLIENT_ONLY_TOP:
            skipped.add(rel.parts[0])
            return None
        if is_reserved(rel):
            return None
        return rel

    count, _size = pack.unpack(destination, prefix, wanted)
    if count:
        note(f"Copied {plural(count, 'file')} from the pack's {label} folder")
    if skipped:
        note(f"Left out, because a server has no use for them: {', '.join(sorted(skipped))}")
    return count


def tidy_pack(folder): # drops start scripts (the panel starts the server, most of them wait for input anyway), windows files, installer leftovers, bundled java, logs, and the author's eula.txt + player lists. accepting the eula is the customer's call
    for wrong, right in (("Mods", "mods"), ("Config", "config"), ("Scripts", "scripts"), ("Plugins", "plugins")):
        if (folder / wrong).is_dir() and wrong in entries(folder) and right not in entries(folder): # linux cares about Mods vs mods, loaders only read lowercase
            os.rename(folder / wrong, folder / right)
    scripts = []
    others = []
    for name in entries(folder):
        path = folder / name
        lower = name.lower()
        if path.is_symlink():
            delete(path)
        elif path.is_dir():
            if lower in ("logs", "crash-reports", "jre", "linux and mac launch helpers", "windows launch helpers", WORK_NAME, ".trash"):
                delete(path)
                others.append(name + "/")
        elif lower.endswith(_WINDOWS_SCRIPTS) or (lower.endswith(".sh") and lower != "run.sh" and "java" in read_text(path, 512 * KB).lower()):
            delete(path)
            scripts.append(name)
        elif (
            lower in _PLAYER_LISTS
            or lower in ("eula.txt", "eulawrapper.jar", ".manifest.json", "ftb-server-installer.log")
            or lower.startswith("install_java")
            or lower.endswith((".jar.log", "installer.log"))
        ):
            delete(path)
            others.append(name)
    if scripts:
        note(f"Left out the pack's own start scripts ({', '.join(scripts[:6])}{', ...' if len(scripts) > 6 else ''}): the panel starts the server")
    if others:
        note(f"Left out: {', '.join(others[:10])}{', ...' if len(others) > 10 else ''}")

    for name in entries(folder):
        if (folder / name / "level.dat").is_file() and stays_on_server(name): # a world the pack ships must never get mixed into one the server already has
            delete(folder / name)
            warn(
                f"The pack brings its own world '{name}', but the server already has one of that name, which was kept. "
                "To use the pack's world, tick your world for removal and install again."
            )


def _properties(text):
    found = {}
    for line in text.splitlines():
        if line.strip() and not line.lstrip().startswith(("#", "!")) and "=" in line:
            name, _, value = line.partition("=")
            found[name.strip()] = value.strip()
    return found


def _set_properties(text, changes):
    lines = text.splitlines()
    left = dict(changes)
    for index, line in enumerate(lines):
        name = line.partition("=")[0].strip()
        if name in left and not line.lstrip().startswith("#"):
            lines[index] = f"{name}={left.pop(name)}"
    lines += [f"{name}={value}" for name, value in left.items()]
    return "\n".join(lines) + "\n"


def settle_properties(folder): # the server's own server.properties wins (name, motd, difficulty etc are the customer's). from the pack we only take the world type (only while there's no world yet), flying (lots of mods need it) and a longer watchdog. if the pack's is the only one it gets used, but it can't bind its own ip or quietly turn off online-mode
    mine = folder / "server.properties"
    for other in ("default-server.properties", "server.properties.default"):
        if not mine.is_file() and (folder / other).is_file():
            shutil.copyfile(folder / other, mine)
    if not mine.is_file():
        return
    pack_text = read_text(mine, 1 * MB)
    pack = _properties(pack_text)
    if stays_on_server("server.properties"):
        own = _properties(read_text(ROOT / "server.properties", 1 * MB))
        delete(mine)
        changes = {}
        world = own.get("level-name") or "world"
        if not stays_on_server(world):
            for name in ("level-type", "generator-settings"):
                if pack.get(name) and pack[name] != own.get(name):
                    changes[name] = pack[name]
        if pack.get("allow-flight") == "true" and own.get("allow-flight") != "true":
            changes["allow-flight"] = "true"
        with contextlib.suppress(ValueError):
            wanted, current = int(pack.get("max-tick-time", "")), int(own.get("max-tick-time", "60000"))
            if wanted == -1 or (current != -1 and wanted > current):
                changes["max-tick-time"] = str(wanted)
        if changes:

            def apply():
                path = ROOT / "server.properties"
                if path.is_file() and not path.is_symlink():
                    write_text(path, _set_properties(read_text(path, 1 * MB), changes))
                    note("server.properties: set " + ", ".join(f"{name}={value}" for name, value in changes.items()) + " (the pack needs it)")

            AFTER_APPLY.append(apply)
        return
    changes = {}
    if pack.get("server-ip"):
        changes["server-ip"] = ""
    if pack.get("online-mode") == "false":
        changes["online-mode"] = "true"
        warn(
            "The pack's server.properties switched off the check of players' accounts (online-mode=false). "
            "It was switched back on; change it in server.properties if you really want it off."
        )
    if changes:
        write_text(mine, _set_properties(pack_text, changes))


def _mc_tuple(version):
    return tuple(int(part) for part in re.findall(r"\d+", version or "")[:3])


_JNDI = "org/apache/logging/log4j/core/lookup/JndiLookup.class"
_INTERPOLATOR = "org/apache/logging/log4j/core/lookup/Interpolator.class"
_SIGNATURE = re.compile(r"META-INF/[^/]+\.(SF|RSA|DSA|EC)", re.IGNORECASE)


def _inert_jndi_class(): # inert JndiLookup built byte by byte so what goes into a server's jar is readable here instead of an opaque blob. both lookup() overloads just return null
    def text(value):
        raw = value.encode()
        return b"\x01" + struct.pack(">H", len(raw)) + raw

    def class_named(index):
        return b"\x07" + struct.pack(">H", index)

    constants = [
        text("org/apache/logging/log4j/core/lookup/JndiLookup"), # 1
        class_named(1), # 2: this class
        text("java/lang/Object"), # 3
        class_named(3), # 4: what it extends
        text("org/apache/logging/log4j/core/lookup/StrLookup"), # 5
        class_named(5), # 6: what it implements
        text("<init>"), # 7
        text("()V"), # 8
        b"\x0c" + struct.pack(">HH", 7, 8), # 9: the name and shape of a constructor
        b"\x0a" + struct.pack(">HH", 4, 9), # 10: Object's constructor
        text("lookup"), # 11
        text("(Ljava/lang/String;)Ljava/lang/String;"), # 12
        text("(Lorg/apache/logging/log4j/core/LogEvent;Ljava/lang/String;)Ljava/lang/String;"), # 13
        text("Code"), # 14
    ]

    def method(name, shape, slots, code):
        body = struct.pack(">HHI", 1, slots, len(code)) + code + struct.pack(">HH", 0, 0)
        return struct.pack(">HHHH", 0x0001, name, shape, 1) + struct.pack(">HI", 14, len(body)) + body

    return b"".join(
        [
            b"\xca\xfe\xba\xbe" + struct.pack(">HH", 0, 49), # a class file every Java since 5 reads
            struct.pack(">H", len(constants) + 1),
            *constants,
            struct.pack(">HHH", 0x0021, 2, 4), # public class JndiLookup extends Object
            struct.pack(">HH", 1, 6), # implements StrLookup
            struct.pack(">H", 0), # no fields
            struct.pack(">H", 3), # three methods
            method(7, 8, 1, b"\x2a\xb7\x00\x0a\xb1"), # the constructor: only calls Object's
            method(11, 12, 2, b"\x01\xb0"), # lookup(String): return null
            method(11, 13, 3, b"\x01\xb0"), # lookup(LogEvent, String): return null
            struct.pack(">H", 0),
        ]
    )


def close_log4j_hole(folder, minecraft): # log4shell fix for mc before 1.18.1 (a chat message = rce). the usual fix is a start flag we can't add to the egg's cmd, so we pull the class out of the jar (log4j's own alternative fix). 1.7-1.11 log4j won't start without it, there it gets swapped for the inert one
    version = _mc_tuple(minecraft)
    if not version or version >= (1, 18, 1) or version < (1, 7):
        return
    candidates = _root_files(folder, "*.jar") + sorted((folder / "libraries").rglob("*.jar")) # log4j also sits inside mojang's jar, which mod loaders keep copies of
    inert = _inert_jndi_class()
    fixed = 0
    for path in candidates:
        temporary = path.with_name(path.name + ".mci-tmp")
        try:
            if path.is_symlink() or path.stat().st_size > 300 * MB:
                continue
            with open_zip(path) as source:
                names = source.namelist()
                if _JNDI not in names:
                    continue
                if any(source.getinfo(name).file_size > 4 * MB for name in (_JNDI, _INTERPOLATOR) if name in names): # two small classes in the real library. a jar claiming otherwise isn't that library, and nothing gets read into memory whole
                    warn(f"{path.name} could not be checked for the Log4Shell hole (it is not built like the library)")
                    continue
                if sum(info.file_size for info in source.infolist()) > 2 * GB:
                    warn(f"{path.name} could not be checked for the Log4Shell hole (it unpacks to too much)")
                    continue
                current = source.read(_JNDI)
                if current == inert:
                    continue
                needed = _INTERPOLATOR in names and _JNDI[: -len(".class")].encode() in source.read(_INTERPOLATOR) # a log4j that names the class outright can't live without it
                delete(temporary)
                with zipfile.ZipFile(temporary, "x") as target:
                    for info in source.infolist():
                        if info.filename == _JNDI:
                            if needed:
                                target.writestr(info, inert)
                        elif needed and _SIGNATURE.fullmatch(info.filename):
                            continue # signed jars would reject the changed class, unsigned it loads
                        elif info.file_size <= 8 * MB:
                            target.writestr(info, source.read(info))
                        else:
                            with source.open(info) as old, target.open(info, "w") as new: # chunked, one entry can be hundreds of MB
                                shutil.copyfileobj(old, new, 1 * MB)
            os.replace(temporary, path)
            fixed += 1
        except (OSError, zipfile.BadZipFile, RuntimeError) as error:
            with contextlib.suppress(OSError):
                temporary.unlink()
            warn(f"{path.name} could not be checked for the Log4Shell hole ({error})")
    if fixed:
        note(f"Closed the Log4Shell security hole of Minecraft {minecraft} in {plural(fixed, 'file')}")


def finish_pack(launch, checked): # what every pack install ends with, whatever the shape
    settle_properties(TREE)
    return launch, {"mods": len(mod_jars(TREE)), "mods_checked": bool(checked)}


# server pack


def install_server_pack(path, pack, prefix, hints, what="server pack"):
    PROGRESS.stage("files", f"Unpacking the {what}")
    if pack is None:
        staging = STAGE / "unpacked"
        delete(staging)
        staging.mkdir()
        count, size = unpack_tar(path, staging, what)
        inner = descend_wrappers(staging)
        merge_into(inner, TREE)
        delete(staging)
    else:
        need_space(pack.unpacked_size, "unpacking the " + what)
        done = [0]

        def tick(amount):
            done[0] += amount
            PROGRESS.update(done[0] / max(1, pack.unpacked_size), f"Unpacking the {what}: {human_size(done[0])} of {human_size(pack.unpacked_size)}")

        count, size = pack.unpack(TREE, prefix, lambda rel: None if is_reserved(rel) else rel, tick)
        if pack.skipped_links:
            note(f"Skipped {plural(pack.skipped_links, 'link')} in the {what}")
        pack.close()
    note(f"Unpacked {plural(count, 'file')} ({human_size(size)})")
    inner = descend_wrappers(TREE) # zip of a zip of a folder: step into any single wrapper folders left
    if inner != TREE:
        holding = STAGE / "inner"
        os.rename(inner, holding)
        delete(TREE)
        os.rename(holding, TREE)
    tidy_pack(TREE)
    launch = prepare_server_pack(TREE, hints)
    return finish_pack(launch, False)


# modrinth pack


def install_mrpack(pack, prefix, hints, user_supplied=False):
    inside = (lambda name: (prefix / name) if prefix else PurePosixPath(name))
    index = pack.read_json(inside("modrinth.index.json"), 64 * MB)
    if not isinstance(index, dict) or index.get("formatVersion") != 1 or index.get("game") != "minecraft":
        raise Fail("This Modrinth pack is in a format this installer does not know.")
    wants = index.get("dependencies") if isinstance(index.get("dependencies"), dict) else {}
    minecraft = wants.get("minecraft")
    loader = next((name for name in ("neoforge", "forge", "fabric-loader", "quilt-loader") if wants.get(name)), None)
    if not minecraft or not loader:
        raise Fail("This Modrinth pack does not say which Minecraft version and mod loader it needs.")
    facts = Facts()
    facts.learn("the pack", minecraft, loader, wants[loader])
    note(f"{_one_line(index.get('name') or 'The pack', 80)} {_one_line(index.get('versionId') or '', 40)} is made for {facts.describe()}")

    fetches = []
    left_out = []
    useless = set()
    for item in index.get("files") or []:
        if not isinstance(item, dict):
            continue
        rel = rel_path(item.get("path"), "file path in the pack")
        if is_reserved(rel):
            continue
        env = item.get("env") if isinstance(item.get("env"), dict) else {}
        if env.get("server") == "unsupported":
            left_out.append(rel.name)
            continue
        if rel.parts[0].lower() in _CLIENT_ONLY_TOP:
            useless.add(rel.parts[0])
            continue
        links = [link for link in item.get("downloads") or [] if isinstance(link, str)]
        if not links:
            raise Fail(f"The pack lists '{rel}' without a download address.")
        hashes = item.get("hashes") if isinstance(item.get("hashes"), dict) else {}
        if not hashes.get("sha512") and not hashes.get("sha1"):
            raise Fail(f"The pack lists '{rel}' without a checksum.")
        size = item.get("fileSize") if isinstance(item.get("fileSize"), int) else None
        fetches.append(Fetch(links[0], under(TREE, rel), MODRINTH_HOSTS + CURSEFORGE_CDN, size, hashes, rel.name, True, links[1:]))
        if rel.parts[0] == "mods" and len(rel.parts) == 2:
            EVIDENCE.setdefault(rel.name, {})["pack"] = env.get("server") or "unstated"
    if left_out:
        note(f"The pack marks {plural(len(left_out), 'file')} as not for servers; those are left out")
        REPORT["notes"].append(f"Left out by the pack itself (marked as not for servers): {', '.join(sorted(left_out)[:40])}")
    if useless:
        note(f"Left out, because a server has no use for them: {', '.join(sorted(useless))}")
    need_space(sum(fetch.size or 0 for fetch in fetches) + pack.unpacked_size, "the pack's files")
    PROGRESS.stage("files", "Downloading the pack's files")
    download_all(fetches, "Downloading the pack's files")
    note(f"Downloaded {plural(len(fetches), 'file')}")
    unpack_overrides(pack, inside("overrides"), TREE, "overrides")
    unpack_overrides(pack, inside("server-overrides"), TREE, "server-overrides")
    pack.close()
    tidy_pack(TREE)

    PROGRESS.stage("check", "Checking the mods")
    check_client_mods(TREE, facts.loader, facts.minecraft)
    PROGRESS.stage("loader", f"Installing {facts.describe()}")
    launch = install_software({"loader": facts.loader, "minecraft": facts.minecraft, "version": facts.loader_version})
    place_software()
    return finish_pack(launch, True)


# curseforge pack

_CF_FOLDERS = {"mod": "mods", "datapack": "datapacks"}
_CF_LEFT_OUT = {"resourcepack": "resource packs", "shader": "shader packs", "world": "worlds", "other": "other files"}


def _plain_file_name(name): # a cf file name that's safe to use as is, or None
    if not isinstance(name, str) or not name or len(name) > 200 or name.startswith(".") or name in (".", ".."):
        return None
    if any(ch in name for ch in "/\\\0") or any(ord(ch) < 32 for ch in name):
        return None
    return name


def _modrinth_by_sha1(hashes): # where modrinth has the files with these sha1s: sha1 -> (url, size)
    found = {}
    hashes = [value for value in hashes if isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value)]
    for start in range(0, len(hashes), 300):
        try:
            answer = post_json(
                "https://api.modrinth.com/v2/version_files",
                MODRINTH_API,
                {"hashes": hashes[start : start + 300], "algorithm": "sha1"},
                what="Modrinth's file lookup",
            )
        except Fail:
            return found
        for sha1, version in (answer or {}).items():
            for item in (version or {}).get("files") or []:
                if (item.get("hashes") or {}).get("sha1") == sha1 and isinstance(item.get("url"), str):
                    found[sha1] = (item["url"], item.get("size"))
    return found


_OWN_NAME = [""] # the name a cf pack gives itself in its file list, for packs the panel can't name


def install_curseforge_manifest(pack, prefix, hints, pack_name=None):
    inside = (lambda name: (prefix / name) if prefix else PurePosixPath(name))
    manifest = pack.read_json(inside("manifest.json"), 32 * MB)
    if not isinstance(manifest, dict) or manifest.get("manifestType") != "minecraftModpack":
        raise Fail("The pack has no CurseForge file list (manifest.json).")
    minecraft, loader, loader_version, java = curseforge_manifest_target(manifest)
    facts = Facts()
    facts.learn("the pack", minecraft, loader, loader_version, java)
    if isinstance(hints, dict):
        facts.learn("the pack's page", hints.get("minecraft"), hints.get("loader"), hints.get("loader_version"), hints.get("java"))
    if not facts.complete():
        raise Fail("The pack's file list does not say which Minecraft version and mod loader it needs.")
    title = _one_line(manifest.get("name") or pack_name or "The pack", 80)
    _OWN_NAME[0] = _one_line(manifest.get("name") or "", 80)
    named = " ".join(part for part in (title, _one_line(manifest.get("version") or "", 40)) if part)
    note(f"{named} is made for {facts.describe()}")

    wanted = []
    for item in manifest.get("files") or []:
        if isinstance(item, dict) and isinstance(item.get("projectID"), int) and isinstance(item.get("fileID"), int):
            wanted.append((item["projectID"], item["fileID"], item.get("required") is not False))
    if len(wanted) > 4000:
        raise Fail("The pack lists more files than this installer accepts.")
    PROGRESS.stage("files", "Looking up the pack's files")
    resolved = {}
    unknown = []
    for start in range(0, len(wanted), 400):
        answer = ask_panel("files", {"files": [[project, file] for project, file, _ in wanted[start : start + 400]]})
        for item in answer.get("files") or []:
            if isinstance(item, dict) and isinstance(item.get("file"), int):
                resolved[item["file"]] = item
        unknown += [pair for pair in answer.get("missing") or [] if isinstance(pair, list)]

    fetches = []
    blocked = []
    left_out = {}
    for project, file, required in wanted:
        item = resolved.get(file)
        if item is None:
            REPORT["missing"].append({"name": f"CurseForge project {project}, file {file}", "why": "CurseForge no longer has this file", "required": required})
            continue
        kind = item.get("kind") if item.get("kind") in ("mod", "datapack", "resourcepack", "shader", "world", "other") else "other"
        name = _plain_file_name(item.get("name"))
        if kind not in _CF_FOLDERS or name is None:
            left_out[kind] = left_out.get(kind, 0) + 1
            continue
        target = TREE / _CF_FOLDERS[kind] / name
        if kind == "mod":
            EVIDENCE.setdefault(name, {}).update(
                curseforge=item.get("sides") or "unknown",
                slug=item.get("slug"),
                title=item.get("title"),
                project=project,
                needs=[number for number in item.get("needs") or [] if isinstance(number, int)],
            )
        size = item.get("size") if isinstance(item.get("size"), int) and item["size"] > 0 else None
        sha1 = item.get("sha1") if isinstance(item.get("sha1"), str) else None
        if isinstance(item.get("url"), str) and item["url"]:
            fetches.append(Fetch(item["url"].replace(" ", "%20"), target, CURSEFORGE_CDN, size, {"sha1": sha1}, name, True))
        else:
            blocked.append((item, target, size, sha1, required))

    if blocked:
        elsewhere = _modrinth_by_sha1([sha1 for _item, _target, _size, sha1, _required in blocked]) # author blocks 3rd party downloads on cf for these. lots are on modrinth too and the same checksum finds them
        for item, target, size, sha1, required in blocked:
            if sha1 in elsewhere:
                url, other_size = elsewhere[sha1]
                fetches.append(Fetch(url, target, MODRINTH_HOSTS, size or other_size, {"sha1": sha1}, target.name, True))
            else:
                REPORT["missing"].append(
                    {
                        "name": target.name,
                        "folder": target.parent.name,
                        "why": "its author does not allow downloads outside CurseForge's own app",
                        "page": item.get("page"),
                        "sha1": sha1,
                        "required": required,
                    }
                )
    need_space(sum(fetch.size or 0 for fetch in fetches) + pack.unpacked_size, "the pack's files")
    PROGRESS.stage("files", "Downloading the pack's files")
    download_all(fetches, "Downloading the pack's files")
    note(f"Downloaded {plural(len(fetches), 'file')}")
    for kind, count in sorted(left_out.items()):
        note(f"Left out {plural(count, 'file')} of the kind '{_CF_LEFT_OUT[kind]}': a server has no use for them")
    if REPORT["missing"]:
        warn(
            f"{plural(len(REPORT['missing']), 'file')} of the pack could not be downloaded automatically. "
            "They are listed at the end and on the Modpacks page, with where to get them."
        )

    overrides = manifest.get("overrides") if isinstance(manifest.get("overrides"), str) else "overrides"
    unpack_overrides(pack, inside(rel_path(overrides, "overrides folder").as_posix()), TREE, "overrides")
    pack.close()
    tidy_pack(TREE)

    PROGRESS.stage("check", "Checking the mods")
    check_client_mods(TREE, facts.loader, facts.minecraft, list_key(_PANEL.get("pack_slug") or title))
    PROGRESS.stage("loader", f"Installing {facts.describe()}")
    launch = install_software({"loader": facts.loader, "minecraft": facts.minecraft, "version": facts.loader_version})
    if facts.java and facts.java > launch.java:
        launch.java = facts.java
    place_software()
    return finish_pack(launch, True)


# sources

PACK_STAGES = [("fetch", 25), ("files", 40), ("check", 5), ("loader", 20), ("apply", 10)]


def install_pack_archive(path, hints, what="pack", user_supplied=False): # whatever kind of pack the archive at path is
    shape, pack, prefix = open_pack(path, what)
    if shape == "mrpack":
        note("This is a Modrinth pack (.mrpack)")
        return install_mrpack(pack, prefix, hints, user_supplied)
    if shape == "curseforge":
        note("This is a CurseForge pack in the launcher's format: its mods are downloaded from CurseForge")
        return install_curseforge_manifest(pack, prefix, hints)
    return install_server_pack(path, pack, prefix, hints, what)


def _start_over(): # clears the work folders after a first attempt that turned out unusable
    for folder in (TREE, SOFT):
        delete(folder)
        folder.mkdir()
    EVIDENCE.clear()


def source_mrpack(plan): # modrinth pack
    source = plan["source"]
    PROGRESS.stage("fetch", "Downloading the pack")
    path = fetch_pack_file(source.get("file"), MODRINTH_HOSTS, "the pack")
    shape, pack, prefix = open_pack(path, "pack")
    if shape != "mrpack":
        raise Fail("The file Modrinth lists for this version is not a Modrinth pack.")
    return install_mrpack(pack, prefix, source.get("hints"))


def source_curseforge(plan): # cf pack: its server pack if the author published a usable one, otherwise built from the client files
    source = plan["source"]
    hints = source.get("hints")
    server_pack = source.get("server_pack")
    if isinstance(server_pack, dict):
        PROGRESS.stage("fetch", "Downloading the server pack")
        path = fetch_pack_file(server_pack, CURSEFORGE_CDN, "the server pack")
        try:
            shape, pack, prefix = open_pack(path, "server pack")
            if shape == "server":
                return install_server_pack(path, pack, prefix, hints)
            if shape == "curseforge":
                note("The author's server pack is the pack in the launcher's format: its mods are downloaded from CurseForge")
                return install_curseforge_manifest(pack, prefix, hints, source.get("name"))
            raise NotServerPack("it is a Modrinth pack")
        except NotServerPack as reason:
            if not isinstance(source.get("client"), dict):
                raise Fail(f"The file published as this version's server pack cannot be used: {reason}.") from None
            note(f"The file published as this version's server pack cannot be used: {reason}.")
            note("Building the server from the pack's client files instead")
            _start_over()
            with contextlib.suppress(OSError):
                path.unlink()
    PROGRESS.stage("fetch", "Downloading the pack")
    path = fetch_pack_file(source.get("client"), CURSEFORGE_CDN, "the pack")
    shape, pack, prefix = open_pack(path, "pack")
    if shape != "curseforge":
        raise Fail("The file CurseForge lists for this version is not a CurseForge pack.")
    return install_curseforge_manifest(pack, prefix, hints, source.get("name"))


def source_profile(plan): # pack shared from the cf app by profile code
    code = plan["source"].get("code")
    if not isinstance(code, str) or not re.fullmatch(r"[A-Za-z0-9_\-]{1,64}", code):
        raise Fail("That is not a usable profile code.")
    PROGRESS.stage("fetch", "Fetching the shared profile")
    target = DOWNLOADS / "pack.zip"
    try:
        download(f"https://api.curseforge.com/v1/shared-profile/{code}", target, CURSEFORGE_API + CURSEFORGE_CDN + CURSEFORGE_SHARED, None, None, 4 * GB, None, "the shared profile")
    except Fail as failure:
        if "not found" in str(failure):
            raise Fail("CurseForge does not know this profile code. Codes stop working seven days after they are made: make a new one in the CurseForge app.") from None
        raise
    shape, pack, prefix = open_pack(target, "shared profile")
    if shape != "curseforge":
        inner = next((rel.parent for rel in pack.files if rel.name == "manifest.json" and len(rel.parts) <= 3), None) # manifest might be one folder down
        if inner is None:
            raise Fail("The shared profile does not contain a CurseForge file list.")
        prefix = inner if inner.parts else None
    launch, details = install_curseforge_manifest(pack, prefix, plan["source"].get("hints"))
    if _OWN_NAME[0]:
        details["title"] = _OWN_NAME[0] # panel only knows the code, show the name the profile has in the customer's app
    return launch, details


def source_archive(plan): # uploaded to the server's files, or behind a link
    source = plan["source"]
    PROGRESS.stage("fetch", "Getting the pack")
    path = fetch_pack_file(source.get("file"), ANYWHERE, "the pack")
    return install_pack_archive(path, source.get("hints"), "pack", True)
