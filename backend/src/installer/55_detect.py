# a "server pack" is whatever the author zipped (forge already installed, mods + a script that downloads forge, just mods, a downloader stub...). nothing in it ever gets run, we just read it to figure out mc version + loader and how it starts

_MC = re.compile(r"^(?:1\.\d{1,2}(?:\.\d{1,2})?|[2-9]\d\.\d{1,2}(?:\.\d{1,2})?)$")
_LOADERS = {
    "forge": "forge",
    "minecraftforge": "forge",
    "neoforge": "neoforge",
    "neoforged": "neoforge",
    "fabric": "fabric",
    "fabric-loader": "fabric",
    "fabricloader": "fabric",
    "quilt": "quilt",
    "quilt-loader": "quilt",
    "quiltloader": "quilt",
    "legacyfabric": "legacy_fabric",
    "legacy_fabric": "legacy_fabric",
    "vanilla": "vanilla",
}
_JAVA_RELEASES = (8, 11, 16, 17, 21, 25)

_FORGE_INSTALLER = re.compile(r"forge-(\d[\w.]{0,40}?)-(\d[\w.]{0,40}?)(?:-\d[\w.]{0,40})?-installer\.jar", re.I)
_FORGE_JAR = re.compile(r"^(?:forge|minecraftforge-universal)-(\d[\w.]*?)-(\d[\w.]*?)(?:-\d[\w.]*?)?(?:-universal|-shim|-server)?\.jar$", re.I)
_NEOFORGE_INSTALLER = re.compile(r"neoforge-(\d[\w.\-]{0,60}?)-installer\.jar", re.I) # every repeatable part has a max length and spaces only match within a line. otherwise a crafted start script (half a meg of neoforge-1neoforge-1... or blank lines) keeps an install busy until wings gives up
_FABRIC_LAUNCHER = re.compile(r"fabric-server-mc\.(\d[\w.\-]{0,40}?)-loader\.(\d[\w.+\-]{0,40}?)-launcher\.[\w.]{1,40}\.jar", re.I)


class NotServerPack(Exception):
    """Whatever's in the server pack slot can't be installed as a server."""


class Facts: # mc version, loader, loader version, java. first source to say something wins, later ones only fill gaps
    def __init__(self):
        self.minecraft = None
        self.loader = None
        self.loader_version = None
        self.java = None
        self.said_by = []

    def learn(self, source, minecraft=None, loader=None, loader_version=None, java=None):
        loader = _LOADERS.get(str(loader or "").strip().lower().replace(" ", ""))
        minecraft = str(minecraft or "").strip().rstrip(".")
        loader_version = str(loader_version or "").strip()
        told = False
        if minecraft and _MC.match(minecraft) and not self.minecraft:
            self.minecraft = minecraft
            told = True
        if loader and not self.loader:
            self.loader = loader
            told = True
        if loader_version and _VERSION.match(loader_version) and not self.loader_version:
            if loader and loader == self.loader: # a version only means something with its loader
                self.loader_version = _plain_loader_version(loader, loader_version, self.minecraft or minecraft)
                told = True
        try:
            java = int(java)
        except (TypeError, ValueError):
            java = None
        if java in _JAVA_RELEASES and (self.java is None or java > self.java):
            self.java = java
            told = True
        if told:
            self.said_by.append(source)

    def complete(self):
        return bool(self.minecraft and self.loader)

    def describe(self):
        if not self.loader:
            return "nothing"
        text = {"forge": "Forge", "neoforge": "NeoForge", "fabric": "Fabric", "quilt": "Quilt", "legacy_fabric": "Legacy Fabric", "vanilla": "Vanilla"}[self.loader]
        if self.loader_version:
            text += " " + self.loader_version
        if self.minecraft:
            text += " for Minecraft " + self.minecraft
        return text


def _plain_loader_version(loader, version, minecraft): # '1.7.10-10.13.4.1614-1.7.10' and '1.20.1-47.4.0' -> the loader's own number
    if loader in ("forge", "neoforge") and minecraft:
        if version.startswith(minecraft + "-"):
            version = version[len(minecraft) + 1 :]
        if version.endswith("-" + minecraft):
            version = version[: -len(minecraft) - 1]
    return version


