//! Carries out an install, the same way for server software and for modpacks.
//!
//! The order matters, and is what keeps a server from ending up half empty:
//!
//! 1. The files the customer confirmed for removal are moved to the server's own trash by
//!    the node, after the server has stopped. They keep their place there: "Restore" in
//!    the panel's trash puts them back exactly where they were.
//! 2. The install script runs on the node through the panel's normal install flow (the
//!    server shows as installing, with the progress bar and Cancel the customer knows).
//!    It downloads and prepares everything in a work folder first.
//! 3. Only when all of that is ready does the script put the new files in place.
//!
//! If the install fails or is cancelled before step 3, the panel puts the trashed files
//! back by itself, so the server is as it was. If a server has its trash switched off,
//! step 1 is skipped and the script deletes the confirmed files at the start of step 3.

use crate::{
    mcjars::user_error,
    node,
    settings::McSettings,
    startup::{Standard, StartPlan},
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::{
    State,
    models::{
        UpdatableModel,
        server::{Server, ServerActivityLogger, ServerInstallOptions, UpdateServerOptions},
    },
};
use utoipa::ToSchema;

pub const STATE_FILE: &str = ".mcinstaller/state.json"; // script's record + report live here
pub const REPORT_FILE: &str = ".mcinstaller/last-install.json";

const PENDING_TTL: u64 = 6 * 60 * 60; // how long we remember an install we started, to clean up when it ends
const OUTCOME_TTL: u64 = 7 * 24 * 60 * 60;

pub struct Request {
    pub title: String, // what the customer sees
    pub source: serde_json::Value, // plan's source part (see SOURCES in the script)
    pub origin: serde_json::Value, // kept in the server's record so the pages can show it later
    pub remove: Vec<String>, // confirmed removals, already cleaned by files::clean_removals
    pub accept_eula: bool,
    pub start_on_completion: bool,
    pub docker_image: Option<String>, // switch to this image first, already checked against the egg
    pub auto_image: bool, // packs where java's only known once the script opens them: switch to the matching image after. route already checked the caller can change the image
    pub start: StartPlan,
    pub start_reset: Option<Standard>, // start cmd is one we can't serve: once the install goes through, switch to this standard egg cmd (start = its plan). route already checked the caller can change the start cmd
    pub pack: Option<PackRequest>, // modpack installs only
}

pub struct PackRequest {
    pub slug: Option<String>, // pack slug, for the per-pack needed mods lists
}

#[derive(ToSchema, Serialize)]
pub struct Started {
    /// Identifies this install in the server's report file.
    pub plan: String,
    /// Files and folders that went to the trash.
    pub trashed: usize,
    /// Confirmed files get deleted for good (trash is off).
    pub permanent: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Pending { // what we remember while an install runs
    plan: String,
    title: String,
    trashed: Vec<uuid::Uuid>,
    user: uuid::Uuid,
    impersonator: Option<uuid::Uuid>,
    api_key: Option<uuid::Uuid>,
    user_admin: bool,
    user_owner: bool,
    user_subuser: bool,
    ip: String,
    #[serde(default)]
    ticket: Option<String>, // the script's cf ticket, revoked when it ends
    #[serde(default)]
    auto_image: bool, // switch to the image with the java the pack needs
    #[serde(default)]
    start_after: bool, // start the server once that's done (wings was told not to)
    #[serde(default)]
    start_reset: Option<Standard>, // switch to this standard start cmd once the install goes through
}

#[derive(Deserialize)]
struct StateFile { // the two fields of the script's record that match_image looks at
    #[serde(default)]
    installed: Option<StateInstalled>,
}

#[derive(Deserialize)]
struct StateInstalled {
    #[serde(default)]
    plan: Option<String>,
    #[serde(default)]
    java: Option<u32>,
}

/// How the last install from here ended, for the pages.
#[derive(ToSchema, Serialize, Deserialize, Clone)]
pub struct Outcome {
    pub plan: String,
    pub title: String,
    pub successful: bool,
    /// Files we trashed for this install and put back after it failed.
    pub restored: usize,
    /// Files that went to the trash and are still there.
    pub in_trash: usize,
    pub at: chrono::DateTime<chrono::Utc>,
}

/// The script's own report. It's in the server folder so the customer can write anything in it, nothing here is trusted except how far a failed install got.
#[derive(ToSchema, Serialize, Deserialize, Clone, Default)]
pub struct Report {
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub ok: Option<bool>,
    /// Why the install didn't go through, in the script's words.
    #[serde(default)]
    pub failure: Option<String>,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
    /// Pack mods that got set aside as client-only, or kept despite doubts.
    #[serde(default)]
    #[schema(inline)]
    pub client_mods: Vec<ClientMod>,
    /// Pack files that couldn't be fetched and need adding by hand.
    #[serde(default)]
    #[schema(inline)]
    pub missing: Vec<MissingFile>,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Default)]
pub struct ClientMod {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub name: String,
    /// `parked` (moved to client-only-mods) or `kept`.
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub why: String,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Default)]
pub struct MissingFile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub why: String,
    /// Where the customer can get it. Only ever a CurseForge page.
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub required: Option<bool>,
}

