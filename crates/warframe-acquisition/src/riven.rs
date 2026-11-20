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
    /// The riven type that fits it, where its category says.
    riven_type: Option<&'static str>,
}

/// The riven type a weapon takes, from WFCD's category and type.
fn riven_type_for(category: Option<&str>, kind: Option<&str>) -> Option<&'static str> {
    Some(match (category?, kind.unwrap_or("")) {
        ("Primary", "Shotgun") => "/Lotus/Upgrades/Mods/Randomized/LotusShotgunRandomModRare",
        ("Primary", _) => "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare",
        ("Secondary", _) => "/Lotus/Upgrades/Mods/Randomized/LotusPistolRandomModRare",
        ("Melee", _) => "/Lotus/Upgrades/Mods/Randomized/PlayerMeleeWeaponRandomModRare",
        ("Arch-Gun", _) => "/Lotus/Upgrades/Mods/Randomized/LotusArchgunRandomModRare",
        _ => return None,
    })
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
    category: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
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
                        riven_type: riven_type_for(row.category.as_deref(), row.kind.as_deref()),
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

/// One stat line as read off the screen: "+138.7% Cold", "x1.68 Damage to Corpus".
#[derive(Clone, Debug, PartialEq)]
pub struct ReadLine {
    pub text: String,
    /// The value as shown, sign and unit included: "+138.7%", "x1.68".
    pub shown: String,
    /// The number as read, which OCR may have prefixed with a stray digit.
    pub value: f64,
    pub negative: bool,
    pub multiplier: bool,
    pub label: String,
}

/// Parse OCR'd lines into stat lines; titles and noise are dropped.
pub fn parse_read_lines(text: &str) -> Vec<ReadLine> {
    static LINE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let line = LINE.get_or_init(|| {
        regex::Regex::new(r"(?P<sign>[+\-x×~])?\s*(?P<num>\d[\d,]*(?:\.\d+)?)\s*(?P<pct>%)?\s*[^A-Za-z]*(?P<label>[A-Za-z][A-Za-z ']+[A-Za-z])")
            .expect("line pattern")
    });
    text.lines()
        .filter_map(|raw| {
            let captures = line.captures(raw)?;
            let sign = captures.name("sign").map(|m| m.as_str());
            let value: f64 = captures["num"].replace(',', "").parse().ok()?;
            Some(ReadLine {
                text: raw.trim().to_owned(),
                shown: format!(
                    "{}{}{}",
                    sign.unwrap_or(""),
                    &captures["num"],
                    captures.name("pct").map_or("", |m| m.as_str())
                ),
                value,
                negative: matches!(sign, Some("-" | "~")),
                multiplier: matches!(sign, Some("x" | "×")),
                label: captures["label"].trim().to_owned(),
            })
        })
        .collect()
}

/// A read stat, graded.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadStat {
    /// The stat's tag, where it was recognised.
    pub tag: Option<String>,
    pub label: String,
    /// As shown, e.g. "+138.7%".
    pub shown: String,
    pub curse: bool,
    /// Where the roll landed in its range, 0 (lowest) to 100 (highest).
    pub roll: f64,
    pub grade: String,
    /// Whether the stat was recognised and its value made sense; otherwise `roll` is meaningless.
    pub known: bool,
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphabetic)
        .flat_map(char::to_lowercase)
        .collect()
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            current[j + 1] = (previous[j] + usize::from(ca != *cb))
                .min(previous[j + 1] + 1)
                .min(current[j] + 1);
        }
        previous = current;
    }
    previous[b.len()]
}

