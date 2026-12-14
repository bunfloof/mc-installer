//! The one thing an install script may ask the panel: what CurseForge says about files.
//!
//! CurseForge only answers with the panel's API key, and the key must not leave the
//! panel. So a script that installs a CurseForge pack gets a ticket instead: a long random
//! text made for that one install, with which it may ask this module two kinds of
//! question, a limited number of times, until the install ends. The answers hold nothing
//! that is not public on CurseForge's site.
//!
//! The ticket travels in the script's plan, which the node keeps out of the server's own
//! files. Should one leak all the same, what it gives away is a few lookups of public
//! data, for a few hours.

use super::{curseforge, short};
use crate::{mcjars::user_error, settings::McSettings};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::State;
use std::collections::{HashMap, HashSet};

const TICKET_TTL: u64 = 6 * 60 * 60; // longer than any install runs
pub const QUESTIONS_PER_TICKET: u64 = 40; // a 4000 file pack takes ~10, the mod check 1
pub const FILES_PER_QUESTION: usize = 400;
pub const FINGERPRINTS_PER_QUESTION: usize = 100;

#[derive(Serialize, Deserialize)]
struct Ticket {
    server: uuid::Uuid,
}

fn key(ticket: &str) -> String {
    format!("minecraft_installer::ticket::{ticket}")
}

pub fn looks_like_ticket(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub async fn issue(state: &State, server: uuid::Uuid) -> Result<String, anyhow::Error> {
    let ticket = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()); // two v4 uuids = 244 random bits
    state.cache.set(&key(&ticket), TICKET_TTL, &Ticket { server }).await?;

    Ok(ticket)
}

pub async fn revoke(state: &State, ticket: &str) {
    if looks_like_ticket(ticket) {
        let _ = state.cache.invalidate(&key(ticket)).await;
    }
}

pub async fn server_of(state: &State, ticket: &str) -> Option<uuid::Uuid> { // None once it expires
    if !looks_like_ticket(ticket) {
        return None;
    }

    state
        .cache
        .get::<Ticket>(&key(ticket))
        .await
        .ok()
        .flatten()
        .map(|ticket| ticket.server)
}

#[derive(Serialize)]
pub struct FileFacts { // what the script gets back per file
    project: u64,
    file: u64,
    name: String,
    url: Option<String>, // None = author doesn't allow 3rd party downloads
    sha1: Option<String>,
    size: Option<u64>,
    kind: &'static str, // mod, datapack, resourcepack, shader, world or other
    sides: &'static str, // from cf's labels: client, server, both or unknown
    slug: Option<String>,
    title: Option<String>,
    page: Option<String>, // for when the customer has to grab it by hand
    needs: Vec<u64>, // project ids it depends on
    #[serde(skip_serializing_if = "Option::is_none")]
    fingerprint: Option<u64>,
}

fn kind_of(class: Option<u64>) -> &'static str {
    match class {
        Some(6) => "mod",
        Some(12) => "resourcepack",
        Some(6552) => "shader",
        Some(6945) => "datapack",
        Some(17) => "world",
        _ => "other",
    }
}

fn sides_of(labels: &[String]) -> &'static str {
    let client = labels.iter().any(|label| label == "Client");
    let server = labels.iter().any(|label| label == "Server");

    match (client, server) {
        (true, true) => "both",
        (true, false) => "client",
        (false, true) => "server",
        (false, false) => "unknown",
    }
}