impl Report {
    pub fn bounded(mut self) -> Self { // cuts it down to what a page may show: short, printable, bounded
        fn line(text: String) -> String {
            text.chars().filter(|c| !c.is_control()).take(400).collect()
        }

        self.plan = self.plan.map(line);
        self.failure = self.failure.map(line);
        self.title = self.title.map(line);
        self.phase = self.phase.map(line);
        self.at = self.at.map(line);
        self.warnings = self.warnings.into_iter().take(50).map(line).collect();
        self.notes = self.notes.into_iter().take(50).map(line).collect();
        self.client_mods = self
            .client_mods
            .into_iter()
            .take(400)
            .map(|item| ClientMod {
                file: line(item.file),
                name: line(item.name),
                action: if item.action == "parked" { "parked".into() } else { "kept".into() },
                why: line(item.why),
            })
            .collect();
        self.missing = self
            .missing
            .into_iter()
            .take(200)
            .map(|item| MissingFile {
                name: line(item.name),
                folder: item.folder.map(line),
                why: line(item.why),
                page: item // customer can write any link into the file, only cf's own pages get passed on
                    .page
                    .map(line)
                    .filter(|page| page.starts_with("https://www.curseforge.com/") && page.len() <= 300),
                required: item.required,
            })
            .collect();

        self
    }
}

fn pending_key(server: uuid::Uuid) -> String {
    format!("minecraft_installer::pending::{server}")
}

fn outcome_key(server: uuid::Uuid) -> String {
    format!("minecraft_installer::outcome::{server}")
}

pub async fn last_outcome(state: &State, server: uuid::Uuid) -> Option<Outcome> {
    state.cache.get(&outcome_key(server)).await.ok().flatten()
}

pub async fn trash_retention(state: &State, server: &Server) -> Result<Option<u64>, anyhow::Error> { // None = no trash
    Ok(server.effective_trash(&*state.settings.get().await?).retention)
}

pub async fn trash_enabled(state: &State, server: &Server) -> Result<bool, anyhow::Error> {
    Ok(trash_retention(state, server).await?.is_some())
}

