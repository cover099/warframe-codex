//! What the relics an account holds are worth to open.
//!
//! WFCD publishes every relic once per refinement, each with its six rewards and their drop
//! chances at that refinement. That is everything needed for the average a run returns, what
//! refining adds to it, and what a radiant share (four radiant copies, best pick) returns.
//! Prices and ducats come from the caller, by reward name.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Intact, Exceptional, Flawless, Radiant: the order every per-refinement array uses.
pub const REFINEMENTS: [&str; 4] = ["Intact", "Exceptional", "Flawless", "Radiant"];
/// The path suffix the game gives each refinement.
const PATH_SUFFIXES: [&str; 4] = ["Bronze", "Silver", "Gold", "Platinum"];
/// Squad size for a radiant share.
const SHARE_SIZE: i32 = 4;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRelic {
    unique_name: Option<String>,
    name: Option<String>,
    image_name: Option<String>,
    vaulted: Option<bool>,
    #[serde(default)]
    rewards: Vec<RawReward>,
}

#[derive(Deserialize)]
struct RawReward {
    chance: f64,
    item: RawRewardItem,
}

#[derive(Deserialize)]
struct RawRewardItem {
    name: String,
}

#[derive(Clone, Debug)]
struct RelicEntry {
    /// "Axi A1".
    base: String,
    vaulted: bool,
    image_name: Option<String>,
    /// Reward name → percent chance at this refinement.
    chances: Vec<(String, f64)>,
}

/// Every relic WFCD knows, by the path of each refinement.
#[derive(Clone, Debug, Default)]
pub struct RelicTable {
    by_path: BTreeMap<String, RelicEntry>,
}

/// `/…/T4VoidProjectionEPlatinum` → (`/…/T4VoidProjectionE`, 3).
fn split_path(path: &str) -> Option<(&str, usize)> {
    PATH_SUFFIXES
        .iter()
        .enumerate()
        .find_map(|(index, suffix)| path.strip_suffix(suffix).map(|base| (base, index)))
}

impl RelicTable {
    /// Read WFCD's relic list: the bare array, or the app's cached generation file.
    pub fn from_wfcd_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Shape {
            Bare(Vec<serde_json::Value>),
            Generation { catalog: Vec<serde_json::Value> },
        }
        let rows = match serde_json::from_slice::<Shape>(bytes)? {
            Shape::Bare(rows) | Shape::Generation { catalog: rows } => rows,
        };
        let mut table = Self::default();
        for raw in rows
            .into_iter()
            .filter_map(|row| serde_json::from_value::<RawRelic>(row).ok())
        {
            let (Some(path), Some(name)) = (raw.unique_name, raw.name) else {
                continue;
            };
            if !path.starts_with("/Lotus/Types/Game/Projections/") || raw.rewards.is_empty() {
                continue;
            }
            let Some((_, refinement)) = split_path(&path) else {
                continue;
            };
            let base = name
                .strip_suffix(REFINEMENTS[refinement])
                .unwrap_or(&name)
                .trim()
                .to_owned();
            table.by_path.insert(
                path,
                RelicEntry {
                    base,
                    vaulted: raw.vaulted.unwrap_or(false),
                    image_name: raw.image_name,
                    chances: raw
                        .rewards
                        .into_iter()
                        .map(|reward| (reward.item.name.trim().to_owned(), reward.chance))
                        .collect(),
                },
            );
        }
        Ok(table)
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// Whether the relic named `base` ("Axi B1") is vaulted. `None` when the table lacks it.
    pub fn vaulted(&self, base: &str) -> Option<bool> {
        self.by_path
            .values()
            .find(|entry| entry.base == base)
            .map(|entry| entry.vaulted)
    }

    /// Value the relics held. `holdings` is (relic path, count) for every relic stack; `price`
    /// and `ducats` answer per reward name, `None` where the item has none.
    pub fn value_holdings<'a>(
        &self,
        holdings: impl IntoIterator<Item = (&'a str, u32)>,
        price: impl Fn(&str) -> Option<u32>,
        ducats: impl Fn(&str) -> Option<u32>,
    ) -> Vec<RelicValue> {
        // Held counts per relic, keyed by the path with its refinement suffix removed.
        let mut held: BTreeMap<&str, [u32; 4]> = BTreeMap::new();
        for (path, count) in holdings {
            if let Some((base, refinement)) = split_path(path)
                && self.by_path.contains_key(path)
            {
                held.entry(base).or_default()[refinement] += count;
            }
        }
        held.into_iter()
            .filter_map(|(base, counts)| self.value_one(base, counts, &price, &ducats))
            .collect()
    }

