//! What is in a server's `mods` or `plugins` folder: every jar, recognised by its checksum,
//! with what is wrong with it and whether a newer version exists.
//!
//! The panel never opens a jar. The node works out each file's checksum, and the
//! catalogues say what file that is:
//! - Modrinth by SHA-1
//! - CurseForge by its own fingerprint (only with an API key, and only for what Modrinth
//!   does not know)
//! - Hangar and SpigotMC cannot do this, so a plugin installed from them is written down in the server
//!   (`.mcinstaller/plugins.json`) with its SHA-256, and recognised while that still matches
//!
//! A file no catalogue knows is listed by its name and can still be switched off or
//! removed.
//!
//! What gets flagged, and how sure each flag is:
//! - `client_only`: the catalogue itself says the file only works in a player's game
//! - `maybe_client_only`: only community lists say so, or the mod came with a modpack whose
//!   author put it into the server files on purpose
//! - `wrong_loader`: made for another mod loader or plugin platform
//! - `other_minecraft`: made for another Minecraft version (often still fine, so a hint)
//! - `twice`: the same project in two files, which stops most servers from starting
//! - `needs`: a mod it requires is not there
//!
//! Nothing is ever changed here. The page offers the fix, the customer decides.

use super::{Kind, Platform, Side, Source, curseforge, hangar, lists, modrinth, spigot, version_id};
use crate::{
    node,
    packs::{Channel, curseforge::RawFile, number, plain_id, short},
    settings::McSettings,
};
use serde::{Deserialize, Serialize};
use shared::State;
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;
use wings_api::client::WingsClient;

pub const MAX_FILES: u64 = 600; // max files listed per folder
const MAX_CHECKED_SIZE: u64 = 400 * 1024 * 1024; // no mod or plugin is this big, don't checksum it
pub const RECORD_FILE: &str = ".mcinstaller/plugins.json";
const RECORD_MISSES: usize = 5; // after this many unknown record entries one listing stops asking that catalogue. the record is customer editable and someone could stuff it with hundreds of fake plugins
pub const DISABLED: &str = ".disabled";

#[derive(ToSchema, Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    #[schema(inline)]
    pub source: Source,
    pub project: String,
    pub name: String,
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct Problem {
    /// `client_only`, `maybe_client_only`, `wrong_loader`, `other_minecraft`, `twice` or `needs` (see the top of installed.rs).
    pub kind: &'static str,
    pub text: String,
    /// For `needs`: what's missing, ready to install.
    #[schema(inline)]
    pub missing: Vec<Missing>,
}

impl Problem {
    fn new(kind: &'static str, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            missing: Vec::new(),
        }
    }
}

/// A newer version of a file, made for what the server runs.
#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct Offer {
    pub version_id: String,
    pub version: String,
    #[schema(inline)]
    pub channel: Channel,
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct File {
    /// Name in the folder, `.disabled` on the end if it's switched off.
    pub file: String,
    pub enabled: bool,
    pub size: u64,
    pub modified: chrono::DateTime<chrono::Utc>,
    /// The catalogue that recognised it. `None` = no catalogue knows it.
    #[schema(inline)]
    pub source: Option<Source>,
    pub project: Option<String>,
    pub name: String,
    pub summary: Option<String>,
    pub icon: Option<String>,
    pub website: Option<String>,
    pub version: Option<String>,
    pub version_id: Option<String>,
    #[schema(inline)]
    pub channel: Option<Channel>,
    #[schema(inline)]
    pub side: Side,
    #[schema(inline)]
    pub problems: Vec<Problem>,
    #[schema(inline)]
    pub update: Option<Offer>,
}

#[derive(ToSchema, Serialize, Clone, Debug, Default)]
pub struct Listing {
    #[schema(inline)]
    pub files: Vec<File>,
    /// More files than are listed.
    pub truncated: bool,
    /// What couldn't be checked this time, one sentence each.
    pub notes: Vec<String>,
}

pub fn jar_file(name: &str) -> Option<(&str, bool)> { // a.jar -> (a.jar, true), a.jar.disabled -> (a.jar, false), None if it's not a jar
    let lower = name.to_ascii_lowercase();
    let (base, enabled) = match lower.strip_suffix(DISABLED) {
        Some(_) => (&name[..name.len() - DISABLED.len()], false),
        None => (name, true),
    };

    (base.len() > 4
        && base.len() <= 200
        && base.to_ascii_lowercase().ends_with(".jar")
        && !base.starts_with('.')
        && !base.contains(['/', '\\'])
        && base.chars().all(|c| !c.is_control()))
    .then_some((base, enabled))
}

