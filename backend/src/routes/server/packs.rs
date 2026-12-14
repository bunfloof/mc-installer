// browsing needs our read perm. installing needs the same as a software install (see software.rs), plus file read when the pack is one of the server's files

use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

fn switched_off() -> shared::response::ApiResponseResult {
    shared::response::ApiResponse::error("Installing modpacks is switched off.")
        .with_status(axum::http::StatusCode::FORBIDDEN)
        .ok()
}

mod list {
    use super::super::READ;
    use crate::packs::{self, ProviderInfo};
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
        providers: Vec<ProviderInfo>,
        /// Packs from a server file or a link can be installed.
        own_packs: bool,
        /// Packs shared from the CurseForge app by profile code can be installed (needs the panel's CurseForge key).
        profile_codes: bool,
        /// Minecraft releases newest first, for the version filter. Empty (and the filter hidden) if we can't get the list right now.
        minecraft: Vec<String>,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
    ))]
    pub async fn route(state: GetState, permissions: GetPermissionManager, server: GetServer) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "packs", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.modpacks_enabled {
            return super::switched_off();
        }

        let minecraft = crate::mcjars::versions(&state, &settings, "VANILLA")
            .await
            .map(|versions| {
                versions
                    .into_iter()
                    .filter(|version| version.kind.eq_ignore_ascii_case("RELEASE"))
                    .map(|version| version.id)
                    .filter(|id| packs::is_minecraft_version(id))
                    .collect()
            })
            .unwrap_or_default();

        ApiResponse::new_serialized(Response {
            providers: packs::providers(&settings),
            own_packs: settings.own_packs_enabled,
            profile_codes: settings.own_packs_enabled && !settings.curseforge_key.is_empty(),
            minecraft,
        })
        .ok()
    }
}

mod search {
    use super::super::READ;
    use crate::packs::{self, Found, Search};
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
        #[serde(default)]
        query: String,
        #[serde(default)]
        page: Option<u64>,
        #[serde(default)]
        minecraft: Option<String>,
        #[serde(default)]
        loader: Option<String>,
        #[serde(default)]
        sort: Option<String>,
        #[serde(default)]
        client_packs: Option<bool>,
    }

    #[utoipa::path(get, path = "/{provider}", responses(
        (status = OK, body = inline(Found)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("provider" = String, description = "The catalogue", example = "modrinth"),
        ("query" = Option<String>, Query, description = "Words to search for"),
        ("page" = Option<u64>, Query, description = "The page of results, from 1"),
        ("minecraft" = Option<String>, Query, description = "Only packs for this Minecraft version"),
        ("loader" = Option<String>, Query, description = "Only packs for this mod loader"),
        ("sort" = Option<String>, Query, description = "One of the catalogue's orders"),
        ("client_packs" = Option<bool>, Query, description = "Include packs made for players' games only"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, provider)): Path<(String, String)>,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "packs", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.modpacks_enabled {
            return super::switched_off();
        }
        let provider = packs::usable(&settings, &provider)?;

        let search = Search { // narrow the url params down to what a search can mean first
            words: packs::short(&params.query, 100),
            page: params.page.unwrap_or(1).clamp(1, 1000),
            minecraft: params.minecraft.filter(|version| packs::is_minecraft_version(version)),
            loader: params
                .loader
                .map(|loader| loader.to_ascii_lowercase())
                .filter(|loader| matches!(loader.as_str(), "forge" | "neoforge" | "fabric" | "quilt")),
            sort: params.sort.filter(|sort| packs::plain_id(sort) && sort.len() <= 20),
            client_packs: params.client_packs.unwrap_or(false),
        };

        ApiResponse::new_serialized(packs::search(&state, &settings, provider, &search).await?).ok()
    }
}

mod page {
    use super::super::READ;
    use crate::packs::{self, Page};
    use axum::extract::Path;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };

    #[utoipa::path(get, path = "/{provider}/{pack}", responses(
        (status = OK, body = inline(Page)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("provider" = String, description = "The catalogue", example = "modrinth"),
        ("pack" = String, description = "The pack's id at the catalogue"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, provider, pack)): Path<(String, String, String)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "packs", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.modpacks_enabled {
            return super::switched_off();
        }
        let provider = packs::usable(&settings, &provider)?;
        if !packs::plain_id(&pack) {
            return Err(packs::not_found("There is no such pack.").into());
        }

        ApiResponse::new_serialized(packs::page(&state, &settings, provider, &pack).await?).ok()
    }
}

