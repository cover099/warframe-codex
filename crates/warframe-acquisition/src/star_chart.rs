//! Star chart and intrinsics progress, for the mastery helper.
//!
//! The node list comes from DE's region export, mirrored by warframe-public-export-plus: every
//! mission node and junction with its planet. WFCD's item catalogue spells the node and planet
//! names properly where the export only has localisation keys. The account's side is the
//! inventory's `Missions` and `PlayerSkills` ([`AccountProgress`]).
//!
//! Only nodes that award mastery are counted. A mission node gives its export `masteryExp` the
//! first time, and again on the Steel Path; a junction gives 1,000 each way. Nodes at 0, Railjack
//! among them, give nothing and are left out. Checked against the wiki: the export's mission nodes
//! sum to 14,569, and with 13 junctions that is the wiki's 27,569 per side.

use std::{collections::BTreeMap, io::Read, time::Duration};

use serde::{Deserialize, Serialize};

use crate::AccountProgress;

pub const EXPORT_REGIONS_URL: &str = "https://raw.githubusercontent.com/calamity-inc/warframe-public-export-plus/senpai/ExportRegions.json";
const MAX_EXPORT_BYTES: u64 = 8 * 1024 * 1024;
/// Mastery XP per intrinsic rank, Railjack and Drifter alike.
pub const XP_PER_INTRINSIC_RANK: u32 = 1_500;
pub const MAX_INTRINSIC_RANK: u32 = 10;

/// Download the region export. Public; nothing about the account is sent.
pub fn fetch_export_regions() -> Result<Vec<u8>, String> {
    fetch_public_export(EXPORT_REGIONS_URL)
}

