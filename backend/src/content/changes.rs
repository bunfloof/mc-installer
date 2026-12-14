//! The changes themselves: putting one file into `mods` or `plugins`, switching one on or
//! off, and removing some. All of it is done by the server's node; the panel only says
//! what, and checks the result.
//!
//! How a file gets in:
//! 1. The node downloads it into the folder under a name no loader reads
//!    (`<name>.jar.installing`).
//! 2. The node works out that file's checksum, and the panel compares it with the one the
//!    catalogue published. A file that differs is removed, and nothing else has changed.
//! 3. Only then is it renamed into place. A file it takes the place of goes to the
//!    server's trash, or is deleted where the server has none.
//!
//! A file that was switched off stays switched off when it is updated.
//!
//! One change at a time per server, so two clicks cannot get in each other's way.

use super::{
    Check, Kind, Resolved, Source,
    installed::{self, DISABLED, HangarRecord, Record, SpigotRecord, jar_file},
    jar_name,
};
use crate::{mcjars::user_error, node};
use axum::http::StatusCode;
use serde::Serialize;
use shared::State;
use utoipa::ToSchema;
use wings_api::client::WingsClient;

const STAGING: &str = ".installing"; // name until the checksum checks out
pub const MAX_REMOVED: usize = 100; // max files per remove request

async fn lock(state: &State, server: uuid::Uuid) -> Result<shared::cache::CacheLock, anyhow::Error> {
    state
        .cache
        .lock(format!("minecraft_installer::content::{server}"), Some(200), Some(5000))
        .await
        .map_err(|_| {
            user_error(
                "Another change to this server's mods or plugins is still running. Try again in a moment.",
                StatusCode::CONFLICT,
            )
        })
}

async fn present(client: &WingsClient, server: uuid::Uuid, folder: &str, names: &[String]) -> Vec<String> {
    let paths: Vec<String> = names.iter().map(|name| format!("{folder}/{name}")).collect();
    let found = node::stat(client, server, paths).await;

    names
        .iter()
        .filter(|name| {
            let path = format!("{folder}/{name}");
            found.iter().any(|entry| entry.file && !entry.directory && entry.name == path)
        })
        .cloned()
        .collect()
}

async fn discard( // to the trash or gone for good. returns the trash entries so we can put them back if the next step fails
    client: &WingsClient,
    server: uuid::Uuid,
    folder: &str,
    names: &[String],
    trash: bool,
) -> Result<Vec<uuid::Uuid>, anyhow::Error> {
    if names.is_empty() {
        return Ok(Vec::new());
    }

    if trash {
        let paths: Vec<String> = names.iter().map(|name| format!("{folder}/{name}")).collect();
        let trashed = node::trash_files(client, server, &paths).await?;
        let entries: Vec<uuid::Uuid> = trashed.entries.iter().map(|entry| entry.uuid).collect();
        if !trashed.skipped.is_empty() {
            let _ = node::restore(client, server, &entries).await;

            return Err(user_error(
                format!(
                    "The {folder} folder is on a mount, which the server's trash does not cover. Nothing was changed. \
                     Remove the file in the file manager instead."
                ),
                StatusCode::EXPECTATION_FAILED,
            ));
        }

        Ok(entries)
    } else {
        let deleted = node::delete(client, server, folder, names).await?;
        if deleted < names.len() as u64 {
            return Err(user_error(
                "Not every file could be removed. Reload the page to see what is still there.",
                StatusCode::EXPECTATION_FAILED,
            ));
        }

        Ok(Vec::new())
    }
}

async fn note(client: &WingsClient, server: uuid::Uuid, kind: Kind, gone: &[String], added: Option<(&str, Record)>) { // keeps the hangar/spigotmc record in sync with the folder. failing to write it just means the plugin shows by file name, never fail over that
    if kind != Kind::Plugins {
        return;
    }

    let mut records = installed::records(client, server).await;
    let before = records.clone();
    for file in gone {
        if let Some((base, _)) = jar_file(file) {
            records.hangar.remove(base);
            records.spigot.remove(base);
        }
    }
    match added {
        Some((file, Record::Hangar(record))) => {
            records.spigot.remove(file);
            records.hangar.insert(file.to_string(), record);
        }
        Some((file, Record::Spigot(record))) => {
            records.hangar.remove(file);
            records.spigot.insert(file.to_string(), record);
        }
        None => {}
    }
    if records == before {
        return;
    }

    let (folder, name) = installed::RECORD_FILE.split_once('/').unwrap_or((".mcinstaller", "plugins.json"));
    match serde_json::to_vec_pretty(&records) {
        Ok(content) => {
            if let Err(error) = node::write_file(client, server, folder, name, content).await {
                tracing::warn!(%server, "could not write the record of installed plugins: {error:#}");
            }
        }
        Err(error) => tracing::warn!(%server, "could not write the record of installed plugins: {error:#}"),
    }
}

