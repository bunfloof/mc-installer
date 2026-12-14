use super::{
    Ask, Body, Card, Channel, Found, Link, Method, PAGE_SIZE, Page, Picture, Provider, Release, Releases, Resolved,
    Search, cache_key, fetch, http, https, https_opt, is_minecraft_version, newest_first, not_found, nullable,
    pages, plain_id, short,
};
use crate::{java::java_for_minecraft, mcjars::user_error, server_info::Origin, settings::McSettings};
use axum::http::StatusCode;
use serde::Deserialize;
use shared::State;

const API: &str = "https://api.modrinth.com/v2";
const ASK: Ask = Ask::new("Modrinth", 12 * 1024 * 1024);
const SEARCH_TTL: u64 = 5 * 60;
const PROJECT_TTL: u64 = 10 * 60;
const MAX_RELEASES: usize = 400; // newest first, some packs have hundreds
const RELEASES_PER_PAGE: u64 = 50;
const LOADERS: &[&str] = &["fabric", "forge", "neoforge", "quilt"];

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
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default, deserialize_with = "nullable")]
    author: String,
    #[serde(default, deserialize_with = "nullable")]
    categories: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    versions: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    featured_gallery: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    gallery: Vec<String>,
    #[serde(default)]
    date_modified: Option<String>,
}

#[derive(Deserialize)]
struct RawProject {
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default, deserialize_with = "nullable")]
    project_type: String,
    #[serde(default, deserialize_with = "nullable")]
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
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
    followers: u64,
    #[serde(default)]
    icon_url: Option<String>,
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
    gallery: Vec<RawPicture>,
}

#[derive(Deserialize)]
struct RawLicense {
    #[serde(default, deserialize_with = "nullable")]
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
}

#[derive(Deserialize)]
struct RawPicture {
    #[serde(default, deserialize_with = "nullable")]
    url: String,
    #[serde(default)]
    raw_url: Option<String>,
    #[serde(default)]
    featured: bool,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    ordering: i64,
}

#[derive(Deserialize)]
struct RawMember {
    #[serde(default, deserialize_with = "nullable")]
    role: String,
    #[serde(default)]
    user: Option<RawUser>,
}

#[derive(Deserialize)]
struct RawUser {
    #[serde(default, deserialize_with = "nullable")]
    username: String,
}

#[derive(Deserialize)]
struct RawVersion {
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    project_id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    version_number: String,
    #[serde(default, deserialize_with = "nullable")]
    version_type: String,
    #[serde(default, deserialize_with = "nullable")]
    game_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    loaders: Vec<String>,
    #[serde(default)]
    date_published: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default, deserialize_with = "nullable")]
    changelog: String,
    #[serde(default, deserialize_with = "nullable")]
    files: Vec<RawFile>,
}

#[derive(Deserialize)]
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

#[derive(Deserialize, Default)]
struct RawHashes {
    #[serde(default, deserialize_with = "nullable")]
    sha512: String,
}

impl RawVersion {
    fn pack_file(&self) -> Option<&RawFile> { // can have other files too (signatures etc)
        self.files
            .iter()
            .find(|file| file.primary && file.filename.ends_with(".mrpack"))
            .or_else(|| self.files.iter().find(|file| file.filename.ends_with(".mrpack")))
    }

    fn minecraft(&self) -> Vec<String> {
        let mut versions: Vec<String> = self
            .game_versions
            .iter()
            .filter(|version| is_minecraft_version(version))
            .take(12)
            .cloned()
            .collect();
        newest_first(&mut versions);

        versions
    }

    fn loaders(&self) -> Vec<String> {
        self.loaders
            .iter()
            .filter(|loader| LOADERS.contains(&loader.as_str()))
            .cloned()
            .collect()
    }

    fn release(&self) -> Release {
        let minecraft = self.minecraft();
        let file = self.pack_file();

        Release {
            id: self.id.clone(),
            name: short(if self.name.is_empty() { &self.version_number } else { &self.name }, 120),
            channel: match self.version_type.as_str() {
                "alpha" => Channel::Alpha,
                "beta" => Channel::Beta,
                _ => Channel::Release,
            },
            java: java_for_minecraft(minecraft.first().map(String::as_str).unwrap_or("")),
            minecraft,
            loaders: self.loaders(),
            loader_version: None,
            published: self.date_published.as_deref().map(|date| short(date, 40)),
            size: file.map(|file| file.size).filter(|size| *size > 0),
            downloads: Some(self.downloads),
            method: if file.is_some() { Method::ClientPack } else { Method::Unavailable },
            client_pack_possible: false,
            has_changelog: true,
            memory: None,
            note: file
                .is_none()
                .then(|| "This version has no Modrinth pack file (.mrpack).".to_string()),
        }
    }
}

fn split_categories(categories: &[String]) -> (Vec<String>, Vec<String>) {
    let loaders = categories
        .iter()
        .filter(|name| LOADERS.contains(&name.as_str()))
        .cloned()
        .collect();
    let tags = categories
        .iter()
        .filter(|name| !LOADERS.contains(&name.as_str()))
        .take(6)
        .map(|name| short(name, 30))
        .collect();

    (loaders, tags)
}

