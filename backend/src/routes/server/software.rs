use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod java_choice { // which java a version needs + which egg image has it
    use crate::java::{self, ImageOption};
    use serde::Serialize;
    use shared::models::server::Server;
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    pub struct JavaChoice {
        /// Java release this version needs.
        pub needed: u32,
        /// The egg's image that has it (or the nearest newer one).
        #[schema(inline)]
        pub image: Option<ImageOption>,
        /// `image` has exactly the needed release.
        pub exact: bool,
        /// Server already runs on `image`.
        pub current: bool,
    }

    pub fn choose(server: &Server, needed: u32) -> JavaChoice {
        let options = java::images_of(&server.egg.docker_images);
        let image = java::best_image(&options, needed).cloned();

        JavaChoice {
            needed,
            exact: image.as_ref().is_some_and(|image| image.java == Some(needed)),
            current: image.as_ref().is_some_and(|image| image.image == server.image.as_str()),
            image,
        }
    }
}

mod list {
    use super::super::READ;
    use crate::mcjars::{self, SoftwareType};
    use serde::Serialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        types: Vec<SoftwareType>,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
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
        super::super::limit(&state, "software", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.versions_enabled {
            return ApiResponse::error("Changing the server software is switched off.")
                .with_status(axum::http::StatusCode::FORBIDDEN)
                .ok();
        }

        ApiResponse::new_serialized(Response {
            types: mcjars::types(&state, &settings).await?,
        })
        .ok()
    }
}

mod versions {
    use super::super::READ;
    use crate::mcjars::{self, SoftwareType, SoftwareVersion};
    use axum::extract::Path;
    use serde::Serialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        software: SoftwareType,
        #[schema(inline)]
        versions: Vec<SoftwareVersion>,
    }

    #[utoipa::path(get, path = "/{software}", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("software" = String, description = "The software's name at mcjars", example = "PAPER"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, software)): Path<(String, String)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "software", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        let kind = mcjars::find_type(&state, &settings, &software).await?;
        let versions = mcjars::versions(&state, &settings, &software).await?;

        ApiResponse::new_serialized(Response {
            software: kind,
            versions,
        })
        .ok()
    }
}

mod builds {
    use super::{
        OWN_INSTALLER,
        super::READ,
        java_choice::{self, JavaChoice},
    };
    use crate::mcjars;
    use axum::extract::Path;
    use serde::Serialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    struct BuildView {
        id: i64,
        name: String,
        build_number: i64,
        minecraft: Option<String>,
        project_version: Option<String>,
        experimental: bool,
        /// Bytes to download.
        size: u64,
        changes: Vec<String>,
        created: Option<String>,
        /// Install title, e.g. "Paper build 232 for Minecraft 1.21.4".
        title: String,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        builds: Vec<BuildView>,
        #[schema(inline)]
        java: JavaChoice,
    }

    #[utoipa::path(get, path = "/{software}/{version}", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("software" = String, description = "The software's name at mcjars", example = "PAPER"),
        ("version" = String, description = "A version of it", example = "1.21.4"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, software, version)): Path<(String, String, String)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "software", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        let kind = mcjars::find_type(&state, &settings, &software).await?;
        let builds = mcjars::builds(&state, &settings, &software, &version).await?;
        let needed = super::java_needed(&state, &settings, &kind, &version).await;

        ApiResponse::new_serialized(Response {
            builds: builds
                .into_iter()
                .filter(|build| build.installable())
                .map(|build| BuildView {
                    title: build.title(&kind.name),
                    id: build.id,
                    name: build.name,
                    build_number: build.build_number,
                    minecraft: build.minecraft,
                    project_version: build.project_version,
                    experimental: build.experimental,
                    size: if OWN_INSTALLER.contains(&kind.id.as_str()) { 0 } else { build.size }, // these use their makers' own installers which fetch their own stuff, so the bundle size means nothing
                    changes: build.changes,
                    created: build.created,
                })
                .collect(),
            java: java_choice::choose(&server, needed),
        })
        .ok()
    }
}

