//! The account's gear as it is set up: every frame, weapon and companion with its loadouts.
//!
//! Read from the same inventory response as everything else: each equipment row carries its
//! `Configs` (loadouts A, B, C) with the mods, arcanes and rivens slotted in each, plus forma,
//! feature flags and Archon Shards. Field names follow the game's inventory format, as documented
//! by SpaceNinjaServer's open reimplementation; nothing is requested beyond the one inventory read.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The inventory sections that hold gear, and what each is.
pub const ARSENAL_SECTIONS: [(&str, &str); 16] = [
    ("Suits", "warframe"),
    ("LongGuns", "primary"),
    ("Pistols", "secondary"),
    ("Melee", "melee"),
    ("Sentinels", "companion"),
    ("SentinelWeapons", "companion_weapon"),
    ("KubrowPets", "companion"),
    ("MoaPets", "companion"),
    ("SpaceSuits", "archwing"),
    ("SpaceGuns", "archgun"),
    ("SpaceMelee", "archmelee"),
    ("MechSuits", "necramech"),
    ("OperatorAmps", "amp"),
    ("Hoverboards", "kdrive"),
    ("SpecialItems", "exalted"),
    ("CrewShipWeapons", "railjack"),
];

/// The game's feature bits on a piece of gear.
pub mod features {
    /// Orokin Catalyst or Reactor.
    pub const DOUBLE_CAPACITY: u64 = 1;
    /// Exilus adapter.
    pub const UTILITY_SLOT: u64 = 2;
    pub const GILDED: u64 = 8;
    pub const ARCANE_SLOT: u64 = 32;
    pub const INCARNON_GENESIS: u64 = 64;
}

/// One slot's contents as the inventory names it: an instance id or a type path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", content = "value", rename_all = "snake_case")]
pub enum SlotRef {
    /// A ranked mod, arcane or riven, by its `Upgrades` row id.
    Id(String),
    /// An unranked mod, by type.
    Path(String),
}

