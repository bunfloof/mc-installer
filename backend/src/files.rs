// sorting is by name only and just picks which boxes start ticked. the customer decides and we only ever remove what comes back in the confirmed list

use serde::Serialize;
use utoipa::ToSchema;

pub const RESERVED: &[&str] = &[".mcinstaller", ".trash"]; // ours/the panel's, never listed or removable

#[derive(ToSchema, Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Server jars, `libraries`, start scripts.
    Software,
    /// Mods, plugins and their configs.
    Mods,
    /// Worlds.
    World,
    /// server.properties, player lists and such.
    Settings,
    /// Logs and crash reports.
    Logs,
    /// Anything else.
    Other,
}

const SOFTWARE_FOLDERS: &[&str] = &["libraries", "versions", "bundler", "cache", ".fabric", ".quilt", ".mixin.out"];
const SOFTWARE_FILES: &[&str] = &[
    "unix_args.txt",
    "win_args.txt",
    ".serverjar",
    "version_history.json",
    "run.sh",
    "run.bat",
    "start.sh",
    "start.bat",
    "startserver.sh",
    "startserver.bat",
    "ServerStart.sh",
    "ServerStart.bat",
    "launch.sh",
    "launch.bat",
    "variables.txt",
    "server-setup-config.yaml",
    "quilt-server-launcher.properties",
    "fabric-server-launcher.properties",
];
const MOD_FOLDERS: &[&str] = &[
    "mods",
    "plugins",
    "coremods",
    "config",
    "defaultconfigs",
    "kubejs",
    "scripts",
    "resources",
    "resourcepacks",
    "shaderpacks",
    "datapacks",
    "global_packs",
    "global_data_packs",
    "global_resource_packs",
    "openloader",
    "patchouli_books",
    "packmenu",
    "fancymenu_data",
    "local",
    "modernfix",
    "moonlight-global-datapacks",
    "structures",
    "schematics",
    "tacz",
    "journeymap",
    "serverconfig",
];
const WORLD_FOLDERS: &[&str] = &["world", "world_nether", "world_the_end", "DIM-1", "DIM1"];
const SETTINGS_FILES: &[&str] = &[
    "server.properties",
    "eula.txt",
    "ops.json",
    "whitelist.json",
    "banned-players.json",
    "banned-ips.json",
    "usercache.json",
    "server-icon.png",
    "user_jvm_args.txt",
    "ops.txt",
    "white-list.txt",
    "banned-players.txt",
    "banned-ips.txt",
    "bukkit.yml",
    "spigot.yml",
    "paper.yml",
    "purpur.yml",
    "pufferfish.yml",
    "commands.yml",
    "help.yml",
    "permissions.yml",
    "wepif.yml",
    "velocity.toml",
    "forwarding.secret",
    "config.yml",
    "waterfall.yml",
    "locations.yml",
    "modules.yml",
];
const LOG_FOLDERS: &[&str] = &["logs", "crash-reports", "debug"];

pub fn classify(name: &str, directory: bool, world_names: &[String]) -> Kind { // world_names come from server.properties or folders with a level.dat
    let lower = name.to_ascii_lowercase();

    if directory {
        if WORLD_FOLDERS.contains(&name) || world_names.iter().any(|world| world == name) {
            return Kind::World;
        }
        if SOFTWARE_FOLDERS.contains(&name) {
            return Kind::Software;
        }
        if MOD_FOLDERS.contains(&lower.as_str()) {
            return Kind::Mods;
        }
        if LOG_FOLDERS.contains(&lower.as_str()) {
            return Kind::Logs;
        }
        return Kind::Other;
    }

    if SETTINGS_FILES.contains(&name) {
        return Kind::Settings;
    }
    if SOFTWARE_FILES.contains(&name) || lower.ends_with(".jar") {
        return Kind::Software;
    }
    if lower.ends_with(".log") || lower.ends_with(".log.gz") || lower.starts_with("hs_err_pid") {
        return Kind::Logs;
    }

    Kind::Other
}

pub fn is_reserved(path: &str) -> bool {
    let first = path.split('/').next().unwrap_or_default();

    RESERVED.contains(&first)
}

pub fn clean_path(value: &str) -> Option<String> { // relative, / separators, no . or .., no reserved dirs, no control chars
    if value.is_empty() || value.len() > 1000 || value.contains('\\') {
        return None;
    }
    if value.chars().any(|c| c.is_control()) {
        return None;
    }

    let trimmed = value.trim_end_matches('/');
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return None;
    }

    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.len() > 255 {
            return None;
        }
        parts.push(part);
    }

    let cleaned = parts.join("/");
    if is_reserved(&cleaned) {
        return None;
    }

    Some(cleaned)
}