def minecraft_of_neoforge(version): # neoforge numbers after mc: 21.1.x is 1.21.1, 20.4.x is 1.20.4, and from 2026 26.1.2.x is 26.1.2
    parts = version.split(".")
    try:
        first, second = int(parts[0]), int(parts[1])
    except (IndexError, ValueError):
        return None
    if first >= 25:
        third = parts[2] if len(parts) >= 4 and parts[2].isdigit() else "0"
        return f"{first}.{second}" + (f".{third}" if third != "0" else "")
    return f"1.{first}" + (f".{second}" if second else "")


# what a jar says about itself


def _manifest_of(archive): # main section of META-INF/MANIFEST.MF as a dict
    data = _member(archive, "META-INF/MANIFEST.MF")
    if data is None:
        return {}
    text = data.decode("utf-8", "replace")
    text = text.replace("\r\n", "\n").replace("\n ", "")
    found = {}
    for line in text.split("\n\n")[0].splitlines():
        name, _, value = line.partition(":")
        if value:
            found[name.strip()] = value.strip()
    return found


def _member(archive, name, limit=4 * MB):
    try:
        info = archive.getinfo(name)
        if info.file_size > limit:
            return None
        return archive.read(info)
    except (KeyError, OSError, zipfile.BadZipFile, RuntimeError, NotImplementedError):
        return None


def jar_facts(path): # {'kind', 'minecraft', 'loader', 'loader_version', 'java', 'main'}. kind: 'forge' (old forge jar), 'fabric' (server launcher), 'server' (mojang's jar or paper etc), 'starter', 'installer' or None. read from the content because file names lie (one pack ships forge 36.1.3 as forge-1.16.4-35.1.37.jar, lol)
    found = {"kind": None, "minecraft": None, "loader": None, "loader_version": None, "java": None, "main": None, "whole": False}
    try:
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 1 * GB:
            return found
        archive = open_zip(path)
    except (OSError, zipfile.BadZipFile):
        return found
    with archive:
        manifest = _manifest_of(archive)
        main = manifest.get("Main-Class") or ""
        found["main"] = main or None
        names = set(archive.namelist()) if len(archive.filelist) < 60_000 else set()

        if "serverstarter" in main.lower() or main.startswith("net.neoforged.serverstarterjar"):
            found["kind"] = "starter"
            return found
        if "install_profile.json" in names or main.endswith("SimpleInstaller"):
            found["kind"] = "installer"
            return found

        launch = manifest.get("ServerLaunchArgs") or ""
        if "--fml.forgeVersion" in launch:
            forge = re.search(r"--fml\.forgeVersion\s+(\S+)", launch) # forge for 1.13-1.16
            minecraft = re.search(r"--fml\.mcVersion\s+(\S+)", launch)
            found.update(kind="forge", loader="forge", loader_version=forge and forge.group(1), minecraft=minecraft and minecraft.group(1))
            return found

        properties = _member(archive, "install.properties", 64 * KB)
        if properties and b"fabric-loader-version" in properties:
            text = properties.decode("utf-8", "replace")
            loader = re.search(r"(?m)^fabric-loader-version=(\S+)", text)
            game = re.search(r"(?m)^game-version=(\S+)", text)
            found.update(kind="fabric", loader="fabric", loader_version=loader and loader.group(1), minecraft=game and game.group(1))
            return found

        version = _member(archive, "version.json")
        if version:
            try:
                data = json.loads(version.decode("utf-8", "replace"))
            except ValueError:
                data = {}
            identity = str(data.get("id") or "")
            if "world_version" in data or "protocol_version" in data:
                found.update(kind="server", minecraft=identity or data.get("name"), java=data.get("java_version")) # mojang's own description: vanilla, or paper/purpur and friends
                return found
            forge = re.match(r"^(\d[\w.]*?)-[Ff]orge(?:\d[\w.]*?-)?-?(\d+\.\d+\.\d+\.\d+)", identity)
            if forge:
                found.update(kind="forge", loader="forge", minecraft=data.get("inheritsFrom") or data.get("jar") or forge.group(1), loader_version=forge.group(2)) # forge for 1.6-1.12
                return found

        old = _member(archive, "forgeversion.properties", 64 * KB)
        if old:
            text = old.decode("utf-8", "replace") + "\n" + (_member(archive, "fmlversion.properties", 64 * KB) or b"").decode("utf-8", "replace") # forge for 1.5.2 and older
            numbers = [re.search(rf"(?m)^forge\.{part}\.number=(\d+)", text) for part in ("major", "minor", "revision", "build")]
            minecraft = re.search(r"(?m)^fmlbuild\.mcversion=(\S+)", text)
            if all(numbers):
                found.update(kind="forge", loader="forge", loader_version=".".join(number.group(1) for number in numbers), minecraft=minecraft and minecraft.group(1))
                found["whole"] = "net/minecraft/server/MinecraftServer.class" in names # forge back then got merged into mojang's server jar, a jar with both is the whole server and needs nothing next to it
                return found

        if main.startswith(("cpw.mods.fml", "net.minecraftforge")):
            found["kind"] = "forge"
            found["loader"] = "forge"
        elif main.startswith(("net.minecraft.", "io.papermc.", "org.bukkit.", "org.spongepowered.", "com.velocitypowered.", "net.md_5.")):
            found["kind"] = "server"
        elif main.startswith("net.fabricmc."):
            found["kind"] = "fabric"
            found["loader"] = "fabric"
        elif main.startswith("org.quiltmc."):
            found["kind"] = "quilt"
            found["loader"] = "quilt"
    return found


