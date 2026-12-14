//! SpigotMC (https://www.spigotmc.org/resources/), where many Bukkit and BungeeCord plugins
//! still live, some of them nowhere else.
//!
//! SpigotMC itself has no search for programs and hands its files only to people in a
//! browser. What is read here is Spiget (https://spiget.org), a public index of SpigotMC
//! that many plugin tools use: it has a search, and it keeps one copy of the newest file
//! of every free plugin on its own file store.
//!
//! What follows from that:
//! - Only that copy can be installed. The file store states a SHA-1 and the time it took
//!   the copy; the node's download is compared with that SHA-1. SpigotMC publishes no
//!   checksum of its own, so this proves that what arrived is the copy the panel looked
//!   at, not who built it.
//! - The copy can be a version or two behind. Which version it is, is worked out from
//!   when it was taken: the newest version that was out by then. Versions that came out
//!   after it are listed with a link and not installed; older ones are not listed.
//! - Paid plugins, plugins whose author keeps the file on another site, and files that
//!   are not a single jar are shown with why, and a link.
//! - Spiget cannot recognise a file, so what is installed from it is written down in the
//!   server (see `installed`).
//!
//! The only address a node is ever given is built here from a number:
//! `https://cdn.spiget.org/file/spiget-resources/<id>.jar`.

use super::{
    Blocked, Card, Check, Choice, Download, Found, PAGE_SIZE, Page, Platform, Resolved, Search, Side, Source, Version,
    cache_key, choice, download_address, hex, jar_name,
};
use crate::{
    mcjars::user_error,
    packs::{
        Ask, Body, Channel, Link, fetch, fetch_with_headers, http, https, https_opt, is_minecraft_version,
        newest_first, not_found, nullable, number, short,
    },
    settings::McSettings,
};
use axum::http::StatusCode;
use base64::Engine;
use serde::{Deserialize, Serialize};
use shared::State;

const API: &str = "https://api.spiget.org/v2";
const SITE: &str = "https://www.spigotmc.org";
const FILE_HOST: &str = "cdn.spiget.org";
const ASK: Ask = Ask::new("SpigotMC's index", 12 * 1024 * 1024);
const SEARCH_TTL: u64 = 5 * 60;
const PROJECT_TTL: u64 = 10 * 60;
const AUTHOR_TTL: u64 = 24 * 60 * 60;
const MAX_VERSIONS: usize = 30; // newest 30
const NARROWED_PAGE: u64 = 40; // the index can't filter by software or mc version itself, so ask for more and narrow after
const LIST_FIELDS: &str = // what a card needs, otherwise the index sends every icon as text too
    "id,name,tag,premium,external,file,category,author,version,downloads,updateDate,testedVersions,icon.url";
const PAGE_FIELDS: &str = "id,name,tag,premium,external,file,category,author,version,downloads,updateDate,\
     testedVersions,icon.url,description,sourceCodeLink,donationLink,links.discussion";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family { // what kind of server a spigotmc plugin is for, going by its category
    Server, // spigot, paper and forks
    Proxy, // bungeecord and waterfall
    Both, // "Universal", one jar for both
    Other, // not a plugin at all: standalone programs, skript scripts, web pages, datapacks
}

fn family(category: u64) -> Family {
    match category {
        2 | 4..=8 | 14..=18 | 22..=24 | 26 | 28 => Family::Server, // spigot + subcategories, and "Bungee - Spigot" (spigot plugins that talk to a proxy)
        3 | 9..=13 => Family::Proxy, // "Bungee - Proxy" + subcategories
        21 => Family::Both,
        _ => Family::Other,
    }
}

fn category_name(id: u64) -> Option<&'static str> {
    Some(match id {
        2 => "For servers behind BungeeCord",
        3 => "BungeeCord",
        4 => "Spigot",
        5 | 10 => "Transportation",
        6 | 11 | 14 => "Chat",
        7 | 12 | 15 => "Tools and utilities",
        8 | 13 | 16 => "Miscellaneous",
        9 | 26 => "Libraries and APIs",
        17 => "Fun",
        18 => "World management",
        19 => "Standalone programs",
        21 => "Universal",
        22 => "Mechanics",
        23 => "Economy",
        24 => "Game modes",
        25 => "Skript scripts",
        27 => "Web",
        29 => "Data packs",
        _ => return None,
    })
}

pub fn family_of(platform: &Platform) -> Option<Family> { // None = spigotmc has nothing for it
    let has = |name: &str| platform.plugins.iter().any(|loader| loader == name);

    if has("spigot") || has("bukkit") {
        Some(Family::Server)
    } else if has("bungeecord") {
        Some(Family::Proxy)
    } else {
        None
    }
}

pub const ONLY_FOR: &str = "SpigotMC only has plugins for Spigot and Paper servers and for BungeeCord and Waterfall.";

fn needs_platform(platform: &Platform) -> Result<Family, anyhow::Error> {
    family_of(platform).ok_or_else(|| super::unavailable(ONLY_FOR))
}

