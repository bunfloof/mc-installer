// panel already checked admin (or admin api key), each route also checks our own admin permission

use crate::settings::{self, McSettings};
use axum::http::StatusCode;
use garde::Validate;
use serde::{Deserialize, Serialize};
use shared::{
    ApiError, GetState, State,
    models::{admin_activity::GetAdminActivityLogger, nest_egg::NestEgg, user::GetPermissionManager},
    response::{ApiResponse, ApiResponseResult},
};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

const PERMISSION: &str = "minecraft.settings";

#[derive(ToSchema, Serialize)]
struct SettingsView {
    versions_enabled: bool,
    modpacks_enabled: bool,
    mods_enabled: bool,
    plugins_enabled: bool,
    spigot_enabled: bool,
    /// Server types the pages are for. Empty = every egg that starts Java.
    eggs: Vec<uuid::Uuid>,
    mcjars_url: String,
    installer_image: String,
    user_agent: String,
    /// Used as the user agent when `user_agent` is empty.
    default_user_agent: String,
    /// Whether a CurseForge key is stored. The key itself never gets sent back.
    curseforge_key_set: bool,
    hidden_types: Vec<String>,
    allow_permanent_delete: bool,
    hidden_providers: Vec<String>,
    own_packs_enabled: bool,
    panel_url: String,
    /// The panel's own address, used for nodes while `panel_url` is empty.
    default_panel_url: String,
    mod_check: String,
    mods_always_kept: Vec<String>,
    mods_always_removed: Vec<String>,
}

impl SettingsView {
    fn new(settings: &McSettings, default_panel_url: &str) -> Self {
        Self {
            default_panel_url: default_panel_url.trim_end_matches('/').to_string(),
            ..Self::from(settings)
        }
    }
}

impl From<&McSettings> for SettingsView {
    fn from(settings: &McSettings) -> Self {
        Self {
            versions_enabled: settings.versions_enabled,
            modpacks_enabled: settings.modpacks_enabled,
            mods_enabled: settings.mods_enabled,
            plugins_enabled: settings.plugins_enabled,
            spigot_enabled: settings.spigot_enabled,
            eggs: settings.eggs.clone(),
            mcjars_url: settings.mcjars_url.to_string(),
            installer_image: settings.installer_image.to_string(),
            user_agent: settings.user_agent.to_string(),
            default_user_agent: format!("{}/{}", settings::DEFAULT_USER_AGENT, env!("CARGO_PKG_VERSION")),
            curseforge_key_set: !settings.curseforge_key.is_empty(),
            hidden_types: settings.hidden_types.iter().map(|name| name.to_string()).collect(),
            allow_permanent_delete: settings.allow_permanent_delete,
            hidden_providers: settings.hidden_providers.iter().map(|name| name.to_string()).collect(),
            own_packs_enabled: settings.own_packs_enabled,
            panel_url: settings.panel_url.to_string(),
            default_panel_url: String::new(),
            mod_check: settings.mod_check.to_string(),
            mods_always_kept: settings.mods_always_kept.iter().map(|name| name.to_string()).collect(),
            mods_always_removed: settings.mods_always_removed.iter().map(|name| name.to_string()).collect(),
        }
    }
}

mod get {
    use super::*;

    #[derive(ToSchema, Serialize)]
    struct TypeName {
        id: String,
        name: String,
        group: String,
    }

    #[derive(ToSchema, Serialize)]
    struct EggChoice {
        uuid: uuid::Uuid,
        name: String,
        /// The nest it's under.
        nest: String,
        /// Whether any of its start commands runs Java.
        java: bool,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        settings: SettingsView,
        /// Every egg on the panel, for the server type picker.
        #[schema(inline)]
        eggs: Vec<EggChoice>,
        /// Every software type the catalogue lists, for the "hidden" picker. Empty if the catalogue is down.
        #[schema(inline)]
        types: Vec<TypeName>,
        /// Every modpack catalogue, for the "hidden" picker.
        #[schema(inline)]
        providers: Vec<crate::packs::Choice>,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
    ))]
    pub async fn route(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
        permissions.has_admin_permission(PERMISSION)?;

        let current = settings::current(&state).await?;
        let everything = McSettings {
            hidden_types: Vec::new(),
            ..current.clone()
        };
        let types = crate::mcjars::types(&state, &everything)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|kind| TypeName {
                id: kind.id,
                name: kind.name,
                group: kind.group,
            })
            .collect();

        let panel_url = state.settings.get().await?.app.url.to_string();

        let mut eggs = Vec::new();
        for egg in NestEgg::all(&state.database).await? {
            let nest = egg
                .nest
                .fetch_cached(&state.database)
                .await
                .map(|nest| nest.name.to_string())
                .unwrap_or_default();

            eggs.push(EggChoice {
                uuid: egg.uuid,
                name: egg.name.to_string(),
                nest,
                java: egg
                    .startup_commands
                    .values()
                    .any(|command| crate::startup::runs_java(command)),
            });
        }
        eggs.sort_by(|a, b| (a.nest.as_str(), a.name.as_str()).cmp(&(b.nest.as_str(), b.name.as_str())));

        ApiResponse::new_serialized(Response {
            settings: SettingsView::new(&current, &panel_url),
            eggs,
            types,
            providers: crate::packs::Provider::ALL
                .into_iter()
                .map(|provider| crate::packs::Choice {
                    id: provider.id().into(),
                    name: provider.name().into(),
                })
                .collect(),
        })
        .ok()
    }
}

