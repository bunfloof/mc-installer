// what the server runs + what it can load. known_from, best first: chosen (customer picked it, .mcinstaller/platform.json) > installed (our record) > detected (jar checksum) > files

use crate::{
    mcjars::valid_version,
    node,
    packs::is_minecraft_version,
    server_info::{self, Installed},
    settings::McSettings,
};
use serde::{Deserialize, Serialize};
use shared::{State, models::server::Server};
use utoipa::ToSchema;
use wings_api::client::WingsClient;

pub const CHOICE_FILE: &str = ".mcinstaller/platform.json";

pub const SOFTWARE: &[(&str, &str)] = &[ // (id, name). also the list customers can pick from
    ("paper", "Paper"),
    ("purpur", "Purpur"),
    ("folia", "Folia"),
    ("spigot", "Spigot"),
    ("bukkit", "CraftBukkit"),
    ("fabric", "Fabric"),
    ("quilt", "Quilt"),
    ("forge", "Forge"),
    ("neoforge", "NeoForge"),
    ("velocity", "Velocity"),
    ("bungeecord", "BungeeCord"),
    ("waterfall", "Waterfall"),
    ("sponge", "Sponge"),
    ("mohist", "Mohist"),
    ("arclight", "Arclight"),
    ("youer", "Youer"),
    ("magma", "Magma"),
    ("ketting", "Ketting"),
    ("pufferfish", "Pufferfish"),
    ("leaf", "Leaf"),
    ("leaves", "Leaves"),
    ("divinemc", "DivineMC"),
    ("aspaper", "Advanced Slime Paper"),
    ("pluto", "Pluto"),
    ("canvas", "Canvas"),
    ("legacy_fabric", "Legacy Fabric"),
    ("velocity_ctd", "Velocity-CTD"),
    ("vanilla", "Vanilla"),
];

pub fn software_name(id: &str) -> String {
    SOFTWARE
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| {
            let mut name = id.replace('_', " ");
            if let Some(first) = name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            name
        })
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Platform {
    /// Lower case, `paper`, `neoforge`. `None` = couldn't work it out.
    pub software: Option<String>,
    /// Same but for humans: "Paper", "NeoForge".
    pub software_name: Option<String>,
    pub minecraft: Option<String>,
    /// `chosen`, `installed`, `detected` or `files` (see the top of platform.rs).
    pub known_from: Option<String>,
    /// Mod loaders its mods can be for, its own first. Empty = no mods.
    pub mods: Vec<String>,
    /// Plugin platforms its plugins can be for. Empty = no plugins.
    pub plugins: Vec<String>,
    /// Proxy (Velocity, BungeeCord, Waterfall), plugins aren't tied to a Minecraft version.
    pub proxy: bool,
    /// The modpack we installed, if any.
    pub pack: Option<String>,
    /// Installed from the author's own server files, which have exactly the mods the author wants on a server.
    pub server_pack: bool,
}

