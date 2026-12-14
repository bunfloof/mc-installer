// cf only answers with the panel's key (it never leaves the panel). files the author blocks from 3rd party downloads get looked up on modrinth by sha1, otherwise the customer gets a link

use super::{
    Card, Check, Choice, Download, Found, Kind, Need, PAGE_SIZE, Page, Platform, Resolved, Search, Side, Source,
    Version, cache_key, digest, jar_name, lists, modrinth,
};
use crate::{
    mcjars::user_error,
    packs::{
        Body, Channel, Link,
        curseforge::{MINECRAFT, RawFile, RawMod, get, loader_name, loader_number},
        https, https_opt, is_minecraft_version, newest_first, not_found, number, pages, short,
    },
    settings::McSettings,
};
use axum::http::StatusCode;
use serde::Deserialize;
use shared::State;
use std::collections::HashMap;

const MODS: u64 = 6;
const BUKKIT_PLUGINS: u64 = 5;
const SEARCH_TTL: u64 = 5 * 60;
const PROJECT_TTL: u64 = 10 * 60;
const LOOKUP_TTL: u64 = 10 * 60;
const CATEGORY_TTL: u64 = 6 * 60 * 60;
const SEARCH_CEILING: u64 = 10_000; // cf search won't go past this
const FILES_PER_QUESTION: u64 = 50;
const MAX_FILES: u64 = 150; // newest 150

fn class(kind: Kind) -> u64 {
    match kind {
        Kind::Mods => MODS,
        Kind::Plugins => BUKKIT_PLUGINS,
    }
}

pub fn has_plugins_for(platform: &Platform) -> bool { // cf plugins are all bukkit family
    platform
        .plugins
        .iter()
        .any(|loader| matches!(loader.as_str(), "bukkit" | "spigot" | "paper"))
}

fn website(raw: &RawMod) -> Option<String> {
    raw.links
        .as_ref()
        .and_then(|links| links.website_url.as_deref())
        .and_then(https)
        .filter(|url| url.starts_with("https://www.curseforge.com/"))
}

fn card(raw: &RawMod) -> Card {
    Card {
        source: Source::Curseforge,
        id: raw.id.to_string(),
        name: short(&raw.name, 120),
        summary: short(&raw.summary, 300),
        icon: raw
            .logo
            .as_ref()
            .and_then(|logo| https_opt(&logo.thumbnail_url).or_else(|| https_opt(&logo.url))),
        author: raw
            .authors
            .first()
            .map(|author| short(&author.name, 60))
            .filter(|author| !author.is_empty()),
        downloads: Some(raw.download_count.max(0.0) as u64),
        updated: raw.date_modified.as_deref().map(|date| short(date, 40)),
        categories: raw.categories.iter().take(3).map(|category| short(&category.name, 30)).collect(),
        side: if raw.class_id == Some(MODS) && lists::client_only_name(&raw.slug) { // cf has no side label per project, the community lists are all we've got
            Side::Client
        } else {
            Side::Unknown
        },
        website: website(raw),
        blocked: None,
    }
}

