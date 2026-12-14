// {kind} = mods or plugins. everything here shows server files so every route also needs file read. changes need our mods perm + whatever file perm it boils down to (create = add, update = rename, delete = remove/replace)

use crate::{
    content::Kind,
    mcjars::user_error,
    packs::not_found,
    settings::McSettings,
};
use axum::http::StatusCode;
use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

async fn page_of(state: &State, kind: &str) -> Result<(McSettings, Kind), anyhow::Error> { // the page the url names, if it's switched on
    let kind = Kind::parse(kind).ok_or_else(|| not_found("There is no such page."))?;
    let settings = crate::settings::current(state).await?;
    if !kind.enabled(&settings) {
        return Err(user_error(
            match kind {
                Kind::Mods => "The Mods page is switched off.",
                Kind::Plugins => "The Plugins page is switched off.",
            },
            StatusCode::FORBIDDEN,
        ));
    }

    Ok((settings, kind))
}

fn project_id(project: &str) -> Result<&str, anyhow::Error> { // catalogues re-check their own ids anyway
    crate::packs::plain_id(project)
        .then_some(project)
        .ok_or_else(|| not_found("There is no such project."))
}

const NOT_MINECRAFT: &str =
    "This server's start command does not run Java, so it is not a Minecraft server. Nothing can be installed here.";
const NOT_OFFERED: &str = "The Minecraft installer is not switched on for this server's type.";

fn minecraft_only(settings: &McSettings, server: &shared::models::server::Server) -> Result<(), anyhow::Error> { // menu entries are already hidden on other servers, this is for people typing the url by hand
    if settings.offered_on(server) {
        Ok(())
    } else if settings.eggs.is_empty() {
        Err(user_error(NOT_MINECRAFT, StatusCode::CONFLICT))
    } else {
        Err(user_error(NOT_OFFERED, StatusCode::CONFLICT))
    }
}

fn busy() -> anyhow::Error {
    user_error(
        "The server is busy (installing or restoring a backup). Try again when it has finished.",
        StatusCode::CONFLICT,
    )
}

mod overview {
    use super::super::{MODS, READ};
    use crate::content::{
        self, SourceInfo,
        installed::{self, File},
        platform::{self, Platform},
    };
    use axum::extract::Path;
    use serde::Serialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    /// Server software a customer can pick.
    #[derive(ToSchema, Serialize)]
    struct Software {
        id: &'static str,
        name: &'static str,
        mods: bool,
        plugins: bool,
        proxy: bool,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        /// What the server runs, so what it can load.
        #[schema(inline)]
        platform: Platform,
        /// For the "what does this server run" picker.
        #[schema(inline)]
        software: Vec<Software>,
        /// Minecraft releases newest first, for the same picker. Empty if we can't get the list right now.
        minecraft: Vec<String>,

        #[schema(inline)]
        sources: Vec<SourceInfo>,

        #[schema(inline)]
        files: Vec<File>,
        /// More files than are listed.
        truncated: bool,
        /// What couldn't be checked this time.
        notes: Vec<String>,

        /// Installing or restoring a backup right now.
        busy: bool,
        /// Running, so changes only count after a restart. `None` = unknown.
        running: Option<bool>,
        /// Removed files go to the trash (and can be restored).
        trash: bool,
        /// Trash retention in seconds.
        trash_retention: Option<u64>,

        can_install: bool,
        can_toggle: bool,
        can_remove: bool,
        can_choose: bool,

        versions_enabled: bool,
        mods_enabled: bool,
        plugins_enabled: bool,
    }

    #[utoipa::path(get, path = "/{kind}", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, kind)): Path<(String, String)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "content", server.uuid, 90).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::fresh(&state, &settings, &client, &server).await;
        let listing = installed::list(&state, &settings, &client, server.uuid, kind, &platform).await?;
        let running = crate::node::is_offline(&client, server.uuid).await.ok().map(|offline| !offline);

