//! Unveiled rivens: what the inventory says about each one, and how to read it.
//!
//! The inventory carries each riven's rolled stats in its `UpgradeFingerprint`, as a tag and a raw
//! roll per stat. The decoder keeps those raw records ([`RivenRecord`]) and nothing else; turning a
//! record into numbers a player recognises ([`RivenView`]) needs the riven stat tables WFCD
//! publishes, which [`RivenTables`] reads from the same catalog the rest of the app caches.
//!
//! The arithmetic, per stat:
//!
//! ```text
//! value = base × 90 × slot multiplier × disposition × (rank + 1) / 9 × (0.9 + 0.2 × roll)
//! ```
//!
//! where `base` is WFCD's per-riven-type `upgradeValues[0].value`, the slot multiplier depends on
//! how many positives and whether there is a negative, and `roll` is the fingerprint's raw `Value`
//! over `0x3FFFFFFF`. The roll is the only thing that differs between two rivens with the same
//! stats, so it is the only thing a grade looks at.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The raw roll's ceiling. A roll is `Value / ROLL_MAX`, from 0 (−10%) to 1 (+10%).
const ROLL_MAX: f64 = 0x3FFF_FFFF as f64;
/// A riven's top rank. Values scale by `(rank + 1) / (MAX_RANK + 1)`.
pub const RIVEN_MAX_RANK: u32 = 8;
/// What the stat tables are scaled by to give a rank-8 value at multiplier 1.
const TABLE_SCALE: f64 = 90.0;
/// Used when the catalog does not publish a weapon's disposition. Every weapon currently shares one.
const DEFAULT_DISPOSITION: f64 = 1.2;

/// One stat as the fingerprint records it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RivenRoll {
    pub tag: String,
    pub value: u64,
}

/// One unveiled riven, as the inventory recorded it. Nothing here is derived.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RivenRecord {
    /// The inventory row's id, so the same riven is recognisable across syncs.
    pub id: String,
    /// The riven's own type: `/Lotus/Upgrades/Mods/Randomized/LotusPistolRandomModRare`.
    pub riven_type: String,
    /// The weapon it is for (`compat`).
    pub weapon: String,
    pub rank: u32,
    pub rerolls: u32,
    pub mastery_req: u32,
    /// `AP_ATTACK` and friends, as the game spells it.
    pub polarity: Option<String>,
    pub buffs: Vec<RivenRoll>,
    pub curses: Vec<RivenRoll>,
}

// `RivenRecord` holds floats only by way of nothing: rolls are integers, so equality is exact.
impl Eq for RivenRecord {}
impl Eq for RivenRoll {}

#[derive(Deserialize)]
struct RawFingerprint {
    compat: Option<String>,
    #[serde(default)]
    lvl: u32,
    #[serde(default)]
    rerolls: u32,
    #[serde(rename = "lvlReq", default)]
    lvl_req: u32,
    pol: Option<String>,
    #[serde(default)]
    buffs: Vec<RawRoll>,
    #[serde(default)]
    curses: Vec<RawRoll>,
}

#[derive(Deserialize)]
struct RawRoll {
    #[serde(rename = "Tag")]
    tag: String,
    #[serde(rename = "Value")]
    value: u64,
}

/// Whether an `Upgrades` row's type is an unveiled riven. Veiled ones are `Raw…RandomMod`.
fn is_unveiled_riven(path: &str) -> bool {
    path.starts_with("/Lotus/Upgrades/Mods/Randomized/") && path.ends_with("RandomModRare")
}

