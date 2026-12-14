// no api. it's 10 packs that haven't changed in years so they're hardcoded (last checked 2026-12-10, see research/voidswrath.md). the node pulls files straight from their server

use super::{
    Body, Card, Channel, Found, Method, Page, Picture, Provider, Release, Releases, Resolved, Search, not_found,
};
use crate::{java::java_for_minecraft, server_info::Origin};

const FILES: &str = "https://vl4.voidswrath.com/";

struct Entry {
    slug: &'static str,
    name: &'static str,
    version: &'static str,
    added: &'static str,
    mods: u32,
    minecraft: &'static str,
    forge: &'static str,
    file: &'static str, // under FILES
    bytes: u64,
    tile: &'static str, // launcher tile image, under FILES
}

const PACKS: &[Entry] = &[
    Entry {
        slug: "crazy-craft-4-0-official",
        name: "Crazy Craft 4",
        version: "4.2",
        added: "2020-03-06",
        mods: 88,
        minecraft: "1.7.10",
        forge: "10.13.4.1558",
        file: "releases/CrazyCraft4Server.zip",
        bytes: 729_602_057,
        tile: "32Minecraftv1.7.10/CrazyCraft4/TileImage.png",
    },
    Entry {
        slug: "scramble-craft-2-0",
        name: "Scramble Craft 2",
        version: "2.2",
        added: "2021-03-31",
        mods: 75,
        minecraft: "1.16.5",
        forge: "36.1.3",
        file: "releases/ScrambleCraft2.zip",
        bytes: 347_506_951,
        tile: "34Minecraftv1.16.4/ScrambleCraft2/TileImage.png",
    },
    Entry {
        slug: "crazy-craft-3-0",
        name: "Crazy Craft 3",
        version: "3.0.3",
        added: "2015-07-18",
        mods: 61,
        minecraft: "1.7.10",
        forge: "10.13.4.1490",
        file: "release/CrazyCraft%203.zip",
        bytes: 286_297_671,
        tile: "2Minecraftv1.7.10/CrazyCraft3/TileImage.png",
    },
    Entry {
        slug: "crazy-minecraft",
        name: "Crazy Minecraft",
        version: "1.1.2",
        added: "2018-07-24",
        mods: 103,
        minecraft: "1.7.10",
        forge: "10.13.4.1614",
        file: "release/CrazyMinecraftv1.1.2.zip",
        bytes: 410_072_812,
        tile: "31Minecraftv1.7.10/CrazyMinecraft/TileImage.png",
    },
    Entry {
        slug: "scramble-craft",
        name: "Scramble Craft",
        version: "1.6",
        added: "2019-06-14",
        mods: 94,
        minecraft: "1.12.2",
        forge: "14.23.5.2855",
        file: "releases/ScrambleCraftServer1.6.zip",
        bytes: 377_972_771,
        tile: "28Minecraftv1.12.2/RecipeScramble/TileImage.png",
    },
    Entry {
        slug: "jurassic-craft-3",
        name: "Jurassic Craft 3",
        version: "1.0.0",
        added: "2019-11-20",
        mods: 54,
        minecraft: "1.12.2",
        forge: "14.23.5.2847",
        file: "releases/JurassicCraft3.zip",
        bytes: 280_400_259,
        tile: "29Minecraftv1.12.2/JurassicCraft3/TileImage.png",
    },
    Entry {
        slug: "dragons",
        name: "Dragons",
        version: "1.1",
        added: "2019-06-08",
        mods: 69,
        minecraft: "1.12.2",
        forge: "14.23.5.2838",
        file: "release/Dragons.zip",
        bytes: 291_933_716,
        tile: "27Minecraftv1.12.2/Dragons/TileImage.png",
    },
    Entry {
        slug: "crusader-craft",
        name: "Crusader Craft",
        version: "1.0.0",
        added: "2014-10-29",
        mods: 55,
        minecraft: "1.7.10",
        forge: "10.13.2.1343",
        file: "release/CrusaderCraft.zip",
        bytes: 262_355_668,
        tile: "23Minecraftv1.7.10/CrusaderCraft/Tile.png",
    },
    Entry {
        slug: "pokepack",
        name: "PokePack 2",
        version: "2.0",
        added: "2014-12-29",
        mods: 40,
        minecraft: "1.7.10",
        forge: "10.13.2.1343",
        file: "release/PokePack2.zip",
        bytes: 273_415_039,
        tile: "1Minecraftv1.7.10/PokePack%202/TileImage.png",
    },
    Entry {
        slug: "voids-wrath",
        name: "Voids Wrath",
        version: "1.0 RC2",
        added: "2014-12-26",
        mods: 33,
        minecraft: "1.4.7",
        forge: "6.6.1.523",
        file: "release/VoidsWrathServerRC2.zip",
        bytes: 77_173_404,
        tile: "0Minecraftv1.4.7/VoidsWrath/TileImage.png",
    },
];

