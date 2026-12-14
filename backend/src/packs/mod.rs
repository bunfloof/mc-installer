// shared bits for the catalogue modules: same shapes for every catalogue, fetching/bounding, name -> module. everything that comes back is untrusted (cut to length, no control chars, https only). descriptions pass through and the page sanitizes them

use crate::{mcjars::user_error, server_info::Origin, settings::McSettings};
use axum::http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use shared::State;
use std::{sync::LazyLock, time::Duration};
use utoipa::ToSchema;

pub mod curseforge;
pub mod ftb;
pub mod modrinth;
pub mod resolve;
pub mod technic;
pub mod voidswrath;

pub const PAGE_SIZE: u64 = 24; // cards per search page

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("failed to build the http client for the modpack catalogues")
});

pub fn http() -> &'static reqwest::Client {
    &CLIENT
}

pub const REQUESTS_PER_MINUTE: u32 = 240; // per service, panel wide. route limits are per server and one call can fan out into many, without this someone scripting the routes could get our ip or cf key blocked for everyone. modrinth (the strictest) allows 300

pub const REQUESTS_PER_SERVER: u32 = 120; // one server's share so one customer can't eat everyone's

tokio::task_local! {
    static ASKED_FOR: uuid::Uuid; // set by for_server
}

pub async fn for_server<T>(server: uuid::Uuid, work: impl Future<Output = T>) -> T { // whatever it asks a catalogue counts as that server's
    ASKED_FOR.scope(server, work).await
}

#[derive(Default)]
struct Sent { // one minute's worth of requests
    minute: i64,
    all: std::collections::HashMap<&'static str, u32>,
    by_server: std::collections::HashMap<(&'static str, uuid::Uuid), u32>,
}

#[derive(Debug, PartialEq, Eq)]
enum Allowance {
    Granted,
    ServerUsedUp,
    PanelUsedUp,
}

impl Sent {
    fn count(&mut self, service: &'static str, server: Option<uuid::Uuid>, minute: i64) -> Allowance { // unless an allowance is used up
        if self.minute != minute {
            *self = Sent { minute, ..Default::default() }; // new minute, both maps start empty so neither grows forever
        }

        if let Some(server) = server // server's share first, a request refused there costs the others nothing
            && self.by_server.get(&(service, server)).is_some_and(|sent| *sent >= REQUESTS_PER_SERVER)
        {
            return Allowance::ServerUsedUp;
        }
        if self.all.get(service).is_some_and(|sent| *sent >= REQUESTS_PER_MINUTE) {
            return Allowance::PanelUsedUp;
        }

        if let Some(server) = server {
            *self.by_server.entry((service, server)).or_default() += 1;
        }
        *self.all.entry(service).or_default() += 1;

        Allowance::Granted
    }
}

static SENT: LazyLock<std::sync::Mutex<Sent>> = LazyLock::new(Default::default);

pub fn allowance(service: &'static str) -> Result<(), anyhow::Error> { // call right before sending, Err = don't send
    let server = ASKED_FOR.try_with(|server| *server).ok();
    let minute = chrono::Utc::now().timestamp().div_euclid(60);
    let granted = SENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .count(service, server, minute);

    let who = match granted {
        Allowance::Granted => return Ok(()),
        Allowance::ServerUsedUp => "This server",
        Allowance::PanelUsedUp => "This panel",
    };
    tracing::debug!(server = ?server, service, "a request to a catalogue was not sent: {who} used up this minute's allowance"); // so whoever runs the panel can see which server it was

    Err(user_error(
        format!("{who} has asked {service} a great deal in the last minute. Try again in a minute."),
        StatusCode::BAD_GATEWAY,
    ))
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Modrinth,
    Curseforge,
    Ftb,
    Technic,
    Voidswrath,
}

impl Provider {
    pub const ALL: [Provider; 5] = [
        Provider::Modrinth,
        Provider::Curseforge,
        Provider::Ftb,
        Provider::Technic,
        Provider::Voidswrath,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Provider::Modrinth => "modrinth",
            Provider::Curseforge => "curseforge",
            Provider::Ftb => "ftb",
            Provider::Technic => "technic",
            Provider::Voidswrath => "voidswrath",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Modrinth => "Modrinth",
            Provider::Curseforge => "CurseForge",
            Provider::Ftb => "Feed The Beast",
            Provider::Technic => "Technic",
            Provider::Voidswrath => "Voids Wrath",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.id() == text)
    }
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

fn choice(id: &str, name: &str) -> Choice {
    Choice {
        id: id.into(),
        name: name.into(),
    }
}

/// A catalogue and what its search can do.
#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct ProviderInfo {
    pub id: Provider,
    pub name: String,
    pub homepage: String,
    /// Why it can't be used right now. Empty = it can.
    pub unavailable: String,
    /// Sort orders, the first is the default.
    #[schema(inline)]
    pub sorts: Vec<Choice>,
    pub filter_minecraft: bool,
    pub filter_loader: bool,
    /// Has client-only packs, hidden unless asked for.
    pub has_client_packs: bool,
    /// Search needs words, without them a fixed selection shows.
    pub search_needs_words: bool,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Card {
    pub provider: Provider,
    /// Pack id at its catalogue.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub icon: Option<String>,
    /// Wide banner image, if the catalogue has one.
    pub banner: Option<String>,
    pub author: Option<String>,
    pub downloads: Option<u64>,
    pub updated: Option<String>,
    /// Minecraft versions the pack exists for, newest first.
    pub minecraft: Vec<String>,
    pub loaders: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug, Default)]
