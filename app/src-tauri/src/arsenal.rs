//! The Arsenal tab: every frame and weapon with its loadouts, from the last inventory sync.

use std::{fs, io::Write, path::Path, sync::Arc};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;
use warframe_acquisition::{Arsenal, RivenView, SlotRef, features};
use warframe_domain::Category;

use crate::SharedRuntime;

const ARSENAL_FILE: &str = "arsenal.json";

#[derive(Serialize, Deserialize)]
struct SavedArsenal {
    synced_unix: u64,
    arsenal: Arsenal,
}

/// Keep one sync's arsenal. Logs the gear field names seen, so what the inventory offers can be
/// checked; never values.
pub fn save(app_data: &Path, arsenal: &Arsenal) {
    log::info!(
        "arsenal: {} items, gear fields seen: {}",
        arsenal.items.len(),
        arsenal
            .seen_fields
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(",")
    );
    let saved = SavedArsenal {
        synced_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0),
        arsenal: arsenal.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&saved) else {
        return;
    };
    if let Err(error) = AtomicFile::new(
        app_data.join(ARSENAL_FILE),
        OverwriteBehavior::AllowOverwrite,
    )
    .write(|file| file.write_all(&bytes))
    {
        log::warn!("arsenal: save failed: {error}");
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    Mod,
    Arcane,
    Riven,
}

#[derive(Serialize)]
pub struct SlotView {
    name: String,
    kind: SlotKind,
    rank: u32,
    max_rank: Option<u32>,
    /// The riven's stats and grades, when this slot holds one of the account's rivens.
    riven: Option<RivenView>,
}

#[derive(Serialize)]
pub struct HelminthView {
    /// The subsumed ability.
    ability: String,
    /// The frame's own ability it replaces, and its 1-based slot.
    replaces: Option<String>,
    slot: u32,
}

#[derive(Serialize)]
pub struct LoadoutView {
    name: Option<String>,
    slots: Vec<SlotView>,
    helminth: Option<HelminthView>,
}

#[derive(Serialize)]
pub struct ArsenalItemView {
    id: String,
    section: String,
    path: String,
    name: String,
    custom_name: Option<String>,
    image_name: Option<String>,
    rank: Option<u32>,
    max_rank: u32,
    forma: u32,
    catalyst: bool,
    exilus: bool,
    arcane_slot: bool,
    incarnon: bool,
    gilded: bool,
    shards: Vec<String>,
    loadouts: Vec<LoadoutView>,
    /// Any loadout holds a riven.
    has_riven: bool,
}

#[derive(Serialize)]
pub struct ArsenalView {
    synced_unix: Option<u64>,
    /// Gear field names the last sync saw, for checking what else could be shown.
    seen_fields: Vec<String>,
    items: Vec<ArsenalItemView>,
}

/// `…/ArchonCrystalUpgradeWarframeAbilityStrengthMythic` → `Ability Strength (Tauforged)`.
fn shard_name(path: &str) -> String {
    let key = path.rsplit('/').next().unwrap_or(path);
    let key = key
        .trim_start_matches("ArchonCrystalUpgrade")
        .trim_start_matches("Warframe");
    let (key, tauforged) = match key.strip_suffix("Mythic") {
        Some(base) => (base, true),
        None => (key, false),
    };
    let mut out = String::new();
    for (index, ch) in key.chars().enumerate() {
        if index > 0 && ch.is_uppercase() {
            out.push(' ');
        }
        out.push(ch);
    }
    if tauforged {
        out.push_str(" (Tauforged)");
    }
    out
}