pub async fn run(
    state: State,
    server: Server,
    logger: ServerActivityLogger,
    settings: McSettings,
    request: Request,
) -> Result<Started, anyhow::Error> {
    let _lock = state // one install at a time per server, from the very first step
        .cache
        .lock(format!("minecraft_installer::install::{}", server.uuid), Some(180), Some(250))
        .await
        .map_err(|_| user_error("Another install is being started for this server.", StatusCode::CONFLICT))?;

    if server.status.is_some() {
        return Err(user_error(
            "The server is busy (installing or restoring a backup). Try again when it has finished.",
            StatusCode::CONFLICT,
        ));
    }
    if server.suspended {
        return Err(user_error("The server is suspended.", StatusCode::CONFLICT));
    }

    let client = node::client(&state, &server).await?;
    let plan_id = crate::script::new_plan_id();
    let use_trash = trash_enabled(&state, &server).await?;

    let mut trashed = Vec::new();
    let mut delete_in_script = Vec::new();
    if !request.remove.is_empty() {
        if use_trash {
            node::ensure_stopped(&client, server.uuid).await?;

            let moved = node::trash(&client, server.uuid, &request.remove).await?;
            trashed = moved.entries.iter().map(|entry| entry.uuid).collect();

            if !moved.skipped.is_empty() {
                let _ = node::restore(&client, server.uuid, &trashed).await; // something on the list is on a mount the trash can't take, undo and bail
                return Err(user_error(
                    format!(
                        "These cannot be removed by an install because they are not in the server's own folder: {}. \
                         Nothing was changed.",
                        moved.skipped.join(", ")
                    ),
                    StatusCode::EXPECTATION_FAILED,
                ));
            }
        } else if settings.allow_permanent_delete {
            delete_in_script = request.remove.clone();
        } else {
            return Err(user_error(
                "This server has no trash, and removing files for good during an install is switched off. \
                 Untick everything under \"Remove\" or delete the files in the file manager first.",
                StatusCode::FORBIDDEN,
            ));
        }
    }

    let mut ticket = None; // cf packs can ask the panel what cf says about files (key stays here). the script gets our address + a ticket for this one install
    let mut panel = serde_json::Value::Null;
    if let Some(pack) = &request.pack {
        panel = serde_json::json!({
            "mod_check": settings.mod_check_plan(),
            "pack_slug": pack.slug,
        });

        if !settings.curseforge_key.is_empty() {
            let base = if settings.panel_url.is_empty() {
                state.settings.get().await?.app.url.trim_end_matches('/').to_string()
            } else {
                settings.panel_url.to_string()
            };
            let issued = crate::packs::resolve::issue(&state, server.uuid).await?;

            panel["url"] = format!("{base}{}", crate::LOOKUP_PATH).into();
            panel["ticket"] = issued.clone().into();
            ticket = Some(issued);
        }
    }

    let mut origin = request.origin.clone(); // old start cmd goes in the server's record so it can be looked up later
    if request.start_reset.is_some()
        && let Some(origin) = origin.as_object_mut()
    {
        origin.insert("start_before".into(), server.startup.as_str().into());
    }

    let plan = serde_json::json!({
        "version": 1,
        "id": plan_id,
        "title": request.title,
        "source": request.source,
        "origin": origin,
        "remove": delete_in_script,
        "trashed": trashed,
        "start": request.start.to_plan(),
        "eula": request.accept_eula,
        "user_agent": settings.user_agent(),
        "panel": panel,
    });
    let script = crate::script::installation_script(&settings.installer_image, &plan);

    let auto_image = request.auto_image && request.docker_image.is_none(); // wings never starts the server, we do, once the report says the install actually went through (and the image is set if it gets picked after)
    let start_after = request.start_on_completion;

    let pending = Pending {
        plan: plan_id.clone(),
        title: request.title.clone(),
        trashed: trashed.clone(),
        user: logger.user_uuid,
        impersonator: logger.impersonator_uuid,
        api_key: logger.api_key_uuid,
        user_admin: logger.user_admin,
        user_owner: logger.user_owner,
        user_subuser: logger.user_subuser,
        ip: logger.ip.to_string(),
        ticket: ticket.clone(),
        auto_image,
        start_after,
        start_reset: request.start_reset.clone(),
    };
    state.cache.set(&pending_key(server.uuid), PENDING_TTL, &pending).await?;
    let _ = state.cache.invalidate(&outcome_key(server.uuid)).await;

    let started = async {
        if let Some(image) = &request.docker_image {
            let mut server = server.clone();
            server
                .update(
                    &state,
                    UpdateServerOptions {
                        image: Some(image.as_str().into()),
                        ..Default::default()
                    },
                )
                .await?;
        }

        server
            .install_with_options(
                &state,
                ServerInstallOptions {
                    truncate_directory: false,
                    installation_script: Some(script),
                    start_on_completion: false,
                },
            )
            .await
    }
    .await;

    if let Err(error) = started {
        let _ = state.cache.invalidate(&pending_key(server.uuid)).await; // install never started, the server has to be exactly as it was
        if let Some(ticket) = &ticket {
            crate::packs::resolve::revoke(&state, ticket).await;
        }
        if !trashed.is_empty() {
            let _ = node::restore(&client, server.uuid, &trashed).await;
        }
        return Err(error);
    }

    logger
        .log(
            "server:minecraft.install",
            serde_json::json!({
                "title": request.title,
                "kind": request.source.get("kind"),
                "origin": request.origin,
                "removed": request.remove,
                "removed_to_trash": use_trash,
                "docker_image": request.docker_image,
                "docker_image_after": auto_image,
                "start_command_after": request.start_reset.as_ref().map(|standard| &standard.command),
                "start_on_completion": request.start_on_completion,
            }),
        )
        .await;

    Ok(Started {
        plan: plan_id,
        trashed: trashed.len(),
        permanent: !use_trash && !request.remove.is_empty(),
    })
}