pub fn clean_removals(paths: &[String]) -> Result<Vec<String>, String> { // also drops dupes and anything a parent in the list already covers
    let mut cleaned = Vec::with_capacity(paths.len());
    for path in paths {
        match clean_path(path) {
            Some(path) => cleaned.push(path),
            None => return Err(path.clone()),
        }
    }

    cleaned.sort();
    cleaned.dedup();

    let mut result: Vec<String> = Vec::with_capacity(cleaned.len());
    for path in cleaned {
        let covered = result
            .iter()
            .any(|kept| path.len() > kept.len() && path.starts_with(kept.as_str()) && path.as_bytes()[kept.len()] == b'/');
        if !covered {
            result.push(path);
        }
    }

    Ok(result)
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub directory: bool,
    /// Bytes. Folders count everything inside.
    pub size: u64,
    pub modified: chrono::DateTime<chrono::Utc>,
    #[schema(inline)]
    pub kind: Kind,
}

pub fn level_name(properties: &str) -> Option<String> { // only if it's a plain folder name
    properties
        .lines()
        .filter_map(|line| line.trim().strip_prefix("level-name"))
        .filter_map(|rest| rest.trim_start().strip_prefix('='))
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty() && clean_path(value).is_some_and(|clean| !clean.contains('/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_a_typical_server() {
        let worlds = vec!["survival".to_string()];
        let cases = [
            ("world", true, Kind::World),
            ("world_nether", true, Kind::World),
            ("survival", true, Kind::World),
            ("mods", true, Kind::Mods),
            ("config", true, Kind::Mods),
            ("plugins", true, Kind::Mods),
            ("kubejs", true, Kind::Mods),
            ("libraries", true, Kind::Software),
            ("versions", true, Kind::Software),
            (".fabric", true, Kind::Software),
            ("logs", true, Kind::Logs),
            ("crash-reports", true, Kind::Logs),
            ("backups", true, Kind::Other),
            ("my stuff", true, Kind::Other),
            ("server.jar", false, Kind::Software),
            ("forge-1.20.1-47.2.0-shim.jar", false, Kind::Software),
            ("unix_args.txt", false, Kind::Software),
            ("run.sh", false, Kind::Software),
            ("user_jvm_args.txt", false, Kind::Settings),
            ("server.properties", false, Kind::Settings),
            ("ops.json", false, Kind::Settings),
            ("whitelist.json", false, Kind::Settings),
            ("eula.txt", false, Kind::Settings),
            ("server-icon.png", false, Kind::Settings),
            ("installer.log", false, Kind::Logs),
            ("hs_err_pid71.log", false, Kind::Logs),
            ("notes.txt", false, Kind::Other),
            ("mods", false, Kind::Other), // a file named like a folder isn't that folder
            ("world", false, Kind::Other),
        ];

        for (name, directory, kind) in cases {
            assert_eq!(classify(name, directory, &worlds), kind, "{name}");
        }
    }

    #[test]
    fn removal_paths() {
        assert_eq!(clean_path("mods").as_deref(), Some("mods"));
        assert_eq!(clean_path("mods/").as_deref(), Some("mods"));
        assert_eq!(clean_path("mods/a b.jar").as_deref(), Some("mods/a b.jar"));
        for bad in [
            "",
            "/",
            "/etc/passwd",
            "..",
            "mods/../../x",
            "./mods",
            "mods//x",
            "a\\b",
            "a\nb",
            ".trash",
            ".trash/x",
            ".mcinstaller/state.json",
        ] {
            assert_eq!(clean_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn removal_lists() {
        let cleaned = clean_removals(&[
            "mods/a.jar".into(),
            "world".into(),
            "mods".into(),
            "world".into(),
            "modsx".into(),
            "mods/sub/b.jar".into(),
        ])
        .unwrap();
        assert_eq!(cleaned, vec!["mods", "modsx", "world"]);

        assert_eq!(
            clean_removals(&["world".into(), "../other".into()]),
            Err("../other".to_string())
        );
    }

    #[test]
    fn level_names() {
        assert_eq!(level_name("motd=x\nlevel-name=survival\n").as_deref(), Some("survival"));
        assert_eq!(level_name("level-name = My World \r\n").as_deref(), Some("My World"));
        assert_eq!(level_name("level-name=../other"), None);
        assert_eq!(level_name("level-name=a/b"), None);
        assert_eq!(level_name("level-name="), None);
        assert_eq!(level_name("#level-name=x"), None);
    }
}