        let minecraft = crate::mcjars::versions(&state, &settings, "VANILLA")
            .await
            .map(|versions| {
                versions
                    .into_iter()
                    .filter(|version| version.kind.eq_ignore_ascii_case("RELEASE"))
                    .map(|version| version.id)
                    .filter(|id| crate::packs::is_minecraft_version(id))
                    .collect()
            })
            .unwrap_or_default();

        let trash_retention = crate::install::trash_retention(&state, &server).await?;
        let minecraft_server = super::minecraft_only(&settings, &server).is_ok();
        let may = |permission: &str| {
            permissions.has_server_permission(MODS).is_ok() && permissions.has_server_permission(permission).is_ok()
        };
        let mut notes = listing.notes;
        if !minecraft_server {
            let why = if settings.eggs.is_empty() {
                super::NOT_MINECRAFT
            } else {
                super::NOT_OFFERED
            };
            notes.insert(0, why.to_string());
        }

        ApiResponse::new_serialized(Response {
            sources: content::sources(&settings, kind, &platform),
            platform,
            software: platform::SOFTWARE
                .iter()
                .map(|(id, name)| {
                    let (mods, plugins, proxy) = platform::loads(id, None);

                    Software {
                        id,
                        name,
                        mods: !mods.is_empty(),
                        plugins: !plugins.is_empty(),
                        proxy,
                    }
                })
                .collect(),
            minecraft,
            files: listing.files,
            truncated: listing.truncated,
            notes,
            busy: server.status.is_some(),
            running,
            trash: trash_retention.is_some(),
            trash_retention,
            can_install: minecraft_server && may("files.create"),
            can_toggle: may("files.update"),
            can_remove: may("files.delete"),
            can_choose: minecraft_server && may("files.create"),
            versions_enabled: settings.versions_enabled,
            mods_enabled: settings.mods_enabled,
            plugins_enabled: settings.plugins_enabled,
        })
        .ok()
    }
}

mod search {
    use super::super::READ;
    use crate::{
        content::{self, Found, Search, platform},
        packs,
    };
    use axum::extract::{Path, Query};
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Deserialize)]
    pub struct Params {
        source: String,
        #[serde(default)]
        query: String,
        page: Option<u64>,
        sort: Option<String>,
        category: Option<String>,
        client: Option<bool>,
        everything: Option<bool>,
    }

    #[utoipa::path(get, path = "/{kind}/search", responses(
        (status = OK, body = inline(Found)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
        (status = SERVICE_UNAVAILABLE, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
        ("source" = String, Query, description = "The catalogue: `modrinth`, `curseforge`, `hangar` or `spigot`"),
        ("query" = Option<String>, Query, description = "Search words"),
        ("page" = Option<u64>, Query, description = "Page of the results, from 1"),
        ("sort" = Option<String>, Query, description = "One of the catalogue's orders"),
        ("category" = Option<String>, Query, description = "One of the catalogue's categories"),
        ("client" = Option<bool>, Query, description = "Also mods that only work in a player's game (left out: only when there are search words)"),
        ("everything" = Option<bool>, Query, description = "Not narrowed to what the server runs"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, kind)): Path<(String, String)>,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "content-browse", server.uuid, 180).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::recent(&state, &settings, &client, &server).await;
        let source = content::usable(&settings, kind, &platform, &params.source)?;

        let narrowed = !params.everything.unwrap_or(false); // everything from the url gets narrowed to what a search can mean before we use it
        let words = packs::short(&params.query, 100);
        let search = Search {
            page: params.page.unwrap_or(1).clamp(1, 500),
            sort: params.sort.filter(|sort| packs::plain_id(sort) && sort.len() <= 20),
            category: params
                .category
                .filter(|category| packs::plain_id(category) && category.len() <= 40),
            loaders: if narrowed { kind.loaders(&platform).to_vec() } else { Vec::new() },
            minecraft: platform
                .minecraft
                .clone()
                .filter(|version| narrowed && !platform.proxy && packs::is_minecraft_version(version)),
            client_too: params.client.unwrap_or(!words.is_empty()),
            words,
        };

        ApiResponse::new_serialized(content::search(&state, &settings, kind, &platform, source, &search).await?).ok()
    }
}