mod put {
    use super::*;

    fn validate_url(value: &str, _context: &()) -> garde::Result {
        if settings::acceptable_https_url(value) {
            Ok(())
        } else {
            Err(garde::Error::new(
                "must be an https address with a public host name, and without a login, a query or a fragment",
            ))
        }
    }

    fn validate_image(value: &str, _context: &()) -> garde::Result {
        if settings::acceptable_image(value) {
            Ok(())
        } else {
            Err(garde::Error::new("is not a container image name"))
        }
    }

    fn validate_user_agent(value: &str, _context: &()) -> garde::Result {
        if settings::acceptable_user_agent(value) {
            Ok(())
        } else {
            Err(garde::Error::new("may hold up to 120 plain characters"))
        }
    }

    fn validate_key(value: &Option<String>, _context: &()) -> garde::Result {
        match value.as_deref() {
            None | Some("") => Ok(()),
            Some(key) if (20..=200).contains(&key.len()) && key.bytes().all(|b| (0x21..0x7f).contains(&b)) => { // cf keys are bcrypt-ish, printable ascii and no spaces
                Ok(())
            }
            Some(_) => Err(garde::Error::new("does not look like a CurseForge API key")),
        }
    }

    fn validate_types(value: &[String], _context: &()) -> garde::Result {
        if value.len() <= 100 && value.iter().all(|name| settings::acceptable_type_name(name)) {
            Ok(())
        } else {
            Err(garde::Error::new("holds a name that is not a server software name"))
        }
    }

    fn validate_providers(value: &[String], _context: &()) -> garde::Result {
        if value.len() <= 20 && value.iter().all(|name| crate::packs::Provider::parse(name).is_some()) {
            Ok(())
        } else {
            Err(garde::Error::new("holds a name that is not a modpack catalogue"))
        }
    }

    fn validate_panel_url(value: &str, _context: &()) -> garde::Result {
        if value.is_empty() || settings::acceptable_panel_url(value) {
            Ok(())
        } else {
            Err(garde::Error::new(
                "must be the panel's address as nodes reach it (http or https, without a login or a query), or empty",
            ))
        }
    }

    fn validate_mod_check(value: &str, _context: &()) -> garde::Result {
        if settings::MOD_CHECK_MODES.contains(&value) {
            Ok(())
        } else {
            Err(garde::Error::new("must be normal, careful or off"))
        }
    }

    fn validate_mods(value: &[String], _context: &()) -> garde::Result {
        if value.len() <= 200 && value.iter().all(|name| settings::acceptable_mod_pattern(name)) {
            Ok(())
        } else {
            Err(garde::Error::new(
                "may hold up to 200 mod ids or file name patterns (letters, digits, . _ - + and * only)",
            ))
        }
    }

    #[derive(ToSchema, Validate, Deserialize)]
    pub struct Payload {
        #[garde(skip)]
        versions_enabled: bool,
        #[garde(skip)]
        modpacks_enabled: bool,
        #[garde(skip)]
        #[serde(default = "yes")]
        mods_enabled: bool,
        #[garde(skip)]
        #[serde(default = "yes")]
        plugins_enabled: bool,
        #[garde(skip)]
        #[serde(default = "yes")]
        spigot_enabled: bool,
        /// Server types the pages are for. Missing or empty = every egg that starts Java.
        #[garde(length(max = settings::MAX_EGGS))]
        #[serde(default)]
        eggs: Vec<uuid::Uuid>,
        #[garde(custom(validate_url))]
        mcjars_url: String,
        #[garde(custom(validate_image))]
        installer_image: String,
        #[garde(custom(validate_user_agent))]
        user_agent: String,
        /// Missing or `null` keeps the stored key, empty removes it, anything else replaces it.
        #[garde(custom(validate_key))]
        curseforge_key: Option<String>,
        #[garde(custom(validate_types))]
        hidden_types: Vec<String>,
        #[garde(skip)]
        allow_permanent_delete: bool,
        #[garde(custom(validate_providers))]
        #[serde(default)]
        hidden_providers: Vec<String>,
        #[garde(skip)]
        #[serde(default = "yes")]
        own_packs_enabled: bool,
        #[garde(custom(validate_panel_url))]
        #[serde(default)]
        panel_url: String,
        #[garde(custom(validate_mod_check))]
        #[serde(default = "normal")]
        mod_check: String,
        #[garde(custom(validate_mods))]
        #[serde(default)]
        mods_always_kept: Vec<String>,
        #[garde(custom(validate_mods))]
        #[serde(default)]
        mods_always_removed: Vec<String>,
    }

