// nothing about servers or customers in here. the cf key is stored encrypted and only the panel uses it, never sent to a browser or put in the node script

use compact_str::{CompactString, ToCompactString};
use serde::{Deserialize, Serialize};
use shared::extensions::settings::{
    ExtensionSettings, SettingsDeserializeExt, SettingsDeserializer, SettingsSerializeExt,
    SettingsSerializer,
};
use utoipa::ToSchema;

pub const DEFAULT_MCJARS_URL: &str = "https://mcjars.app";
pub const DEFAULT_INSTALLER_IMAGE: &str = "python:3.13-slim";
pub const DEFAULT_USER_AGENT: &str = "minecraft-server-installer"; // user agent when none is set

#[derive(ToSchema, Serialize, Deserialize, Clone, Debug)]
pub struct McSettings {
    /// Customers see the Versions page.
    pub versions_enabled: bool,
    /// Customers see the Modpacks page.
    pub modpacks_enabled: bool,
    /// Customers see the Mods page.
    pub mods_enabled: bool,
    /// Customers see the Plugins page.
    pub plugins_enabled: bool,
    /// SpigotMC on the Plugins page. Files come from a third party copy (see `content::spigot`) so it gets its own switch.
    pub spigot_enabled: bool,
    /// Eggs the pages are for. Empty = every egg that starts Java.
    pub eggs: Vec<uuid::Uuid>,

    /// Where the server software list comes from.
    pub mcjars_url: CompactString,
    /// Image the install script runs in. Needs Python 3.11+.
    pub installer_image: CompactString,
    /// User agent for download services. Empty = neutral default.
    pub user_agent: CompactString,
    /// CurseForge API key. Never sent to a browser or a node.
    pub curseforge_key: CompactString,

    /// Server software hidden from customers (mcjars names, e.g. `SPIGOT`).
    pub hidden_types: Vec<CompactString>,
    /// Modpack catalogues hidden from customers (`modrinth`, `curseforge`, `ftb`, `technic`, `voidswrath`).
    pub hidden_providers: Vec<CompactString>,
    /// Customers can install packs from a server file, a link or a CurseForge profile code.
    pub own_packs_enabled: bool,
    /// Panel address as nodes reach it, for the script's CurseForge lookups. Empty = the panel's own address from its settings.
    pub panel_url: CompactString,
    /// Client-only mod check for client packs: `normal`, `careful` (only mods that say so themselves or two sources agree on) or `off`.
    pub mod_check: CompactString,
    /// Mods the check never sets aside (mod ids, project names or file name patterns).
    pub mods_always_kept: Vec<CompactString>,
    /// Mods the check always sets aside.
    pub mods_always_removed: Vec<CompactString>,
    /// Lets installs delete for good on servers with the trash off. When off, those servers can only install without removing anything.
    pub allow_permanent_delete: bool,
}

impl Default for McSettings {
    fn default() -> Self {
        Self {
            versions_enabled: true,
            modpacks_enabled: true,
            mods_enabled: true,
            plugins_enabled: true,
            spigot_enabled: true,
            eggs: Vec::new(),
            mcjars_url: DEFAULT_MCJARS_URL.into(),
            installer_image: DEFAULT_INSTALLER_IMAGE.into(),
            user_agent: CompactString::default(),
            curseforge_key: CompactString::default(),
            hidden_types: Vec::new(),
            hidden_providers: Vec::new(),
            own_packs_enabled: true,
            panel_url: CompactString::default(),
            mod_check: "normal".into(),
            mods_always_kept: Vec::new(),
            mods_always_removed: Vec::new(),
            allow_permanent_delete: true,
        }
    }
}

pub fn acceptable_download_link(value: &str) -> bool { // https, public hostname, no creds. the panel itself never opens it
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    let public_name = url.domain().is_some_and(|name| {
        let name = name.trim_end_matches('.').to_ascii_lowercase();

        name.contains('.')
            && name != "localhost"
            && ![".localhost", ".local", ".internal", ".lan", ".home", ".localdomain"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
    });

    url.scheme() == "https"
        && public_name
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none_or(|port| port == 443)
        && value.len() <= 1000
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub fn acceptable_panel_url(value: &str) -> bool { // http(s), no creds, no query. can be private unlike everything else here since it's the admin's own
    value.len() <= 200
        && reqwest::Url::parse(value).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some_and(|host| !host.is_empty())
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
}

pub fn acceptable_mod_pattern(value: &str) -> bool { // mod id, project name, or a file name pattern with *
    (1..=100).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'*' | b'+' | b' '))
}

