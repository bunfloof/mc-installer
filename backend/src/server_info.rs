use crate::{
    files::{self, Entry, Kind},
    install::{REPORT_FILE, Report, STATE_FILE},
    mcjars::{self, Identified},
    node,
    settings::McSettings,
    startup::{self, Decision, Standard, StartPlan, StartProblem},
};
use serde::{Deserialize, Serialize};
use shared::{
    State,
    models::{server::Server, server_variable::ServerVariable},
};
use std::collections::HashMap;
use utoipa::ToSchema;
use wings_api::client::WingsClient;

pub const MAX_ENTRIES: u64 = 500; // max top level entries an install dialog lists

pub fn standard_commands(server: &Server) -> Vec<Standard> { // in the egg's order
    server
        .egg
        .startup_commands
        .iter()
        .map(|(name, command)| Standard {
            name: name.to_string(),
            command: command.to_string(),
        })
        .collect()
}

pub async fn start_of(state: &State, settings: &McSettings, server: &Server) -> Result<StartPlan, StartProblem> { // files an install has to leave alone (see start_decision)
    start_decision(state, settings, server).await.map(|decision| decision.plan)
}

pub async fn start_decision(state: &State, settings: &McSettings, server: &Server) -> Result<Decision, StartProblem> { // reads the start cmd + the egg's cmds and vars, works out which files an install has to leave and whether the server goes back to a standard start cmd
    if !settings.eggs.is_empty() && !settings.eggs.contains(&server.egg.uuid) {
        return Err(StartProblem::NotOffered);
    }

    let variables: HashMap<String, String> =
        ServerVariable::all_by_server_uuid_egg_uuid(&state.database, server.uuid, server.egg.uuid)
            .await
            .map(|variables| {
                variables
                    .into_iter()
                    .map(|variable| (variable.variable.env_variable.to_string(), variable.value.to_string()))
                    .collect()
            })
            .unwrap_or_default();

    startup::decide(&server.startup, &standard_commands(server), &variables)
}

/// Where an install came from. The panel writes it into the plan, it's read back from the server's record for display only.
#[derive(ToSchema, Serialize, Deserialize, Clone, Default, Debug)]
pub struct Origin {
    /// `mcjars`, `curseforge`, `modrinth`, `ftb`, `technic`, `voidswrath`, `upload`, ...
    #[serde(default)]
    pub provider: Option<String>,
    /// mcjars software name (`PAPER`), for software installs.
    #[serde(default)]
    pub software: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub build: Option<i64>,
    /// Pack id and version id at the provider, for modpacks.
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub release: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub release_name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// The start command from before, if the install reset it to a standard one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_before: Option<String>,
}

/// The record the install script leaves in `.mcinstaller/state.json`.
#[derive(ToSchema, Serialize, Deserialize, Clone, Default, Debug)]
pub struct Installed {
    /// `software` or `modpack`.
    #[serde(default)]
    pub kind: Option<String>,
    /// Modpacks: how many mods the install left in the mods folder.
    #[serde(default)]
    pub mods: Option<u32>,
    /// Modpacks: whether the mods got checked for client-only ones (they don't when the pack's own server files were used).
    #[serde(default)]
    pub mods_checked: Option<bool>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub minecraft: Option<String>,
    #[serde(default)]
    pub loader: Option<String>,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub java: Option<u32>,
    /// The command line the install set the server up for.
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub installed_at: Option<String>,
    #[serde(default)]
    #[schema(inline)]
    pub origin: Origin,
}

#[derive(Deserialize)]
struct StateFile {
    #[serde(default)]
    installed: Option<Installed>,
}

fn line(text: Option<String>, limit: usize) -> Option<String> {
    text.map(|text| text.chars().filter(|c| !c.is_control()).take(limit).collect::<String>())
        .filter(|text| !text.is_empty())
}

impl Installed {
    fn bounded(self) -> Self { // customers can edit the record, so it's only ever displayed (never acted on) and gets cut to short printable text first
        let origin = self.origin;

        Self {
            kind: line(self.kind, 20),
            mods: self.mods.filter(|mods| *mods <= 100_000),
            mods_checked: self.mods_checked,
            title: line(self.title, 160),
            minecraft: line(self.minecraft, 40),
            loader: line(self.loader, 40),
            loader_version: line(self.loader_version, 80),
            java: self.java.filter(|java| (7..=99).contains(java)),
            start: line(self.start, 200),
            installed_at: line(self.installed_at, 40),
            origin: Origin {
                provider: line(origin.provider, 30),
                software: line(origin.software, 40),
                version: line(origin.version, 80),
                build: origin.build,
                project: line(origin.project, 80),
                release: line(origin.release, 80),
                name: line(origin.name, 160),
                release_name: line(origin.release_name, 160),
                icon: line(origin.icon, 500).and_then(|icon| picture(&icon)),
                start_before: line(origin.start_before, 2000),
            },
        }
    }
}

const PICTURE_HOSTS: &[&str] = &[ // where the catalogues host pack images
    "cdn.modrinth.com",
    "media.forgecdn.net",
    "cdn.feed-the-beast.com",
    "cdn.technicpack.net",
    "vl4.voidswrath.com",
];

fn picture(url: &str) -> Option<String> { // customers can put any url in the record and everyone opening the server's pages would load it (and leak their ip to whoever runs it), so catalogue hosts only
    crate::content::download_address(url, PICTURE_HOSTS)
}

pub async fn installed(client: &WingsClient, server: uuid::Uuid) -> Option<Installed> {
    node::read_json::<StateFile>(client, server, STATE_FILE, 256 * 1024)
        .await?
        .installed
        .map(Installed::bounded)
}

