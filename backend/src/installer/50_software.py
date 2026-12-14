# each install_* preps the software in SOFT (its own work subfolder) and returns a Launch saying how it starts, place_software() then moves it into TREE. never touches the server folder

MOJANG_HOSTS = Hosts("piston-meta.mojang.com", "piston-data.mojang.com", "launchermeta.mojang.com", "launcher.mojang.com")
FABRIC_HOSTS = Hosts("meta.fabricmc.net", "maven.fabricmc.net", "meta.legacyfabric.net", "maven.legacyfabric.net")
QUILT_HOSTS = Hosts("meta.quiltmc.org", "maven.quiltmc.org", "quiltmc.org")
FORGE_HOSTS = Hosts("maven.minecraftforge.net", "files.minecraftforge.net")
NEOFORGE_HOSTS = Hosts("maven.neoforged.net")
GITHUB_HOSTS = Hosts("github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com")

ARGS_FILE_FOLDERS = ( # where forge-family loaders drop their java args file, under libraries/
    "libraries/net/neoforged/neoforge",
    "libraries/net/neoforged/forge",
    "libraries/net/minecraftforge/forge",
)

_VERSION = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+\-]{0,79}$")


def version_text(value, what): # safe in a url or file name
    if not isinstance(value, str) or not _VERSION.match(value) or ".." in value:
        raise Fail(f"'{value}' is not a usable {what}.")
    return value


class Launch: # kind 'jar' = java -jar <target>, 'args' = java @<target> (modern forge/neoforge have no single jar). starter = small jar doing the same for eggs that can only run a jar
    def __init__(self, kind, target, minecraft=None, loader=None, loader_version=None, java=None, starter=None):
        self.kind = kind
        self.target = PurePosixPath(target)
        self.minecraft = minecraft
        self.loader = loader
        self.loader_version = loader_version
        self.java = java or java_for_minecraft(minecraft or "")
        self.starter = PurePosixPath(starter) if starter else None

    def describe(self):
        name = {
            "vanilla": "Vanilla",
            "fabric": "Fabric",
            "quilt": "Quilt",
            "forge": "Forge",
            "neoforge": "NeoForge",
        }.get(self.loader or "", self.loader or "Server")
        parts = [name]
        if self.loader_version:
            parts.append(self.loader_version)
        if self.minecraft:
            parts.append(f"for Minecraft {self.minecraft}")
        return " ".join(parts)


def find_args_file(folder): # forge-family args file in folder (relative), or None
    for base in ARGS_FILE_FOLDERS:
        found = sorted((folder / base).glob("*/unix_args.txt"))
        if found:
            return PurePosixPath(found[-1].relative_to(folder).as_posix())
    return None


def _clean_installer_leftovers(folder):
    for pattern in ("*.log", "*installer.jar", "run.bat", "README.txt"): # keep run.sh, the starter jar reads it to figure out what to load
        for path in folder.glob(pattern):
            with contextlib.suppress(OSError):
                path.unlink()


# vanilla


def vanilla_download(minecraft): # (url, sha1, size, java) of mojang's server jar for a version
    listing = get_json(
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
        MOJANG_HOSTS,
        what="Mojang's version list",
    )
    entry = next((item for item in listing.get("versions", []) if item.get("id") == minecraft), None)
    if entry is None:
        raise Fail(f"Mojang does not list a Minecraft version '{minecraft}'.")
    details = get_json(entry["url"], MOJANG_HOSTS, what=f"Minecraft {minecraft}")
    server = (details.get("downloads") or {}).get("server")
    if not server:
        raise Fail(f"Mojang offers no server for Minecraft {minecraft}.")
    java = (details.get("javaVersion") or {}).get("majorVersion") or java_for_minecraft(minecraft)
    return server["url"], server.get("sha1"), server.get("size"), int(java)


def install_vanilla(minecraft):
    minecraft = version_text(minecraft, "Minecraft version")
    url, sha1, size, java = vanilla_download(minecraft)
    download(url, SOFT / "server.jar", MOJANG_HOSTS, size, {"sha1": sha1}, what=f"Minecraft {minecraft} server")
    return Launch("jar", "server.jar", minecraft, "vanilla", None, java)


