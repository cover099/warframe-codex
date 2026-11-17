//! Curated builds from Underframe (underframe.site): its featured, peer-reviewed builds.
//!
//! Underframe serves one data file for its calculator, `/api/data`, of which `trusted_builds` is
//! the featured list. The file is about 5 MB, so callers check `/api/version` first and download
//! only when it has changed. Every build links back to its page on the site.

use std::{io::Read, time::Duration};

use serde::{Deserialize, Serialize};

pub const UNDERFRAME_BASE: &str = "https://www.underframe.site";
const MAX_DATA_BYTES: u64 = 32 * 1024 * 1024;

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .user_agent(concat!(
            "TennoScope-Local/",
            env!("CARGO_PKG_VERSION"),
            " (personal Warframe companion)"
        ))
        .build()
        .map_err(|error| error.to_string())
}

/// Underframe's data version: a short string that changes when its data does.
pub fn fetch_underframe_version() -> Result<String, String> {
    #[derive(Deserialize)]
    struct Version {
        version: String,
    }
    let body = client()?
        .get(format!("{UNDERFRAME_BASE}/api/version"))
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .and_then(reqwest::blocking::Response::text)
        .map_err(|error| error.to_string())?;
    serde_json::from_str::<Version>(&body)
        .map(|version| version.version)
        .map_err(|error| error.to_string())
}