pub fn categories(platform: &Platform) -> Vec<Choice> { // categories a search can be narrowed to on this kind of server
    match family_of(platform) {
        Some(Family::Proxy) => vec![
            choice("11", "Chat"),
            choice("9", "Libraries and APIs"),
            choice("12", "Tools and utilities"),
            choice("10", "Transportation"),
            choice("13", "Miscellaneous"),
            choice("3", "General"),
        ],
        Some(_) => vec![
            choice("14", "Chat"),
            choice("23", "Economy"),
            choice("17", "Fun"),
            choice("24", "Game modes"),
            choice("26", "Libraries and APIs"),
            choice("22", "Mechanics"),
            choice("15", "Tools and utilities"),
            choice("18", "World management"),
            choice("16", "Miscellaneous"),
            choice("4", "General"),
            choice("2", "For servers behind BungeeCord"),
        ],
        None => Vec::new(),
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawResource {
    #[serde(default, deserialize_with = "nullable")]
    id: u64,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    tag: String,
    #[serde(default, deserialize_with = "nullable")]
    premium: bool,
    #[serde(default, deserialize_with = "nullable")]
    external: bool,
    #[serde(default, deserialize_with = "nullable")]
    file: RawFile,
    #[serde(default, deserialize_with = "nullable")]
    category: RawId,
    #[serde(default, deserialize_with = "nullable")]
    author: RawId,
    #[serde(default, deserialize_with = "nullable")]
    downloads: u64,
    #[serde(default, deserialize_with = "nullable")]
    update_date: i64,
    #[serde(default, deserialize_with = "nullable")]
    tested_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    icon: RawIcon,
    #[serde(default)]
    description: Option<String>, // only on a plugin's own page: the description as base64 html
    #[serde(default)]
    source_code_link: Option<String>,
    #[serde(default)]
    donation_link: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    links: RawLinks,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    #[serde(default, rename = "type", deserialize_with = "nullable")]
    kind: String, // .jar, .zip, .sk, or external when the author only links somewhere
    #[serde(default)]
    external_url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawId {
    #[serde(default, deserialize_with = "nullable")]
    id: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawIcon {
    #[serde(default, deserialize_with = "nullable")]
    url: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct RawLinks {
    #[serde(default)]
    discussion: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
struct RawVersion {
    #[serde(default, deserialize_with = "nullable")]
    id: u64,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    release_date: i64,
    #[serde(default, deserialize_with = "nullable")]
    downloads: u64,
}

#[derive(Deserialize, Default)]
struct RawAuthor {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Copy { // the index's copy of the file, as its file store describes it
    sha1: String,
    size: u64,
    taken: i64, // unix seconds
}

fn date(seconds: i64) -> Option<String> {
    (seconds > 0)
        .then(|| chrono::DateTime::from_timestamp(seconds, 0))
        .flatten()
        .map(|time| time.to_rfc3339())
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

pub fn plain_name(title: &str) -> String { // strips the ads. titles look like "GSit - Modern Sit (Seat and Chair), Lay and Crawl Plugin - 1.16 - 26.2" or "--=[ SuperLobbyPlus | Advanced Lobby ]=--", the name comes first
    let title = short(title, 200);
    let mut rest = title.trim_start_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '[' | '('));

    loop { // labels in front: "[Skript Java Addon] Skellett", "(Abandoned) [Animated Tab] ..."
        let close = match rest.chars().next() {
            Some('[') => ']',
            Some('(') => ')',
            _ => break,
        };
        let after = rest
            .find(close)
            .map(|end| rest[end + 1..].trim_start_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '[' | '(')));
        match after {
            Some(after) if letters(after) >= 3 => rest = after,
            _ => { // nothing after the label, so the name is inside it
                rest = rest[1..].trim_start_matches(|c: char| !c.is_alphanumeric());
                break;
            }
        }
    }

    let mut end = rest.len(); // name ends at the first separator or decoration
    for (at, c) in rest.char_indices() {
        let separator = matches!(c, '|' | '[' | '(' | '{' | ':' | '<' | '>' | '=' | '~' | '*' | '/' | '\\')
            || (!c.is_ascii() && !c.is_alphanumeric())
            || (matches!(c, '-' | '+')
                && rest[..at].ends_with(' ')
                && rest[at + c.len_utf8()..].starts_with([' ', '-', '=', '[', '(']));
        if separator {
            end = at;
            break;
        }
    }
    let name = rest[..end].trim_end_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '!' | '+' | ')'));

    let name = if letters(name) >= 3 { name } else { rest.trim() };
    let name = short(name, 60);
    if name.is_empty() { short(&title, 60) } else { name }
}

fn file_part(text: &str, limit: usize) -> String { // letters, digits, . _ + - only
    let mut part = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '+') {
            part.push(c);
        } else if !part.is_empty() && !part.ends_with(['-', '.']) {
            part.push(if c == '.' { '.' } else { '-' });
        }
        if part.len() >= limit {
            break;
        }
    }

    part.trim_matches(|c| matches!(c, '-' | '.')).to_string()
}