mod categories {
    use super::super::READ;
    use crate::content::{self, Choice, platform};
    use axum::extract::{Path, Query};
    use serde::{Deserialize, Serialize};
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Deserialize)]
    pub struct Params {
        source: String,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        categories: Vec<Choice>,
    }

    #[utoipa::path(get, path = "/{kind}/categories", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
        ("source" = String, Query, description = "The catalogue: `modrinth`, `curseforge`, `hangar` or `spigot`"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, kind)): Path<(String, String)>,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "content-browse", server.uuid, 180).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::recent(&state, &settings, &client, &server).await;
        let source = content::usable(&settings, kind, &platform, &params.source)?;

        ApiResponse::new_serialized(Response { // a filter we can't fill just gets hidden by the page, never fail over it
            categories: content::categories(&state, &settings, kind, &platform, source).await.unwrap_or_default(),
        })
        .ok()
    }
}

mod project {
    use super::super::READ;
    use crate::content::{self, Page, platform};
    use axum::extract::Path;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };

    #[utoipa::path(get, path = "/{kind}/project/{source}/{project}", responses(
        (status = OK, body = inline(Page)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
        ("source" = String, description = "The catalogue: `modrinth`, `curseforge`, `hangar` or `spigot`"),
        ("project" = String, description = "The project's id at its catalogue"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, kind, source, project)): Path<(String, String, String, String)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "content-browse", server.uuid, 180).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::recent(&state, &settings, &client, &server).await;
        let source = content::usable(&settings, kind, &platform, &source)?;

        ApiResponse::new_serialized(content::page(&state, &settings, kind, source, super::project_id(&project)?).await?)
            .ok()
    }
}

mod versions {
    use super::super::READ;
    use crate::{
        content::{self, VERSIONS_PER_PAGE, Versions, platform},
        packs,
    };
    use axum::extract::{Path, Query};
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Deserialize)]
    pub struct Params {
        page: Option<u64>,
        everything: Option<bool>,
    }

    #[utoipa::path(get, path = "/{kind}/project/{source}/{project}/versions", responses(
        (status = OK, body = inline(Versions)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
        ("source" = String, description = "The catalogue: `modrinth`, `curseforge`, `hangar` or `spigot`"),
        ("project" = String, description = "The project's id at its catalogue"),
        ("page" = Option<u64>, Query, description = "Page of the versions, from 1"),
        ("everything" = Option<bool>, Query, description = "Also versions not made for what the server runs"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, kind, source, project)): Path<(String, String, String, String)>,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "content-browse", server.uuid, 180).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::recent(&state, &settings, &client, &server).await;
        let source = content::usable(&settings, kind, &platform, &source)?;

        let all = content::versions(
            &state,
            &settings,
            kind,
            &platform,
            source,
            super::project_id(&project)?,
            !params.everything.unwrap_or(false),
        )
        .await?;
        let pages = packs::pages(all.len() as u64, VERSIONS_PER_PAGE as u64);
        let page = params.page.unwrap_or(1).clamp(1, pages);

        ApiResponse::new_serialized(Versions {
            versions: all
                .into_iter()
                .skip((page as usize - 1) * VERSIONS_PER_PAGE)
                .take(VERSIONS_PER_PAGE)
                .collect(),
            page,
            pages,
        })
        .ok()
    }
}