/// Download one of the public export mirror's files.
pub fn fetch_public_export(url: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("TennoScope/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let mut body = Vec::new();
    response
        .take(MAX_EXPORT_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_EXPORT_BYTES {
        return Err("star chart export is larger than expected".to_owned());
    }
    Ok(body)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRegion {
    name: String,
    system_name: String,
    node_type: Option<u32>,
    hidden: Option<bool>,
    mastery_exp: Option<u32>,
}

/// What beating a junction's specter gives, normal and Steel Path alike.
pub const JUNCTION_XP: u32 = 1_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfcdNode {
    unique_name: Option<String>,
    name: Option<String>,
    system_name: Option<String>,
    category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Node {
    tag: String,
    name: String,
    planet: String,
    junction: bool,
    /// Mastery for the first completion, and again for the Steel Path one.
    xp: u32,
}

/// Every node that counts towards star chart completion.
#[derive(Clone, Debug, Default)]
pub struct StarChart {
    nodes: Vec<Node>,
}

/// `MercuryJunction` → `Mercury Junction`, `MPrime` → `M Prime`.
pub(crate) fn spaced(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    let mut previous: Option<char> = None;
    for ch in key.chars() {
        if ch.is_uppercase() && previous.is_some_and(|p| p.is_lowercase() || p.is_uppercase()) {
            let lone_capital = previous.is_some_and(char::is_uppercase);
            if !lone_capital || out.len() == 1 {
                out.push(' ');
            }
        }
        out.push(ch);
        previous = Some(ch);
    }
    out
}

/// The export's region key, as a planet a player would name.
pub(crate) fn planet_name(system_key: &str) -> String {
    let key = system_key.rsplit('/').next().unwrap_or(system_key);
    if let Some(base) = key.strip_suffix("_SPACE") {
        return match base {
            "DeepSpace" => "Veil Proxima".to_owned(),
            other => format!("{other} Proxima"),
        };
    }
    match key {
        "SolarMapDeimosName" => "Deimos",
        "1999MapName" => "Höllvania",
        "TauRegion" => "Tau",
        "ZarimanRegionName" => "Zariman",
        "Fortress" => "Kuva Fortress",
        "Moon" => "Lua",
        "RelayStationSanctuary" => "Sanctuary Onslaught",
        other => return spaced(other),
    }
    .to_owned()
}

impl StarChart {
    /// Build from the region export and, for proper names, WFCD's catalogue (bare array or the
    /// app's generation file). Either may be the other's cached copy; the catalogue is optional.
    pub fn from_exports(regions: &[u8], wfcd: Option<&[u8]>) -> Result<Self, serde_json::Error> {
        let regions: BTreeMap<String, serde_json::Value> = serde_json::from_slice(regions)?;
        let mut names: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
        if let Some(bytes) = wfcd {
            #[derive(Deserialize)]
            #[serde(untagged)]
            enum Shape {
                Bare(Vec<serde_json::Value>),
                Generation { catalog: Vec<serde_json::Value> },
            }
            if let Ok(Shape::Bare(rows) | Shape::Generation { catalog: rows }) =
                serde_json::from_slice::<Shape>(bytes)
            {
                for node in rows
                    .into_iter()
                    .filter(|row| row.get("category").and_then(|c| c.as_str()) == Some("Node"))
                    .filter_map(|row| serde_json::from_value::<WfcdNode>(row).ok())
                {
                    if let (Some(tag), Some(name), Some("Node")) =
                        (node.unique_name, node.name, node.category.as_deref())
                    {
                        names.insert(tag, (name, node.system_name));
                    }
                }
            }
        }
        let mut nodes = Vec::new();
        for (tag, value) in regions {
            let Ok(region) = serde_json::from_value::<RawRegion>(value) else {
                continue;
            };
            let junction = match region.node_type {
                Some(0) => false,
                Some(7) => true,
                _ => continue,
            };
            if region.hidden == Some(true) {
                continue;
            }
            let xp = if junction {
                JUNCTION_XP
            } else {
                region.mastery_exp.unwrap_or(0)
            };
            if xp == 0 {
                continue;
            }
            let railjack = region.system_name.ends_with("_SPACE");
            let key_name = region.name.rsplit('/').next().unwrap_or(&region.name);
            let (name, planet) = match names.get(&tag) {
                Some((name, Some(planet))) if !railjack => (name.clone(), planet.clone()),
                Some((name, _)) => (name.clone(), planet_name(&region.system_name)),
                None => (spaced(key_name), planet_name(&region.system_name)),
            };
            nodes.push(Node {
                tag,
                name,
                planet,
                junction,
                xp,
            });
        }
        Ok(Self { nodes })
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Completion per planet, and the nodes still to do.
    pub fn progress(&self, account: &AccountProgress) -> StarChartView {
        let done: BTreeMap<&str, bool> = account
            .nodes
            .iter()
            .map(|node| (node.node.as_str(), node.steel_path))
            .collect();
        let mut planets: BTreeMap<&str, PlanetProgress> = BTreeMap::new();
        for node in &self.nodes {
            let planet = planets
                .entry(node.planet.as_str())
                .or_insert_with(|| PlanetProgress {
                    planet: node.planet.clone(),
                    ..PlanetProgress::default()
                });
            let normal = done.contains_key(node.tag.as_str());
            let steel = done.get(node.tag.as_str()).copied().unwrap_or(false);
            planet.total += 1;
            planet.max_xp += node.xp;
            if normal {
                planet.done += 1;
                planet.xp += node.xp;
            }
            if steel {
                planet.steel_done += 1;
                planet.steel_xp += node.xp;
            }
            if !normal || !steel {
                planet.missing.push(MissingNode {
                    name: node.name.clone(),
                    junction: node.junction,
                    xp: node.xp,
                    normal: !normal,
                    steel_path: !steel,
                });
            }
        }
        let mut planets: Vec<PlanetProgress> = planets.into_values().collect();
        for planet in &mut planets {
            planet.missing.sort_by(|a, b| a.name.cmp(&b.name));
        }
        StarChartView {
            done: planets.iter().map(|planet| planet.done).sum(),
            total: planets.iter().map(|planet| planet.total).sum(),
            steel_done: planets.iter().map(|planet| planet.steel_done).sum(),
            xp: planets.iter().map(|planet| planet.xp).sum(),
            steel_xp: planets.iter().map(|planet| planet.steel_xp).sum(),
            max_xp: planets.iter().map(|planet| planet.max_xp).sum(),
            planets,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MissingNode {
    pub name: String,
    pub junction: bool,
    /// Mastery it gives each way.
    pub xp: u32,
    /// Not yet completed at all.
    pub normal: bool,
    /// Not yet completed on the Steel Path.
    pub steel_path: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PlanetProgress {
    pub planet: String,
    /// Mastery-giving nodes done, normal and Steel Path, out of `total` either way.
    pub done: u32,
    pub steel_done: u32,
    pub total: u32,
    /// Mastery earned, normal and Steel Path, out of `max_xp` either way.
    pub xp: u32,
    pub steel_xp: u32,
    pub max_xp: u32,
    pub missing: Vec<MissingNode>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StarChartView {
    pub done: u32,
    pub steel_done: u32,
    pub total: u32,
    pub xp: u32,
    pub steel_xp: u32,
    pub max_xp: u32,
    pub planets: Vec<PlanetProgress>,
}

/// One intrinsic skill's rank.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IntrinsicRank {
    pub name: String,
    pub rank: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IntrinsicsView {
    pub railjack: Vec<IntrinsicRank>,
    pub drifter: Vec<IntrinsicRank>,
    /// Mastery XP earned from intrinsics, and the most they can give.
    pub xp: u32,
    pub max_xp: u32,
}

const RAILJACK_SKILLS: [(&str, &str); 5] = [
    ("LPS_TACTICAL", "Tactical"),
    ("LPS_PILOTING", "Piloting"),
    ("LPS_GUNNERY", "Gunnery"),
    ("LPS_ENGINEERING", "Engineering"),
    ("LPS_COMMAND", "Command"),
];
const DRIFTER_SKILLS: [(&str, &str); 4] = [
    ("LPS_DRIFT_COMBAT", "Combat"),
    ("LPS_DRIFT_RIDING", "Riding"),
    ("LPS_DRIFT_OPPORTUNITY", "Opportunity"),
    ("LPS_DRIFT_ENDURANCE", "Endurance"),
];

pub fn intrinsics(account: &AccountProgress) -> IntrinsicsView {
    let ranks = |skills: &[(&str, &str)]| -> Vec<IntrinsicRank> {
        skills
            .iter()
            .map(|(key, name)| IntrinsicRank {
                name: (*name).to_owned(),
                rank: account
                    .intrinsics
                    .get(*key)
                    .copied()
                    .unwrap_or(0)
                    .min(MAX_INTRINSIC_RANK),
            })
            .collect()
    };
    let railjack = ranks(&RAILJACK_SKILLS);
    let drifter = ranks(&DRIFTER_SKILLS);
    let ranked: u32 = railjack
        .iter()
        .chain(&drifter)
        .map(|skill| skill.rank)
        .sum();
    let slots = (RAILJACK_SKILLS.len() + DRIFTER_SKILLS.len()) as u32;
    IntrinsicsView {
        railjack,
        drifter,
        xp: ranked * XP_PER_INTRINSIC_RANK,
        max_xp: slots * MAX_INTRINSIC_RANK * XP_PER_INTRINSIC_RANK,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NodeCompletion;

    fn chart() -> StarChart {
        let regions = serde_json::json!({
            "SolNode94": {"name": "/Lotus/Language/Locations/Apollodorus", "systemName": "/Lotus/Language/Locations/Mercury", "nodeType": 0, "masteryExp": 24},
            "SolNode28": {"name": "/Lotus/Language/Locations/Terminus", "systemName": "/Lotus/Language/Locations/Mercury", "nodeType": 0, "masteryExp": 51},
            "SolNode27": {"name": "/Lotus/Language/Locations/NoMastery", "systemName": "/Lotus/Language/Locations/Mercury", "nodeType": 0, "masteryExp": 0},
            "VenusToMercuryJunction": {"name": "/Lotus/Language/Locations/MercuryJunction", "systemName": "/Lotus/Language/Locations/Venus", "nodeType": 7, "masteryExp": 0},
            "CrewBattleNode1": {"name": "/Lotus/Language/Locations/Bendar", "systemName": "/Lotus/Language/Locations/Earth_SPACE", "nodeType": 0, "masteryExp": 0},
            "MercuryHUB": {"name": "/Lotus/Language/Locations/Relay", "systemName": "/Lotus/Language/Locations/Mercury", "nodeType": 3},
            "SolNode761": {"name": "/Lotus/Language/Locations/Index", "systemName": "/Lotus/Language/Locations/Neptune", "nodeType": 0, "masteryExp": 40, "hidden": true}
        });
        let wfcd = serde_json::json!([
            {"uniqueName": "SolNode94", "name": "Apollodorus", "systemName": "Mercury", "category": "Node"}
        ]);
        StarChart::from_exports(
            &serde_json::to_vec(&regions).unwrap(),
            Some(&serde_json::to_vec(&wfcd).unwrap()),
        )
        .unwrap()
    }

    #[test]
    fn counts_only_nodes_that_give_mastery() {
        let view = chart().progress(&AccountProgress::default());
        // Two Mercury missions and one junction: no Railjack, relay, hidden or 0 XP node.
        assert_eq!(view.total, 3);
        assert_eq!(view.max_xp, 24 + 51 + JUNCTION_XP);
        let names: Vec<&str> = view.planets.iter().map(|p| p.planet.as_str()).collect();
        assert_eq!(names, ["Mercury", "Venus"]);
        assert_eq!(view.planets[1].missing[0].name, "Mercury Junction");
        assert!(view.planets[1].missing[0].junction);
    }

    #[test]
    fn earns_each_node_once_normally_and_once_on_the_steel_path() {
        let account = AccountProgress {
            nodes: vec![
                NodeCompletion {
                    node: "SolNode94".into(),
                    completes: 3,
                    steel_path: true,
                },
                NodeCompletion {
                    node: "SolNode28".into(),
                    completes: 1,
                    steel_path: false,
                },
            ],
            ..AccountProgress::default()
        };
        let view = chart().progress(&account);
        assert_eq!((view.xp, view.steel_xp), (75, 24));
        let mercury = view.planets.iter().find(|p| p.planet == "Mercury").unwrap();
        assert_eq!((mercury.done, mercury.steel_done, mercury.total), (2, 1, 2));
        assert_eq!(mercury.missing.len(), 1);
        assert_eq!(mercury.missing[0].name, "Terminus");
        assert_eq!(mercury.missing[0].xp, 51);
        assert!(!mercury.missing[0].normal && mercury.missing[0].steel_path);
    }

    #[test]
    fn sums_intrinsic_ranks_to_mastery() {
        let account = AccountProgress {
            intrinsics: [
                ("LPS_PILOTING".to_owned(), 10),
                ("LPS_DRIFT_COMBAT".to_owned(), 4),
            ]
            .into_iter()
            .collect(),
            ..AccountProgress::default()
        };
        let view = intrinsics(&account);
        assert_eq!(view.xp, 14 * 1_500);
        assert_eq!(view.max_xp, 9 * 10 * 1_500);
        assert_eq!(view.railjack[1].rank, 10);
    }

    #[test]
    fn spaces_out_location_keys() {
        assert_eq!(spaced("MercuryJunction"), "Mercury Junction");
        assert_eq!(spaced("MPrime"), "M Prime");
        assert_eq!(
            planet_name("/Lotus/Language/Locations/DeepSpace_SPACE"),
            "Veil Proxima"
        );
        assert_eq!(planet_name("/Lotus/Language/Locations/Moon"), "Lua");
    }
}