# fabric


def install_fabric(minecraft, loader_version=None, legacy=False): # fabric's server launcher, one jar that pulls mc + libs on first start
    minecraft = version_text(minecraft, "Minecraft version")
    meta = "https://meta.legacyfabric.net" if legacy else "https://meta.fabricmc.net"
    if not loader_version:
        loaders = get_json(f"{meta}/v2/versions/loader/{minecraft}", FABRIC_HOSTS, what="the Fabric loader list")
        if not loaders:
            raise Fail(f"Fabric has no loader for Minecraft {minecraft}.")
        stable = [item for item in loaders if (item.get("loader") or {}).get("stable")]
        loader_version = (stable or loaders)[0]["loader"]["version"]
    loader_version = version_text(loader_version, "Fabric loader version")
    installers = get_json(f"{meta}/v2/versions/installer", FABRIC_HOSTS, what="the Fabric installer list")
    stable = [item for item in installers if item.get("stable")]
    installer = version_text((stable or installers)[0]["version"], "Fabric installer version")
    download(
        f"{meta}/v2/versions/loader/{minecraft}/{loader_version}/{installer}/server/jar",
        SOFT / "server.jar",
        FABRIC_HOSTS,
        limit=64 * MB,
        what=f"Fabric {loader_version}",
    )
    return Launch("jar", "server.jar", minecraft, "fabric", loader_version)


# quilt


def install_quilt(minecraft, loader_version=None):
    minecraft = version_text(minecraft, "Minecraft version")
    installers = get_json("https://meta.quiltmc.org/v3/versions/installer", QUILT_HOSTS, what="the Quilt installer list")
    if not installers:
        raise Fail("Quilt's installer list is empty.")
    installer = STAGE / "quilt-installer.jar"
    download(installers[0]["url"], installer, QUILT_HOSTS, limit=64 * MB, what="the Quilt installer")
    java = ensure_java(max(17, java_for_minecraft(minecraft)))
    arguments = ["-jar", installer, "install", "server", minecraft]
    if loader_version:
        arguments.append(version_text(loader_version, "Quilt loader version"))
    arguments += ["--download-server", f"--install-dir={SOFT}"]
    run_java(java, arguments, SOFT, "The Quilt installer")
    launcher = SOFT / "quilt-server-launch.jar"
    if not launcher.is_file():
        raise Fail("The Quilt installer did not produce a server launcher.")
    vanilla = SOFT / "server.jar" # quilt's launcher starts mojang's jar which the installer calls server.jar, but the start cmd needs that name for the launcher, so mojang's jar moves
    if vanilla.is_file():
        os.rename(vanilla, SOFT / "minecraft-server.jar")
        write_text(SOFT / "quilt-server-launcher.properties", "serverJar=minecraft-server.jar\n")
    if not loader_version:
        found = sorted((SOFT / "libraries/org/quiltmc/quilt-loader").glob("*"))
        loader_version = found[-1].name if found else None
    return Launch("jar", "quilt-server-launch.jar", minecraft, "quilt", loader_version)


# forge

_forge_versions = []


def forge_artifact(minecraft, forge_version): # exact version name on forge's maven. usually <mc>-<forge> but some old lines have a suffix (1.7.10-10.13.4.1614-1.7.10) so we check the published list
    simple = f"{minecraft}-{forge_version}"
    if not _forge_versions:
        text = get_bytes(
            "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml",
            FORGE_HOSTS,
            limit=16 * MB,
            what="the Forge version list",
        ).decode("utf-8", "replace")
        _forge_versions.extend(re.findall(r"<version>([^<]+)</version>", text))
    if simple in _forge_versions:
        return simple
    longer = [name for name in _forge_versions if name.startswith(simple + "-")]
    if longer:
        return longer[0]
    raise Fail(f"Forge {forge_version} for Minecraft {minecraft} is not on Forge's file server.")