pub async fn on_install_completed(state: State, server: &Server, successful: bool) -> Result<(), anyhow::Error> { // fires for every install, only acts on ones we started
    let key = pending_key(server.uuid);
    let Some(pending) = state.cache.get::<Pending>(&key).await? else {
        return Ok(());
    };
    state.cache.invalidate(&key).await?;
    if let Some(ticket) = &pending.ticket {
        crate::packs::resolve::revoke(&state, ticket).await;
    }

    let client = server
        .node
        .fetch_cached(&state.database)
        .await?
        .api_client(&state.database)
        .await?;

    let report: Option<Report> = node::read_json(&client, server.uuid, REPORT_FILE, 1024 * 1024).await; // wings only tells us if the script errored. a script that stops before touching anything exits clean on purpose and says so in its report, only this install's report counts
    let report = report.filter(|report| report.plan.as_deref() == Some(pending.plan.as_str()));
    let successful = successful && report.as_ref().is_none_or(|report| report.ok != Some(false));

    let mut outcome = Outcome {
        plan: pending.plan.clone(),
        title: pending.title.clone(),
        successful,
        restored: 0,
        in_trash: pending.trashed.len(),
        at: chrono::Utc::now(),
    };

    if !successful {
        let untouched = report // still preparing (or never ran) = files are back to normal once the trash is restored. past that it's old + new mixed and dumping old files on top makes it worse, so they stay in the trash
            .as_ref()
            .is_none_or(|report| report.phase.as_deref() == Some("preparing"));

        if untouched {
            if !pending.trashed.is_empty() { // caller's restrictions don't apply here, these are entries we moved ourselves for this install and they go back where they were
                match node::restore(&client, server.uuid, &pending.trashed).await {
                    Ok(restored) => {
                        outcome.restored = restored;
                        outcome.in_trash = pending.trashed.len().saturating_sub(restored);
                    }
                    Err(error) => {
                        tracing::warn!(server = %server.uuid, "could not put trashed files back after a failed install: {error:?}");
                    }
                }
            }

            if let Ok(ip) = pending.ip.parse() {
                ServerActivityLogger {
                    state: state.clone(),
                    server_uuid: server.uuid,
                    user_uuid: pending.user,
                    impersonator_uuid: pending.impersonator,
                    user_admin: pending.user_admin,
                    user_owner: pending.user_owner,
                    user_subuser: pending.user_subuser,
                    api_key_uuid: pending.api_key,
                    ip,
                }
                .log(
                    "server:minecraft.install-undone",
                    serde_json::json!({
                        "title": pending.title,
                        "reason": report.as_ref().and_then(|report| report.failure.clone()),
                        "restored_from_trash": outcome.restored,
                        "left_in_trash": outcome.in_trash,
                    }),
                )
                .await;
            }
        }
    }

    let mut server = server.clone(); // files are laid out for the standard cmd now, switch before anyone hears the install ended. failed installs keep the old cmd
    if successful
        && let Some(standard) = &pending.start_reset
        && let Err(error) = reset_start_command(&state, &mut server, &pending, standard).await
    {
        tracing::warn!(server = %server.uuid, "could not put the server on its standard start command after an install: {error:?}");
    }

    state.cache.set(&outcome_key(server.uuid), OUTCOME_TTL, &outcome).await?;

    if successful && (pending.auto_image || pending.start_after) {
        let state = state.clone(); // not awaited, wings may need a sec before it takes a start and whoever announced the install end shouldn't wait on that
        tokio::spawn(async move {
            if let Err(error) = after_install(&state, &server, &pending).await {
                tracing::warn!(server = %server.uuid, "could not set the image or start the server after an install: {error:?}");
            }
        });
    }

    Ok(())
}