    fn value_one(
        &self,
        base_path: &str,
        held: [u32; 4],
        price: &impl Fn(&str) -> Option<u32>,
        ducats: &impl Fn(&str) -> Option<u32>,
    ) -> Option<RelicValue> {
        let tiers: Vec<Option<&RelicEntry>> = PATH_SUFFIXES
            .iter()
            .map(|suffix| self.by_path.get(&format!("{base_path}{suffix}")))
            .collect();
        let any = tiers.iter().flatten().next()?;
        // Reward order and rarity come from the intact table: 25.33% is common, 11% uncommon,
        // 2% rare. Any tier would do for the names; intact is the one every relic publishes.
        let reference = tiers[0].unwrap_or(any);
        let mut rewards: Vec<RelicReward> = reference
            .chances
            .iter()
            .map(|(name, intact_chance)| {
                let mut chances = [0.0; 4];
                for (index, tier) in tiers.iter().enumerate() {
                    chances[index] = tier
                        .and_then(|tier| tier.chances.iter().find(|(other, _)| other == name))
                        .map_or(0.0, |(_, chance)| *chance);
                }
                RelicReward {
                    name: name.clone(),
                    rarity: rarity(*intact_chance).to_owned(),
                    platinum: price(name),
                    ducats: ducats(name),
                    chances,
                }
            })
            .collect();
        rewards.sort_by(|a, b| b.chances[0].total_cmp(&a.chances[0]));

        let plat = |reward: &RelicReward| f64::from(reward.platinum.unwrap_or(0));
        let duc = |reward: &RelicReward| f64::from(reward.ducats.unwrap_or(0));
        let average = |value: &dyn Fn(&RelicReward) -> f64| -> [f64; 4] {
            let mut out = [0.0; 4];
            for (index, slot) in out.iter_mut().enumerate() {
                *slot = rewards
                    .iter()
                    .map(|reward| reward.chances[index] / 100.0 * value(reward))
                    .sum();
            }
            out
        };
        let platinum_per_run = average(&plat);
        let ducats_per_run = average(&duc);

        Some(RelicValue {
            name: any.base.clone(),
            era: any.base.split(' ').next().unwrap_or_default().to_owned(),
            vaulted: any.vaulted,
            image_name: any.image_name.clone(),
            held,
            platinum_per_run,
            ducats_per_run,
            refine_gain: platinum_per_run[3] - platinum_per_run[0],
            radshare: best_of(&rewards, 3, SHARE_SIZE, plat),
            unpriced: rewards
                .iter()
                .filter(|reward| reward.platinum.is_none())
                .count(),
            rewards,
        })
    }
}

/// The expected value of the best of `draws` independent rolls of the refinement's table.
///
/// Sorted by value, the chance the best roll is no better than reward k is the chance every roll
/// is, `F(k)^draws`, so each reward's share is `F(k)^n − F(k−1)^n`.
fn best_of(
    rewards: &[RelicReward],
    refinement: usize,
    draws: i32,
    value: impl Fn(&RelicReward) -> f64,
) -> f64 {
    let mut sorted: Vec<(f64, f64)> = rewards
        .iter()
        .map(|reward| (value(reward), reward.chances[refinement] / 100.0))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = sorted.iter().map(|(_, chance)| chance).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let mut below = 0.0_f64;
    let mut expected = 0.0;
    for (value, chance) in sorted {
        let through = below + chance / total;
        expected += value * (through.powi(draws) - below.powi(draws));
        below = through;
    }
    expected
}

