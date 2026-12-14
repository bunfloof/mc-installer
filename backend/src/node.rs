// all calls go through the panel's wings client, one server each. ignored files (members who can't see some folders) apply here too

use crate::mcjars::user_error;
use axum::http::StatusCode;
use shared::{State, models::server::Server};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use wings_api::client::{ApiHttpError, WingsClient};

pub async fn client(state: &State, server: &Server) -> Result<WingsClient, anyhow::Error> { // skips whatever this caller isn't allowed to touch
    Ok(server
        .node
        .fetch_cached(&state.database)
        .await?
        .api_client(&state.database)
        .await?
        .ignoring(server.subuser_ignored_files.clone().unwrap_or_default()))
}

fn unreachable(error: ApiHttpError) -> anyhow::Error {
    match error {
        ApiHttpError::Http(status, _) if status.is_client_error() => user_error(
            "The server's node refused the request.",
            StatusCode::EXPECTATION_FAILED,
        ),
        other => {
            tracing::warn!("node request failed: {:?}", anyhow::Error::from(other));
            user_error(
                "The server's node cannot be reached right now. Try again in a moment.",
                StatusCode::BAD_GATEWAY,
            )
        }
    }
}

pub async fn read_file(client: &WingsClient, server: uuid::Uuid, file: &str, limit: u64) -> Option<Vec<u8>> { // None if missing, too big or unreadable
    let reader = client
        .get_servers_server_files_contents(
            server,
            &wings_api::servers_server_files_contents::get::Query {
                file: Some(file.into()),
                max_size: Some(limit),
                ..Default::default()
            },
        )
        .await
        .ok()?;

    let mut content = Vec::new();
    reader.take(limit).read_to_end(&mut content).await.ok()?;

    Some(content)
}

pub async fn read_json<T: serde::de::DeserializeOwned>(
    client: &WingsClient,
    server: uuid::Uuid,
    file: &str,
    limit: u64,
) -> Option<T> {
    serde_json::from_slice(&read_file(client, server, file, limit).await?).ok()
}

pub async fn list_top_level( // at most limit
    client: &WingsClient,
    server: uuid::Uuid,
    limit: u64,
) -> Result<(Vec<wings_api::DirectoryEntry>, u64), anyhow::Error> {
    list(client, server, "/", limit).await
}

pub async fn list( // (entries, total). missing folder = empty
    client: &WingsClient,
    server: uuid::Uuid,
    directory: &str,
    limit: u64,
) -> Result<(Vec<wings_api::DirectoryEntry>, u64), anyhow::Error> {
    let listing = client
        .get_servers_server_files_list(
            server,
            &wings_api::servers_server_files_list::get::Query {
                directory: Some(directory.into()),
                per_page: Some(limit),
                page: Some(1),
                ..Default::default()
            },
        )
        .await;

    match listing {
        Ok(listing) => Ok((listing.entries, listing.total)),
        Err(ApiHttpError::Http(StatusCode::NOT_FOUND | StatusCode::EXPECTATION_FAILED, _)) => Ok((Vec::new(), 0)),
        Err(other) => Err(unreachable(other)),
    }
}

pub async fn stat( // which paths exist, per wings
    client: &WingsClient,
    server: uuid::Uuid,
    paths: Vec<String>,
) -> Vec<wings_api::DirectoryEntry> {
    if paths.is_empty() {
        return Vec::new();
    }

    client
        .post_servers_server_files_stat(
            server,
            &wings_api::servers_server_files_stat::post::RequestBody {
                root: "/".into(),
                files: paths.into_iter().map(Into::into).collect(),
            },
        )
        .await
        .map(|response| response.entries)
        .unwrap_or_default()
}

pub async fn sha256(client: &WingsClient, server: uuid::Uuid, file: &str) -> Option<String> {
    client
        .get_servers_server_files_fingerprints(
            server,
            &wings_api::servers_server_files_fingerprints::get::Query {
                algorithm: Some(wings_api::Algorithm::Sha256),
                files: Some(vec![file.into()]),
                ..Default::default()
            },
        )
        .await
        .ok()?
        .fingerprints
        .into_iter()
        .next()
        .map(|(_, hash)| hash.to_string())
}