// hangar/spigotmc install record

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct HangarRecord {
    pub project: String,
    pub version: String,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct SpigotRecord {
    pub project: String, // spigotmc plugin id
    pub version: String, // version number + display name
    #[serde(default)]
    pub name: String,
    pub sha1: String,
}

pub enum Record { // one entry to add to the record
    Hangar(HangarRecord),
    Spigot(SpigotRecord),
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    #[serde(default)]
    pub hangar: HashMap<String, HangarRecord>, // file name (enabled form) -> what got installed under it
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub spigot: HashMap<String, SpigotRecord>,
}

impl Records {
    pub fn checked(mut self) -> Self { // customer can edit the record, drop anything that isn't exactly what we write
        let file_name = |file: &str| jar_file(file).is_some_and(|(_, enabled)| enabled);

        self.hangar.retain(|file, record| {
            file_name(file)
                && plain_id(&record.project)
                && version_id(&record.version)
                && super::hex(&record.sha256, 64).is_some()
        });
        self.spigot.retain(|file, record| {
            file_name(file)
                && number(&record.project).is_some()
                && number(&record.version).is_some()
                && record.name.chars().count() <= 80
                && super::hex(&record.sha1, 40).is_some()
        });

        self
    }
}

pub async fn records(client: &WingsClient, server: uuid::Uuid) -> Records {
    node::read_json::<Records>(client, server, RECORD_FILE, 512 * 1024)
        .await
        .unwrap_or_default()
        .checked()
}

fn glob(pattern: &str, text: &str) -> bool { // * and ? globs like admins type them in settings, case insensitive
    fn matches(pattern: &[u8], text: &[u8]) -> bool {
        match pattern.split_first() {
            None => text.is_empty(),
            Some((b'*', rest)) => (0..=text.len()).any(|skip| matches(rest, &text[skip..])),
            Some((b'?', rest)) => !text.is_empty() && matches(rest, &text[1..]),
            Some((byte, rest)) => text.first() == Some(byte) && matches(rest, &text[1..]),
        }
    }

    pattern.len() <= 80 && matches(pattern.to_ascii_lowercase().as_bytes(), text.to_ascii_lowercase().as_bytes())
}

fn named(patterns: &[compact_str::CompactString], file: &str, slug: Option<&str>) -> bool {
    patterns.iter().any(|pattern| {
        let pattern = pattern.trim();

        !pattern.is_empty() && (glob(pattern, file) || slug.is_some_and(|slug| pattern.eq_ignore_ascii_case(slug)))
    })
}

#[derive(Default)]
struct Facts<'a> { // what we know about a file when judging it
    file: &'a str,
    slug: Option<&'a str>,
    catalogue: Side, // what the recognising catalogue says about it
    catalogue_name: &'a str, // which catalogue, for the message
}

fn client_only(settings: &McSettings, facts: &Facts, server_pack: bool) -> Option<(&'static str, String)> { // (client_only or maybe_client_only, why)
    if settings.mod_check == "off" {
        return None;
    }
    if named(&settings.mods_always_removed, facts.file, facts.slug) {
        return Some(("client_only", "Your host's list names it as a mod servers should not have.".into()));
    }
    if named(&settings.mods_always_kept, facts.file, facts.slug) {
        return None;
    }

    let listed = facts.slug.is_some_and(lists::client_only_name) || lists::client_only_file(facts.file);
    let verdict = match facts.catalogue {
        Side::Client => Some((
            "client_only",
            format!(
                "It only works in a player's own game ({} lists it as client-only). On a server it does nothing, and it can stop the server from starting.",
                facts.catalogue_name
            ),
        )),
        Side::Server | Side::Both => None, // a list alone vs the catalogue's own label isn't worth a warning
        Side::Unknown if listed && settings.mod_check != "careful" => Some(( // careful mode wants more than a list's word
            "maybe_client_only",
            "It is on community lists of mods that only work in a player's own game. If the server does not start, switch it off first.".to_string(),
        )),
        Side::Unknown => None,
    };

    match verdict {
        Some((_, _)) if server_pack => Some(( // server pack authors picked their mods for servers, only a hint then
            "maybe_client_only",
            "Mods like this one usually only work in a player's own game, but this pack's author put it into the server files, so it is probably needed here.".into(),
        )),
        other => other,
    }
}