#[derive(ToSchema, Serialize, Debug)]
pub struct Installed {
    /// File name in the folder.
    pub file: String,
    /// `false` if it replaced a disabled file, so it stays disabled.
    pub enabled: bool,
    /// Files it replaced.
    pub replaced: Vec<String>,
    /// Those went to the trash (otherwise they're gone).
    pub replaced_to_trash: bool,
    /// The exact same file was already there, nothing got downloaded.
    pub unchanged: bool,
}

#[allow(clippy::too_many_arguments)]
pub async fn install( // replace = the older version in the folder it takes over, a same-name file gets replaced regardless. may_replace = caller is allowed to delete files, which replacing basically is
    state: &State,
    client: &WingsClient,
    server: uuid::Uuid,
    kind: Kind,
    resolved: &Resolved,
    replace: Option<&str>,
    trash: bool,
    may_replace: bool,
) -> Result<Installed, anyhow::Error> {
    let folder = kind.folder();
    let Some(download) = &resolved.download else {
        return Err(user_error(
            if resolved.version.unavailable.is_empty() {
                "This version cannot be downloaded."
            } else {
                resolved.version.unavailable.as_str()
            },
            StatusCode::UNPROCESSABLE_ENTITY,
        ));
    };
    let name = jar_name(&resolved.version.file)
        .ok_or_else(|| user_error("This version is not a jar file.", StatusCode::UNPROCESSABLE_ENTITY))?;
    if let Some(replace) = replace
        && jar_file(replace).is_none()
    {
        return Err(user_error("That file cannot be replaced.", StatusCode::BAD_REQUEST));
    }
    let (algorithm, wanted) = match &download.check {
        Check::Sha512(sum) => (wings_api::Algorithm::Sha512, sum),
        Check::Sha256(sum) => (wings_api::Algorithm::Sha256, sum),
        Check::Sha1(sum) => (wings_api::Algorithm::Sha1, sum),
    };

    let _lock = lock(state, server).await?;

    let mut asked = vec![name.clone(), format!("{name}{DISABLED}")]; // what's there now
    if let Some(replace) = replace
        && !asked.iter().any(|known| known == replace)
    {
        asked.push(replace.to_string());
    }
    let there = present(client, server, folder, &asked).await;
    if let Some(replace) = replace
        && !there.iter().any(|file| file == replace)
    {
        return Err(user_error(
            format!("{replace} is not in the {folder} folder any more. Reload the page."),
            StatusCode::CONFLICT,
        ));
    }

    let enabled = replace.is_none_or(|file| jar_file(file).is_some_and(|(_, enabled)| enabled));
    let target = if enabled { name.clone() } else { format!("{name}{DISABLED}") };

    let identical = there.contains(&target) && { // same file might already be there (double install, or a copy of the new version next to the old one)
        let path = format!("{folder}/{target}");
        node::checksums(client, server, algorithm, std::slice::from_ref(&path))
            .await?
            .get(&path)
            .is_some_and(|sum| sum.eq_ignore_ascii_case(wanted))
    };
    let old: Vec<String> = there
        .iter()
        .filter(|file| !(identical && **file == target))
        .cloned()
        .collect();
    if !old.is_empty() && !may_replace {
        return Err(user_error(
            format!(
                "This takes the place of {}, and you are not allowed to delete files on this server.",
                old.join(", ")
            ),
            StatusCode::FORBIDDEN,
        ));
    }
    let (in_the_way, others): (Vec<String>, Vec<String>) = old.iter().cloned().partition(|file| *file == target);

    if !identical {
        let staging = format!("{name}{STAGING}");
        let staged = std::slice::from_ref(&staging);
        node::make_folder(client, server, folder).await;
        let _ = node::delete(client, server, folder, staged).await; // leftover from a download that got cut off

        node::download(client, server, folder, &staging, &download.url).await?;

        let path = format!("{folder}/{staging}");
        let sum = node::checksums(client, server, algorithm, std::slice::from_ref(&path))
            .await
            .ok()
            .and_then(|mut sums| sums.remove(&path));
        if !sum.as_deref().is_some_and(|sum| sum.eq_ignore_ascii_case(wanted)) {
            let _ = node::delete(client, server, folder, staged).await;

            return Err(user_error(
                match resolved.card.source {
                    Source::Spigot => "The file that arrived is not the copy SpigotMC's index described (its checksum differs). It was removed and nothing was changed. Try again in a few minutes.".to_string(), // spigot's index may have swapped the copy for a newer one a sec ago
                    source => format!(
                        "The file that arrived is not the one {} published (its checksum differs). It was removed and nothing was changed.",
                        source.name()
                    ),
                },
                StatusCode::BAD_GATEWAY,
            ));
        }

        let moved = match discard(client, server, folder, &in_the_way, trash).await { // same-name file has to move first, everything else stays until the new one's in place
            Ok(moved) => moved,
            Err(error) => {
                let _ = node::delete(client, server, folder, staged).await;

                return Err(error);
            }
        };
        if !node::rename(client, server, folder, &staging, &target).await.unwrap_or(false) {
            let _ = node::restore(client, server, &moved).await;
            let _ = node::delete(client, server, folder, staged).await;

            return Err(user_error(
                if in_the_way.is_empty() || trash {
                    "The file was downloaded but could not be put into place. Nothing was changed."
                } else {
                    "The file was downloaded but could not be put into place, and the old file is already removed. Install it again."
                },
                StatusCode::EXPECTATION_FAILED,
            ));
        }
    }

    let record = match (&download.check, resolved.card.source) {
        (Check::Sha256(sum), Source::Hangar) => Some((
            name.as_str(),
            Record::Hangar(HangarRecord {
                project: resolved.card.id.clone(),
                version: resolved.version.id.clone(),
                sha256: sum.clone(),
            }),
        )),
        (Check::Sha1(sum), Source::Spigot) => Some((
            name.as_str(),
            Record::Spigot(SpigotRecord {
                project: resolved.card.id.clone(),
                version: resolved.version.id.clone(),
                name: resolved.version.name.clone(),
                sha1: sum.to_ascii_lowercase(),
            }),
        )),
        _ => None,
    };

    if let Err(error) = discard(client, server, folder, &others, trash).await {
        note(client, server, kind, &in_the_way, record).await;
        tracing::warn!(%server, "an older file could not be removed after an update: {error:#}");

        return Err(user_error(
            format!(
                "The new version is installed, but the old file ({}) could not be removed. Remove it before the next start: most servers do not start with two copies.",
                others.join(", ")
            ),
            StatusCode::EXPECTATION_FAILED,
        ));
    }
    note(client, server, kind, &old, record).await;

    Ok(Installed {
        file: target,
        enabled,
        unchanged: identical && old.is_empty(),
        replaced_to_trash: trash && !old.is_empty(),
        replaced: old,
    })
}

