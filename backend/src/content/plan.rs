// works out what installing one project would do (it + whatever it needs that's missing) before touching anything. page shows it as a confirm list like the modrinth/cf apps do. read only

use super::{
    Kind, Platform, Resolved, Side, Source,
    installed::{File, jar_file},
    lists,
};
use crate::{packs::Channel, settings::McSettings};
use serde::Serialize;
use shared::State;
use std::collections::{HashSet, VecDeque};
use utoipa::ToSchema;

const MAX_STEPS: usize = 30; // max steps per plan
const MAX_DEPTH: u8 = 4; // how deep we follow deps of deps
const MAX_LOOKUPS: usize = 60; // max dep lookups per plan, steps or not

#[derive(ToSchema, Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// `client_only`, `maybe_client_only` or `misfit`.
    pub kind: &'static str,
    pub text: String,
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct Step {
    #[schema(inline)]
    pub source: Source,
    pub project: String,
    pub name: String,
    pub icon: Option<String>,
    pub website: Option<String>,
    /// `false` = something the requested project depends on.
    pub main: bool,
    pub version_id: String,
    pub version: String,
    #[schema(inline)]
    pub channel: Channel,
    pub file: String,
    pub size: Option<u64>,
    /// `install` (not on the server), `replace` (another version is there and gets swapped), `keep` (already there, left alone), `unavailable` (can't install it from here).
    pub action: &'static str,
    /// For `replace` and `keep`: the file in the folder.
    pub existing: Option<String>,
    pub existing_version: Option<String>,
    /// For `unavailable`: why.
    pub unavailable: String,
    /// Where to get it by hand then.
    pub manual: Option<String>,
    #[schema(inline)]
    pub warnings: Vec<Warning>,
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct Plan {
    #[schema(inline)]
    pub steps: Vec<Step>,
    /// Deps none of our catalogues have, by name.
    pub needs_elsewhere: Vec<String>,
    /// Files on the server it says it's incompatible with.
    pub clashes: Vec<String>,
}

pub fn existing<'a>(files: &'a [File], source: Source, project: &str, name: &str, file: &str) -> Option<&'a File> { // same project from the same catalogue, the file name the version would get, or same name for stuff from another catalogue
    let same_project = |candidate: &&File| {
        candidate.source == Some(source)
            && candidate
                .project
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(project))
    };
    let same_file = |candidate: &&File| {
        !file.is_empty() && jar_file(&candidate.file).is_some_and(|(base, _)| base.eq_ignore_ascii_case(file))
    };
    let key = lists::key(name);
    let same_name = |candidate: &&File| {
        key.len() >= 3 && candidate.source.is_some() && candidate.source != Some(source) && lists::key(&candidate.name) == key
    };

    files
        .iter()
        .find(same_project)
        .or_else(|| files.iter().find(same_file))
        .or_else(|| files.iter().find(same_name))
}

fn warnings(settings: &McSettings, kind: Kind, platform: &Platform, resolved: &Resolved) -> Vec<Warning> {
    let mut warnings = Vec::new();

    if kind == Kind::Mods && settings.mod_check != "off" {
        let side = match resolved.version.side {
            Side::Unknown => resolved.card.side,
            side => side,
        };
        let listed = lists::client_only_file(&resolved.version.file);
        match side {
            Side::Client => warnings.push(Warning {
                kind: "client_only",
                text: format!(
                    "{} only works in a player's own game. On a server it does nothing, and it can stop the server from starting.",
                    resolved.card.name
                ),
            }),
            Side::Unknown if listed && settings.mod_check != "careful" => warnings.push(Warning {
                kind: "maybe_client_only",
                text: format!(
                    "{} is on community lists of mods that only work in a player's own game. It may do nothing on a server.",
                    resolved.card.name
                ),
            }),
            _ => {}
        }
    }

    if !resolved.version.fits {
        let made_for: Vec<String> = resolved
            .version
            .loaders
            .iter()
            .map(|loader| super::platform::software_name(loader))
            .chain(
                resolved
                    .version
                    .minecraft
                    .first()
                    .map(|newest| match resolved.version.minecraft.last() {
                        Some(oldest) if oldest != newest => format!("Minecraft {oldest} to {newest}"),
                        _ => format!("Minecraft {newest}"),
                    }),
            )
            .collect();
        let runs: Vec<String> = platform
            .software_name
            .clone()
            .into_iter()
            .chain(platform.minecraft.clone().filter(|_| !platform.proxy))
            .collect();

        warnings.push(Warning {
            kind: "misfit",
            text: if made_for.is_empty() || runs.is_empty() {
                "This version is not made for what this server runs. It will probably not load.".into()
            } else {
                format!(
                    "This version is made for {}, and this server runs {}. It will probably not load.",
                    made_for.join(", "),
                    runs.join(" ")
                )
            },
        });
    }

    warnings
}

