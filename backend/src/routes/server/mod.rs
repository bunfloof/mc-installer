// panel already checked login + server access. every route checks our own perm too and changes also need the matching core perms, ours never replaces the panel's

use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod content;
mod files;
mod packs;
mod software;

pub const READ: &str = "minecraft.read";
pub const INSTALL: &str = "minecraft.install";
pub const MODS: &str = "minecraft.mods"; // add/update/disable/remove single mods and plugins

pub async fn limit( // per server rate limit. generous for browsing (and it's cached anyway), it's just so a script can't hammer mcjars or a node through the panel
    state: &State,
    what: &str,
    server: uuid::Uuid,
    per_minute: u64,
) -> Result<(), shared::response::ApiResponse> {
    state
        .cache
        .ratelimit(format!("minecraft_installer/{what}"), per_minute, 60, server.to_string())
        .await
}

mod get {
    use super::{INSTALL, READ};
    use crate::{
        install::{Outcome, Report},
        java::ImageOption,
        mcjars::Identified,
        server_info::{self, Installed},
        startup::{StartPlan, StartProblem},
    };
    use serde::Serialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    struct StartReset {
        /// Current start command.
        current: String,
        /// Name of the standard command in the egg, and the command itself.
        name: String,
        command: String,
        /// Whether the caller can change the start command, which this kind of install does.
        allowed: bool,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        versions_enabled: bool,
        modpacks_enabled: bool,
        mods_enabled: bool,
        plugins_enabled: bool,
        /// Packs from a file, link or profile code can be installed.
        own_packs_enabled: bool,

        /// Installing or restoring a backup right now.
        busy: bool,
        /// How the start command starts Java, if we can serve it.
        #[schema(inline)]
        start: Option<StartPlan>,
        /// Otherwise why not.
        #[schema(inline)]
        start_problem: Option<StartProblem>,
        /// Set when the start command is custom and one we can't serve. An install resets it to this standard one.
        #[schema(inline)]
        start_reset: Option<StartReset>,

        /// What was last installed from here.
        #[schema(inline)]
        installed: Option<Installed>,
        /// For servers we never installed anything on: what the jar is.
        #[schema(inline)]
        detected: Option<Identified>,
        /// Couldn't look the jar up right now (`detected` might be missing because of it).
        lookup_failed: bool,

        /// How the last install from here ended.
        #[schema(inline)]
        outcome: Option<Outcome>,
        /// The script's own report of its last run.
        #[schema(inline)]
        report: Option<Report>,

        #[schema(inline)]
        images: Vec<ImageOption>,
        current_image: String,
        can_change_image: bool,

        /// Removed files go to the trash (and can be restored).
        trash: bool,
        /// Trash retention in seconds.
        trash_retention: Option<u64>,
        /// No trash: whether an install can delete for good.
        permanent_delete_allowed: bool,

        can_install: bool,
        can_remove: bool,
        can_start: bool,
        can_list_files: bool,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::limit(&state, "overview", server.uuid, 60).await?;

        let settings = crate::settings::current(&state).await?;
        let (start, start_problem, start_reset) =
            match server_info::start_decision(&state, &settings, &server).await {
                Ok(decision) => (
                    Some(decision.plan),
                    None,
                    decision.reset.map(|standard| StartReset {
                        current: server.startup.to_string(),
                        name: standard.name,
                        command: standard.command,
                        allowed: permissions.has_server_permission("startup.command").is_ok(),
                    }),
                ),
                Err(problem) => (None, Some(problem), None),
            };

        let mut installed = None;
        let mut report = None;
        let mut detected = None;
        let mut lookup_failed = false;
        if permissions.has_server_permission("files.read").is_ok() // only for people who can read the server's files
            && let Ok(client) = crate::node::client(&state, &server).await
        {
            installed = server_info::installed(&client, server.uuid).await;
            report = server_info::report(&client, server.uuid).await;

            if installed.is_none()
                && let Some(jar) = start.as_ref().and_then(|start| start.jar.as_deref())
            {
                match server_info::detect(&state, &settings, &client, server.uuid, jar).await {
                    Ok(found) => detected = found,
                    Err(_) => lookup_failed = true,
                }
            }
        }

        let image_listed = server.egg.docker_images.values().any(|image| *image == server.image);
        let can_change_image = permissions.has_server_permission("startup.docker-image").is_ok()
            && (image_listed
                || state
                    .settings
                    .get()
                    .await?
                    .server
                    .allow_overwriting_custom_docker_image);

        let trash_retention = crate::install::trash_retention(&state, &server).await?;

        ApiResponse::new_serialized(Response {
            versions_enabled: settings.versions_enabled,
            modpacks_enabled: settings.modpacks_enabled,
            mods_enabled: settings.mods_enabled,
            plugins_enabled: settings.plugins_enabled,
            own_packs_enabled: settings.own_packs_enabled,
            busy: server.status.is_some(),
            start,
            start_problem,
            start_reset,
            installed,
            detected,
            lookup_failed,
            outcome: crate::install::last_outcome(&state, server.uuid).await,
            report,
            images: crate::java::images_of(&server.egg.docker_images),
            current_image: server.image.to_string(),
            can_change_image,
            trash: trash_retention.is_some(),
            trash_retention,
            permanent_delete_allowed: settings.allow_permanent_delete,
            can_install: permissions.has_server_permission(INSTALL).is_ok()
                && permissions.has_server_permission("settings.install").is_ok(),
            can_remove: permissions.has_server_permission("files.delete").is_ok(),
            can_start: permissions.has_server_permission("control.start").is_ok(),
            can_list_files: permissions.has_server_permission("files.read").is_ok(),
        })
        .ok()
    }
}

async fn for_server(request: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response { // tags the request as this server's work so catalogue calls count toward its share (packs::REQUESTS_PER_SERVER) and one customer can't burn everyone's
    match request.extensions().get::<shared::models::server::Server>().map(|server| server.uuid) { // panel puts it there after finding the server and checking the caller
        Some(server) => crate::packs::for_server(server, next.run(request)).await,
        None => next.run(request).await,
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get::route))
        .nest("/files", files::router(state))
        .nest("/software", software::router(state))
        .nest("/packs", packs::router(state))
        .nest("/content", content::router(state))
        .layer(axum::middleware::from_fn(for_server))
        .with_state(state.clone())
}