fn file_name(raw: &RawResource, version: &RawVersion) -> String { // the index stores everything as <number>.jar which tells a customer nothing
    let name = file_part(&plain_name(&raw.name), 48);
    let number = file_part(version.name.trim_start_matches(['v', 'V']), 32);

    let built = match (name.is_empty(), number.is_empty()) {
        (false, false) => format!("{name}-{number}.jar"),
        (false, true) => format!("{name}.jar"),
        (true, _) => format!("spigot-{}-{}.jar", raw.id, version.id),
    };

    jar_name(&built).unwrap_or_else(|| format!("spigot-{}-{}.jar", raw.id, version.id))
}

fn page_address(id: u64) -> String {
    format!("{SITE}/resources/{id}/")
}

fn file_address(id: u64) -> String {
    format!("https://{FILE_HOST}/file/spiget-resources/{id}.jar")
}

fn blocked(raw: &RawResource) -> Option<Blocked> { // why nothing of it can be installed from here, going by its entry
    let page = page_address(raw.id);
    let kind = raw.file.kind.trim().to_ascii_lowercase();

    if raw.premium {
        Some(Blocked {
            label: "Paid".into(),
            why: "This is a paid plugin. Buy and download it on SpigotMC, then upload the jar to the plugins folder yourself.".into(),
            link: Some(page),
        })
    } else if raw.external || kind == "external" {
        Some(Blocked {
            label: "Kept elsewhere".into(),
            why: "Its author keeps the file on another site, so it cannot be fetched and checked from here. Look for it on the other tabs first; if it is not there, download it from its author and upload the jar yourself.".into(),
            link: https_opt(&raw.file.external_url).or(Some(page)),
        })
    } else if family(raw.category.id) == Family::Other {
        Some(Blocked {
            label: "Not a plugin".into(),
            why: match category_name(raw.category.id) {
                Some(category) => format!(
                    "SpigotMC lists this under \"{category}\": it is not a plugin that a server loads from its plugins folder."
                ),
                None => "SpigotMC does not list this as a plugin for a server's plugins folder.".into(),
            },
            link: Some(page),
        })
    } else if kind != ".jar" {
        Some(Blocked {
            label: "Not a jar".into(),
            why: format!(
                "SpigotMC has this as a {} file, not as a single plugin jar. Download it there and follow its author's instructions.",
                if kind.is_empty() { "different".into() } else { short(kind.trim_start_matches('.'), 10) }
            ),
            link: Some(page),
        })
    } else {
        None
    }
}

fn family_fits(raw: &RawResource, wanted: Family) -> bool { // whether this category loads on this kind of server at all
    match family(raw.category.id) {
        Family::Both => true,
        Family::Other => false, // non-plugins don't get filtered by server kind, they say themselves why they can't be installed
        family => family == wanted,
    }
}

fn tested_on(tested: &[String], minecraft: &str) -> bool { // authors tick 1.21 for all of 1.21.x, nothing ticked counts as fitting
    tested.is_empty()
        || tested
            .iter()
            .any(|version| version == minecraft || minecraft.strip_prefix(version.as_str()).is_some_and(|rest| rest.starts_with('.')))
}

fn fits(raw: &RawResource, wanted: Family, platform: &Platform) -> bool {
    family_fits(raw, wanted)
        && (wanted == Family::Proxy
            || platform.proxy
            || platform
                .minecraft
                .as_deref()
                .is_none_or(|minecraft| tested_on(&raw.tested_versions, minecraft)))
}

fn loaders(raw: &RawResource) -> Vec<String> {
    let names: &[&str] = match family(raw.category.id) {
        Family::Server => &["spigot"],
        Family::Proxy => &["bungeecord"],
        Family::Both => &["spigot", "bungeecord"],
        Family::Other => &[],
    };

    names.iter().map(|name| name.to_string()).collect()
}

fn tested(raw: &RawResource, limit: usize) -> Vec<String> {
    let mut versions: Vec<String> = raw
        .tested_versions
        .iter()
        .filter(|version| is_minecraft_version(version))
        .cloned()
        .collect();
    newest_first(&mut versions);
    versions.truncate(limit);

    versions
}

fn card(raw: &RawResource) -> Card {
    Card {
        source: Source::Spigot,
        id: raw.id.to_string(),
        name: plain_name(&raw.name),
        summary: short(&raw.tag, 300),
        icon: (!raw.icon.url.trim().is_empty()).then(|| format!("{API}/resources/{}/icon", raw.id)), // the index serves the icon itself, spigotmc's own image url is behind its browser check
        author: None, // lists only have the author's id
        downloads: Some(raw.downloads),
        updated: date(raw.update_date),
        categories: category_name(raw.category.id).map(str::to_string).into_iter().collect(),
        side: Side::Server, // everything on spigotmc is server side
        website: Some(page_address(raw.id)),
        blocked: blocked(raw),
    }
}

