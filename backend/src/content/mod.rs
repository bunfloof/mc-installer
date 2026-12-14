//! Single mods and plugins: what a server has in its `mods` or `plugins` folder, what the
//! catalogues offer for it, and adding, updating, switching off and removing one.
//!
//! Where things are:
//! - `platform`   what the server runs and what it can load (no I/O in the rules, with tests)
//! - `modrinth`, `curseforge`, `hangar`, `spigot`  the catalogues
//! - `installed`  the folder's files, recognised by their checksums, with what is wrong with
//!   each (only works in a player's game, made for another loader, a mod it needs is missing)
//! - `plan`       what installing a project would do, with everything it requires
//! - `changes`    the changes themselves, all done by the server's node
//! - `lists`      community lists of mods that only work in a player's game
//!
//! The rules that keep this safe:
//! - A browser never names an address to download. It names a catalogue, a project and a
//!   version; the panel asks the catalogue what that file is and where it lives, and only
//!   accepts the catalogue's own file servers.
//! - The node downloads the file under a name no mod loader reads, the panel compares its
//!   checksum with the one the catalogue published, and only then is it moved into place.
//!   A file that does not match is removed and nothing else changes. (SpigotMC publishes
//!   none: there the checksum is the one its index's file store states, see `spigot`.)
//! - The panel never opens a jar. Files are recognised by checksum alone.
//! - Only single files directly in `mods` or `plugins` are ever renamed or removed, and only
//!   ones that end in `.jar` or `.jar.disabled`.

use crate::{
    mcjars::user_error,
    packs::{Body, Channel, Link},
    settings::McSettings,
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::State;
use utoipa::ToSchema;

pub mod changes;
pub mod curseforge;
pub mod hangar;
pub mod installed;
pub mod lists;
pub mod modrinth;
pub mod plan;
pub mod platform;
pub mod spigot;

pub use platform::Platform;

pub const PAGE_SIZE: u64 = 20; // cards per search page
pub const VERSIONS_PER_PAGE: usize = 25; // versions per page on a project page

#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mods,
    Plugins,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "mods" => Some(Self::Mods),
            "plugins" => Some(Self::Plugins),
            _ => None,
        }
    }

    pub fn folder(self) -> &'static str { // server folder, also the page name in urls
        match self {
            Self::Mods => "mods",
            Self::Plugins => "plugins",
        }
    }

    pub fn one(self) -> &'static str {
        match self {
            Self::Mods => "mod",
            Self::Plugins => "plugin",
        }
    }

    pub fn enabled(self, settings: &McSettings) -> bool {
        match self {
            Self::Mods => settings.mods_enabled,
            Self::Plugins => settings.plugins_enabled,
        }
    }

    pub fn loaders(self, platform: &Platform) -> &[String] { // the server's loaders that count for this page
        match self {
            Self::Mods => &platform.mods,
            Self::Plugins => &platform.plugins,
        }
    }
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Modrinth,
    Curseforge,
    Hangar,
    Spigot,
}

impl Source {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "modrinth" => Some(Self::Modrinth),
            "curseforge" => Some(Self::Curseforge),
            "hangar" => Some(Self::Hangar),
            "spigot" => Some(Self::Spigot),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::Curseforge => "curseforge",
            Self::Hangar => "hangar",
            Self::Spigot => "spigot",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Modrinth => "Modrinth",
            Self::Curseforge => "CurseForge",
            Self::Hangar => "Hangar",
            Self::Spigot => "SpigotMC",
        }
    }

    pub fn homepage(self) -> &'static str {
        match self {
            Self::Modrinth => "https://modrinth.com",
            Self::Curseforge => "https://www.curseforge.com/minecraft",
            Self::Hangar => "https://hangar.papermc.io",
            Self::Spigot => "https://www.spigotmc.org/resources/",
        }
    }
}

/// Where a mod does something.
#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// Only in a player's own game (menus, shaders, maps). Useless on a server, sometimes harmful.
    Client,
    /// Only on a server.
    Server,
    Both,
    #[default]
    Unknown,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

pub fn choice(id: &str, name: &str) -> Choice {
    Choice {
        id: id.into(),
        name: name.into(),
    }
}

/// A catalogue as offered on a page for one server.
#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct SourceInfo {
    #[schema(inline)]
    pub id: Source,
    pub name: &'static str,
    pub homepage: &'static str,
    /// Empty if usable, otherwise why not (for this server, or at all).
    pub unavailable: String,
    #[schema(inline)]
    pub sorts: Vec<Choice>,
    /// Stuff a customer should know before using it. Empty for most.
    pub note: &'static str,
}

