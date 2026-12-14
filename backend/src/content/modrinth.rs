// no key needed. modrinth knows files by sha1, labels every project client/server, and publishes a sha512 per file. we only download from cdn.modrinth.com

use super::{
    Card, Check, Choice, Download, Found, Kind, Need, PAGE_SIZE, Page, Platform, Resolved, Search, Side, Source,
    Version, cache_key, digest, download_address, hex, jar_name,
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

const API: &str = "https://api.modrinth.com/v2";
const ASK: Ask = Ask::new("Modrinth", 24 * 1024 * 1024);
const FILES: &[&str] = &["cdn.modrinth.com"];
const SEARCH_TTL: u64 = 5 * 60;
const PROJECT_TTL: u64 = 10 * 60;
const LOOKUP_TTL: u64 = 5 * 60;
const TAG_TTL: u64 = 6 * 60 * 60;
const MAX_VERSIONS: usize = 400; // newest 400

pub const MOD_LOADERS: &[&str] = &["fabric", "quilt", "forge", "neoforge", "legacy-fabric"];
pub const PLUGIN_LOADERS: &[&str] = &[
    "paper",
    "purpur",
    "folia",
    "spigot",
    "bukkit",
    "sponge",
    "velocity",
    "bungeecord",
    "waterfall",
];

fn loaders_of(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Mods => MOD_LOADERS,
        Kind::Plugins => PLUGIN_LOADERS,
    }
}

#[derive(Deserialize)]
struct RawSearch {
    #[serde(default)]
    hits: Vec<RawHit>,
    #[serde(default)]
    total_hits: u64,
}

