//! The mastery helper's backend: item levels, intrinsics and star chart, kept on disk from the
//! last sync so the tab works with the game closed.

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;
use warframe_acquisition::{
    AccountProgress, CatalogIndex, IntrinsicsView, MasteryFacts, StarChart, StarChartView,
    extra_mastery_spec, mastery_rank,
};
use warframe_domain::Category;

use crate::SharedRuntime;

const MASTERY_FILE: &str = "mastery.json";
const REGIONS_FILE: &str = "export-regions.json";
const CATALOG_FILE: &str = "catalog/catalog-generation.json";
/// How long the star chart export is reused before it is downloaded again.
const REGIONS_TTL_SECS: u64 = 7 * 24 * 60 * 60;

#[derive(Serialize, Deserialize)]
struct SavedMastery {
    synced_unix: u64,
    xp: BTreeMap<String, u64>,
    progress: AccountProgress,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Keep what one sync said about mastery. A failure is logged, never fatal to the sync.
pub fn save(app_data: &Path, facts: &MasteryFacts) {
    let saved = SavedMastery {
        synced_unix: now_unix(),
        xp: facts.all_xp().clone(),
        progress: facts.progress().clone(),
    };
    crate::stats::record(app_data, &saved.progress, saved.synced_unix);
    let Ok(bytes) = serde_json::to_vec(&saved) else {
        return;
    };
    match AtomicFile::new(
        app_data.join(MASTERY_FILE),
        OverwriteBehavior::AllowOverwrite,
    )
    .write(|file| file.write_all(&bytes))
    {
        Ok(()) => log::info!(
            "mastery: saved nodes={} intrinsics={}",
            saved.progress.nodes.len(),
            saved.progress.intrinsics.len()
        ),
        Err(error) => log::warn!("mastery: save failed: {error}"),
    }
}

/// What the last sync said about the account, `None` before one.
pub fn saved_progress(app_data: &Path) -> Option<AccountProgress> {
    fs::read(app_data.join(MASTERY_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedMastery>(&bytes).ok())
        .map(|saved| saved.progress)
}

/// What the last sync said about the account, with when it ran; `None` before one.
pub fn saved_progress_at(app_data: &Path) -> Option<(u64, AccountProgress)> {
    fs::read(app_data.join(MASTERY_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedMastery>(&bytes).ok())
        .map(|saved| (saved.synced_unix, saved.progress))
}

/// Affinity per item path from the last sync, empty before one.
pub fn saved_xp(app_data: &Path) -> BTreeMap<String, u64> {
    fs::read(app_data.join(MASTERY_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedMastery>(&bytes).ok())
        .map(|saved| saved.xp)
        .unwrap_or_default()
}

/// The region export, from disk while it is fresh, downloaded otherwise.
pub(crate) fn regions(app_data: &Path) -> Result<Vec<u8>, String> {
    let path = app_data.join(REGIONS_FILE);
    let age = fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .map(|age| age.as_secs());
    if age.is_some_and(|age| age < REGIONS_TTL_SECS)
        && let Ok(bytes) = fs::read(&path)
    {
        return Ok(bytes);
    }
    match warframe_acquisition::fetch_export_regions() {
        Ok(bytes) => {
            if let Err(error) = AtomicFile::new(&path, OverwriteBehavior::AllowOverwrite)
                .write(|file| file.write_all(&bytes))
            {
                log::warn!("mastery: star chart cache write failed: {error}");
            }
            Ok(bytes)
        }
        // A week-old node list beats none.
        Err(error) => fs::read(&path).map_err(|_| error),
    }
}

/// The parsed chart, kept until either source file changes.
type ChartCache = Mutex<Option<((Option<SystemTime>, Option<SystemTime>), Arc<StarChart>)>>;
static CHART: ChartCache = Mutex::new(None);

fn chart(app_data: &Path) -> Result<Arc<StarChart>, String> {
    let regions_bytes = regions(app_data)?;
    let stamp = |name: &str| {
        fs::metadata(app_data.join(name))
            .and_then(|meta| meta.modified())
            .ok()
    };
    let stamps = (stamp(REGIONS_FILE), stamp(CATALOG_FILE));
    let mut cache = CHART.lock().map_err(|_| "star chart cache unavailable")?;
    if let Some((cached, chart)) = cache.as_ref()
        && *cached == stamps
    {
        return Ok(Arc::clone(chart));
    }
    let catalog = fs::read(app_data.join(CATALOG_FILE)).ok();
    let parsed = Arc::new(
        StarChart::from_exports(&regions_bytes, catalog.as_deref())
            .map_err(|error| format!("star chart export unreadable: {error}"))?,
    );
    *cache = Some((stamps, Arc::clone(&parsed)));
    Ok(parsed)
}

/// One masterable item's level.
#[derive(Serialize)]
pub struct ItemLevel {
    rank: u32,
    max_rank: u32,
    /// Mastery XP still to earn from it.
    xp_left: u32,
}

#[derive(Serialize)]
pub struct MasteryProgressView {
    /// When the progress was read, or `None` before a sync under Full access.
    synced_unix: Option<u64>,
    mastery_rank: Option<u32>,
    /// Total Mastery XP earned from all equipment in `XPInfo` (including modular gear, Necramechs,
    /// Venari, Amp Prisms, K-Drives and the Railjack Plexus).
    equipment_xp: u64,
    /// Item path → level, for every masterable item the account has levelled at all.
    items: BTreeMap<String, ItemLevel>,
    intrinsics: Option<IntrinsicsView>,
    star_chart: Option<StarChartView>,
    star_chart_error: Option<String>,
}

/// Resolve each `XPInfo` entry's mastery rank and sum its earned Mastery XP.
fn equipment_levels(
    xp_by_path: &BTreeMap<String, u64>,
    catalog: Option<&CatalogIndex>,
) -> (BTreeMap<String, ItemLevel>, u64) {
    let mut items = BTreeMap::new();
    let mut equipment_xp = 0u64;
    for (path, xp) in xp_by_path {
        let spec = catalog
            .and_then(|catalog| catalog.resolve(path))
            .filter(|meta| meta.masterable())
            .and_then(|meta| Some((meta.category()?, meta.max_rank())))
            .or_else(|| extra_mastery_spec(path));
        let Some((category, max_rank)) = spec else {
            continue;
        };
        let Some(rank) = mastery_rank(category, *xp, max_rank) else {
            continue;
        };
        // Weapons give 100 mastery per level, everything else (frames, companions, vehicles,
        // Necramechs, K-Drives, Plexus) gives 200.
        let per_rank = if category == Category::Weapon {
            100
        } else {
            200
        };
        equipment_xp += u64::from(rank * per_rank);
        items.insert(
            path.clone(),
            ItemLevel {
                rank,
                max_rank,
                xp_left: per_rank * max_rank.saturating_sub(rank),
            },
        );
    }
    (items, equipment_xp)
}

#[tauri::command]
pub async fn get_mastery_progress(
    state: State<'_, SharedRuntime>,
) -> Result<MasteryProgressView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, catalog) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (runtime.app_data.clone(), runtime.core.catalog())
        };
        let saved = fs::read(app_data.join(MASTERY_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SavedMastery>(&bytes).ok());
        let Some(saved) = saved else {
            return Ok(MasteryProgressView {
                synced_unix: None,
                mastery_rank: None,
                equipment_xp: 0,
                items: BTreeMap::new(),
                intrinsics: None,
                star_chart: None,
                star_chart_error: None,
            });
        };
        let (items, equipment_xp) = equipment_levels(&saved.xp, catalog.as_deref());
        let (star_chart, star_chart_error) = match chart(&app_data) {
            Ok(chart) if !chart.is_empty() => (Some(chart.progress(&saved.progress)), None),
            Ok(_) => (
                None,
                Some("the star chart export listed no nodes".to_owned()),
            ),
            Err(error) => (None, Some(error)),
        };
        Ok(MasteryProgressView {
            synced_unix: Some(saved.synced_unix),
            mastery_rank: saved.progress.mastery_rank,
            equipment_xp,
            items,
            intrinsics: Some(warframe_acquisition::intrinsics(&saved.progress)),
            star_chart,
            star_chart_error,
        })
    })
    .await
    .map_err(|_| "mastery task failed".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_plexus_venari_amps_kitguns_kdrives_and_necramechs() {
        let xp: BTreeMap<String, u64> = [
            // Railjack Plexus: 200/rank × 30 = 6,000
            (
                "/Lotus/Types/Game/CrewShip/RailJack/DefaultHarness".into(),
                900_000,
            ),
            // Venari Prime: 200/rank × 30 = 6,000
            (
                "/Lotus/Powersuits/Khora/Kavat/KhoraPrimeKavatPowerSuit".into(),
                900_000,
            ),
            // Cantic Prism (Amp): 100/rank × 30 = 3,000
            (
                "/Lotus/Weapons/Corpus/OperatorAmplifiers/Set1/Barrel/CorpAmpSet1BarrelPartA"
                    .into(),
                450_000,
            ),
            // Sporelacer (Infested Kitgun): 100/rank × 30 = 3,000
            (
                "/Lotus/Weapons/Infested/Pistols/InfKitGun/Barrels/InfBarrelEgg/InfModularBarrelEggPart"
                    .into(),
                450_000,
            ),
            // K-Drive deck at rank 18 (338,667 affinity on 1000*r^2 curve): 18 × 200 = 3,600
            (
                "/Lotus/Types/Vehicles/Hoverboard/HoverboardParts/PartComponents/HoverboardCorpusA/HoverboardCorpusADeck"
                    .into(),
                338_667,
            ),
            // Voidrig Necramech at rank 40 (1,600,000 affinity): 40 × 200 = 8,000
            (
                "/Lotus/Powersuits/EntratiMech/NechroTech".into(),
                1_600_000,
            ),
        ]
        .into_iter()
        .collect();
        let (items, total) = equipment_levels(&xp, None);
        assert_eq!(items.len(), 6);
        assert_eq!(total, 6_000 + 6_000 + 3_000 + 3_000 + 3_600 + 8_000);
    }
}