fn list(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

pub fn loads(software: &str, minecraft: Option<&str>) -> (Vec<String>, Vec<String>, bool) { // (mod loaders, plugin platforms, is proxy)
    const PAPER: &[&str] = &["paper", "spigot", "bukkit"];
    const SPIGOT: &[&str] = &["spigot", "bukkit"];

    match software {
        "fabric" => (list(&["fabric"]), vec![], false),
        "legacy_fabric" => (list(&["legacy-fabric"]), vec![], false),
        "quilt" => (list(&["quilt", "fabric"]), vec![], false), // quilt loads fabric mods too
        "forge" => (list(&["forge"]), vec![], false),
        "neoforge" if minecraft == Some("1.20.1") => (list(&["neoforge", "forge"]), vec![], false), // 1.20.1 neoforge was still forge underneath, forge mods run on it
        "neoforge" => (list(&["neoforge"]), vec![], false),

        "paper" | "pufferfish" | "leaf" | "leaves" | "aspaper" | "pluto" => (vec![], list(PAPER), false),
        "purpur" | "divinemc" => (vec![], list(&["purpur", "paper", "spigot", "bukkit"]), false),
        "folia" | "canvas" => (vec![], list(&["folia"]), false), // folia only takes plugins made for it
        "spigot" => (vec![], list(SPIGOT), false),
        "bukkit" => (vec![], list(&["bukkit"]), false),
        "sponge" => (vec![], list(&["sponge"]), false),

        "velocity" | "velocity_ctd" => (vec![], list(&["velocity"]), true),
        "waterfall" => (vec![], list(&["waterfall", "bungeecord"]), true),
        "bungeecord" => (vec![], list(&["bungeecord"]), true),

        "mohist" | "magma" => (list(&["forge", "neoforge"]), list(SPIGOT), false), // both: mod loader with the bukkit api bolted on top
        "ketting" => (list(&["forge"]), list(SPIGOT), false),
        "arclight" => (list(&["forge", "neoforge", "fabric"]), list(SPIGOT), false),
        "youer" => (list(&["neoforge"]), list(PAPER), false),

        _ => (vec![], vec![], false), // vanilla, limbo and unknown stuff load neither
    }
}

impl Platform {
    fn new(software: Option<String>, minecraft: Option<String>, known_from: &str) -> Self {
        let (mods, plugins, proxy) = software
            .as_deref()
            .map(|software| loads(software, minecraft.as_deref()))
            .unwrap_or_default();

        Self {
            software_name: software.as_deref().map(software_name),
            software,
            minecraft,
            known_from: Some(known_from.to_string()),
            mods,
            plugins,
            proxy,
            pack: None,
            server_pack: false,
        }
    }

    pub fn fits(&self, wanted: &[String], loaders: &[String], minecraft: &[String]) -> bool { // stuff we don't know about the server doesn't count against a file
        let loader_fits = wanted.is_empty() || loaders.is_empty() || loaders.iter().any(|loader| wanted.contains(loader));
        let version_fits = self.proxy
            || minecraft.is_empty()
            || self
                .minecraft
                .as_ref()
                .is_none_or(|version| minecraft.iter().any(|made_for| made_for == version));

        loader_fits && version_fits
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub software: String,
    #[serde(default)]
    pub minecraft: Option<String>,
}

impl Chosen {
    pub fn checked(self) -> Option<Self> { // same check whether it's from the page or the file in the server folder (customer can edit that)
        let software = self.software.trim().to_ascii_lowercase();
        if !SOFTWARE.iter().any(|(known, _)| *known == software) {
            return None;
        }
        let minecraft = self
            .minecraft
            .map(|version| version.trim().to_string())
            .filter(|version| !version.is_empty());
        if minecraft.as_deref().is_some_and(|version| !valid_version(version) || version.len() > 20) {
            return None;
        }

        Some(Self { software, minecraft })
    }
}

#[derive(Default, Debug)]
pub struct Evidence { // what a peek into the folder found, names only
    pub top: Vec<(String, bool)>, // top of the folder: (name, is_dir)
    pub neoforge: Vec<String>, // libraries/net/neoforged/neoforge entries = neoforge versions
    pub neoforge_legacy: Vec<String>, // libraries/net/neoforged/forge = 1.20.1 neoforge, named like forge
    pub forge: Vec<String>, // libraries/net/minecraftforge/forge, like 1.20.1-47.4.0
    pub fabric_loader: bool,
    pub quilt_loader: bool,
    pub versions: Vec<String>, // versions/ entries = mc versions
    pub paper_global: bool, // config/paper-global.yml exists
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split(['.', '-', '+', '_'])
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn newest(versions: &[String]) -> Option<&String> {
    versions.iter().max_by_key(|version| version_key(version))
}

pub fn neoforge_minecraft(version: &str) -> Option<String> { // 21.1.209 -> 1.21.1, 20.4.237 -> 1.20.4, 21.0.167 -> 1.21, and with mojang's year versioning 26.1.2.5 -> 26.1.2
    let numbers: Vec<u64> = version
        .split(['.', '-'])
        .map_while(|part| part.parse().ok())
        .collect();
    let (&major, &minor) = (numbers.first()?, numbers.get(1)?);

    Some(if major >= 25 {
        match numbers.get(2).filter(|_| numbers.len() >= 4) {
            Some(patch) if *patch > 0 => format!("{major}.{minor}.{patch}"),
            _ => format!("{major}.{minor}"),
        }
    } else if minor == 0 {
        format!("1.{major}")
    } else {
        format!("1.{major}.{minor}")
    })
}

fn forge_minecraft(version: &str) -> Option<String> { // 1.20.1-47.4.0 -> 1.20.1
    version
        .split('-')
        .next()
        .filter(|minecraft| is_minecraft_version(minecraft))
        .map(str::to_string)
}

pub fn from_files(found: &Evidence) -> (Option<String>, Option<String>) { // (software, mc version), either can be unknown
    let file = |name: &str| found.top.iter().any(|(entry, directory)| !directory && entry == name);
    let folder = |name: &str| found.top.iter().any(|(entry, directory)| *directory && entry == name);
    let by_versions = newest(
        &found
            .versions
            .iter()
            .filter(|version| is_minecraft_version(version))
            .cloned()
            .collect::<Vec<_>>(),
    )
    .cloned();

    if let Some(version) = newest(&found.neoforge) {
        return (Some("neoforge".into()), neoforge_minecraft(version).or(by_versions));
    }
    if let Some(version) = newest(&found.neoforge_legacy) {
        return (Some("neoforge".into()), forge_minecraft(version).or(by_versions));
    }
    if let Some(version) = newest(&found.forge) {
        return (Some("forge".into()), forge_minecraft(version).or(by_versions));
    }
    let old_forge = found.top.iter().find_map(|(name, directory)| { // old forge keeps its jar at the top: forge-1.12.2-14.23.5.2860.jar
        (!directory && name.ends_with(".jar"))
            .then(|| name.strip_prefix("forge-"))
            .flatten()
            .and_then(forge_minecraft)
    });
    if let Some(minecraft) = old_forge {
        return (Some("forge".into()), Some(minecraft));
    }
    if found.quilt_loader || folder(".quilt") || file("quilt-server-launcher.properties") {
        return (Some("quilt".into()), by_versions);
    }
    if found.fabric_loader
        || folder(".fabric")
        || file("fabric-server-launcher.properties")
        || file("fabric-server-launch.jar")
    {
        return (Some("fabric".into()), by_versions);
    }

    if file("velocity.toml") {
        return (Some("velocity".into()), None);
    }
    if file("waterfall.yml") {
        return (Some("waterfall".into()), None);
    }
    if file("config.yml") && file("modules.yml") {
        return (Some("bungeecord".into()), None);
    }
    if file("purpur.yml") {
        return (Some("purpur".into()), by_versions);
    }
    if found.paper_global || file("paper.yml") || file("pufferfish.yml") {
        return (Some("paper".into()), by_versions);
    }
    if file("spigot.yml") {
        return (Some("spigot".into()), by_versions);
    }
    if file("bukkit.yml") {
        return (Some("bukkit".into()), by_versions);
    }

    (None, by_versions)
}

async fn names(client: &WingsClient, server: uuid::Uuid, directory: &str) -> Vec<String> {
    node::list(client, server, directory, 200)
        .await
        .map(|(entries, _)| {
            entries
                .into_iter()
                .filter(|entry| entry.directory)
                .map(|entry| entry.name.to_string())
                .collect()
        })
        .unwrap_or_default()
}

async fn look(client: &WingsClient, server: uuid::Uuid) -> Evidence {
    let top: Vec<(String, bool)> = node::list(client, server, "/", 500)
        .await
        .map(|(entries, _)| {
            entries
                .into_iter()
                .map(|entry| (entry.name.to_string(), entry.directory))
                .collect()
        })
        .unwrap_or_default();
    let has = |name: &str| top.iter().any(|(entry, directory)| *directory && entry == name);

    let mut found = Evidence::default();
    if has("libraries") {
        found.neoforge = names(client, server, "libraries/net/neoforged/neoforge").await;
        if found.neoforge.is_empty() {
            found.neoforge_legacy = names(client, server, "libraries/net/neoforged/forge").await;
        }
        if found.neoforge.is_empty() && found.neoforge_legacy.is_empty() {
            found.forge = names(client, server, "libraries/net/minecraftforge/forge").await;
        }
        if found.neoforge.is_empty() && found.neoforge_legacy.is_empty() && found.forge.is_empty() {
            found.quilt_loader = !names(client, server, "libraries/org/quiltmc/quilt-loader").await.is_empty();
            if !found.quilt_loader {
                found.fabric_loader = !names(client, server, "libraries/net/fabricmc/fabric-loader").await.is_empty();
            }
        }
    }
    if has("versions") {
        found.versions = names(client, server, "versions").await;
    }
    if has("config") {
        found.paper_global = !node::stat(client, server, vec!["config/paper-global.yml".into()])
            .await
            .is_empty();
    }
    found.top = top;

    found
}

fn pack_of(record: &Installed) -> (Option<String>, bool) {
    if record.kind.as_deref() != Some("modpack") {
        return (None, false);
    }

    (
        record.origin.name.clone().or_else(|| record.title.clone()),
        record.mods_checked == Some(false),
    )
}

fn from_record(record: &Installed) -> Option<(String, Option<String>)> { // (software, mc version) from our record of the last install
    let software = match record.kind.as_deref() { // versions page installs are recorded under mcjars' name (PAPER), modpacks by the loader they were set up with
        Some("software") => record.origin.software.as_deref().or(record.loader.as_deref()),
        _ => record.loader.as_deref(),
    }?
    .trim()
    .to_ascii_lowercase();
    if software.is_empty() || software.len() > 40 || !software.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }

    let (_, _, proxy) = loads(&software, None);
    let minecraft = record
        .minecraft
        .clone()
        .or_else(|| record.origin.version.clone().filter(|_| !proxy))
        .filter(|version| crate::packs::is_minecraft_version(version));

    Some((software, minecraft))
}

pub async fn of(state: &State, settings: &McSettings, client: &WingsClient, server: &Server) -> Platform { // never fails, whatever we can't find out stays unknown
    let record = server_info::installed(client, server.uuid).await;
    let (pack, server_pack) = record.as_ref().map(pack_of).unwrap_or_default();
    let with_pack = |mut platform: Platform| {
        platform.pack = pack.clone();
        platform.server_pack = server_pack;
        platform
    };

    if let Some(chosen) = node::read_json::<Chosen>(client, server.uuid, CHOICE_FILE, 4096)
        .await
        .and_then(Chosen::checked)
    {
        return with_pack(Platform::new(Some(chosen.software), chosen.minecraft, "chosen"));
    }

    if let Some(record) = &record
        && let Some((software, minecraft)) = from_record(record)
    {
        return with_pack(Platform::new(Some(software), minecraft, "installed"));
    }

    if let Ok(start) = server_info::start_of(state, settings, server).await
        && let Some(jar) = start.jar.as_deref()
        && let Ok(Some(found)) = server_info::detect(state, settings, client, server.uuid, jar).await
    {
        return with_pack(Platform::new(
            Some(found.software.to_ascii_lowercase()),
            found.minecraft,
            "detected",
        ));
    }

    let key = format!("minecraft_installer::content::files::{}", server.uuid); // peeking in the folder costs wings a handful of listings, cache it for a minute
    let (software, minecraft) = state
        .cache
        .cached(&key, 60, || async move {
            Ok::<_, anyhow::Error>(from_files(&look(client, server.uuid).await))
        })
        .await
        .unwrap_or((None, None));
    if software.is_none() && minecraft.is_none() {
        return with_pack(Platform::default());
    }

    with_pack(Platform::new(software, minecraft, "files"))
}

fn remembered(server: uuid::Uuid) -> String {
    format!("minecraft_installer::content::platform::{server}")
}

pub async fn fresh(state: &State, settings: &McSettings, client: &WingsClient, server: &Server) -> Platform { // looks it up now and caches it for the requests that follow
    let platform = of(state, settings, client, server).await;
    let _ = state.cache.set(&remembered(server.uuid), 120, &platform).await;

    platform
}

pub async fn recent(state: &State, settings: &McSettings, client: &WingsClient, server: &Server) -> Platform { // whatever the page's last look found. browsing hits this every search, the page itself always looks fresh when it opens
    if let Ok(Some(platform)) = state.cache.get::<Platform>(&remembered(server.uuid)).await {
        return platform;
    }

    fresh(state, settings, client, server).await
}

pub async fn forget(state: &State, server: uuid::Uuid) { // after the customer's choice changed
    let _ = state
        .cache
        .invalidate(&format!("minecraft_installer::content::files::{server}"))
        .await;
    let _ = state.cache.invalidate(&remembered(server)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(software: &str, minecraft: Option<&str>) -> (bool, bool, bool) {
        let (mods, plugins, proxy) = loads(software, minecraft);

        (!mods.is_empty(), !plugins.is_empty(), proxy)
    }

    #[test]
    fn what_loads_what() {
        for software in ["fabric", "quilt", "forge", "neoforge", "legacy_fabric"] { // mods only
            assert_eq!(kinds(software, Some("1.21.1")), (true, false, false), "{software}");
        }
        for software in ["paper", "purpur", "folia", "spigot", "bukkit", "pufferfish", "leaf", "sponge", "canvas"] { // plugins only
            assert_eq!(kinds(software, Some("1.21.1")), (false, true, false), "{software}");
        }
        for software in ["velocity", "bungeecord", "waterfall", "velocity_ctd"] { // proxies
            assert_eq!(kinds(software, None), (false, true, true), "{software}");
        }
        for software in ["mohist", "arclight", "youer", "magma", "ketting"] { // both
            assert_eq!(kinds(software, Some("1.20.1")), (true, true, false), "{software}");
        }
        for software in ["vanilla", "nanolimbo", "loohp_limbo", "something_new"] { // neither
            assert_eq!(kinds(software, Some("1.21.1")), (false, false, false), "{software}");
        }

        assert_eq!(loads("quilt", None).0, ["quilt", "fabric"]);
        assert_eq!(loads("neoforge", Some("1.20.1")).0, ["neoforge", "forge"]);
        assert_eq!(loads("neoforge", Some("1.21.1")).0, ["neoforge"]);
        assert_eq!(loads("purpur", None).1, ["purpur", "paper", "spigot", "bukkit"]);
        assert_eq!(loads("folia", None).1, ["folia"]);
        assert_eq!(loads("waterfall", None).1, ["waterfall", "bungeecord"]);
    }

    #[test]
    fn every_known_software_has_a_rule_or_is_plain() {
        for (id, _) in SOFTWARE {
            let (mods, plugins, _) = loads(id, Some("1.21.1"));
            assert!(*id == "vanilla" || !mods.is_empty() || !plugins.is_empty(), "{id}");
        }
    }

    #[test]
    fn fitting() {
        let server = Platform::new(Some("fabric".into()), Some("1.21.1".into()), "installed");
        let own = server.mods.clone();
        let fits = |loaders: &[&str], versions: &[&str]| server.fits(&own, &list(loaders), &list(versions));

        assert!(fits(&["fabric"], &["1.21", "1.21.1"]));
        assert!(fits(&["quilt", "fabric"], &["1.21.1"]));
        assert!(!fits(&["forge"], &["1.21.1"]));
        assert!(!fits(&["fabric"], &["1.20.1"]));
        assert!(fits(&[], &["1.21.1"])); // what a catalogue doesn't say doesn't count against a file
        assert!(fits(&["fabric"], &[]));

        let proxy = Platform::new(Some("velocity".into()), None, "detected"); // proxy plugins aren't tied to an mc version
        assert!(proxy.fits(&proxy.plugins, &list(&["velocity"]), &list(&["3.3"])));
        let unknown = Platform::new(Some("paper".into()), None, "files"); // unknown mc version doesn't rule anything out
        assert!(unknown.fits(&unknown.plugins, &list(&["paper"]), &list(&["1.8"])));
        assert!(!unknown.fits(&unknown.plugins, &list(&["velocity"]), &list(&["1.8"])));
    }

    #[test]
    fn neoforge_versions() {
        assert_eq!(neoforge_minecraft("21.1.209").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_minecraft("20.4.237").as_deref(), Some("1.20.4"));
        assert_eq!(neoforge_minecraft("21.0.167").as_deref(), Some("1.21"));
        assert_eq!(neoforge_minecraft("21.4.111-beta").as_deref(), Some("1.21.4"));
        assert_eq!(neoforge_minecraft("26.1.0.3").as_deref(), Some("26.1"));
        assert_eq!(neoforge_minecraft("26.1.2.5").as_deref(), Some("26.1.2"));
        assert_eq!(neoforge_minecraft("nonsense"), None);
    }

    fn top(names: &[(&str, bool)]) -> Vec<(String, bool)> {
        names.iter().map(|(name, directory)| (name.to_string(), *directory)).collect()
    }

    #[test]
    fn folders() {
        let neoforge = Evidence {
            top: top(&[("libraries", true), ("mods", true), ("bukkit.yml", false)]),
            neoforge: list(&["21.1.200", "21.1.209"]),
            versions: list(&["1.20.1"]),
            ..Default::default()
        };
        assert_eq!(from_files(&neoforge), (Some("neoforge".into()), Some("1.21.1".into())));

        let forge = Evidence {
            forge: list(&["1.20.1-47.2.0", "1.20.1-47.4.0"]),
            ..Default::default()
        };
        assert_eq!(from_files(&forge), (Some("forge".into()), Some("1.20.1".into())));

        let old_forge = Evidence {
            top: top(&[("forge-1.12.2-14.23.5.2860.jar", false), ("minecraft_server.1.12.2.jar", false)]),
            ..Default::default()
        };
        assert_eq!(from_files(&old_forge), (Some("forge".into()), Some("1.12.2".into())));

        let fabric = Evidence {
            top: top(&[(".fabric", true), ("server.jar", false)]),
            versions: list(&["1.21.1", "1.20.4", "not-a-version"]),
            ..Default::default()
        };
        assert_eq!(from_files(&fabric), (Some("fabric".into()), Some("1.21.1".into())));

        let paper = Evidence {
            top: top(&[("bukkit.yml", false), ("spigot.yml", false), ("plugins", true)]),
            paper_global: true,
            versions: list(&["1.21.4"]),
            ..Default::default()
        };
        assert_eq!(from_files(&paper), (Some("paper".into()), Some("1.21.4".into())));

        let purpur = Evidence {
            top: top(&[("purpur.yml", false), ("paper.yml", false), ("spigot.yml", false)]),
            ..Default::default()
        };
        assert_eq!(from_files(&purpur).0.as_deref(), Some("purpur"));

        let spigot = Evidence {
            top: top(&[("bukkit.yml", false), ("spigot.yml", false)]),
            ..Default::default()
        };
        assert_eq!(from_files(&spigot).0.as_deref(), Some("spigot"));

        let velocity = Evidence {
            top: top(&[("velocity.toml", false), ("plugins", true)]),
            ..Default::default()
        };
        assert_eq!(from_files(&velocity), (Some("velocity".into()), None));

        let nothing = Evidence { // a folder that only shares a file's name says nothing
            top: top(&[("velocity.toml", true), ("server.jar", false)]),
            versions: list(&["1.21.1"]),
            ..Default::default()
        };
        assert_eq!(from_files(&nothing), (None, Some("1.21.1".into())));
        assert_eq!(from_files(&Evidence::default()), (None, None));
    }

    #[test]
    fn the_installers_record() {
        let record = |json: &str| serde_json::from_str::<Installed>(json).unwrap();

        let paper = record(r#"{"kind":"software","minecraft":null,"loader":null,"origin":{"provider":"mcjars","software":"PAPER","version":"1.21.4"}}"#);
        assert_eq!(from_record(&paper), Some(("paper".into(), Some("1.21.4".into()))));

        let velocity = record(r#"{"kind":"software","origin":{"software":"VELOCITY","version":"3.4.0"}}"#); // a proxy's version is its own, not minecraft's
        assert_eq!(from_record(&velocity), Some(("velocity".into(), None)));

        let pack = record(r#"{"kind":"modpack","minecraft":"1.20.1","loader":"forge","origin":{"provider":"curseforge","name":"A pack"}}"#);
        assert_eq!(from_record(&pack), Some(("forge".into(), Some("1.20.1".into()))));

        assert_eq!(from_record(&record(r#"{"kind":"modpack","minecraft":"1.20.1"}"#)), None);
        assert_eq!(from_record(&record(r#"{"kind":"software","origin":{"software":"../x"}}"#)), None);
    }

    #[test]
    fn choices() {
        let chosen = |software: &str, minecraft: Option<&str>| {
            Chosen {
                software: software.into(),
                minecraft: minecraft.map(str::to_string),
            }
            .checked()
        };

        assert_eq!(
            chosen(" Paper ", Some("1.21.1")),
            Some(Chosen {
                software: "paper".into(),
                minecraft: Some("1.21.1".into())
            })
        );
        assert_eq!(chosen("velocity", Some("")).unwrap().minecraft, None);
        assert_eq!(chosen("fabric", Some("24w14a")).unwrap().minecraft.as_deref(), Some("24w14a"));
        assert!(chosen("minecraft", None).is_none());
        assert!(chosen("paper", Some("../../etc")).is_none());
        assert!(chosen("paper", Some("1.21.1 or so")).is_none());
    }
}