impl RivenTables {
    /// Grade stats read off the cycle screen for a riven of `riven_type` at `rank`.
    pub fn grade_read(&self, riven_type: &str, rank: u32, lines: &[ReadLine]) -> Vec<ReadStat> {
        let Some(kind) = self.types.get(riven_type) else {
            return Vec::new();
        };
        // Lines naming no stat this riven has are noise from the card art, and must not count
        // towards the layout that sets every other stat's multiplier.
        let names = |label: &str| {
            let wanted = letters(label);
            kind.stats.values().any(|template| {
                let name = letters(&clean_label(&template.label));
                name.starts_with(&wanted)
                    || wanted.starts_with(&name)
                    || edit_distance(&wanted, &name) <= 2
            })
        };
        let lines: Vec<&ReadLine> = lines.iter().filter(|line| names(&line.label)).collect();
        let curses = lines
            .iter()
            .filter(|line| line.negative || (line.multiplier && line.value < 1.0))
            .count();
        let buffs = lines.len() - curses;
        let (buff_mult, curse_mult) = slot_multipliers(buffs, curses);
        let scale = f64::from(rank.min(RIVEN_MAX_RANK) + 1) / f64::from(RIVEN_MAX_RANK + 1);
        lines
            .into_iter()
            .map(|line| {
                let curse = line.negative || (line.multiplier && line.value < 1.0);
                let wanted = letters(&line.label);
                let template = kind
                    .stats
                    .iter()
                    .map(|(tag, template)| {
                        let name = letters(&clean_label(&template.label));
                        // A label can carry a note the screen drops: "Fire Rate (x2 for Bows)". A
                        // prefix counts by how much it leaves over, so "Damage to Corpus" picks
                        // itself and not "Damage".
                        let distance = if name == wanted {
                            0
                        } else if name.starts_with(&wanted) || wanted.starts_with(&name) {
                            name.len().abs_diff(wanted.len())
                        } else {
                            100 + edit_distance(&wanted, &name)
                        };
                        (distance, (tag, template))
                    })
                    .min_by_key(|(distance, _)| *distance)
                    .filter(|(distance, _)| *distance <= 102)
                    .map(|(_, found)| found);
                let mult = if curse { curse_mult } else { buff_mult };
                let shown = line.shown.clone();
                let Some((tag, template)) = template else {
                    return ReadStat {
                        tag: None,
                        label: line.label.clone(),
                        shown,
                        curse,
                        roll: 0.0,
                        grade: "?".into(),
                        known: false,
                    };
                };
                let label = clean_label(&template.label);
                let centre =
                    (template.base * TABLE_SCALE * mult * DEFAULT_DISPOSITION * scale).abs();
                // The number in the stat's own unit: a fraction for %, the bonus for a multiplier.
                let magnitude = |value: f64| {
                    if line.multiplier {
                        (value - 1.0).abs()
                    } else if label_is_plain(&template.label) {
                        value
                    } else {
                        value / 100.0
                    }
                };
                // OCR reads a "+" as a leading "1" now and then; drop it if that makes sense of it.
                let candidates = number_variants(&line.shown, line.value);
                let found = candidates
                    .iter()
                    .filter(|value| value.is_finite())
                    .map(|value| (*value, magnitude(*value) / centre))
                    .find(|(_, factor)| (0.89..=1.11).contains(factor));
                match found {
                    Some((value, factor)) => {
                        // Shown as the game shows it, with any OCR slip undone.
                        let shown = if line.multiplier {
                            format!("x{value}")
                        } else {
                            let unit = if line.shown.ends_with('%') { "%" } else { "" };
                            format!("{}{value}{unit}", if curse { "-" } else { "+" })
                        };
                        let factor = factor.clamp(0.9, 1.1);
                        let roll_percent = (factor - 1.0) * 100.0;
                        let quality = if curse { -roll_percent } else { roll_percent };
                        ReadStat {
                            tag: Some(tag.clone()),
                            label,
                            shown,
                            curse,
                            roll: (factor - 0.9) / 0.2 * 100.0,
                            grade: grade(quality).to_owned(),
                            known: true,
                        }
                    }
                    None => ReadStat {
                        tag: Some(tag.clone()),
                        label,
                        shown,
                        curse,
                        roll: 0.0,
                        grade: "?".into(),
                        known: false,
                    },
                }
            })
            .collect()
    }

    /// The riven type for a card title that starts with a weapon's name ("Astilla Gelitron"), and
    /// that weapon's name. The longest weapon name that fits wins, so "Kuva Bramma" beats "Kuva".
    pub fn riven_type_for_title(&self, title: &str) -> Option<(&str, &str)> {
        let title = title.to_lowercase();
        self.weapons
            .values()
            .filter(|weapon| {
                let name = weapon.name.to_lowercase();
                title.starts_with(&name) && title[name.len()..].starts_with(' ')
            })
            .filter_map(|weapon| Some((weapon.riven_type?, weapon.name.as_str())))
            .max_by_key(|(_, name)| name.len())
    }