# gathering facts


def _root_files(folder, pattern):
    return sorted(path for path in folder.glob(pattern) if path.is_file() and not path.is_symlink())


def _facts_from_variables(folder, facts): # ServerPackCreator's variables.txt, the most common kind of server pack
    text = read_text(folder / "variables.txt", 256 * KB)
    if not text:
        return
    values = {}
    for line in text.splitlines():
        name, _, value = line.partition("=")
        values[name.strip().upper()] = value.strip().strip("\"'")
    java = values.get("RECOMMENDED_JAVA_VERSION", "")
    facts.learn(
        "variables.txt",
        values.get("MINECRAFT_VERSION"),
        values.get("MODLOADER"),
        values.get("MODLOADER_VERSION"),
        java if java.isdigit() else None,
    )


def _facts_from_text(source, text, facts): # version strings in a start script or config
    for match in _NEOFORGE_INSTALLER.finditer(text):
        facts.learn(source, minecraft_of_neoforge(match.group(1)), "neoforge", match.group(1))
    for match in _FORGE_INSTALLER.finditer(text):
        if "$" not in match.group(0) and "%" not in match.group(0):
            facts.learn(source, match.group(1), "forge", match.group(2))
    for match in _FABRIC_LAUNCHER.finditer(text):
        facts.learn(source, match.group(1), "fabric", match.group(2))

    def stated(*names):
        for name in names:
            found = re.search(rf"(?im)^[ \t]*(?:set[ \t]+|export[ \t]+|local[ \t]+)?\"?{name}\"?[ \t]*[=:][ \t]*[\"']?(\d[\w.+\-]{{0,60}})", text)
            if found:
                return found.group(1)
        return None

    minecraft = stated("MINECRAFT_VERSION", "MC_VERSION", "MCVERSION", "MCVER", "MINECRAFT")
    neoforge = stated("NEOFORGE_VERSION", "NEOFORGEVER", "NEOFORGE")
    forge = stated("FORGE_VERSION", "FORGEVERSION", "FORGEVER", "FORGE")
    fabric = stated("FABRIC_VERSION", "FABRIC_LOADER_VERSION", "FABRICVERSION", "FABRICVER")
    quilt = stated("QUILT_VERSION", "QUILT_LOADER_VERSION")
    if neoforge:
        facts.learn(source, minecraft or minecraft_of_neoforge(neoforge), "neoforge", neoforge)
    elif forge:
        facts.learn(source, minecraft, "forge", forge)
    elif fabric:
        facts.learn(source, minecraft, "fabric", fabric)
    elif quilt:
        facts.learn(source, minecraft, "quilt", quilt)
    elif minecraft:
        facts.learn(source, minecraft)
    java = re.search(r"(?i)requires?\s+java\s+(\d+)|JAVA_VERSION\s*=\s*\"?(\d+)", text)
    if java:
        facts.learn(source, java=java.group(1) or java.group(2))


