OWN_FILES = frozenset( # customer's own settings and player lists. if kept (not ticked for removal) a pack's copy never replaces them
    {
        "server.properties",
        "eula.txt",
        "ops.json",
        "whitelist.json",
        "banned-players.json",
        "banned-ips.json",
        "usercache.json",
        "server-icon.png",
    }
)


def load_plan(): # reads the plan the panel wrote next to us: base64 json, gzipped or not
    path = os.environ.get("MCI_PLAN_FILE", "")
    if not path:
        raise Fail("No plan was handed to the installer.")
    try:
        packed = "".join(Path(path).read_text(encoding="ascii").split())
        data = base64.b64decode(packed, validate=True)
        if data[:2] == b"\x1f\x8b":
            data = gzip.decompress(data)
        plan = json.loads(data)
    except (OSError, ValueError, EOFError) as error:
        raise Fail(f"The plan could not be read ({error}).") from None
    if not isinstance(plan, dict) or plan.get("version") != 1:
        raise Fail("The plan was made by a different version of the installer.")
    return plan


def plan_id(plan):
    value = plan.get("id")
    if not isinstance(value, str) or not re.match(r"^[A-Za-z0-9][A-Za-z0-9_\-]{5,63}$", value):
        raise Fail("The plan has no usable id.")
    return value