    /// The path of the weapon with this exact name.
    pub fn weapon_path(&self, name: &str) -> Option<&str> {
        self.weapons
            .iter()
            .find(|(_, weapon)| weapon.name.eq_ignore_ascii_case(name))
            .map(|(path, _)| path.as_str())
    }

    /// Every weapon that takes a riven: (path, name, riven kind, image file), by name.
    pub fn riven_weapons(&self) -> Vec<(String, String, &'static str, Option<String>)> {
        let mut list: Vec<_> = self
            .weapons
            .iter()
            .filter_map(|(path, weapon)| {
                let kind = match weapon.riven_type? {
                    t if t.contains("Shotgun") => "Shotgun",
                    t if t.contains("ModularPistol") => "Kitgun",
                    t if t.contains("ModularMelee") => "Zaw",
                    t if t.contains("Rifle") => "Rifle",
                    t if t.contains("Pistol") => "Pistol",
                    t if t.contains("Melee") => "Melee",
                    t if t.contains("Archgun") => "Arch-Gun",
                    _ => "Other",
                };
                Some((
                    path.clone(),
                    weapon.name.clone(),
                    kind,
                    weapon.image_name.clone(),
                ))
            })
            .collect();
        list.sort_by(|a, b| a.1.cmp(&b.1));
        list.dedup_by(|a, b| a.1 == b.1);
        list
    }

    /// The riven types in the tables, for a reading whose riven is not known.
    pub fn riven_types(&self) -> impl Iterator<Item = &str> {
        self.types.keys().map(String::as_str)
    }
}

/// `|val|% Critical Chance` → `Critical Chance`.
fn clean_label(label: &str) -> String {
    label
        .replace("|val|%", "")
        .replace("|val|s", "")
        .replace("|STAT1|%", "")
        .replace("|val|", "")
        .trim()
        .to_owned()
}

fn label_is_plain(label: &str) -> bool {
    !label.contains("|val|%")
}

/// The value as read, then readings of it with one OCR slip undone: a "+" read as a leading "1",
/// or one digit read as a look-alike. Only a variant that lands inside the stat's range is used,
/// and that range is ±10%, so a wrong guess rarely survives.
fn number_variants(shown: &str, value: f64) -> Vec<f64> {
    const LOOKALIKES: [(char, &[char]); 8] = [
        ('0', &['6', '8', '9']),
        ('6', &['0', '8', '5']),
        ('8', &['0', '6', '3']),
        ('5', &['6', '3']),
        ('1', &['7', '4']),
        ('7', &['1']),
        ('3', &['8', '5']),
        ('9', &['0', '8']),
    ];
    let digits: String = shown
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut out = vec![value, strip_leading_one(value)];
    for (index, ch) in digits.char_indices() {
        let Some((_, swaps)) = LOOKALIKES.iter().find(|(from, _)| *from == ch) else {
            continue;
        };
        for swap in *swaps {
            let mut variant = digits.clone();
            variant.replace_range(index..index + 1, &swap.to_string());
            if let Ok(parsed) = variant.parse::<f64>() {
                out.push(parsed);
            }
        }
    }
    out
}

/// "1107.9" → 107.9: the value without its first digit.
fn strip_leading_one(value: f64) -> f64 {
    let text = format!("{value}");
    text.strip_prefix('1')
        .filter(|rest| !rest.is_empty() && !rest.starts_with('.'))
        .and_then(|rest| rest.parse().ok())
        .unwrap_or(f64::NAN)
}

#[cfg(test)]
mod read_tests {
    use super::*;

    const SHOTGUN: &str = "/Lotus/Upgrades/Mods/Randomized/LotusShotgunRandomModRare";