def _facts_from_names(folder, facts): # loader files in the pack: installer jars, an installed loader's folders, jars
    for path in _root_files(folder, "*.jar"):
        name = path.name
        match = _NEOFORGE_INSTALLER.fullmatch(name)
        if match:
            facts.learn(name, minecraft_of_neoforge(match.group(1)), "neoforge", match.group(1))
            continue
        match = _FORGE_INSTALLER.fullmatch(name)
        if match:
            facts.learn(name, match.group(1), "forge", match.group(2))
    for base, loader in (
        ("libraries/net/neoforged/neoforge", "neoforge"),
        ("libraries/net/neoforged/forge", "neoforge"),
        ("libraries/net/minecraftforge/forge", "forge"),
    ):
        for path in sorted((folder / base).glob("*/unix_args.txt")):
            version = path.parent.name
            if loader == "neoforge" and base.endswith("/neoforge"):
                facts.learn(base, minecraft_of_neoforge(version), loader, version)
            else:
                minecraft, _, rest = version.partition("-")
                facts.learn(base, minecraft, loader, rest)
    for path in _root_files(folder, "*.jar"):
        told = jar_facts(path)
        if told["kind"] in ("forge", "fabric") and told["loader_version"]:
            facts.learn(path.name, told["minecraft"], told["loader"], told["loader_version"])
    for path in _root_files(folder, "*.jar"):
        match = _FORGE_JAR.match(path.name) or _FABRIC_LAUNCHER.fullmatch(path.name)
        if match:
            facts.learn(path.name, match.group(1), "fabric" if "fabric" in path.name.lower() else "forge", match.group(2))


def _facts_from_manifest(folder, facts):
    data = read_json(folder / "manifest.json")
    if not isinstance(data, dict):
        return
    if data.get("manifestType") == "minecraftModpack":
        minecraft, loader, version, java = curseforge_manifest_target(data)
        facts.learn("manifest.json", minecraft, loader, version, java)
    elif data.get("minecraftVersion") and data.get("modloader"):
        facts.learn("manifest.json", data.get("minecraftVersion"), data.get("modloader"), data.get("modloaderVersion")) # ServerPackCreator's own list


def curseforge_manifest_target(manifest): # (mc version, loader, loader version, java) from a curseforge manifest
    game = manifest.get("minecraft") if isinstance(manifest.get("minecraft"), dict) else {}
    loaders = [item for item in game.get("modLoaders") or [] if isinstance(item, dict) and isinstance(item.get("id"), str)]
    chosen = next((item for item in loaders if item.get("primary")), loaders[0] if loaders else None)
    loader, version = None, None
    if chosen:
        loader, _, version = chosen["id"].partition("-")
        if loader.lower() == "neoforge" and version.startswith("1.20.1-"):
            version = version[len("1.20.1-") :]
    return str(game.get("version") or "").strip().rstrip("."), loader, version, game.get("javaVersion")


def gather_facts(folder, hints=None): # everything the pack's own files say, then what the panel knows
    facts = Facts()
    _facts_from_variables(folder, facts)
    _facts_from_names(folder, facts)
    read = set()
    for pattern in ("*.sh", "*.bat", "*.cmd", "*.ps1", "settings.cfg", "*.cfg", "forge-auto-install.txt", "server-setup-config.yaml", "*.properties.txt"):
        for path in _root_files(folder, pattern):
            if path.name != "server.properties" and path not in read and len(read) < 40: # a pack has a handful of these, the first few are as good as all of them
                read.add(path)
                _facts_from_text(path.name, read_text(path, 512 * KB), facts)
    setup = read_text(folder / "server-setup-config.yaml", 512 * KB)
    if setup:
        minecraft = re.search(r"(?m)^[ \t]*mcVersion:[ \t]*[\"']?([\w.]{1,40})", setup)
        version = re.search(r"(?m)^[ \t]*loaderVersion:[ \t]*[\"']?([\w.+\-]{1,60})", setup)
        loader = "neoforge" if "neoforge" in setup.lower() else "fabric" if "fabricmc" in setup.lower() else "forge"
        if minecraft and version:
            facts.learn("server-setup-config.yaml", minecraft.group(1), loader, version.group(1))
    _facts_from_manifest(folder, facts)
    if isinstance(hints, dict):
        facts.learn("the pack's page", hints.get("minecraft"), hints.get("loader"), hints.get("loader_version"), hints.get("java"))
    return facts