/// Underframe's whole data file.
pub fn fetch_underframe_data() -> Result<Vec<u8>, String> {
    let response = client()?
        .get(format!("{UNDERFRAME_BASE}/api/data"))
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let mut body = Vec::new();
    response
        .take(MAX_DATA_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_DATA_BYTES {
        return Err("Underframe's data is larger than expected".to_owned());
    }
    Ok(body)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildMod {
    pub name: String,
    pub rank: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildShard {
    pub effect: String,
    pub color: String,
    pub tauforged: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildHelminth {
    pub ability: String,
    /// 1-based ability slot it replaces.
    pub slot: u32,
}

/// One featured build.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuratedBuild {
    pub name: String,
    /// The item it is for, as named in game: "Ash Prime".
    pub item: String,
    /// Underframe's kind: Warframe, Primary, Secondary, Melee, Archgun, ...
    pub kind: String,
    pub url: String,
    pub mods: Vec<BuildMod>,
    pub arcanes: Vec<String>,
    pub shards: Vec<BuildShard>,
    pub helminth: Option<BuildHelminth>,
    pub exilus: bool,
    /// Score tags, ("Survivability", "10") or a flag ("Health Tank", "").
    pub tags: Vec<(String, String)>,
    pub description: String,
}

/// Underframe's slug for a build name, as its site computes it.
fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.trim().chars() {
        // Accents fall away rather than becoming separators, as NFKD then stripping marks does.
        let ch = match ch {
            'à'..='å' | 'À'..='Å' => 'a',
            'è'..='ë' | 'È'..='Ë' => 'e',
            'ì'..='ï' | 'Ì'..='Ï' => 'i',
            'ò'..='ö' | 'Ò'..='Ö' => 'o',
            'ù'..='ü' | 'Ù'..='Ü' => 'u',
            other => other,
        };
        if ch.is_ascii_alphanumeric() || ch == '-' {
            if ch == '-' {
                if !dash && !out.is_empty() {
                    out.push('-');
                }
                dash = true;
            } else {
                out.push(ch);
                dash = false;
            }
        } else if ch.is_whitespace() || ch == '_' {
            if !dash && !out.is_empty() {
                out.push('-');
            }
            dash = true;
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "build".to_owned()
    } else {
        out
    }
}

/// The featured builds in Underframe's data file, with each one's link worked out the way the
/// site works it out: its name's slug, numbered when an earlier build took it.
pub fn curated_builds(data: &[u8]) -> Result<Vec<CuratedBuild>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Data {
        #[serde(default)]
        trusted_builds: Vec<serde_json::Value>,
    }
    let data: Data = serde_json::from_slice(data)?;
    let mut used = std::collections::HashSet::new();
    let mut builds = Vec::new();
    for raw in data.trusted_builds {
        let text = |key: &str| {
            raw.get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
        };
        let name = text("name");
        let description = text("description");
        // The site drops these before numbering, so they must not take a number here either.
        if raw.is_null() || description.len() > 32_768 || name.len() > 300 {
            continue;
        }
        let item = text("itemName");
        let base = slugify(if !name.is_empty() {
            name
        } else if !item.is_empty() {
            item
        } else {
            "trusted-build"
        });
        let mut slug = base.clone();
        let mut counter = 2;
        while used.contains(&slug.to_lowercase()) {
            slug = format!("{base}-{counter}");
            counter += 1;
        }
        used.insert(slug.to_lowercase());
        let list = |key: &str| {
            raw.get(key)
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        builds.push(CuratedBuild {
            name: name.to_owned(),
            item: item.to_owned(),
            kind: text("type").to_owned(),
            url: format!("{UNDERFRAME_BASE}/featured_builds/{}", slug.to_lowercase()),
            mods: list("mods")
                .iter()
                .filter_map(|entry| {
                    Some(BuildMod {
                        name: entry.get("name")?.as_str()?.to_owned(),
                        rank: entry
                            .get("rank")
                            .and_then(serde_json::Value::as_u64)
                            .and_then(|rank| u32::try_from(rank).ok())
                            .unwrap_or(0),
                    })
                })
                .collect(),
            arcanes: list("arcanes")
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect(),
            shards: list("archon_shards")
                .iter()
                .filter_map(|entry| {
                    Some(BuildShard {
                        effect: entry.get("effect")?.as_str()?.to_owned(),
                        color: entry
                            .get("type")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        tauforged: entry
                            .get("isTaufurged")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect(),
            helminth: raw.get("helminth").and_then(|helminth| {
                Some(BuildHelminth {
                    ability: helminth.get("name")?.as_str()?.to_owned(),
                    slot: u32::try_from(helminth.get("slot")?.as_u64()?).ok()?,
                })
            }),
            exilus: raw
                .get("exilusEnabled")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            tags: raw
                .get("tags")
                .and_then(serde_json::Value::as_object)
                .map(|tags| {
                    tags.iter()
                        .map(|(tag, value)| {
                            let value = match value {
                                serde_json::Value::Number(number) => number.to_string(),
                                _ => String::new(),
                            };
                            (tag.clone(), value)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            description: description.to_owned(),
        });
    }
    Ok(builds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_match_the_site() {
        assert_eq!(slugify("Ash"), "Ash");
        assert_eq!(
            slugify("Atlas (non endurance, loot build)"),
            "Atlas-non-endurance-loot-build"
        );
        assert_eq!(slugify("  A__B  -- C "), "A-B-C");
        assert_eq!(slugify("!!!"), "build");
    }

    #[test]
    fn reads_builds_and_numbers_repeated_names() {
        let data = serde_json::json!({"trusted_builds": [
            {"name": "Ash", "itemName": "Ash Prime", "type": "Warframe",
             "mods": [{"name": "Primed Continuity", "rank": 10}, null],
             "arcanes": ["Arcane Fury"],
             "archon_shards": [{"effect": "+75 Energy Max", "isTaufurged": true, "type": "azure"}, null],
             "helminth": {"name": "Wrathful Advance", "slot": 1},
             "exilusEnabled": true,
             "tags": {"Survivability": 10, "Health Tank": true}},
            {"name": "Ash", "itemName": "Ash", "type": "Warframe", "mods": [], "helminth": null},
            null
        ]});
        let builds = curated_builds(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(builds.len(), 2);
        assert_eq!(
            builds[0].url,
            "https://www.underframe.site/featured_builds/ash"
        );
        assert_eq!(
            builds[1].url,
            "https://www.underframe.site/featured_builds/ash-2"
        );
        assert_eq!(
            builds[0].mods,
            [BuildMod {
                name: "Primed Continuity".into(),
                rank: 10
            }]
        );
        assert_eq!(builds[0].helminth.as_ref().unwrap().slot, 1);
        assert!(builds[0].shards[0].tauforged);
        assert!(
            builds[0]
                .tags
                .contains(&("Survivability".into(), "10".into()))
        );
        assert!(
            builds[0]
                .tags
                .contains(&("Health Tank".into(), String::new()))
        );
        assert!(builds[1].helminth.is_none());
    }
}