/// Why nothing of a project can be installed from here, going by its entry alone.
#[derive(ToSchema, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    /// Short label: "Paid", "Kept elsewhere".
    pub label: String,
    pub why: String,
    /// Where to get it instead.
    pub link: Option<String>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Card {
    #[schema(inline)]
    pub source: Source,
    /// Project id at its catalogue.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub icon: Option<String>,
    pub author: Option<String>,
    pub downloads: Option<u64>,
    pub updated: Option<String>,
    pub categories: Vec<String>,
    #[schema(inline)]
    pub side: Side,
    /// Its page on the catalogue.
    pub website: Option<String>,
    /// Set when it can only be viewed here (paid plugin, file hosted on another site).
    #[serde(default)]
    #[schema(inline)]
    pub blocked: Option<Blocked>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Found {
    #[schema(inline)]
    pub items: Vec<Card>,
    pub page: u64,
    pub pages: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Search { // route already checked every value
    pub words: String,
    pub page: u64,
    pub sort: Option<String>,
    pub category: Option<String>,
    pub loaders: Vec<String>, // server's own first, empty = any
    pub minecraft: Option<String>, // None = any
    pub client_too: bool, // include client only stuff too
}

impl Search {
    pub fn cache_key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            self.page,
            self.sort.as_deref().unwrap_or(""),
            self.category.as_deref().unwrap_or(""),
            self.loaders.join(","),
            self.minecraft.as_deref().unwrap_or(""),
            self.client_too,
            self.words.to_lowercase(),
        )
    }
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Page {
    #[serde(flatten)]
    #[schema(inline)]
    pub card: Card,
    #[schema(inline)]
    pub body: Body,
    #[schema(inline)]
    pub links: Vec<Link>,
    pub license: Option<String>,
    /// Loaders and Minecraft versions it exists for at all.
    pub loaders: Vec<String>,
    pub minecraft: Vec<String>,
}

/// One version of a project = one file.
#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Version {
    pub id: String,
    pub name: String,
    #[schema(inline)]
    pub channel: Channel,
    pub minecraft: Vec<String>,
    pub loaders: Vec<String>,
    pub published: Option<String>,
    pub downloads: Option<u64>,
    pub size: Option<u64>,
    pub file: String,
    /// Made for what this server runs.
    pub fits: bool,
    /// Empty if the node can download it, otherwise why not.
    pub unavailable: String,
    /// Where to get it by hand when the node can't.
    pub manual: Option<String>,
    #[schema(inline)]
    pub side: Side,
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct Versions {
    #[schema(inline)]
    pub versions: Vec<Version>,
    pub page: u64,
    pub pages: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Check { // how a download gets compared with what the catalogue published
    Sha512(String),
    Sha256(String),
    Sha1(String),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Download {
    pub url: String, // on the catalogue's own file servers, checked by download_address
    pub check: Check,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Need { // another project a version needs
    pub source: Source,
    pub project: String,
    pub version: Option<String>, // pinned version if the author named one
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Resolved { // one version of one project, ready to install
    pub card: Card,
    pub version: Version,
    pub download: Option<Download>, // None if the node can't download it (version.unavailable says why)
    pub needs: Vec<Need>,
    pub needs_elsewhere: Vec<String>, // deps that only exist outside the catalogues, by name
    pub clashes: Vec<String>, // projects (same catalogue) it's incompatible with
}

pub fn cache_key(source: Source, rest: &str) -> String {
    format!("minecraft_installer::content::{}::{rest}", source.id())
}

pub fn digest(parts: &[String]) -> String { // short stable name for a list of strings, for cache keys
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    parts.len().hash(&mut hasher);
    for part in parts {
        part.hash(&mut hasher);
    }

    format!("{:016x}", hasher.finish())
}

pub fn version_id(value: &str) -> bool { // printable, no slashes, safe as one url segment once encoded. hangar's look like 5.2.1-SNAPSHOT+711
    (1..=100).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
        && !value.contains("..")
}

pub fn jar_name(name: &str) -> Option<String> { // one plain name ending in .jar, None if the catalogue names anything else
    let name = name.trim();
    let fine = (5..=180).contains(&name.len())
        && name.to_ascii_lowercase().ends_with(".jar")
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.contains("..")
        && name.chars().all(|c| !c.is_control());

    fine.then(|| name.to_string())
}

pub fn download_address(url: &str, hosts: &[&str]) -> Option<String> { // https on one of hosts with nothing weird in it
    let parsed = reqwest::Url::parse(url.trim()).ok()?;

    (url.len() <= 1000
        && parsed.scheme() == "https"
        && parsed.host_str().is_some_and(|host| hosts.contains(&host))
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then(|| parsed.to_string())
}

pub fn hex(value: &str, length: usize) -> Option<String> {
    (value.len() == length && value.bytes().all(|b| b.is_ascii_hexdigit())).then(|| value.to_ascii_lowercase())
}

pub fn unavailable(message: &str) -> anyhow::Error {
    user_error(message, StatusCode::SERVICE_UNAVAILABLE)
}

pub fn sources(settings: &McSettings, kind: Kind, platform: &Platform) -> Vec<SourceInfo> { // catalogues a page offers for this platform + whether each is usable there
    let mut list = vec![SourceInfo {
        id: Source::Modrinth,
        name: Source::Modrinth.name(),
        homepage: Source::Modrinth.homepage(),
        unavailable: String::new(),
        sorts: vec![
            choice("relevance", "Best match"),
            choice("downloads", "Most downloaded"),
            choice("follows", "Most followed"),
            choice("updated", "Recently updated"),
            choice("newest", "Newest"),
        ],
        note: "",
    }];

    if kind == Kind::Plugins {
        list.push(SourceInfo {
            id: Source::Hangar,
            name: Source::Hangar.name(),
            homepage: Source::Hangar.homepage(),
            unavailable: if hangar::platform_of(platform).is_some() {
                String::new()
            } else {
                "Hangar only has plugins for Paper, Folia, Velocity and Waterfall.".into()
            },
            sorts: vec![
                choice("downloads", "Most downloaded"),
                choice("stars", "Most starred"),
                choice("updated", "Recently updated"),
                choice("newest", "Newest"),
            ],
            note: "",
        });
    }
    if kind == Kind::Plugins && settings.spigot_enabled {
        list.push(SourceInfo {
            id: Source::Spigot,
            name: Source::Spigot.name(),
            homepage: Source::Spigot.homepage(),
            unavailable: if spigot::family_of(platform).is_some() {
                String::new()
            } else {
                spigot::ONLY_FOR.into()
            },
            sorts: vec![
                choice("downloads", "Most downloaded"),
                choice("updated", "Recently updated"),
                choice("newest", "Newest"),
            ],
            note: "SpigotMC only hands its files to people in a browser. What can be installed from here is the copy that Spiget, a public index of SpigotMC, keeps of each free plugin. It can be a version behind, and SpigotMC lists no Minecraft version per file, so check a plugin's page when in doubt. Paid plugins and plugins kept on other sites are shown with a link.",
        });
    }

    list.push(SourceInfo {
        id: Source::Curseforge,
        name: Source::Curseforge.name(),
        homepage: Source::Curseforge.homepage(),
        unavailable: if settings.curseforge_key.trim().is_empty() {
            "CurseForge is not set up on this panel yet.".into()
        } else if kind == Kind::Plugins && !curseforge::has_plugins_for(platform) {
            "CurseForge only has plugins for Bukkit, Spigot and Paper servers.".into()
        } else {
            String::new()
        },
        sorts: vec![
            choice("popularity", "Popular"),
            choice("downloads", "Most downloaded"),
            choice("updated", "Recently updated"),
            choice("newest", "Newest"),
        ],
        note: "",
    });

    if let Some(why) = cannot_load(kind, platform) { // known not to load this kind = offer nothing. a plugin in a forge server does nothing whatever catalogue it came from
        for source in &mut list {
            source.unavailable = why.clone();
        }
    }

    list
}

pub fn cannot_load(kind: Kind, platform: &Platform) -> Option<String> { // if we know it can't
    let name = platform.software_name.as_deref().filter(|_| platform.software.is_some())?;

    kind.loaders(platform)
        .is_empty()
        .then(|| format!("This server runs {name}, which does not load {}.", kind.folder()))
}

pub fn usable(settings: &McSettings, kind: Kind, platform: &Platform, name: &str) -> Result<Source, anyhow::Error> { // if this page can use it on this server
    let source = Source::parse(name).ok_or_else(|| crate::packs::not_found("There is no such catalogue."))?;
    let info = sources(settings, kind, platform)
        .into_iter()
        .find(|info| info.id == source)
        .ok_or_else(|| crate::packs::not_found("That catalogue has nothing for this page."))?;
    if !info.unavailable.is_empty() {
        return Err(unavailable(&info.unavailable));
    }

    Ok(source)
}

pub async fn search(
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    source: Source,
    search: &Search,
) -> Result<Found, anyhow::Error> {
    match source {
        Source::Modrinth => modrinth::search(state, settings, kind, search).await,
        Source::Curseforge => curseforge::search(state, settings, kind, search).await,
        Source::Hangar => hangar::search(state, settings, platform, search).await,
        Source::Spigot => spigot::search(state, settings, platform, search).await,
    }
}

pub async fn categories(
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    source: Source,
) -> Result<Vec<Choice>, anyhow::Error> {
    match source {
        Source::Modrinth => modrinth::categories(state, settings).await,
        Source::Curseforge => curseforge::categories(state, settings, kind).await,
        Source::Hangar => Ok(hangar::categories()),
        Source::Spigot => Ok(spigot::categories(platform)),
    }
}

pub async fn page(
    state: &State,
    settings: &McSettings,
    kind: Kind,
    source: Source,
    project: &str,
) -> Result<Page, anyhow::Error> {
    match source {
        Source::Modrinth => modrinth::page(state, settings, kind, project).await,
        Source::Curseforge => curseforge::page(state, settings, kind, project).await,
        Source::Hangar => hangar::page(state, settings, project).await,
        Source::Spigot => spigot::page(state, settings, project).await,
    }
}

pub async fn versions( // newest first. fitting_only = only ones made for what the server runs
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    source: Source,
    project: &str,
    fitting_only: bool,
) -> Result<Vec<Version>, anyhow::Error> {
    match source {
        Source::Modrinth => modrinth::versions(state, settings, kind, platform, project, fitting_only).await,
        Source::Curseforge => curseforge::versions(state, settings, kind, platform, project, fitting_only).await,
        Source::Hangar => hangar::versions(state, settings, platform, project, fitting_only).await,
        Source::Spigot => spigot::versions(state, settings, platform, project, fitting_only).await,
    }
}

pub async fn resolve( // no version = newest one for what the server runs, a release if there is one
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    source: Source,
    project: &str,
    version: Option<&str>,
) -> Result<Resolved, anyhow::Error> {
    match source {
        Source::Modrinth => modrinth::resolve(state, settings, kind, platform, project, version).await,
        Source::Curseforge => curseforge::resolve(state, settings, kind, platform, project, version).await,
        Source::Hangar => hangar::resolve(state, settings, platform, project, version).await,
        Source::Spigot => spigot::resolve(state, settings, platform, project, version).await,
    }
}

pub fn best(versions: &[Version]) -> Option<&Version> { // fits, release > beta > alpha, then the first (they come newest first)
    let rank = |version: &Version| match version.channel {
        Channel::Release => 0,
        Channel::Beta => 1,
        Channel::Alpha => 2,
    };

    versions
        .iter()
        .filter(|version| version.fits)
        .min_by_key(|version| rank(version))
        .or_else(|| versions.iter().min_by_key(|version| rank(version)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(jar_name("sodium-fabric-0.6.0+mc1.21.1.jar").as_deref(), Some("sodium-fabric-0.6.0+mc1.21.1.jar"));
        assert_eq!(jar_name("Just Enough Items (JEI) 1.0.JAR").as_deref(), Some("Just Enough Items (JEI) 1.0.JAR"));
        for bad in [
            "",
            ".jar",
            "a.zip",
            "a.jar.disabled",
            "../a.jar",
            "mods/a.jar",
            "a\\b.jar",
            ".hidden.jar",
            "a\n.jar",
            "a..b.jar",
        ] {
            assert_eq!(jar_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn download_addresses() {
        let hosts = ["cdn.modrinth.com"];
        assert!(download_address("https://cdn.modrinth.com/data/a/versions/b/c.jar", &hosts).is_some());
        for bad in [
            "http://cdn.modrinth.com/a.jar",
            "https://cdn.modrinth.com.evil.example/a.jar",
            "https://evil.example/cdn.modrinth.com/a.jar",
            "https://user@cdn.modrinth.com/a.jar",
            "https://cdn.modrinth.com:8443/a.jar",
            "ftp://cdn.modrinth.com/a.jar",
            "//cdn.modrinth.com/a.jar",
        ] {
            assert!(download_address(bad, &hosts).is_none(), "{bad}");
        }
    }

    fn server(software: &str) -> Platform {
        let (mods, plugins, proxy) = platform::loads(software, Some("1.20.1"));

        Platform {
            software: Some(software.into()),
            software_name: Some(platform::software_name(software)),
            minecraft: Some("1.20.1".into()),
            mods,
            plugins,
            proxy,
            ..Default::default()
        }
    }

    #[test]
    fn nothing_is_offered_to_a_server_that_cannot_load_it() {
        let mut settings = McSettings::default();
        settings.curseforge_key = "key".into();
        fn open(settings: &McSettings, kind: Kind, platform: &Platform) -> Vec<Source> {
            sources(settings, kind, platform)
                .into_iter()
                .filter(|source| source.unavailable.is_empty())
                .map(|source| source.id)
                .collect()
        }
        let open_now = |kind, platform: &Platform| open(&settings, kind, platform);

        for software in ["forge", "fabric", "neoforge", "vanilla"] { // plugins on forge/fabric/vanilla: nothing, and the reason names the software
            assert!(open_now(Kind::Plugins, &server(software)).is_empty(), "{software}");
            assert!(usable(&settings, Kind::Plugins, &server(software), "modrinth").is_err(), "{software}");
        }
        assert_eq!(
            cannot_load(Kind::Plugins, &server("forge")).as_deref(),
            Some("This server runs Forge, which does not load plugins.")
        );
        assert!(open_now(Kind::Mods, &server("paper")).is_empty()); // mods on paper or a proxy: nothing either
        assert!(open_now(Kind::Mods, &server("velocity")).is_empty());

        assert_eq!(open_now(Kind::Mods, &server("forge")), [Source::Modrinth, Source::Curseforge]);
        assert_eq!(
            open_now(Kind::Plugins, &server("paper")),
            [Source::Modrinth, Source::Hangar, Source::Spigot, Source::Curseforge]
        );
        assert_eq!(open_now(Kind::Plugins, &server("folia")), [Source::Modrinth, Source::Hangar]); // hangar, spigot and cf have nothing for some servers that do load plugins
        assert_eq!(open_now(Kind::Plugins, &server("velocity")), [Source::Modrinth, Source::Hangar]);
        assert_eq!(open_now(Kind::Plugins, &server("spigot")), [Source::Modrinth, Source::Spigot, Source::Curseforge]);
        assert_eq!(open_now(Kind::Plugins, &server("waterfall")), [Source::Modrinth, Source::Hangar, Source::Spigot]);
        assert_eq!(open_now(Kind::Plugins, &server("bungeecord")), [Source::Modrinth, Source::Spigot]);
        assert!(sources(&settings, Kind::Mods, &server("forge")).iter().all(|source| source.id != Source::Spigot)); // spigotmc has no mods
        let mut without = settings.clone(); // and an admin can turn it off for the plugins page
        without.spigot_enabled = false;
        assert_eq!(
            open(&without, Kind::Plugins, &server("paper")),
            [Source::Modrinth, Source::Hangar, Source::Curseforge]
        );
        assert!(usable(&without, Kind::Plugins, &server("paper"), "spigot").is_err());
        assert!(usable(&settings, Kind::Plugins, &server("paper"), "spigot").is_ok());
        assert_eq!(open_now(Kind::Mods, &server("mohist")).len(), 2); // both at once
        assert_eq!(
            open_now(Kind::Plugins, &server("mohist")),
            [Source::Modrinth, Source::Spigot, Source::Curseforge]
        );

        assert_eq!(open_now(Kind::Mods, &Platform::default()).len(), 2); // server we know nothing about gets offered everything
        assert_eq!(cannot_load(Kind::Plugins, &Platform::default()), None);
    }

    #[test]
    fn version_ids() {
        assert!(version_id("xAFIszFy"));
        assert!(version_id("5.2.1-SNAPSHOT+711"));
        assert!(!version_id(""));
        assert!(!version_id("a/b"));
        assert!(!version_id("a b"));
        assert!(!version_id("a..b"));
        assert!(!version_id("a?b"));
    }

    fn version(id: &str, channel: Channel, fits: bool) -> Version {
        Version {
            id: id.into(),
            name: id.into(),
            channel,
            minecraft: vec![],
            loaders: vec![],
            published: None,
            downloads: None,
            size: None,
            file: "a.jar".into(),
            fits,
            unavailable: String::new(),
            manual: None,
            side: Side::Unknown,
        }
    }

    #[test]
    fn default_version() {
        let list = [
            version("beta-new", Channel::Beta, true),
            version("release-other", Channel::Release, false),
            version("release-fits", Channel::Release, true),
            version("release-older", Channel::Release, true),
        ];
        assert_eq!(best(&list).map(|v| v.id.as_str()), Some("release-fits"));

        let only_beta = [version("alpha", Channel::Alpha, true), version("beta", Channel::Beta, true)];
        assert_eq!(best(&only_beta).map(|v| v.id.as_str()), Some("beta"));

        let none_fit = [version("beta", Channel::Beta, false), version("release", Channel::Release, false)];
        assert_eq!(best(&none_fit).map(|v| v.id.as_str()), Some("release"));
        assert!(best(&[]).is_none());
    }
}