fn loader_names(loaders: &[String]) -> String {
    let names: Vec<String> = loaders.iter().map(|loader| super::platform::software_name(loader)).collect();

    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

fn misfit(platform: &Platform, kind: Kind, loaders: &[String], minecraft: &[String]) -> Option<Problem> { // whether a file for these loaders + mc versions fits the server
    let wanted = kind.loaders(platform);
    if !wanted.is_empty() && !loaders.is_empty() && !loaders.iter().any(|loader| wanted.contains(loader)) {
        return Some(Problem::new(
            "wrong_loader",
            format!(
                "It is made for {}, and this server runs {}.",
                loader_names(loaders),
                platform.software_name.as_deref().unwrap_or("something else")
            ),
        ));
    }

    let version = platform.minecraft.as_deref().filter(|_| !platform.proxy)?;
    if !minecraft.is_empty() && !minecraft.iter().any(|made_for| made_for == version) {
        let mut made_for: Vec<String> = minecraft
            .iter()
            .filter(|version| crate::packs::is_minecraft_version(version))
            .cloned()
            .collect();
        crate::packs::newest_first(&mut made_for);
        let named = match made_for.as_slice() {
            [] => return None,
            [one] => one.clone(),
            [newest, .., oldest] => format!("{oldest} to {newest}"),
        };

        return Some(Problem::new(
            "other_minecraft",
            format!("It is made for Minecraft {named}, and this server runs {version}. It may still work."),
        ));
    }

    None
}

struct Known {
    source: Source,
    project: String,
    slug: Option<String>,
    loaders: Vec<String>,
    minecraft: Vec<String>,
    needs: Vec<String>, // projects (same catalogue) it depends on
    published: Option<String>,
}

fn rank(channel: Channel) -> u8 {
    match channel {
        Channel::Release => 0,
        Channel::Beta => 1,
        Channel::Alpha => 2,
    }
}

fn plain(file: &str, enabled: bool, entry: &wings_api::DirectoryEntry) -> File {
    let base = jar_file(file).map(|(base, _)| base).unwrap_or(file);

    File {
        file: file.to_string(),
        enabled,
        size: entry.size,
        modified: entry.modified.with_timezone(&chrono::Utc),
        source: None,
        project: None,
        name: short(base.strip_suffix(".jar").or_else(|| base.strip_suffix(".JAR")).unwrap_or(base), 120),
        summary: None,
        icon: None,
        website: None,
        version: None,
        version_id: None,
        channel: None,
        side: Side::Unknown,
        problems: Vec::new(),
        update: None,
    }
}

pub async fn list( // only fails if the node's unreachable, an unreachable catalogue just becomes a note
    state: &State,
    settings: &McSettings,
    client: &WingsClient,
    server: uuid::Uuid,
    kind: Kind,
    platform: &Platform,
) -> Result<Listing, anyhow::Error> {
    let folder = kind.folder();
    let (entries, total) = node::list(client, server, folder, MAX_FILES).await?;
    let mut listing = Listing {
        truncated: total > MAX_FILES,
        ..Default::default()
    };

    let mut files: Vec<File> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    for entry in &entries {
        if !entry.file || entry.directory {
            continue;
        }
        let Some((_, enabled)) = jar_file(&entry.name) else {
            continue;
        };
        if entry.size > 0 && entry.size <= MAX_CHECKED_SIZE {
            paths.push(format!("{folder}/{}", entry.name));
        }
        files.push(plain(&entry.name, enabled, entry));
    }
    if files.is_empty() {
        return Ok(listing);
    }

    let sha1 = node::checksums(client, server, wings_api::Algorithm::Sha1, &paths).await?;
    let sha1_of = |file: &str| sha1.get(&format!("{folder}/{file}")).cloned();
    let mut known: HashMap<String, Known> = HashMap::new();

    // modrinth
    let sums: Vec<String> = sha1.values().cloned().collect::<HashSet<_>>().into_iter().collect();
    let on_modrinth = match modrinth::by_sha1(state, settings, &sums).await {
        Ok(found) => found,
        Err(_) => {
            listing
                .notes
                .push("Modrinth could not be reached, so some files may not be recognised right now.".into());
            HashMap::new()
        }
    };
    let modrinth_projects = modrinth::projects(
        state,
        settings,
        &on_modrinth.values().map(|version| version.project_id.clone()).collect::<Vec<_>>(),
    )
    .await
    .unwrap_or_default();

    for file in &mut files {
        let Some(version) = sha1_of(&file.file).and_then(|sum| on_modrinth.get(&sum)) else {
            continue;
        };
        let project = modrinth_projects.get(&version.project_id);

        file.source = Some(Source::Modrinth);
        file.project = Some(version.project_id.clone());
        file.version = Some(short(&version.version_number, 80));
        file.version_id = Some(version.id.clone());
        file.channel = Some(version.channel());
        file.side = match modrinth::side_of_file(version.environment.as_deref()) {
            Side::Unknown => project
                .map(|project| modrinth::side_of(&project.client_side, &project.server_side))
                .unwrap_or_default(),
            side => side,
        };
        if let Some(project) = project {
            file.name = short(&project.title, 120);
            file.summary = Some(short(&project.description, 200)).filter(|text| !text.is_empty());
            file.icon = modrinth::icon(project);
            file.website = modrinth::project_website(project);
        }
        known.insert(
            file.file.clone(),
            Known {
                source: Source::Modrinth,
                project: version.project_id.clone(),
                slug: project.map(|project| project.slug.clone()).filter(|slug| !slug.is_empty()),
                loaders: version.loaders.clone(),
                minecraft: version.game_versions.clone(),
                needs: version
                    .dependencies
                    .iter()
                    .filter(|dependency| dependency.dependency_type == "required")
                    .filter_map(|dependency| dependency.project_id.clone())
                    .filter(|project| plain_id(project))
                    .collect(),
                published: version.date_published.clone(),
            },
        );
    }

    // curseforge, for whatever modrinth doesn't know
    let mut on_curseforge: HashMap<String, RawFile> = HashMap::new();
    let mut curseforge_projects = HashMap::new();
    let unknown: Vec<String> = files
        .iter()
        .filter(|file| file.source.is_none())
        .map(|file| format!("{folder}/{}", file.file))
        .filter(|path| sha1.contains_key(path))
        .collect();
    if !settings.curseforge_key.trim().is_empty() && !unknown.is_empty() {
        let prints = node::checksums(client, server, wings_api::Algorithm::Curseforge, &unknown).await?;
        let numbers: Vec<u64> = prints.values().filter_map(|print| print.parse().ok()).collect();
        match curseforge::by_fingerprint(state, settings, &numbers).await {
            Ok(found) => {
                curseforge_projects = curseforge::projects(
                    state,
                    settings,
                    &found.values().map(|file| file.mod_id).collect::<Vec<_>>(),
                )
                .await
                .unwrap_or_default();
                for (path, print) in &prints {
                    if let Some(file) = print.parse::<u64>().ok().and_then(|print| found.get(&print)) {
                        on_curseforge.insert(path[folder.len() + 1..].to_string(), file.clone());
                    }
                }
            }
            Err(_) => listing
                .notes
                .push("CurseForge could not be reached, so some files may not be recognised right now.".into()),
        }
    }

    for file in &mut files {
        let Some(raw) = on_curseforge.get(&file.file) else {
            continue;
        };
        let project = curseforge_projects.get(&raw.mod_id);
        let site = project.map(curseforge::project_card); // only a mod on the mods page and a plugin on the plugins page
        let version = curseforge::version(raw, kind, platform, site.as_ref().and_then(|card| card.website.as_deref()));

        file.source = Some(Source::Curseforge);
        file.project = Some(raw.mod_id.to_string());
        file.version = Some(version.name.clone());
        file.version_id = Some(version.id.clone());
        file.channel = Some(version.channel);
        file.side = version.side;
        if let Some(card) = site {
            file.name = card.name;
            file.summary = Some(card.summary).filter(|text| !text.is_empty());
            file.icon = card.icon;
            file.website = card.website;
        }
        known.insert(
            file.file.clone(),
            Known {
                source: Source::Curseforge,
                project: raw.mod_id.to_string(),
                slug: project.map(|project| project.slug.clone()).filter(|slug| !slug.is_empty()),
                loaders: version.loaders.clone(),
                minecraft: version.minecraft.clone(),
                needs: raw
                    .dependencies
                    .iter()
                    .filter(|dependency| dependency.relation_type == 3 && dependency.mod_id > 0)
                    .map(|dependency| dependency.mod_id.to_string())
                    .collect(),
                published: None,
            },
        );
    }

    // hangar, from our record. only files the catalogue knows get checked for updates
    let mut confirmed: HashSet<String> = HashSet::new();
    if kind == Kind::Plugins && files.iter().any(|file| file.source.is_none()) {
        let (mut hangar_misses, mut spigot_misses) = (0, 0);
        let records = records(client, server).await;
        let candidates: Vec<String> = files
            .iter()
            .filter(|file| file.source.is_none())
            .filter(|file| jar_file(&file.file).is_some_and(|(base, _)| records.hangar.contains_key(base)))
            .map(|file| format!("{folder}/{}", file.file))
            .collect();
        if !candidates.is_empty() {
            let sha256 = node::checksums(client, server, wings_api::Algorithm::Sha256, &candidates).await?;
            for file in &mut files {
                let Some((base, _)) = jar_file(&file.file) else { continue };
                let Some(record) = records.hangar.get(base) else { continue };
                if sha256.get(&format!("{folder}/{}", file.file)) != Some(&record.sha256) { // only while it's still the file we installed
                    continue;
                }

                file.source = Some(Source::Hangar);
                file.project = Some(record.project.clone());
                file.version = Some(short(&record.version, 80));
                file.version_id = Some(record.version.clone());
                file.side = Side::Server;
                if hangar_misses < RECORD_MISSES {
                    if let Some(card) = hangar::card_of(state, settings, &record.project).await {
                        file.name = card.name;
                        file.summary = Some(card.summary).filter(|text| !text.is_empty());
                        file.icon = card.icon;
                        file.website = card.website;
                        confirmed.insert(file.file.clone());
                    } else {
                        hangar_misses += 1;
                    }
                }
                known.insert(
                    file.file.clone(),
                    Known {
                        source: Source::Hangar,
                        project: record.project.clone(),
                        slug: Some(record.project.clone()),
                        loaders: Vec::new(),
                        minecraft: Vec::new(),
                        needs: Vec::new(),
                        published: None,
                    },
                );
            }
        }

        // spigotmc, same thing. we already have every file's sha1
        for file in &mut files {
            if file.source.is_some() {
                continue;
            }
            let Some((base, _)) = jar_file(&file.file) else { continue };
            let Some(record) = records.spigot.get(base) else { continue };
            if sha1_of(&file.file).as_ref() != Some(&record.sha1) {
                continue;
            }

            file.source = Some(Source::Spigot);
            file.project = Some(record.project.clone());
            file.version = Some(short(&record.name, 80)).filter(|name| !name.is_empty());
            file.version_id = Some(record.version.clone());
            file.side = Side::Server;
            let mut slug = None;
            if !settings.spigot_enabled { // admin turned it off so don't ask its index either, the record alone still says what the file is
                file.name = jar_file(&file.file).map(|(base, _)| base.trim_end_matches(".jar").to_string()).unwrap_or_default();
            } else if spigot_misses < RECORD_MISSES {
                if let Some(card) = spigot::card_of(state, settings, &record.project).await {
                    slug = Some(card.name.clone());
                    file.name = card.name;
                    file.summary = Some(card.summary).filter(|text| !text.is_empty());
                    file.icon = card.icon;
                    file.website = card.website;
                    confirmed.insert(file.file.clone());
                } else {
                    spigot_misses += 1;
                }
            }
            known.insert(
                file.file.clone(),
                Known {
                    source: Source::Spigot,
                    project: record.project.clone(),
                    slug,
                    loaders: Vec::new(),
                    minecraft: Vec::new(),
                    needs: Vec::new(),
                    published: None,
                },
            );
        }
    }

    // what's wrong with each. collect every name an installed project goes by so a dep from the other catalogue still counts
    let mut present: HashSet<(Source, String)> = HashSet::new();
    let mut present_names: HashSet<String> = HashSet::new();
    for file in files.iter().filter(|file| file.enabled) {
        if let Some(known) = known.get(&file.file) {
            present.insert((known.source, known.project.clone()));
            present_names.insert(lists::key(&file.name));
            if let Some(slug) = &known.slug {
                present_names.insert(lists::key(slug));
            }
        }
    }
    present_names.remove("");

    let mut wanted_modrinth: Vec<String> = Vec::new(); // names of missing deps, looked up once
    let mut wanted_curseforge: Vec<u64> = Vec::new();
    for file in files.iter().filter(|file| file.enabled) {
        let Some(known) = known.get(&file.file) else { continue };
        for need in &known.needs {
            if present.contains(&(known.source, need.clone())) {
                continue;
            }
            match known.source {
                Source::Modrinth => wanted_modrinth.push(need.clone()),
                Source::Curseforge => wanted_curseforge.extend(need.parse::<u64>().ok()),
                Source::Hangar | Source::Spigot => {}
            }
        }
    }
    let needed_modrinth = modrinth::projects(state, settings, &wanted_modrinth).await.unwrap_or_default();
    let needed_curseforge = if wanted_curseforge.is_empty() {
        HashMap::new()
    } else {
        curseforge::projects(state, settings, &wanted_curseforge).await.unwrap_or_default()
    };

    let mut twins: HashMap<(Source, String), Vec<String>> = HashMap::new();
    for file in files.iter().filter(|file| file.enabled) {
        if let Some(known) = known.get(&file.file) {
            twins
                .entry((known.source, known.project.clone()))
                .or_default()
                .push(file.file.clone());
        }
    }

    for file in files.iter_mut().filter(|file| file.enabled) {
        let found = known.get(&file.file);

        if kind == Kind::Mods {
            let facts = Facts {
                file: &file.file,
                slug: found.and_then(|known| known.slug.as_deref()),
                catalogue: file.side,
                catalogue_name: file.source.map(Source::name).unwrap_or_default(),
            };
            if let Some((kind, why)) = client_only(settings, &facts, platform.server_pack) {
                file.problems.push(Problem::new(kind, why));
            }
        }

        let Some(found) = found else { continue };

        if let Some(problem) = misfit(platform, kind, &found.loaders, &found.minecraft) {
            let fits_after_all = found.source == Source::Modrinth // modrinth can list one jar under several versions (one per loader), it's only wrong if none of them fit
                && match sha1_of(&file.file) {
                    Some(sum) => modrinth::all_by_sha1(state, settings, &sum)
                        .await
                        .unwrap_or_default()
                        .iter()
                        .any(|version| misfit(platform, kind, &version.loaders, &version.game_versions).is_none()),
                    None => false,
                };
            if !fits_after_all {
                file.problems.push(problem);
            }
        }

        if let Some(others) = twins.get(&(found.source, found.project.clone()))
            && others.len() > 1
        {
            let other: Vec<&str> = others
                .iter()
                .filter(|other| **other != file.file)
                .map(String::as_str)
                .collect();
            file.problems.push(Problem::new(
                "twice",
                format!(
                    "It is in the folder twice: also as {}. Most servers do not start with two copies. Remove the older one.",
                    other.join(", ")
                ),
            ));
        }

        let mut missing = Vec::new();
        for need in &found.needs {
            if present.contains(&(found.source, need.clone())) {
                continue;
            }
            let (name, slug) = match found.source {
                Source::Modrinth => match needed_modrinth.get(need) {
                    Some(project) => (short(&project.title, 120), project.slug.clone()),
                    None => continue,
                },
                Source::Curseforge => match need.parse::<u64>().ok().and_then(|id| needed_curseforge.get(&id)) {
                    Some(project) => (short(&project.name, 120), project.slug.clone()),
                    None => continue,
                },
                Source::Hangar | Source::Spigot => continue,
            };
            if present_names.contains(&lists::key(&name)) || present_names.contains(&lists::key(&slug)) { // there under another catalogue's name
                continue;
            }
            let entry = Missing {
                source: found.source,
                project: need.clone(),
                name,
            };
            if !missing.contains(&entry) {
                missing.push(entry);
            }
        }
        if !missing.is_empty() {
            let names: Vec<&str> = missing.iter().map(|missing| missing.name.as_str()).collect();
            file.problems.push(Problem {
                kind: "needs",
                text: format!(
                    "It needs {}, which {} not in the folder.",
                    match names.as_slice() {
                        [one] => one.to_string(),
                        [first @ .., last] => format!("{} and {last}", first.join(", ")),
                        [] => String::new(),
                    },
                    if names.len() == 1 { "is" } else { "are" }
                ),
                missing,
            });
        }
    }

    // newer versions
    let loaders = kind.loaders(platform);
    if !loaders.is_empty() {
        for (current, types) in [ // releases only get offered releases, betas also get betas
            (Channel::Release, &["release"][..]),
            (Channel::Beta, &["release", "beta"][..]),
            (Channel::Alpha, &["release", "beta", "alpha"][..]),
        ] {
            let sums: Vec<String> = files
                .iter()
                .filter(|file| file.source == Some(Source::Modrinth) && file.channel == Some(current))
                .filter_map(|file| sha1_of(&file.file))
                .collect();
            if sums.is_empty() {
                continue;
            }
            let Ok(newest) = modrinth::newest_for(
                state,
                settings,
                &sums,
                loaders,
                platform.minecraft.as_deref().filter(|_| !platform.proxy),
                types,
            )
            .await
            else {
                continue;
            };

            for file in &mut files {
                let Some(newer) = sha1_of(&file.file).and_then(|sum| newest.get(&sum)) else {
                    continue;
                };
                let published = known.get(&file.file).and_then(|known| known.published.as_deref());
                let is_newer = match (published, newer.date_published.as_deref()) {
                    (Some(current), Some(newer)) => newer > current,
                    _ => false,
                };
                if file.source == Some(Source::Modrinth)
                    && file.version_id.as_deref() != Some(newer.id.as_str())
                    && is_newer
                    && newer.file_name().is_some()
                {
                    file.update = Some(Offer {
                        version_id: newer.id.clone(),
                        version: short(&newer.version_number, 80),
                        channel: newer.channel(),
                    });
                }
            }
        }

        for file in &mut files {
            match file.source {
                Some(Source::Curseforge) => {
                    let Some(raw) = on_curseforge.get(&file.file) else { continue };
                    let Some(project) = curseforge_projects.get(&raw.mod_id) else { continue };
                    if let Some((id, name, channel)) = curseforge::newest_file(project, kind, platform)
                        && id > raw.id
                        && rank(channel) <= file.channel.map(rank).unwrap_or(2)
                    {
                        file.update = Some(Offer {
                            version_id: id.to_string(),
                            version: name,
                            channel,
                        });
                    }
                }
                Some(Source::Hangar) => {
                    if !confirmed.contains(&file.file) {
                        continue;
                    }
                    let (Some(project), Some(current)) = (file.project.clone(), file.version_id.clone()) else {
                        continue;
                    };
                    let Ok(newest) = hangar::resolve(state, settings, platform, &project, None).await else {
                        continue;
                    };
                    let installed = hangar::resolve(state, settings, platform, &project, Some(&current)).await.ok();
                    let is_newer = match (
                        installed.as_ref().and_then(|installed| installed.version.published.as_deref()),
                        newest.version.published.as_deref(),
                    ) {
                        (Some(current), Some(newer)) => newer > current,
                        _ => false,
                    };
                    if newest.version.id != current && is_newer && newest.download.is_some() {
                        file.update = Some(Offer {
                            version_id: newest.version.id.clone(),
                            version: newest.version.name.clone(),
                            channel: newest.version.channel,
                        });
                    }
                }
                Some(Source::Spigot) if settings.spigot_enabled => {
                    if !confirmed.contains(&file.file) {
                        continue;
                    }
                    let (Some(project), Some(current)) = (file.project.clone(), file.version_id.clone()) else {
                        continue;
                    };
                    let Ok(newest) = spigot::resolve(state, settings, platform, &project, None).await else { // what can be fetched now, spigotmc numbers versions upwards
                        continue;
                    };
                    if newest.download.is_some() && number(&newest.version.id) > number(&current) {
                        file.update = Some(Offer {
                            version_id: newest.version.id.clone(),
                            version: newest.version.name.clone(),
                            channel: newest.version.channel,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    files.sort_by_key(|file| file.name.to_lowercase());
    listing.files = files;

    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_files_count() {
        assert_eq!(jar_file("sodium-0.6.jar"), Some(("sodium-0.6.jar", true)));
        assert_eq!(jar_file("sodium-0.6.jar.disabled"), Some(("sodium-0.6.jar", false)));
        assert_eq!(jar_file("Sodium.JAR.DISABLED"), Some(("Sodium.JAR", false)));
        assert_eq!(jar_file("Just Enough Items.jar"), Some(("Just Enough Items.jar", true)));
        for other in [
            "",
            ".jar",
            "readme.txt",
            "a.jar.bak",
            "a.jar.installing",
            ".a.jar",
            "a.zip",
            "a.disabled",
            "sub/a.jar",
            "a\\b.jar",
            "a\n.jar",
        ] {
            assert_eq!(jar_file(other), None, "{other:?}");
        }
    }

    #[test]
    fn patterns() {
        assert!(glob("sodium*", "Sodium-fabric-0.6.jar"));
        assert!(glob("*minimap*", "xaeros-minimap-1.jar"));
        assert!(glob("a?c.jar", "abc.jar"));
        assert!(!glob("sodium", "sodium-fabric-0.6.jar"));
        assert!(!glob("a?c.jar", "ac.jar"));
        assert!(glob("*", ""));
    }

    fn facts<'a>(file: &'a str, slug: Option<&'a str>, catalogue: Side) -> Facts<'a> {
        Facts {
            file,
            slug,
            catalogue,
            catalogue_name: "Modrinth",
        }
    }

    #[test]
    fn mods_for_the_players_game() {
        let settings = McSettings::default();
        let verdict = |facts: Facts, server_pack: bool| client_only(&settings, &facts, server_pack).map(|(kind, _)| kind);

        assert_eq!(verdict(facts("sodium-fabric-0.6.jar", Some("sodium"), Side::Client), false), Some("client_only")); // catalogue's own word is certain
        assert_eq!(verdict(facts("whatever.jar", None, Side::Client), false), Some("client_only"));
        assert_eq!(verdict(facts("x.jar", Some("sodium"), Side::Unknown), false), Some("maybe_client_only")); // a list alone is a hint
        assert_eq!(verdict(facts("x.jar", Some("appleskin"), Side::Both), false), None); // list vs the catalogue's label says nothing
        assert_eq!(verdict(facts("x.jar", Some("appleskin"), Side::Server), false), None);
        assert_eq!(verdict(facts("fabric-api-0.116.jar", Some("fabric-api"), Side::Both), false), None); // regular mod
        assert_eq!(verdict(facts("fabric-api-0.116.jar", None, Side::Unknown), false), None);

        assert_eq!(verdict(facts("sodium-fabric-0.6.jar", Some("sodium"), Side::Client), true), Some("maybe_client_only")); // in a server pack even a certain one is only a hint
        assert_eq!(verdict(facts("fabric-api-0.116.jar", Some("fabric-api"), Side::Both), true), None);
    }

    #[test]
    fn the_hosts_own_lists_win() {
        let mut settings = McSettings::default();
        settings.mods_always_kept = vec!["sodium".into(), "*minimap*".into()];
        settings.mods_always_removed = vec!["badmod".into()];

        assert!(client_only(&settings, &facts("sodium-0.6.jar", Some("sodium"), Side::Client), false).is_none());
        assert!(client_only(&settings, &facts("xaeros-minimap-1.jar", None, Side::Client), false).is_none());
        assert_eq!(
            client_only(&settings, &facts("x.jar", Some("badmod"), Side::Both), false).map(|(kind, _)| kind),
            Some("client_only")
        );

        settings.mod_check = "careful".into();
        assert!(client_only(&settings, &facts("x.jar", Some("iris"), Side::Unknown), false).is_none());
        assert!(client_only(&settings, &facts("x.jar", Some("iris"), Side::Client), false).is_some());

        settings.mod_check = "off".into();
        assert!(client_only(&settings, &facts("iris-1.8.jar", Some("iris"), Side::Client), false).is_none());
        assert!(client_only(&settings, &facts("x.jar", Some("badmod"), Side::Both), false).is_none());
    }

    fn server(software: &str, minecraft: Option<&str>) -> Platform {
        let (mods, plugins, proxy) = super::super::platform::loads(software, minecraft);

        Platform {
            software: Some(software.into()),
            software_name: Some(super::super::platform::software_name(software)),
            minecraft: minecraft.map(str::to_string),
            mods,
            plugins,
            proxy,
            ..Default::default()
        }
    }

    fn texts(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn files_for_something_else() {
        let fabric = server("fabric", Some("1.21.1"));
        let kind_of = |platform: &Platform, kind: Kind, loaders: &[&str], versions: &[&str]| {
            misfit(platform, kind, &texts(loaders), &texts(versions)).map(|problem| problem.kind)
        };

        assert_eq!(kind_of(&fabric, Kind::Mods, &["fabric"], &["1.21.1"]), None);
        assert_eq!(kind_of(&fabric, Kind::Mods, &["forge", "neoforge"], &["1.21.1"]), Some("wrong_loader"));
        assert_eq!(kind_of(&fabric, Kind::Mods, &["fabric"], &["1.20.1", "1.20.4"]), Some("other_minecraft"));
        assert_eq!(kind_of(&fabric, Kind::Mods, &[], &[]), None); // nothing known about the file, nothing to say

        let text = misfit(&fabric, Kind::Mods, &texts(&["forge", "neoforge"]), &[]).unwrap().text;
        assert_eq!(text, "It is made for Forge and NeoForge, and this server runs Fabric.");
        let text = misfit(&fabric, Kind::Mods, &texts(&["fabric"]), &texts(&["1.20.4", "1.20.1", "1.20.2"])).unwrap().text;
        assert!(text.contains("Minecraft 1.20.1 to 1.20.4"), "{text}");

        assert_eq!(kind_of(&server("quilt", Some("1.21.1")), Kind::Mods, &["fabric"], &["1.21.1"]), None); // fabric mod on quilt is fine
        let paper = server("paper", Some("1.21.1")); // spigot plugin on paper is fine, velocity plugin isn't
        assert_eq!(kind_of(&paper, Kind::Plugins, &["spigot", "bukkit"], &["1.21.1"]), None);
        assert_eq!(kind_of(&paper, Kind::Plugins, &["velocity"], &["1.21.1"]), Some("wrong_loader"));
        assert_eq!(kind_of(&server("velocity", None), Kind::Plugins, &["velocity"], &["1.8"]), None); // proxy plugins aren't tied to an mc version
        assert_eq!(kind_of(&Platform::default(), Kind::Mods, &["forge"], &["1.20.1"]), None); // unknown software doesn't get judged
    }

    #[test]
    fn hangar_records_are_checked() {
        let sum = "ae516eeb581df0f3f37408a23abc015bc8e9f7f526ebab6e90967f37cae56fd3";
        let record = |project: &str, version: &str, sha256: &str| HangarRecord {
            project: project.into(),
            version: version.into(),
            sha256: sha256.into(),
        };
        let records = Records {
            hangar: HashMap::from([
                ("ViaVersion-5.2.1.jar".to_string(), record("ViaVersion", "5.2.1", sum)),
                ("bad-project.jar".to_string(), record("../x", "1", sum)),
                ("bad-version.jar".to_string(), record("x", "1/2", sum)),
                ("bad-sum.jar".to_string(), record("x", "1", "nope")),
                ("../escape.jar".to_string(), record("x", "1", sum)),
                ("off.jar.disabled".to_string(), record("x", "1", sum)),
            ]),
            ..Default::default()
        }
        .checked();

        assert_eq!(records.hangar.keys().collect::<Vec<_>>(), ["ViaVersion-5.2.1.jar"]);
        assert_eq!(serde_json::from_str::<Records>(r#"{"hangar": {}}"#).unwrap(), Records::default()); // old records from before spigotmc was a source still read and write the same
        assert_eq!(serde_json::to_string(&Records::default()).unwrap(), r#"{"hangar":{}}"#);
    }

    #[test]
    fn spigot_records_are_checked() {
        let record = |project: &str, version: &str, name: &str, sha1: &str| SpigotRecord {
            project: project.into(),
            version: version.into(),
            name: name.into(),
            sha1: sha1.into(),
        };
        let sha1 = "c8ff2d014f159757b0c978a2f49ba7e56c5df467";
        let records = Records {
            spigot: HashMap::from([
                ("PlaceholderAPI-2.12.3.jar".to_string(), record("6245", "644618", "2.12.3", sha1)),
                ("a.jar.disabled".to_string(), record("6245", "644618", "2.12.3", sha1)),
                ("../b.jar".to_string(), record("6245", "644618", "2.12.3", sha1)),
                ("c.jar".to_string(), record("placeholderapi", "644618", "2.12.3", sha1)),
                ("d.jar".to_string(), record("6245", "../1", "2.12.3", sha1)),
                ("e.jar".to_string(), record("6245", "644618", "2.12.3", "abc")),
                ("f.jar".to_string(), record("6245", "644618", &"x".repeat(81), sha1)),
            ]),
            ..Default::default()
        }
        .checked();
        assert_eq!(records.spigot.keys().collect::<Vec<_>>(), ["PlaceholderAPI-2.12.3.jar"]);
    }
}