fn rarity(intact_chance: f64) -> &'static str {
    if intact_chance >= 20.0 {
        "common"
    } else if intact_chance >= 5.0 {
        "uncommon"
    } else {
        "rare"
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RelicReward {
    pub name: String,
    pub rarity: String,
    pub platinum: Option<u32>,
    pub ducats: Option<u32>,
    /// Percent chance at Intact, Exceptional, Flawless, Radiant.
    pub chances: [f64; 4],
}

/// One relic the account holds, at every refinement.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RelicValue {
    /// "Axi A1".
    pub name: String,
    /// "Axi".
    pub era: String,
    pub vaulted: bool,
    pub image_name: Option<String>,
    /// Copies held at Intact, Exceptional, Flawless, Radiant.
    pub held: [u32; 4],
    /// Average platinum one solo run returns, per refinement.
    pub platinum_per_run: [f64; 4],
    pub ducats_per_run: [f64; 4],
    /// Radiant average minus intact average.
    pub refine_gain: f64,
    /// Average platinum of the best pick from four radiant copies.
    pub radshare: f64,
    /// Rewards with no price, counted as 0p in every average.
    pub unpriced: usize,
    /// Most common first.
    pub rewards: Vec<RelicReward>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionE";

    /// Axi A1's published chances: commons, uncommons, rare at each refinement.
    fn table() -> RelicTable {
        let tiers = [
            ("Intact", "Bronze", [25.33, 11.0, 2.0]),
            ("Exceptional", "Silver", [23.33, 13.0, 4.0]),
            ("Flawless", "Gold", [20.0, 17.0, 6.0]),
            ("Radiant", "Platinum", [16.67, 20.0, 10.0]),
        ];
        let rows: Vec<_> = tiers
            .iter()
            .map(|(word, suffix, [common, uncommon, rare])| {
                serde_json::json!({
                    "uniqueName": format!("{BASE}{suffix}"),
                    "name": format!("Axi A1 {word}"),
                    "vaulted": true,
                    "rewards": [
                        {"chance": common, "item": {"name": "C1"}},
                        {"chance": common, "item": {"name": "C2"}},
                        {"chance": common, "item": {"name": "Forma Blueprint"}},
                        {"chance": uncommon, "item": {"name": "U1"}},
                        {"chance": uncommon, "item": {"name": "U2"}},
                        {"chance": rare, "item": {"name": "R"}}
                    ]
                })
            })
            .collect();
        RelicTable::from_wfcd_json(&serde_json::to_vec(&rows).unwrap()).unwrap()
    }

    fn price(name: &str) -> Option<u32> {
        match name {
            "C1" | "C2" => Some(5),
            "U1" | "U2" => Some(20),
            "R" => Some(100),
            _ => None,
        }
    }

    #[test]
    fn averages_each_refinement_and_the_gain() {
        let held = [(format!("{BASE}Bronze"), 3), (format!("{BASE}Platinum"), 1)];
        let values = table().value_holdings(
            held.iter().map(|(path, count)| (path.as_str(), *count)),
            price,
            |_| Some(45),
        );
        assert_eq!(values.len(), 1);
        let relic = &values[0];
        assert_eq!(relic.name, "Axi A1");
        assert_eq!(relic.era, "Axi");
        assert_eq!(relic.held, [3, 0, 0, 1]);
        assert!(relic.vaulted);
        assert_eq!(relic.unpriced, 1);
        // Intact: 2×25.33%×5 + 2×11%×20 + 2%×100 = 2.533 + 4.4 + 2.0
        assert!((relic.platinum_per_run[0] - 8.933).abs() < 0.001);
        // Radiant: 2×16.67%×5 + 2×20%×20 + 10%×100 = 1.667 + 8 + 10
        assert!((relic.platinum_per_run[3] - 19.667).abs() < 0.001);
        assert!((relic.refine_gain - (19.667 - 8.933)).abs() < 0.001);
        assert_eq!(relic.rewards[0].rarity, "common");
        assert_eq!(relic.rewards.last().unwrap().rarity, "rare");
        assert_eq!(relic.rewards.last().unwrap().chances, [2.0, 4.0, 6.0, 10.0]);
    }

    #[test]
    fn a_radiant_share_beats_a_solo_radiant_run() {
        let held = [(format!("{BASE}Platinum"), 1)];
        let relic = &table().value_holdings(
            held.iter().map(|(path, count)| (path.as_str(), *count)),
            price,
            |_| None,
        )[0];
        // P(no rare in 4) = 0.9^4, so the rare alone adds 100 × (1 − 0.6561) = 34.39.
        assert!(relic.radshare > 34.39);
        assert!(relic.radshare > relic.platinum_per_run[3]);
        assert!(relic.radshare < 100.0);
    }

    #[test]
    fn ignores_what_is_not_a_known_relic() {
        let values =
            table().value_holdings([("/Lotus/Types/Items/MiscItems/Forma", 3)], price, |_| None);
        assert!(values.is_empty());
    }
}