fn header_number(headers: &reqwest::header::HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

pub async fn search(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    search: &Search,
) -> Result<Found, anyhow::Error> {
    let wanted = needs_platform(platform)?;
    let narrowed = !search.loaders.is_empty(); // route leaves loaders empty when the customer asked for everything
    let minecraft = search.minecraft.clone().filter(|_| narrowed && wanted != Family::Proxy);
    let category = search
        .category
        .as_deref()
        .and_then(number)
        .filter(|id| categories(platform).iter().any(|known| known.id == id.to_string()));
    let key = cache_key(Source::Spigot, &format!("search::{wanted:?}::{}", search.cache_key()));

    state
        .cache
        .cached(&key, SEARCH_TTL, || async move {
            let nothing = Found {
                items: Vec::new(),
                page: search.page,
                pages: search.page.max(1),
                total: Some(0),
            };
            let words = search.words.trim();
            if !words.is_empty() && words.chars().all(|c| c == '.') { // dots alone would get read as part of the url
                return Ok::<_, anyhow::Error>(nothing);
            }

            let address = if !words.is_empty() {
                format!("{API}/search/resources/{}", urlencoding::encode(words))
            } else if let Some(category) = category {
                format!("{API}/categories/{category}/resources")
            } else if wanted == Family::Proxy {
                format!("{API}/categories/3/resources") // no list of everything for proxies, this is their main category
            } else {
                format!("{API}/resources/free")
            };
            let sort = match search.sort.as_deref() {
                Some("updated") => "-updateDate",
                Some("newest") => "-releaseDate",
                _ => "-downloads",
            };
            let size = if narrowed { NARROWED_PAGE } else { PAGE_SIZE };
            let mut query = vec![
                ("size", size.to_string()),
                ("page", search.page.to_string()),
                ("sort", sort.to_string()),
                ("fields", LIST_FIELDS.to_string()),
            ];
            if !words.is_empty() {
                query.push(("field", "name".to_string()));
            }

            let Some((raw, headers)) = // index says "not found" when a search finds nothing
                fetch_with_headers::<Vec<RawResource>>(&ASK, http().get(address).query(&query), settings).await?
            else {
                return Ok(nothing);
            };

            let items: Vec<Card> = raw
                .iter()
                .filter(|resource| resource.id > 0)
                .filter(|resource| words.is_empty() || category.is_none_or(|category| resource.category.id == category)) // the index can't narrow a word search to a category
                .filter(|resource| {
                    !narrowed
                        || (family_fits(resource, wanted)
                            && minecraft
                                .as_deref()
                                .is_none_or(|minecraft| tested_on(&resource.tested_versions, minecraft)))
                })
                .map(card)
                .collect();
            let unchanged = items.len() == raw.len();

            Ok(Found {
                items,
                page: search.page,
                pages: header_number(&headers, "x-page-count").unwrap_or(search.page).clamp(1, 500),
                total: header_number(&headers, "x-total").filter(|_| unchanged), // once we drop entries the index's count isn't ours anymore
            })
        })
        .await
}

async fn project(state: &State, settings: &McSettings, id: &str) -> Result<RawResource, anyhow::Error> {
    let Some(id) = number(id) else {
        return Err(not_found("SpigotMC has no such plugin."));
    };

    state
        .cache
        .cached(&cache_key(Source::Spigot, &format!("project::{id}")), PROJECT_TTL, || async move {
            Ok::<_, anyhow::Error>( // cache "none" too (see hangar::project)
                fetch::<RawResource>(
                    &ASK,
                    http().get(format!("{API}/resources/{id}")).query(&[("fields", PAGE_FIELDS)]),
                    settings,
                )
                .await?
                .filter(|resource| resource.id == id),
            )
        })
        .await?
        .ok_or_else(|| not_found("SpigotMC has no such plugin."))
}

async fn author(state: &State, settings: &McSettings, id: u64) -> Option<String> {
    if id == 0 {
        return None;
    }

    state
        .cache
        .cached(&cache_key(Source::Spigot, &format!("author::{id}")), AUTHOR_TTL, || async move {
            let raw = fetch::<RawAuthor>(&ASK, http().get(format!("{API}/authors/{id}")).query(&[("fields", "name")]), settings)
                .await?
                .unwrap_or_default();

            Ok::<_, anyhow::Error>(short(&raw.name, 60))
        })
        .await
        .ok()
        .filter(|name| !name.is_empty())
}

fn description(raw: &RawResource) -> String {
    let Some(packed) = raw.description.as_deref() else {
        return String::new();
    };
    let packed: String = packed.chars().filter(|c| !c.is_whitespace()).collect();

    base64::engine::general_purpose::STANDARD
        .decode(packed)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

pub async fn page(state: &State, settings: &McSettings, id: &str) -> Result<Page, anyhow::Error> {
    let raw = project(state, settings, id).await?;
    let mut card = card(&raw);
    card.author = author(state, settings, raw.author.id).await;

    let mut links = Vec::new();
    let mut link = |name: &str, url: Option<String>| {
        if let Some(url) = url {
            links.push(Link { name: name.into(), url });
        }
    };
    link("Source code", https_opt(&raw.source_code_link));
    link(
        "Discussion",
        raw.links
            .discussion
            .as_deref()
            .filter(|path| path.starts_with("threads/") && !path.contains(".."))
            .and_then(|path| https(&format!("{SITE}/{path}"))),
    );
    link("Donate", https_opt(&raw.donation_link));

    Ok(Page {
        card,
        body: Body::new("html", &description(&raw)), // spigotmc's own html, the page rebuilds it from a short list of harmless elements
        links,
        license: None,
        loaders: loaders(&raw),
        minecraft: tested(&raw, 60),
    })
}

async fn copy(state: &State, settings: &McSettings, id: u64) -> Result<Option<Copy>, anyhow::Error> { // None = no copy
    state
        .cache
        .cached(&cache_key(Source::Spigot, &format!("copy::{id}")), PROJECT_TTL, || async move {
            let unreachable = || user_error("SpigotMC's file store cannot be reached right now.", StatusCode::BAD_GATEWAY);
            crate::packs::allowance("SpigotMC's file store")?;
            let response = http()
                .head(file_address(id))
                .header(reqwest::header::USER_AGENT, settings.user_agent())
                .send()
                .await
                .map_err(|_| unreachable())?;

            let status = response.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(unreachable());
            }
            if status != reqwest::StatusCode::OK {
                return Ok::<_, anyhow::Error>(None);
            }

            let headers = response.headers();
            let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::trim);

            Ok((|| {
                Some(Copy {
                    sha1: hex(text("x-bz-content-sha1")?, 40)?,
                    size: text("content-length")?.parse().ok().filter(|size| *size > 0)?,
                    taken: text("x-bz-upload-timestamp")?.parse::<i64>().ok().filter(|time| *time > 0)? / 1000,
                })
            })())
        })
        .await
}