mod plan {
    use super::super::READ;
    use crate::content::{
        self, installed,
        plan::{self, Plan},
        platform,
    };
    use axum::{extract::Path, http::StatusCode};
    use garde::Validate;
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Validate, Deserialize)]
    pub struct Payload {
        #[garde(length(chars, min = 1, max = 20))]
        #[schema(min_length = 1, max_length = 20)]
        source: String,
        #[garde(length(chars, min = 1, max = 80))]
        #[schema(min_length = 1, max_length = 80)]
        project: String,
        /// Missing = newest version for what the server runs.
        #[garde(length(chars, min = 1, max = 100))]
        #[schema(min_length = 1, max_length = 100)]
        version: Option<String>,
    }

    /// What installing a project would do (it + its deps). Doesn't change anything.
    #[utoipa::path(post, path = "/{kind}/plan", responses(
        (status = OK, body = inline(Plan)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, kind)): Path<(String, String)>,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "content-plan", server.uuid, 90).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::recent(&state, &settings, &client, &server).await;
        let source = content::usable(&settings, kind, &platform, &data.source)?;
        let version = data.version.as_deref();
        if version.is_some_and(|version| !content::version_id(version)) {
            return Err(crate::packs::not_found("There is no such version.").into());
        }

        let listing = installed::list(&state, &settings, &client, server.uuid, kind, &platform).await?;

        ApiResponse::new_serialized(
            plan::plan(
                &state,
                &settings,
                kind,
                &platform,
                &listing.files,
                source,
                super::project_id(&data.project)?,
                version,
            )
            .await?,
        )
        .ok()
    }
}

mod install {
    use super::super::{MODS, READ};
    use crate::content::{
        self, Kind,
        changes::{self, Installed},
        installed::jar_file,
        platform,
    };
    use axum::{extract::Path, http::StatusCode};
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
        #[garde(length(chars, min = 1, max = 20))]
        #[schema(min_length = 1, max_length = 20)]
        source: String,
        #[garde(length(chars, min = 1, max = 80))]
        #[schema(min_length = 1, max_length = 80)]
        project: String,
        /// Missing = newest version for what the server runs.
        #[garde(length(chars, min = 1, max = 100))]
        #[schema(min_length = 1, max_length = 100)]
        version: Option<String>,
        /// File in the folder this replaces (the older version, on an update).
        #[garde(length(chars, min = 5, max = 210))]
        #[schema(min_length = 5, max_length = 210)]
        replace: Option<String>,
    }

    /// Installs one version of one project. The browser only names it, where the file comes from and its checksum get asked from the catalogue here.
    #[utoipa::path(post, path = "/{kind}/install", responses(
        (status = OK, body = inline(Installed)),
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
        ("kind" = String, description = "`mods` or `plugins`"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        activity_logger: GetServerActivityLogger,
        Path((_server, kind)): Path<(String, String)>,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        permissions.has_server_permission(READ)?;
        permissions.has_server_permission(MODS)?;
        permissions.has_server_permission("files.read")?;
        permissions.has_server_permission("files.create")?;
        if data.replace.is_some() {
            permissions.has_server_permission("files.delete")?;
        }
        super::super::limit(&state, "content-change", server.uuid, 240).await?;
        let (settings, kind) = super::page_of(&state, &kind).await?;
        super::minecraft_only(&settings, &server)?;
        if server.status.is_some() {
            return Err(super::busy().into());
        }

        let replace = data.replace.as_deref();
        if replace.is_some_and(|file| jar_file(file).is_none()) {
            return ApiResponse::error("That file cannot be replaced.")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }
        let version = data.version.as_deref();
        if version.is_some_and(|version| !content::version_id(version)) {
            return Err(crate::packs::not_found("There is no such version.").into());
        }

        let client = crate::node::client(&state, &server).await?;
        let platform = platform::recent(&state, &settings, &client, &server).await;
        let source = content::usable(&settings, kind, &platform, &data.source)?;
        let resolved = content::resolve(
            &state,
            &settings,
            kind,
            &platform,
            source,
            super::project_id(&data.project)?,
            version,
        )
        .await?;

        let trash = crate::install::trash_enabled(&state, &server).await?;
        let may_replace = permissions.has_server_permission("files.delete").is_ok();

        let installed = { // keep going even if the browser leaves, a checked download still gets put in place
            let state = state.0.clone();
            let server = server.uuid;
            let resolved = resolved.clone();
            let replace = replace.map(str::to_string);

            tokio::spawn(async move {
                changes::install(&state, &client, server, kind, &resolved, replace.as_deref(), trash, may_replace).await
            })
            .await
            .map_err(|_| anyhow::anyhow!("the install task stopped unexpectedly"))??
        };

        if !installed.unchanged {
            activity_logger
                .log(
                    match (kind, installed.replaced.is_empty()) {
                        (Kind::Mods, true) => "server:minecraft.mod-install",
                        (Kind::Mods, false) => "server:minecraft.mod-update",
                        (Kind::Plugins, true) => "server:minecraft.plugin-install",
                        (Kind::Plugins, false) => "server:minecraft.plugin-update",
                    },
                    serde_json::json!({
                        "name": resolved.card.name,
                        "source": source.id(),
                        "project": resolved.card.id,
                        "version": resolved.version.name,
                        "file": installed.file,
                        "replaced": installed.replaced,
                        "replaced_to_trash": installed.replaced_to_trash,
                    }),
                )
                .await;
        }

        ApiResponse::new_serialized(installed).ok()
    }
}

