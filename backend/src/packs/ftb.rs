// ~100 packs so we grab the whole list once, cache it and search here. installs go through ftb's own server installer (installer/76_ftb.py)

use super::{
    Ask, Body, Card, Channel, Found, Link, Memory, Method, PAGE_SIZE, Page, Picture, Provider, Release, Releases,
    Resolved, Search, cache_key, fetch, http, https, https_opt, is_minecraft_version, long, newest_first, not_found,
    nullable, number, pages, short,
};
use crate::{java::java_for_minecraft, mcjars::user_error, server_info::Origin, settings::McSettings};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::State;

const API: &str = "https://api.feed-the-beast.com/v1/modpacks/public";
const ASK: Ask = Ask::new("Feed The Beast", 16 * 1024 * 1024);
const LIST_TTL: u64 = 15 * 60;
const PACK_TTL: u64 = 10 * 60;
const WITHOUT_SERVER: &[u64] = &[27, 30]; // listed but no server files

#[derive(Deserialize)]
struct RawList {
    #[serde(default, deserialize_with = "nullable")]
    packs: Vec<RawListed>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawListed {
    id: u64,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    synopsis: String,
    #[serde(default)]
    logo: Option<String>,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    featured: bool,
    #[serde(default, deserialize_with = "nullable")]
    modloaders: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    mc_versions: Vec<String>,
    #[serde(default)]
    stats: RawStats,
    #[serde(default, deserialize_with = "nullable")]
    tags: Vec<RawNamed>,
    #[serde(default, deserialize_with = "nullable")]
    versions: Vec<RawListedVersion>,
}

#[derive(Deserialize, Default)]
struct RawStats {
    #[serde(default)]
    plays: f64,
    #[serde(default)]
    installs: f64,
}

#[derive(Deserialize)]
struct RawNamed {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawListedVersion {
    #[serde(default)]
    published_at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Listed { // sort keys + what the card shows
    card: Card,
    featured: bool,
    plays: u64,
}

#[derive(Deserialize)]
struct RawPack {
    #[serde(default, deserialize_with = "nullable")]
    status: String,
    #[serde(default)]
    id: u64,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    synopsis: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default)]
    installs: f64,
    #[serde(default)]
    plays: f64,
    #[serde(default)]
    updated: i64,
    #[serde(default, deserialize_with = "nullable")]
    tags: Vec<RawNamed>,
    #[serde(default, deserialize_with = "nullable")]
    links: Vec<RawLink>,
    #[serde(default, deserialize_with = "nullable")]
    art: Vec<RawArt>,
    #[serde(default, deserialize_with = "nullable")]
    authors: Vec<RawNamed>,
    #[serde(default, deserialize_with = "nullable")]
    versions: Vec<RawVersion>,
    #[serde(default)]
    private: bool,
}

#[derive(Deserialize)]
struct RawLink {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    link: String,
}

#[derive(Deserialize)]
struct RawArt {
    #[serde(default, deserialize_with = "nullable")]
    url: String,
    #[serde(default, rename = "type", deserialize_with = "nullable")]
    kind: String,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
struct RawVersion {
    id: u64,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, rename = "type", deserialize_with = "nullable")]
    kind: String,
    #[serde(default)]
    released: i64,
    #[serde(default)]
    updated: i64,
    #[serde(default)]
    private: bool,
    #[serde(default, deserialize_with = "nullable")]
    targets: Vec<RawTarget>,
    #[serde(default)]
    specs: Option<RawSpecs>,
}

#[derive(Deserialize)]
struct RawTarget {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    version: String,
    #[serde(default, rename = "type", deserialize_with = "nullable")]
    kind: String,
}

#[derive(Deserialize)]
struct RawSpecs {
    #[serde(default)]
    minimum: u64,
    #[serde(default)]
    recommended: u64,
}

#[derive(Deserialize)]
struct RawChangelog {
    #[serde(default, deserialize_with = "nullable")]
    content: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Pack { // ftb sends it all in one go anyway
    page: Page,
    releases: Vec<Release>,
}

fn date(seconds: i64) -> Option<String> {
    (seconds > 0)
        .then(|| chrono::DateTime::from_timestamp(seconds, 0))
        .flatten()
        .map(|time| time.to_rfc3339())
}

fn loader_name(name: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();

    matches!(name.as_str(), "forge" | "neoforge" | "fabric" | "quilt").then_some(name)
}

fn java_release(text: &str) -> Option<u32> { // 21.0.4+7-LTS, 8.0.312+7, 1.8.0_352-b08...
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u32>().unwrap_or(0));
    let first = numbers.next()?;
    let release = if first == 1 { numbers.next()? } else { first };