const OWN_INSTALLER: &[&str] = &["FABRIC", "LEGACY_FABRIC", "QUILT", "FORGE", "NEOFORGE"]; // script uses the makers' own installer for these (bundle is just the fallback). keep in sync with OFFICIAL in the installer

async fn java_needed( // mcjars' answer, else from the mc version
    state: &State,
    settings: &crate::settings::McSettings,
    kind: &crate::mcjars::SoftwareType,
    version: &str,
) -> u32 {
    match crate::mcjars::java_of(state, settings, &kind.id, version).await {
        Some(java) => java,
        None if kind.by_minecraft_version => crate::java::java_for_minecraft(version),
        None => 21,
    }
}

mod install {
    use super::super::INSTALL;
    use crate::{
        files,
        install::{self, Request, Started},
        mcjars::{self, user_error},
        server_info::{self, Origin},
    };
    use axum::http::StatusCode;
    use garde::Validate;
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        models::{
            server::{GetServer, GetServerActivityLogger},
            user::GetPermissionManager,
        },
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Validate, Deserialize)]
    pub struct Payload {
        /// mcjars name, e.g. `PAPER`.
        #[garde(length(min = 1, max = 32))]
        #[schema(min_length = 1, max_length = 32)]
        software: String,
        /// A Minecraft version, or the software's own version for proxies.
        #[garde(length(min = 1, max = 80))]
        #[schema(min_length = 1, max_length = 80)]
        version: String,
        /// mcjars build id.
        #[garde(skip)]
        build: i64,
        /// Paths to remove, relative to the server folder. Exactly what the customer saw ticked, nothing else gets removed.
        #[garde(length(max = 500), inner(length(min = 1, max = 1000)))]
        #[schema(max_items = 500)]
        #[serde(default)]
        remove: Vec<String>,
        /// Writes `eula=true` to eula.txt.
        #[garde(skip)]
        #[serde(default)]
        accept_eula: bool,
        #[garde(skip)]
        #[serde(default)]
        start_on_completion: bool,
        /// Switch the server to this image of its egg first.
        #[garde(length(chars, min = 2, max = 255))]
        #[schema(min_length = 2, max_length = 255)]
        docker_image: Option<String>,
    }

    #[utoipa::path(post, path = "/install", responses(
        (status = ACCEPTED, body = inline(Started)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = CONFLICT, body = ApiError),
        (status = EXPECTATION_FAILED, body = ApiError),
        (status = UNPROCESSABLE_ENTITY, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        mut server: GetServer,
        activity_logger: GetServerActivityLogger,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        permissions.has_server_permission(INSTALL)?;
        permissions.has_server_permission("settings.install")?;
        if !data.remove.is_empty() {
            permissions.has_server_permission("files.delete")?;
        }
        if data.start_on_completion {
            permissions.has_server_permission("control.start")?;
        }
        super::super::limit(&state, "install", server.uuid, 6).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.versions_enabled {
            return ApiResponse::error("Changing the server software is switched off.")
                .with_status(StatusCode::FORBIDDEN)
                .ok();
        }
        if server.status.is_some() {
            return ApiResponse::error(
                "The server is busy (installing or restoring a backup). Try again when it has finished.",
            )
            .with_status(StatusCode::CONFLICT)
            .ok();
        }

        let remove = match files::clean_removals(&data.remove) { // checked path by path, nothing this caller can't touch
            Ok(remove) => remove,
            Err(path) => {
                return ApiResponse::error(format!("\"{path}\" cannot be removed by an install."))
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
        };
        if let Some(hidden) = remove.iter().find(|path| server.is_ignored_either(path.as_str())) {
            return ApiResponse::error(format!("\"{hidden}\" cannot be removed by an install."))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        let decision = match server_info::start_decision(&state, &settings, &server).await { // install has to leave alone whatever the start cmd runs
            Ok(decision) => decision,
            Err(crate::startup::StartProblem::NotOffered) => {
                return ApiResponse::error(
                    "The Minecraft installer is not switched on for this server's type. Nothing was changed.",
                )
                .with_status(StatusCode::UNPROCESSABLE_ENTITY)
                .ok();
            }
            Err(_) => {
                return ApiResponse::error(
                    "This server's start command does not start Java in a way the installer can set up. \
                     Nothing was changed.",
                )
                .with_status(StatusCode::UNPROCESSABLE_ENTITY)
                .ok();
            }
        };
        if decision.reset.is_some() && permissions.has_server_permission("startup.command").is_err() { // start script or a fixed path: the install resets to the egg's own cmd, which needs startup.command
            return ApiResponse::error(
                "This install has to set the server's start command back to the standard one, and your account \
                 may not change the start command of this server. Nothing was changed.",
            )
            .with_status(StatusCode::FORBIDDEN)
            .ok();
        }
        let start = decision.plan;
        let start_reset = decision.reset;

        let kind = mcjars::find_type(&state, &settings, &data.software).await?; // look the build up here, the page only names it
        let build = mcjars::builds(&state, &settings, &data.software, &data.version)
            .await?
            .into_iter()
            .find(|build| build.id == data.build)
            .ok_or_else(|| user_error("That build is not known.", StatusCode::NOT_FOUND))?;
        if !build.installable() {
            return ApiResponse::error("This build cannot be installed automatically.")
                .with_status(StatusCode::UNPROCESSABLE_ENTITY)
                .ok();
        }
        let java = super::java_needed(&state, &settings, &kind, &data.version).await;

        let docker_image = data // only one of this egg's own images, and only with the core permission
            .docker_image
            .map(|image| image.trim().to_string())
            .filter(|image| *image != server.image.as_str());
        if let Some(image) = &docker_image {
            permissions.has_server_permission("startup.docker-image")?;

            if !server.egg.docker_images.values().any(|egg_image| egg_image.as_str() == image) {
                return ApiResponse::error("That image is not one of this server type's.")
                    .with_status(StatusCode::EXPECTATION_FAILED)
                    .ok();
            }
            if !state.settings.get().await?.server.allow_overwriting_custom_docker_image
                && !server.egg.docker_images.values().any(|egg_image| *egg_image == server.image)
            {
                return ApiResponse::error("This server runs on a custom image that may not be changed.")
                    .with_status(StatusCode::EXPECTATION_FAILED)
                    .ok();
            }
        }

        let title = build.title(&kind.name);
        let request = Request {
            source: serde_json::json!({
                "kind": "software",
                "software": build.to_plan(Some(java)),
            }),
            origin: serde_json::to_value(Origin {
                provider: Some("mcjars".into()),
                software: Some(kind.id.clone()),
                version: Some(data.version.clone()),
                build: Some(build.id),
                name: Some(kind.name.clone()),
                icon: Some(kind.icon.clone()).filter(|icon| !icon.is_empty()),
                ..Default::default()
            })?,
            title,
            remove,
            accept_eula: data.accept_eula,
            start_on_completion: data.start_on_completion,
            docker_image,
            start,
            start_reset,
            auto_image: false,
            pack: None,
        };

        let state = state.0.clone(); // keep going even if the browser leaves. stopping, trashing and starting the install go together
        let server = server.0;
        let logger = activity_logger.0;
        let asked_for = server.uuid;
        let started = tokio::spawn(crate::packs::for_server(asked_for, async move {
            install::run(state, server, logger, settings, request).await
        }))
            .await
            .map_err(|_| anyhow::anyhow!("the install task stopped unexpectedly"))??;

        ApiResponse::new_serialized(started)
            .with_status(StatusCode::ACCEPTED)
            .ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(list::route))
        .routes(routes!(install::route))
        .routes(routes!(versions::route))
        .routes(routes!(builds::route))
        .with_state(state.clone())
}