/// One ranked copy the slots may point at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeCopy {
    pub item_type: String,
    pub rank: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loadout {
    /// The player's name for the config, where set.
    pub name: Option<String>,
    pub slots: Vec<SlotRef>,
    /// A Helminth-subsumed ability in this config, and which of the frame's four it replaces.
    #[serde(default)]
    pub ability_override: Option<AbilityOverride>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilityOverride {
    pub ability: String,
    /// 0-based slot of the ability it replaces.
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArsenalItem {
    pub id: String,
    pub section: String,
    pub item_type: String,
    pub custom_name: Option<String>,
    pub xp: u64,
    pub forma: u32,
    pub features: u64,
    /// Archon Shard type paths, frames only.
    pub shards: Vec<String>,
    /// Loadouts with anything slotted; empty ones are left out.
    pub loadouts: Vec<Loadout>,
}

/// Everything the arsenal needs from one inventory read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arsenal {
    pub items: Vec<ArsenalItem>,
    /// Ranked copies by instance id, for resolving `SlotRef::Id`.
    pub upgrades: BTreeMap<String, UpgradeCopy>,
    /// Every field name seen on gear rows, so what the inventory offers can be checked. Names
    /// only, never values.
    pub seen_fields: BTreeSet<String>,
}

fn object_id(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(id) => Some(id.clone()),
        serde_json::Value::Object(map) => map
            .get("$oid")
            .or_else(|| map.get("$id"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

fn slot(value: &serde_json::Value) -> Option<SlotRef> {
    match value {
        serde_json::Value::String(text) if text.starts_with("/Lotus/") => {
            Some(SlotRef::Path(text.clone()))
        }
        serde_json::Value::String(text) if !text.is_empty() => Some(SlotRef::Id(text.clone())),
        serde_json::Value::Object(_) => object_id(value).map(SlotRef::Id),
        _ => None,
    }
}

/// The rank a ranked copy was fused to, from its fingerprint.
fn fingerprint_rank(row: &serde_json::Value) -> u32 {
    row.get("UpgradeFingerprint")
        .and_then(serde_json::Value::as_str)
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|parsed| parsed.get("lvl")?.as_u64())
        .and_then(|rank| u32::try_from(rank).ok())
        .unwrap_or(0)
}

/// Pull the arsenal out of a parsed inventory. Rows that do not read are skipped.
pub fn extract_arsenal(inventory: &serde_json::Value) -> Arsenal {
    let mut arsenal = Arsenal::default();
    for (section, kind) in ARSENAL_SECTIONS {
        let Some(rows) = inventory.get(section).and_then(serde_json::Value::as_array) else {
            continue;
        };
        for row in rows {
            if let Some(map) = row.as_object() {
                arsenal.seen_fields.extend(map.keys().cloned());
                // Per-loadout fields, marked as such.
                for config in map
                    .get("Configs")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_object)
                {
                    arsenal
                        .seen_fields
                        .extend(config.keys().map(|key| format!("Configs.{key}")));
                }
            }
            let Some(item_type) = row.get("ItemType").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(id) = row.get("ItemId").and_then(object_id) else {
                continue;
            };
            let loadouts = row
                .get("Configs")
                .and_then(serde_json::Value::as_array)
                .map(|configs| {
                    configs
                        .iter()
                        .map(|config| Loadout {
                            name: config
                                .get("Name")
                                .and_then(serde_json::Value::as_str)
                                .filter(|name| !name.is_empty())
                                .map(str::to_owned),
                            slots: config
                                .get("Upgrades")
                                .and_then(serde_json::Value::as_array)
                                .map(|slots| slots.iter().filter_map(slot).collect())
                                .unwrap_or_default(),
                            ability_override: config.get("AbilityOverride").and_then(|value| {
                                Some(AbilityOverride {
                                    ability: value.get("Ability")?.as_str()?.to_owned(),
                                    index: u32::try_from(value.get("Index")?.as_u64()?).ok()?,
                                })
                            }),
                        })
                        .filter(|loadout| {
                            !loadout.slots.is_empty() || loadout.ability_override.is_some()
                        })
                        .collect()
                })
                .unwrap_or_default();
            let number = |key: &str| {
                row.get(key)
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
            };
            arsenal.items.push(ArsenalItem {
                id,
                section: kind.to_owned(),
                item_type: item_type.to_owned(),
                custom_name: row
                    .get("ItemName")
                    .and_then(serde_json::Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
                xp: number("XP"),
                forma: u32::try_from(number("Polarized")).unwrap_or(u32::MAX),
                features: number("Features"),
                shards: row
                    .get("ArchonCrystalUpgrades")
                    .and_then(serde_json::Value::as_array)
                    .map(|shards| {
                        shards
                            .iter()
                            .filter_map(|shard| {
                                Some(shard.get("UpgradeType")?.as_str()?.to_owned())
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                loadouts,
            });
        }
    }
    if let Some(rows) = inventory
        .get("Upgrades")
        .and_then(serde_json::Value::as_array)
    {
        for row in rows {
            let (Some(id), Some(item_type)) = (
                row.get("ItemId").and_then(object_id),
                row.get("ItemType").and_then(serde_json::Value::as_str),
            ) else {
                continue;
            };
            arsenal.upgrades.insert(
                id,
                UpgradeCopy {
                    item_type: item_type.to_owned(),
                    rank: fingerprint_rank(row),
                },
            );
        }
    }
    arsenal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_gear_loadouts_forma_features_and_shards() {
        let inventory = serde_json::json!({
            "LongGuns": [{
                "ItemType": "/Lotus/Weapons/Tenno/Rifle/BratonPrime",
                "ItemId": {"$oid": "gun1"},
                "XP": 450000, "Polarized": 3, "Features": 1,
                "ItemName": "Braty",
                "Configs": [
                    {"Upgrades": [{"$oid": "mod1"}, "/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod", "", null], "Name": "Steel"},
                    {"Upgrades": []},
                    {}
                ]
            }],
            "Suits": [{
                "ItemType": "/Lotus/Powersuits/Ninja/AshPrime",
                "ItemId": {"$oid": "frame1"},
                "ArchonCrystalUpgrades": [{"UpgradeType": "/Lotus/Upgrades/Invigorations/ArchonCrystalUpgrades/ArchonCrystalUpgradeWarframeAbilityStrength", "Color": "ACC_RED"}, {}],
                "Configs": [{"Upgrades": [], "AbilityOverride": {"Ability": "/Lotus/Powersuits/PowersuitAbilities/Helminth/RoarAbility", "Index": 2}}]
            }],
            "Upgrades": [
                {"ItemType": "/Lotus/Upgrades/Mods/Rifle/Expert/WeaponFireIterationsModExpert", "ItemId": {"$oid": "mod1"}, "UpgradeFingerprint": "{\"lvl\":10}"},
                {"ItemType": "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare", "ItemId": {"$oid": "riv1"}, "UpgradeFingerprint": "{\"lvl\":8,\"buffs\":[]}"}
            ]
        });
        let arsenal = extract_arsenal(&inventory);
        assert_eq!(arsenal.items.len(), 2);
        let gun = arsenal
            .items
            .iter()
            .find(|item| item.section == "primary")
            .unwrap();
        assert_eq!(
            (gun.forma, gun.features & features::DOUBLE_CAPACITY),
            (3, 1)
        );
        assert_eq!(gun.custom_name.as_deref(), Some("Braty"));
        assert_eq!(gun.loadouts.len(), 1, "empty configs are left out");
        assert_eq!(gun.loadouts[0].name.as_deref(), Some("Steel"));
        assert_eq!(
            gun.loadouts[0].slots,
            [
                SlotRef::Id("mod1".into()),
                SlotRef::Path("/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod".into())
            ]
        );
        assert_eq!(arsenal.upgrades["mod1"].rank, 10);
        assert_eq!(arsenal.upgrades["riv1"].rank, 8);
        let frame = arsenal
            .items
            .iter()
            .find(|item| item.section == "warframe")
            .unwrap();
        assert_eq!(frame.shards.len(), 1);
        let helminth = frame.loadouts[0].ability_override.as_ref().unwrap();
        assert_eq!(helminth.index, 2);
        assert!(arsenal.seen_fields.contains("Configs.AbilityOverride"));
        assert!(arsenal.seen_fields.contains("Polarized"));
        assert!(arsenal.seen_fields.contains("ArchonCrystalUpgrades"));
    }
}