pub async fn report(client: &WingsClient, server: uuid::Uuid) -> Option<Report> {
    node::read_json::<Report>(client, server, REPORT_FILE, 1024 * 1024)
        .await
        .map(Report::bounded)
}

#[derive(Serialize, Deserialize, Clone)]
struct Detection {
    identified: Option<Identified>,
}

pub async fn detect( // only for servers we didn't install, identifies the jar by fingerprint. cached until the jar changes
    state: &State,
    settings: &McSettings,
    client: &WingsClient,
    server: uuid::Uuid,
    jar: &str,
) -> Result<Option<Identified>, anyhow::Error> {
    let Some(entry) = node::stat(client, server, vec![jar.to_string()])
        .await
        .into_iter()
        .find(|entry| entry.file && entry.name == jar)
    else {
        return Ok(None);
    };
    if entry.size == 0 || entry.size > 300 * 1024 * 1024 { // mcjars won't know anything over 300MB, don't bother hashing it
        return Ok(None);
    }

    let key = format!(
        "minecraft_installer::detected::{server}::{}::{}",
        entry.size,
        entry.modified.timestamp()
    );
    let detection = state
        .cache
        .cached(&key, 24 * 60 * 60, || async move {
            let Some(hash) = node::sha256(client, server, jar).await else {
                return Ok::<_, anyhow::Error>(Detection { identified: None });
            };

            Ok(Detection {
                identified: mcjars::identify_jar(state, settings, &hash).await?,
            })
        })
        .await?;

    Ok(detection.identified)
}

#[derive(ToSchema, Serialize, Clone, Debug)]
pub struct ListedEntry {
    #[serde(flatten)]
    #[schema(inline)]
    pub entry: Entry,
    /// Whether the box starts ticked for this kind of install.
    pub suggested: bool,
    /// The install writes this file itself, so it gets replaced ticked or not.
    pub replaced: bool,
}

#[derive(ToSchema, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Software change: only the old software's own files start ticked.
    #[default]
    Software,
    /// Modpack install: old software, old mods and their configs.
    Modpack,
}

pub fn suggested(kind: Kind, purpose: Purpose) -> bool {
    match purpose {
        Purpose::Software => kind == Kind::Software,
        Purpose::Modpack => matches!(kind, Kind::Software | Kind::Mods),
    }
}

pub struct Listing {
    pub entries: Vec<ListedEntry>,
    pub truncated: bool, // more entries than listed
}

pub async fn listing( // top of the folder sorted into kinds, for the install dialog
    client: &WingsClient,
    server: &mut Server,
    start: Option<&StartPlan>,
    purpose: Purpose,
) -> Result<Listing, anyhow::Error> {
    let (raw, total) = node::list_top_level(client, server.uuid, MAX_ENTRIES).await?;
    let own = start.map(StartPlan::own_files).unwrap_or_default();

    let mut worlds = Vec::new(); // worlds = the one server.properties names + any folder with a level.dat
    if let Some(properties) = node::read_file(client, server.uuid, "server.properties", 64 * 1024).await
        && let Some(name) = files::level_name(&String::from_utf8_lossy(&properties))
    {
        worlds.push(format!("{name}_nether"));
        worlds.push(format!("{name}_the_end"));
        worlds.push(name);
    }
    let candidates: Vec<String> = raw
        .iter()
        .filter(|entry| entry.directory && !files::is_reserved(&entry.name))
        .filter(|entry| files::classify(&entry.name, true, &worlds) == Kind::Other)
        .map(|entry| entry.name.to_string())
        .collect();
    if candidates.len() <= 16 { // one small request per folder, with lots of unknown folders just go by name
        for folder in candidates {
            if !node::stat(client, server.uuid, vec![format!("{folder}/level.dat")])
                .await
                .is_empty()
            {
                worlds.push(folder);
            }
        }
    }

    let mut entries = Vec::with_capacity(raw.len());
    for entry in raw {
        let name = entry.name.to_string();
        if files::is_reserved(&name) || files::clean_path(&name).is_none() {
            continue;
        }
        if server.is_ignored(&name, entry.directory) {
            continue;
        }

        let kind = files::classify(&name, entry.directory, &worlds);
        let replaced = !entry.directory && own.iter().any(|own| own == &name);

        entries.push(ListedEntry {
            suggested: !replaced && suggested(kind, purpose),
            replaced,
            entry: Entry {
                name,
                directory: entry.directory,
                size: entry.size,
                modified: entry.modified.with_timezone(&chrono::Utc),
                kind,
            },
        });
    }

    Ok(Listing {
        truncated: total > entries.len() as u64 && total > MAX_ENTRIES,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures() {
        for good in [
            "https://cdn.modrinth.com/data/1KVo5zza/icon.png",
            "https://media.forgecdn.net/avatars/thumbnails/468/243/256/256/637751369169569212.png",
            "https://cdn.feed-the-beast.com/blog/modpacks/art/126/logo.png",
            "https://cdn.technicpack.net/platform2/pack-icons/1374.png",
            "https://vl4.voidswrath.com/tiles/pack.png",
        ] {
            assert_eq!(picture(good).as_deref(), Some(good), "{good}");
        }

        for bad in [ // the record is a file in the server folder, anything can be in it
            "https://evil.example/pixel.png",
            "https://cdn.modrinth.com.evil.example/icon.png",
            "https://evil.example/cdn.modrinth.com/icon.png",
            "https://user@cdn.modrinth.com/icon.png",
            "https://cdn.modrinth.com:8443/icon.png",
            "http://cdn.modrinth.com/icon.png",
            "//cdn.modrinth.com/icon.png",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "",
        ] {
            assert!(picture(bad).is_none(), "{bad}");
        }
    }
}