    fn yes() -> bool {
        true
    }

    fn normal() -> String {
        "normal".into()
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        settings: SettingsView,
    }

    #[utoipa::path(put, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        activity_logger: GetAdminActivityLogger,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        permissions.has_admin_permission(PERMISSION)?;

        if let Err(errors) = shared::utils::validate_data(&data) {
            return ApiResponse::new_serialized(ApiError::new_strings_value(errors))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        let mut settings = state.settings.get_mut().await?;
        let ours: &mut McSettings = settings.find_mut_extension_settings()?;

        let key_changed = data.curseforge_key.is_some();
        ours.versions_enabled = data.versions_enabled;
        ours.modpacks_enabled = data.modpacks_enabled;
        ours.mods_enabled = data.mods_enabled;
        ours.plugins_enabled = data.plugins_enabled;
        ours.spigot_enabled = data.spigot_enabled;
        ours.eggs = data.eggs;
        ours.mcjars_url = data.mcjars_url.trim_end_matches('/').into();
        ours.installer_image = data.installer_image.as_str().into();
        ours.user_agent = data.user_agent.trim().into();
        if let Some(key) = data.curseforge_key {
            ours.curseforge_key = key.into();
        }
        ours.hidden_types = data.hidden_types.iter().map(|name| name.as_str().into()).collect();
        ours.allow_permanent_delete = data.allow_permanent_delete;
        ours.hidden_providers = data.hidden_providers.iter().map(|name| name.as_str().into()).collect();
        ours.own_packs_enabled = data.own_packs_enabled;
        ours.panel_url = data.panel_url.trim().trim_end_matches('/').into();
        ours.mod_check = data.mod_check.as_str().into();
        ours.mods_always_kept = data.mods_always_kept.iter().map(|name| name.trim().into()).collect();
        ours.mods_always_removed = data.mods_always_removed.iter().map(|name| name.trim().into()).collect();
        *ours = ours.clone().sanitized();

        let saved = ours.clone();
        settings.save().await?;

        activity_logger
            .log(
                "minecraft-installer:settings",
                serde_json::json!({
                    "versions_enabled": saved.versions_enabled,
                    "modpacks_enabled": saved.modpacks_enabled,
                    "mods_enabled": saved.mods_enabled,
                    "plugins_enabled": saved.plugins_enabled,
                    "spigot_enabled": saved.spigot_enabled,
                    "eggs": saved.eggs,
                    "mcjars_url": saved.mcjars_url,
                    "installer_image": saved.installer_image,
                    "user_agent": saved.user_agent,
                    "curseforge_key_changed": key_changed, // never the key, just that it changed
                    "hidden_types": saved.hidden_types,
                    "allow_permanent_delete": saved.allow_permanent_delete,
                    "hidden_providers": saved.hidden_providers,
                    "own_packs_enabled": saved.own_packs_enabled,
                    "panel_url": saved.panel_url,
                    "mod_check": saved.mod_check,
                    "mods_always_kept": saved.mods_always_kept,
                    "mods_always_removed": saved.mods_always_removed,
                }),
            )
            .await;

        let panel_url = state.settings.get().await?.app.url.to_string();

        ApiResponse::new_serialized(Response {
            settings: SettingsView::new(&saved, &panel_url),
        })
        .ok()
    }
}

mod check_key {
    use super::*;

    #[derive(ToSchema, Serialize)]
    struct Response {
        /// CurseForge accepted the stored key.
        works: bool,
        /// Otherwise what went wrong.
        problem: Option<String>,
    }

    /// Sends CurseForge one small request with the stored key. The key never ends up in the response.
    #[utoipa::path(post, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
    ))]
    pub async fn route(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
        permissions.has_admin_permission(PERMISSION)?;
        state
            .cache
            .ratelimit("minecraft_installer/check-key", 10, 60, "admin")
            .await?;

        let current = settings::current(&state).await?;
        let response = if current.curseforge_key.is_empty() {
            Response {
                works: false,
                problem: Some("No key is stored.".into()),
            }
        } else {
            match crate::packs::curseforge::check_key(&current).await {
                Ok(()) => Response {
                    works: true,
                    problem: None,
                },
                Err(error) => Response {
                    works: false,
                    problem: Some(
                        error
                            .downcast_ref::<shared::response::DisplayError>()
                            .map(|_| error.to_string())
                            .unwrap_or_else(|| "CurseForge could not be asked.".into()),
                    ),
                },
            }
        };

        ApiResponse::new_serialized(response).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .nest(
            "/settings",
            OpenApiRouter::new()
                .routes(routes!(get::route))
                .routes(routes!(put::route))
                .with_state(state.clone()),
        )
        .nest(
            "/curseforge-key-check",
            OpenApiRouter::new()
                .routes(routes!(check_key::route))
                .with_state(state.clone()),
        )
        .with_state(state.clone())
}