    (7..=99).contains(&release).then_some(release)
}

impl RawVersion {
    fn target(&self, kind: &str) -> Option<&RawTarget> {
        self.targets.iter().find(|target| target.kind == kind)
    }

    fn release(&self) -> Release {
        let minecraft: Vec<String> = self
            .target("game")
            .map(|game| game.version.clone())
            .filter(|version| is_minecraft_version(version))
            .into_iter()
            .collect();
        let loader = self.target("modloader");

        Release {
            id: self.id.to_string(),
            name: short(&self.name, 80),
            channel: match self.kind.as_str() {
                "alpha" => Channel::Alpha,
                "beta" => Channel::Beta,
                _ => Channel::Release,
            },
            java: self
                .target("runtime")
                .and_then(|runtime| java_release(&runtime.version))
                .unwrap_or_else(|| java_for_minecraft(minecraft.first().map(String::as_str).unwrap_or(""))),
            minecraft,
            loaders: loader.and_then(|loader| loader_name(&loader.name)).into_iter().collect(),
            loader_version: loader
                .map(|loader| short(&loader.version, 60))
                .filter(|version| crate::mcjars::valid_version(version)),
            published: date(if self.released > 0 { self.released } else { self.updated }),
            size: None,
            downloads: None,
            method: Method::Ftb,
            client_pack_possible: false,
            has_changelog: true,
            memory: self
                .specs
                .as_ref()
                .filter(|specs| specs.recommended > 0)
                .map(|specs| Memory {
                    minimum: specs.minimum.min(1024 * 1024),
                    recommended: specs.recommended.min(1024 * 1024),
                }),
            note: None,
        }
    }
}

async fn list(state: &State, settings: &McSettings) -> Result<Vec<Listed>, anyhow::Error> {
    state
        .cache
        .cached(&cache_key(Provider::Ftb, "list"), LIST_TTL, || async move {
            let raw: RawList = fetch(&ASK, http().get(format!("{API}/modpack/all-info")), settings)
                .await?
                .ok_or_else(|| user_error("Feed The Beast's pack list is not there.", StatusCode::BAD_GATEWAY))?;

            Ok::<_, anyhow::Error>(
                raw.packs
                    .into_iter()
                    .filter(|pack| pack.id > 0 && !WITHOUT_SERVER.contains(&pack.id) && !pack.versions.is_empty())
                    .map(|pack| {
                        let mut minecraft: Vec<String> = pack
                            .mc_versions
                            .iter()
                            .filter(|version| is_minecraft_version(version))
                            .cloned()
                            .collect();
                        newest_first(&mut minecraft);

                        Listed {
                            featured: pack.featured,
                            plays: pack.stats.plays.max(0.0) as u64,
                            card: Card {
                                provider: Provider::Ftb,
                                id: pack.id.to_string(),
                                name: short(&pack.name, 120),
                                summary: short(&pack.synopsis, 300),
                                icon: https_opt(&pack.logo),
                                banner: https_opt(&pack.background),
                                author: Some("FTB Team".into()),
                                downloads: Some(pack.stats.installs.max(0.0) as u64),
                                updated: pack
                                    .versions
                                    .first()
                                    .and_then(|version| version.published_at.as_deref())
                                    .map(|date| short(date, 40)),
                                minecraft,
                                loaders: pack.modloaders.iter().filter_map(|name| loader_name(name)).collect(),
                                tags: pack
                                    .tags
                                    .iter()
                                    .map(|tag| short(&tag.name, 30))
                                    .filter(|tag| tag != "FTB" && !is_minecraft_version(tag) && !tag.is_empty()) // every pack is tagged FTB + its mc version, skip those
                                    .take(6)
                                    .collect(),
                            },
                        }
                    })
                    .collect(),
            )
        })
        .await
}

