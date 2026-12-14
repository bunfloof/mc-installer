// no login here on purpose. the caller shows a ticket made for one install (see packs::resolve) and only gets curseforge file info back, nothing about the panel, servers or users

use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod post {
    use crate::packs::resolve;
    use axum::http::StatusCode;
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Deserialize)]
    pub struct Payload {
        ticket: String,
        /// `files` or `fingerprints`.
        action: String,
        /// For `files`: [project id, file id] pairs.
        #[serde(default)]
        files: Vec<[u64; 2]>,
        /// For `fingerprints`: CurseForge's own checksums of the mod files.
        #[serde(default)]
        fingerprints: Vec<u64>,
    }

    #[utoipa::path(post, path = "/", responses(
        (status = OK, body = serde_json::Value),
        (status = BAD_REQUEST, body = ApiError),
        (status = FORBIDDEN, body = ApiError),
        (status = TOO_MANY_REQUESTS, body = ApiError),
        (status = BAD_GATEWAY, body = ApiError),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        ip: shared::GetIp,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        state // guessing tickets is hopeless anyway, and slow
            .cache
            .ratelimit("minecraft_installer/lookup", 120, 60, ip.to_string())
            .await?;

        let Some(server) = resolve::server_of(&state, &data.ticket).await else {
            return ApiResponse::error("This install's ticket is not valid (any more).")
                .with_status(StatusCode::FORBIDDEN)
                .ok();
        };
        state
            .cache
            .ratelimit(
                "minecraft_installer/lookup-ticket",
                resolve::QUESTIONS_PER_TICKET,
                6 * 60 * 60,
                &data.ticket,
            )
            .await?;

        let settings = crate::settings::current(&state).await?;
        let answer = match data.action.as_str() { // counts toward the server's share of catalogue requests
            "files" => crate::packs::for_server(server, resolve::files(&settings, &data.files)).await?,
            "fingerprints" => {
                crate::packs::for_server(server, resolve::fingerprints(&settings, &data.fingerprints)).await?
            }
            _ => {
                return ApiResponse::error("Unknown question.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
        };

        ApiResponse::new_serialized(answer).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(post::route))
        .with_state(state.clone())
}