async fn raw_versions(state: &State, settings: &McSettings, id: u64) -> Result<Vec<RawVersion>, anyhow::Error> {
    state
        .cache
        .cached(&cache_key(Source::Spigot, &format!("versions::{id}")), PROJECT_TTL, || async move {
            let mut versions = fetch::<Vec<RawVersion>>(
                &ASK,
                http().get(format!("{API}/resources/{id}/versions")).query(&[
                    ("size", MAX_VERSIONS.to_string()),
                    ("sort", "-releaseDate".to_string()),
                    ("fields", "id,name,releaseDate,downloads".to_string()),
                ]),
                settings,
            )
            .await?
            .unwrap_or_default();
            versions.retain(|version| version.id > 0 && version.release_date > 0);
            versions.sort_by(|a, b| (b.release_date, b.id).cmp(&(a.release_date, a.id)));
            versions.truncate(MAX_VERSIONS);

            Ok::<_, anyhow::Error>(versions)
        })
        .await
}

fn copied(versions: &[RawVersion], copy: &Copy) -> Option<usize> { // newest version that was out when the copy was taken
    versions.iter().position(|version| version.release_date <= copy.taken)
}

fn listed(raw: &RawResource, versions: &[RawVersion], copy: Option<&Copy>, platform: &Platform) -> Vec<Version> { // newest first: the one the index has a copy of (only installable one) + anything newer. nothing installable = just the newest, saying why
    let page = page_address(raw.id);
    let blocked = blocked(raw);
    let at = copy.and_then(|copy| copied(versions, copy));
    let fits = family_of(platform).is_some_and(|wanted| fits(raw, wanted, platform));

    versions
        .iter()
        .enumerate()
        .take(at.map_or(1, |at| at + 1))
        .map(|(index, version)| {
            let name = Some(short(&version.name, 80))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| version.id.to_string());
            let (unavailable, manual) = match (&blocked, copy, at) {
                (Some(blocked), _, _) => (blocked.why.clone(), blocked.link.clone()),
                (None, None, _) => (
                    "SpigotMC's index has no copy of this file. Download it on SpigotMC and upload the jar yourself."
                        .to_string(),
                    Some(page.clone()),
                ),
                (None, Some(_), None) => (
                    "The copy that can be fetched from here is older than every version listed, so it is not offered. Download the plugin on SpigotMC and upload the jar yourself.".to_string(),
                    Some(page.clone()),
                ),
                (None, Some(_), Some(at)) if index == at => (String::new(), None),
                (None, Some(_), Some(at)) => (
                    format!(
                        "So far this version can only be downloaded on SpigotMC itself: the copy that can be fetched from here is still {}.",
                        short(&versions[at].name, 40)
                    ),
                    Some(page.clone()),
                ),
            };
            let installable = unavailable.is_empty();

            Version {
                id: version.id.to_string(),
                name,
                channel: Channel::Release, // spigotmc has no beta/alpha channels
                minecraft: tested(raw, 40), // spigotmc says this per plugin, not per version
                loaders: loaders(raw),
                published: date(version.release_date),
                downloads: Some(version.downloads),
                size: copy.map(|copy| copy.size).filter(|_| installable),
                file: if installable { file_name(raw, version) } else { String::new() },
                fits,
                unavailable,
                manual,
                side: Side::Server,
            }
        })
        .collect()
}