pub async fn search(state: &State, settings: &McSettings, search: &Search) -> Result<Found, anyhow::Error> {
    let words: Vec<String> = search.words.to_lowercase().split_whitespace().map(str::to_string).collect();

    let mut matching: Vec<Listed> = list(state, settings)
        .await?
        .into_iter()
        .filter(|pack| {
            let text = format!("{} {} {}", pack.card.name, pack.card.summary, pack.card.tags.join(" ")).to_lowercase();

            words.iter().all(|word| text.contains(word.as_str()))
        })
        .filter(|pack| {
            search
                .minecraft
                .as_ref()
                .is_none_or(|version| pack.card.minecraft.contains(version))
        })
        .filter(|pack| search.loader.as_ref().is_none_or(|loader| pack.card.loaders.contains(loader)))
        .collect();

    match search.sort.as_deref() {
        Some("installs") => matching.sort_by_key(|pack| std::cmp::Reverse(pack.card.downloads)),
        Some("plays") => matching.sort_by_key(|pack| std::cmp::Reverse(pack.plays)),
        Some("updated") => matching.sort_by(|a, b| b.card.updated.cmp(&a.card.updated)),
        Some("name") => matching.sort_by_key(|pack| pack.card.name.to_lowercase()),
        _ => matching.sort_by_key(|pack| (!pack.featured, std::cmp::Reverse(pack.card.downloads))),
    }

    let total = matching.len() as u64;

    Ok(Found {
        packs: matching
            .into_iter()
            .skip((search.page.saturating_sub(1) * PAGE_SIZE) as usize)
            .take(PAGE_SIZE as usize)
            .map(|pack| pack.card)
            .collect(),
        page: search.page,
        pages: pages(total, PAGE_SIZE),
        total: Some(total),
    })
}

async fn pack(state: &State, settings: &McSettings, pack: &str) -> Result<Pack, anyhow::Error> {
    let id = number(pack)
        .filter(|id| !WITHOUT_SERVER.contains(id))
        .ok_or_else(|| not_found("Feed The Beast has no such pack."))?;

    let found: Option<Pack> = state
        .cache
        .cached(&cache_key(Provider::Ftb, &format!("pack::{id}")), PACK_TTL, || async move {
            let Some(raw) = fetch::<RawPack>(&ASK, http().get(format!("{API}/modpack/{id}")), settings).await? else {
                return Ok::<_, anyhow::Error>(None);
            };
            if raw.status != "success" || raw.id != id || raw.private {
                return Ok(None);
            }

            let mut releases: Vec<Release> = raw
                .versions
                .iter()
                .filter(|version| !version.private && version.kind != "archived" && version.id > 0)
                .map(RawVersion::release)
                .collect();
            releases.sort_by_key(|release| std::cmp::Reverse(release.id.parse::<u64>().unwrap_or(0))); // same rule as their installer, highest id = newest

            let art = |kind: &str| raw.art.iter().find(|art| art.kind == kind).and_then(|art| https(&art.url));
            let mut minecraft: Vec<String> = Vec::new();
            let mut loaders: Vec<String> = Vec::new();
            for release in &releases {
                for version in &release.minecraft {
                    if !minecraft.contains(version) {
                        minecraft.push(version.clone());
                    }
                }
                for loader in &release.loaders {
                    if !loaders.contains(loader) {
                        loaders.push(loader.clone());
                    }
                }
            }
            newest_first(&mut minecraft);

            let page = Page {
                pack: Card {
                    provider: Provider::Ftb,
                    id: id.to_string(),
                    name: short(&raw.name, 120),
                    summary: short(&raw.synopsis, 300),
                    icon: art("square"),
                    banner: art("splash"),
                    author: raw
                        .authors
                        .first()
                        .map(|author| short(&author.name, 60))
                        .filter(|name| !name.is_empty()),
                    downloads: Some(raw.installs.max(0.0) as u64),
                    updated: date(raw.updated),
                    minecraft,
                    loaders,
                    tags: raw
                        .tags
                        .iter()
                        .map(|tag| short(&tag.name, 30))
                        .filter(|tag| tag != "FTB" && !is_minecraft_version(tag) && !tag.is_empty())
                        .take(6)
                        .collect(),
                },
                body: Body::new("markdown", &long(&raw.description, 200_000)),
                gallery: raw
                    .art
                    .iter()
                    .filter(|art| art.kind != "square")
                    .filter_map(|art| {
                        Some(Picture {
                            url: https(&art.url)?,
                            thumbnail: None,
                            title: art.title.as_deref().map(|title| short(title, 120)).filter(|title| !title.is_empty()),
                        })
                    })
                    .take(20)
                    .collect(),
                links: raw
                    .links
                    .iter()
                    .filter_map(|link| {
                        Some(Link {
                            name: Some(short(&link.name, 40)).filter(|name| !name.is_empty())?,
                            url: https(&link.link)?,
                        })
                    })
                    .take(8)
                    .collect(),
                website: Some(format!("https://www.feed-the-beast.com/modpacks/{id}")),
                license: None,
                followers: Some(raw.plays.max(0.0) as u64).filter(|plays| *plays > 0),
                memory: releases.first().and_then(|release| release.memory),
            };

            Ok(Some(Pack { page, releases }))
        })
        .await?;

    found.ok_or_else(|| not_found("Feed The Beast has no such pack."))
}