#[derive(Deserialize)]
struct RawHit {
    project_id: String,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default, deserialize_with = "nullable")]
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default, deserialize_with = "nullable")]
    author: String,
    #[serde(default, deserialize_with = "nullable")]
    categories: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    date_modified: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    client_side: String,
    #[serde(default, deserialize_with = "nullable")]
    server_side: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct RawProject {
    pub id: String,
    #[serde(default, deserialize_with = "nullable")]
    pub slug: String,
    #[serde(default, deserialize_with = "nullable")]
    pub title: String,
    #[serde(default, deserialize_with = "nullable")]
    pub description: String,
    #[serde(default, deserialize_with = "nullable")]
    body: String,
    #[serde(default, deserialize_with = "nullable")]
    categories: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    loaders: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    game_versions: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    updated: Option<String>,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    discord_url: Option<String>,
    #[serde(default)]
    license: Option<RawLicense>,
    #[serde(default, deserialize_with = "nullable")]
    pub client_side: String,
    #[serde(default, deserialize_with = "nullable")]
    pub server_side: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawLicense {
    #[serde(default, deserialize_with = "nullable")]
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct RawVersion {
    pub id: String,
    #[serde(default, deserialize_with = "nullable")]
    pub project_id: String,
    #[serde(default, deserialize_with = "nullable")]
    pub version_number: String,
    #[serde(default, deserialize_with = "nullable")]
    version_type: String,
    #[serde(default, deserialize_with = "nullable")]
    pub game_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub date_published: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default, deserialize_with = "nullable")]
    files: Vec<RawFile>,
    #[serde(default, deserialize_with = "nullable")]
    pub dependencies: Vec<RawDependency>,
    #[serde(default)]
    pub environment: Option<String>, // modrinth's own side label, e.g. client_only
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawFile {
    #[serde(default, deserialize_with = "nullable")]
    url: String,
    #[serde(default, deserialize_with = "nullable")]
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: RawHashes,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawHashes {
    #[serde(default, deserialize_with = "nullable")]
    sha512: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct RawDependency {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub dependency_type: String,
}

pub fn side_of(client: &str, server: &str) -> Side { // from the client/server labels every modrinth project has
    match (client, server) {
        (_, "unsupported") => Side::Client,
        ("unsupported", "required" | "optional") => Side::Server,
        ("required" | "optional", "required" | "optional") => Side::Both,
        _ => Side::Unknown,
    }
}

pub fn side_of_file(environment: Option<&str>) -> Side { // same thing but from a single file's label
    match environment {
        Some("client_only" | "singleplayer_only") => Side::Client,
        Some("server_only" | "dedicated_server_only" | "server_only_client_optional") => Side::Server,
        Some(
            "client_and_server"
            | "client_or_server"
            | "client_or_server_prefers_both"
            | "client_only_server_optional",
        ) => Side::Both,
        _ => Side::Unknown,
    }
}

impl RawVersion {
    fn jar(&self) -> Option<&RawFile> { // can have others too (sources, signatures)
        let is_jar = |file: &&RawFile| file.filename.to_ascii_lowercase().ends_with(".jar");

        self.files
            .iter()
            .find(|file| file.primary && is_jar(file))
            .or_else(|| self.files.iter().find(is_jar))
    }

    pub fn file_name(&self) -> Option<String> {
        self.jar().and_then(|file| jar_name(&file.filename))
    }

    fn minecraft(&self) -> Vec<String> {
        let mut versions: Vec<String> = self
            .game_versions
            .iter()
            .filter(|version| is_minecraft_version(version))
            .cloned()
            .collect();
        newest_first(&mut versions);
        versions.truncate(40);

        versions
    }

    pub fn channel(&self) -> Channel {
        match self.version_type.as_str() {
            "alpha" => Channel::Alpha,
            "beta" => Channel::Beta,
            _ => Channel::Release,
        }
    }

    pub fn download(&self) -> Option<Download> {
        let file = self.jar()?;

        Some(Download {
            url: download_address(&file.url, FILES)?,
            check: Check::Sha512(hex(&file.hashes.sha512, 128)?),
        })
    }

    pub fn version(&self, kind: Kind, platform: &Platform, slug: &str) -> Version {
        let known = loaders_of(kind);
        let loaders: Vec<String> = self
            .loaders
            .iter()
            .filter(|loader| known.contains(&loader.as_str()))
            .cloned()
            .collect();
        let file = self.file_name();
        let downloadable = file.is_some() && self.download().is_some();

        Version {
            id: self.id.clone(),
            name: short(&self.version_number, 80),
            channel: self.channel(),
            fits: platform.fits(kind.loaders(platform), &loaders, &self.game_versions) && !loaders.is_empty(), // judged by every version it lists, snapshots included
            minecraft: self.minecraft(),
            loaders,
            published: self.date_published.as_deref().map(|date| short(date, 40)),
            downloads: Some(self.downloads),
            size: self.jar().map(|file| file.size).filter(|size| *size > 0),
            file: file.unwrap_or_default(),
            unavailable: if downloadable {
                String::new()
            } else {
                "This version has no jar file.".into()
            },
            manual: (!downloadable && plain_id(slug))
                .then(|| format!("https://modrinth.com/project/{slug}/version/{}", self.id)),
            side: side_of_file(self.environment.as_deref()),
        }
    }
}

pub async fn search(state: &State, settings: &McSettings, kind: Kind, search: &Search) -> Result<Found, anyhow::Error> {
    let key = cache_key(Source::Modrinth, &format!("search::{}::{}", kind.folder(), search.cache_key()));

    state
        .cache
        .cached(&key, SEARCH_TTL, || async move {
            let known = loaders_of(kind);
            let mut facets = vec![vec![format!("project_type:{}", kind.one())]];
            let loaders: Vec<String> = search
                .loaders
                .iter()
                .filter(|loader| known.contains(&loader.as_str()))
                .map(|loader| format!("categories:{loader}"))
                .collect();
            if !loaders.is_empty() {
                facets.push(loaders);
            }
            if let Some(version) = search.minecraft.as_deref().filter(|version| is_minecraft_version(version)) {
                facets.push(vec![format!("versions:{version}")]);
            }
            if let Some(category) = search.category.as_deref().filter(|category| plain_id(category)) {
                facets.push(vec![format!("categories:{category}")]);
            }
            if !search.client_too {
                facets.push(vec!["server_side!=unsupported".into()]);
            }
            let index = match search.sort.as_deref() {
                Some(sort @ ("relevance" | "downloads" | "follows" | "newest" | "updated")) => sort,
                _ if search.words.is_empty() => "downloads", // no search words, sort by downloads
                _ => "relevance",
            };

            let raw: RawSearch = fetch(
                &ASK,
                http().get(format!("{API}/search")).query(&[
                    ("query", search.words.as_str()),
                    ("facets", serde_json::to_string(&facets)?.as_str()),
                    ("index", index),
                    ("offset", (search.page.saturating_sub(1) * PAGE_SIZE).to_string().as_str()),
                    ("limit", PAGE_SIZE.to_string().as_str()),
                ]),
                settings,
            )
            .await?
            .ok_or_else(|| user_error("Modrinth's search is not there.", StatusCode::BAD_GATEWAY))?;

            let items = raw
                .hits
                .into_iter()
                .filter(|hit| plain_id(&hit.project_id))
                .map(|hit| Card {
                    source: Source::Modrinth,
                    name: short(&hit.title, 120),
                    summary: short(&hit.description, 300),
                    icon: https_opt(&hit.icon_url),
                    author: Some(short(&hit.author, 60)).filter(|author| !author.is_empty()),
                    downloads: Some(hit.downloads),
                    updated: hit.date_modified.as_deref().map(|date| short(date, 40)),
                    categories: tags(&hit.categories),
                    side: side_of(&hit.client_side, &hit.server_side),
                    website: website(&hit.slug, &hit.project_id),
                    blocked: None,
                    id: hit.project_id,
                })
                .collect();

            Ok::<_, anyhow::Error>(Found {
                items,
                page: search.page,
                pages: pages(raw.total_hits, PAGE_SIZE),
                total: Some(raw.total_hits),
            })
        })
        .await
}

fn tags(categories: &[String]) -> Vec<String> { // minus the loader names modrinth mixes in
    categories
        .iter()
        .filter(|name| !MOD_LOADERS.contains(&name.as_str()) && !PLUGIN_LOADERS.contains(&name.as_str()))
        .filter(|name| !matches!(name.as_str(), "datapack" | "minecraft" | "liteloader" | "modloader" | "rift"))
        .take(4)
        .map(|name| short(name, 30))
        .collect()
}

fn website(slug: &str, id: &str) -> Option<String> {
    let name = if plain_id(slug) { slug } else { id };

    plain_id(name).then(|| format!("https://modrinth.com/project/{name}"))
}

#[derive(Deserialize)]
struct RawCategory {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    project_type: String,
    #[serde(default, deserialize_with = "nullable")]
    header: String,
}

fn title(name: &str) -> String {
    let mut text = name.replace('-', " ");
    if let Some(first) = text.get_mut(0..1) {
        first.make_ascii_uppercase();
    }

    text
}

pub async fn categories(state: &State, settings: &McSettings) -> Result<Vec<Choice>, anyhow::Error> { // plugins use the same ones as mods
    state
        .cache
        .cached(&cache_key(Source::Modrinth, "categories"), TAG_TTL, || async move {
            let raw: Vec<RawCategory> = fetch(&ASK, http().get(format!("{API}/tag/category")), settings)
                .await?
                .unwrap_or_default();

            Ok::<_, anyhow::Error>(
                raw.into_iter()
                    .filter(|category| category.project_type == "mod" && category.header == "categories")
                    .filter(|category| plain_id(&category.name) && category.name != "cursed")
                    .take(40)
                    .map(|category| Choice {
                        name: title(&category.name),
                        id: category.name,
                    })
                    .collect(),
            )
        })
        .await
}

async fn project(state: &State, settings: &McSettings, id: &str) -> Result<RawProject, anyhow::Error> {
    if !plain_id(id) {
        return Err(not_found("Modrinth has no such project."));
    }

    state
        .cache
        .cached(&cache_key(Source::Modrinth, &format!("project::{id}")), PROJECT_TTL, || async move {
            Ok::<_, anyhow::Error>( // cache "none" too (see hangar::project)
                fetch::<RawProject>(&ASK, http().get(format!("{API}/project/{id}")), settings)
                    .await?
                    .filter(|project| plain_id(&project.id)),
            )
        })
        .await?
        .ok_or_else(|| not_found("Modrinth has no such project."))
}

fn card(raw: &RawProject) -> Card {
    Card {
        source: Source::Modrinth,
        id: raw.id.clone(),
        name: short(&raw.title, 120),
        summary: short(&raw.description, 300),
        icon: https_opt(&raw.icon_url),
        author: None,
        downloads: Some(raw.downloads),
        updated: raw.updated.as_deref().map(|date| short(date, 40)),
        categories: tags(&raw.categories),
        side: side_of(&raw.client_side, &raw.server_side),
        website: website(&raw.slug, &raw.id),
        blocked: None,
    }
}

pub async fn page(state: &State, settings: &McSettings, kind: Kind, id: &str) -> Result<Page, anyhow::Error> {
    let raw = project(state, settings, id).await?;
    let known = loaders_of(kind);

    let mut minecraft: Vec<String> = raw
        .game_versions
        .iter()
        .filter(|version| is_minecraft_version(version))
        .cloned()
        .collect();
    newest_first(&mut minecraft);
    minecraft.truncate(60);

    let links = [
        ("Issues", &raw.issues_url),
        ("Source", &raw.source_url),
        ("Wiki", &raw.wiki_url),
        ("Discord", &raw.discord_url),
    ]
    .into_iter()
    .filter_map(|(name, url)| {
        Some(Link {
            name: name.into(),
            url: https_opt(url)?,
        })
    })
    .collect();

    Ok(Page {
        card: card(&raw),
        body: Body::new("markdown", &raw.body),
        links,
        license: raw
            .license
            .as_ref()
            .map(|license| license_name(&license.id, &license.name))
            .filter(|license| !license.is_empty()),
        loaders: raw
            .loaders
            .iter()
            .filter(|loader| known.contains(&loader.as_str()))
            .cloned()
            .collect(),
        minecraft,
    })
}

async fn raw_versions( // newest first. with fitting, modrinth only sends ones for the server's loader + mc version
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    id: &str,
    fitting: bool,
) -> Result<Vec<RawVersion>, anyhow::Error> {
    if !plain_id(id) {
        return Err(not_found("Modrinth has no such project."));
    }

    let loaders = kind.loaders(platform);
    let minecraft = platform.minecraft.as_deref().filter(|_| !platform.proxy);
    let mut query = vec![("include_changelog", "false".to_string())];
    if fitting && !loaders.is_empty() {
        query.push(("loaders", serde_json::to_string(loaders)?));
    }
    if fitting && let Some(version) = minecraft {
        query.push(("game_versions", serde_json::to_string(&[version])?));
    }
    let key = cache_key(
        Source::Modrinth,
        &format!("versions::{id}::{}", digest(&query.iter().map(|(_, value)| value.clone()).collect::<Vec<_>>())),
    );

    state
        .cache
        .cached(&key, PROJECT_TTL, || async move {
            let mut versions: Vec<RawVersion> =
                fetch(&ASK, http().get(format!("{API}/project/{id}/version")).query(&query), settings)
                    .await?
                    .ok_or_else(|| not_found("Modrinth has no such project."))?;
            versions.retain(|version| super::version_id(&version.id));
            versions.truncate(MAX_VERSIONS);

            Ok::<_, anyhow::Error>(versions)
        })
        .await
}

pub async fn versions(
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    id: &str,
    fitting: bool,
) -> Result<Vec<Version>, anyhow::Error> {
    let raw = project(state, settings, id).await?;

    Ok(raw_versions(state, settings, kind, platform, id, fitting)
        .await?
        .iter()
        .map(|version| version.version(kind, platform, &raw.slug))
        .collect())
}

async fn one_version(state: &State, settings: &McSettings, id: &str) -> Result<RawVersion, anyhow::Error> {
    if !super::version_id(id) || !plain_id(id) {
        return Err(not_found("Modrinth has no such version."));
    }

    state
        .cache
        .cached(&cache_key(Source::Modrinth, &format!("version::{id}")), PROJECT_TTL, || async move {
            fetch::<RawVersion>(&ASK, http().get(format!("{API}/version/{id}")), settings)
                .await?
                .ok_or_else(|| not_found("Modrinth has no such version."))
        })
        .await
}

fn license_name(id: &str, name: &str) -> String { // modrinth names the well known ones and only gives an id ("LicenseRef-All-Rights-Reserved") for the rest
    if !name.trim().is_empty() {
        return short(name.trim(), 80);
    }

    let id = id.trim();
    match id.strip_prefix("LicenseRef-") {
        Some(rest) => short(&rest.replace('-', " "), 80),
        None => short(id, 80),
    }
}

pub async fn resolve(
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    id: &str,
    version: Option<&str>,
) -> Result<Resolved, anyhow::Error> {
    let raw = project(state, settings, id).await?;

    let chosen = match version {
        Some(version) => {
            let chosen = one_version(state, settings, version).await?;
            if chosen.project_id != raw.id { // only counts under the project it was asked for
                return Err(not_found("That version belongs to another project."));
            }
            chosen
        }
        None => {
            let fitting = raw_versions(state, settings, kind, platform, &raw.id, true).await?;
            let listed: Vec<Version> = fitting
                .iter()
                .map(|version| version.version(kind, platform, &raw.slug))
                .collect();
            let best = super::best(&listed)
                .filter(|version| version.fits)
                .map(|version| version.id.clone())
                .ok_or_else(|| {
                    user_error(
                        format!("{} has no version for what this server runs.", short(&raw.title, 80)),
                        StatusCode::NOT_FOUND,
                    )
                })?;

            fitting
                .into_iter()
                .find(|version| version.id == best)
                .ok_or_else(|| not_found("Modrinth has no such version."))?
        }
    };

    let mut needs = Vec::new();
    let mut clashes = Vec::new();
    for dependency in chosen.dependencies.iter().take(60) {
        let pinned = dependency
            .version_id
            .clone()
            .filter(|version| plain_id(version));
        let project = match (&dependency.project_id, &pinned) { // some authors only name a version, so look up its project
            (Some(project), _) if plain_id(project) => Some(project.clone()),
            (None, Some(version)) => one_version(state, settings, version)
                .await
                .ok()
                .map(|version| version.project_id)
                .filter(|project| plain_id(project)),
            _ => None,
        };
        let Some(project) = project else { continue };

        match dependency.dependency_type.as_str() {
            "required" => needs.push(Need {
                source: Source::Modrinth,
                project,
                version: pinned,
            }),
            "incompatible" => clashes.push(project),
            _ => {}
        }
    }

    Ok(Resolved {
        version: chosen.version(kind, platform, &raw.slug),
        download: chosen.download().filter(|_| chosen.file_name().is_some()),
        card: card(&raw),
        needs,
        needs_elsewhere: Vec::new(),
        clashes,
    })
}

pub async fn by_sha1( // by sha1
    state: &State,
    settings: &McSettings,
    sha1: &[String],
) -> Result<HashMap<String, RawVersion>, anyhow::Error> {
    lookup(state, settings, "version_files", sha1, serde_json::json!({})).await
}

pub async fn newest_for( // newest version per file for loaders + minecraft, in the channels from types (release/beta/alpha). a file already on that version comes back as itself
    state: &State,
    settings: &McSettings,
    sha1: &[String],
    loaders: &[String],
    minecraft: Option<&str>,
    types: &[&str],
) -> Result<HashMap<String, RawVersion>, anyhow::Error> {
    let mut filter = serde_json::json!({ "loaders": loaders, "version_types": types });
    if let Some(version) = minecraft {
        filter["game_versions"] = serde_json::json!([version]);
    }

    lookup(state, settings, "version_files/update", sha1, filter).await
}

async fn lookup(
    state: &State,
    settings: &McSettings,
    path: &str,
    sha1: &[String],
    filter: serde_json::Value,
) -> Result<HashMap<String, RawVersion>, anyhow::Error> {
    let mut found = HashMap::new();

    for portion in sha1.chunks(300) {
        let mut body = filter.clone();
        body["hashes"] = serde_json::json!(portion);
        body["algorithm"] = serde_json::json!("sha1");
        let key = cache_key(
            Source::Modrinth,
            &format!("{path}::{}", digest(&[body.to_string()])),
        );
        let body = &body;

        let answer: HashMap<String, RawVersion> = state
            .cache
            .cached(&key, LOOKUP_TTL, || async move {
                Ok::<_, anyhow::Error>(
                    fetch::<HashMap<String, RawVersion>>(&ASK, http().post(format!("{API}/{path}")).json(body), settings)
                        .await?
                        .unwrap_or_default(),
                )
            })
            .await?;
        found.extend(
            answer
                .into_iter()
                .filter(|(_, version)| plain_id(&version.project_id) && super::version_id(&version.id)),
        );
    }

    Ok(found)
}

pub async fn all_by_sha1(state: &State, settings: &McSettings, sha1: &str) -> Result<Vec<RawVersion>, anyhow::Error> { // some authors upload the same jar once per loader and the plain lookup only names one
    let Some(sha1) = hex(sha1, 40) else {
        return Ok(Vec::new());
    };
    let key = cache_key(Source::Modrinth, &format!("version_file::{sha1}"));
    let sha1 = &sha1;

    state
        .cache
        .cached(&key, LOOKUP_TTL, || async move {
            #[derive(Deserialize)]
            #[serde(untagged)]
            enum OneOrMany { // modrinth sends one version, or a list when there's several
                Many(Vec<RawVersion>),
                One(Box<RawVersion>),
            }

            Ok::<_, anyhow::Error>(
                match fetch::<OneOrMany>(
                    &ASK,
                    http()
                        .get(format!("{API}/version_file/{sha1}"))
                        .query(&[("algorithm", "sha1"), ("multiple", "true")]),
                    settings,
                )
                .await?
                {
                    Some(OneOrMany::Many(versions)) => versions,
                    Some(OneOrMany::One(version)) => vec![*version],
                    None => Vec::new(),
                },
            )
        })
        .await
}

pub async fn projects(
    state: &State,
    settings: &McSettings,
    ids: &[String],
) -> Result<HashMap<String, RawProject>, anyhow::Error> {
    let mut found = HashMap::new();
    let mut ids: Vec<String> = ids.iter().filter(|id| plain_id(id)).cloned().collect();
    ids.sort();
    ids.dedup();

    for portion in ids.chunks(200) {
        let key = cache_key(Source::Modrinth, &format!("projects::{}", digest(portion)));

        let answer: Vec<RawProject> = state
            .cache
            .cached(&key, PROJECT_TTL, || async move {
                Ok::<_, anyhow::Error>(
                    fetch::<Vec<RawProject>>(
                        &ASK,
                        http()
                            .get(format!("{API}/projects"))
                            .query(&[("ids", serde_json::to_string(portion)?)]),
                        settings,
                    )
                    .await?
                    .unwrap_or_default()
                    .into_iter()
                    .map(|mut project| { // don't need the long description in a list and it's most of the size
                        project.body = String::new();
                        project
                    })
                    .collect(),
                )
            })
            .await?;
        found.extend(answer.into_iter().map(|project| (project.id.clone(), project)));
    }

    Ok(found)
}

pub fn icon(project: &RawProject) -> Option<String> { // validated
    project.icon_url.as_deref().and_then(https)
}

pub fn project_website(project: &RawProject) -> Option<String> {
    website(&project.slug, &project.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides() {
        assert_eq!(side_of("required", "unsupported"), Side::Client);
        assert_eq!(side_of("optional", "unsupported"), Side::Client);
        assert_eq!(side_of("unsupported", "required"), Side::Server);
        assert_eq!(side_of("required", "required"), Side::Both);
        assert_eq!(side_of("optional", "optional"), Side::Both);
        assert_eq!(side_of("unknown", "unknown"), Side::Unknown);
        assert_eq!(side_of("", ""), Side::Unknown);

        assert_eq!(side_of_file(Some("client_only")), Side::Client);
        assert_eq!(side_of_file(Some("singleplayer_only")), Side::Client);
        assert_eq!(side_of_file(Some("server_only")), Side::Server);
        assert_eq!(side_of_file(Some("client_or_server_prefers_both")), Side::Both);
        assert_eq!(side_of_file(Some("client_only_server_optional")), Side::Both);
        assert_eq!(side_of_file(Some("unknown")), Side::Unknown);
        assert_eq!(side_of_file(None), Side::Unknown);
    }

    fn fabric_server() -> Platform {
        let (mods, plugins, proxy) = super::super::platform::loads("fabric", Some("1.21.1"));

        Platform {
            software: Some("fabric".into()),
            minecraft: Some("1.21.1".into()),
            mods,
            plugins,
            proxy,
            ..Default::default()
        }
    }

    #[test]
    fn versions_are_read_and_checked() {
        let raw: RawVersion = serde_json::from_str(
            r#"{"id":"xAFIszFy","project_id":"P7dR8mSH","version_number":"0.116.19+1.21.1","version_type":"release",
                "loaders":["fabric"],"game_versions":["1.21.1"],"date_published":"2026-01-01T00:00:00Z","downloads":5,
                "environment":"client_or_server_prefers_both",
                "dependencies":[{"project_id":"abc","version_id":null,"dependency_type":"required"}],
                "files":[
                  {"url":"https://cdn.modrinth.com/data/P7dR8mSH/versions/xAFIszFy/fabric-api-sources.jar","filename":"fabric-api-sources.jar","primary":false,"size":1,
                   "hashes":{"sha1":"0000000000000000000000000000000000000000","sha512":"00"}},
                  {"url":"https://cdn.modrinth.com/data/P7dR8mSH/versions/xAFIszFy/fabric-api-0.116.19%2B1.21.1.jar","filename":"fabric-api-0.116.19+1.21.1.jar","primary":true,"size":2453994,
                   "hashes":{"sha1":"4f99f687dd94ef664b6c43f7ad038f1cf861e8cf","sha512":"f63299c1af20f56938b34cfdd800dceb867906cd02c4c9ff05181c5f2bf4b4511febe4e0ff47541ed22684db560974b4de93952c11cc5ea77165a7c614f26b82"}}]}"#,
        )
        .unwrap();

        let version = raw.version(Kind::Mods, &fabric_server(), "fabric-api");
        assert_eq!(version.file, "fabric-api-0.116.19+1.21.1.jar");
        assert!(version.fits);
        assert_eq!(version.unavailable, "");
        assert_eq!(version.side, Side::Both);
        let download = raw.download().unwrap();
        assert!(download.url.starts_with("https://cdn.modrinth.com/"));
        assert!(matches!(download.check, Check::Sha512(sum) if sum.len() == 128));

        // same version isn't for a forge server and isn't offered on the plugins page
        let mut forge = fabric_server();
        forge.mods = vec!["forge".into()];
        assert!(!raw.version(Kind::Mods, &forge, "fabric-api").fits);
        assert!(!raw.version(Kind::Plugins, &fabric_server(), "fabric-api").fits);
    }

    #[test]
    fn files_from_elsewhere_are_not_downloads() {
        for (url, sha512) in [
            ("https://example.com/a.jar", "ab".repeat(64)),
            ("http://cdn.modrinth.com/a.jar", "ab".repeat(64)),
            ("https://cdn.modrinth.com/a.jar", "short".to_string()),
        ] {
            let raw = RawVersion {
                id: "abc".into(),
                files: vec![RawFile {
                    url: url.into(),
                    filename: "a.jar".into(),
                    primary: true,
                    size: 1,
                    hashes: RawHashes { sha512 },
                }],
                ..Default::default()
            };
            assert!(raw.download().is_none(), "{url}");
            assert_ne!(raw.version(Kind::Mods, &fabric_server(), "x").unavailable, "");
        }
    }

    #[test]
    fn category_names() {
        assert_eq!(title("game-mechanics"), "Game mechanics");
        assert_eq!(tags(&["fabric".into(), "library".into(), "paper".into(), "utility".into()]), ["library", "utility"]);
    }

    #[test]
    fn licences() {
        assert_eq!(license_name("LGPL-3.0-only", "GNU Lesser General Public License v3.0 only"), "GNU Lesser General Public License v3.0 only");
        assert_eq!(license_name("LicenseRef-All-Rights-Reserved", ""), "All Rights Reserved");
        assert_eq!(license_name("MIT", " "), "MIT");
        assert_eq!(license_name("", ""), "");
    }
}
