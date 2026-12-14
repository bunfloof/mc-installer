use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod get {
    use super::super::READ;
    use crate::server_info::{self, ListedEntry, Purpose};
    use axum::extract::Query;
    use serde::{Deserialize, Serialize};
    use shared::{
        ApiError, GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Deserialize)]
    pub struct Params {
        #[serde(default)]
        #[schema(inline)]
        purpose: Purpose,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        entries: Vec<ListedEntry>,
        /// Only the first 500 entries get listed.
        truncated: bool,
        /// Removed files go to the trash and can be restored.
        trash: bool,
        /// Trash retention in seconds.
        trash_retention: Option<u64>,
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
        (
            "purpose" = Purpose, Query,
            description = "What is about to be installed: `software` or `modpack`",
        ),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        mut server: GetServer,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_server_permission(READ)?;
        permissions.has_server_permission("files.read")?;
        super::super::limit(&state, "files", server.uuid, 40).await?;

        let settings = crate::settings::current(&state).await?;
        let start = server_info::start_of(&state, &settings, &server).await.ok();
        let client = crate::node::client(&state, &server).await?;
        let listing = server_info::listing(&client, &mut server, start.as_ref(), params.purpose).await?;

        let retention = crate::install::trash_retention(&state, &server).await?;

        ApiResponse::new_serialized(Response {
            entries: listing.entries,
            truncated: listing.truncated,
            trash: retention.is_some(),
            trash_retention: retention,
        })
        .ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get::route))
        .with_state(state.clone())
}
