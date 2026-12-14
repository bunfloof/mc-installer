// launcher api, no key but every call wants a current launcher build number. server files = whatever link the author set, only offered if it points straight at a file, and the node downloads it

use super::{
    Ask, Body, Card, Channel, Found, Method, Page, Picture, Provider, Release, Releases, Resolved, Search,
    cache_key, fetch, http, https_opt, is_minecraft_version, long, not_found, nullable, plain_id, short,
};
use crate::{java::java_for_minecraft, mcjars::user_error, server_info::Origin, settings::McSettings};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::State;

const API: &str = "https://api.technicpack.net";
const ASK: Ask = Ask::new("Technic", 4 * 1024 * 1024);
const BUILD_TTL: u64 = 6 * 60 * 60;
const SEARCH_TTL: u64 = 10 * 60;
const PACK_TTL: u64 = 30 * 60;

const OFFICIAL: &[(&str, &str)] = &[ // technic's own packs for the empty search (api has no list for that). mc versions are hand fixed, the api's field is wrong for like half of them
    ("tekkit-2", "1.12.2"),
    ("tekkit-smp", "1.12.2"),
    ("hexxit-ii", "1.12.2"),
    ("the-1122-pack", "1.12.2"),
    ("tekkit-legends", "1.7.10"),
    ("blightfall", "1.7.10"),
    ("the-1710-pack", "1.7.10"),
    ("tekkitmain", "1.6.4"),
    ("attack-of-the-bteam", "1.6.4"),
    ("hexxit", "1.5.2"),
    ("voltz", "1.5.2"),
    ("bigdig", "1.5.2"),
    ("tekkitlite", "1.4.7"),
    ("tekkit", "1.2.5"),
];

#[derive(Deserialize)]
struct RawBuild {
    build: u64,
}

#[derive(Deserialize)]
struct RawSearch {
    #[serde(default, deserialize_with = "nullable")]
    modpacks: Vec<RawHit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHit {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default)]
    icon_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPack {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    display_name: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    platform_url: Option<String>,
    #[serde(default)]
    minecraft: Option<String>,
    #[serde(default)]
    installs: f64,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    icon: Option<RawImage>,
    #[serde(default)]
    logo: Option<RawImage>,
    #[serde(default)]
    background: Option<RawImage>,
    #[serde(default)]
    server_pack_url: Option<String>,
}