def install_forge(minecraft, forge_version):
    minecraft = version_text(minecraft, "Minecraft version")
    forge_version = version_text(forge_version, "Forge version")
    artifact = forge_artifact(minecraft, forge_version)
    installer = STAGE / "forge-installer.jar"
    try:
        download(
            f"https://maven.minecraftforge.net/net/minecraftforge/forge/{artifact}/forge-{artifact}-installer.jar",
            installer,
            FORGE_HOSTS,
            limit=128 * MB,
            what=f"the Forge {forge_version} installer",
        )
    except Fail as failure:
        if "not found" in str(failure):
            raise Fail(
                f"Forge {forge_version} for Minecraft {minecraft} has no installer "
                "(versions before 1.5.2 cannot be installed automatically)."
            ) from None
        raise
    java_release = java_for_minecraft(minecraft)
    java = ensure_java(java_release)
    note(f"Running the Forge installer (downloads Minecraft {minecraft} and Forge's libraries)")
    run_java(java, ["-jar", installer, "--installServer"], SOFT, "The Forge installer")
    _clean_installer_leftovers(SOFT)

    args = find_args_file(SOFT)
    if args:
        shim = sorted(SOFT.glob("forge-*-shim.jar"))
        return Launch("args", args, minecraft, "forge", forge_version, java_release, shim[0].name if shim else None)

    jars = [
        path
        for path in sorted(SOFT.glob("forge-*.jar"))
        if not path.name.endswith(("-installer.jar", "-shim.jar"))
    ] or sorted(SOFT.glob("minecraftforge-universal-*.jar"))
    if not jars:
        raise Fail("The Forge installer finished but left no server jar.")
    vanilla = SOFT / f"minecraft_server.{minecraft}.jar" # forge up to 1.16.5 starts mojang's jar from next to itself, some old installers can't download it anymore so make sure it's there
    if not vanilla.is_file():
        url, sha1, size, _java = vanilla_download(minecraft)
        download(url, vanilla, MOJANG_HOSTS, size, {"sha1": sha1}, what=f"Minecraft {minecraft} server")
    return Launch("jar", jars[0].name, minecraft, "forge", forge_version, java_release)


# neoforge


def install_neoforge(minecraft, version):
    minecraft = version_text(minecraft, "Minecraft version")
    version = version_text(version, "NeoForge version")
    if minecraft == "1.20.1":
        short = version.removeprefix("1.20.1-") # neoforge's first releases still used forge's naming
        url = (
            "https://maven.neoforged.net/releases/net/neoforged/forge/"
            f"1.20.1-{short}/forge-1.20.1-{short}-installer.jar"
        )
    else:
        url = (
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/"
            f"{version}/neoforge-{version}-installer.jar"
        )
    installer = STAGE / "neoforge-installer.jar"
    download(url, installer, NEOFORGE_HOSTS, limit=128 * MB, what=f"the NeoForge {version} installer")
    java_release = java_for_minecraft(minecraft)
    java = ensure_java(java_release)
    note(f"Running the NeoForge installer (downloads Minecraft {minecraft} and NeoForge's libraries)")
    run_java(java, ["-jar", installer, "--installServer"], SOFT, "The NeoForge installer")
    _clean_installer_leftovers(SOFT)
    args = find_args_file(SOFT)
    if not args:
        raise Fail("The NeoForge installer finished but left no start file.")
    return Launch("args", args, minecraft, "neoforge", version, java_release)


# whatever mcjars has


