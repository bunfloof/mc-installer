# Minecraft Installer for Calagopus

Extension `com.foxomy.minecraft` (panel 1.2.11 or newer) adds four pages to every minecraft server and one settings page for admins. Which servers count as Minecraft
servers is the admin's choice of server types (see "Which servers get the pages").

- **Versions**: install or change the server software (Vanilla, Paper, Purpur, Fabric,
  Quilt, Forge, NeoForge, proxies and the rest from [MCJars](https://mcjars.app)).
- **Modpacks**: Browse and install packs from Modrinth, CurseForge, Feed The Beast,
  Technic and Voids Wrath, or install a pack of your own from an uploaded file, a
  download link or your own CurseForge profile code.
- **Mods**: what is in the server's `mods` folder, by name and version, with a switch, an update and a remove button per mod, and a catalogue view (Modrinth, CurseForge) to add more.
- **Plugins**: the same for the `plugins` folder, from Modrinth, Hangar, SpigotMC and CurseForge.
- **Admin > Extensions > Configure**: which server types the pages are for, which pagesand catalogues are offered, the CurseForge key, the client-only mod check, what may bedeleted.

## How an install works

1. Customer picks something and sees a dialog with every file and folder at the top
   of their server, grouped by kind (old software, mods and their settings, worlds,
   settings, logs, other). They tick which files they want to delete.
2. Panel stops the server and moves the ticked files into the server's own trash
   through the node.
3. Panel starts the node's normal reinstall flow with its own install script. The
   script is one Python program (standard library only) built from
   `backend/src/installer/*.py` thatt fetches and prepares everything in
   `.mcinstaller/stage/` first and only then moves it into place.
4. The script writes a report to `.mcinstaller/last-install.json`. When the node says the install has ended, the panel reads it. If the install was successful, panel sets the Java image where that was asked and starts the server where that was asked (the node is never told to start it).

### When an install was not successful

Panel locks a server whose install script failed until it is acknowledged, and unless the panel allows customers to do that, only staff can. That's right for a half-installed server and wrong for one that was not touched. Cases are: 
(1) Stopped before anything changed (a dead link, a pack that cannot be read, a file its author took down, not enough disk space) where the script ends without an error for the node, the panel puts back what it had moved to the trash, the server stays usable, and the Versions and Modpacks pages say that the install was not successrul and why. Whichever page of the server the customer is on, a red notice says the same. (The panel's own green "installation completed" notice still appears beside it, since for the node the script ended normally, the install log ends with "Nothing was installed, and the server can be used as before.")
(2) Failed while files were being put in place (rare) where this is a real failed install, so panel locks the server as it does for any failed install, and what was moved to the trash stays there in the trash because putting old files back over new ones would make it worse.

The script leaves the server so that the start command the server already has will
start it (it reads that command first), so the server type does not need changing. If the new software needs another Java, the dialog says so and offers the matching image.

### Which servers get the pages

"Server types the pages are for" on the settings page is a list of server types (eggs). If nothing chosen (the default), pages show on every server whose own start
command, or one of its server type's start commands, starts Java. A Discord nodejs bot or another game has none of the four menu entries. If server types chosen, pages show on servers of those types and on no others, whatever start command a server has. On any other server the menu entries are gone, the pages say "The installer is not switched on for this server type" if their address is typed by hand, and the API refuses installs (`422`) and changes to mods and plugins (`409`). The chosen ids are written into the page for the menu, where they are ids every customer sees on their own servers anyway.

### Servers with a start command of their own

Customers who installed a pack by hand usually start it with a line they typed innlike `./run.sh`, `bash start-server.sh`, or a line copied from one Forge version
(`java @libraries/net/minecraftforge/forge/1.20.1-47.2.0/unix_args.txt`). What an install leaves would not start with such a line. In `startup.rs`, `decide`, (1) the server type's own start command is served as it is, as before. (2) A line of the customer's own that an install can serve (`java -Xmx6G -jar server.jar nogui`) is left alone too. (3) Any other line of the customer's own (it does not start Java, it reads `unix_args.txt` from inside a folder, it names a jar inside a folder, or it is not recognizd) means the install lays the files out for the first of the server type's own start commands that an install can serve, and once the install has gone through the server is put on that command. The pages notifies it before anything is installed, and the install dialog shows the command now and the command after. (4) A failed install leaves the start command as it was (5) The command the server had is kept in two places, which are (4a) the server's activity (`server:minecraft.install-startup`, with `command_before`) and (4b) the server's record (`origin.start_before` in `.mcinstaller/state.json`, shown on the pages afterwards). (6) The reset needs the panel's `startup.command` permission because it changes the start command. A member without it is told so in the dialog and refused by the API (`403`). (7) Only ever a start command the server type offers at that moment is set. The customer's command is never changed until someone installs on that very server, so nothing runs in bulk. (8) Where the server type has no start command an install can serve, the answer is what it was before, which is either refused or (for a line with a fixed path) installed for the line as it is.

### Packs

| Source | How it is installed |
| ------ | ------------------- |
| Modrinth | In the `.mrpack` index, files marked as not for servers are skipped, overrides are applied, loader is installed. |
| CurseForge, server files | The serverpack archives its authors publish for servers, as it is, where the provided start scripts in it are read for the loader and Java settings but never run. |
| CurseForge, players' pack | Are from the manifest, so each mod is fetched, loader is installed, client-only mods are set aside. |
| Feed The Beast | FTB's own server installer with `--auto --force` flags, the way FTB intends it to be installed. |
| Technic, Voids Wrath | The server archive the pack's page links to. |
| Own pack | A `.zip`, `.mrpack` or `.tar.gz`: recognized by what is in it (Modrinth index, CurseForge manifest, server files with or without a start script). |
| CurseForge profile code | The profile shared from the CurseForge app, as a players' pack. The code onky and share link the app copies (`https://www.curseforge.com/minecraft/share/<code>`) are both accepted and also when the full link is pasted into the download-link box. |

Some CurseForge mods may not be downloaded by other programs because their authors may have switched it off. The script looks each of those up on Modrinth by its checksum and takes the identical file from there if exists. What is left is not fetched, so the install still continues, but the console and the Modpacks page list those files with their CurseForge pages to be added manually by hand.

### Mods that only work in a player's own game
 
Packs made for players may contain mods a server can't load. When a server is built from such pack, the script checks each mod (what the mod's own metadata says, what Modrinth lists for that exact file, and community lists in `research/lists`) and moves the mods it is sure about into the folder `client-only-mods` without outright deleting the mods. The page lists each file with the reason, and admins can name mods that are never or always set aside. Packs installed from their authors' provided server files/serverpacks are never touched.
 
## The Mods and Plugins pages
 
Both are the same page (`frontend/src/pages/content`, `backend/src/content`) pointed at two different folders.
 
What the server runs decides everything on them, so the page says it in its first line. It's considered in this order: (1) what the customer told the page through "Not right?" (kept in `.mcinstaller/platform.json`), (2) what this extension installed, (3) the server jar (its checksum, looked up on mcjars), and last the files in the folder. That decides what the server can load. Paper and its relatives load plugins, Fabric, Quilt, Forge and NeoForge load mods, a few like Mohist and Arclight load both, proxies load their own plugins, and vanilla loads neither.
 
On a server that can't load what the page is for (plugins on Forge, mods on Paper), the page explains why in a complete sentence, links to the other page and to the Versions page, and doesn't offer a catalogue. The API refuses the same requests, so going around the page doesn't work either. If a customer put files there anyway, it still gets listed with a note that the server doesn't load them, so they can be removed. When nothing is known about the server, everything is offered and the page asks the customer what it runs.
 
### The list
 
Each `.jar` in the folder gets its name by asking the catalogues about its checksum, Modrinth by SHA-1 and CurseForge by its own fingerprint. Hangar and SpigotMC doesn't have a lookup like that, so a plugin installed from them is known from a record the install leaves in `.mcinstaller/plugins.json`, which is only believed while the file's checksum still matches. Panel never opens a jar. A file unknown to any catalogue is listed by its file name.
 
Every line in the list has:
(1) A switch that renames `x.jar` to `x.jar.disabled` and back like the Modrinth and CurseForge apps do, where a switched-off file keeps its place, name and update.
(2) An update when the catalogue has a newer version for the server's software and Minecraft version in the same release channel or a more stable one, so a release never gets "updated" to a beta. "Update all" shows the list first, a switched-off mod stays switched off, and the old file goes to the server's trash if it has one.
(3) A remove button where the file goes to the trash, or gets deleted on a server without one (the dialog says which). Settings and data of the mod or plugin stay.
(4) Remarks when something is off, which are only works in a player's own game (certain, or "probably" when only the community lists say so), made for another loader, made for another Minecraft version, there twice, or needs something that isn't there (with a button that installs it). Mods for the player's game also get one button that switches all of them off.
 
### Installing
 
Installing always goes through a dialog that first asks the panel what would happen: (1) which file and version, (2) what it would replace, (3) what else it needs (required dependencies, followed up to four levels deep), and anything that speaks against it. Only the button in the dialog changes the server, and whatever a mod needs is installed before it. If the author keeps a file to CurseForge's own app, it's taken from Modrinth when the exact same file is there, otherwise it's shown with a link to its page.
 
### SpigotMC
 
SpigotMC works differently from the other three because the site has no search for programs and only hands its files to people in a browser. So the page reads [Spiget](https://spiget.org) instead, which is a public index of SpigotMC that a lot of plugin tools use (the search aggregator `Frumple/mc-plugin-finder` reads it too).
 
Spiget keeps one copy of the newest file of every free plugin on its own file store (`cdn.spiget.org`) and that copy is the only thing that can be installed. The only address a node ever gets is built from the plugin's number. SpigotMC doesn't publish checksums, but the file store states a SHA-1 for its copy and the node's download is compared with it, which proves the file that arrived is the copy the panel looked at, but not who built it, and the install dialog makes this disclaimer.
 
The copy can be a version or two behind (on 2026-12-11 GSit's copy was two versions old). The page works out which version the copy is from when it was taken, which is the newest version that was out by then, and shows it under that name. Versions that came out after it are listed with a link to SpigotMC and aren't installed. For older plugins, the page links to the plugin's version history on SpigotMC.
 
For paid plugins, plugins whose author keeps the file on another site (about a third of the most downloaded ones, and most of those are on Modrinth or Hangar too), and files that aren't a single jar get a label on their tile and a link on their page. They don't have an Install button, and API refuses them.
 
SpigotMC states which server a plugin is for through its category, and lists the Minecraft versions it was tested on for the plugin as a whole, not per file. The list for a server leaves out what's for the other kind of server (BungeeCord plugins on Paper) and what isn't listed as tested on its Minecraft version, and installing something that isn't listed for it comes with a warning. Spiget can't narrow a search itself, so a page of results can have fewer tiles than usual.

It's offered to Spigot, Paper and their forks, and to BungeeCord and Waterfall, but not to Folia or Velocity since SpigotMC doesn't mark plugins for those. SpigotMC also has no list of what a plugin needs, so nothing gets installed along with it. Titles on SpigotMC are basically ad lines, so the page shows the name at the start (`GSit - Modern Sit (Seat and Chair) …` becomes `GSit`) and names the file after it (`GSit-3.9.0.jar`) because the index stores every file as `<number>.jar`.
 
## Safety rules the code keeps
 
The CurseForge key is stored encrypted on the panel and never sent to browsers, nodes, logs or error messages. While a CurseForge pack installs, the script asks the panel which files it needs (`POST /api/minecraft-installer/lookup`) with a ticket that only works for that one install and is worthless once it ends.
 
Panel never fetches a link a customer gave it and never opens an archive a customer gave it, both happen on the node inside the install container. Downloads are https only, to public addresses only, from a fixed list of hosts per source, and archives are checked for paths that leave the folder, links and absurd sizes. A pack's scripts and jars are never run by the installer, and loaders come from their official sources.
 
Always treat packs like an untrusted stranger's archive. Besides the files the customer ticked, an install only replaces files with files of the same name. It never deletes a server folder to put a file of that name in its place (a pack with a plain file called `world` would otherwise replace thr server's world), never puts a folder where a file was, and nothing from a pack reaches `.mcinstaller` or `.trash`. A pack that would need any of that gets refused while the server's files are still exactly as they were. The script's own writes never go through a link someone put into the server's folder, and text and archives from a pack are read with limits on size, on the number of entries and on how long a pattern can take. `tests/engine_safety.py` replays these cases against the script without a network.
 
Every route needs the panel's own permissions for what it does (reinstall, file delete, image change, start) on top of the extension's. Pack descriptions are rebuilt from an allow-list of elements, so HTML from a catalogue is never inserted into the page and frames from external sites are never shown.
 
Install requests are limited to 6 a minute per server. Panel also sends each catalogue at most 240 requests a minute in total and at most 120 of those for any one server, however often its pages are asked, because a flooded catalogue slows down or blocks the panel's address (or its CurseForge key) for every customer. A request over the limit isn't sent and the page says to try again in a minute. What's still possible is two servers that both script the pages around the clock using up a catalogue's minute for everyone else while they keep it up. The panel's log shows which server it was (debug level, "used up this minute's allowance").
 
Files the installer keeps in the server's folder (`.mcinstaller/`) can be edited by the customer, so they're read as untrusted text. Lengths get cut, a pack's picture is only shown from a catalogue's own picture host, links only go to CurseForge's own site, and a plugin list full of made-up entries stops being looked up after five misses.
 
Minecraft 1.7 to 1.18.0 has the "Log4Shell" vulnerability in its logging library, where one chat line is enough to run code on the server. The installer closes it in the jars it leaves on the server without needing a start option. The class behind the vulnerability is removed, and for libraries that don't start without it (Minecraft 1.7 to 1.11) is replaced with a safe patched class of the same name. `tests/log4j_check.py` shows for each of these generations that the server still starts and the lookup no longer happens.
 
Requests to download services carry a neutral name (`minecraft-server-installer/x.y`).
 
On the Mods and Plugins pages a browser never names a download address or a file name, only the catalogue, project and version. Panel looks the file up, only accepts it from that catalogue's own file host, has the node download it under a temporary name inside the folder, compares the node's checksum of it with the published one, and only then renames it into place. A file that doesn't match is deleted and nothing else changes (`tests/e2e_content.py tamper` shows that on a real node). These pages only touch `.jar` and `.jar.disabled` files directly inside `mods` or `plugins`, never overwrite a file, and do one change at a time per server.
 
## Permissions
 
| Permission | Allows |
| ---------- | ------ |
| `minecraft.read` (server) | Seeing the pages and what's installed. |
| `minecraft.install` (server) | Installing. Also needs the panel's `settings.install`, plus `files.delete`, `startup.docker-image` and `control.start` for the options that use them, and `startup.command` on a server whose own start command the install has to set back to the standard one. |
| `minecraft.mods` (server) | Changing mods and plugins. Each action also needs the panel's file permission for what it does, which is `files.create` to install, `files.update` to switch on or off, and `files.delete` to remove or replace a version. Seeing the Mods and Plugins pages needs `minecraft.read` and `files.read`. |
| `minecraft.settings` (admin) | The settings page. |
 
## Build and install
 
```bash
./pack.sh
```
 
This writes `dist/com_foxomy_minecraft.c7s.zip`. Upload it under Admin > Extensions and rebuild the panel like any other Calagopus extension. Then open its settings and store a CurseForge key (without one the CurseForge tab and profile codes stay off), and if the nodes can't reach the panel at its normal address, set "Panel address for nodes".
 
Nodes need the install image, which is `python:3.13-slim` by default, but any image with Python 3.11 or newer works.
 
## Layout
 
```
Metadata.toml
backend/src/
  lib.rs, settings.rs         extension entry, admin settings
  routes/                     admin, per-server (software, packs, files) and lookup routes
  install.rs, node.rs         the install flow, trash, what happens when an install ends
  script.rs, installer/*.py   the install script and the parts it's built from
  mcjars.rs, packs/*.rs       catalogues: software, Modrinth, CurseForge, FTB, Technic, Voids Wrath
  content/*.rs                Mods and Plugins pages: what the server runs (platform), the four catalogues, installed files, install plans, and the changes themselves
  content/lists.rs            client-only mod lists, generated by tools/build_lists.py
  startup.rs, java.rs         reading a server's start command (and when an install sets it back), picking a Java image
frontend/src/
  pages/versions, pages/modpacks, pages/admin
  pages/content               the page behind both Mods (pages/mods) and Plugins (pages/plugins)
  install/                    the install dialog with the file list
  components/RichText.tsx     pack descriptions (Markdown and HTML, allow-listed)
research/lists/               the community lists of client-only mods, as fetched
tools/build_lists.py          builds the script's lists from them (sources and licences inside)
tests/                        see below
```
 
## Tests
 
All tests run against a throwaway panel and a sandbox folder, never a live panel.
 
| Command | What it covers |
| ------- | -------------- |
| `cargo test -p com_foxomy_minecraft` | Start command reading, which custom start commands an install sets back, Java choice, settings, script assembly, and for the Mods and Plugins pages what each server software loads, reading the catalogues' answers, the remarks and install plans. |
| `python3 -I tests/engine_safety.py` | The install script against files made to damage it like a pack with a file named like the server's world folder, reserved names, planted links, archives and start scripts made to eat up time or memory, and host names that point at private addresses. |
| `python3 -I tests/sandbox.py install <plan.json> <folder>` | One install with the script alone, in a container like the node's. |
| `python3 tests/software_matrix.py` | Every kind of server software installed and booted. |
| `python3 tests/e2e_profile.py <code or share link> [--boot]` | A pack shared from the CurseForge app through the panel. Run it by hand since codes expire. |
| `python3 tests/log4j_check.py` | Old Minecraft starts after an install and the Log4Shell lookup is gone (an untouched jar is the control). |
| `python3 tests/packs.py modrinth\|curseforge\|ftb\|url\|file … --boot` | One pack with the script alone, then a boot. |
| `python3 tests/e2e.py`, `python3 tests/e2e_packs.py [section …]` | Through the panel's API: refusals, permissions, lookup tickets, real installs. |
| `python3 tests/catalogue.py` | The catalogue routes against the live services. |
| `python3 tests/realnode.py up`, `python3 tests/e2e_real.py`, `python3 tests/browser_real.py`, `python3 tests/realnode.py down` | The same on a real Wings, a private one for the throwaway panel that `down` removes again with everything it made. |
| `tests/browser.sh` (`SCRIPT=browser_packs.mjs`) | A browser walk through the pages with screenshots. |
| `python3 tests/realnode.py up`, `python3 tests/e2e_start.py [section …]`, `python3 tests/browser_start.py`, `python3 tests/realnode.py down` | The admin's choice of server types (what's served, what's refused, the menu) and servers with their own start command on a real Wings. A pack on a `./run.sh` server and Forge on a server with a fixed-path line end up on the standard command and start, a failed install and a usable custom line leave the command alone, and a member without `startup.command` gets refused. |
| `python3 tests/realnode.py up`, `python3 tests/e2e_content.py [section …]`, `python3 tests/browser_content.py`, `python3 tests/realnode.py down` | The Mods and Plugins pages on a real Wings: installs with their checksum, updates, switching off, removing, the remarks, Hangar's record, SpigotMC (what's marked, what's refused, the copy's checksum, its record), a tampered download and members' rights, then a browser walk with screenshots. `python3 tests/e2e_content.py boot` installs and starts a Paper and a Fabric server and reads their consoles to check that what was installed is loaded and what was switched off isn't. `python3 tests/e2e_content.py ceiling` shows that one server can't use up what the panel may ask a catalogue in a minute. It sends Modrinth a little over 120 searches, so run it rarely. |
 
`tests/deploy-test.sh` packs the extension and installs it on the throwaway panel.
 
Test helpers aren't kept on the host. After a round of tests, `python3 tests/realnode.py down` and then `python3 tests/rig.py clean` remove them again, which means the containers `mci-dev`, `mci-browser` and `mci-fake`, the folder `/opt/mci-sandbox`, and the test nodes, server types, servers, users and CurseForge key the suites stored on the throwaway panel.
 
To test again, `tests/rig.py` makes the stand-in node `mci-fake`, a test node, server types and three users on the throwaway panel the first time a suite runs, and `tests/browser.sh` makes `mci-browser`. The build container has to be started by hand from this folder:
 
```bash
docker run -d --name mci-dev --network calagopus-theme-test_default -v "$PWD/backend:/app/repo/backend-extensions/com_foxomy_minecraft" -v "$PWD/frontend:/app/repo/frontend/extensions/com_foxomy_minecraft" --entrypoint sleep calagopus/panel:heavy infinity
```