pub async fn checksums( // files wings can't read get skipped. done in chunks so hundreds of mods don't turn into one giant url
    client: &WingsClient,
    server: uuid::Uuid,
    algorithm: wings_api::Algorithm,
    files: &[String],
) -> Result<std::collections::HashMap<String, String>, anyhow::Error> {
    let mut found = std::collections::HashMap::with_capacity(files.len());
    let mut portion: Vec<compact_str::CompactString> = Vec::new();
    let mut length = 0;

    for (index, file) in files.iter().enumerate() {
        length += file.len() * 3 + 8; // percent-encoding can triple a name
        portion.push(file.as_str().into());

        if length >= 6000 || portion.len() >= 60 || index + 1 == files.len() {
            let response = client
                .get_servers_server_files_fingerprints(
                    server,
                    &wings_api::servers_server_files_fingerprints::get::Query {
                        algorithm: Some(algorithm),
                        files: Some(std::mem::take(&mut portion)),
                        ..Default::default()
                    },
                )
                .await
                .map_err(unreachable)?;
            found.extend(
                response
                    .fingerprints
                    .into_iter()
                    .map(|(file, sum)| (file.to_string(), sum.to_string())),
            );
            length = 0;
        }
    }

    Ok(found)
}

pub async fn download( // wings writes to a hidden part file first so a broken download leaves nothing
    client: &WingsClient,
    server: uuid::Uuid,
    folder: &str,
    name: &str,
    url: &str,
) -> Result<(), anyhow::Error> {
    let request = wings_api::servers_server_files_pull::post::RequestBody {
        root: folder.into(),
        url: url.into(),
        file_name: Some(name.into()),
        use_header: false,
        foreground: true,
    };

    let pulled = tokio::time::timeout(
        Duration::from_secs(150),
        client.post_servers_server_files_pull(server, &request),
    )
    .await
    .map_err(|_| {
        user_error(
            "The download took too long and was given up. Try again in a moment.",
            StatusCode::GATEWAY_TIMEOUT,
        )
    })?;

    match pulled {
        Ok(_) => Ok(()),
        Err(ApiHttpError::Http(StatusCode::EXPECTATION_FAILED | StatusCode::NOT_FOUND, reason)) => {
            let why = match reason.error.as_str() {
                "remote pulling is disabled" => {
                    "This server's node has downloads from the internet switched off, so nothing can be installed here."
                }
                "too many concurrent pulls" => "The server is busy with other downloads. Try again in a moment.",
                "path not found" | "file not found" | "root is not a directory" | "file is not a file" => {
                    "The folder cannot be written to."
                }
                _ => {
                    tracing::warn!("a node could not download a file: {}", reason.error);
                    "The server's node could not download the file. Try again in a moment."
                }
            };

            Err(user_error(why, StatusCode::EXPECTATION_FAILED))
        }
        Err(other) => Err(unreachable(other)),
    }
}

pub async fn rename( // false = wings left it alone (name taken, file gone, or caller can't touch it)
    client: &WingsClient,
    server: uuid::Uuid,
    folder: &str,
    from: &str,
    to: &str,
) -> Result<bool, anyhow::Error> {
    let response = client
        .put_servers_server_files_rename(
            server,
            &wings_api::servers_server_files_rename::put::RequestBody {
                root: folder.into(),
                files: vec![wings_api::servers_server_files_rename::put::RequestBodyFiles {
                    from: from.into(),
                    to: to.into(),
                }],
            },
        )
        .await
        .map_err(unreachable)?;

    Ok(response.renamed == 1)
}

pub async fn delete( // for good, returns how many are gone
    client: &WingsClient,
    server: uuid::Uuid,
    folder: &str,
    names: &[String],
) -> Result<u64, anyhow::Error> {
    if names.is_empty() {
        return Ok(0);
    }

    client
        .post_servers_server_files_delete(
            server,
            &wings_api::servers_server_files_delete::post::RequestBody {
                root: folder.into(),
                files: names.iter().map(|name| name.as_str().into()).collect(),
            },
        )
        .await
        .map(|response| response.deleted)
        .map_err(unreachable)
}