def install_from_mcjars(build): # runs mcjars' download/unzip/remove steps for a build inside SOFT, checked by the panel and again here. remove only touches what these steps brought in, never the server folder
    steps = [step for group in build.get("installation") or [] for step in group]
    if not steps:
        raise Fail("This build has no installation steps.")
    total = sum(int(step.get("size") or 0) for step in steps if step.get("type") == "download")
    need_space(total * 3, "this server software")
    done = [0]

    def tick(amount):
        done[0] += amount
        if total:
            PROGRESS.update(done[0] / total, f"Downloading {human_size(done[0])} of {human_size(total)}")

    for step in steps:
        kind = step.get("type")
        if kind == "download":
            target = under(SOFT, rel_path(step.get("file"), "file name"))
            size = int(step.get("size") or 0) or None
            download(step.get("url"), target, ANYWHERE, size, None, 2 * GB, tick, target.name)
        elif kind == "unzip":
            archive = under(SOFT, rel_path(step.get("file"), "file name"))
            location = step.get("location") or "."
            destination = SOFT if location in (".", "./", "") else under(SOFT, rel_path(location, "folder"))
            destination.mkdir(parents=True, exist_ok=True)
            PROGRESS.update(1.0, "Unpacking")
            with ZipPack(archive, "server software archive") as pack:
                pack.unpack(destination)
        elif kind == "remove":
            target = under(SOFT, rel_path(step.get("location"), "file name"))
            delete(target)
        else:
            raise Fail("This build needs an installation step this installer does not know.")

    minecraft = build.get("minecraft")
    loader = (build.get("type") or "").lower() or None
    java = build.get("java")
    args = find_args_file(SOFT)
    if args:
        starter = "server.jar" if (SOFT / "server.jar").is_file() else None
        return Launch("args", args, minecraft, loader, build.get("project_version"), java, starter)
    if (SOFT / "server.jar").is_file():
        return Launch("jar", "server.jar", minecraft, loader, build.get("project_version"), java)
    raise Fail("This build did not contain a server jar.")


def fetch_starter_jar(folder, args_file): # lets java -jar start a forge-family server with no jar. it's neoforged's ServerStarterJar (github.com/neoforged/ServerStarterJar), runs the loader in the same jvm and reads run.sh, so we write one if the installer didn't
    run_script = folder / "run.sh"
    if "unix_args.txt" not in read_text(run_script, 64 * KB):
        write_text(
            run_script,
            "#!/usr/bin/env sh\n"
            "# Starts the server. The panel does not run this file, but the server's jar reads it\n"
            "# to find what to load, so it has to stay.\n"
            f'java @{args_file.as_posix()} "$@"\n',
        )
    target = folder / "server-starter.jar"
    download(
        "https://github.com/neoforged/ServerStarterJar/releases/latest/download/server.jar",
        target,
        GITHUB_HOSTS,
        limit=8 * MB,
        what="the server starter",
    )
    return PurePosixPath(target.name)


OFFICIAL = ("vanilla", "fabric", "legacy_fabric", "quilt", "forge", "neoforge")


def _install_official(loader, minecraft, version):
    if loader == "vanilla":
        return install_vanilla(minecraft)
    if loader == "fabric":
        return install_fabric(minecraft, version)
    if loader == "legacy_fabric":
        return install_fabric(minecraft, version, legacy=True)
    if loader == "quilt":
        return install_quilt(minecraft, version)
    if loader == "forge":
        return install_forge(minecraft, version)
    if loader == "neoforge":
        return install_neoforge(minecraft, version)
    raise Fail(f"This installer does not know how to install '{loader}'.")


def install_software(spec): # spec = {"loader": "forge", "minecraft": "1.20.1", "version": "47.2.0", "mcjars": {build, if it has this exact version}}. vanilla/fabric/quilt/forge/neoforge come from their makers and fall back to mcjars' bundle, everything else (paper, purpur, velocity...) is mcjars only
    loader = (spec.get("loader") or "").lower()
    minecraft = spec.get("minecraft")
    version = spec.get("version")
    bundle = spec.get("mcjars")
    if loader not in OFFICIAL:
        if not bundle:
            raise Fail(f"This installer does not know how to install '{loader}'.")
        return install_from_mcjars(bundle)
    try:
        return _install_official(loader, minecraft, version)
    except Fail as failure:
        if not bundle:
            raise
        note(f"The official download did not work ({failure}); using the ready-made bundle from mcjars instead")
        delete(SOFT)
        SOFT.mkdir()
        return install_from_mcjars(bundle)


def place_software(): # moves prepped software into TREE under whatever the pack already put there. files the pack brought itself (its own user_jvm_args.txt etc) stay
    kept = set()
    for folder, _dirs, files in os.walk(TREE):
        for name in files:
            kept.add((Path(folder) / name).relative_to(TREE).as_posix())
    merge_into(SOFT, TREE, frozenset(kept))