pub async fn search(state: &State, settings: &McSettings, kind: Kind, search: &Search) -> Result<Found, anyhow::Error> {
    let key = cache_key(Source::Curseforge, &format!("search::{}::{}", kind.folder(), search.cache_key()));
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
                _ => 2,
            };
            let mut query = vec![
                ("gameId", MINECRAFT.to_string()),
                ("classId", class(kind).to_string()),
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
            if kind == Kind::Mods {
                let loaders: Vec<u64> = search.loaders.iter().filter_map(|loader| loader_number(loader)).collect();
                if !loaders.is_empty() {
                    query.push(("modLoaderTypes", serde_json::to_string(&loaders)?));
                }
            }
            if let Some(category) = search.category.as_deref().and_then(number) {
                query.push(("categoryId", category.to_string()));
            }

            let raw = get::<Vec<RawMod>>(settings, "/mods/search", &query)
                .await?
                .ok_or_else(|| user_error("CurseForge's search is not there.", StatusCode::BAD_GATEWAY))?;
            let total = raw.pagination.unwrap_or_default().total_count.min(SEARCH_CEILING);

            Ok::<_, anyhow::Error>(Found {
                items: raw
                    .data
                    .iter()
                    .filter(|found| found.class_id == Some(class(kind)))
                    .map(card)
                    .filter(|card| search.client_too || card.side != Side::Client) // unless client_too is on, hide what the lists call client only
                    .collect(),
                page: search.page,
                pages: pages(total, PAGE_SIZE).min(last_page),
                total: Some(total).filter(|total| *total < SEARCH_CEILING), // past the ceiling it means "at least"
            })
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCategoryEntry {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    parent_category_id: Option<u64>,
}

pub async fn categories(state: &State, settings: &McSettings, kind: Kind) -> Result<Vec<Choice>, anyhow::Error> {
    let class = class(kind);

    state
        .cache
        .cached(&cache_key(Source::Curseforge, &format!("categories::{class}")), CATEGORY_TTL, || async move {
            let raw = get::<Vec<RawCategoryEntry>>(
                settings,
                "/categories",
                &[("gameId", MINECRAFT.to_string()), ("classId", class.to_string())],
            )
            .await?
            .map(|wrapped| wrapped.data)
            .unwrap_or_default();

            let mut list: Vec<Choice> = raw
                .into_iter()
                .filter(|category| category.parent_category_id == Some(class) && category.id > 0)
                .filter_map(|category| {
                    Some(Choice {
                        id: category.id.to_string(),
                        name: short(&category.name?, 40),
                    })
                })
                .filter(|category| !category.name.is_empty())
                .take(60)
                .collect();
            list.sort_by(|a, b| a.name.cmp(&b.name));

            Ok::<_, anyhow::Error>(list)
        })
        .await
}

async fn project(state: &State, settings: &McSettings, kind: Kind, id: &str) -> Result<RawMod, anyhow::Error> {
    let id = number(id).ok_or_else(|| not_found("CurseForge has no such project."))?;

    state
        .cache
        .cached(&cache_key(Source::Curseforge, &format!("project::{id}")), PROJECT_TTL, || async move {
            Ok::<_, anyhow::Error>(get::<RawMod>(settings, &format!("/mods/{id}"), &[]).await?.map(|raw| raw.data))
        })
        .await?
        .filter(|raw| raw.game_id == MINECRAFT && raw.class_id == Some(class(kind)))
        .ok_or_else(|| not_found("CurseForge has no such project."))
}

pub async fn page(state: &State, settings: &McSettings, kind: Kind, id: &str) -> Result<Page, anyhow::Error> {
    let raw = project(state, settings, kind, id).await?;
    let number = raw.id;

    let body: String = state // long description is a separate request, page works without it
        .cache
        .cached(&cache_key(Source::Curseforge, &format!("description::{number}")), PROJECT_TTL, || async move {
            Ok::<_, anyhow::Error>(
                get::<String>(settings, &format!("/mods/{number}/description"), &[])
                    .await
                    .ok()
                    .flatten()
                    .map(|wrapped| wrapped.data)
                    .unwrap_or_default(),
            )
        })
        .await
        .unwrap_or_default();

    let mut minecraft: Vec<String> = Vec::new();
    let mut loaders: Vec<String> = Vec::new();
    for index in &raw.latest_files_indexes {
        if is_minecraft_version(&index.game_version) && !minecraft.contains(&index.game_version) {
            minecraft.push(index.game_version.clone());
        }
        if let Some(loader) = index.mod_loader.and_then(loader_name)
            && !loaders.iter().any(|known| known == loader)
        {
            loaders.push(loader.to_string());
        }
    }
    newest_first(&mut minecraft);
    minecraft.truncate(60);

    Ok(Page {
        card: card(&raw),
        body: Body::new("html", &body),
        links: links(&raw),
        license: None,
        loaders,
        minecraft,
    })
}

fn side_of(labels: &[String]) -> Side {
    let client = labels.iter().any(|label| label == "Client");
    let server = labels.iter().any(|label| label == "Server");

    match (client, server) {
        (true, true) => Side::Both,
        (true, false) => Side::Client,
        (false, true) => Side::Server,
        (false, false) => Side::Unknown,
    }
}

const WITHHELD: &str = "Its author only allows downloads through CurseForge's own app.";

pub fn version(file: &RawFile, kind: Kind, platform: &Platform, site: Option<&str>) -> Version { // files the author locks to cf's app come out unavailable, resolve then tries modrinth
    let loaders: Vec<String> = match kind {
        Kind::Mods => file
            .game_versions
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .filter(|name| matches!(name.as_str(), "forge" | "neoforge" | "fabric" | "quilt"))
            .collect(),
        Kind::Plugins => vec!["bukkit".into()], // any cf plugin is bukkit family
    };
    let mut minecraft: Vec<String> = file
        .game_versions
        .iter()
        .filter(|version| is_minecraft_version(version))
        .cloned()
        .collect();
    newest_first(&mut minecraft);
    minecraft.truncate(40);

    let name = jar_name(&file.file_name);
    let unavailable = if !file.usable() {
        "CurseForge has withdrawn this file."
    } else if name.is_none() {
        "This version is not a jar file."
    } else if file.sha1().is_none() {
        "CurseForge has no checksum for this file, so a download could not be checked."
    } else if file.download().is_none() {
        WITHHELD
    } else {
        ""
    };

    Version {
        id: file.id.to_string(),
        name: short(if file.display_name.is_empty() { &file.file_name } else { &file.display_name }, 80),
        channel: match file.release_type {
            3 => Channel::Alpha,
            2 => Channel::Beta,
            _ => Channel::Release,
        },
        fits: platform.fits(kind.loaders(platform), &loaders, &minecraft),
        minecraft,
        loaders,
        published: file.file_date.as_deref().map(|date| short(date, 40)),
        downloads: Some(file.download_count.max(0.0) as u64),
        size: Some(file.file_length).filter(|size| *size > 0),
        file: name.unwrap_or_default(),
        unavailable: unavailable.into(),
        manual: (!unavailable.is_empty())
            .then(|| site.map(|site| format!("{}/files/{}", site.trim_end_matches('/'), file.id)))
            .flatten(),
        side: side_of(&file.game_versions),
    }
}

async fn raw_files(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    id: u64,
    fitting: bool,
) -> Result<Vec<RawFile>, anyhow::Error> {
    let minecraft = platform
        .minecraft
        .as_deref()
        .filter(|version| fitting && !platform.proxy && is_minecraft_version(version));
    let key = cache_key(
        Source::Curseforge,
        &format!("files::{id}::{}", minecraft.unwrap_or("any")),
    );

    state
        .cache
        .cached(&key, PROJECT_TTL, || async move {
            let mut files = Vec::new();
            let mut index = 0;
            while index < MAX_FILES {
                let mut query = vec![
                    ("index", index.to_string()),
                    ("pageSize", FILES_PER_QUESTION.to_string()),
                ];
                if let Some(version) = minecraft {
                    query.push(("gameVersion", version.to_string()));
                }
                let Some(answer) = get::<Vec<RawFile>>(settings, &format!("/mods/{id}/files"), &query).await? else {
                    break;
                };
                let got = answer.data.len() as u64;
                let total = answer.pagination.unwrap_or_default().total_count;
                files.extend(answer.data.into_iter().filter(|file| file.mod_id == id));
                index += FILES_PER_QUESTION;
                if got < FILES_PER_QUESTION || index >= total {
                    break;
                }
            }

            Ok::<_, anyhow::Error>(files)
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
    let raw = project(state, settings, kind, id).await?;
    let site = website(&raw);

    Ok(raw_files(state, settings, platform, raw.id, fitting)
        .await?
        .iter()
        .map(|file| version(file, kind, platform, site.as_deref()))
        .filter(|version| !fitting || version.fits)
        .collect())
}

async fn one_file(state: &State, settings: &McSettings, project: u64, file: u64) -> Result<RawFile, anyhow::Error> {
    state
        .cache
        .cached(&cache_key(Source::Curseforge, &format!("file::{project}::{file}")), PROJECT_TTL, || async move {
            Ok::<_, anyhow::Error>(
                get::<RawFile>(settings, &format!("/mods/{project}/files/{file}"), &[])
                    .await?
                    .map(|wrapped| wrapped.data),
            )
        })
        .await?
        .filter(|found| found.mod_id == project && found.id == file) // only counts under the project it was asked for
        .ok_or_else(|| not_found("CurseForge has no such file."))
}

pub async fn resolve(
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    id: &str,
    wanted: Option<&str>,
) -> Result<Resolved, anyhow::Error> {
    let raw = project(state, settings, kind, id).await?;
    let site = website(&raw);

    let file = match wanted {
        Some(wanted) => {
            let wanted = number(wanted).ok_or_else(|| not_found("CurseForge has no such file."))?;
            one_file(state, settings, raw.id, wanted).await?
        }
        None => {
            let files = raw_files(state, settings, platform, raw.id, true).await?;
            let listed: Vec<Version> = files
                .iter()
                .map(|file| version(file, kind, platform, site.as_deref()))
                .collect();
            let best = super::best(&listed)
                .filter(|version| version.fits)
                .map(|version| version.id.clone())
                .ok_or_else(|| {
                    user_error(
                        format!("{} has no version for what this server runs.", short(&raw.name, 80)),
                        StatusCode::NOT_FOUND,
                    )
                })?;

            files
                .into_iter()
                .find(|file| file.id.to_string() == best)
                .ok_or_else(|| not_found("CurseForge has no such file."))?
        }
    };

    let mut version = version(&file, kind, platform, site.as_deref());
    let mut download = None;
    if version.unavailable.is_empty()
        && let (Some(url), Some(sha1)) = (file.download(), file.sha1())
    {
        download = Some(Download {
            url,
            check: Check::Sha1(sha1),
        });
    } else if version.unavailable == WITHHELD
        && let Some(sha1) = file.sha1()
    {
        let twin = modrinth::by_sha1(state, settings, std::slice::from_ref(&sha1)) // same file byte for byte might be on modrinth too
            .await
            .ok()
            .and_then(|mut found| found.remove(&sha1))
            .and_then(|twin| twin.download());
        match twin {
            Some(twin) => {
                download = Some(twin);
                version.unavailable = String::new();
                version.manual = None;
            }
            None => {
                version.unavailable = format!(
                    "{WITHHELD} Download it from CurseForge yourself and upload it into the {} folder.",
                    kind.folder()
                );
            }
        }
    }

    let mut needs = Vec::new();
    let mut clashes = Vec::new();
    for dependency in file.dependencies.iter().filter(|dependency| dependency.mod_id > 0).take(60) {
        match dependency.relation_type {
            3 => needs.push(Need {
                source: Source::Curseforge,
                project: dependency.mod_id.to_string(),
                version: None,
            }),
            5 => clashes.push(dependency.mod_id.to_string()),
            _ => {}
        }
    }

    Ok(Resolved {
        card: card(&raw),
        version,
        download,
        needs,
        needs_elsewhere: Vec::new(),
        clashes,
    })
}

pub async fn by_fingerprint( // fingerprint -> file
    state: &State,
    settings: &McSettings,
    prints: &[u64],
) -> Result<HashMap<u64, RawFile>, anyhow::Error> {
    let mut found = HashMap::new();

    for portion in prints.chunks(400) {
        let key = cache_key(
            Source::Curseforge,
            &format!(
                "fingerprints::{}",
                digest(&portion.iter().map(u64::to_string).collect::<Vec<_>>())
            ),
        );

        let files: Vec<RawFile> = state
            .cache
            .cached(&key, LOOKUP_TTL, || async move {
                crate::packs::curseforge::fingerprints(settings, portion).await
            })
            .await?;
        for file in files {
            if let Some(print) = file.file_fingerprint.filter(|print| portion.contains(print)) {
                found.insert(print, file);
            }
        }
    }

    Ok(found)
}

pub async fn projects(state: &State, settings: &McSettings, ids: &[u64]) -> Result<HashMap<u64, RawMod>, anyhow::Error> { // id -> project
    let mut found = HashMap::new();
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();

    for portion in ids.chunks(400) {
        let key = cache_key(
            Source::Curseforge,
            &format!("projects::{}", digest(&portion.iter().map(u64::to_string).collect::<Vec<_>>())),
        );

        let projects: Vec<RawMod> = state
            .cache
            .cached(&key, PROJECT_TTL, || async move {
                crate::packs::curseforge::projects(settings, portion).await
            })
            .await?;
        found.extend(projects.into_iter().map(|project| (project.id, project)));
    }

    Ok(found)
}

pub fn project_card(raw: &RawMod) -> Card {
    card(raw)
}

pub fn newest_file(raw: &RawMod, kind: Kind, platform: &Platform) -> Option<(u64, String, Channel)> { // (file id, file name, channel). straight from the project's index, no extra request
    let minecraft = platform.minecraft.as_deref()?;
    let loaders: Vec<u64> = kind
        .loaders(platform)
        .iter()
        .filter_map(|loader| loader_number(loader))
        .collect();

    raw.latest_files_indexes
        .iter()
        .filter(|index| index.game_version == minecraft && index.file_id > 0)
        .filter(|index| match (kind, index.mod_loader) {
            (Kind::Mods, Some(loader)) => loaders.contains(&loader),
            (Kind::Mods, None) => false,
            (Kind::Plugins, _) => true,
        })
        .min_by_key(|index| (index.release_type.clamp(1, 3), std::cmp::Reverse(index.file_id))) // release > beta > alpha, then newest
        .map(|index| {
            (
                index.file_id,
                short(&index.filename, 180),
                match index.release_type {
                    3 => Channel::Alpha,
                    2 => Channel::Beta,
                    _ => Channel::Release,
                },
            )
        })
}

fn links(raw: &RawMod) -> Vec<Link> {
    website(raw)
        .map(|url| {
            vec![Link {
                name: "CurseForge".into(),
                url,
            }]
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(software: &str, minecraft: &str) -> Platform {
        let (mods, plugins, proxy) = super::super::platform::loads(software, Some(minecraft));

        Platform {
            software: Some(software.into()),
            minecraft: Some(minecraft.into()),
            mods,
            plugins,
            proxy,
            ..Default::default()
        }
    }

    fn file(json: &str) -> RawFile {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_mod_file() {
        let raw = file(
            r#"{"id":5101366,"modId":238222,"isAvailable":true,"displayName":"jei-1.20.1-forge-15.3.0.4.jar",
                "fileName":"jei-1.20.1-forge-15.3.0.4.jar","releaseType":1,"fileStatus":4,
                "hashes":[{"value":"AB54C9B0A1F5F5E9B1C5E3D3F5B0A1C2D3E4F5A6","algo":1}],
                "fileDate":"2024-02-01T00:00:00Z","fileLength":1100000,"downloadCount":10,
                "downloadUrl":"https://edge.forgecdn.net/files/5101/366/jei-1.20.1-forge-15.3.0.4.jar",
                "gameVersions":["1.20.1","Forge","Client","Server"],
                "dependencies":[{"modId":1,"relationType":3},{"modId":2,"relationType":2}]}"#,
        );

        let on_forge = version(&raw, Kind::Mods, &server("forge", "1.20.1"), Some("https://www.curseforge.com/minecraft/mc-mods/jei"));
        assert!(on_forge.fits);
        assert_eq!(on_forge.unavailable, "");
        assert_eq!(on_forge.manual, None);
        assert_eq!(on_forge.side, Side::Both);
        assert_eq!(on_forge.loaders, ["forge"]);
        assert_eq!(on_forge.file, "jei-1.20.1-forge-15.3.0.4.jar");

        // forge mods run on neoforge for 1.20.1 and nothing else
        assert!(version(&raw, Kind::Mods, &server("neoforge", "1.20.1"), None).fits);
        assert!(!version(&raw, Kind::Mods, &server("neoforge", "1.21.1"), None).fits);
        assert!(!version(&raw, Kind::Mods, &server("fabric", "1.20.1"), None).fits);
        assert!(!version(&raw, Kind::Mods, &server("forge", "1.19.2"), None).fits);
    }

    #[test]
    fn a_file_its_author_keeps_to_curseforge() {
        let raw = file(
            r#"{"id":77,"modId":5,"isAvailable":true,"fileName":"secret-1.0.jar","releaseType":2,"fileStatus":4,
                "hashes":[{"value":"ab54c9b0a1f5f5e9b1c5e3d3f5b0a1c2d3e4f5a6","algo":1}],
                "downloadUrl":null,"gameVersions":["1.20.1","Forge","Client"]}"#,
        );
        let listed = version(&raw, Kind::Mods, &server("forge", "1.20.1"), Some("https://www.curseforge.com/minecraft/mc-mods/secret"));

        assert_eq!(listed.unavailable, WITHHELD);
        assert_eq!(listed.manual.as_deref(), Some("https://www.curseforge.com/minecraft/mc-mods/secret/files/77"));
        assert_eq!(listed.side, Side::Client);
        assert_eq!(listed.channel, Channel::Beta);
    }

    #[test]
    fn files_that_cannot_be_installed() {
        let zip = file(r#"{"id":1,"modId":5,"fileName":"old-mod.zip","fileStatus":4,"downloadUrl":"https://edge.forgecdn.net/files/1/1/old-mod.zip","hashes":[{"value":"ab54c9b0a1f5f5e9b1c5e3d3f5b0a1c2d3e4f5a6","algo":1}]}"#);
        assert_eq!(version(&zip, Kind::Mods, &server("forge", "1.7.10"), None).unavailable, "This version is not a jar file.");

        let unchecked = file(r#"{"id":1,"modId":5,"fileName":"a.jar","fileStatus":4,"downloadUrl":"https://edge.forgecdn.net/files/1/1/a.jar","hashes":[]}"#);
        assert_ne!(version(&unchecked, Kind::Mods, &server("forge", "1.7.10"), None).unavailable, "");

        let withdrawn = file(r#"{"id":1,"modId":5,"fileName":"a.jar","fileStatus":9,"isAvailable":false}"#);
        assert_eq!(version(&withdrawn, Kind::Mods, &server("forge", "1.7.10"), None).unavailable, "CurseForge has withdrawn this file.");
    }

    #[test]
    fn plugins_are_for_the_bukkit_family() {
        let raw = file(
            r#"{"id":9187216,"modId":31043,"fileName":"worldedit-bukkit-7.4.6.jar","releaseType":1,"fileStatus":4,
                "hashes":[{"value":"ab54c9b0a1f5f5e9b1c5e3d3f5b0a1c2d3e4f5a6","algo":1}],
                "downloadUrl":"https://edge.forgecdn.net/files/9187/216/worldedit-bukkit-7.4.6.jar",
                "gameVersions":["1.21.8","1.21.4"]}"#,
        );
        assert!(version(&raw, Kind::Plugins, &server("paper", "1.21.4"), None).fits);
        assert!(version(&raw, Kind::Plugins, &server("purpur", "1.21.8"), None).fits);
        assert!(!version(&raw, Kind::Plugins, &server("paper", "1.20.1"), None).fits);

        assert!(has_plugins_for(&server("paper", "1.21.4")));
        assert!(has_plugins_for(&server("spigot", "1.21.4")));
        assert!(has_plugins_for(&server("mohist", "1.20.1")));
        assert!(!has_plugins_for(&server("folia", "1.21.4")));
        assert!(!has_plugins_for(&server("velocity", "3.4")));
        assert!(!has_plugins_for(&server("fabric", "1.21.4")));
    }

    #[test]
    fn newest_files() {
        let raw: RawMod = serde_json::from_str(
            r#"{"id":238222,"gameId":432,"classId":6,"name":"JEI","slug":"jei","latestFilesIndexes":[
                {"gameVersion":"1.21.1","fileId":30,"filename":"jei-neoforge-beta.jar","releaseType":2,"modLoader":6},
                {"gameVersion":"1.21.1","fileId":20,"filename":"jei-neoforge.jar","releaseType":1,"modLoader":6},
                {"gameVersion":"1.21.1","fileId":25,"filename":"jei-fabric.jar","releaseType":1,"modLoader":4},
                {"gameVersion":"1.20.1","fileId":10,"filename":"jei-forge.jar","releaseType":1,"modLoader":1}]}"#,
        )
        .unwrap();

        assert_eq!(
            newest_file(&raw, Kind::Mods, &server("neoforge", "1.21.1")).map(|found| (found.0, found.2)),
            Some((20, Channel::Release))
        );
        assert_eq!(newest_file(&raw, Kind::Mods, &server("fabric", "1.21.1")).map(|found| found.0), Some(25));
        assert_eq!(newest_file(&raw, Kind::Mods, &server("neoforge", "1.20.1")).map(|found| found.0), Some(10));
        assert_eq!(newest_file(&raw, Kind::Mods, &server("forge", "1.21.1")), None);
        assert_eq!(newest_file(&raw, Kind::Mods, &server("quilt", "1.19.2")), None);
    }
}
