//! The Stats page: one record of balances per day an inventory sync happened, kept on disk.
//! Built only from the inventory the app already reads.

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use app_core::AppView;
use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;
use warframe_acquisition::AccountProgress;

use crate::SharedRuntime;

const STATS_FILE: &str = "stats-history.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DayRecord {
    /// "2026-11-19", UTC.
    pub day: String,
    pub synced_unix: u64,
    pub platinum: Option<u64>,
    pub ducats: Option<u64>,
    pub endo: Option<u64>,
    pub credits: Option<u64>,
    pub mastery_rank: Option<u32>,
    /// Total market platinum value of owned items in the collection on that day.
    #[serde(default)]
    pub collection_platinum: Option<u64>,
    /// Total Baro ducat value of owned prime parts in the collection on that day.
    #[serde(default)]
    pub collection_ducats: Option<u64>,
}

fn day_of(unix: u64) -> String {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    time::OffsetDateTime::from_unix_timestamp(unix as i64)
        .ok()
        .and_then(|date| date.format(&format).ok())
        .unwrap_or_default()
}

fn load(app_data: &Path) -> BTreeMap<String, DayRecord> {
    fs::read(app_data.join(STATS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<DayRecord>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|record| (record.day.clone(), record))
        .collect()
}

fn save(app_data: &Path, days: &BTreeMap<String, DayRecord>) {
    let list: Vec<&DayRecord> = days.values().collect();
    let Ok(bytes) = serde_json::to_vec(&list) else {
        return;
    };
    if let Err(error) =
        AtomicFile::new(app_data.join(STATS_FILE), OverwriteBehavior::AllowOverwrite)
            .write(|file| file.write_all(&bytes))
    {
        log::warn!("stats: save failed: {error}");
    }
}

/// Compute total market platinum and Baro ducat value across all owned items in a view.
pub fn collection_totals_from_view(view: &AppView) -> (Option<u64>, Option<u64>) {
    let mut plat: u64 = 0;
    let mut has_plat = false;
    let mut ducats: u64 = 0;
    let mut has_ducats = false;
    for item in view.collection().items() {
        if item.quantity() == 0 {
            continue;
        }
        let qty = u64::from(item.quantity());
        if let Some(p) = item.platinum() {
            plat = plat.saturating_add(u64::from(p).saturating_mul(qty));
            has_plat = true;
        }
        if let Some(d) = item.ducats() {
            ducats = ducats.saturating_add(u64::from(d).saturating_mul(qty));
            has_ducats = true;
        }
    }
    (has_plat.then_some(plat), has_ducats.then_some(ducats))
}

/// Record today's balances; a later sync the same day replaces the earlier one while preserving
/// collection valuation totals already recorded today until the refreshed view updates them.
pub fn record(app_data: &Path, progress: &AccountProgress, synced_unix: u64) {
    let mut days = load(app_data);
    let day = day_of(synced_unix);
    let prev = days.get(&day);
    let collection_platinum = prev.and_then(|r| r.collection_platinum);
    let collection_ducats = prev.and_then(|r| r.collection_ducats);
    days.insert(
        day.clone(),
        DayRecord {
            day,
            synced_unix,
            platinum: progress.platinum,
            ducats: progress.ducats,
            endo: progress.endo,
            credits: progress.credits,
            mastery_rank: progress.mastery_rank,
            collection_platinum,
            collection_ducats,
        },
    );
    save(app_data, &days);
}

/// Attach today's collection platinum and ducat valuation to the daily stats record.
pub fn record_collection_totals(app_data: &Path, view: &AppView) {
    let (collection_platinum, collection_ducats) = collection_totals_from_view(view);
    if collection_platinum.is_none() && collection_ducats.is_none() {
        return;
    }
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let day = day_of(now_unix);
    let mut days = load(app_data);
    if let Some(entry) = days.get_mut(&day) {
        if collection_platinum.is_some() {
            entry.collection_platinum = collection_platinum;
        }
        if collection_ducats.is_some() {
            entry.collection_ducats = collection_ducats;
        }
        save(app_data, &days);
    }
}

#[tauri::command]
pub async fn get_stats(state: State<'_, SharedRuntime>) -> Result<Vec<DayRecord>, String> {
    let (app_data, live_totals) = {
        let runtime = state
            .lock()
            .map_err(|_| "application state is unavailable".to_owned())?;
        let totals = runtime
            .core
            .current_view()
            .ok()
            .map(|view| collection_totals_from_view(&view));
        (runtime.app_data.clone(), totals)
    };
    let mut days = load(&app_data);
    if let Some((plat, ducats)) = live_totals {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        let today = day_of(now_unix);
        if let Some(entry) = days.get_mut(&today) {
            let mut changed = false;
            if entry.collection_platinum.is_none() && plat.is_some() {
                entry.collection_platinum = plat;
                changed = true;
            }
            if entry.collection_ducats.is_none() && ducats.is_some() {
                entry.collection_ducats = ducats;
                changed = true;
            }
            if changed {
                save(&app_data, &days);
            }
        }
    }
    Ok(days.into_values().collect())
}
