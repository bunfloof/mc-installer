// only module that talks to mcjars, from the panel, cached. everything coming back gets validated and builds asking for anything weird aren't offered

use crate::settings::McSettings;
use axum::http::StatusCode;
use regex::Regex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use shared::{State, response::DisplayError};
use std::{sync::LazyLock, time::Duration};
use utoipa::ToSchema;

const TYPES_TTL: u64 = 60 * 60;
const VERSIONS_TTL: u64 = 10 * 60;
const BUILDS_TTL: u64 = 10 * 60;
const LOOKUP_TTL: u64 = 24 * 60 * 60;
const MAX_BODY: usize = 24 * 1024 * 1024; // biggest lists are a few MB

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("failed to build the http client for mcjars")
});

static VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._+\-]{0,79}$").unwrap());

pub fn user_error(message: impl Into<String>, status: StatusCode) -> anyhow::Error {
    DisplayError::new(message.into()).with_status(status).into()
}

pub fn valid_type(value: &str) -> bool { // PAPER, VELOCITY_CTD
    crate::settings::acceptable_type_name(value)
}

pub fn valid_version(value: &str) -> bool { // safe in a url and a file name, same rule as version_text in the script
    VERSION.is_match(value) && !value.contains("..")
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct SoftwareType {
    /// mcjars' name for it, e.g. `PAPER`.
    pub id: String,
    pub name: String,
    /// `recommended`, `established`, `experimental`, `miscellaneous` or `limbos`.
    pub group: String,
    pub icon: String,
    pub color: String,
    pub homepage: String,
    pub description: String,
    pub deprecated: bool,
    pub experimental: bool,
    /// e.g. `plugins`, `modded`, `proxy`.
    pub categories: Vec<String>,
    /// What it can load, e.g. `spigot`, `paper`.
    pub compatibility: Vec<String>,
    pub builds: u64,
    /// Whether versions are Minecraft versions (false for proxies, they have their own).
    pub by_minecraft_version: bool,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct SoftwareVersion {
    pub id: String,
    /// `RELEASE` or `SNAPSHOT`.
    pub kind: String,
    /// Whether it's still supported upstream.
    pub supported: bool,
    /// Java release it needs.
    pub java: Option<u32>,
    pub builds: u64,
    pub created: Option<String>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Step {
    /// `download`, `unzip` or `remove`.
    pub kind: String,
    pub url: Option<String>,
    pub file: Option<String>,
    pub location: Option<String>,
    pub size: Option<u64>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Build {
    pub id: i64,
    pub software: String,
    /// Minecraft version, if the software is tied to one.
    pub minecraft: Option<String>,
    /// The software's own version (Forge, Fabric loader, Velocity...).
    pub project_version: Option<String>,
    pub name: String,
    pub build_number: i64,
    pub experimental: bool,
    /// Bytes to download.
    pub size: u64,
    pub changes: Vec<String>,
    pub created: Option<String>,
    #[schema(inline)]
    pub steps: Vec<Vec<Step>>,
}

impl Build {
    pub fn installable(&self) -> bool { // every step is one the script knows + passes the checks
        let steps: Vec<&Step> = self.steps.iter().flatten().collect();

        !steps.is_empty()
            && steps.iter().any(|step| step.kind == "download")
            && steps.iter().all(|step| match step.kind.as_str() {
                "download" => {
                    step.url.as_deref().is_some_and(acceptable_download)
                        && step.file.as_deref().is_some_and(plain_relative)
                }
                "unzip" => {
                    step.file.as_deref().is_some_and(plain_relative)
                        && step
                            .location
                            .as_deref()
                            .is_none_or(|location| matches!(location, "" | "." | "./") || plain_relative(location))
                }
                "remove" => step.location.as_deref().is_some_and(plain_relative),
                _ => false,
            })
    }

    pub fn title(&self, type_name: &str) -> String { // what the customer sees
        let mut title = type_name.to_string();
        if let Some(version) = &self.project_version {
            title.push(' ');
            title.push_str(version);
        } else if self.build_number > 0 && self.minecraft.is_some() && self.software != "VANILLA" {
            title.push_str(&format!(" build {}", self.build_number));
        }
        if let Some(minecraft) = &self.minecraft {
            if self.software == "VANILLA" {
                title.push(' ');
                title.push_str(minecraft);
            } else {
                title.push_str(&format!(" for Minecraft {minecraft}"));
            }
        }

        title
    }

    pub fn to_plan(&self, java: Option<u32>) -> serde_json::Value { // software part of the plan, see install_software in the script
        serde_json::json!({
            "loader": self.software.to_ascii_lowercase(),
            "minecraft": self.minecraft,
            "version": self.project_version,
            "mcjars": {
                "type": self.software,
                "minecraft": self.minecraft,
                "project_version": self.project_version,
                "java": java,
                "installation": self.steps.iter().map(|group| {
                    group.iter().map(|step| serde_json::json!({
                        "type": step.kind,
                        "url": step.url,
                        "file": step.file,
                        "location": step.location,
                        "size": step.size,
                    })).collect::<Vec<_>>()
                }).collect::<Vec<_>>(),
            },
        })
    }
}

fn acceptable_download(url: &str) -> bool {
    url.len() <= 2000
        && reqwest::Url::parse(url).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some_and(|host| !host.is_empty())
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none_or(|port| port == 443)
        })
}

fn plain_relative(value: &str) -> bool { // no .., leading / or weird chars
    crate::files::clean_path(value.strip_prefix("./").unwrap_or(value)).is_some()
}

#[derive(Deserialize)]
struct RawTypes {
    types: indexmap::IndexMap<String, indexmap::IndexMap<String, RawType>>,
}

#[derive(Deserialize)]
struct RawType {
    #[serde(default)]
    name: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    experimental: bool,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    compatibility: Vec<String>,
    #[serde(default)]
    builds: u64,
    #[serde(default)]
    versions: RawTypeVersions,
}

#[derive(Deserialize, Default)]
struct RawTypeVersions {
    #[serde(default)]
    minecraft: u64,
}

#[derive(Deserialize)]
struct RawVersions {
    builds: indexmap::IndexMap<String, RawVersion>,
}

#[derive(Deserialize)]
struct RawVersion {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    supported: bool,
    #[serde(default)]
    java: Option<u32>,
    #[serde(default)]
    builds: u64,
    #[serde(default)]
    created: Option<String>,
}

#[derive(Deserialize)]
struct RawBuilds {
    builds: Vec<RawBuild>,
}

#[derive(Deserialize)]
struct RawLookup {
    build: Option<RawBuild>,
}

#[derive(Deserialize)]
struct RawBuild {
    id: i64,
    #[serde(default, rename = "type")]
    software: String,
    #[serde(default, rename = "versionId")]
    version_id: Option<String>,
    #[serde(default, rename = "projectVersionId")]
    project_version_id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "buildNumber")]
    build_number: i64,
    #[serde(default)]
    experimental: bool,
    #[serde(default, rename = "jarSize")]
    jar_size: Option<u64>,
    #[serde(default, rename = "zipSize")]
    zip_size: Option<u64>,
    #[serde(default)]
    installation: Vec<Vec<RawStep>>,
    #[serde(default)]
    changes: Vec<String>,
    #[serde(default)]
    created: Option<String>,
}