fn card(entry: &Entry) -> Card {
    Card {
        provider: Provider::Voidswrath,
        id: entry.slug.into(),
        name: entry.name.into(),
        summary: format!(
            "{} mods on Minecraft {} (Forge). Version {} of the Void Launcher pack.",
            entry.mods, entry.minecraft, entry.version
        ),
        icon: Some(format!("{FILES}{}", entry.tile)),
        banner: None,
        author: Some("Voids Wrath".into()),
        downloads: None,
        updated: Some(format!("{}T00:00:00Z", entry.added)),
        minecraft: vec![entry.minecraft.into()],
        loaders: vec!["forge".into()],
        tags: Vec::new(),
    }
}

fn find(slug: &str) -> Result<&'static Entry, anyhow::Error> {
    PACKS
        .iter()
        .find(|entry| entry.slug == slug)
        .ok_or_else(|| not_found("Voids Wrath has no such pack."))
}

pub fn search(search: &Search) -> Found {
    let words: Vec<String> = search.words.to_lowercase().split_whitespace().map(str::to_string).collect();
    let packs: Vec<Card> = PACKS
        .iter()
        .filter(|entry| {
            let name = entry.name.to_lowercase();

            words.iter().all(|word| name.contains(word.as_str()))
        })
        .map(card)
        .collect();

    Found {
        total: Some(packs.len() as u64),
        packs,
        page: 1,
        pages: 1,
    }
}

pub fn page(slug: &str) -> Result<Page, anyhow::Error> {
    let entry = find(slug)?;

    Ok(Page {
        pack: card(entry),
        body: Body::new(
            "text",
            &format!(
                "{name} is a pack of the Void Launcher by Voids Wrath: {mods} mods on Minecraft {minecraft} with Forge {forge}.\n\n\
                 What gets installed is the server pack Voids Wrath publishes for it (version {version}, added {added}). \
                 It is fetched from Voids Wrath's own server when you install it. \
                 Players join with the same pack in the Void Launcher.",
                name = entry.name,
                mods = entry.mods,
                minecraft = entry.minecraft,
                forge = entry.forge,
                version = entry.version,
                added = entry.added,
            ),
        ),
        gallery: vec![Picture {
            url: format!("{FILES}{}", entry.tile),
            thumbnail: None,
            title: None,
        }],
        links: Vec::new(),
        website: Some(format!("https://voidswrath.com/modpacks/{}/", entry.slug)),
        license: None,
        followers: None,
        memory: None,
    })
}

pub fn releases(slug: &str) -> Result<Releases, anyhow::Error> {
    let entry = find(slug)?;

    Ok(Releases {
        releases: vec![Release {
            id: "current".into(),
            name: entry.version.into(),
            channel: Channel::Release,
            minecraft: vec![entry.minecraft.into()],
            loaders: vec!["forge".into()],
            loader_version: Some(entry.forge.into()),
            published: Some(format!("{}T00:00:00Z", entry.added)),
            size: Some(entry.bytes),
            downloads: None,
            method: Method::ServerPack,
            client_pack_possible: false,
            java: java_for_minecraft(entry.minecraft),
            has_changelog: false,
            memory: None,
            note: None,
        }],
        page: 1,
        pages: 1,
    })
}

pub fn resolve(slug: &str) -> Result<Resolved, anyhow::Error> {
    let entry = find(slug)?;

    Ok(Resolved {
        title: format!("{} {}", entry.name, entry.version),
        source: serde_json::json!({
            "kind": "archive",
            "file": { "url": format!("{FILES}{}", entry.file) }, // no size or checksum, they publish neither and the file can get swapped
            "hints": { "minecraft": entry.minecraft, "loader": "forge", "loader_version": entry.forge },
        }),
        origin: Origin {
            provider: Some("voidswrath".into()),
            project: Some(entry.slug.into()),
            release: Some("current".into()),
            name: Some(entry.name.into()),
            release_name: Some(entry.version.into()),
            icon: Some(format!("{FILES}{}", entry.tile)),
            ..Default::default()
        },
        slug: Some(entry.slug.into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sound() {
        for entry in PACKS {
            assert!(super::super::plain_id(entry.slug), "{}", entry.slug);
            assert!(super::super::https(&format!("{FILES}{}", entry.file)).is_some());
            assert!(super::super::https(&format!("{FILES}{}", entry.tile)).is_some());
            assert!(super::super::is_minecraft_version(entry.minecraft));
            assert_eq!(java_for_minecraft(entry.minecraft), 8);
            assert!(page(entry.slug).is_ok() && releases(entry.slug).is_ok() && resolve(entry.slug).is_ok());
        }
        assert!(find("nope").is_err());
        assert_eq!(search(&Search { words: "crazy".into(), ..Default::default() }).packs.len(), 3);
    }
}
