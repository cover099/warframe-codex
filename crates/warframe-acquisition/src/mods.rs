//! Every mod in the WFCD catalogue with what maxing it costs, for the Mod Planner.

use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ModInfo {
    pub unique_name: String,
    pub name: String,
    /// "Warframe Mod", "Primary Mod" …
    pub kind: String,
    pub rarity: String,
    pub max_rank: u32,
    pub image: Option<String>,
    pub tradable: bool,
}

const IMAGE_BASE: &str = "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/";

/// Endo for one rank-up from `rank`, by rarity: 10/20/30/40 doubling each rank.
fn endo_base(rarity: &str) -> u64 {
    match rarity {
        "Common" => 10,
        "Uncommon" => 20,
        "Rare" | "Peculiar" => 30,
        "Legendary" => 40,
        _ => 30,
    }
}

/// Endo to go from `rank` to `max_rank`.
pub fn endo_to_max(rarity: &str, rank: u32, max_rank: u32) -> u64 {
    if rank >= max_rank {
        return 0;
    }
    let base = endo_base(rarity);
    (rank..max_rank).map(|r| base << r).sum()
}

/// Credits run at 48.3 per Endo on every mod (210 Endo → 10,143 credits).
pub fn credits_for_endo(endo: u64) -> u64 {
    endo * 483 / 10
}

/// Mods that can be ranked, from the WFCD catalogue. Rivens, Focus schools and unranked oddities
/// are left out.
pub fn mod_catalog(bytes: &[u8]) -> Result<Vec<ModInfo>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Shape {
        Bare(Vec<Value>),
        Generation { catalog: Vec<Value> },
    }
    let rows = match serde_json::from_slice::<Shape>(bytes)? {
        Shape::Bare(rows) | Shape::Generation { catalog: rows } => rows,
    };
    let mut mods: Vec<ModInfo> = rows
        .iter()
        .filter(|row| row.get("category").and_then(Value::as_str) == Some("Mods"))
        .filter_map(|row| {
            let field = |key: &str| row.get(key).and_then(Value::as_str);
            let kind = field("type")?;
            if kind.contains("Riven") || kind == "Focus Way" {
                return None;
            }
            let rarity = field("rarity")?;
            let max_rank = u32::try_from(row.get("fusionLimit")?.as_u64()?).ok()?;
            if max_rank == 0 || max_rank > 10 {
                return None;
            }
            Some(ModInfo {
                unique_name: field("uniqueName")?.to_owned(),
                name: field("name")?.to_owned(),
                kind: kind.to_owned(),
                rarity: rarity.to_owned(),
                max_rank,
                image: field("imageName").map(|image| format!("{IMAGE_BASE}{image}")),
                tradable: row
                    .get("tradable")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
    mods.sort_by(|a, b| a.name.cmp(&b.name).then(a.unique_name.cmp(&b.unique_name)));
    mods.dedup_by(|a, b| a.unique_name == b.unique_name);
    Ok(mods)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endo_and_credits_match_the_game() {
        assert_eq!(endo_to_max("Rare", 0, 3), 210);
        assert_eq!(credits_for_endo(210), 10_143);
        assert_eq!(endo_to_max("Uncommon", 0, 5), 620);
        assert_eq!(credits_for_endo(620), 29_946);
        assert_eq!(endo_to_max("Uncommon", 1, 5), 600);
        assert_eq!(endo_to_max("Legendary", 0, 10), 40_920);
        assert_eq!(endo_to_max("Rare", 3, 3), 0);
    }

    #[test]
    fn keeps_rankable_mods_only() {
        let json = br#"[
          {"category":"Mods","type":"Warframe Mod","rarity":"Rare","fusionLimit":3,"name":"Abating Link","uniqueName":"/a","imageName":"a.jpg","tradable":true},
          {"category":"Mods","type":"Rifle Riven Mod","rarity":"Rare","fusionLimit":8,"name":"Rifle Riven","uniqueName":"/r"},
          {"category":"Mods","type":"Focus Way","rarity":"Rare","fusionLimit":3,"name":"Madurai","uniqueName":"/f"},
          {"category":"Arcanes","type":"Arcane","rarity":"Rare","fusionLimit":5,"name":"Energize","uniqueName":"/e"}
        ]"#;
        let mods = mod_catalog(json).unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(
            mods[0].image.as_deref(),
            Some("https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/a.jpg")
        );
    }
}
