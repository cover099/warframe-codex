//! Arbitration schedule and node tiers.
//!
//! The schedule is browse.wf's `arbys.txt`, one line per hour (`unix seconds,node tag`), worked out
//! ahead for years, so it is fetched rarely. The tiers are browse.wf's `arbyTiers.js`, credited
//! there to the Arbitration Goons. Node names, planets, mission types and factions come from DE's
//! region export and WFCD, as for the star chart.

use std::{collections::BTreeMap, io::Read, time::Duration};

use serde::{Deserialize, Serialize};

pub const ARBYS_SCHEDULE_URL: &str = "https://browse.wf/arbys.txt";
pub const ARBYS_TIERS_URL: &str = "https://browse.wf/supplemental-data/arbyTiers.js";
/// Each arbitration runs for an hour.
pub const ARBITRATION_SECS: u64 = 60 * 60;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Download one of browse.wf's arbitration files.
pub fn fetch_browse_wf(url: &str) -> Result<Vec<u8>, String> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .user_agent(concat!(
            "TennoScope-Local/",
            env!("CARGO_PKG_VERSION"),
            " (personal Warframe companion)"
        ))
        .build()
        .map_err(|error| error.to_string())?
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let mut body = Vec::new();
    response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_BYTES {
        return Err("arbitration data is larger than expected".to_owned());
    }
    Ok(body)
}

/// `1727884800,SolNode64` per line → (start, node), in order.
pub fn parse_schedule(text: &str) -> Vec<(u64, String)> {
    let mut slots: Vec<(u64, String)> = text
        .lines()
        .filter_map(|line| {
            let (when, node) = line.split_once(',')?;
            Some((when.trim().parse().ok()?, node.trim().to_owned()))
        })
        .filter(|(_, node)| !node.is_empty())
        .collect();
    slots.sort_by_key(|(when, _)| *when);
    slots
}

/// `SolNode450: "S",` per line → node → tier.
pub fn parse_tiers(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (node, rest) = line.trim().split_once(':')?;
            let tier = rest.trim().trim_end_matches(',').trim_matches('"');
            let valid = node.chars().all(|c| c.is_ascii_alphanumeric())
                && !tier.is_empty()
                && tier.len() <= 2
                && tier.chars().all(|c| c.is_ascii_uppercase() || c == '+');
            valid.then(|| (node.to_owned(), tier.to_owned()))
        })
        .collect()
}

fn mission_name(key: &str) -> String {
    match key {
        "MT_DEFENSE" => "Defense",
        "MT_SURVIVAL" => "Survival",
        "MT_TERRITORY" => "Interception",
        "MT_EXCAVATE" => "Excavation",
        "MT_ARTIFACT" => "Disruption",
        "MT_EVACUATION" => "Defection",
        "MT_MOBILE_DEFENSE" => "Mobile Defense",
        "MT_EXTERMINATION" => "Exterminate",
        "MT_VOID_CASCADE" => "Void Cascade",
        "MT_ARMAGEDDON" => "Void Armageddon",
        "MT_CORRUPTION" => "Void Flood",
        "MT_ALCHEMY" => "Alchemy",
        other => {
            return crate::star_chart::spaced(
                &other
                    .trim_start_matches("MT_")
                    .split('_')
                    .map(|word| {
                        let lower = word.to_lowercase();
                        let mut chars = lower.chars();
                        chars
                            .next()
                            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                            .unwrap_or_default()
                    })
                    .collect::<String>(),
            );
        }
    }
    .to_owned()
}

fn faction_name(key: &str) -> String {
    match key {
        "FC_GRINEER" => "Grineer",
        "FC_CORPUS" => "Corpus",
        "FC_INFESTATION" => "Infested",
        "FC_OROKIN" => "Corrupted",
        "FC_MITW" => "Murmur",
        "FC_SENTIENT" => "Sentient",
        "FC_TECHROT" => "Techrot",
        "FC_SCALDRA" => "Scaldra",
        other => other.trim_start_matches("FC_"),
    }
    .to_owned()
}

/// What a node is: name, planet, mission and faction.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeInfo {
    pub name: String,
    pub planet: String,
    pub mission: String,
    pub faction: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRegion {
    name: String,
    system_name: String,
    mission_type: Option<String>,
    faction: Option<String>,
}