mod toggle {
    use super::super::{MODS, READ};
    use crate::content::{Kind, changes};
    use axum::{extract::Path, http::StatusCode};
    use garde::Validate;
    use serde::{Deserialize, Serialize};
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
        /// File name in the folder right now.
        #[garde(length(chars, min = 5, max = 210))]
        #[schema(min_length = 5, max_length = 210)]
        file: String,
        #[garde(skip)]
        enabled: bool,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        /// File name now.
        file: String,
        enabled: bool,
    }

    /// Toggles a mod or plugin. Disabled files stay in the folder as `.jar.disabled`.
    #[utoipa::path(post, path = "/{kind}/toggle", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = CONFLICT, body = ApiError),
        (status = EXPECTATION_FAILED, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        activity_logger: GetServerActivityLogger,
        Path((_server, kind)): Path<(String, String)>,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        permissions.has_server_permission(READ)?;
        permissions.has_server_permission(MODS)?;
        permissions.has_server_permission("files.read")?;
        permissions.has_server_permission("files.update")?;
        super::super::limit(&state, "content-change", server.uuid, 240).await?;
        let (_, kind) = super::page_of(&state, &kind).await?;
        if server.status.is_some() {
            return Err(super::busy().into());
        }

        let client = crate::node::client(&state, &server).await?;
        let file = changes::toggle(&state, &client, server.uuid, kind, &data.file, data.enabled).await?;

        if file != data.file {
            activity_logger
                .log(
                    match (kind, data.enabled) {
                        (Kind::Mods, true) => "server:minecraft.mod-enable",
                        (Kind::Mods, false) => "server:minecraft.mod-disable",
                        (Kind::Plugins, true) => "server:minecraft.plugin-enable",
                        (Kind::Plugins, false) => "server:minecraft.plugin-disable",
                    },
                    serde_json::json!({ "file": file }),
                )
                .await;
        }

        ApiResponse::new_serialized(Response {
            file,
            enabled: data.enabled,
        })
        .ok()
    }
}