pub async fn page(state: &State, settings: &McSettings, id: &str) -> Result<Page, anyhow::Error> {
    Ok(pack(state, settings, id).await?.page)
}

pub async fn releases(state: &State, settings: &McSettings, id: &str) -> Result<Releases, anyhow::Error> {
    Ok(Releases {
        releases: pack(state, settings, id).await?.releases,
        page: 1,
        pages: 1,
    })
}

pub async fn changelog(state: &State, settings: &McSettings, id: &str, release: &str) -> Result<Body, anyhow::Error> {
    let pack = pack(state, settings, id).await?;
    let release = pack
        .releases
        .iter()
        .find(|known| known.id == release)
        .ok_or_else(|| not_found("Feed The Beast has no such version of this pack."))?;
    let (pack_id, release_id) = (pack.page.pack.id.as_str(), release.id.as_str());

    state
        .cache
        .cached(
            &cache_key(Provider::Ftb, &format!("changelog::{pack_id}::{release_id}")),
            PACK_TTL,
            || async move {
                let raw = fetch::<RawChangelog>(
                    &ASK,
                    http().get(format!("{API}/modpack/{pack_id}/{release_id}/changelog")),
                    settings,
                )
                .await?;

                Ok::<_, anyhow::Error>(Body::new(
                    "markdown",
                    raw.map(|raw| raw.content).unwrap_or_default().as_str(),
                ))
            },
        )
        .await
}

pub async fn resolve(state: &State, settings: &McSettings, id: &str, release: &str) -> Result<Resolved, anyhow::Error> {
    let pack = pack(state, settings, id).await?;
    let release = pack
        .releases
        .iter()
        .find(|known| known.id == release)
        .ok_or_else(|| not_found("Feed The Beast has no such version of this pack."))?;
    let name = &pack.page.pack.name;

    Ok(Resolved {
        title: format!("{name} {}", release.name),
        source: serde_json::json!({
            "kind": "ftb",
            "pack": pack.page.pack.id.parse::<u64>()?,
            "version": release.id.parse::<u64>()?,
            "hints": {
                "minecraft": release.minecraft.first(),
                "loader": release.loaders.first(),
                "loader_version": release.loader_version,
                "java": release.java,
            },
        }),
        origin: Origin {
            provider: Some("ftb".into()),
            project: Some(pack.page.pack.id.clone()),
            release: Some(release.id.clone()),
            name: Some(name.clone()),
            release_name: Some(release.name.clone()),
            icon: pack.page.pack.icon.clone(),
            ..Default::default()
        },
        slug: Some(name.to_lowercase().replace(' ', "-")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_texts() {
        assert_eq!(java_release("21.0.4+7-LTS"), Some(21));
        assert_eq!(java_release("8.0.312+7"), Some(8));
        assert_eq!(java_release("1.8.0_352-b08"), Some(8));
        assert_eq!(java_release("25.0.2+10-LTS"), Some(25));
        assert_eq!(java_release("11.0.19+7"), Some(11));
        assert_eq!(java_release(""), None);
        assert_eq!(java_release("latest"), None);
    }

    #[test]
    fn a_version_is_read() {
        let version: RawVersion = serde_json::from_str(
            r#"{"specs":{"minimum":6144,"recommended":8192,"id":-1},
                "targets":[{"id":-1,"name":"minecraft","version":"1.21.1","type":"game","updated":0},
                           {"id":-1,"name":"neoforge","version":"21.1.268","type":"modloader","updated":0},
                           {"id":-1,"name":"java","version":"21.0.4+7-LTS","type":"runtime","updated":0}],
                "id":100668,"name":"1.25.0","type":"release","updated":1796372402,"released":1796372402,"private":false}"#,
        )
        .unwrap();
        let release = version.release();

        assert_eq!(release.id, "100668");
        assert_eq!(release.minecraft, ["1.21.1"]);
        assert_eq!(release.loaders, ["neoforge"]);
        assert_eq!(release.loader_version.as_deref(), Some("21.1.268"));
        assert_eq!(release.java, 21);
        assert_eq!(release.memory.unwrap().recommended, 8192);
        assert!(release.published.unwrap().starts_with("2026-12-0"));
    }
}