/// The unveiled rivens in an inventory's `Upgrades` section. Rows that are not rivens, or whose
/// fingerprint does not read, are skipped: a riven the app cannot read is left out, not guessed.
pub fn extract_rivens(upgrades: &[serde_json::Value]) -> Vec<RivenRecord> {
    let mut rivens = Vec::new();
    for row in upgrades {
        let Some(path) = row.get("ItemType").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if !is_unveiled_riven(path) {
            continue;
        }
        let Some(fingerprint) = row
            .get("UpgradeFingerprint")
            .and_then(serde_json::Value::as_str)
            .and_then(|raw| serde_json::from_str::<RawFingerprint>(raw).ok())
        else {
            log::warn!("riven fingerprint unreadable for {path}");
            continue;
        };
        let Some(weapon) = fingerprint.compat else {
            continue;
        };
        if fingerprint.buffs.is_empty() {
            continue;
        }
        let id = row
            .get("ItemId")
            .and_then(|value| match value {
                serde_json::Value::String(id) => Some(id.clone()),
                serde_json::Value::Object(map) => map
                    .get("$oid")
                    .or_else(|| map.get("$id"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                _ => None,
            })
            .unwrap_or_else(|| format!("riven-{}", rivens.len()));
        let roll = |raw: RawRoll| RivenRoll {
            tag: raw.tag,
            value: raw.value,
        };
        rivens.push(RivenRecord {
            id,
            riven_type: path.to_owned(),
            weapon,
            rank: fingerprint.lvl.min(RIVEN_MAX_RANK),
            rerolls: fingerprint.rerolls,
            mastery_req: fingerprint.lvl_req,
            polarity: fingerprint.pol,
            buffs: fingerprint.buffs.into_iter().map(roll).collect(),
            curses: fingerprint.curses.into_iter().map(roll).collect(),
        });
    }
    rivens
}

/// One stat a riven type can roll.
#[derive(Clone, Debug)]
struct StatTemplate {
    base: f64,
    prefix: String,
    suffix: String,
    /// WFCD's label with `|val|` where the number goes and colour markup stripped.
    label: String,
}

#[derive(Clone, Debug)]
struct RivenType {
    base_drain: u32,
    stats: BTreeMap<String, StatTemplate>,
}

#[derive(Clone, Debug)]
struct Weapon {
    name: String,
    disposition: f64,
    image_name: Option<String>,
}

/// The riven stat tables and weapon facts, read from a WFCD item catalog.
#[derive(Clone, Debug, Default)]
pub struct RivenTables {
    types: BTreeMap<String, RivenType>,
    weapons: BTreeMap<String, Weapon>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfcdRow {
    unique_name: Option<String>,
    name: Option<String>,
    image_name: Option<String>,
    omega_attenuation: Option<f64>,
    base_drain: Option<i64>,
    #[serde(default)]
    upgrade_entries: Vec<WfcdUpgradeEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfcdUpgradeEntry {
    tag: String,
    prefix_tag: String,
    suffix_tag: String,
    #[serde(default)]
    upgrade_values: Vec<WfcdUpgradeValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfcdUpgradeValue {
    value: f64,
    loc_tag: Option<String>,
}

/// `|val|% <DT_POISON_COLOR>Toxin` → `|val|% Toxin`.
fn strip_markup(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut in_tag = false;
    for ch in label.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

impl RivenTables {
    /// Read the tables from a WFCD catalog: either the bare item array, or the app's cached
    /// generation file (`{"catalog": [...]}`).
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
        let mut tables = Self::default();
        // Row by row, so one row in a shape this does not expect costs that row, not the catalog.
        for row in rows
            .into_iter()
            .filter_map(|row| serde_json::from_value::<WfcdRow>(row).ok())
        {
            let Some(path) = row.unique_name else {
                continue;
            };
            if !row.upgrade_entries.is_empty() && is_unveiled_riven(&path) {
                let stats = row
                    .upgrade_entries
                    .into_iter()
                    .filter_map(|entry| {
                        let first = entry.upgrade_values.into_iter().next()?;
                        Some((
                            entry.tag,
                            StatTemplate {
                                base: first.value,
                                prefix: entry.prefix_tag,
                                suffix: entry.suffix_tag,
                                label: strip_markup(first.loc_tag.as_deref().unwrap_or("|val|")),
                            },
                        ))
                    })
                    .collect();
                tables.types.insert(
                    path,
                    RivenType {
                        base_drain: row
                            .base_drain
                            .and_then(|drain| u32::try_from(drain).ok())
                            .unwrap_or(9),
                        stats,
                    },
                );
            } else if let (Some(name), Some(disposition)) = (row.name, row.omega_attenuation) {
                tables.weapons.insert(
                    path,
                    Weapon {
                        name,
                        disposition,
                        image_name: row.image_name,
                    },
                );
            }
        }
        Ok(tables)
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// Every stat a riven type lists, as (tag, label), spliced ones included.
    pub fn stat_options(&self, riven_type: &str) -> Vec<(String, String)> {
        self.types
            .get(riven_type)
            .map(|kind| {
                kind.stats
                    .iter()
                    .map(|(tag, template)| {
                        let label = template
                            .label
                            .replace("|val|%", "")
                            .replace("|val|s", "")
                            .replace("|val|", "")
                            .replace("|STAT1|%", "")
                            .trim()
                            .to_owned();
                        (tag.clone(), label)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A riven as the player would read it. `None` when its type is not in the tables.
    pub fn view(&self, record: &RivenRecord) -> Option<RivenView> {
        let kind = self.types.get(&record.riven_type)?;
        let weapon = self.weapons.get(&record.weapon);
        let disposition = weapon.map_or(DEFAULT_DISPOSITION, |weapon| weapon.disposition);
        let weapon_name = weapon.map_or_else(
            || fallback_weapon_name(&record.weapon),
            |weapon| weapon.name.clone(),
        );
        let (buff_mult, curse_mult) = slot_multipliers(record.buffs.len(), record.curses.len());

        let stat = |roll: &RivenRoll, curse: bool| -> RivenStatView {
            let template = kind.stats.get(&roll.tag);
            let base = template.map_or(0.0, |template| template.base);
            let multiplier = if curse { curse_mult } else { buff_mult };
            // At rank 8 and a roll of exactly 1.0, signed so a curse reads as the penalty it is.
            let sign = if curse { -1.0 } else { 1.0 };
            let centre = base * TABLE_SCALE * multiplier * disposition * sign;
            let fraction = (roll.value as f64 / ROLL_MAX).clamp(0.0, 1.0);
            let factor = 0.9 + 0.2 * fraction;
            // How far above or below the middle of its range this roll landed, in percent. For a
            // negative, smaller is better, so its quality is the opposite of its roll.
            let roll_percent = (factor - 1.0) * 100.0;
            let quality = if curse { -roll_percent } else { roll_percent };
            let label = template.map_or_else(|| format!("|val| {}", roll.tag), |t| t.label.clone());
            let format = if label.contains("Damage to ") {
                StatFormat::Multiplier
            } else if label.contains("|val|%") {
                StatFormat::Percent
            } else {
                StatFormat::Plain
            };
            RivenStatView {
                tag: roll.tag.clone(),
                label: label
                    .replace("|val|%", "")
                    .replace("|val|", "")
                    .trim()
                    .to_owned(),
                format,
                curse,
                max_rank_value: centre * factor,
                max_rank_min: centre * if centre >= 0.0 { 0.9 } else { 1.1 },
                max_rank_max: centre * if centre >= 0.0 { 1.1 } else { 0.9 },
                roll_percent,
                grade: grade(quality).to_owned(),
                known: template.is_some(),
            }
        };

        // The name orders the positives by roll, highest first: every positive but the last
        // gives its prefix, the last gives its suffix.
        let mut by_roll: Vec<&RivenRoll> = record.buffs.iter().collect();
        by_roll.sort_by_key(|roll| std::cmp::Reverse(roll.value));
        let parts: Vec<&StatTemplate> = by_roll
            .iter()
            .filter_map(|roll| kind.stats.get(&roll.tag))
            .collect();
        let name = riven_name(&parts);

        Some(RivenView {
            id: record.id.clone(),
            weapon: weapon_name,
            weapon_path: record.weapon.clone(),
            weapon_image: weapon.and_then(|weapon| weapon.image_name.clone()),
            name,
            rank: record.rank,
            max_rank: RIVEN_MAX_RANK,
            rerolls: record.rerolls,
            mastery_req: record.mastery_req,
            polarity: record
                .polarity
                .as_deref()
                .map(polarity_name)
                .map(str::to_owned),
            drain: kind.base_drain + 1 + record.rank,
            disposition,
            stats: record
                .buffs
                .iter()
                .map(|roll| stat(roll, false))
                .chain(record.curses.iter().map(|roll| stat(roll, true)))
                .collect(),
        })
    }
}

/// The multipliers for positives and the negative, by how many of each the riven has.
fn slot_multipliers(buffs: usize, curses: usize) -> (f64, f64) {
    match (buffs, curses > 0) {
        (2, false) => (0.99, 0.0),
        (2, true) => (1.2375, 0.495),
        (3, false) => (0.75, 0.0),
        (3, true) => (0.9375, 0.75),
        _ => (1.0, 1.0),
    }
}

fn riven_name(parts: &[&StatTemplate]) -> String {
    let Some((last, rest)) = parts.split_last() else {
        return String::new();
    };
    let mut name = rest
        .iter()
        .map(|part| part.prefix.as_str())
        .collect::<Vec<_>>()
        .join("-");
    name.push_str(&last.suffix);
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The letter for a roll that landed `quality` percent above (or below) the middle of its range.
fn grade(quality: f64) -> &'static str {
    match quality {
        q if q >= 9.5 => "S",
        q if q >= 7.5 => "A+",
        q if q >= 5.5 => "A",
        q if q >= 3.5 => "A-",
        q if q >= 1.5 => "B+",
        q if q >= -1.5 => "B",
        q if q >= -3.5 => "B-",
        q if q >= -5.5 => "C+",
        q if q >= -7.5 => "C",
        q if q >= -9.5 => "C-",
        _ => "F",
    }
}

fn polarity_name(game: &str) -> &str {
    match game {
        "AP_ATTACK" => "Madurai",
        "AP_DEFENSE" => "Vazarin",
        "AP_TACTIC" => "Naramon",
        "AP_POWER" => "Zenurik",
        "AP_WARD" => "Unairu",
        "AP_UMBRA" => "Umbra",
        "AP_PRECEPT" => "Penjaga",
        "AP_ANY" => "Aura",
        other => other,
    }
}

/// `/Lotus/Weapons/Tenno/Akimbo/DualMagnus` → `DualMagnus`, for a weapon the catalog lacks.
fn fallback_weapon_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatFormat {
    /// `+26.2% Critical Chance`
    Percent,
    /// `x1.04 Damage to Corpus`: shown as 1 plus the value.
    Multiplier,
    /// `+1.2 Punch Through`
    Plain,
}

/// One stat, ready to show. Values are at rank 8; scale by `(rank + 1) / 9` for another rank.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RivenStatView {
    pub tag: String,
    pub label: String,
    pub format: StatFormat,
    pub curse: bool,
    /// The stat at rank 8, as a fraction (0.262 is 26.2%), signed.
    pub max_rank_value: f64,
    pub max_rank_min: f64,
    pub max_rank_max: f64,
    /// Where the roll landed, −10 to +10.
    pub roll_percent: f64,
    pub grade: String,
    /// False when the stat's tag is not in the tables, so its number is meaningless.
    pub known: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RivenView {
    pub id: String,
    pub weapon: String,
    /// The weapon's game path, which is how the market's riven list names it.
    pub weapon_path: String,
    pub weapon_image: Option<String>,
    pub name: String,
    pub rank: u32,
    pub max_rank: u32,
    pub rerolls: u32,
    pub mastery_req: u32,
    pub polarity: Option<String>,
    pub drain: u32,
    pub disposition: f64,
    pub stats: Vec<RivenStatView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOTGUN: &str = "/Lotus/Upgrades/Mods/Randomized/LotusShotgunRandomModRare";
    const EXERGIS: &str = "/Lotus/Weapons/Corpus/LongGuns/CrpShapeBlast/CrpShapeBlastShotgun";

    fn tables(disposition: f64) -> RivenTables {
        let catalog = serde_json::json!([
            {
                "uniqueName": SHOTGUN,
                "baseDrain": 9,
                "upgradeEntries": [
                    {"tag": "WeaponToxinDamageMod", "prefixTag": "toxi", "suffixTag": "tox",
                     "upgradeValues": [{"value": 0.01, "locTag": "|val|% <DT_POISON_COLOR>Toxin"}]},
                    {"tag": "WeaponFireIterationsMod", "prefixTag": "sati", "suffixTag": "can",
                     "upgradeValues": [{"value": 0.0133, "locTag": "|val|% Multishot"}]},
                    {"tag": "WeaponFactionDamageCorpus", "prefixTag": "manti", "suffixTag": "tron",
                     "upgradeValues": [{"value": 0.005, "locTag": "|val| Damage to Corpus"}]},
                    {"tag": "WeaponZoomFovMod", "prefixTag": "hera", "suffixTag": "lis",
                     "upgradeValues": [{"value": 0.00467, "locTag": "|val|% Zoom"}]}
                ]
            },
            {"uniqueName": EXERGIS, "name": "Exergis", "omegaAttenuation": disposition}
        ]);
        RivenTables::from_wfcd_json(&serde_json::to_vec(&catalog).unwrap()).unwrap()
    }

    fn row(fingerprint: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "ItemType": SHOTGUN,
            "ItemId": {"$oid": "abc"},
            "UpgradeFingerprint": fingerprint.to_string(),
        })
    }

    /// The Exergis from AlecaFrame's own screenshot, taken when its disposition was 1.1:
    /// +8.8% Toxin (A), +11% Multishot (B), x1.04 Damage to Corpus, rank 0.
    #[test]
    fn reproduces_a_known_riven() {
        let roll = |factor: f64| ((factor - 0.9) / 0.2 * ROLL_MAX) as u64;
        let records = extract_rivens(&[row(serde_json::json!({
            "compat": EXERGIS, "lvl": 0, "rerolls": 4, "lvlReq": 10, "pol": "AP_TACTIC",
            "buffs": [
                {"Tag": "WeaponToxinDamageMod", "Value": roll(8.8 / 8.25)},
                {"Tag": "WeaponFireIterationsMod", "Value": roll(1.0)},
                {"Tag": "WeaponFactionDamageCorpus", "Value": roll(0.95)}
            ],
            "curses": []
        }))]);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "abc");
        let view = tables(1.1).view(&records[0]).unwrap();
        assert_eq!(view.name, "Toxi-satitron");
        assert_eq!(view.weapon, "Exergis");
        assert_eq!(view.drain, 10);
        let at_rank0 = |stat: &RivenStatView| stat.max_rank_value / 9.0;
        assert!((at_rank0(&view.stats[0]) - 0.088).abs() < 0.0005);
        assert!((at_rank0(&view.stats[1]) - 0.11).abs() < 0.0005);
        assert!((at_rank0(&view.stats[2]) - 0.04).abs() < 0.002);
        assert_eq!(view.stats[0].grade, "A");
        assert_eq!(view.stats[1].grade, "B");
        assert_eq!(view.stats[2].format, StatFormat::Multiplier);
        assert_eq!(view.stats[0].label, "Toxin");
    }

    #[test]
    fn a_negative_is_signed_and_graded_by_how_small_it_is() {
        let records = extract_rivens(&[row(serde_json::json!({
            "compat": EXERGIS, "lvl": 8,
            "buffs": [
                {"Tag": "WeaponToxinDamageMod", "Value": 0},
                {"Tag": "WeaponFireIterationsMod", "Value": 0x3FFF_FFFF_u64}
            ],
            "curses": [{"Tag": "WeaponZoomFovMod", "Value": 0}]
        }))]);
        let view = tables(1.2).view(&records[0]).unwrap();
        let curse = &view.stats[2];
        assert!(curse.curse);
        assert!(curse.max_rank_value < 0.0);
        // The lowest roll on a negative is the mildest penalty: the best it can be.
        assert_eq!(curse.grade, "S");
        assert_eq!(view.stats[0].grade, "F");
        assert_eq!(view.name, "Satitox");
        assert!(
            curse.max_rank_min <= curse.max_rank_value
                && curse.max_rank_value <= curse.max_rank_max
        );
    }

    #[test]
    fn skips_veiled_rivens_and_ordinary_mods() {
        let rows = [
            serde_json::json!({"ItemType": "/Lotus/Upgrades/Mods/Randomized/RawShotgunRandomMod",
                               "UpgradeFingerprint": "{\"challenge\":{}}"}),
            serde_json::json!({"ItemType": "/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod",
                               "UpgradeFingerprint": "{\"lvl\":10}"}),
        ];
        assert!(extract_rivens(&rows).is_empty());
    }
}