#[derive(Deserialize)]
struct RawStep {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

fn short(text: &str, limit: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(limit).collect()
}

impl From<RawBuild> for Build {
    fn from(raw: RawBuild) -> Self {
        let steps: Vec<Vec<Step>> = raw
            .installation
            .into_iter()
            .map(|group| {
                group
                    .into_iter()
                    .map(|step| Step {
                        kind: step.kind,
                        url: step.url,
                        file: step.file,
                        location: step.location,
                        size: step.size,
                    })
                    .collect()
            })
            .collect();
        let download: u64 = steps
            .iter()
            .flatten()
            .filter(|step| step.kind == "download")
            .filter_map(|step| step.size)
            .sum();

        Self {
            id: raw.id,
            software: raw.software,
            minecraft: raw.version_id.filter(|version| valid_version(version)),
            project_version: raw.project_version_id.filter(|version| valid_version(version)),
            name: short(&raw.name, 80),
            build_number: raw.build_number,
            experimental: raw.experimental,
            size: if download > 0 {
                download
            } else {
                raw.zip_size.or(raw.jar_size).unwrap_or(0)
            },
            changes: raw.changes.iter().take(30).map(|change| short(change, 300)).collect(),
            created: raw.created.map(|created| short(&created, 40)),
            steps,
        }
    }
}

async fn read_json<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    settings: &McSettings,
) -> Result<Option<T>, anyhow::Error> {
    crate::packs::allowance("The server software list (mcjars)")?;
    let mut response = request
        .header(reqwest::header::USER_AGENT, settings.user_agent())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| user_error("The server software list (mcjars) cannot be reached right now.", StatusCode::BAD_GATEWAY))?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(user_error(
            "The server software list (mcjars) is asking us to slow down. Try again in a minute.",
            StatusCode::BAD_GATEWAY,
        ));
    }
    if !status.is_success() {
        return Err(user_error(
            format!("The server software list (mcjars) answered with an error ({}).", status.as_u16()),
            StatusCode::BAD_GATEWAY,
        ));
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| user_error("The answer from mcjars broke off.", StatusCode::BAD_GATEWAY))?
    {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(user_error("The answer from mcjars was too large.", StatusCode::BAD_GATEWAY));
        }
        body.extend_from_slice(&chunk);
    }

    serde_json::from_slice::<T>(&body)
        .map(Some)
        .map_err(|_| user_error("The answer from mcjars could not be read.", StatusCode::BAD_GATEWAY))
}