#[derive(Deserialize)]
struct RawImage {
    #[serde(default)]
    url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Pack {
    page: Page,
    version: Option<String>, // version on the page (launcher pack, server files can be older)
    server_files: Option<String>, // only when the link goes straight to a file
    server_link: Option<String>, // otherwise the raw link so the customer can grab it by hand
}

async fn build(state: &State, settings: &McSettings) -> Result<u64, anyhow::Error> {
    state
        .cache
        .cached(&cache_key(Provider::Technic, "build"), BUILD_TTL, || async move {
            fetch::<RawBuild>(&ASK, http().get(format!("{API}/launcher/version/stable4")), settings)
                .await?
                .map(|raw| raw.build)
                .filter(|build| (1..10_000_000).contains(build))
                .ok_or_else(|| user_error("Technic did not say which launcher build is current.", StatusCode::BAD_GATEWAY))
        })
        .await
}

fn direct_file(link: &str) -> Option<String> { // https, public hostname, and a zip or a share link from one of the two file hosts we understand
    let link = link.trim();
    let url = reqwest::Url::parse(link).ok()?;
    if link.len() > 1000 || !crate::settings::acceptable_download_link(link) {
        return None;
    }

    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    let is_archive = path.ends_with(".zip") || path.ends_with(".tar.gz") || path.ends_with(".tgz");
    let drive_file = host == "drive.google.com" && path.starts_with("/file/d/");

    (is_archive || drive_file).then(|| url.to_string())
}

fn file_name(url: &str) -> String {
    let name = reqwest::Url::parse(url)
        .ok()
        .and_then(|url| url.path_segments().and_then(|mut parts| parts.next_back().map(str::to_string)))
        .unwrap_or_default();

    short(&urlencoding::decode(&name).map(|name| name.into_owned()).unwrap_or(name), 120)
}

async fn pack(state: &State, settings: &McSettings, slug: &str) -> Result<Pack, anyhow::Error> {
    if !plain_id(slug) {
        return Err(not_found("Technic has no such pack."));
    }

    let found: Option<Pack> = state
        .cache
        .cached(&cache_key(Provider::Technic, &format!("pack::{slug}")), PACK_TTL, || async move {
            let build = build(state, settings).await?;
            let Some(raw) = fetch::<RawPack>(
                &ASK,
                http()
                    .get(format!("{API}/modpack/{slug}"))
                    .query(&[("build", build.to_string())]),
                settings,
            )
            .await?
            else {
                return Ok::<_, anyhow::Error>(None);
            };
            if raw.name != slug {
                return Ok(None);
            }

            let image = |image: &Option<RawImage>| image.as_ref().and_then(|image| https_opt(&image.url));
            let official = OFFICIAL.iter().find(|(official, _)| *official == slug);
            let minecraft = official
                .map(|(_, version)| version.to_string())
                .or_else(|| raw.minecraft.clone().filter(|version| is_minecraft_version(version)));
            let background = image(&raw.background);
            let link = raw.server_pack_url.as_deref().map(str::trim).filter(|link| !link.is_empty());

            Ok(Some(Pack {
                page: Page {
                    pack: Card {
                        provider: Provider::Technic,
                        id: slug.to_string(),
                        name: short(if raw.display_name.is_empty() { &raw.name } else { &raw.display_name }, 120),
                        summary: short(raw.description.lines().next().unwrap_or_default(), 300),
                        icon: image(&raw.icon).or_else(|| image(&raw.logo)),
                        banner: background.clone(),
                        author: raw.user.as_deref().map(|user| short(user, 60)).filter(|user| !user.is_empty()),
                        downloads: Some(raw.installs.max(0.0) as u64),
                        updated: None,
                        minecraft: minecraft.into_iter().collect(),
                        loaders: Vec::new(),
                        tags: if official.is_some() { vec!["Official".into()] } else { Vec::new() },
                    },
                    body: Body::new("text", &long(&raw.description, 50_000)),
                    gallery: background
                        .map(|url| Picture {
                            url,
                            thumbnail: None,
                            title: None,
                        })
                        .into_iter()
                        .collect(),
                    links: Vec::new(),
                    website: https_opt(&raw.platform_url),
                    license: None,
                    followers: None,
                    memory: None,
                },
                version: raw.version.as_deref().map(|version| short(version, 60)).filter(|version| !version.is_empty()),
                server_files: link.and_then(direct_file),
                server_link: link
                    .filter(|link| direct_file(link).is_none())
                    .and_then(|link| super::https(link)),
            }))
        })
        .await?;

    found.ok_or_else(|| not_found("Technic has no such pack."))
}

fn bare_card(hit: RawHit) -> Option<Card> {
    plain_id(&hit.slug).then(|| Card {
        provider: Provider::Technic,
        id: hit.slug,
        name: short(&hit.name, 120),
        summary: String::new(),
        icon: https_opt(&hit.icon_url),
        banner: None,
        author: None,
        downloads: None,
        updated: None,
        minecraft: Vec::new(),
        loaders: Vec::new(),
        tags: Vec::new(),
    })
}

pub async fn search(state: &State, settings: &McSettings, search: &Search) -> Result<Found, anyhow::Error> {
    let words = search.words.trim();

    let packs: Vec<Card> = if words.is_empty() {
        let mut cards = Vec::new(); // technic's own packs first (one small cached request each), then whatever the launcher shows as trending
        for (slug, _) in OFFICIAL {
            if let Ok(pack) = pack(state, settings, slug).await {
                cards.push(pack.page.pack);
            }
        }

        let trending: Vec<Card> = state
            .cache
            .cached(&cache_key(Provider::Technic, "trending"), SEARCH_TTL, || async move {
                let build = build(state, settings).await?;
                let raw = fetch::<RawSearch>(
                    &ASK,
                    http().get(format!("{API}/trending")).query(&[("build", build.to_string())]),
                    settings,
                )
                .await?;

                Ok::<_, anyhow::Error>(
                    raw.map(|raw| raw.modpacks.into_iter().filter_map(bare_card).collect())
                        .unwrap_or_default(),
                )
            })
            .await
            .unwrap_or_default();
        for card in trending {
            if !cards.iter().any(|known: &Card| known.id == card.id) {
                cards.push(card);
            }
        }

        cards
    } else {
        state
            .cache
            .cached(
                &cache_key(Provider::Technic, &format!("search::{}", words.to_lowercase())),
                SEARCH_TTL,
                || async move {
                    let build = build(state, settings).await?;
                    let raw = fetch::<RawSearch>(
                        &ASK,
                        http().get(format!("{API}/search")).query(&[
                            ("q", words.to_string()),
                            ("build", build.to_string()),
                            ("limit", "50".to_string()),
                        ]),
                        settings,
                    )
                    .await?;

                    Ok::<_, anyhow::Error>(
                        raw.map(|raw| raw.modpacks.into_iter().filter_map(bare_card).collect::<Vec<Card>>())
                            .unwrap_or_default(),
                    )
                },
            )
            .await?
    };

    Ok(Found {
        total: Some(packs.len() as u64),
        packs,
        page: 1,
        pages: 1,
    })
}

pub async fn page(state: &State, settings: &McSettings, slug: &str) -> Result<Page, anyhow::Error> {
    Ok(pack(state, settings, slug).await?.page)
}

pub async fn releases(state: &State, settings: &McSettings, slug: &str) -> Result<Releases, anyhow::Error> {
    let pack = pack(state, settings, slug).await?;
    let minecraft = pack.page.pack.minecraft.clone();

    Ok(Releases {
        releases: vec![Release {
            id: "current".into(),
            name: match (&pack.server_files, &pack.version) {
                (Some(url), _) => file_name(url),
                (None, Some(version)) => version.clone(),
                (None, None) => "Current version".into(),
            },
            channel: Channel::Release,
            java: java_for_minecraft(minecraft.first().map(String::as_str).unwrap_or("1.12.2")),
            minecraft,
            loaders: Vec::new(),
            loader_version: None,
            published: None,
            size: None,
            downloads: None,
            method: if pack.server_files.is_some() { Method::ServerPack } else { Method::Unavailable },
            client_pack_possible: false,
            has_changelog: false,
            memory: None,
            note: match (&pack.server_files, &pack.server_link) {
                (Some(_), _) => Some(
                    "These are the server files the pack's author links on Technic. \
                     They can be older than the pack in the Technic launcher."
                        .into(),
                ),
                (None, Some(link)) => Some(format!(
                    "The author's link for server files does not lead to a file: {link} \
                     Get the server files there, upload them to this server and install them from the upload."
                )),
                (None, None) => Some(
                    "The author of this pack has published no server files on Technic. \
                     If they offer them elsewhere, upload them to this server and install them from the upload."
                        .into(),
                ),
            },
        }],
        page: 1,
        pages: 1,
    })
}

pub async fn resolve(state: &State, settings: &McSettings, slug: &str) -> Result<Resolved, anyhow::Error> {
    let pack = pack(state, settings, slug).await?;
    let url = pack.server_files.clone().ok_or_else(|| {
        user_error(
            "This pack has no server files that can be fetched automatically.",
            StatusCode::UNPROCESSABLE_ENTITY,
        )
    })?;
    let minecraft = pack.page.pack.minecraft.first().cloned();

    Ok(Resolved {
        title: pack.page.pack.name.clone(),
        source: serde_json::json!({
            "kind": "archive",
            "file": { "url": url },
            "hints": { "minecraft": minecraft },
        }),
        origin: Origin {
            provider: Some("technic".into()),
            project: Some(slug.to_string()),
            release: Some("current".into()),
            name: Some(pack.page.pack.name.clone()),
            release_name: Some(file_name(&url)),
            icon: pack.page.pack.icon.clone(),
            ..Default::default()
        },
        slug: Some(slug.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_to_files_count() {
        assert!(direct_file("https://servers.technicpack.net/Technic/servers/tekkit-legends/Tekkit_Legends_Server_v1.1.1.zip").is_some());
        assert!(direct_file("https://tekxit.b-cdn.net/downloads/tekxit4/20.4.4Tekxit4Server.zip").is_some());
        assert!(direct_file("https://www.dropbox.com/s/abc/Server.zip?dl=0").is_some());
        assert!(direct_file("https://drive.google.com/file/d/1AbCdEfGhIjKlMnOp/view").is_some());
        // nope: web pages, plain http, raw ips, creds in the link
        assert!(direct_file("https://www.gtnewhorizons.com/downloads/").is_none());
        assert!(direct_file("http://apocgaming.net/mp/AS1-4.1.0.zip").is_none());
        assert!(direct_file("https://127.0.0.1/server.zip").is_none());
        assert!(direct_file("https://localhost/server.zip").is_none());
        assert!(direct_file("https://user:pw@example.com/server.zip").is_none());
        assert!(direct_file("").is_none());
    }

    #[test]
    fn names_of_files() {
        assert_eq!(
            file_name("https://vl4.voidswrath.com/release/CrazyCraft%203.zip"),
            "CrazyCraft 3.zip"
        );
        assert_eq!(file_name("https://example.com/"), "");
    }
}