/// `/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod` → `WeaponDamageAmountMod`, for a path the
/// catalogue does not know.
fn last_segment(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// The arsenal as the tab shows it, from the last sync's file.
fn build_view(
    app_data: &Path,
    catalog: Option<&warframe_acquisition::CatalogIndex>,
) -> ArsenalView {
    let Some(saved) = fs::read(app_data.join(ARSENAL_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedArsenal>(&bytes).ok())
    else {
        return ArsenalView {
            synced_unix: None,
            seen_fields: Vec::new(),
            items: Vec::new(),
        };
    };
    let rivens: Vec<warframe_acquisition::RivenRecord> =
        fs::read(app_data.join(crate::rivens::RIVENS_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<crate::rivens::SavedRivens>(&bytes).ok())
            .map(|saved| saved.rivens)
            .unwrap_or_default();
    let riven_tables = crate::rivens::tables(app_data);
    let foundry = crate::foundry::catalog(app_data);
    let resolve = |path: &str| catalog.and_then(|catalog| catalog.resolve(path));

    let arsenal = saved.arsenal;
    let items = arsenal
        .items
        .iter()
        .map(|item| {
            let metadata = resolve(&item.item_type);
            let name =
                metadata.map_or_else(|| last_segment(&item.item_type), |m| m.name().to_owned());
            let max_rank = metadata.map_or(30, |m| m.max_rank()).max(1);
            let category =
                metadata
                    .and_then(|m| m.category())
                    .unwrap_or(match item.section.as_str() {
                        "warframe" | "companion" | "archwing" | "necramech" | "kdrive" => {
                            Category::Frame
                        }
                        _ => Category::Weapon,
                    });
            let rank = (item.xp > 0)
                .then(|| warframe_acquisition::mastery_rank(category, item.xp, max_rank))
                .flatten();
            let loadouts: Vec<LoadoutView> = item
                .loadouts
                .iter()
                .map(|loadout| LoadoutView {
                    helminth: loadout
                        .ability_override
                        .as_ref()
                        .map(|helminth| HelminthView {
                            ability: foundry
                                .as_ref()
                                .and_then(|catalog| catalog.ability_name(&helminth.ability))
                                .map_or_else(|| last_segment(&helminth.ability), str::to_owned),
                            replaces: foundry
                                .as_ref()
                                .and_then(|catalog| {
                                    catalog.frame_ability(&item.item_type, helminth.index as usize)
                                })
                                .map(str::to_owned),
                            slot: helminth.index + 1,
                        }),
                    name: loadout.name.clone(),
                    slots: loadout
                        .slots
                        .iter()
                        .filter_map(|slot| {
                            let (path, rank, id) = match slot {
                                SlotRef::Id(id) => {
                                    let copy = arsenal.upgrades.get(id)?;
                                    (copy.item_type.as_str(), copy.rank, Some(id))
                                }
                                SlotRef::Path(path) => (path.as_str(), 0, None),
                            };
                            let riven = id
                                .filter(|_| path.contains("/Randomized/"))
                                .and_then(|id| rivens.iter().find(|riven| &riven.id == id))
                                .and_then(|record| riven_tables.as_ref()?.view(record));
                            let kind = if path.contains("/Randomized/") {
                                SlotKind::Riven
                            } else if path.contains("/CosmeticEnhancers/") {
                                SlotKind::Arcane
                            } else {
                                SlotKind::Mod
                            };
                            let meta = resolve(path);
                            Some(SlotView {
                                name: riven.as_ref().map_or_else(
                                    || {
                                        meta.map_or_else(
                                            || last_segment(path),
                                            |m| m.name().to_owned(),
                                        )
                                    },
                                    |riven| format!("{} {}", riven.weapon, riven.name),
                                ),
                                kind,
                                rank,
                                max_rank: meta.and_then(|m| m.fusion_limit()),
                                riven,
                            })
                        })
                        .collect(),
                })
                .collect();
            let has_riven = loadouts
                .iter()
                .flat_map(|loadout| &loadout.slots)
                .any(|slot| matches!(slot.kind, SlotKind::Riven));
            ArsenalItemView {
                id: item.id.clone(),
                section: item.section.clone(),
                path: item.item_type.clone(),
                name,
                custom_name: item.custom_name.clone(),
                image_name: metadata.and_then(|m| m.image_name()).map(str::to_owned),
                rank,
                max_rank,
                forma: item.forma,
                catalyst: item.features & features::DOUBLE_CAPACITY != 0,
                exilus: item.features & features::UTILITY_SLOT != 0,
                arcane_slot: item.features & features::ARCANE_SLOT != 0,
                incarnon: item.features & features::INCARNON_GENESIS != 0,
                gilded: item.features & features::GILDED != 0,
                shards: item.shards.iter().map(|shard| shard_name(shard)).collect(),
                loadouts,
                has_riven,
            }
        })
        .collect();
    ArsenalView {
        synced_unix: Some(saved.synced_unix),
        seen_fields: arsenal.seen_fields.into_iter().collect(),
        items,
    }
}

#[tauri::command]
pub async fn get_arsenal(state: State<'_, SharedRuntime>) -> Result<ArsenalView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, catalog) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (runtime.app_data.clone(), runtime.core.catalog())
        };
        Ok(build_view(&app_data, catalog.as_deref()))
    })
    .await
    .map_err(|_| "arsenal task failed".to_owned())?
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_archon_shards() {
        assert_eq!(
            super::shard_name(
                "/Lotus/Upgrades/Invigorations/ArchonCrystalUpgrades/ArchonCrystalUpgradeWarframeAbilityStrengthMythic"
            ),
            "Ability Strength (Tauforged)"
        );
    }
}
