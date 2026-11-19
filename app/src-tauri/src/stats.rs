//! The Stats page: one record of balances per day an inventory sync happened, kept on disk.
//! Built only from the inventory the app already reads.

use std::{collections::BTreeMap, fs, io::Write, path::Path};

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

/// Record today's balances; a later sync the same day replaces the earlier one.
pub fn record(app_data: &Path, progress: &AccountProgress, synced_unix: u64) {
    let mut days = load(app_data);
    let day = day_of(synced_unix);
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
        },
    );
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

#[tauri::command]
pub async fn get_stats(state: State<'_, SharedRuntime>) -> Result<Vec<DayRecord>, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    Ok(load(&app_data).into_values().collect())
}