pub const MAX_EGGS: usize = 500; // max eggs you can pick for the pages

pub const MOD_CHECK_MODES: &[&str] = &["normal", "careful", "off"];

pub fn acceptable_https_url(value: &str) -> bool { // https://host[/path], no creds, query or fragment
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };

    let public_name = url.domain().is_some_and(|name| { // a hostname, never a bare ip, and nothing that only means localhost/lan since the panel fetches from here
        let name = name.trim_end_matches('.').to_ascii_lowercase();

        name.contains('.')
            && name != "localhost"
            && ![".localhost", ".local", ".internal", ".lan", ".home", ".localdomain"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
    });

    url.scheme() == "https"
        && public_name
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && value.len() <= 200
}

pub fn acceptable_image(value: &str) -> bool { // registry/path:tag or digest. trailing ~ = don't pull (has to exist already)
    let name = value.strip_suffix('~').unwrap_or(value);

    (2..=255).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/' | b':' | b'@'))
        && !name.contains("//")
        && !name.contains("..")
}

pub fn acceptable_user_agent(value: &str) -> bool { // printable ascii only, it goes in an http header
    value.len() <= 120 && value.bytes().all(|b| (0x20..0x7f).contains(&b))
}

pub fn acceptable_type_name(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

impl McSettings {
    pub fn sanitized(mut self) -> Self { // forces every value back into shape so a hand edited or broken settings row can't point the installer somewhere weird
        if !acceptable_https_url(&self.mcjars_url) {
            self.mcjars_url = DEFAULT_MCJARS_URL.into();
        }
        while self.mcjars_url.ends_with('/') {
            self.mcjars_url.pop();
        }
        if !acceptable_image(&self.installer_image) {
            self.installer_image = DEFAULT_INSTALLER_IMAGE.into();
        }
        if !acceptable_user_agent(&self.user_agent) {
            self.user_agent = CompactString::default();
        }
        self.hidden_types.retain(|name| acceptable_type_name(name));
        self.hidden_types.truncate(100);
        self.eggs.sort();
        self.eggs.dedup();
        self.eggs.truncate(MAX_EGGS);
        self.hidden_providers
            .retain(|name| crate::packs::Provider::parse(name).is_some());
        self.hidden_providers.dedup();
        if !self.panel_url.is_empty() && !acceptable_panel_url(&self.panel_url) {
            self.panel_url = CompactString::default();
        }
        while self.panel_url.ends_with('/') {
            self.panel_url.pop();
        }
        if !MOD_CHECK_MODES.contains(&self.mod_check.as_str()) {
            self.mod_check = "normal".into();
        }
        for list in [&mut self.mods_always_kept, &mut self.mods_always_removed] {
            list.retain(|pattern| acceptable_mod_pattern(pattern));
            list.truncate(200);
        }

        self
    }

    pub fn user_agent(&self) -> String {
        let name = self.user_agent.trim();

        if name.is_empty() {
            format!("{DEFAULT_USER_AGENT}/{}", env!("CARGO_PKG_VERSION"))
        } else {
            name.to_string()
        }
    }

    pub fn offered_on(&self, server: &shared::models::server::Server) -> bool { // admin picked eggs if any, otherwise any server whose start cmd (or one of its egg's) runs java
        if !self.eggs.is_empty() {
            return self.eggs.contains(&server.egg.uuid);
        }

        crate::startup::runs_java(&server.startup)
            || server
                .egg
                .startup_commands
                .values()
                .any(|command| crate::startup::runs_java(command))
    }

    pub fn type_hidden(&self, name: &str) -> bool {
        self.hidden_types.iter().any(|hidden| hidden == name)
    }

    pub fn provider_enabled(&self, provider: crate::packs::Provider) -> bool {
        !self.hidden_providers.iter().any(|hidden| hidden == provider.id())
    }

    pub fn mod_check_plan(&self) -> serde_json::Value { // what the script gets told about the mod check
        serde_json::json!({
            "mode": self.mod_check,
            "include": self.mods_always_kept,
            "exclude": self.mods_always_removed,
        })
    }
}

#[async_trait::async_trait]
impl SettingsSerializeExt for McSettings {
    async fn serialize(
        &self,
        serializer: SettingsSerializer,
    ) -> Result<SettingsSerializer, anyhow::Error> {
        Ok(serializer
            .write_raw_setting("versions_enabled", self.versions_enabled.to_compact_string())
            .write_raw_setting("modpacks_enabled", self.modpacks_enabled.to_compact_string())
            .write_raw_setting("mods_enabled", self.mods_enabled.to_compact_string())
            .write_raw_setting("plugins_enabled", self.plugins_enabled.to_compact_string())
            .write_raw_setting("spigot_enabled", self.spigot_enabled.to_compact_string())
            .write_raw_setting("mcjars_url", self.mcjars_url.clone())
            .write_raw_setting("installer_image", self.installer_image.clone())
            .write_raw_setting("user_agent", self.user_agent.clone())
            .write_raw_encrypted_setting("curseforge_key", self.curseforge_key.clone())
            .await?
            .write_serde_setting("hidden_types", &self.hidden_types)?
            .write_serde_setting("eggs", &self.eggs)?
            .write_serde_setting("hidden_providers", &self.hidden_providers)?
            .write_raw_setting("own_packs_enabled", self.own_packs_enabled.to_compact_string())
            .write_raw_setting("panel_url", self.panel_url.clone())
            .write_raw_setting("mod_check", self.mod_check.clone())
            .write_serde_setting("mods_always_kept", &self.mods_always_kept)?
            .write_serde_setting("mods_always_removed", &self.mods_always_removed)?
            .write_raw_setting(
                "allow_permanent_delete",
                self.allow_permanent_delete.to_compact_string(),
            ))
    }
}

pub struct McSettingsDeserializer;

#[async_trait::async_trait]
impl SettingsDeserializeExt for McSettingsDeserializer {
    async fn deserialize_boxed(
        &self,
        mut deserializer: SettingsDeserializer<'_>,
    ) -> Result<ExtensionSettings, anyhow::Error> {
        let defaults = McSettings::default(); // everything falls back to default, a missing or broken row must never stop the panel from starting

        fn parsed<T: std::str::FromStr>(
            deserializer: &mut SettingsDeserializer<'_>,
            key: &str,
            default: T,
        ) -> T {
            deserializer
                .take_raw_setting(key)
                .and_then(|value| value.parse().ok())
                .unwrap_or(default)
        }

        let curseforge_key = deserializer
            .read_raw_encrypted_setting("curseforge_key")
            .await
            .ok()
            .flatten()
            .unwrap_or_default();

        Ok(Box::new(
            McSettings {
                versions_enabled: parsed(
                    &mut deserializer,
                    "versions_enabled",
                    defaults.versions_enabled,
                ),
                modpacks_enabled: parsed(
                    &mut deserializer,
                    "modpacks_enabled",
                    defaults.modpacks_enabled,
                ),
                mods_enabled: parsed(&mut deserializer, "mods_enabled", defaults.mods_enabled),
                plugins_enabled: parsed(&mut deserializer, "plugins_enabled", defaults.plugins_enabled),
                spigot_enabled: parsed(&mut deserializer, "spigot_enabled", defaults.spigot_enabled),
                mcjars_url: deserializer
                    .take_raw_setting("mcjars_url")
                    .unwrap_or(defaults.mcjars_url),
                installer_image: deserializer
                    .take_raw_setting("installer_image")
                    .unwrap_or(defaults.installer_image),
                user_agent: deserializer
                    .take_raw_setting("user_agent")
                    .unwrap_or_default(),
                curseforge_key,
                hidden_types: deserializer
                    .read_serde_setting("hidden_types")
                    .unwrap_or_default(),
                eggs: deserializer.read_serde_setting("eggs").unwrap_or_default(),
                hidden_providers: deserializer
                    .read_serde_setting("hidden_providers")
                    .unwrap_or_default(),
                own_packs_enabled: parsed(
                    &mut deserializer,
                    "own_packs_enabled",
                    defaults.own_packs_enabled,
                ),
                panel_url: deserializer.take_raw_setting("panel_url").unwrap_or_default(),
                mod_check: deserializer
                    .take_raw_setting("mod_check")
                    .unwrap_or(defaults.mod_check),
                mods_always_kept: deserializer
                    .read_serde_setting("mods_always_kept")
                    .unwrap_or_default(),
                mods_always_removed: deserializer
                    .read_serde_setting("mods_always_removed")
                    .unwrap_or_default(),
                allow_permanent_delete: parsed(
                    &mut deserializer,
                    "allow_permanent_delete",
                    defaults.allow_permanent_delete,
                ),
            }
            .sanitized(),
        ))
    }
}

pub async fn current(state: &shared::State) -> Result<McSettings, anyhow::Error> { // a copy, safe to hold across awaits
    let settings = state.settings.get().await?;
    let ours: &McSettings = settings.find_extension_settings()?;

    Ok(ours.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert!(acceptable_https_url("https://mcjars.app"));
        assert!(acceptable_https_url("https://mirror.example.com/mcjars"));
        assert!(!acceptable_https_url("http://mcjars.app"));
        assert!(!acceptable_https_url("https://user:pw@mcjars.app"));
        assert!(!acceptable_https_url("https://mcjars.app/?x=1"));
        assert!(!acceptable_https_url("file:///etc/passwd"));
        assert!(!acceptable_https_url("https://127.0.0.1"));
        assert!(!acceptable_https_url("https://[::1]/"));
        assert!(!acceptable_https_url("https://169.254.169.254/latest"));
        assert!(!acceptable_https_url("https://localhost"));
        assert!(!acceptable_https_url("https://panel.localhost"));
        assert!(!acceptable_https_url("https://db.internal"));
        assert!(!acceptable_https_url("https://intranet"));
        assert!(!acceptable_https_url(""));
    }

    #[test]
    fn images() {
        assert!(acceptable_image("python:3.13-slim"));
        assert!(acceptable_image("ghcr.io/example/installer:latest~"));
        assert!(acceptable_image("registry.example.com:5000/a/b@sha256:abcdef"));
        assert!(!acceptable_image("python 3"));
        assert!(!acceptable_image("-v /:/host python"));
        assert!(!acceptable_image("a;rm -rf /"));
        assert!(!acceptable_image(""));
    }

    #[test]
    fn damaged_values_fall_back() {
        let settings = McSettings {
            mcjars_url: "http://evil.example/".into(),
            installer_image: "$(reboot)".into(),
            user_agent: "bad\r\nX-Injected: 1".into(),
            hidden_types: vec!["SPIGOT".into(), "../x".into()],
            ..Default::default()
        }
        .sanitized();

        assert_eq!(settings.mcjars_url, DEFAULT_MCJARS_URL);
        assert_eq!(settings.installer_image, DEFAULT_INSTALLER_IMAGE);
        assert!(settings.user_agent.is_empty());
        assert_eq!(settings.hidden_types, vec![CompactString::from("SPIGOT")]);
    }

    #[test]
    fn modpack_settings_fall_back_too() {
        let settings = McSettings {
            hidden_providers: vec!["technic".into(), "nope".into()],
            panel_url: "ftp://panel.example".into(),
            mod_check: "sometimes".into(),
            mods_always_kept: vec!["jei".into(), "bad\nname".into(), "$(x)".into()],
            ..Default::default()
        }
        .sanitized();

        assert_eq!(settings.hidden_providers, vec![CompactString::from("technic")]);
        assert!(settings.panel_url.is_empty());
        assert_eq!(settings.mod_check, "normal");
        assert_eq!(settings.mods_always_kept, vec![CompactString::from("jei")]);
        assert!(!settings.provider_enabled(crate::packs::Provider::Technic));
        assert!(settings.provider_enabled(crate::packs::Provider::Modrinth));
    }

    #[test]
    fn links_and_the_panel_address() {
        assert!(acceptable_download_link("https://www.dropbox.com/s/abc/Server.zip?dl=0"));
        assert!(acceptable_download_link("https://example.com/files/pack.zip"));
        assert!(!acceptable_download_link("http://example.com/pack.zip"));
        assert!(!acceptable_download_link("https://10.0.0.5/pack.zip"));
        assert!(!acceptable_download_link("https://[::1]/pack.zip"));
        assert!(!acceptable_download_link("https://localhost/pack.zip"));
        assert!(!acceptable_download_link("https://nas.local/pack.zip"));
        assert!(!acceptable_download_link("https://user:pw@example.com/pack.zip"));
        assert!(!acceptable_download_link("https://example.com:8443/pack.zip"));
        assert!(!acceptable_download_link("https://example.com/pack .zip"));
        assert!(!acceptable_download_link("file:///etc/passwd"));

        assert!(acceptable_panel_url("https://panel.example.com"));
        assert!(acceptable_panel_url("http://10.0.0.2:8000"));
        assert!(acceptable_panel_url("http://web:8000"));
        assert!(!acceptable_panel_url("https://user:pw@panel.example.com"));
        assert!(!acceptable_panel_url("https://panel.example.com/?x=1"));
        assert!(!acceptable_panel_url("panel.example.com"));
    }
}