pub struct Body {
    /// `markdown`, `html` or `text`. Never trusted, the page that shows it makes it safe.
    pub format: String,
    pub content: String,
}

impl Body {
    pub fn new(format: &str, content: &str) -> Self {
        Self {
            format: format.into(),
            content: long(content, 200_000),
        }
    }
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Picture {
    pub url: String,
    pub thumbnail: Option<String>,
    pub title: Option<String>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Link {
    pub name: String,
    pub url: String,
}

/// Memory the pack's makers ask for, in MB.
#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Memory {
    pub minimum: u64,
    pub recommended: u64,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Page {
    #[schema(inline)]
    pub pack: Card,
    #[schema(inline)]
    pub body: Body,
    #[schema(inline)]
    pub gallery: Vec<Picture>,
    #[schema(inline)]
    pub links: Vec<Link>,
    /// The pack's page at its catalogue.
    pub website: Option<String>,
    pub license: Option<String>,
    pub followers: Option<u64>,
    #[schema(inline)]
    pub memory: Option<Memory>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Release,
    Beta,
    Alpha,
}

/// How a pack version gets onto a server.
#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// The author's published server files, used as is.
    ServerPack,
    /// Built from the client pack, client-only mods get set aside.
    ClientPack,
    /// FTB's own server installer.
    Ftb,
    /// The catalogue has nothing a server can be built from.
    Unavailable,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Release {
    pub id: String,
    pub name: String,
    pub channel: Channel,
    pub minecraft: Vec<String>,
    pub loaders: Vec<String>,
    pub loader_version: Option<String>,
    pub published: Option<String>,
    /// Bytes to download, if the catalogue says.
    pub size: Option<u64>,
    pub downloads: Option<u64>,
    pub method: Method,
    /// A version with a server pack can still be built from the client pack on request.
    pub client_pack_possible: bool,
    /// Java release the server will need.
    pub java: u32,
    pub has_changelog: bool,
    #[schema(inline)]
    pub memory: Option<Memory>,
    /// For `unavailable`: why.
    pub note: Option<String>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Releases {
    #[schema(inline)]
    pub releases: Vec<Release>,
    pub page: u64,
    pub pages: u64,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Found {
    #[schema(inline)]
    pub packs: Vec<Card>,
    pub page: u64,
    pub pages: u64,
    /// Number of matching packs if the catalogue says (capped where it caps).
    pub total: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Search { // route already checked every value
    pub words: String,
    pub page: u64,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
    pub sort: Option<String>,
    pub client_packs: bool,
}

impl Search {
    pub fn cache_key(&self) -> String { // same search = same key
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.page,
            self.minecraft.as_deref().unwrap_or(""),
            self.loader.as_deref().unwrap_or(""),
            self.sort.as_deref().unwrap_or(""),
            self.client_packs,
            self.words.to_lowercase(),
        )
    }
}

pub struct Resolved { // everything an install of one pack version needs, worked out by the panel
    pub title: String,
    pub source: serde_json::Value, // plan's source part, see SOURCES in the script
    pub origin: Origin,
    pub slug: Option<String>, // pack slug, for the per-pack needed mods lists
}

pub fn providers(settings: &McSettings) -> Vec<ProviderInfo> {
    let loaders_and_versions = [Provider::Modrinth, Provider::Curseforge, Provider::Ftb];

    Provider::ALL
        .into_iter()
        .filter(|provider| settings.provider_enabled(*provider))
        .map(|provider| ProviderInfo {
            id: provider,
            name: provider.name().into(),
            homepage: match provider {
                Provider::Modrinth => "https://modrinth.com/modpacks",
                Provider::Curseforge => "https://www.curseforge.com/minecraft/modpacks",
                Provider::Ftb => "https://www.feed-the-beast.com/modpacks",
                Provider::Technic => "https://www.technicpack.net/modpacks",
                Provider::Voidswrath => "https://voidswrath.com/mod-packs/",
            }
            .into(),
            unavailable: match provider {
                Provider::Curseforge if settings.curseforge_key.is_empty() => {
                    "CurseForge only answers with an API key, and none is set in the Minecraft installer's settings."
                        .into()
                }
                _ => String::new(),
            },
            sorts: match provider {
                Provider::Modrinth => vec![
                    choice("relevance", "Best match"),
                    choice("downloads", "Most downloaded"),
                    choice("follows", "Most followed"),
                    choice("updated", "Recently updated"),
                    choice("newest", "Newest"),
                ],
                Provider::Curseforge => vec![
                    choice("popularity", "Popular now"),
                    choice("downloads", "Most downloaded"),
                    choice("updated", "Recently updated"),
                    choice("newest", "Newest"),
                    choice("featured", "Featured"),
                ],
                Provider::Ftb => vec![
                    choice("featured", "Featured"),
                    choice("installs", "Most installed"),
                    choice("plays", "Most played"),
                    choice("updated", "Recently updated"),
                    choice("name", "Name"),
                ],
                Provider::Technic | Provider::Voidswrath => Vec::new(),
            },
            filter_minecraft: loaders_and_versions.contains(&provider),
            filter_loader: loaders_and_versions.contains(&provider),
            has_client_packs: provider == Provider::Modrinth,
            search_needs_words: provider == Provider::Technic,
        })
        .collect()
}

pub fn usable(settings: &McSettings, name: &str) -> Result<Provider, anyhow::Error> { // if it exists, is switched on and usable
    let provider = Provider::parse(name)
        .filter(|provider| settings.provider_enabled(*provider))
        .ok_or_else(|| user_error("There is no such modpack catalogue here.", StatusCode::NOT_FOUND))?;

    if provider == Provider::Curseforge && settings.curseforge_key.is_empty() {
        return Err(user_error(
            "CurseForge only answers with an API key, and none is set in the Minecraft installer's settings.",
            StatusCode::SERVICE_UNAVAILABLE,
        ));
    }

    Ok(provider)
}

pub async fn search(
    state: &State,
    settings: &McSettings,
    provider: Provider,
    search: &Search,
) -> Result<Found, anyhow::Error> {
    match provider {
        Provider::Modrinth => modrinth::search(state, settings, search).await,
        Provider::Curseforge => curseforge::search(state, settings, search).await,
        Provider::Ftb => ftb::search(state, settings, search).await,
        Provider::Technic => technic::search(state, settings, search).await,
        Provider::Voidswrath => Ok(voidswrath::search(search)),
    }
}

pub async fn page(state: &State, settings: &McSettings, provider: Provider, pack: &str) -> Result<Page, anyhow::Error> {
    match provider {
        Provider::Modrinth => modrinth::page(state, settings, pack).await,
        Provider::Curseforge => curseforge::page(state, settings, pack).await,
        Provider::Ftb => ftb::page(state, settings, pack).await,
        Provider::Technic => technic::page(state, settings, pack).await,
        Provider::Voidswrath => voidswrath::page(pack),
    }
}

pub async fn releases(
    state: &State,
    settings: &McSettings,
    provider: Provider,
    pack: &str,
    page: u64,
) -> Result<Releases, anyhow::Error> {
    match provider {
        Provider::Modrinth => modrinth::releases(state, settings, pack, page).await,
        Provider::Curseforge => curseforge::releases(state, settings, pack, page).await,
        Provider::Ftb => ftb::releases(state, settings, pack).await,
        Provider::Technic => technic::releases(state, settings, pack).await,
        Provider::Voidswrath => voidswrath::releases(pack),
    }
}

pub async fn changelog(
    state: &State,
    settings: &McSettings,
    provider: Provider,
    pack: &str,
    release: &str,
) -> Result<Body, anyhow::Error> {
    match provider {
        Provider::Modrinth => modrinth::changelog(state, settings, pack, release).await,
        Provider::Curseforge => curseforge::changelog(state, settings, pack, release).await,
        Provider::Ftb => ftb::changelog(state, settings, pack, release).await,
        Provider::Technic | Provider::Voidswrath => Err(not_found("This catalogue has no change notes.")),
    }
}

pub async fn resolve( // client_pack = build from the client pack even though the author published server files
    state: &State,
    settings: &McSettings,
    provider: Provider,
    pack: &str,
    release: &str,
    client_pack: bool,
) -> Result<Resolved, anyhow::Error> {
    match provider {
        Provider::Modrinth => modrinth::resolve(state, settings, pack, release).await,
        Provider::Curseforge => curseforge::resolve(state, settings, pack, release, client_pack).await,
        Provider::Ftb => ftb::resolve(state, settings, pack, release).await,
        Provider::Technic => technic::resolve(state, settings, pack).await,
        Provider::Voidswrath => voidswrath::resolve(pack),
    }
}

pub fn not_found(message: &str) -> anyhow::Error {
    user_error(message, StatusCode::NOT_FOUND)
}

pub fn cache_key(provider: Provider, rest: &str) -> String {
    format!("minecraft_installer::packs::{}::{rest}", provider.id())
}

pub fn short(text: &str, limit: usize) -> String { // one line, no control chars, cut to limit
    text.chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn long(text: &str, limit: usize) -> String { // keeps newlines and tabs, other control chars go
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(limit)
        .collect()
}

pub fn https(url: &str) -> Option<String> { // plain https only
    let url = url.trim();
    let parsed = reqwest::Url::parse(url).ok()?;

    (url.len() <= 1000
        && parsed.scheme() == "https"
        && parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then(|| parsed.to_string())
}

pub fn https_opt(url: &Option<String>) -> Option<String> {
    url.as_deref().and_then(https)
}

pub fn plain_id(value: &str) -> bool { // letters, digits, . _ - only, safe in a url
    (1..=80).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && !value.contains("..")
}

pub fn number(value: &str) -> Option<u64> {
    (value.len() <= 12 && !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
        .filter(|number| *number > 0)
}

pub fn is_minecraft_version(text: &str) -> bool { // 1.20.1, 1.7.10, 26.1
    let mut parts = 0;
    for part in text.split('.') {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        parts += 1;
    }

    (2..=3).contains(&parts)
}

pub fn newest_first(versions: &mut [String]) { // newest first
    fn key(version: &str) -> Vec<u32> {
        version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
    }

    versions.sort_by(|a, b| key(b).cmp(&key(a)));
}

pub fn pages(total: u64, size: u64) -> u64 {
    total.div_ceil(size.max(1)).max(1)
}

pub fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(deserializer: D) -> Result<T, D::Error> { // catalogues love sending null where a string or list should be
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

pub struct Ask { // who it is (for messages), max size, and what a refusal means there
    pub service: &'static str,
    pub limit: usize,
    pub refused: &'static str,
}

impl Ask {
    pub const fn new(service: &'static str, limit: usize) -> Self {
        Self {
            service,
            limit,
            refused: "",
        }
    }
}

pub async fn fetch<T: DeserializeOwned>( // Ok(None) = catalogue doesn't have it. nothing from the request (url, headers) ever ends up in an error
    ask: &Ask,
    request: reqwest::RequestBuilder,
    settings: &McSettings,
) -> Result<Option<T>, anyhow::Error> {
    Ok(fetch_with_headers(ask, request, settings).await?.map(|(value, _)| value))
}

pub async fn fetch_with_headers<T: DeserializeOwned>( // same but with headers, some catalogues put the page count there
    ask: &Ask,
    request: reqwest::RequestBuilder,
    settings: &McSettings,
) -> Result<Option<(T, reqwest::header::HeaderMap)>, anyhow::Error> {
    let service = ask.service;
    allowance(service)?;
    let mut response = request
        .header(reqwest::header::USER_AGENT, settings.user_agent())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| user_error(format!("{service} cannot be reached right now."), StatusCode::BAD_GATEWAY))?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(user_error(
            format!("{service} is asking us to slow down. Try again in a minute."),
            StatusCode::BAD_GATEWAY,
        ));
    }
    if matches!(status.as_u16(), 401 | 403) && !ask.refused.is_empty() {
        return Err(user_error(ask.refused, StatusCode::BAD_GATEWAY));
    }
    if !status.is_success() {
        return Err(user_error(
            format!("{service} answered with an error ({}).", status.as_u16()),
            StatusCode::BAD_GATEWAY,
        ));
    }

    let headers = response.headers().clone();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| user_error(format!("The answer from {service} broke off."), StatusCode::BAD_GATEWAY))?
    {
        if body.len() + chunk.len() > ask.limit {
            return Err(user_error(
                format!("The answer from {service} was too large."),
                StatusCode::BAD_GATEWAY,
            ));
        }
        body.extend_from_slice(&chunk);
    }

    serde_json::from_slice::<T>(&body)
        .map(|value| Some((value, headers)))
        .map_err(|_| user_error(format!("The answer from {service} could not be read."), StatusCode::BAD_GATEWAY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowances() {
        let (one, other) = (uuid::Uuid::from_u128(1), uuid::Uuid::from_u128(2));
        let mut sent = Sent::default();

        for _ in 0..REQUESTS_PER_SERVER { // one server's share
            assert_eq!(sent.count("Modrinth", Some(one), 7), Allowance::Granted);
        }
        assert_eq!(sent.count("Modrinth", Some(one), 7), Allowance::ServerUsedUp);
        assert_eq!(sent.count("Modrinth", Some(other), 7), Allowance::Granted); // ...is its own, other servers and catalogues aren't affected
        assert_eq!(sent.count("Hangar", Some(one), 7), Allowance::Granted);
        for _ in 0..1000 { // refused requests don't count toward the panel wide limit
            assert_eq!(sent.count("Modrinth", Some(one), 7), Allowance::ServerUsedUp);
        }
        assert_eq!(sent.all["Modrinth"], REQUESTS_PER_SERVER + 1);

        for _ in 0..(REQUESTS_PER_MINUTE - REQUESTS_PER_SERVER - 1) { // panel wide allowance, whoever asks
            assert_eq!(sent.count("Modrinth", None, 7), Allowance::Granted);
        }
        assert_eq!(sent.count("Modrinth", None, 7), Allowance::PanelUsedUp);
        assert_eq!(sent.count("Modrinth", Some(other), 7), Allowance::PanelUsedUp);
        assert_eq!(sent.count("Hangar", None, 7), Allowance::Granted);

        assert_eq!(sent.count("Modrinth", Some(one), 8), Allowance::Granted); // next minute starts fresh, nothing carried over
        assert_eq!(sent.all.len(), 1);
        assert_eq!(sent.by_server.len(), 1);
    }

    #[test]
    fn ids() {
        assert!(plain_id("AANobbMI"));
        assert!(plain_id("tekkit-legends"));
        assert!(plain_id("the-1.7.10-pack"));
        assert!(!plain_id(""));
        assert!(!plain_id("../x"));
        assert!(!plain_id("a/b"));
        assert!(!plain_id("a..b"));
        assert!(!plain_id("-a"));
        assert!(!plain_id("a b"));
        assert!(!plain_id("a?b=c"));
        assert_eq!(number("925200"), Some(925200));
        assert_eq!(number("0"), None);
        assert_eq!(number("12a"), None);
        assert_eq!(number("-1"), None);
        assert_eq!(number("9999999999999"), None);
    }

    #[test]
    fn addresses() {
        assert_eq!(https("https://cdn.modrinth.com/a.png").as_deref(), Some("https://cdn.modrinth.com/a.png"));
        assert!(https("http://cdn.modrinth.com/a.png").is_none());
        assert!(https("javascript:alert(1)").is_none());
        assert!(https("https://user:pw@example.com/").is_none());
        assert!(https("data:image/png;base64,AAAA").is_none());
        assert!(https("//example.com/a.png").is_none());
    }

    #[test]
    fn versions() {
        assert!(is_minecraft_version("1.20.1"));
        assert!(is_minecraft_version("26.1"));
        assert!(!is_minecraft_version("Forge"));
        assert!(!is_minecraft_version("1.20.1-pre1"));
        assert!(!is_minecraft_version("1"));

        let mut list = vec!["1.7.10".to_string(), "1.20.1".into(), "26.1".into(), "1.12.2".into()];
        newest_first(&mut list);
        assert_eq!(list, ["26.1", "1.20.1", "1.12.2", "1.7.10"]);
    }

    #[test]
    fn text() {
        assert_eq!(short("  a\u{0}b\nc  ", 10), "abc");
        assert_eq!(long("a\u{7}b\nc", 10), "ab\nc");
        assert_eq!(pages(0, 24), 1);
        assert_eq!(pages(25, 24), 2);
    }
}
