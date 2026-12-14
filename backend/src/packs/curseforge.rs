// cf only answers with a key. the key goes into the request header and nowhere else: not in responses, errors, logs, or the node's script (that asks the panel instead, see resolve)

use super::{
    Ask, Body, Card, Channel, Found, Link, Method, PAGE_SIZE, Page, Picture, Provider, Release, Releases, Resolved,
    Search, cache_key, fetch, http, https_opt, is_minecraft_version, newest_first, not_found, nullable,
    number, pages, short,
};
use crate::{java::java_for_minecraft, mcjars::user_error, server_info::Origin, settings::McSettings};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use shared::State;

const API: &str = "https://api.curseforge.com/v1";
const ASK: Ask = Ask {
    service: "CurseForge",
    limit: 64 * 1024 * 1024,
    refused: "CurseForge refused the panel's API key. Your host's support has to check the key in the Minecraft installer's settings.",
};
pub(crate) const MINECRAFT: u64 = 432;
const MODPACKS: u64 = 4471;
const SEARCH_TTL: u64 = 5 * 60;
const PROJECT_TTL: u64 = 10 * 60;
const RELEASES_PER_PAGE: u64 = 50;
const SEARCH_CEILING: u64 = 10_000; // cf won't page past this

#[derive(Deserialize)]
pub(crate) struct Wrapped<T> {
    pub(crate) data: T,
    #[serde(default)]
    pub(crate) pagination: Option<RawPagination>,
}

