//! Minecraft Installer: installs server software (the Versions page) and modpacks, and
//! shows exactly which files an install removes before it runs. The Mods and Plugins pages
//! add, update, switch off and remove single mods and plugins on a server as it is.
//!
//! Where things are:
//! - `installer/` the script that does an install on a node (Python, standard library only)
//! - `script`     wraps that script and one install's plan for the node
//! - `install`    the order of an install: stop, move confirmed files to the trash, run the
//!   script, put the files back if it fails early
//! - `node`       the few things asked of a server's node
//! - `server_info` how a server starts, what is installed on it, what its folder holds
//! - `startup`    reads a start command (no I/O, with tests)
//! - `java`       which Java a version needs and which image has it (no I/O, with tests)
//! - `files`      sorts a server's files into kinds and checks removal lists (with tests)
//! - `mcjars`     the catalogue of server software
//! - `packs`      the modpack catalogues, and the CurseForge questions of install scripts
//! - `content`    single mods and plugins: the catalogues, what a server has, the changes
//! - `settings`   the installer's own settings
//! - `routes`     the API the pages and the settings form talk to

use indexmap::IndexMap;
use shared::{
    State,
    extensions::{
        Extension, ExtensionPermissionsBuilder, ExtensionRouteBuilder, index_html::IndexHtmlBuilder,
    },
    models::{
        EventEmittingModel,
        server::{Server, ServerEvent},
    },
    permissions::PermissionGroup,
};
use std::sync::Arc;

mod content;
mod files;
mod install;
mod java;
mod mcjars;
mod node;
mod packs;
mod routes;
mod script;
mod server_info;
mod settings;
mod startup;

const ADMIN_PREFIX: &str = "/extensions/com.foxomy.minecraft"; // own prefix so we never clash with the panel's routes or another extension
pub const LOOKUP_PATH: &str = "/api/minecraft-installer/lookup"; // not under /api/client or /api/remote on purpose, the script only has its ticket

#[derive(Default)]
pub struct ExtensionStruct {
    install_listener: Option<shared::events::EventHandlerHandle>, // keeps the install-finished listener alive
}

#[async_trait::async_trait]
impl Extension for ExtensionStruct {
    async fn initialize(&mut self, _state: State) {
        self.install_listener = Some(Server::register_event_handler( // if an install we started dies early, the trashed files go back (see install.rs)
            |state: State, event: Arc<ServerEvent>| async move {
                if let ServerEvent::InstallCompleted { server, successful } = &*event {
                    install::on_install_completed(state, server, *successful).await?;
                }

                Ok(())
            },
        ));
    }

    async fn initialize_router(
        &mut self,
        state: State,
        builder: ExtensionRouteBuilder,
    ) -> ExtensionRouteBuilder {
        builder
            .add_client_server_api_router(|router| router.nest("/minecraft", routes::server::router(&state))) // panel already checked login/api key + access to this server
            .add_admin_api_router(|router| router.nest(ADMIN_PREFIX, routes::admin::router(&state))) // admin only, panel checks that
            .add_global_router(|router| router.nest(LOOKUP_PATH, routes::lookup::router(&state))) // no login, the caller shows a running install's ticket
    }

    async fn initialize_index_html(
        &mut self,
        _state: State,
        builder: IndexHtmlBuilder,
    ) -> IndexHtmlBuilder {
        builder // only which pages are on + which eggs they're for go in the page, nothing else
            .add_variable("eggs", |app_settings| {
                let ours = app_settings.find_extension_settings::<settings::McSettings>()?;

                Ok(serde_json::json!(ours.eggs))
            })
            .add_variable("versions", |app_settings| {
                let ours = app_settings.find_extension_settings::<settings::McSettings>()?;

                Ok(serde_json::json!(ours.versions_enabled))
            })
            .add_variable("modpacks", |app_settings| {
                let ours = app_settings.find_extension_settings::<settings::McSettings>()?;

                Ok(serde_json::json!(ours.modpacks_enabled))
            })
            .add_variable("mods", |app_settings| {
                let ours = app_settings.find_extension_settings::<settings::McSettings>()?;

                Ok(serde_json::json!(ours.mods_enabled))
            })
            .add_variable("plugins", |app_settings| {
                let ours = app_settings.find_extension_settings::<settings::McSettings>()?;

                Ok(serde_json::json!(ours.plugins_enabled))
            });

        builder
    }

    async fn initialize_permissions(
        &mut self,
        _state: State,
        builder: ExtensionPermissionsBuilder,
    ) -> ExtensionPermissionsBuilder {
        builder
            .add_server_permission_group(
                "minecraft",
                PermissionGroup {
                    description: "Permissions for installing Minecraft server software, modpacks, mods and plugins.",
                    permissions: IndexMap::from([
                        (
                            "read",
                            "Allows viewing what is installed on the server and browsing server software, modpacks, mods and plugins.",
                        ),
                        (
                            "install",
                            "Allows installing server software and modpacks. The permission to reinstall the server is needed as well, and the permissions to delete files, start the server or change its image when an install does those.",
                        ),
                        (
                            "mods",
                            "Allows adding, updating, switching off and removing single mods and plugins. The matching file permissions are needed as well: create to add one, update to switch one on or off, delete to remove or replace one.",
                        ),
                    ]),
                },
            )
            .add_admin_permission_group(
                "minecraft",
                PermissionGroup {
                    description: "Permissions for the Minecraft installer's settings.",
                    permissions: IndexMap::from([(
                        "settings",
                        "Allows viewing and changing the Minecraft installer's settings, including the CurseForge API key.",
                    )]),
                },
            )
    }

    async fn settings_deserializer(
        &self,
        _state: State,
    ) -> shared::extensions::settings::ExtensionSettingsDeserializer {
        Arc::new(settings::McSettingsDeserializer)
    }
}