/// Node tag → what it is, from the region export and, for proper names, WFCD.
pub fn node_infos(
    regions: &[u8],
    wfcd: Option<&[u8]>,
) -> Result<BTreeMap<String, NodeInfo>, serde_json::Error> {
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
            for row in rows
                .iter()
                .filter(|row| row.get("category").and_then(|c| c.as_str()) == Some("Node"))
            {
                let field = |key: &str| row.get(key).and_then(serde_json::Value::as_str);
                if let (Some(tag), Some(name)) = (field("uniqueName"), field("name")) {
                    names.insert(
                        tag.to_owned(),
                        (name.to_owned(), field("systemName").map(str::to_owned)),
                    );
                }
            }
        }
    }
    Ok(regions
        .into_iter()
        .filter_map(|(tag, value)| {
            let region = serde_json::from_value::<RawRegion>(value).ok()?;
            let (name, planet) = match names.get(&tag) {
                Some((name, Some(planet))) => (name.clone(), planet.clone()),
                Some((name, None)) => (
                    name.clone(),
                    crate::star_chart::planet_name(&region.system_name),
                ),
                None => (
                    crate::star_chart::spaced(
                        region.name.rsplit('/').next().unwrap_or(&region.name),
                    ),
                    crate::star_chart::planet_name(&region.system_name),
                ),
            };
            Some((
                tag,
                NodeInfo {
                    name,
                    planet,
                    mission: region
                        .mission_type
                        .as_deref()
                        .map(mission_name)
                        .unwrap_or_default(),
                    faction: region
                        .faction
                        .as_deref()
                        .map(faction_name)
                        .unwrap_or_default(),
                },
            ))
        })
        .collect())
}

/// One hour of arbitration.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Arbitration {
    pub start: u64,
    pub end: u64,
    pub node: String,
    #[serde(flatten)]
    pub info: NodeInfo,
    /// S, A, B, C or D; `None` for an unrated node.
    pub tier: Option<String>,
}

/// The arbitrations from the one running at `now` through the next `hours`.
pub fn upcoming(
    schedule: &[(u64, String)],
    tiers: &BTreeMap<String, String>,
    nodes: &BTreeMap<String, NodeInfo>,
    now: u64,
    hours: u64,
) -> Vec<Arbitration> {
    let until = now + hours * ARBITRATION_SECS;
    schedule
        .iter()
        .filter(|(start, _)| *start + ARBITRATION_SECS > now && *start < until)
        .map(|(start, node)| Arbitration {
            start: *start,
            end: start + ARBITRATION_SECS,
            node: node.clone(),
            info: nodes.get(node).cloned().unwrap_or_else(|| NodeInfo {
                name: node.clone(),
                ..NodeInfo::default()
            }),
            tier: tiers.get(node).cloned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_schedule_tiers_and_nodes() {
        let schedule = parse_schedule("1000,SolNode64\n4600,SolNode23\n8200,ClanNode4\nbad line\n");
        let tiers = parse_tiers(
            "window.arbyTiers = {\n\tSolNode64: \"S\",\n\tSolNode23: \"A\",\n};\n/* Tyana Pass: 2 */",
        );
        assert_eq!(tiers.len(), 2);
        let regions = serde_json::json!({
            "SolNode64": {"name": "/Lotus/Language/Locations/Umbriel", "systemName": "/Lotus/Language/Locations/Uranus", "missionType": "MT_TERRITORY", "faction": "FC_GRINEER"},
            "ClanNode4": {"name": "/Lotus/Language/Locations/Romula", "systemName": "/Lotus/Language/Locations/Venus", "missionType": "MT_SURVIVAL", "faction": "FC_INFESTATION"}
        });
        let nodes = node_infos(&serde_json::to_vec(&regions).unwrap(), None).unwrap();
        // At 2000 the SolNode64 hour (1000-4600) is running.
        let list = upcoming(&schedule, &tiers, &nodes, 2000, 1);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].node, "SolNode64");
        assert_eq!(list[0].tier.as_deref(), Some("S"));
        assert_eq!(list[0].info.mission, "Interception");
        assert_eq!(list[0].info.faction, "Grineer");
        assert_eq!(list[0].info.planet, "Uranus");
        assert_eq!(list[1].tier.as_deref(), Some("A"));
        assert_eq!(
            upcoming(&schedule, &tiers, &nodes, 2000, 3)[2].info.faction,
            "Infested"
        );
    }
}