mod remove {
    use super::super::{MODS, READ};
    use crate::content::{
        Kind,
        changes::{self, MAX_REMOVED, Removed},
    };
    use axum::{extract::Path, http::StatusCode};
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
        /// File names in the folder right now.
        #[garde(length(min = 1, max = MAX_REMOVED), inner(length(chars, min = 5, max = 210)))]
        #[schema(min_items = 1, max_items = 100)]
        files: Vec<String>,
    }

    /// Removes mods or plugins. Into the trash, or for good on servers without one (the page says which first).
    #[utoipa::path(post, path = "/{kind}/remove", responses(
        (status = OK, body = inline(Removed)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = CONFLICT, body = ApiError),
        (status = EXPECTATION_FAILED, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("kind" = String, description = "`mods` or `plugins`"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        activity_logger: GetServerActivityLogger,
        Path((_server, kind)): Path<(String, String)>,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        permissions.has_server_permission(READ)?;
        permissions.has_server_permission(MODS)?;
        permissions.has_server_permission("files.read")?;
        permissions.has_server_permission("files.delete")?;
        super::super::limit(&state, "content-change", server.uuid, 240).await?;
        let (_, kind) = super::page_of(&state, &kind).await?;
        if server.status.is_some() {
            return Err(super::busy().into());
        }

        let client = crate::node::client(&state, &server).await?;
        let trash = crate::install::trash_enabled(&state, &server).await?;
        let removed = changes::remove(&state, &client, server.uuid, kind, &data.files, trash).await?;

        activity_logger
            .log(
                match kind {
                    Kind::Mods => "server:minecraft.mod-remove",
                    Kind::Plugins => "server:minecraft.plugin-remove",
                },
                serde_json::json!({
                    "files": removed.removed,
                    "to_trash": removed.to_trash,
                }),
            )
            .await;

        ApiResponse::new_serialized(removed).ok()
    }
}

mod choose {
    use super::super::{MODS, READ};
    use crate::content::platform::{self, Chosen, Platform};
    use axum::http::StatusCode;
    use garde::Validate;
    use serde::{Deserialize, Serialize};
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
        /// One of the overview's `software` ids. Missing or `null` forgets the choice and detects it again.
        #[garde(length(chars, min = 1, max = 40))]
        #[schema(min_length = 1, max_length = 40)]
        software: Option<String>,
        #[garde(length(chars, min = 1, max = 20))]
        #[schema(min_length = 1, max_length = 20)]
        minecraft: Option<String>,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        platform: Platform,
    }

    /// Sets what the server runs when we can't detect it or got it wrong. Only changes what the two pages offer, nothing gets installed.
    #[utoipa::path(put, path = "/platform", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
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
        server: GetServer,
        activity_logger: GetServerActivityLogger,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        permissions.has_server_permission(READ)?;
        permissions.has_server_permission(MODS)?;
        permissions.has_server_permission("files.read")?;
        permissions.has_server_permission("files.create")?;
        super::super::limit(&state, "content-change", server.uuid, 240).await?;

        let settings = crate::settings::current(&state).await?;
        super::minecraft_only(&settings, &server)?;
        if !settings.mods_enabled && !settings.plugins_enabled {
            return ApiResponse::error("The Mods and Plugins pages are switched off.")
                .with_status(StatusCode::FORBIDDEN)
                .ok();
        }

        let client = crate::node::client(&state, &server).await?;
        let (folder, name) = platform::CHOICE_FILE
            .split_once('/')
            .unwrap_or((".mcinstaller", "platform.json"));

        match data.software {
            Some(software) => {
                let Some(chosen) = (Chosen {
                    software,
                    minecraft: data.minecraft,
                })
                .checked() else {
                    return ApiResponse::error("That server software or Minecraft version is not known.")
                        .with_status(StatusCode::BAD_REQUEST)
                        .ok();
                };

                crate::node::write_file(&client, server.uuid, folder, name, serde_json::to_vec_pretty(&chosen)?).await?;
                activity_logger
                    .log(
                        "server:minecraft.platform-choose",
                        serde_json::json!({
                            "software": chosen.software,
                            "minecraft": chosen.minecraft,
                        }),
                    )
                    .await;
            }
            None => {
                crate::node::delete(&client, server.uuid, folder, &[name.to_string()]).await?;
            }
        }

        platform::forget(&state, server.uuid).await;

        ApiResponse::new_serialized(Response {
            platform: platform::fresh(&state, &settings, &client, &server).await,
        })
        .ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(choose::route))
        .routes(routes!(overview::route))
        .routes(routes!(search::route))
        .routes(routes!(categories::route))
        .routes(routes!(project::route))
        .routes(routes!(versions::route))
        .routes(routes!(plan::route))
        .routes(routes!(install::route))
        .routes(routes!(toggle::route))
        .routes(routes!(remove::route))
        .with_state(state.clone())
}