async fn reset_start_command( // switches to one of the egg's own start cmds (anyone with startup.command can do that anyway) and logs the old one to the server's activity
    state: &State,
    server: &mut Server,
    pending: &Pending,
    standard: &Standard,
) -> Result<(), anyhow::Error> {
    if !server // only ever a cmd the egg offers right now
        .egg
        .startup_commands
        .values()
        .any(|command| *command == standard.command.as_str())
    {
        return Err(anyhow::anyhow!("the server type no longer offers that start command"));
    }

    let before = server.startup.to_string();
    if before == standard.command {
        return Ok(());
    }

    server
        .update(
            state,
            UpdateServerOptions {
                startup: Some(standard.command.as_str().into()),
                ..Default::default()
            },
        )
        .await?;

    if let Ok(ip) = pending.ip.parse() {
        ServerActivityLogger {
            state: state.clone(),
            server_uuid: server.uuid,
            user_uuid: pending.user,
            impersonator_uuid: pending.impersonator,
            user_admin: pending.user_admin,
            user_owner: pending.user_owner,
            user_subuser: pending.user_subuser,
            api_key_uuid: pending.api_key,
            ip,
        }
        .log(
            "server:minecraft.install-startup",
            serde_json::json!({
                "title": pending.title,
                "command_before": before,
                "command": standard.command,
                "name": standard.name,
            }),
        )
        .await;
    }

    server.clone().batch_sync(state).await; // push the new cmd to wings now instead of on its next sync

    Ok(())
}

async fn after_install(state: &State, server: &Server, pending: &Pending) -> Result<(), anyhow::Error> { // for packs with unknown java, switch to the image the script says it needs, then start if asked. the record is customer editable but all it can do is pick one of the egg's own images
    let client = server
        .node
        .fetch_cached(&state.database)
        .await?
        .api_client(&state.database)
        .await?;

    let needed = if pending.auto_image {
        node::read_json::<StateFile>(&client, server.uuid, STATE_FILE, 256 * 1024)
            .await
            .and_then(|file| file.installed)
            .filter(|installed| installed.plan.as_deref() == Some(pending.plan.as_str()))
            .and_then(|installed| installed.java)
            .filter(|java| (7..=99).contains(java))
    } else {
        None
    };

    if let Some(needed) = needed {
        let options = crate::java::images_of(&server.egg.docker_images);
        let own_image = server.egg.docker_images.values().any(|image| *image == server.image);
        let may_change = own_image || state.settings.get().await?.server.allow_overwriting_custom_docker_image;

        if let Some(option) = crate::java::best_image(&options, needed)
            && option.image != server.image.as_str()
            && may_change
        {
            let mut changed = server.clone();
            changed
                .update(
                    state,
                    UpdateServerOptions {
                        image: Some(option.image.as_str().into()),
                        ..Default::default()
                    },
                )
                .await?;

            if let Ok(ip) = pending.ip.parse() {
                ServerActivityLogger {
                    state: state.clone(),
                    server_uuid: server.uuid,
                    user_uuid: pending.user,
                    impersonator_uuid: pending.impersonator,
                    user_admin: pending.user_admin,
                    user_owner: pending.user_owner,
                    user_subuser: pending.user_subuser,
                    api_key_uuid: pending.api_key,
                    ip,
                }
                .log(
                    "server:minecraft.install-image",
                    serde_json::json!({
                        "title": pending.title,
                        "java": needed,
                        "docker_image": option.image,
                    }),
                )
                .await;
            }
        }
    }

    if pending.start_after {
        let mut last = None; // wings literally just finished, give it a few tries
        for attempt in 0..5 {
            if attempt > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
            match node::start(&client, server.uuid).await {
                Ok(()) => return Ok(()),
                Err(error) => last = Some(error),
            }
        }
        if let Some(error) = last {
            return Err(error);
        }
    }

    Ok(())
}