mod releases {
    use super::super::READ;
    use crate::packs::{self, Releases};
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
        #[serde(default)]
        page: Option<u64>,
    }

    #[utoipa::path(get, path = "/{provider}/{pack}/versions", responses(
        (status = OK, body = inline(Releases)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("provider" = String, description = "The catalogue", example = "modrinth"),
        ("pack" = String, description = "The pack's id at the catalogue"),
        ("page" = Option<u64>, Query, description = "The page of versions, from 1"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, provider, pack)): Path<(String, String, String)>,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "packs", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.modpacks_enabled {
            return super::switched_off();
        }
        let provider = packs::usable(&settings, &provider)?;
        if !packs::plain_id(&pack) {
            return Err(packs::not_found("There is no such pack.").into());
        }
        let page = params.page.unwrap_or(1).clamp(1, 200);

        ApiResponse::new_serialized(packs::releases(&state, &settings, provider, &pack, page).await?).ok()
    }
}

mod changelog {
    use super::super::READ;
    use crate::packs::{self, Body};
    use axum::extract::Path;
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };

    #[utoipa::path(get, path = "/{provider}/{pack}/versions/{version}/changelog", responses(
        (status = OK, body = inline(Body)),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), params(
        (
            "server" = uuid::Uuid,
            description = "The server ID",
            example = "123e4567-e89b-12d3-a456-426614174000",
        ),
        ("provider" = String, description = "The catalogue", example = "modrinth"),
        ("pack" = String, description = "The pack's id at the catalogue"),
        ("version" = String, description = "The version's id at the catalogue"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        Path((_server, provider, pack, release)): Path<(String, String, String, String)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        super::super::limit(&state, "packs", server.uuid, 120).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.modpacks_enabled {
            return super::switched_off();
        }
        let provider = packs::usable(&settings, &provider)?;
        if !packs::plain_id(&pack) || !packs::plain_id(&release) {
            return Err(packs::not_found("There is no such version.").into());
        }

        ApiResponse::new_serialized(packs::changelog(&state, &settings, provider, &pack, &release).await?).ok()
    }
}

mod install {
    use super::super::INSTALL;
    use crate::{
        files,
        install::{self, PackRequest, Request, Started},
        mcjars::user_error,
        packs::{self, Resolved},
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
        /// `catalogue`, `file`, `link` or `profile`.
        #[garde(length(min = 1, max = 20))]
        #[schema(min_length = 1, max_length = 20)]
        from: String,

        /// For `catalogue`: the catalogue, pack id and version id.
        #[garde(length(max = 20))]
        provider: Option<String>,
        #[garde(length(max = 80))]
        pack: Option<String>,
        #[garde(length(max = 80))]
        version: Option<String>,
        /// For `catalogue`: build from the client pack even though the author published server files (when the catalogue has both).
        #[garde(skip)]
        #[serde(default)]
        from_client_pack: bool,

        /// For `file`: pack archive path, relative to the server folder.
        #[garde(length(max = 1000))]
        path: Option<String>,
        /// For `link`: https link straight to a pack archive.
        #[garde(length(max = 1000))]
        url: Option<String>,
        /// For `profile`: a profile code from the CurseForge app.
        #[garde(length(max = 64))]
        code: Option<String>,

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
        /// For file/link/profile packs, where Java is only known once the install opens them: switch to the matching image afterwards.
        #[garde(skip)]
        #[serde(default)]
        match_image: bool,
        /// For `file`: delete the pack file once it's installed.
        #[garde(skip)]
        #[serde(default)]
        remove_file: bool,
    }

    fn bad(message: impl Into<String>) -> anyhow::Error {
        user_error(message, StatusCode::BAD_REQUEST)
    }

    fn archive_name(name: &str) -> bool { // by name only, the kinds the script can open. it checks the real content itself
        let name = name.to_ascii_lowercase();

        [".zip", ".mrpack", ".tar.gz", ".tgz", ".tar"].iter().any(|ending| name.ends_with(ending))
    }