#[derive(Deserialize, Default)]
pub(crate) struct RawPagination {
    #[serde(default, rename = "totalCount")]
    pub(crate) total_count: u64,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RawMod {
    pub id: u64,
    #[serde(default)]
    pub game_id: u64,
    #[serde(default)]
    pub class_id: Option<u64>,
    #[serde(default, deserialize_with = "nullable")]
    pub name: String,
    #[serde(default, deserialize_with = "nullable")]
    pub slug: String,
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) summary: String,
    #[serde(default)]
    pub(crate) download_count: f64,
    #[serde(default)]
    thumbs_up_count: f64,
    #[serde(default)]
    date_released: Option<String>,
    #[serde(default)]
    pub(crate) date_modified: Option<String>,
    #[serde(default)]
    pub links: Option<RawLinks>,
    #[serde(default)]
    pub(crate) logo: Option<RawImage>,
    #[serde(default, deserialize_with = "nullable")]
    screenshots: Vec<RawImage>,
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) authors: Vec<RawAuthor>,
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) categories: Vec<RawCategory>,
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) latest_files_indexes: Vec<RawIndex>,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RawLinks {
    #[serde(default)]
    pub website_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawImage {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    pub(crate) thumbnail_url: Option<String>,
    #[serde(default)]
    pub(crate) url: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub(crate) struct RawAuthor {
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) name: String,
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub(crate) struct RawCategory {
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) name: String,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawIndex {
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) game_version: String,
    #[serde(default)]
    pub(crate) mod_loader: Option<u64>,
    #[serde(default)]
    pub(crate) file_id: u64,
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) filename: String,
    #[serde(default)]
    pub(crate) release_type: u64,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RawFile {
    pub id: u64,
    #[serde(default)]
    pub mod_id: u64,
    #[serde(default)]
    pub(crate) is_available: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    pub(crate) display_name: String,
    #[serde(default, deserialize_with = "nullable")]
    pub file_name: String,
    #[serde(default)]
    pub(crate) release_type: u64,
    #[serde(default)]
    pub(crate) file_status: u64,
    #[serde(default, deserialize_with = "nullable")]
    pub hashes: Vec<RawHash>,
    #[serde(default)]
    pub(crate) file_date: Option<String>,
    #[serde(default)]
    pub file_length: u64,
    #[serde(default)]
    pub(crate) download_count: f64,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub game_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub dependencies: Vec<RawDependency>,
    #[serde(default)]
    server_pack_file_id: Option<u64>,
    #[serde(default)]
    is_server_pack: Option<bool>,
    #[serde(default)]
    pub file_fingerprint: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct RawHash {
    #[serde(default, deserialize_with = "nullable")]
    pub value: String,
    #[serde(default)]
    pub algo: u64,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RawDependency {
    #[serde(default)]
    pub mod_id: u64,
    #[serde(default)]
    pub relation_type: u64,
}

impl RawFile {
    pub fn sha1(&self) -> Option<String> {
        self.hashes
            .iter()
            .find(|hash| hash.algo == 1 && hash.value.len() == 40 && hash.value.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(|hash| hash.value.to_ascii_lowercase())
    }

    pub fn download(&self) -> Option<String> { // None if the author turned off 3rd party downloads or it's not on cf's own file servers
        crate::content::download_address(
            self.download_url.as_deref()?,
            &["edge.forgecdn.net", "mediafilez.forgecdn.net", "mediafiles.forgecdn.net"],
        )
    }

    pub(crate) fn usable(&self) -> bool {
        self.is_available != Some(false) && matches!(self.file_status, 0 | 4)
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
        self.game_versions
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .filter(|name| matches!(name.as_str(), "forge" | "neoforge" | "fabric" | "quilt"))
            .collect()
    }

    fn release(&self) -> Release {
        let minecraft = self.minecraft();
        let has_file = self.download().is_some();
        let has_server_pack = self.server_pack_file_id.is_some();

        Release {
            id: self.id.to_string(),
            name: short(if self.display_name.is_empty() { &self.file_name } else { &self.display_name }, 120),
            channel: match self.release_type {
                3 => Channel::Alpha,
                2 => Channel::Beta,
                _ => Channel::Release,
            },
            java: java_for_minecraft(minecraft.first().map(String::as_str).unwrap_or("")),
            minecraft,
            loaders: self.loaders(),
            loader_version: None,
            published: self.file_date.as_deref().map(|date| short(date, 40)),
            size: Some(self.file_length).filter(|size| *size > 0),
            downloads: Some(self.download_count.max(0.0) as u64),
            method: if has_server_pack {
                Method::ServerPack
            } else if has_file {
                Method::ClientPack
            } else {
                Method::Unavailable
            },
            client_pack_possible: has_server_pack && has_file,
            has_changelog: true,
            memory: None,
            note: (!has_server_pack && !has_file).then(|| {
                "The pack's author does not let other programs download this file. \
                 Download it from CurseForge yourself, upload it to the server and install it from there."
                    .to_string()
            }),
        }
    }
}

fn key_of(settings: &McSettings) -> Result<&str, anyhow::Error> {
    let key = settings.curseforge_key.trim();
    if key.is_empty() {
        return Err(user_error(
            "CurseForge only answers with an API key, and none is set in the Minecraft installer's settings.",
            StatusCode::SERVICE_UNAVAILABLE,
        ));
    }

    Ok(key)
}

pub(crate) async fn get<T: DeserializeOwned>(
    settings: &McSettings,
    path: &str,
    query: &[(&str, String)],
) -> Result<Option<Wrapped<T>>, anyhow::Error> {
    fetch(
        &ASK,
        http().get(format!("{API}{path}")).query(query).header("x-api-key", key_of(settings)?),
        settings,
    )
    .await
}

pub(crate) async fn post<T: DeserializeOwned>(
    settings: &McSettings,
    path: &str,
    body: &serde_json::Value,
) -> Result<Option<Wrapped<T>>, anyhow::Error> {
    fetch(
        &ASK,
        http().post(format!("{API}{path}")).json(body).header("x-api-key", key_of(settings)?),
        settings,
    )
    .await
}

pub(crate) fn loader_name(kind: u64) -> Option<&'static str> {
    match kind {
        1 => Some("forge"),
        4 => Some("fabric"),
        5 => Some("quilt"),
        6 => Some("neoforge"),
        _ => None,
    }
}

pub(crate) fn loader_number(name: &str) -> Option<u64> {
    match name {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

fn card(raw: &RawMod) -> Card {
    let mut minecraft: Vec<String> = Vec::new();
    let mut loaders: Vec<String> = Vec::new();
    for index in &raw.latest_files_indexes {
        if is_minecraft_version(&index.game_version) && !minecraft.contains(&index.game_version) {
            minecraft.push(index.game_version.clone());
        }
        if let Some(loader) = index.mod_loader.and_then(loader_name)
            && !loaders.iter().any(|known| known == loader)
        {
            loaders.push(loader.into());
        }
    }
    newest_first(&mut minecraft);
    minecraft.truncate(40);

    Card {
        provider: Provider::Curseforge,
        id: raw.id.to_string(),
        name: short(&raw.name, 120),
        summary: short(&raw.summary, 300),
        icon: raw
            .logo
            .as_ref()
            .and_then(|logo| https_opt(&logo.thumbnail_url).or_else(|| https_opt(&logo.url))),
        banner: raw
            .screenshots
            .first()
            .and_then(|shot| https_opt(&shot.thumbnail_url).or_else(|| https_opt(&shot.url))),
        author: raw
            .authors
            .first()
            .map(|author| short(&author.name, 60))
            .filter(|name| !name.is_empty()),
        downloads: Some(raw.download_count.max(0.0) as u64),
        updated: raw
            .date_released
            .as_deref()
            .or(raw.date_modified.as_deref())
            .map(|date| short(date, 40)),
        minecraft,
        loaders,
        tags: raw.categories.iter().take(6).map(|category| short(&category.name, 30)).collect(),
    }
}

pub async fn search(state: &State, settings: &McSettings, search: &Search) -> Result<Found, anyhow::Error> {
    let key = cache_key(Provider::Curseforge, &format!("search::{}", search.cache_key()));
    let last_page = SEARCH_CEILING / PAGE_SIZE;
    if search.page > last_page {
        return Err(not_found("CurseForge shows no results this far down. Narrow the search instead."));
    }

    state
        .cache
        .cached(&key, SEARCH_TTL, || async move {
            let sort = match search.sort.as_deref() {
                Some("downloads") => 6,
                Some("updated") => 3,
                Some("newest") => 11,
                Some("featured") => 1,
                _ => 2,
            };
            let mut query = vec![
                ("gameId", MINECRAFT.to_string()),
                ("classId", MODPACKS.to_string()),
                ("sortField", sort.to_string()),
                ("sortOrder", "desc".to_string()),
                ("index", (search.page.saturating_sub(1) * PAGE_SIZE).to_string()),
                ("pageSize", PAGE_SIZE.to_string()),
            ];
            if !search.words.is_empty() {
                query.push(("searchFilter", search.words.clone()));
            }
            if let Some(version) = search.minecraft.as_deref().filter(|version| is_minecraft_version(version)) {
                query.push(("gameVersion", version.to_string()));
            }
            if let Some(loader) = search.loader.as_deref().and_then(loader_number) {
                query.push(("modLoaderType", loader.to_string()));
            }

            let raw: Wrapped<Vec<RawMod>> = get(settings, "/mods/search", &query)
                .await?
                .ok_or_else(|| user_error("CurseForge's search is not there.", StatusCode::BAD_GATEWAY))?;
            let total = raw.pagination.unwrap_or_default().total_count.min(SEARCH_CEILING);

            Ok::<_, anyhow::Error>(Found {
                packs: raw.data.iter().map(card).collect(),
                page: search.page,
                pages: pages(total, PAGE_SIZE).min(last_page),
                total: Some(total).filter(|total| *total < SEARCH_CEILING), // cf stops counting at the ceiling, past that it means "at least"
            })
        })
        .await
}

async fn project(state: &State, settings: &McSettings, pack: &str) -> Result<Page, anyhow::Error> {
    let id = number(pack).ok_or_else(|| not_found("CurseForge has no such pack."))?;

    let found: Option<Page> = state
        .cache
        .cached(&cache_key(Provider::Curseforge, &format!("project::{id}")), PROJECT_TTL, || async move {
            let Some(raw) = get::<RawMod>(settings, &format!("/mods/{id}"), &[]).await? else {
                return Ok::<_, anyhow::Error>(None);
            };
            let raw = raw.data;
            if raw.game_id != MINECRAFT || raw.class_id != Some(MODPACKS) {
                return Ok(None);
            }

            let description = match get::<String>(settings, &format!("/mods/{id}/description"), &[]).await { // long description is a separate request, page works without it
                Ok(Some(description)) => description.data,
                _ => String::new(),
            };

            let links = raw.links.clone().unwrap_or_default();
            let gallery = raw
                .screenshots
                .iter()
                .filter_map(|shot| {
                    Some(Picture {
                        url: https_opt(&shot.url)?,
                        thumbnail: https_opt(&shot.thumbnail_url),
                        title: shot
                            .title
                            .as_deref()
                            .map(|title| short(title, 120))
                            .filter(|title| title.len() > 3 && !title.contains('.') && title.contains(' ')), // most titles are just file names or numbers, skip those
                    })
                })
                .take(40)
                .collect();

            Ok(Some(Page {
                pack: card(&raw),
                body: Body::new("html", &description),
                gallery,
                links: [("Issues", &links.issues_url), ("Source", &links.source_url), ("Wiki", &links.wiki_url)]
                    .into_iter()
                    .filter_map(|(name, url)| {
                        Some(Link {
                            name: name.into(),
                            url: https_opt(url)?,
                        })
                    })
                    .collect(),
                website: https_opt(&links.website_url),
                license: None,
                followers: Some(raw.thumbs_up_count.max(0.0) as u64).filter(|count| *count > 0),
                memory: None,
            }))
        })
        .await?;

    found.ok_or_else(|| not_found("CurseForge has no such pack."))
}

pub async fn page(state: &State, settings: &McSettings, pack: &str) -> Result<Page, anyhow::Error> {
    project(state, settings, pack).await
}

pub async fn releases(state: &State, settings: &McSettings, pack: &str, page: u64) -> Result<Releases, anyhow::Error> {
    let id = number(pack).ok_or_else(|| not_found("CurseForge has no such pack."))?;
    project(state, settings, pack).await?; // make sure it's actually a mc modpack before listing files

    state
        .cache
        .cached(
            &cache_key(Provider::Curseforge, &format!("releases::{id}::{page}")),
            PROJECT_TTL,
            || async move {
                let raw: Wrapped<Vec<RawFile>> = get(
                    settings,
                    &format!("/mods/{id}/files"),
                    &[
                        ("index", (page.saturating_sub(1) * RELEASES_PER_PAGE).to_string()),
                        ("pageSize", RELEASES_PER_PAGE.to_string()),
                    ],
                )
                .await?
                .ok_or_else(|| not_found("CurseForge has no such pack."))?;
                let total = raw.pagination.unwrap_or_default().total_count;

                Ok::<_, anyhow::Error>(Releases {
                    releases: raw
                        .data
                        .iter()
                        .filter(|file| file.usable() && file.is_server_pack != Some(true))
                        .map(RawFile::release)
                        .collect(),
                    page,
                    pages: pages(total, RELEASES_PER_PAGE),
                })
            },
        )
        .await
}

async fn file(settings: &McSettings, pack: u64, file: u64) -> Result<Option<RawFile>, anyhow::Error> {
    Ok(get::<RawFile>(settings, &format!("/mods/{pack}/files/{file}"), &[])
        .await?
        .map(|wrapped| wrapped.data)
        .filter(|found| found.mod_id == pack && found.id == file))
}

pub async fn changelog(state: &State, settings: &McSettings, pack: &str, release: &str) -> Result<Body, anyhow::Error> {
    let (Some(id), Some(release)) = (number(pack), number(release)) else {
        return Err(not_found("CurseForge has no such version of this pack."));
    };
    project(state, settings, pack).await?;

    state
        .cache
        .cached(
            &cache_key(Provider::Curseforge, &format!("changelog::{id}::{release}")),
            PROJECT_TTL,
            || async move {
                let text = get::<String>(settings, &format!("/mods/{id}/files/{release}/changelog"), &[])
                    .await?
                    .ok_or_else(|| not_found("CurseForge has no such version of this pack."))?;

                Ok::<_, anyhow::Error>(Body::new("html", &text.data))
            },
        )
        .await
}

fn plan_file(file: &RawFile) -> Option<serde_json::Value> {
    Some(serde_json::json!({
        "url": file.download()?,
        "sha1": file.sha1(),
        "size": Some(file.file_length).filter(|size| *size > 0),
    }))
}

pub async fn resolve(
    state: &State,
    settings: &McSettings,
    pack: &str,
    release: &str,
    client_pack: bool,
) -> Result<Resolved, anyhow::Error> {
    let (Some(id), Some(release)) = (number(pack), number(release)) else {
        return Err(not_found("CurseForge has no such version of this pack."));
    };
    let page = project(state, settings, pack).await?;
    let client = file(settings, id, release)
        .await?
        .filter(|file| file.usable() && file.is_server_pack != Some(true))
        .ok_or_else(|| not_found("CurseForge has no such version of this pack."))?;

    let mut server_pack = None;
    if !client_pack && let Some(server_id) = client.server_pack_file_id {
        server_pack = file(settings, id, server_id) // server pack has to be under the same pack, ids from other packs get ignored
            .await?
            .filter(RawFile::usable)
            .as_ref()
            .and_then(plan_file);
    }
    let client_file = plan_file(&client);
    if server_pack.is_none() && client_file.is_none() {
        return Err(user_error(
            "The pack's author does not let other programs download this file. \
             Download it from CurseForge yourself, upload it to the server and install it from there.",
            StatusCode::UNPROCESSABLE_ENTITY,
        ));
    }

    let minecraft = client.minecraft();
    let loaders = client.loaders();
    let release_name = short(
        if client.display_name.is_empty() { &client.file_name } else { &client.display_name },
        120,
    );
    let title = if release_name.to_lowercase().contains(&page.pack.name.to_lowercase()) { // lots of authors already put the pack name in the version name
        release_name.clone()
    } else {
        format!("{} {}", page.pack.name, release_name)
    };

    Ok(Resolved {
        title,
        source: serde_json::json!({
            "kind": "curseforge",
            "name": page.pack.name,
            "server_pack": server_pack,
            "client": client_file,
            "hints": {
                "minecraft": (minecraft.len() == 1).then(|| minecraft[0].clone()), // cf's version labels are often incomplete, only trust exactly one
                "loader": (loaders.len() == 1).then(|| loaders[0].clone()),
            },
        }),
        origin: Origin {
            provider: Some("curseforge".into()),
            project: Some(id.to_string()),
            release: Some(release.to_string()),
            name: Some(page.pack.name.clone()),
            release_name: Some(release_name),
            icon: page.pack.icon.clone(),
            ..Default::default()
        },
        slug: page
            .website
            .as_deref()
            .and_then(|url| url.trim_end_matches('/').rsplit('/').next())
            .map(str::to_string),
    })
}

// install script stuff (see resolve)

pub async fn files(settings: &McSettings, ids: &[u64]) -> Result<Vec<RawFile>, anyhow::Error> { // ids cf doesn't know just get left out
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    Ok(post::<Vec<RawFile>>(settings, "/mods/files", &serde_json::json!({ "fileIds": ids }))
        .await?
        .map(|wrapped| wrapped.data)
        .unwrap_or_default())
}

pub async fn projects(settings: &McSettings, ids: &[u64]) -> Result<Vec<RawMod>, anyhow::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    Ok(
        post::<Vec<RawMod>>(settings, "/mods", &serde_json::json!({ "modIds": ids, "filterPcOnly": true }))
            .await?
            .map(|wrapped| wrapped.data)
            .unwrap_or_default(),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMatches {
    #[serde(default, deserialize_with = "nullable")]
    exact_matches: Vec<RawMatch>,
}

#[derive(Deserialize)]
struct RawMatch {
    file: RawFile,
}

pub async fn fingerprints(settings: &McSettings, prints: &[u64]) -> Result<Vec<RawFile>, anyhow::Error> { // fingerprint = cf's own jar checksum
    if prints.is_empty() {
        return Ok(Vec::new());
    }

    Ok(post::<RawMatches>(
        settings,
        &format!("/fingerprints/{MINECRAFT}"),
        &serde_json::json!({ "fingerprints": prints }),
    )
    .await?
    .map(|wrapped| wrapped.data.exact_matches.into_iter().map(|found| found.file).collect())
    .unwrap_or_default())
}

pub async fn check_key(settings: &McSettings) -> Result<(), anyhow::Error> { // for the test button on the settings page
    get::<serde_json::Value>(settings, &format!("/games/{MINECRAFT}"), &[])
        .await?
        .map(|_| ())
        .ok_or_else(|| user_error("CurseForge answered, but not as expected.", StatusCode::BAD_GATEWAY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_leniently() {
        let file: RawFile = serde_json::from_str(
            r#"{"id":4612979,"modId":285109,"isAvailable":true,"displayName":"RLCraft 1.12.2 - Release v2.9.3.zip",
                "fileName":"RLCraft 1.12.2 - Release v2.9.3.zip","releaseType":1,"fileStatus":4,
                "hashes":[{"value":"11B0261E4DDE9169173B24B88CBC1622859F4A68","algo":1},{"value":"1311977c2d75ec837a3e255a1ee75b98","algo":2}],
                "fileDate":"2023-06-27T23:31:57.797Z","fileLength":51324367,"downloadCount":10536452,
                "downloadUrl":"https://edge.forgecdn.net/files/4612/979/RLCraft%201.12.2%20-%20Release%20v2.9.3.zip",
                "gameVersions":["1.12.2","Forge","Client"],"dependencies":null,"serverPackFileId":4612990}"#,
        )
        .unwrap();

        assert_eq!(file.sha1().as_deref(), Some("11b0261e4dde9169173b24b88cbc1622859f4a68"));
        assert!(file.download().is_some());
        let release = file.release();
        assert_eq!(release.method, Method::ServerPack);
        assert!(release.client_pack_possible);
        assert_eq!(release.minecraft, ["1.12.2"]);
        assert_eq!(release.loaders, ["forge"]);
        assert_eq!(release.java, 8);
    }

    #[test]
    fn a_file_without_an_address_or_from_elsewhere_is_not_downloadable() {
        let mut file = RawFile {
            id: 1,
            mod_id: 2,
            file_status: 4,
            ..Default::default()
        };
        assert!(file.download().is_none());
        assert_eq!(file.release().method, Method::Unavailable);

        file.download_url = Some("https://evil.example/files/1/2/x.zip".into());
        assert!(file.download().is_none());
        file.download_url = Some("http://edge.forgecdn.net/files/1/2/x.zip".into());
        assert!(file.download().is_none());
        file.download_url = Some("https://edge.forgecdn.net:8443/files/1/2/x.zip".into());
        assert!(file.download().is_none());
        file.download_url = Some("https://user:pw@edge.forgecdn.net/files/1/2/x.zip".into());
        assert!(file.download().is_none());
        file.download_url = Some("https://edge.forgecdn.net.evil.example/files/1/2/x.zip".into());
        assert!(file.download().is_none());
        file.download_url = Some("https://mediafilez.forgecdn.net/files/1/2/x.zip".into());
        assert_eq!(file.download().as_deref(), Some("https://mediafilez.forgecdn.net/files/1/2/x.zip"));
    }
}