pub async fn versions(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    id: &str,
    fitting: bool,
) -> Result<Vec<Version>, anyhow::Error> {
    needs_platform(platform)?;
    let raw = project(state, settings, id).await?;
    let versions = raw_versions(state, settings, raw.id).await?;
    let copy = match blocked(&raw) {
        Some(_) => None,
        None => copy(state, settings, raw.id).await?,
    };

    Ok(listed(&raw, &versions, copy.as_ref(), platform)
        .into_iter()
        .filter(|version| !fitting || version.fits)
        .collect())
}

pub async fn resolve(
    state: &State,
    settings: &McSettings,
    platform: &Platform,
    id: &str,
    wanted: Option<&str>,
) -> Result<Resolved, anyhow::Error> {
    let family = needs_platform(platform)?;
    let raw = project(state, settings, id).await?;
    let versions = raw_versions(state, settings, raw.id).await?;
    let copy = match blocked(&raw) {
        Some(_) => None,
        None => copy(state, settings, raw.id).await?,
    };
    let listed = listed(&raw, &versions, copy.as_ref(), platform);

    let version = match wanted {
        Some(wanted) => listed
            .into_iter()
            .find(|version| version.id == wanted)
            .ok_or_else(|| not_found("SpigotMC has no such version."))?,
        None => {
            if blocked(&raw).is_none() && !family_fits(&raw, family) { // a plugin for the other server kind never loads, whatever version
                return Err(user_error(
                    format!("{} has no version for what this server runs.", plain_name(&raw.name)),
                    StatusCode::NOT_FOUND,
                ));
            }
            let at = listed.iter().position(|version| version.unavailable.is_empty()).unwrap_or(0); // the fetchable one, or the newest (which says why) if none are
            listed
                .into_iter()
                .nth(at)
                .ok_or_else(|| not_found("SpigotMC lists no version of this plugin."))?
        }
    };

    let download = copy
        .filter(|_| version.unavailable.is_empty())
        .and_then(|copy| {
            Some(Download {
                url: download_address(&file_address(raw.id), &[FILE_HOST])?,
                check: Check::Sha1(copy.sha1),
            })
        });

    Ok(Resolved {
        download,
        card: card(&raw),
        version,
        needs: Vec::new(), // spigotmc only has deps as words in the description
        needs_elsewhere: Vec::new(),
        clashes: Vec::new(),
    })
}