pub async fn make_folder(client: &WingsClient, server: uuid::Uuid, folder: &str) {
    let _ = client // errors if it already exists, that's fine
        .post_servers_server_files_create_directory(
            server,
            &wings_api::servers_server_files_create_directory::post::RequestBody {
                root: "/".into(),
                name: folder.into(),
            },
        )
        .await;
}

pub async fn write_file( // makes the folder first if needed
    client: &WingsClient,
    server: uuid::Uuid,
    folder: &str,
    name: &str,
    content: Vec<u8>,
) -> Result<(), anyhow::Error> {
    make_folder(client, server, folder).await;

    client
        .post_servers_server_files_write(
            server,
            wings_api::client::AsyncRequestReader::new(std::io::Cursor::new(content)),
            &wings_api::servers_server_files_write::post::Query {
                file: Some(format!("{folder}/{name}").into()),
                ..Default::default()
            },
        )
        .await
        .map(|_| ())
        .map_err(unreachable)
}

pub async fn is_offline(client: &WingsClient, server: uuid::Uuid) -> Result<bool, anyhow::Error> {
    let details = client.get_servers_server(server).await.map_err(unreachable)?;

    Ok(matches!(details.state, wings_api::ServerState::Offline))
}

async fn power(client: &WingsClient, server: uuid::Uuid, action: wings_api::ServerPowerAction) -> Result<(), anyhow::Error> {
    client
        .post_servers_server_power(
            server,
            &wings_api::servers_server_power::post::RequestBody {
                action,
                wait_seconds: None,
            },
        )
        .await
        .map(|_| ())
        .map_err(unreachable)
}

pub async fn start(client: &WingsClient, server: uuid::Uuid) -> Result<(), anyhow::Error> {
    power(client, server, wings_api::ServerPowerAction::Start).await
}

async fn wait_offline(client: &WingsClient, server: uuid::Uuid, seconds: u64) -> Result<bool, anyhow::Error> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);

    loop {
        if is_offline(client, server).await? {
            return Ok(true);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(750)).await;
    }
}

pub async fn ensure_stopped(client: &WingsClient, server: uuid::Uuid) -> Result<(), anyhow::Error> { // stop nicely, wait, kill it if it's still up (same patience wings has before an install). files only move after this so a running server can't write a half saved world into a folder we just cleared
    if is_offline(client, server).await? {
        return Ok(());
    }

    power(client, server, wings_api::ServerPowerAction::Stop).await?;
    if wait_offline(client, server, 30).await? {
        return Ok(());
    }

    power(client, server, wings_api::ServerPowerAction::Kill).await?;
    if wait_offline(client, server, 15).await? {
        return Ok(());
    }

    Err(user_error(
        "The server did not stop. Stop it from the console, then try again.",
        StatusCode::CONFLICT,
    ))
}

pub struct Trashed {
    pub entries: Vec<wings_api::TrashEntry>,
    pub skipped: Vec<String>, // wings won't move these (on a mount, not in the server folder)
}

pub async fn trash(client: &WingsClient, server: uuid::Uuid, paths: &[String]) -> Result<Trashed, anyhow::Error> { // wings moves them one by one and leaves the already moved ones in the trash if one fails. we put those back so a refused removal leaves the server as it was
    match try_trash(client, server, paths).await {
        Ok(trashed) => Ok(trashed),
        Err(TrashError::Refused { reason, moved, back }) => {
            let why = match reason.as_str() {
                "trash is disabled for this server" => "The server's node has the trash switched off for this server.",
                "path is a mount point or virtual directory" => {
                    "One of the ticked items is a mount or the backups folder, which an install cannot remove."
                }
                "a directory contains files you cannot access, so it was left in place" => {
                    "One of the ticked folders holds files you are not allowed to see, so you cannot remove it."
                }
                _ => "Some of the ticked files could not be moved to the trash.",
            };
            let state = if moved == back {
                "Nothing was installed and nothing was changed.".to_string()
            } else {
                format!(
                    "Nothing was installed. {} of the ticked items had already been moved and could not be put back: \
                     they are in the server's trash.",
                    moved - back
                )
            };

            Err(user_error(format!("{why} {state}"), StatusCode::EXPECTATION_FAILED))
        }
        Err(TrashError::Other(other)) => Err(other),
    }
}