# deciding how it starts


def mod_jars(folder): # mod jars in a pack folder (loaders only read jars directly in mods/)
    found = []
    for name in ("mods", "coremods", "jarmods"):
        with contextlib.suppress(OSError):
            found += [
                Path(entry.path)
                for entry in os.scandir(folder / name)
                if entry.is_file(follow_symlinks=False) and entry.name.lower().endswith((".jar", ".zip", ".litemod"))
            ]
    return found


def check_is_server_pack(folder): # raises NotServerPack for stuff that sits in the server pack slot but isn't one
    names = set(entries(folder))
    lower = {name.lower() for name in names}
    mods = mod_jars(folder)
    if {"mmc-pack.json", "instance.cfg"} & lower:
        raise NotServerPack("it is an export of a launcher's game instance, not server files")
    manifest = read_json(folder / "manifest.json")
    if isinstance(manifest, dict) and manifest.get("manifestType") == "minecraftModpack" and not mods:
        raise NotServerPack("it is the pack in the launcher's format, without the mods themselves")
    if "server-setup-config.yaml" in lower and not mods:
        raise NotServerPack("it only holds a downloader's settings, not the mods")
    jars = _root_files(folder, "*.jar")
    if not mods and not jars and not (folder / "libraries").is_dir() and not (folder / "plugins").is_dir():
        if len(names) <= 12 and tree_size(folder)[0] < 2 * MB:
            raise NotServerPack("it only holds an install script, not the server files")
        if not ({"config", "world", "server.properties"} & lower):
            raise NotServerPack("it holds no mods and no server program")


def _args_file_usable(folder, args): # whether the jars the args file names are actually in the pack
    wanted = re.findall(r"libraries/[^\s:;]{1,300}?\.jar", read_text(folder / args, 256 * KB))
    if not wanted:
        return False
    there = sum(1 for name in wanted if (folder / name).is_file())
    return there >= len(wanted) * 0.9


def _starting_jar(folder, facts): # jar an already installed old forge pack (or plain server) starts with. (path, what the jar says) or (None, None)
    candidates = []
    for path in _root_files(folder, "*.jar"):
        lower = path.name.lower()
        if lower.startswith("minecraft_server") or lower == "eulawrapper.jar":
            continue
        told = jar_facts(path)
        if told["kind"] in ("installer", "starter") or not told["main"]:
            continue
        candidates.append((path, told))
    if not candidates:
        return None, None
    scripts = "\n".join(read_text(path, 256 * KB) for pattern in ("*.sh", "*.bat") for path in _root_files(folder, pattern)) # a jar a start script names wins, then a loader jar, then the only one there is
    for path, told in candidates:
        if re.search(r"-jar\s+[\"']?" + re.escape(path.name), scripts):
            return path, told
    loaders = [(path, told) for path, told in candidates if told["kind"] in ("forge", "fabric", "quilt")]
    if len(loaders) == 1:
        return loaders[0]
    if len(candidates) == 1:
        return candidates[0]
    return None, None


def _clear_loader_files(folder): # moves the pack's own loader files out of the way before a fresh loader install
    for path in _root_files(folder, "*.jar"):
        told = jar_facts(path)
        if told["kind"] in ("installer", "starter", "forge", "fabric", "quilt", "server") or path.name.lower().startswith("minecraft_server"): # plain mc server jars go too, the loader install brings the one it needs
            delete(path)
    for name in ("libraries", ".fabric", ".quilt", "run.sh", "unix_args.txt", "fabric-server-launcher.properties", "quilt-server-launcher.properties"):
        delete(folder / name)