pub async fn card_of(state: &State, settings: &McSettings, id: &str) -> Option<Card> { // for installed files we only know by number
    project(state, settings, id).await.ok().map(|raw| card(&raw))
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

    fn resource(json: &str) -> RawResource {
        serde_json::from_str(json).unwrap()
    }

    fn version(id: u64, name: &str, release_date: i64) -> RawVersion {
        RawVersion {
            id,
            name: name.into(),
            release_date,
            downloads: 10,
        }
    }

    const FREE: &str = r#"{"id": 62325, "name": "GSit - Modern Sit (Seat and Chair), Lay and Crawl Plugin - 1.16 - 26.2",
        "tag": "Relax with other players on nice seats!", "premium": false, "external": false,
        "file": {"type": ".jar", "size": 792.8, "sizeUnit": "KB", "url": "resources/gsit.62325/download?version=663676"},
        "category": {"id": 22}, "author": {"id": 5}, "version": {"id": 663676}, "downloads": 900000,
        "updateDate": 1796855640, "testedVersions": ["1.20", "1.21", "26.1"],
        "icon": {"url": "data/resource_icons/62/62325.jpg?1"}}"#;

    #[test]
    fn which_servers() {
        for software in ["spigot", "paper", "purpur", "bukkit", "mohist", "arclight"] {
            assert_eq!(family_of(&server(software, Some("1.21.4"))), Some(Family::Server), "{software}");
        }
        for software in ["bungeecord", "waterfall"] {
            assert_eq!(family_of(&server(software, None)), Some(Family::Proxy), "{software}");
        }
        for software in ["folia", "velocity", "sponge", "forge", "fabric", "vanilla"] { // folia and velocity load neither, mod loaders and vanilla load no plugins
            assert_eq!(family_of(&server(software, Some("1.21.4"))), None, "{software}");
        }

        assert!(categories(&server("paper", None)).iter().all(|category| family(category.id.parse().unwrap()) == Family::Server));
        assert!(categories(&server("waterfall", None)).iter().all(|category| family(category.id.parse().unwrap()) == Family::Proxy));
        assert!(categories(&server("fabric", None)).is_empty());
    }

    #[test]
    fn names_without_the_advertising() {
        for (title, name) in [
            ("LuckPerms", "LuckPerms"),
            ("GSit - Modern Sit (Seat and Chair), Lay and Crawl Plugin - 1.16 - 26.2", "GSit"),
            ("BetterRTP | Random Wild Teleport", "BetterRTP"),
            ("ItemEdit [1.8.x-26.x]", "ItemEdit"),
            ("--=[ SuperLobbyPlus | Advanced Lobby Plugin ]=--", "SuperLobbyPlus"),
            ("[Skript Java Addon] Skellett", "Skellett"),
            ("(Abandoned) [Animated Tab] - Tab plugin", "Tab plugin"),
            ("/Hub Command", "Hub Command"),
            ("Dynmap®", "Dynmap"),
            ("\u{2b55}\u{fe0f} SkinsRestorer File Generator \u{2b55}\u{fe0f}  100% Accurate Skins", "SkinsRestorer File Generator"),
            ("Warps, Portals and more! | Warp System", "Warps, Portals and more!"),
            ("CoreProtect Community Edition", "CoreProtect Community Edition"),
            ("Multiverse-Core", "Multiverse-Core"),
            ("Simple Tpa", "Simple Tpa"),
            ("Party and Friends For Bungee/Velocity", "Party and Friends For Bungee"),
            ("[2LS] AntiBot - The Ultimate AntiBot Plugin", "AntiBot"),
            ("zTag | Change Playernames & more", "zTag"),
            ("SuperVanish >> Be invisible", "SuperVanish"),
            ("EssentialsX", "EssentialsX"),
            ("C++", "C++"),
            ("[AB]", "AB]"),
        ] {
            assert_eq!(plain_name(title), name, "{title:?}");
        }
        assert_eq!(plain_name(""), ""); // nothing a catalogue sends leaves this empty or too long
        assert!(plain_name(&"x".repeat(500)).len() <= 60);
        assert_eq!(plain_name("★★★"), "★★★");
    }

    #[test]
    fn file_names() {
        let raw = resource(FREE);
        assert_eq!(file_name(&raw, &version(1, "3.9.0", 1)), "GSit-3.9.0.jar");
        assert_eq!(file_name(&raw, &version(1, "v2.4 (hotfix)", 1)), "GSit-2.4-hotfix.jar");
        assert_eq!(file_name(&raw, &version(1, "", 1)), "GSit.jar");
        assert_eq!(file_name(&raw, &version(1, "../../1.0", 1)), "GSit-1.0.jar"); // nothing from a title or version name gets out of the folder
        assert_eq!(file_name(&raw, &version(1, "1..2", 1)), "GSit-1.2.jar");

        let odd = resource(r#"{"id": 9, "name": "../../etc/passwd"}"#);
        assert_eq!(file_name(&odd, &version(7, "1.0", 1)), "etc-1.0.jar");
        let nameless = resource(r#"{"id": 9, "name": "★★★"}"#);
        assert_eq!(file_name(&nameless, &version(7, "1.0", 1)), "spigot-9-7.jar");
        let long = resource(&format!(r#"{{"id": 9, "name": "{}"}}"#, "Long ".repeat(40)));
        let name = file_name(&long, &version(7, &"9".repeat(80), 1));
        assert!(name.len() <= 90 && jar_name(&name).is_some(), "{name}");
    }

    #[test]
    fn what_cannot_be_installed() {
        assert!(blocked(&resource(FREE)).is_none());

        let paid = resource(r#"{"id": 987, "name": "VoteParty", "premium": true, "file": {"type": ".jar"}, "category": {"id": 15}}"#);
        assert_eq!(blocked(&paid).unwrap().label, "Paid");

        let elsewhere = resource(
            r#"{"id": 9089, "name": "EssentialsX", "external": true, "category": {"id": 15},
                "file": {"type": "external", "externalUrl": "https://github.com/EssentialsX/Essentials/releases"}}"#,
        );
        let why = blocked(&elsewhere).unwrap();
        assert_eq!(why.label, "Kept elsewhere");
        assert_eq!(why.link.as_deref(), Some("https://github.com/EssentialsX/Essentials/releases"));
        let odd = resource( // links that aren't plain https don't get passed on
            r#"{"id": 9089, "external": true, "category": {"id": 15},
                "file": {"type": "external", "externalUrl": "javascript:alert(1)"}}"#,
        );
        assert_eq!(blocked(&odd).unwrap().link.as_deref(), Some("https://www.spigotmc.org/resources/9089/"));

        let zip = resource(r#"{"id": 313, "name": "BungeeTabListPlus", "file": {"type": ".zip"}, "category": {"id": 3}}"#);
        assert_eq!(blocked(&zip).unwrap().label, "Not a jar");
        let script = resource(r#"{"id": 5, "name": "Stats", "file": {"type": ".jar"}, "category": {"id": 25}}"#);
        assert_eq!(blocked(&script).unwrap().label, "Not a plugin");
        let unknown = resource(r#"{"id": 5, "name": "Stats", "file": {"type": ".jar"}}"#);
        assert_eq!(blocked(&unknown).unwrap().label, "Not a plugin");
    }

    #[test]
    fn what_fits_a_server() {
        let raw = resource(FREE);
        assert!(fits(&raw, Family::Server, &server("paper", Some("1.21.4"))));
        assert!(fits(&raw, Family::Server, &server("paper", Some("1.20"))));
        assert!(fits(&raw, Family::Server, &server("paper", Some("26.1.2"))));
        assert!(!fits(&raw, Family::Server, &server("paper", Some("1.2.5")))); // "1.2" isn't a prefix of 1.21
        assert!(!fits(&raw, Family::Server, &server("paper", Some("1.19.4"))));
        assert!(fits(&raw, Family::Server, &server("paper", None)));
        assert!(!fits(&raw, Family::Proxy, &server("waterfall", None))); // spigot plugins never load on a proxy

        let untested = resource(r#"{"id": 1, "category": {"id": 14}}"#);
        assert!(fits(&untested, Family::Server, &server("spigot", Some("1.8.8"))));
        let universal = resource(r#"{"id": 1, "category": {"id": 21}, "testedVersions": ["1.8"]}"#);
        assert!(fits(&universal, Family::Proxy, &server("bungeecord", None)));
        assert!(!fits(&universal, Family::Server, &server("paper", Some("1.21.4"))));
        let proxy = resource(r#"{"id": 1, "category": {"id": 12}}"#);
        assert!(fits(&proxy, Family::Proxy, &server("waterfall", None)));
        assert!(!fits(&proxy, Family::Server, &server("paper", Some("1.21.4"))));
    }

    #[test]
    fn which_version_the_copy_is() {
        let raw = resource(FREE);
        let paper = server("paper", Some("1.21.4"));
        let versions = [
            version(663676, "3.9.0", 3000),
            version(659108, "3.8.0", 2000),
            version(653089, "3.7.0", 1000),
        ];
        let copy = |taken: i64| Copy {
            sha1: "a".repeat(40),
            size: 811807,
            taken,
        };
        let installable = |taken: i64| -> Vec<String> {
            listed(&raw, &versions, Some(&copy(taken)), &paper)
                .into_iter()
                .filter(|version| version.unavailable.is_empty())
                .map(|version| version.name)
                .collect()
        };

        assert_eq!(installable(3500), ["3.9.0"]); // taken after the newest version came out = that version
        assert_eq!(installable(2999), ["3.8.0"]); // taken before = whatever was newest then
        assert_eq!(installable(1000), ["3.7.0"]);
        assert!(installable(999).is_empty()); // older than everything listed, nobody knows what it is

        let behind = listed(&raw, &versions, Some(&copy(2500)), &paper); // newer stuff is listed above it with where to get it, older stuff isn't listed
        assert_eq!(behind.len(), 2);
        assert!(behind[0].unavailable.contains("still 3.8.0"), "{}", behind[0].unavailable);
        assert_eq!(behind[0].manual.as_deref(), Some("https://www.spigotmc.org/resources/62325/"));
        assert_eq!(behind[1].file, "GSit-3.8.0.jar");
        assert_eq!(behind[1].size, Some(811807));
        assert!(behind[1].fits);
        assert!(behind.iter().all(|version| version.file.is_empty() == !version.unavailable.is_empty()));
        assert_eq!(listed(&raw, &versions, Some(&copy(3500)), &paper).len(), 1);

        let too_old = listed(&raw, &versions, Some(&copy(999)), &paper); // nothing to install, just the newest saying why
        assert!(too_old.len() == 1 && too_old[0].unavailable.contains("older than every version"));
        let none = listed(&raw, &versions, None, &paper);
        assert!(none.len() == 1 && none[0].unavailable.contains("no copy"));
        let paid = resource(r#"{"id": 987, "name": "VoteParty", "premium": true, "file": {"type": ".jar"}, "category": {"id": 15}}"#);
        let paid = listed(&paid, &versions, Some(&copy(3500)), &paper);
        assert!(paid.len() == 1 && paid[0].unavailable.contains("paid plugin"));
        assert!(listed(&raw, &[], Some(&copy(3500)), &paper).is_empty());
    }

    #[test]
    fn cards_and_addresses() {
        let card = card(&resource(FREE));
        assert_eq!(card.id, "62325");
        assert_eq!(card.name, "GSit");
        assert_eq!(card.icon.as_deref(), Some("https://api.spiget.org/v2/resources/62325/icon"));
        assert_eq!(card.website.as_deref(), Some("https://www.spigotmc.org/resources/62325/"));
        assert_eq!(card.categories, ["Mechanics"]);
        assert_eq!(card.updated.as_deref(), Some("2026-12-09T22:34:00+00:00"));
        assert!(card.blocked.is_none());
        assert!(super::card(&resource(r#"{"id": 1}"#)).icon.is_none());

        assert_eq!( // the one url a node ever gets
            download_address(&file_address(62325), &[FILE_HOST]).as_deref(),
            Some("https://cdn.spiget.org/file/spiget-resources/62325.jar")
        );

        let packed = base64::engine::general_purpose::STANDARD.encode("<b>Sit</b> anywhere");
        let described = resource(&format!(r#"{{"id": 1, "description": "{packed}"}}"#));
        assert_eq!(description(&described), "<b>Sit</b> anywhere");
        assert_eq!(description(&resource(r#"{"id": 1, "description": "not base64 !"}"#)), "");
        assert_eq!(description(&resource(r#"{"id": 1}"#)), "");
    }
}