    fn profile_code(pasted: &str) -> Option<&str> { // bare code or the share link the cf app copies (https://www.curseforge.com/minecraft/share/<code>). only read as text, never fetched
        let pasted = pasted.trim();
        let code = match share_link_code(pasted) {
            Some(code) => code,
            None if pasted.contains(['/', ':', '.']) => return None,
            None => pasted,
        };

        ((4..=64).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
            .then_some(code)
    }

    fn share_link_code(link: &str) -> Option<&str> {
        let rest = link.trim().strip_prefix("https://").or_else(|| link.trim().strip_prefix("http://"))?;
        let rest = rest.split(['?', '#']).next().unwrap_or(rest).trim_end_matches('/');
        let (host, path) = rest.split_once('/')?;
        if !matches!(host.to_ascii_lowercase().as_str(), "www.curseforge.com" | "curseforge.com") {
            return None;
        }

        let mut parts = path.rsplit('/');
        let code = parts.next()?;

        (parts.next()? == "share" && !code.is_empty()).then_some(code)
    }

    fn title_from_name(name: &str) -> String {
        let name = name.rsplit('/').next().unwrap_or(name);
        let lower = name.to_ascii_lowercase();
        let cut = [".tar.gz", ".mrpack", ".zip", ".tgz", ".tar"]
            .iter()
            .find(|ending| lower.ends_with(*ending))
            .map(|ending| name.len() - ending.len())
            .unwrap_or(name.len());

        packs::short(&name[..cut].replace(['_', '+'], " "), 100)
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
        if data.from == "file" {
            permissions.has_server_permission("files.read")?; // install reads that file, so only for people who can read server files
            if data.remove_file {
                permissions.has_server_permission("files.delete")?;
            }
        }
        let match_image = data.match_image && data.from != "catalogue" && data.docker_image.is_none();
        if match_image {
            permissions.has_server_permission("startup.docker-image")?;
        }
        super::super::limit(&state, "install", server.uuid, 6).await?;

        let settings = crate::settings::current(&state).await?;
        if !settings.modpacks_enabled {
            return super::switched_off();
        }
        if data.from != "catalogue" && !settings.own_packs_enabled {
            return ApiResponse::error("Installing your own packs is switched off.")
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

        let shared = (data.from == "link").then(|| data.url.as_deref().and_then(share_link_code)).flatten(); // cf share link pasted into the link box = the profile behind it
        let from = if shared.is_some() { "profile" } else { data.from.as_str() };

        let resolved = match from {
            "catalogue" => {
                let (Some(provider), Some(pack), Some(release)) = (&data.provider, &data.pack, &data.version) else {
                    return Err(bad("The catalogue, the pack and its version have to be named.").into());
                };
                let provider = packs::usable(&settings, provider)?;
                if !packs::plain_id(pack) || !packs::plain_id(release) {
                    return Err(packs::not_found("There is no such version of this pack.").into());
                }

                packs::resolve(&state, &settings, provider, pack, release, data.from_client_pack).await?
            }
            "file" => {
                let path = data
                    .path
                    .as_deref()
                    .and_then(files::clean_path)
                    .filter(|path| archive_name(path))
                    .ok_or_else(|| {
                        bad("Choose a pack file from the server's files: a .zip, .mrpack or .tar.gz file.")
                    })?;
                if server.is_ignored_either(path.as_str()) {
                    return Err(packs::not_found("That file is not in the server's files.").into());
                }
                if let Some(doomed) = remove // pack has to still be there when the install reads it
                    .iter()
                    .find(|removed| path == **removed || path.starts_with(&format!("{removed}/")))
                {
                    return Err(bad(format!(
                        "\"{doomed}\" is ticked for removal, but the pack to install is in it. Untick it and try again."
                    ))
                    .into());
                }

                let client = crate::node::client(&state, &server).await?;
                let found = crate::node::stat(&client, server.uuid, vec![path.clone()]).await;
                if !found.first().is_some_and(|entry| entry.file) {
                    return Err(packs::not_found("That file is not in the server's files (any more).").into());
                }

                Resolved {
                    title: title_from_name(&path),
                    source: serde_json::json!({
                        "kind": "archive",
                        "file": { "path": path, "remove_after": data.remove_file },
                    }),
                    origin: Origin {
                        provider: Some("upload".into()),
                        name: Some(title_from_name(&path)),
                        release_name: Some(packs::short(path.rsplit('/').next().unwrap_or(&path), 120)),
                        ..Default::default()
                    },
                    slug: None,
                }
            }
            "link" => {
                let url = data
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|url| crate::settings::acceptable_download_link(url))
                    .ok_or_else(|| {
                        bad("That is not a usable link. It has to start with https:// and lead straight to the pack file.")
                    })?;
                let name = reqwest::Url::parse(url)
                    .ok()
                    .and_then(|url| url.path_segments().and_then(|mut parts| parts.next_back().map(str::to_string)))
                    .map(|name| urlencoding::decode(&name).map(|name| name.into_owned()).unwrap_or(name))
                    .filter(|name| archive_name(name))
                    .map(|name| title_from_name(&name))
                    .filter(|name| { // pack.zip / download.zip says nothing, use where it came from
                        !name.is_empty()
                            && !matches!(
                                name.to_lowercase().as_str(),
                                "pack" | "modpack" | "server" | "serverpack" | "server pack" | "download" | "file" | "files"
                            )
                    });
                let host = reqwest::Url::parse(url)
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_string))
                    .unwrap_or_default();

                Resolved {
                    title: name.clone().unwrap_or_else(|| format!("Pack from {host}")),
                    source: serde_json::json!({ "kind": "archive", "file": { "url": url } }), // panel never opens the link, the node downloads it during the install
                    origin: Origin {
                        provider: Some("link".into()),
                        name: Some(name.unwrap_or_else(|| format!("Pack from {host}"))),
                        release_name: Some(packs::short(&host, 120)),
                        ..Default::default()
                    },
                    slug: None,
                }
            }
            "profile" => {
                let code = shared
                    .or(data.code.as_deref())
                    .and_then(profile_code)
                    .ok_or_else(|| bad("That does not look like a CurseForge profile code or share link."))?;
                if settings.curseforge_key.is_empty() {
                    return Err(user_error(
                        "Profile codes need a CurseForge API key, and none is set in the Minecraft installer's settings.",
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .into());
                }

                Resolved {
                    title: "CurseForge profile".into(),
                    source: serde_json::json!({ "kind": "curseforge_profile", "code": code }),
                    origin: Origin {
                        provider: Some("curseforge_profile".into()),
                        name: Some("CurseForge profile".into()),
                        ..Default::default()
                    },
                    slug: None,
                }
            }
            _ => return Err(bad("Unknown kind of pack.").into()),
        };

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

        let request = Request {
            title: resolved.title,
            source: resolved.source,
            origin: serde_json::to_value(resolved.origin)?,
            remove,
            accept_eula: data.accept_eula,
            start_on_completion: data.start_on_completion,
            docker_image,
            auto_image: match_image,
            start,
            start_reset,
            pack: Some(PackRequest { slug: resolved.slug }),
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

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn names() {
            assert!(archive_name("packs/All the Mods 10-2.34.zip"));
            assert!(archive_name("Server-Files-1.0.TAR.GZ"));
            assert!(archive_name("pack.mrpack"));
            assert!(!archive_name("server.jar"));
            assert!(!archive_name("pack.rar"));
            assert_eq!(title_from_name("packs/All_the_Mods_10-2.34.zip"), "All the Mods 10-2.34");
            assert_eq!(title_from_name("Fabulously.Optimized-v6.mrpack"), "Fabulously.Optimized-v6");
            assert_eq!(title_from_name("ServerFiles.tar.gz"), "ServerFiles");
        }

        #[test]
        fn profile_codes() {
            assert_eq!(profile_code(" Ab3dEf9h "), Some("Ab3dEf9h"));
            assert_eq!(profile_code("https://www.curseforge.com/minecraft/share/Ab3dEf9h"), Some("Ab3dEf9h"));
            assert_eq!(profile_code("https://curseforge.com/minecraft/share/Ab3dEf9h/?x=1#top"), Some("Ab3dEf9h"));
            assert_eq!(share_link_code("https://www.curseforge.com/minecraft/share/Ab3dEf9h"), Some("Ab3dEf9h"));
            // only cf's own share page with a plain code
            assert_eq!(share_link_code("https://www.curseforge.com/minecraft/modpacks/all-the-mods-10"), None);
            assert_eq!(share_link_code("https://example.com/minecraft/share/Ab3dEf9h"), None);
            assert_eq!(share_link_code("https://www.curseforge.com.evil.example/minecraft/share/Ab3dEf9h"), None);
            assert_eq!(profile_code("https://example.com/minecraft/share/Ab3dEf9h"), None);
            assert_eq!(profile_code("https://www.curseforge.com/minecraft/share/../x"), None);
            assert_eq!(profile_code("abc"), None);
            assert_eq!(profile_code("has space"), None);
        }
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(list::route))
        .routes(routes!(install::route))
        .routes(routes!(search::route))
        .routes(routes!(page::route))
        .routes(routes!(releases::route))
        .routes(routes!(changelog::route))
        .with_state(state.clone())
}