fn key(settings: &McSettings, rest: &str) -> String {
    format!("minecraft_installer::mcjars::{}::{rest}", settings.mcjars_url)
}

pub async fn types(state: &State, settings: &McSettings) -> Result<Vec<SoftwareType>, anyhow::Error> { // in mcjars' order, hidden ones dropped
    let all = state
        .cache
        .cached(&key(settings, "types"), TYPES_TTL, || async move {
            let raw: RawTypes = read_json(CLIENT.get(format!("{}/api/v2/types", settings.mcjars_url)), settings)
                .await?
                .ok_or_else(|| user_error("mcjars has no list of server software.", StatusCode::BAD_GATEWAY))?;

            let mut list = Vec::new();
            for (group, entries) in raw.types {
                for (id, entry) in entries {
                    if !valid_type(&id) {
                        continue;
                    }
                    list.push(SoftwareType {
                        name: if entry.name.is_empty() { id.clone() } else { short(&entry.name, 60) },
                        id,
                        group: short(&group, 30),
                        icon: if acceptable_download(&entry.icon) { entry.icon } else { String::new() },
                        color: if is_hex_color(&entry.color) { entry.color } else { String::new() },
                        homepage: if acceptable_download(&entry.homepage) { entry.homepage } else { String::new() },
                        description: short(&entry.description, 400),
                        deprecated: entry.deprecated,
                        experimental: entry.experimental,
                        categories: entry.categories.iter().take(8).map(|text| short(text, 30)).collect(),
                        compatibility: entry.compatibility.iter().take(8).map(|text| short(text, 30)).collect(),
                        builds: entry.builds,
                        by_minecraft_version: entry.versions.minecraft > 0,
                    });
                }
            }

            Ok::<_, anyhow::Error>(list)
        })
        .await?;

    Ok(all.into_iter().filter(|kind| !settings.type_hidden(&kind.id)).collect())
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub async fn find_type(
    state: &State,
    settings: &McSettings,
    id: &str,
) -> Result<SoftwareType, anyhow::Error> {
    if !valid_type(id) {
        return Err(user_error("That server software is not known.", StatusCode::NOT_FOUND));
    }

    types(state, settings)
        .await?
        .into_iter()
        .find(|kind| kind.id == id)
        .ok_or_else(|| user_error("That server software is not available here.", StatusCode::NOT_FOUND))
}

pub async fn versions( // newest first
    state: &State,
    settings: &McSettings,
    software: &str,
) -> Result<Vec<SoftwareVersion>, anyhow::Error> {
    if !valid_type(software) {
        return Err(user_error("That server software is not known.", StatusCode::NOT_FOUND));
    }

    state
        .cache
        .cached(&key(settings, &format!("versions::{software}")), VERSIONS_TTL, || async move {
            let raw: RawVersions =
                read_json(CLIENT.get(format!("{}/api/v2/builds/{software}", settings.mcjars_url)), settings)
                    .await?
                    .ok_or_else(|| user_error("That server software is not known.", StatusCode::NOT_FOUND))?;

            let mut list: Vec<SoftwareVersion> = raw
                .builds
                .into_iter()
                .filter(|(id, version)| valid_version(id) && version.builds > 0)
                .map(|(id, version)| SoftwareVersion {
                    id,
                    kind: short(&version.kind, 20),
                    supported: version.supported,
                    java: version.java.filter(|java| (7..=99).contains(java)),
                    builds: version.builds,
                    created: version.created.map(|created| short(&created, 40)),
                })
                .collect();
            list.reverse(); // mcjars lists oldest first

            Ok::<_, anyhow::Error>(list)
        })
        .await
}

pub async fn builds( // newest first
    state: &State,
    settings: &McSettings,
    software: &str,
    version: &str,
) -> Result<Vec<Build>, anyhow::Error> {
    if !valid_type(software) || !valid_version(version) {
        return Err(user_error("That version is not known.", StatusCode::NOT_FOUND));
    }

    state
        .cache
        .cached(
            &key(settings, &format!("builds::{software}::{version}")),
            BUILDS_TTL,
            || async move {
                let raw: RawBuilds = read_json(
                    CLIENT.get(format!(
                        "{}/api/v2/builds/{software}/{}",
                        settings.mcjars_url,
                        urlencoding::encode(version)
                    )),
                    settings,
                )
                .await?
                .ok_or_else(|| user_error("That version is not known.", StatusCode::NOT_FOUND))?;

                Ok::<_, anyhow::Error>(
                    raw.builds
                        .into_iter()
                        .map(Build::from)
                        .filter(|build| build.software == software)
                        .collect::<Vec<_>>(),
                )
            },
        )
        .await
}

pub async fn java_of(
    state: &State,
    settings: &McSettings,
    software: &str,
    version: &str,
) -> Option<u32> {
    versions(state, settings, software)
        .await
        .ok()?
        .into_iter()
        .find(|entry| entry.id == version)
        .and_then(|entry| entry.java)
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct Identified {
    pub software: String,
    pub minecraft: Option<String>,
    pub project_version: Option<String>,
    pub name: String,
    pub build_number: i64,
}

pub async fn identify_jar( // by sha256, None if mcjars doesn't know it
    state: &State,
    settings: &McSettings,
    sha256: &str,
) -> Result<Option<Identified>, anyhow::Error> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }

    state
        .cache
        .cached(&key(settings, &format!("jar::{sha256}")), LOOKUP_TTL, || async move {
            let raw: Option<RawLookup> = read_json(
                CLIENT
                    .post(format!("{}/api/v2/build", settings.mcjars_url))
                    .json(&serde_json::json!({ "hash": { "sha256": sha256 } })),
                settings,
            )
            .await?;

            Ok::<_, anyhow::Error>(raw.and_then(|raw| raw.build).map(Build::from).map(|build| Identified {
                software: build.software,
                minecraft: build.minecraft,
                project_version: build.project_version,
                name: build.name,
                build_number: build.build_number,
            }))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(steps: serde_json::Value) -> Build {
        let raw: RawBuild = serde_json::from_value(serde_json::json!({
            "id": 1,
            "type": "NEOFORGE",
            "versionId": "1.21.1",
            "projectVersionId": "21.1.268",
            "name": "21.1.268",
            "buildNumber": 1,
            "experimental": false,
            "jarUrl": null,
            "jarSize": null,
            "zipSize": 107746749,
            "installation": steps,
            "changes": ["Fix"],
            "created": "2026-11-26T02:32:39.426"
        }))
        .unwrap();

        raw.into()
    }

    #[test]
    fn a_real_build_is_installable() {
        let build = build(serde_json::json!([
            [
                {"type": "download", "url": "https://files.mcjars.app/neoforge/1.21.1/21.1.268/1/server.jar.zip", "file": "mcvapi.server.jar.zip", "size": 107746749},
                {"type": "remove", "location": "libraries"}
            ],
            [{"type": "unzip", "file": "mcvapi.server.jar.zip", "location": "."}],
            [{"type": "remove", "location": "mcvapi.server.jar.zip"}]
        ]));

        assert!(build.installable());
        assert_eq!(build.size, 107746749);
        assert_eq!(build.title("NeoForge"), "NeoForge 21.1.268 for Minecraft 1.21.1");

        let plan = build.to_plan(Some(21));
        assert_eq!(plan["loader"], "neoforge");
        assert_eq!(plan["version"], "21.1.268");
        assert_eq!(plan["mcjars"]["installation"][0][0]["type"], "download");
        assert_eq!(plan["mcjars"]["java"], 21);
    }

    #[test]
    fn builds_with_unsafe_steps_are_not_offered() {
        for steps in [
            serde_json::json!([]),
            serde_json::json!([[{"type": "remove", "location": "libraries"}]]),
            serde_json::json!([[{"type": "download", "url": "http://files.mcjars.app/a.jar", "file": "server.jar"}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app/a.jar", "file": "../server.jar"}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app/a.jar", "file": "/etc/cron.d/x"}]]),
            serde_json::json!([[{"type": "download", "url": "https://user:pw@files.mcjars.app/a.jar", "file": "server.jar"}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app:8443/a.jar", "file": "server.jar"}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app/a.jar", "file": "server.jar"}], [{"type": "remove", "location": "../world"}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app/a.jar", "file": "server.jar"}], [{"type": "unzip", "file": "a.zip", "location": "../.."}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app/a.jar", "file": "server.jar"}], [{"type": "run", "command": "sh"}]]),
            serde_json::json!([[{"type": "download", "url": "https://files.mcjars.app/a.jar", "file": ".mcinstaller/state.json"}]]),
        ] {
            assert!(!build(steps.clone()).installable(), "{steps}");
        }
    }

    #[test]
    fn names_and_versions() {
        assert!(valid_type("PAPER"));
        assert!(valid_type("VELOCITY_CTD"));
        assert!(!valid_type("paper"));
        assert!(!valid_type("PAPER/../x"));
        assert!(valid_version("1.21.4"));
        assert!(valid_version("0.31.0-beta.6"));
        assert!(valid_version("26.4.0.9-beta"));
        assert!(valid_version("1.7.10-pre4"));
        assert!(!valid_version("1.21/../x"));
        assert!(!valid_version("1..2"));
        assert!(!valid_version(""));
        assert!(!valid_version("1.21 4"));
    }

    #[test]
    fn titles() {
        let mut vanilla = build(serde_json::json!([[{"type": "download", "url": "https://a.b/c.jar", "file": "server.jar", "size": 5}]]));
        vanilla.software = "VANILLA".into();
        vanilla.project_version = None;
        assert_eq!(vanilla.title("Vanilla"), "Vanilla 1.21.1");

        let mut paper = vanilla.clone();
        paper.software = "PAPER".into();
        paper.build_number = 232;
        assert_eq!(paper.title("Paper"), "Paper build 232 for Minecraft 1.21.1");

        let mut velocity = paper.clone();
        velocity.software = "VELOCITY".into();
        velocity.minecraft = None;
        velocity.project_version = Some("3.4.0".into());
        assert_eq!(velocity.title("Velocity"), "Velocity 3.4.0");
    }
}
