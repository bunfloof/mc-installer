# eggs start servers differently (java -jar <var>, @unix_args.txt, or the jar name from .serverjar). the panel puts what the egg's cmd looks for in plan["start"] and finish_start() makes sure exactly those files exist. they're ours, replaced every install

_JAR_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._\-]{0,60}\.jar$")
_MEMORY_FLAG = re.compile(r"^\s*-(Xmx|Xms|Xmn|XX:MaxRAMPercentage|XX:InitialRAMPercentage|XX:MinRAMPercentage|XX:MaxRAM=)", re.I)

START_FILES = ("unix_args.txt", ".serverjar") # files we write ourselves and can always replace


def start_settings(plan):
    start = plan.get("start") or {}
    jar = start.get("jar")
    if jar is not None and (not isinstance(jar, str) or not _JAR_NAME.match(jar)):
        raise Fail("The server's jar file name is not usable.")
    mode = start.get("args_file", "never")
    if mode not in ("never", "if_present", "always"):
        mode = "never"
    return jar, mode, bool(start.get("serverjar_file"))


def tame_jvm_args(path): # comments out memory flags in a pack's user_jvm_args.txt. packs love shipping -Xmx8G but memory comes from the server's plan in the panel, asking for more just gets the server killed
    text = read_text(path)
    if not text:
        return
    changed = False
    lines = []
    for line in text.splitlines():
        if _MEMORY_FLAG.match(line):
            lines.append("# (memory is set by the panel) " + line.strip())
            changed = True
        else:
            lines.append(line)
    if changed:
        write_text(path, "\n".join(lines) + "\n")
        note("Memory settings in user_jvm_args.txt were turned off: the panel sets the server's memory")


def pick_starter(launch): # jar that starts a loader with no jar of its own, as a TREE path: forge's shim if its installer made one, else neoforged's starter. a bundle's own starter is only the fallback
    bundled = launch.starter
    if bundled and bundled.name.endswith("-shim.jar"):
        return bundled
    try:
        starter = fetch_starter_jar(TREE, launch.target)
    except Fail:
        if bundled and (TREE / bundled).is_file():
            return bundled
        raise
    if bundled and bundled != starter:
        delete(under(TREE, bundled))
    return starter


def finish_start(launch, plan): # lays out start files in TREE for this server's start cmd. returns stale start files in the server folder that have to go + a one-line description of how it starts now
    jar_name, mode, serverjar_file = start_settings(plan)
    stale = []

    if launch.kind == "jar":
        current = launch.target
        if jar_name and current.as_posix() != jar_name:
            source = under(TREE, current)
            target = TREE / jar_name
            if exists(target):
                delete(target)
            os.rename(source, target)
            launch.target = PurePosixPath(jar_name)
        final = launch.target.as_posix()
        if mode == "always":
            write_text(TREE / "unix_args.txt", f"-jar {final}\n") # this egg can only start through the args file
        elif mode == "if_present":
            stale.append("unix_args.txt") # an args file from an older forge install would get started instead
        if serverjar_file:
            write_text(TREE / ".serverjar", final + "\n")
        how = f"java -jar {final}"
    else:
        args_source = under(TREE, launch.target)
        if mode in ("if_present", "always"):
            shutil.copyfile(args_source, TREE / "unix_args.txt")
        if jar_name:
            try: # the start cmd (or a later change to it) might run the jar, so give it one that starts the loader
                starter = pick_starter(launch)
                source = under(TREE, starter)
                target = TREE / jar_name
                if source != target:
                    if exists(target):
                        delete(target)
                    os.rename(source, target)
                launch.starter = PurePosixPath(jar_name)
            except Fail as failure:
                if mode == "never":
                    raise Fail(f"The jar that starts this loader could not be fetched: {failure}") from None
                warn(f"The starter jar could not be fetched ({failure}); the server starts through unix_args.txt")
        if serverjar_file and jar_name:
            write_text(TREE / ".serverjar", jar_name + "\n")
        how = "java @unix_args.txt" if mode != "never" else f"java -jar {jar_name}"
        if not jar_name and mode == "never":
            how = f"java @{launch.target.as_posix()}"

    jvm_args = TREE / "user_jvm_args.txt"
    if jvm_args.is_file():
        tame_jvm_args(jvm_args)
    return stale, how