def save_report(plan, ok): # report the panel reads after (and during) the install. ok is None while running, then True/False
    report = {
        "version": 1,
        "plan": plan.get("id") if isinstance(plan, dict) else None,
        "title": _one_line((plan or {}).get("title") or "", 120) if isinstance(plan, dict) else "",
        "ok": ok,
        "trashed": (plan or {}).get("trashed") or [] if isinstance(plan, dict) else [],
        "at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    report.update(REPORT)
    with contextlib.suppress(Exception):
        if not WORK.is_symlink():
            write_text(REPORT_FILE, json.dumps(report, indent=1))


def apply_removals(plan, also=()): # deletes what the plan lists + our stale start files. the list is only filled when the trash is off, then confirmed files go here at the last moment once everything new is ready
    total_size = 0
    total_files = 0
    for name in list(plan.get("remove") or []) + list(also):
        rel = rel_path(name, "name to remove")
        if is_reserved(rel):
            continue
        size, files = remove_from_server(rel)
        if files:
            note(f"Deleted {rel} ({plural(files, 'file')}, {human_size(size)})")
            total_size += size
            total_files += files
    return total_size, total_files


def check_before_applying(plan, stale): # refuses new files that would cost the server something nobody was shown, e.g. a pack with a plain file called 'world' would mean deleting the world folder. bails while the server's files are still untouched
    for name in sorted(RESERVED_TOP):
        if exists(TREE / name): # panel's trash and our own folder, nothing new belongs in there
            delete(TREE / name)
            warn(f"Left out '{name}' from the new files: that name is reserved on a server.")

    going = frozenset(rel_path(name, "name to remove").as_posix() for name in list(plan.get("remove") or []) + list(stale))
    found = clashes(TREE, ROOT, going)
    if found:
        told = []
        for rel, there in found[:5]:
            told.append(
                f"'{rel}' (a {'file' if there == 'folder' else 'folder'} in the new files, a {there} on the server)"
            )
        more = f" and {len(found) - 5} more" if len(found) > 5 else ""
        raise Fail(
            f"The new files do not fit what is on the server: {', '.join(told)}{more}. "
            "An install never puts a file in the place of a whole folder, or a folder in the place of a file. "
            "Rename what is on the server, or tick it for removal, and install again."
        )


def source_software(plan): # plain software change (versions page)
    PROGRESS.stage("fetch", "Downloading the server software")
    launch = install_software(plan["source"].get("software") or {})
    place_software()
    return launch, {}


SOURCES = {
    "software": (source_software, [("fetch", 85), ("apply", 15)]),
    "mrpack": (source_mrpack, PACK_STAGES),
    "curseforge": (source_curseforge, PACK_STAGES),
    "curseforge_profile": (source_profile, PACK_STAGES),
    "archive": (source_archive, PACK_STAGES),
    "ftb": (source_ftb, [("fetch", 5), ("files", 75), ("loader", 10), ("apply", 10)]),
}


def run_install(plan):
    source = plan.get("source") or {}
    handler = SOURCES.get(source.get("kind"))
    if handler is None:
        raise Fail("The plan asks for a kind of install this installer does not know.")
    run, stages = handler
    title = _one_line(plan.get("title") or "Minecraft server", 120)
    PROGRESS.plan(stages)

    heading(f"Installing {title}")
    if not ROOT.is_dir():
        raise Fail("The server folder is not available in the install container.")
    open_work_folder()
    use_plan(plan)
    save_report(plan, None)

    # everything up to here is in the work folder, server files untouched
    launch, details = run(plan)
    close_log4j_hole(TREE, launch.minecraft)
    stale, how = finish_start(launch, plan)
    check_before_applying(plan, stale) # last look at the new files while we can still bail

    PROGRESS.stage("apply", "Putting the files in place")
    heading("Updating the server's files")
    APPLYING[0] = True
    REPORT["phase"] = "applying"
    save_report(plan, None)
    apply_removals(plan, stale)
    kept = frozenset(name for name in OWN_FILES if (ROOT / name).is_file()) # customer's own settings/player lists that are still there stay, a pack's copy must not replace them
    placed = merge_into(TREE, ROOT, kept, onto_server=True)
    note(f"Put {plural(placed, 'file')} in place")
    for action in AFTER_APPLY:
        action()
    if plan.get("eula"):
        eula = ROOT / "eula.txt"
        if eula.is_dir() and not eula.is_symlink():
            warn("eula.txt is a folder on this server, so the agreement to Minecraft's EULA could not be written there.")
        else:
            write_text(eula, "eula=true\n")

    state = {
        "version": 1,
        "installed": {
            "kind": "software" if source.get("kind") == "software" else "modpack",
            "source": source.get("kind"),
            "title": title,
            "origin": plan.get("origin") or {},
            "minecraft": launch.minecraft,
            "loader": launch.loader,
            "loader_version": launch.loader_version,
            "java": launch.java,
            "start": how,
            "installed_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "plan": plan_id(plan),
        },
    }
    state["installed"].update(details)
    write_text(STATE_FILE, json.dumps(state, indent=1))
    REPORT["phase"] = "done"
    save_report(plan, True)
    close_work_folder()

    heading("Finished")
    note(f"{state['installed']['title']} is installed. Java {launch.java} is needed to run it.")
    note(f"The server starts with: {how}")
    if REPORT["missing"]:
        say("")
        warn(f"{plural(len(REPORT['missing']), 'file')} of the pack still {'has' if len(REPORT['missing']) == 1 else 'have'} to be added by hand:")
        for item in REPORT["missing"][:60]:
            where = f" (get it at {item['page']})" if item.get("page") else ""
            say(f"    {item.get('folder') or 'mods'}/{item['name']}: {item['why']}{where}")
    PROGRESS.done("Finished")


def say_what_happens_to_files(plan): # after a failure: where the server's files stand, in plain words. goes to the install log, which is what the customer's staring at when it fails
    moved = len((plan or {}).get("trashed") or [])
    if not APPLYING[0]:
        say("The server's own files were not changed.")
        if moved:
            say(
                f"The {plural(moved, 'item')} that had been moved to the trash for this install "
                f"{'is' if moved == 1 else 'are'} being put back where {'it was' if moved == 1 else 'they were'}."
            )
    else:
        say("The install had already begun putting new files in place, so the server now holds a mix of old and new files.")
        if moved:
            say(
                f"The {plural(moved, 'item')} removed for this install {'is' if moved == 1 else 'are'} "
                "in the server's trash (Files, then Trash) and can be restored from there."
            )


def main():
    plan = None
    try:
        plan = load_plan()
        global USER_AGENT
        if isinstance(plan.get("user_agent"), str) and plan["user_agent"].isprintable():
            USER_AGENT = plan["user_agent"][:200]
        run_install(plan)
        return 0
    except Fail as failure:
        say("")
        say(f"The install was stopped: {failure}")
        say_what_happens_to_files(plan)
        return stopped(plan, str(failure))
    except Exception as error: # bug in this script, show it
        import traceback

        say("")
        say("The installer ran into an unexpected problem:")
        say(traceback.format_exc())
        say_what_happens_to_files(plan)
        return stopped(plan, f"Unexpected problem in the installer: {type(error).__name__}: {error}")


def stopped(plan, reason): # panels lock a server after a failed install script until someone acks it (often staff only). fine for a half installed server, terrible for an untouched one. so while nothing's changed we exit clean and say so in the report, the panel restores the trash and shows the reason
    REPORT["failure"] = _one_line(reason, 400)
    untouched = not APPLYING[0]
    if untouched:
        say("Nothing was installed, and the server can be used as before.") # wings' own closing line comes right after this and talks about a completed install
    else:
        report_failure(reason)
    save_report(plan, False)
    close_work_folder()
    return 0 if untouched else 1


APPLYING = [False] # flips once server files start changing so the failure message can say honestly whether the server got touched

if __name__ == "__main__":
    sys.exit(main())