pub async fn toggle( // a.jar <-> a.jar.disabled, returns the new name
    state: &State,
    client: &WingsClient,
    server: uuid::Uuid,
    kind: Kind,
    file: &str,
    enable: bool,
) -> Result<String, anyhow::Error> {
    let folder = kind.folder();
    let (base, enabled) =
        jar_file(file).ok_or_else(|| user_error("That is not a mod or plugin file.", StatusCode::BAD_REQUEST))?;
    if enabled == enable {
        return Ok(file.to_string());
    }
    let to = if enable { base.to_string() } else { format!("{base}{DISABLED}") };

    let _lock = lock(state, server).await?;

    let there = present(client, server, folder, &[file.to_string(), to.clone()]).await;
    if !there.iter().any(|name| name == file) {
        return Err(user_error(
            format!("{file} is not in the {folder} folder any more. Reload the page."),
            StatusCode::CONFLICT,
        ));
    }
    if there.contains(&to) {
        return Err(user_error(
            format!(
                "There is already a file named {to} in the {folder} folder: the same {} is there twice. Remove one of the two.",
                kind.one()
            ),
            StatusCode::CONFLICT,
        ));
    }
    if !node::rename(client, server, folder, file, &to).await? {
        return Err(user_error(
            "The file could not be renamed. Reload the page and try again.",
            StatusCode::EXPECTATION_FAILED,
        ));
    }

    Ok(to)
}

#[derive(ToSchema, Serialize, Debug)]
pub struct Removed {
    pub removed: Vec<String>,
    /// In the trash (otherwise they're gone).
    pub to_trash: bool,
}

pub async fn remove( // names were already checked by jar_file
    state: &State,
    client: &WingsClient,
    server: uuid::Uuid,
    kind: Kind,
    files: &[String],
    trash: bool,
) -> Result<Removed, anyhow::Error> {
    let folder = kind.folder();
    let mut wanted: Vec<String> = Vec::new();
    for file in files {
        if jar_file(file).is_none() {
            return Err(user_error(
                format!("\"{file}\" is not a mod or plugin file."),
                StatusCode::BAD_REQUEST,
            ));
        }
        if !wanted.contains(file) {
            wanted.push(file.clone());
        }
    }
    if wanted.is_empty() || wanted.len() > MAX_REMOVED {
        return Err(user_error("Name between 1 and 100 files to remove.", StatusCode::BAD_REQUEST));
    }

    let _lock = lock(state, server).await?;

    let there = present(client, server, folder, &wanted).await;
    if there.is_empty() {
        return Err(user_error(
            format!("That file is not in the {folder} folder any more. Reload the page."),
            StatusCode::CONFLICT,
        ));
    }
    discard(client, server, folder, &there, trash).await?;
    note(client, server, kind, &there, None).await;

    Ok(Removed {
        removed: there,
        to_trash: trash,
    })
}