fn recent_versions(all: &[String]) -> Vec<String> {
    let mut versions: Vec<String> = all.iter().filter(|version| is_minecraft_version(version)).cloned().collect();
    newest_first(&mut versions);
    versions.truncate(40);

    versions
}

pub async fn search(state: &State, settings: &McSettings, search: &Search) -> Result<Found, anyhow::Error> {
    let key = cache_key(Provider::Modrinth, &format!("search::{}", search.cache_key()));

    state
        .cache
        .cached(&key, SEARCH_TTL, || async move {
            let mut facets = vec![vec!["project_type:modpack".to_string()]];
            if !search.client_packs {
                facets.push(vec!["server_side!=unsupported".into()]);
            }
            if let Some(loader) = search.loader.as_deref().filter(|loader| LOADERS.contains(loader)) {
                facets.push(vec![format!("categories:{loader}")]);
            }
            if let Some(version) = search.minecraft.as_deref().filter(|version| is_minecraft_version(version)) {
                facets.push(vec![format!("versions:{version}")]);
            }
            let index = match search.sort.as_deref() {
                Some(sort @ ("downloads" | "follows" | "newest" | "updated")) => sort,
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

            let packs = raw
                .hits
                .into_iter()
                .filter(|hit| plain_id(&hit.project_id))
                .map(|hit| {
                    let (loaders, tags) = split_categories(&hit.categories);

                    Card {
                        provider: Provider::Modrinth,
                        id: hit.project_id,
                        name: short(&hit.title, 120),
                        summary: short(&hit.description, 300),
                        icon: https_opt(&hit.icon_url),
                        banner: https_opt(&hit.featured_gallery)
                            .or_else(|| hit.gallery.first().and_then(|url| https(url))),
                        author: Some(short(&hit.author, 60)).filter(|author| !author.is_empty()),
                        downloads: Some(hit.downloads),
                        updated: hit.date_modified.as_deref().map(|date| short(date, 40)),
                        minecraft: recent_versions(&hit.versions),
                        loaders,
                        tags,
                    }
                })
                .collect();

            Ok::<_, anyhow::Error>(Found {
                packs,
                page: search.page,
                pages: pages(raw.total_hits, PAGE_SIZE),
                total: Some(raw.total_hits),
            })
        })
        .await
}

async fn project(state: &State, settings: &McSettings, pack: &str) -> Result<Page, anyhow::Error> {
    if !plain_id(pack) {
        return Err(not_found("Modrinth has no such pack."));
    }

    let found: Option<Page> = state
        .cache
        .cached(&cache_key(Provider::Modrinth, &format!("project::{pack}")), PROJECT_TTL, || async move {
            let Some(raw) = fetch::<RawProject>(&ASK, http().get(format!("{API}/project/{pack}")), settings).await?
            else {
                return Ok::<_, anyhow::Error>(None);
            };
            if raw.project_type != "modpack" || !plain_id(&raw.id) {
                return Ok(None);
            }

            let author = match fetch::<Vec<RawMember>>( // author is a separate request, page works fine without it
                &ASK,
                http().get(format!("{API}/project/{}/members", raw.id)),
                settings,
            )
            .await
            {
                Ok(Some(members)) => members
                    .iter()
                    .find(|member| member.role.eq_ignore_ascii_case("owner"))
                    .or(members.first())
                    .and_then(|member| member.user.as_ref())
                    .map(|user| short(&user.username, 60))
                    .filter(|name| !name.is_empty()),
                _ => None,
            };

            let (_, tags) = split_categories(&raw.categories);
            let mut pictures = raw.gallery;
            pictures.sort_by_key(|picture| (!picture.featured, picture.ordering));
            let gallery: Vec<Picture> = pictures
                .iter()
                .filter_map(|picture| {
                    let thumbnail = https(&picture.url)?;

                    Some(Picture {
                        url: https_opt(&picture.raw_url).unwrap_or_else(|| thumbnail.clone()),
                        thumbnail: Some(thumbnail),
                        title: picture.title.as_deref().map(|title| short(title, 120)).filter(|title| !title.is_empty()),
                    })
                })
                .take(40)
                .collect();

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

            Ok(Some(Page {
                pack: Card {
                    provider: Provider::Modrinth,
                    name: short(&raw.title, 120),
                    summary: short(&raw.description, 300),
                    icon: https_opt(&raw.icon_url),
                    banner: gallery.first().map(|picture| picture.url.clone()),
                    author,
                    downloads: Some(raw.downloads),
                    updated: raw.updated.as_deref().map(|date| short(date, 40)),
                    minecraft: recent_versions(&raw.game_versions),
                    loaders: raw
                        .loaders
                        .iter()
                        .filter(|loader| LOADERS.contains(&loader.as_str()))
                        .cloned()
                        .collect(),
                    tags,
                    id: raw.id,
                },
                body: Body::new("markdown", &raw.body),
                gallery,
                links,
                website: Some(format!(
                    "https://modrinth.com/modpack/{}",
                    if plain_id(&raw.slug) { raw.slug.as_str() } else { pack }
                )),
                license: raw
                    .license
                    .map(|license| short(if license.name.is_empty() { &license.id } else { &license.name }, 80))
                    .filter(|license| !license.is_empty()),
                followers: Some(raw.followers),
                memory: None,
            }))
        })
        .await?;

    found.ok_or_else(|| not_found("Modrinth has no such pack."))
}

pub async fn page(state: &State, settings: &McSettings, pack: &str) -> Result<Page, anyhow::Error> {
    project(state, settings, pack).await
}

async fn all_releases(state: &State, settings: &McSettings, pack: &str) -> Result<Vec<Release>, anyhow::Error> {
    if !plain_id(pack) {
        return Err(not_found("Modrinth has no such pack."));
    }

    let found: Option<Vec<Release>> = state
        .cache
        .cached(&cache_key(Provider::Modrinth, &format!("releases::{pack}")), PROJECT_TTL, || async move {
            let raw = fetch::<Vec<RawVersion>>(
                &Ask::new("Modrinth", 48 * 1024 * 1024),
                http()
                    .get(format!("{API}/project/{pack}/version"))
                    .query(&[("include_changelog", "false")]),
                settings,
            )
            .await?;

            Ok::<_, anyhow::Error>(raw.map(|versions| {
                versions
                    .iter()
                    .filter(|version| plain_id(&version.id))
                    .take(MAX_RELEASES)
                    .map(RawVersion::release)
                    .collect()
            }))
        })
        .await?;

    found.ok_or_else(|| not_found("Modrinth has no such pack."))
}

pub async fn releases(state: &State, settings: &McSettings, pack: &str, page: u64) -> Result<Releases, anyhow::Error> {
    let all = all_releases(state, settings, pack).await?;
    let total = all.len() as u64;

    Ok(Releases {
        releases: all
            .into_iter()
            .skip((page.saturating_sub(1) * RELEASES_PER_PAGE) as usize)
            .take(RELEASES_PER_PAGE as usize)
            .collect(),
        page,
        pages: pages(total, RELEASES_PER_PAGE),
    })
}

async fn version(settings: &McSettings, pack: &str, release: &str) -> Result<RawVersion, anyhow::Error> {
    if !plain_id(pack) || !plain_id(release) {
        return Err(not_found("Modrinth has no such version of this pack."));
    }

    fetch::<RawVersion>(&ASK, http().get(format!("{API}/version/{release}")), settings)
        .await?
        .filter(|version| version.project_id == pack) // version is asked for by id, make sure it's actually this pack's
        .ok_or_else(|| not_found("Modrinth has no such version of this pack."))
}

pub async fn changelog(state: &State, settings: &McSettings, pack: &str, release: &str) -> Result<Body, anyhow::Error> {
    let pack = project(state, settings, pack).await?.pack.id;
    if !plain_id(release) {
        return Err(not_found("Modrinth has no such version of this pack."));
    }

    state
        .cache
        .cached(
            &cache_key(Provider::Modrinth, &format!("changelog::{pack}::{release}")),
            PROJECT_TTL,
            || async move {
                Ok::<_, anyhow::Error>(Body::new("markdown", &version(settings, &pack, release).await?.changelog))
            },
        )
        .await
}

pub async fn resolve(state: &State, settings: &McSettings, pack: &str, release: &str) -> Result<Resolved, anyhow::Error> {
    let page = project(state, settings, pack).await?;
    let version = version(settings, &page.pack.id, release).await?;
    let file = version
        .pack_file()
        .ok_or_else(|| user_error("This version has no Modrinth pack file.", StatusCode::UNPROCESSABLE_ENTITY))?;

    let address = crate::content::download_address(&file.url, &["cdn.modrinth.com"]); // use the parsed + checked address, not the raw text
    let sha512_ok = file.hashes.sha512.len() == 128 && file.hashes.sha512.bytes().all(|b| b.is_ascii_hexdigit());
    let Some(address) = address.filter(|_| sha512_ok && file.size != 0) else {
        return Err(user_error(
            "Modrinth's entry for this version's pack file is not usable.",
            StatusCode::BAD_GATEWAY,
        ));
    };

    let minecraft = version.minecraft();
    let loaders = version.loaders();
    let release_name = short(
        if version.version_number.is_empty() { &version.name } else { &version.version_number },
        80,
    );

    Ok(Resolved {
        title: format!("{} {}", page.pack.name, release_name),
        source: serde_json::json!({
            "kind": "mrpack",
            "file": { "url": address, "sha512": file.hashes.sha512.to_ascii_lowercase(), "size": file.size },
            "hints": {
                "minecraft": minecraft.first(),
                "loader": (loaders.len() == 1).then(|| loaders[0].clone()),
            },
        }),
        origin: Origin {
            provider: Some("modrinth".into()),
            project: Some(page.pack.id.clone()),
            release: Some(version.id.clone()),
            name: Some(page.pack.name.clone()),
            release_name: Some(release_name),
            icon: page.pack.icon.clone(),
            ..Default::default()
        },
        slug: page
            .website
            .as_deref()
            .and_then(|url| url.rsplit('/').next())
            .map(str::to_string),
    })
}