pub async fn trash_files(client: &WingsClient, server: uuid::Uuid, paths: &[String]) -> Result<Trashed, anyhow::Error> { // same thing worded for the mods/plugins pages
    match try_trash(client, server, paths).await {
        Ok(trashed) => Ok(trashed),
        Err(TrashError::Refused { reason, moved, back }) => {
            let why = match reason.as_str() {
                "trash is disabled for this server" => "The server's node has the trash switched off for this server.",
                "path is a mount point or virtual directory" => {
                    "The file is on a mount, which the server's trash does not cover."
                }
                _ => "The file could not be moved to the server's trash.",
            };
            let state = if moved == back {
                "Nothing was changed.".to_string()
            } else {
                format!("{} files had already been moved: they are in the server's trash.", moved - back)
            };

            Err(user_error(format!("{why} {state}"), StatusCode::EXPECTATION_FAILED))
        }
        Err(TrashError::Other(other)) => Err(other),
    }
}

enum TrashError {
    Refused { reason: String, moved: usize, back: usize }, // wings said no, whatever it already moved got put back as far as possible
    Other(anyhow::Error),
}

async fn try_trash(client: &WingsClient, server: uuid::Uuid, paths: &[String]) -> Result<Trashed, TrashError> {
    let since = chrono::Utc::now() - chrono::Duration::seconds(120); // some slack for clock drift between panel and node

    let response = client
        .post_servers_server_files_trash(
            server,
            &wings_api::servers_server_files_trash::post::RequestBody {
                root: "/".into(),
                files: paths.iter().map(|path| path.as_str().into()).collect(),
            },
        )
        .await;

    match response {
        Ok(response) => Ok(Trashed {
            entries: response.entries,
            skipped: response.skipped.into_iter().map(|path| path.to_string()).collect(),
        }),
        Err(ApiHttpError::Http(StatusCode::EXPECTATION_FAILED, reason)) => {
            let (moved, back) = undo_partial_trash(client, server, paths, since).await;

            Err(TrashError::Refused {
                reason: reason.error.to_string(),
                moved,
                back,
            })
        }
        Err(other) => Err(TrashError::Other(unreachable(other))),
    }
}

async fn undo_partial_trash( // returns (moved, back)
    client: &WingsClient,
    server: uuid::Uuid,
    paths: &[String],
    since: chrono::DateTime<chrono::Utc>,
) -> (usize, usize) {
    let listing = client
        .get_servers_server_files_trash(
            server,
            &wings_api::servers_server_files_trash::get::Query {
                per_page: Some(1000),
                page: Some(1),
                ..Default::default()
            },
        )
        .await;
    let Ok(listing) = listing else {
        return (0, 0);
    };

    let ours: Vec<uuid::Uuid> = listing // only entries from this exact request: same paths, moved since it started
        .entries
        .iter()
        .filter(|entry| entry.deleted.with_timezone(&chrono::Utc) >= since)
        .filter(|entry| {
            let path = entry.path.trim_start_matches('/');
            paths.iter().any(|wanted| wanted == path)
        })
        .map(|entry| entry.uuid)
        .collect();

    let back = restore(client, server, &ours).await.unwrap_or(0);

    (ours.len(), back)
}

pub async fn restore(client: &WingsClient, server: uuid::Uuid, entries: &[uuid::Uuid]) -> Result<usize, anyhow::Error> { // never overwrites anything, returns how many came back
    if entries.is_empty() {
        return Ok(0);
    }

    let response = client
        .post_servers_server_files_trash_restore(
            server,
            &wings_api::servers_server_files_trash_restore::post::RequestBody {
                entries: entries
                    .iter()
                    .map(|uuid| wings_api::servers_server_files_trash_restore::post::RequestBodyEntries {
                        uuid: *uuid,
                        path: None,
                    })
                    .collect(),
                overwrite: false,
            },
        )
        .await
        .map_err(unreachable)?;

    Ok(response.restored.len())
}