def latest_loader_version(loader, minecraft): # version to use when a pack names its loader but not the version
    if loader == "forge":
        promoted = get_json(
            "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
            FORGE_HOSTS,
            what="Forge's list of recommended versions",
        ).get("promos") or {}
        version = promoted.get(f"{minecraft}-recommended") or promoted.get(f"{minecraft}-latest")
        if not version:
            raise Fail(f"Forge has no version for Minecraft {minecraft}.")
        return version
    if loader == "neoforge":
        text = get_bytes(
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml",
            NEOFORGE_HOSTS,
            limit=16 * MB,
            what="the NeoForge version list",
        ).decode("utf-8", "replace")
        versions = [name for name in re.findall(r"<version>([^<]+)</version>", text) if minecraft_of_neoforge(name) == minecraft]
        stable = [name for name in versions if "beta" not in name and "alpha" not in name]
        if not (stable or versions):
            raise Fail(f"NeoForge has no version for Minecraft {minecraft}.")
        return (stable or versions)[-1]
    return None # fabric/quilt pick their newest stable loader themselves


def prepare_server_pack(folder, hints=None): # makes the pack in folder (TREE) startable, returns its Launch. uses what the pack has if it's a working install, otherwise installs the loader it's made for from the makers
    check_is_server_pack(folder)
    facts = gather_facts(folder, hints)

    # 1. modern forge/neoforge already installed in the pack
    args = find_args_file(folder)
    if args and _args_file_usable(folder, args):
        loader = "neoforge" if "neoforged" in args.as_posix() else "forge"
        note(f"The pack comes with {facts.describe()} already installed")
        java = max(java_for_minecraft(facts.minecraft or ""), facts.java or 0)
        shim = sorted(folder.glob("forge-*-shim.jar"))
        return Launch("args", args, facts.minecraft, loader, facts.loader_version, java, shim[0].name if shim else None)

    # 2. old forge (started as a jar) already installed, or a plain server jar
    jar, told = _starting_jar(folder, facts)
    if jar is not None and told["kind"] == "forge" and (told["whole"] or (folder / "libraries").is_dir()):
        minecraft = told["minecraft"] or facts.minecraft
        note(f"The pack comes with Forge {told['loader_version'] or ''} for Minecraft {minecraft} already installed".replace("  ", " "))
        if minecraft and not told["whole"] and not list(folder.glob("minecraft_server*.jar")):
            url, sha1, size, _java = vanilla_download(version_text(minecraft, "Minecraft version")) # old forge starts mojang's jar from next to itself under exactly this name
            download(url, folder / f"minecraft_server.{minecraft}.jar", MOJANG_HOSTS, size, {"sha1": sha1}, what=f"Minecraft {minecraft} server")
        java = max(java_for_minecraft(minecraft or ""), facts.java or 0)
        return Launch("jar", jar.name, minecraft, "forge", told["loader_version"] or facts.loader_version, java)
    if jar is not None and told["kind"] == "server" and not facts.loader:
        minecraft = told["minecraft"] or facts.minecraft
        note(f"The pack brings its own server program ({jar.name})")
        java = max(java_for_minecraft(minecraft or ""), told["java"] or 0, facts.java or 0)
        return Launch("jar", jar.name, minecraft, None, None, java)

    # 3. gotta install the loader
    if not facts.complete():
        if jar is not None and told["kind"] in ("fabric", "quilt"):
            note(f"The pack brings its own {told['kind'].capitalize()} launcher ({jar.name})")
            return Launch("jar", jar.name, told["minecraft"] or facts.minecraft, told["kind"], told["loader_version"], facts.java)
        known = f" It only says: {facts.describe()}." if facts.loader or facts.minecraft else ""
        raise Fail(
            "The pack does not say which Minecraft version and mod loader it is made for, so the right "
            f"server program cannot be chosen.{known} Pick them yourself in the install window and try again."
        )
    if not facts.loader_version and facts.loader in ("forge", "neoforge"):
        facts.loader_version = latest_loader_version(facts.loader, facts.minecraft)
        note(f"The pack does not name a {facts.describe().split(' ')[0]} version; using {facts.loader_version}")
    note(f"The pack is made for {facts.describe()} (according to {', '.join(dict.fromkeys(facts.said_by))})")
    _clear_loader_files(folder)
    PROGRESS.stage("loader", f"Installing {facts.describe()}")
    launch = install_software({"loader": facts.loader, "minecraft": facts.minecraft, "version": facts.loader_version})
    if facts.java and facts.java > launch.java:
        launch.java = facts.java
    place_software()
    return launch