fn step(
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    files: &[File],
    resolved: &Resolved,
    main: bool,
) -> Step {
    let there = existing(
        files,
        resolved.card.source,
        &resolved.card.id,
        &resolved.card.name,
        &resolved.version.file,
    );
    let same_version = there.is_some_and(|file| {
        file.source == Some(resolved.card.source) && file.version_id.as_deref() == Some(resolved.version.id.as_str())
    });

    let action = match there {
        Some(_) if !main || same_version => "keep", // if something else depends on it, whatever version is there is fine
        _ if resolved.download.is_none() => "unavailable",
        Some(_) => "replace",
        None => "install",
    };

    Step {
        source: resolved.card.source,
        project: resolved.card.id.clone(),
        name: resolved.card.name.clone(),
        icon: resolved.card.icon.clone(),
        website: resolved.card.website.clone(),
        main,
        version_id: resolved.version.id.clone(),
        version: resolved.version.name.clone(),
        channel: resolved.version.channel,
        file: resolved.version.file.clone(),
        size: resolved.version.size,
        action,
        existing: there.map(|file| file.file.clone()),
        existing_version: there.and_then(|file| file.version.clone()),
        unavailable: if action == "unavailable" {
            if resolved.version.unavailable.is_empty() {
                "This version cannot be downloaded from here.".into()
            } else {
                resolved.version.unavailable.clone()
            }
        } else {
            String::new()
        },
        manual: resolved.version.manual.clone().filter(|_| action == "unavailable"),
        warnings: if action == "keep" {
            Vec::new()
        } else {
            warnings(settings, kind, platform, resolved)
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn plan( // that version, or the newest that fits
    state: &State,
    settings: &McSettings,
    kind: Kind,
    platform: &Platform,
    files: &[File],
    source: Source,
    project: &str,
    version: Option<&str>,
) -> Result<Plan, anyhow::Error> {
    let main = super::resolve(state, settings, kind, platform, source, project, version).await?;

    let mut plan = Plan {
        steps: vec![step(settings, kind, platform, files, &main, true)],
        needs_elsewhere: main.needs_elsewhere.clone(),
        clashes: Vec::new(),
    };
    for clash in &main.clashes {
        if let Some(file) = files.iter().find(|file| {
            file.enabled && file.source == Some(source) && file.project.as_deref() == Some(clash.as_str())
        }) {
            plan.clashes.push(file.name.clone());
        }
    }

    let mut seen: HashSet<(Source, String)> = HashSet::from([(source, main.card.id.to_lowercase())]);
    let mut queue: VecDeque<(super::Need, u8)> = main.needs.iter().cloned().map(|need| (need, 1)).collect();
    let mut looked_up = 0;
    while let Some((need, depth)) = queue.pop_front() {
        if plan.steps.len() >= MAX_STEPS {
            break;
        }
        if !seen.insert((need.source, need.project.to_lowercase())) {
            continue;
        }
        looked_up += 1; // counts even if it never becomes a step, deps lists are author written
        if looked_up > MAX_LOOKUPS {
            break;
        }

        let mut resolved = // the version the author pinned, or the newest that fits if that's gone
            super::resolve(state, settings, kind, platform, need.source, &need.project, need.version.as_deref()).await;
        if resolved.is_err() && need.version.is_some() {
            resolved = super::resolve(state, settings, kind, platform, need.source, &need.project, None).await;
        }

        match resolved {
            Ok(resolved) => {
                if !seen.insert((need.source, resolved.card.id.to_lowercase())) && resolved.card.id != need.project {
                    continue;
                }
                let step = step(settings, kind, platform, files, &resolved, false);
                if step.action != "keep" && depth < MAX_DEPTH {
                    queue.extend(resolved.needs.iter().cloned().map(|need| (need, depth + 1)));
                }
                for name in &resolved.needs_elsewhere {
                    if !plan.needs_elsewhere.contains(name) {
                        plan.needs_elsewhere.push(name.clone());
                    }
                }
                plan.steps.push(step);
            }
            Err(_) => {
                let card = super::page(state, settings, kind, need.source, &need.project) // still worth listing, customer has to get it some other way
                    .await
                    .ok()
                    .map(|page| page.card);
                let name = card.as_ref().map(|card| card.name.clone()).unwrap_or_else(|| need.project.clone());
                if existing(files, need.source, &need.project, &name, "").is_some() {
                    continue;
                }

                plan.steps.push(Step {
                    source: need.source,
                    project: need.project.clone(),
                    name,
                    icon: card.as_ref().and_then(|card| card.icon.clone()),
                    website: card.as_ref().and_then(|card| card.website.clone()),
                    main: false,
                    version_id: String::new(),
                    version: String::new(),
                    channel: Channel::Release,
                    file: String::new(),
                    size: None,
                    action: "unavailable",
                    existing: None,
                    existing_version: None,
                    unavailable: format!("{} has no version of it for what this server runs.", need.source.name()),
                    manual: card.and_then(|card| card.website),
                    warnings: Vec::new(),
                });
            }
        }
    }
    plan.needs_elsewhere.truncate(20);

    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::super::{Card, Check, Download, Version};
    use super::*;

    fn file(name: &str, source: Option<Source>, project: Option<&str>, title: &str, version_id: Option<&str>) -> File {
        File {
            file: name.into(),
            enabled: !name.ends_with(".disabled"),
            size: 1,
            modified: chrono::DateTime::UNIX_EPOCH,
            source,
            project: project.map(str::to_string),
            name: title.into(),
            summary: None,
            icon: None,
            website: None,
            version: version_id.map(|id| format!("v-{id}")),
            version_id: version_id.map(str::to_string),
            channel: None,
            side: Side::Unknown,
            problems: Vec::new(),
            update: None,
        }
    }

    fn folder() -> Vec<File> {
        vec![
            file("fabric-api-0.116.0+1.21.1.jar", Some(Source::Modrinth), Some("P7dR8mSH"), "Fabric API", Some("old")),
            file("lithium-0.14.jar.disabled", Some(Source::Modrinth), Some("gvQqBUqZ"), "Lithium", Some("lith")),
            file("my-own-mod.jar", None, None, "my-own-mod", None),
        ]
    }

    #[test]
    fn what_is_there_already() {
        let files = folder();
        let found = |source, project: &str, name: &str, file: &str| {
            existing(&files, source, project, name, file).map(|file| file.file.as_str())
        };

        assert_eq!(found(Source::Modrinth, "P7dR8mSH", "Fabric API", "fabric-api-0.120.jar"), Some("fabric-api-0.116.0+1.21.1.jar")); // same project + catalogue, whatever the file's called
        assert_eq!(found(Source::Curseforge, "306612", "Fabric API", "other.jar"), Some("fabric-api-0.116.0+1.21.1.jar")); // same mod from the other catalogue, by name
        assert_eq!(found(Source::Curseforge, "1", "Something", "lithium-0.14.jar"), Some("lithium-0.14.jar.disabled")); // exact file name, disabled or not, known or not
        assert_eq!(found(Source::Curseforge, "2", "Something", "My-Own-Mod.jar"), Some("my-own-mod.jar"));
        assert_eq!(found(Source::Modrinth, "AANobbMI", "Sodium", "sodium-0.6.jar"), None); // nothing like it
        assert_eq!(found(Source::Modrinth, "x", "my-own-mod", "else.jar"), None); // unknown files never match on name alone
    }

    fn resolved(id: &str, name: &str, version: &str, file: &str, side: Side, fits: bool, download: bool) -> Resolved {
        Resolved {
            card: Card {
                source: Source::Modrinth,
                id: id.into(),
                name: name.into(),
                summary: String::new(),
                icon: None,
                author: None,
                downloads: None,
                updated: None,
                categories: Vec::new(),
                side: Side::Unknown,
                website: None,
                blocked: None,
            },
            version: Version {
                id: version.into(),
                name: version.into(),
                channel: Channel::Release,
                minecraft: vec!["1.20.4".into(), "1.20.1".into()],
                loaders: vec!["forge".into()],
                published: None,
                downloads: None,
                size: None,
                file: file.into(),
                fits,
                unavailable: if download { String::new() } else { "Its author keeps it elsewhere.".into() },
                manual: Some("https://example.com/get".into()),
                side,
            },
            download: download.then(|| Download {
                url: "https://cdn.modrinth.com/x.jar".into(),
                check: Check::Sha512("0".repeat(128)),
            }),
            needs: Vec::new(),
            needs_elsewhere: Vec::new(),
            clashes: Vec::new(),
        }
    }

    fn fabric() -> Platform {
        Platform {
            software: Some("fabric".into()),
            software_name: Some("Fabric".into()),
            minecraft: Some("1.21.1".into()),
            mods: vec!["fabric".into()],
            ..Default::default()
        }
    }

    #[test]
    fn what_a_step_does() {
        let settings = McSettings::default();
        let files = folder();
        let action = |resolved: &Resolved, main: bool| step(&settings, Kind::Mods, &fabric(), &files, resolved, main);

        let new = action(&resolved("AANobbMI", "Sodium", "v1", "sodium-0.6.jar", Side::Both, true, true), true);
        assert_eq!((new.action, new.existing.as_deref()), ("install", None));
        assert!(new.warnings.is_empty());

        let update = action(&resolved("P7dR8mSH", "Fabric API", "new", "fabric-api-0.120.jar", Side::Both, true, true), true); // new version replaces the old file
        assert_eq!((update.action, update.existing.as_deref()), ("replace", Some("fabric-api-0.116.0+1.21.1.jar")));
        assert_eq!(update.existing_version.as_deref(), Some("v-old"));

        let same = action(&resolved("P7dR8mSH", "Fabric API", "old", "fabric-api-0.116.0+1.21.1.jar", Side::Both, true, true), true); // same version is left alone
        assert_eq!(same.action, "keep");

        let needed = action(&resolved("P7dR8mSH", "Fabric API", "new", "fabric-api-0.120.jar", Side::Both, true, true), false); // deps are left alone in any version
        assert_eq!(needed.action, "keep");

        let withheld = action(&resolved("zzz", "Kept away", "v1", "kept.jar", Side::Both, true, false), true);
        assert_eq!(withheld.action, "unavailable");
        assert_eq!(withheld.unavailable, "Its author keeps it elsewhere.");
        assert_eq!(withheld.manual.as_deref(), Some("https://example.com/get"));
    }

    #[test]
    fn warnings_before_an_install() {
        let mut settings = McSettings::default();
        let kinds = |settings: &McSettings, resolved: &Resolved| {
            warnings(settings, Kind::Mods, &fabric(), resolved)
                .into_iter()
                .map(|warning| warning.kind)
                .collect::<Vec<_>>()
        };

        let client = resolved("AANobbMI", "Sodium", "v1", "sodium-0.6.jar", Side::Client, true, true);
        assert_eq!(kinds(&settings, &client), ["client_only"]);

        let wrong = resolved("x", "A Forge mod", "v1", "forge-thing.jar", Side::Both, false, true);
        let text = warnings(&settings, Kind::Mods, &fabric(), &wrong).remove(0).text;
        assert_eq!(
            text,
            "This version is made for Forge, Minecraft 1.20.1 to 1.20.4, and this server runs Fabric 1.21.1. It will probably not load."
        );

        settings.mod_check = "off".into();
        assert!(kinds(&settings, &client).is_empty());
        assert!(warnings(&McSettings::default(), Kind::Plugins, &fabric(), &client).is_empty()); // plugins are never client only
    }
}