    fn tables() -> RivenTables {
        let catalog = serde_json::json!([{
            "uniqueName": SHOTGUN,
            "upgradeEntries": [
                {"tag": "WeaponFreezeDamageMod", "prefixTag": "geli", "suffixTag": "do", "upgradeValues": [{"value": 0.01, "locTag": "|val|% <DT_FREEZE_COLOR>Cold"}]},
                {"tag": "WeaponFactionDamageCorpus", "prefixTag": "manti", "suffixTag": "tron", "upgradeValues": [{"value": 0.005, "locTag": "|val| Damage to Corpus"}]},
                {"tag": "WeaponProcTimeMod", "prefixTag": "deci", "suffixTag": "des", "upgradeValues": [{"value": 0.0111, "locTag": "|val|% Status Duration"}]},
                {"tag": "WeaponCritChanceMod", "prefixTag": "crita", "suffixTag": "cron", "upgradeValues": [{"value": 0.01, "locTag": "|val|% Critical Chance"}]},
                {"tag": "WeaponElectricityDamageMod", "prefixTag": "vexi", "suffixTag": "tio", "upgradeValues": [{"value": 0.01, "locTag": "|val|% <DT_ELECTRICITY_COLOR>Electricity"}]}
            ]
        }]);
        RivenTables::from_wfcd_json(&serde_json::to_vec(&catalog).unwrap()).unwrap()
    }

    /// The Astilla cycle screen, as tesseract read it.
    #[test]
    fn grades_the_cycle_screen() {
        let new = parse_read_lines(
            "Astilla Gelitron\n{ b +138.7% *#Cold\n| x1.68 Damage to Corpus ’\no . v & -65% Status Duration",
        );
        assert_eq!(new.len(), 3, "the title is not a stat: {new:?}");
        let graded = tables().grade_read(SHOTGUN, 8, &new);
        assert!(graded.iter().all(|stat| stat.known), "{graded:?}");
        assert!((graded[0].roll - 69.0).abs() < 2.0, "{graded:?}");
        assert!((graded[1].roll - 59.0).abs() < 4.0, "{graded:?}");
        assert!(
            graded[2].curse && graded[2].roll > 90.0,
            "a big negative is a bad roll: {graded:?}"
        );

        let old = parse_read_lines(
            "Astilla Vexicron\n+105.4% Critical Chance\nv &, 1107.9% % Electricity 4",
        );
        let graded = tables().grade_read(SHOTGUN, 8, &old);
        assert!(
            graded.iter().all(|stat| stat.known),
            "a '+' read as '1' is recovered: {graded:?}"
        );
        assert!((graded[0].roll - 43.0).abs() < 2.0, "{graded:?}");
        assert_eq!(graded[1].label, "Electricity");
    }

    /// "Damage to Corpus" is not "Damage", though one starts with the other.
    #[test]
    fn prefers_the_closest_stat_name() {
        let mut catalog: serde_json::Value = serde_json::from_slice(&serde_json::to_vec(&serde_json::json!([{
            "uniqueName": SHOTGUN,
            "upgradeEntries": [
                {"tag": "WeaponDamageAmountMod", "prefixTag": "visi", "suffixTag": "ata", "upgradeValues": [{"value": 0.0244, "locTag": "|val|% Damage"}]},
                {"tag": "WeaponFactionDamageCorpus", "prefixTag": "manti", "suffixTag": "tron", "upgradeValues": [{"value": 0.005, "locTag": "|val| Damage to Corpus"}]}
            ]
        }])).unwrap()).unwrap();
        let tables =
            RivenTables::from_wfcd_json(&serde_json::to_vec(&catalog.take()).unwrap()).unwrap();
        let graded = tables.grade_read(
            SHOTGUN,
            8,
            &parse_read_lines("+90% Damage\nx1.33 Damage to Corpus"),
        );
        assert_eq!(graded[1].label, "Damage to Corpus");
    }

    /// The same screen read worse: an icon as "x", a 6 as a 0, and a line of art noise.
    #[test]
    fn survives_common_misreads() {
        let lines = parse_read_lines(
            "Astilla Gelitron\n+138.7% xCold\nx1.68 Damage to Corpus\n-05% Status Duration\nt b V7 NWer",
        );
        let graded = tables().grade_read(SHOTGUN, 8, &lines);
        assert_eq!(graded.len(), 3, "the noise line is dropped: {graded:?}");
        assert!(graded.iter().all(|stat| stat.known), "{graded:?}");
        assert!(
            (graded[0].roll - 69.0).abs() < 2.0,
            "the layout is still 2+1: {graded:?}"
        );
        assert!(
            graded[2].curse && graded[2].roll > 90.0,
            "-05% is read as -65%: {graded:?}"
        );
    }
}