fn facts(file: &curseforge::RawFile, project: Option<&curseforge::RawMod>, with_print: bool) -> FileFacts {
    let site = project
        .and_then(|project| project.links.as_ref())
        .and_then(|links| links.website_url.as_deref())
        .and_then(super::https)
        .filter(|url| url.starts_with("https://www.curseforge.com/"));

    FileFacts {
        project: file.mod_id,
        file: file.id,
        name: short(&file.file_name, 200),
        url: file.download(),
        sha1: file.sha1(),
        size: Some(file.file_length).filter(|size| *size > 0),
        kind: kind_of(project.and_then(|project| project.class_id)),
        sides: sides_of(&file.game_versions),
        slug: project.map(|project| short(&project.slug, 80)).filter(|slug| !slug.is_empty()),
        title: project.map(|project| short(&project.name, 120)).filter(|name| !name.is_empty()),
        page: site.map(|site| format!("{}/files/{}", site.trim_end_matches('/'), file.id)),
        needs: file
            .dependencies
            .iter()
            .filter(|dependency| dependency.relation_type == 3 && dependency.mod_id > 0)
            .map(|dependency| dependency.mod_id)
            .take(100)
            .collect(),
        fingerprint: with_print.then_some(file.file_fingerprint).flatten(),
    }
}

async fn projects_of(
    settings: &McSettings,
    files: &[curseforge::RawFile],
) -> Result<HashMap<u64, curseforge::RawMod>, anyhow::Error> {
    let ids: Vec<u64> = files
        .iter()
        .map(|file| file.mod_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    Ok(curseforge::projects(settings, &ids)
        .await?
        .into_iter()
        .map(|project| (project.id, project))
        .collect())
}

pub async fn files(settings: &McSettings, wanted: &[[u64; 2]]) -> Result<serde_json::Value, anyhow::Error> { // each file named by [project, file]
    if wanted.len() > FILES_PER_QUESTION {
        return Err(user_error("Too many files in one question.", StatusCode::BAD_REQUEST));
    }

    let ids: Vec<u64> = wanted.iter().map(|pair| pair[1]).filter(|id| *id > 0).collect();
    let found = curseforge::files(settings, &ids).await?;
    let projects = projects_of(settings, &found).await?;

    let asked: HashSet<(u64, u64)> = wanted.iter().map(|pair| (pair[0], pair[1])).collect(); // a file only counts under the project the pack lists it with
    let mut known = HashSet::new();
    let mut answer = Vec::with_capacity(found.len());
    for file in &found {
        if asked.contains(&(file.mod_id, file.id)) && known.insert(file.id) {
            answer.push(facts(file, projects.get(&file.mod_id), false));
        }
    }
    let missing: Vec<[u64; 2]> = wanted.iter().filter(|pair| !known.contains(&pair[1])).copied().collect();

    Ok(serde_json::json!({ "files": answer, "missing": missing }))
}

pub async fn fingerprints(settings: &McSettings, prints: &[u64]) -> Result<serde_json::Value, anyhow::Error> {
    if prints.len() > FINGERPRINTS_PER_QUESTION {
        return Err(user_error("Too many fingerprints in one question.", StatusCode::BAD_REQUEST));
    }

    let asked: HashSet<u64> = prints.iter().copied().collect();
    let found: Vec<curseforge::RawFile> = curseforge::fingerprints(settings, prints)
        .await?
        .into_iter()
        .filter(|file| file.file_fingerprint.is_some_and(|print| asked.contains(&print)))
        .collect();
    let projects = projects_of(settings, &found).await?;

    Ok(serde_json::json!({
        "files": found.iter().map(|file| facts(file, projects.get(&file.mod_id), true)).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickets() {
        assert!(looks_like_ticket(&"a1".repeat(32)));
        assert!(!looks_like_ticket("a1"));
        assert!(!looks_like_ticket(&"g1".repeat(32)));
        assert!(!looks_like_ticket(&format!("{}/../x", "a".repeat(58))));
    }

    #[test]
    fn labels() {
        assert_eq!(sides_of(&["1.20.1".into(), "Forge".into(), "Client".into()]), "client");
        assert_eq!(sides_of(&["Client".into(), "Server".into()]), "both");
        assert_eq!(sides_of(&["Server".into()]), "server");
        assert_eq!(sides_of(&["1.20.1".into()]), "unknown");
        assert_eq!(kind_of(Some(6)), "mod");
        assert_eq!(kind_of(Some(4471)), "other");
        assert_eq!(kind_of(None), "other");
    }
}
