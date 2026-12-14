// papermc's catalogue (paper/folia, velocity, waterfall). no checksum lookup so we record what we install, see installed.rs. external link versions just show the link

use super::{
    Card, Check, Choice, Download, Found, Need, PAGE_SIZE, Page, Platform, Resolved, Search, Side, Source, Version,
    cache_key, choice, download_address, hex, jar_name, version_id,
};
use crate::{
    mcjars::user_error,
    packs::{
        Ask, Body, Channel, Link, fetch, http, https, https_opt, is_minecraft_version, newest_first, not_found,
        nullable, pages, plain_id, short,
    },
    settings::McSettings,
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::State;
use std::collections::HashMap;

const API: &str = "https://hangar.papermc.io/api/v1";
const ASK: Ask = Ask::new("Hangar", 16 * 1024 * 1024);
const FILES: &[&str] = &["hangarcdn.papermc.io"];
const SEARCH_TTL: u64 = 5 * 60;
const PROJECT_TTL: u64 = 10 * 60;
const VERSIONS_PER_QUESTION: u64 = 25;
const MAX_VERSIONS: u64 = 100; // newest 100

pub fn platform_of(platform: &Platform) -> Option<(&'static str, bool)> { // hangar's platform name + whether only folia plugins count. None if hangar has nothing for it
    let has = |name: &str| platform.plugins.iter().any(|loader| loader == name);

    if has("paper") {
        Some(("PAPER", false))
    } else if has("folia") {
        Some(("PAPER", true))
    } else if has("velocity") {
        Some(("VELOCITY", false))
    } else if has("waterfall") {
        Some(("WATERFALL", false))
    } else {
        None
    }
}

fn needs_platform(platform: &Platform) -> Result<(&'static str, bool), anyhow::Error> {
    platform_of(platform)
        .ok_or_else(|| super::unavailable("Hangar only has plugins for Paper, Folia, Velocity and Waterfall."))
}

#[derive(Deserialize)]
struct RawList<T> {
    #[serde(default)]
    pagination: RawPagination,
    #[serde(default = "Vec::new")]
    result: Vec<T>,
}

#[derive(Deserialize, Default)]
struct RawPagination {
    #[serde(default)]
    count: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawProject {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default)]
    namespace: RawNamespace,
    #[serde(default)]
    stats: RawStats,
    #[serde(default, deserialize_with = "nullable")]
    category: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default)]
    last_updated: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    main_page_content: Option<String>,
    #[serde(default)]
    settings: RawSettings,
    #[serde(default, deserialize_with = "nullable")]
    supported_platforms: HashMap<String, Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawNamespace {
    #[serde(default, deserialize_with = "nullable")]
    owner: String,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawStats {
    #[serde(default)]
    downloads: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawSettings {
    #[serde(default, deserialize_with = "nullable")]
    links: Vec<RawLinkGroup>,
    #[serde(default)]
    license: Option<RawLicense>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawLinkGroup {
    #[serde(default, deserialize_with = "nullable")]
    links: Vec<RawLink>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawLink {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawLicense {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawVersion {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    stats: RawVersionStats,
    #[serde(default)]
    channel: RawChannel,
    #[serde(default, deserialize_with = "nullable")]
    downloads: HashMap<String, RawDownload>,
    #[serde(default, deserialize_with = "nullable")]
    plugin_dependencies: HashMap<String, Vec<RawDependency>>,
    #[serde(default, deserialize_with = "nullable")]
    platform_dependencies: HashMap<String, Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawVersionStats {
    #[serde(default)]
    total_downloads: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawChannel {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawDownload {
    #[serde(default)]
    file_info: Option<RawFileInfo>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawFileInfo {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default, deserialize_with = "nullable")]
    sha256_hash: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawDependency {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    external_url: Option<String>,
}

fn website(raw: &RawProject) -> Option<String> {
    (plain_id(&raw.namespace.owner) && plain_id(&raw.namespace.slug))
        .then(|| format!("https://hangar.papermc.io/{}/{}", raw.namespace.owner, raw.namespace.slug))
}

fn category_name(id: &str) -> String {
    categories()
        .into_iter()
        .find(|category| category.id == id)
        .map(|category| category.name)
        .unwrap_or_else(|| short(id, 30))
}

fn card(raw: &RawProject) -> Card {
    Card {
        source: Source::Hangar,
        id: raw.namespace.slug.clone(),
        name: short(&raw.name, 120),
        summary: short(&raw.description, 300),
        icon: https_opt(&raw.avatar_url),
        author: Some(short(&raw.namespace.owner, 60)).filter(|author| !author.is_empty()),
        downloads: Some(raw.stats.downloads),
        updated: raw.last_updated.as_deref().map(|date| short(date, 40)),
        categories: Some(category_name(&raw.category))
            .filter(|name| !name.is_empty())
            .into_iter()
            .collect(),
        side: Side::Server, // everything on hangar is server side
        website: website(raw),
        blocked: None,
    }
}

pub fn categories() -> Vec<Choice> {
    vec![
        choice("admin_tools", "Admin tools"),
        choice("chat", "Chat"),
        choice("dev_tools", "Developer tools"),
        choice("economy", "Economy"),
        choice("gameplay", "Gameplay"),
        choice("games", "Games"),
        choice("protection", "Protection"),
        choice("role_playing", "Role playing"),
        choice("world_management", "World management"),
        choice("misc", "Miscellaneous"),
    ]
}

pub async fn search(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    search: &Search,
) -> Result<Found, anyhow::Error> {
    let (name, folia) = needs_platform(platform)?;
    let key = cache_key(Source::Hangar, &format!("search::{name}::{folia}::{}", search.cache_key()));

    state
        .cache
        .cached(&key, SEARCH_TTL, || async move {
            let mut query = vec![
                ("limit", PAGE_SIZE.to_string()),
                ("offset", (search.page.saturating_sub(1) * PAGE_SIZE).to_string()),
                ("platform", name.to_string()),
            ];
            if !search.words.is_empty() {
                query.push(("q", search.words.clone()));
            }
            let sort = match search.sort.as_deref() {
                Some("stars") => Some("-stars"),
                Some("updated") => Some("-updated"),
                Some("newest") => Some("-newest"),
                Some("downloads") => Some("-downloads"),
                // with search words hangar sorts by relevance on its own
                _ if search.words.is_empty() => Some("-downloads"),
                _ => None,
            };
            if let Some(sort) = sort {
                query.push(("sort", sort.to_string()));
            }
            if let Some(version) = search.minecraft.as_deref().filter(|version| is_minecraft_version(version)) {
                query.push(("version", version.to_string()));
            }
            if let Some(category) = search
                .category
                .as_deref()
                .filter(|category| categories().iter().any(|known| known.id == *category))
            {
                query.push(("category", category.to_string()));
            }
            if folia {
                query.push(("tag", "SUPPORTS_FOLIA".to_string()));
            }

            let raw: RawList<RawProject> = fetch(&ASK, http().get(format!("{API}/projects")).query(&query), settings)
                .await?
                .ok_or_else(|| user_error("Hangar's search is not there.", StatusCode::BAD_GATEWAY))?;

            Ok::<_, anyhow::Error>(Found {
                items: raw
                    .result
                    .iter()
                    .filter(|project| plain_id(&project.namespace.slug))
                    .map(card)
                    .collect(),
                page: search.page,
                pages: pages(raw.pagination.count, PAGE_SIZE),
                total: Some(raw.pagination.count),
            })
        })
        .await
}

async fn project(state: &State, settings: &McSettings, slug: &str) -> Result<RawProject, anyhow::Error> {
    if !plain_id(slug) {
        return Err(not_found("Hangar has no such plugin."));
    }

    state
        .cache
        .cached(&cache_key(Source::Hangar, &format!("project::{}", slug.to_lowercase())), PROJECT_TTL, || async move {
            Ok::<_, anyhow::Error>( // cache "none" like a real answer. the cache drops errors so otherwise we'd hit hangar every single time
                fetch::<RawProject>(&ASK, http().get(format!("{API}/projects/{slug}")), settings)
                    .await?
                    .filter(|project| plain_id(&project.namespace.slug)),
            )
        })
        .await?
        .ok_or_else(|| not_found("Hangar has no such plugin."))
}

pub async fn page(state: &State, settings: &McSettings, slug: &str) -> Result<Page, anyhow::Error> {
    let raw = project(state, settings, slug).await?;

    let mut loaders = Vec::new();
    let mut minecraft: Vec<String> = Vec::new();
    for (name, versions) in &raw.supported_platforms {
        loaders.push(name.to_ascii_lowercase());
        if name == "PAPER" {
            minecraft = versions.iter().filter(|version| is_minecraft_version(version)).cloned().collect();
        }
    }
    loaders.sort();
    newest_first(&mut minecraft);
    minecraft.truncate(60);

    let links = raw
        .settings
        .links
        .iter()
        .flat_map(|group| group.links.iter())
        .filter_map(|link| {
            Some(Link {
                name: Some(short(&link.name, 40)).filter(|name| !name.is_empty())?,
                url: https_opt(&link.url)?,
            })
        })
        .take(8)
        .collect();

    Ok(Page {
        card: card(&raw),
        body: Body::new("markdown", raw.main_page_content.as_deref().unwrap_or_default()),
        links,
        license: raw
            .settings
            .license
            .as_ref()
            .and_then(|license| license.name.clone().or_else(|| license.kind.clone()))
            .map(|license| short(&license, 80))
            .filter(|license| !license.is_empty() && license != "Unspecified"),
        loaders,
        minecraft,
    })
}

fn channel(name: &str) -> Channel {
    let lower = name.to_ascii_lowercase();

    if lower == "release" {
        Channel::Release
    } else if lower.contains("beta") || lower == "rc" || lower.contains("candidate") || lower.contains("pre") {
        Channel::Beta
    } else {
        Channel::Alpha // snapshots, dev builds, whatever else an author calls a channel
    }
}

impl RawVersion {
    fn download(&self, name: &str) -> Option<Download> {
        let download = self.downloads.get(name)?;
        let info = download.file_info.as_ref()?;

        Some(Download {
            url: download_address(download.download_url.as_deref()?, FILES)?,
            check: Check::Sha256(hex(&info.sha256_hash, 64)?),
        })
    }

    fn version(&self, platform: &Platform, name: &str, slug: &str) -> Version {
        let download = self.downloads.get(name);
        let info = download.and_then(|download| download.file_info.as_ref());
        let file = info.and_then(|info| jar_name(&info.name));
        let elsewhere = download
            .and_then(|download| download.external_url.as_deref())
            .and_then(https);

        let mut minecraft: Vec<String> = self
            .platform_dependencies
            .get(name)
            .map(|versions| versions.iter().filter(|version| is_minecraft_version(version)).cloned().collect())
            .unwrap_or_default();
        newest_first(&mut minecraft);
        let made_for_platform = download.is_some();
        let fits = made_for_platform
            && (name != "PAPER"
                || platform
                    .minecraft
                    .as_ref()
                    .is_none_or(|version| minecraft.is_empty() || minecraft.contains(version)));
        minecraft.truncate(40);

        let unavailable = if !made_for_platform {
            "This version is not for what the server runs."
        } else if elsewhere.is_some() && info.is_none() {
            "This version is not hosted on Hangar: its author only links to a download elsewhere."
        } else if file.is_none() || self.download(name).is_none() {
            "This version has no jar file on Hangar."
        } else {
            ""
        };

        Version {
            id: self.name.clone(),
            name: short(&self.name, 80),
            channel: channel(&self.channel.name),
            minecraft,
            loaders: self.downloads.keys().map(|name| name.to_ascii_lowercase()).collect(),
            published: self.created_at.as_deref().map(|date| short(date, 40)),
            downloads: Some(self.stats.total_downloads),
            size: info.map(|info| info.size_bytes).filter(|size| *size > 0),
            file: file.unwrap_or_default(),
            fits,
            unavailable: unavailable.into(),
            manual: (!unavailable.is_empty())
                .then(|| elsewhere.or_else(|| plain_id(slug).then(|| format!("https://hangar.papermc.io/project/{slug}"))))
                .flatten(),
            side: Side::Server,
        }
    }
}

async fn raw_versions(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    slug: &str,
    fitting: bool,
) -> Result<Vec<RawVersion>, anyhow::Error> {
    let (name, _) = needs_platform(platform)?;
    if !plain_id(slug) {
        return Err(not_found("Hangar has no such plugin."));
    }
    let minecraft = platform
        .minecraft
        .as_deref()
        .filter(|version| fitting && name == "PAPER" && is_minecraft_version(version));
    let key = cache_key(
        Source::Hangar,
        &format!("versions::{}::{name}::{}", slug.to_lowercase(), minecraft.unwrap_or("any")),
    );

    state
        .cache
        .cached(&key, PROJECT_TTL, || async move {
            let mut versions = Vec::new();
            let mut offset = 0;
            while offset < MAX_VERSIONS {
                let mut query = vec![
                    ("limit", VERSIONS_PER_QUESTION.to_string()),
                    ("offset", offset.to_string()),
                    ("platform", name.to_string()),
                ];
                if let Some(version) = minecraft {
                    query.push(("platformVersion", version.to_string()));
                }
                let Some(answer) = fetch::<RawList<RawVersion>>(
                    &ASK,
                    http().get(format!("{API}/projects/{slug}/versions")).query(&query),
                    settings,
                )
                .await?
                else {
                    break;
                };
                let got = answer.result.len() as u64;
                versions.extend(answer.result.into_iter().filter(|version| version_id(&version.name)));
                offset += VERSIONS_PER_QUESTION;
                if got < VERSIONS_PER_QUESTION || offset >= answer.pagination.count {
                    break;
                }
            }

            Ok::<_, anyhow::Error>(versions)
        })
        .await
}

pub async fn versions(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    slug: &str,
    fitting: bool,
) -> Result<Vec<Version>, anyhow::Error> {
    let (name, _) = needs_platform(platform)?;
    let raw = project(state, settings, slug).await?;

    Ok(raw_versions(state, settings, platform, &raw.namespace.slug, fitting)
        .await?
        .iter()
        .map(|version| version.version(platform, name, &raw.namespace.slug))
        .filter(|version| !fitting || version.fits)
        .collect())
}

async fn one_version(state: &State, settings: &McSettings, slug: &str, wanted: &str) -> Result<RawVersion, anyhow::Error> {
    if !version_id(wanted) {
        return Err(not_found("Hangar has no such version."));
    }
    let key = cache_key(Source::Hangar, &format!("version::{}::{wanted}", slug.to_lowercase()));

    state
        .cache
        .cached(&key, PROJECT_TTL, || async move {
            fetch::<RawVersion>(
                &ASK,
                http().get(format!("{API}/projects/{slug}/versions/{}", urlencoding::encode(wanted))),
                settings,
            )
            .await?
            .filter(|version| version.name == wanted)
            .ok_or_else(|| not_found("Hangar has no such version."))
        })
        .await
}

pub async fn resolve(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    slug: &str,
    wanted: Option<&str>,
) -> Result<Resolved, anyhow::Error> {
    let (name, _) = needs_platform(platform)?;
    let raw = project(state, settings, slug).await?;
    let slug = raw.namespace.slug.as_str();

    let chosen = match wanted {
        Some(wanted) => one_version(state, settings, slug, wanted).await?,
        None => {
            let fitting = raw_versions(state, settings, platform, slug, true).await?;
            let listed: Vec<Version> = fitting.iter().map(|version| version.version(platform, name, slug)).collect();
            let best = super::best(&listed)
                .filter(|version| version.fits)
                .map(|version| version.id.clone())
                .ok_or_else(|| {
                    user_error(
                        format!("{} has no version for what this server runs.", short(&raw.name, 80)),
                        StatusCode::NOT_FOUND,
                    )
                })?;

            fitting
                .into_iter()
                .find(|version| version.name == best)
                .ok_or_else(|| not_found("Hangar has no such version."))?
        }
    };

    let version = chosen.version(platform, name, slug);
    let mut needs = Vec::new();
    let mut needs_elsewhere = Vec::new();
    for dependency in chosen
        .plugin_dependencies
        .get(name)
        .into_iter()
        .flatten()
        .filter(|dependency| dependency.required)
        .take(40)
    {
        if dependency.external_url.is_none() && plain_id(&dependency.name) { // hangar deps go by slug, external ones only have a link
            needs.push(Need {
                source: Source::Hangar,
                project: dependency.name.clone(),
                version: None,
            });
        } else if !dependency.name.is_empty() {
            needs_elsewhere.push(short(&dependency.name, 60));
        }
    }

    Ok(Resolved {
        download: chosen.download(name).filter(|_| version.unavailable.is_empty()),
        card: card(&raw),
        version,
        needs,
        needs_elsewhere,
        clashes: Vec::new(),
    })
}

pub async fn card_of(state: &State, settings: &McSettings, slug: &str) -> Option<Card> { // for installed files we only know by slug
    project(state, settings, slug).await.ok().map(|raw| card(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(software: &str, minecraft: Option<&str>) -> Platform {
        let (mods, plugins, proxy) = super::super::platform::loads(software, minecraft);

        Platform {
            software: Some(software.into()),
            minecraft: minecraft.map(str::to_string),
            mods,
            plugins,
            proxy,
            ..Default::default()
        }
    }

    #[test]
    fn platforms() {
        assert_eq!(platform_of(&server("paper", Some("1.21.1"))), Some(("PAPER", false)));
        assert_eq!(platform_of(&server("purpur", Some("1.21.1"))), Some(("PAPER", false)));
        assert_eq!(platform_of(&server("youer", Some("1.21.1"))), Some(("PAPER", false)));
        assert_eq!(platform_of(&server("folia", Some("1.21.1"))), Some(("PAPER", true)));
        assert_eq!(platform_of(&server("velocity", None)), Some(("VELOCITY", false)));
        assert_eq!(platform_of(&server("waterfall", None)), Some(("WATERFALL", false)));
        // paper plugins aren't promised to work on plain spigot/bungee
        assert_eq!(platform_of(&server("spigot", Some("1.21.1"))), None);
        assert_eq!(platform_of(&server("bungeecord", None)), None);
        assert_eq!(platform_of(&server("fabric", Some("1.21.1"))), None);
    }

    const VERSION: &str = r#"{"createdAt":"2026-12-07T09:24:55Z","name":"5.12.4-SNAPSHOT+1147","stats":{"totalDownloads":7},
        "channel":{"name":"Snapshot"},
        "downloads":{"PAPER":{"fileInfo":{"name":"ViaVersion-5.12.4-SNAPSHOT.jar","sizeBytes":6487275,
            "sha256Hash":"ae516eeb581df0f3f37408a23abc015bc8e9f7f526ebab6e90967f37cae56fd3"},"externalUrl":null,
            "downloadUrl":"https://hangarcdn.papermc.io/plugins/ViaVersion/ViaVersion/versions/5.12.4-SNAPSHOT%2B1147/PAPER/ViaVersion-5.12.4-SNAPSHOT.jar"}},
        "pluginDependencies":{"PAPER":[{"name":"ViaBackwards","required":false,"externalUrl":null},
            {"name":"Needed","required":true,"externalUrl":null},
            {"name":"FromElsewhere","required":true,"externalUrl":"https://example.com/x"}]},
        "platformDependencies":{"PAPER":["1.20.1","1.21.1","1.21.4"]}}"#;

    #[test]
    fn a_hosted_version() {
        let raw: RawVersion = serde_json::from_str(VERSION).unwrap();
        let version = raw.version(&server("paper", Some("1.21.1")), "PAPER", "ViaVersion");

        assert_eq!(version.id, "5.12.4-SNAPSHOT+1147");
        assert_eq!(version.file, "ViaVersion-5.12.4-SNAPSHOT.jar");
        assert_eq!(version.channel, Channel::Alpha);
        assert!(version.fits);
        assert_eq!(version.unavailable, "");
        assert_eq!(version.minecraft.first().map(String::as_str), Some("1.21.4"));
        assert!(matches!(raw.download("PAPER").unwrap().check, Check::Sha256(sum) if sum.len() == 64));

        // not for an mc version it doesn't list, not for a platform it has no file for
        assert!(!raw.version(&server("paper", Some("1.19.4")), "PAPER", "ViaVersion").fits);
        let on_velocity = raw.version(&server("velocity", None), "VELOCITY", "ViaVersion");
        assert!(!on_velocity.fits);
        assert_ne!(on_velocity.unavailable, "");
        assert!(raw.download("VELOCITY").is_none());
    }

    #[test]
    fn a_version_hosted_elsewhere_is_not_installed() {
        let raw: RawVersion = serde_json::from_str(
            r#"{"name":"1.0","channel":{"name":"Release"},
                "downloads":{"PAPER":{"fileInfo":null,"externalUrl":"https://github.com/someone/plugin/releases","downloadUrl":null}},
                "platformDependencies":{"PAPER":["1.21.1"]}}"#,
        )
        .unwrap();
        let version = raw.version(&server("paper", Some("1.21.1")), "PAPER", "plugin");

        assert!(version.unavailable.contains("not hosted on Hangar"));
        assert_eq!(version.manual.as_deref(), Some("https://github.com/someone/plugin/releases"));
        assert!(raw.download("PAPER").is_none());
        assert_eq!(version.channel, Channel::Release);
    }

    #[test]
    fn files_from_elsewhere_are_not_downloads() {
        let mut raw: RawVersion = serde_json::from_str(VERSION).unwrap();
        raw.downloads.get_mut("PAPER").unwrap().download_url = Some("https://evil.example/ViaVersion.jar".into());
        assert!(raw.download("PAPER").is_none());
        assert_ne!(raw.version(&server("paper", Some("1.21.1")), "PAPER", "ViaVersion").unavailable, "");
    }

    #[test]
    fn channels() {
        assert_eq!(channel("Release"), Channel::Release);
        assert_eq!(channel("Beta"), Channel::Beta);
        assert_eq!(channel("Pre-release"), Channel::Beta);
        assert_eq!(channel("Resource"), Channel::Alpha);
        assert_eq!(channel("Snapshot"), Channel::Alpha);
        assert_eq!(channel("dev"), Channel::Alpha);
    }
}
