//! Curated builds from Underframe, shown on Arsenal items.
//!
//! The data file is fetched only when Underframe's version changes, checked at most once a day,
//! and kept on disk, so the site is asked as little as possible.

use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;
use warframe_acquisition::CuratedBuild;
use warframe_domain::Category;

use crate::SharedRuntime;

const DATA_FILE: &str = "underframe-data.json";
const STATE_FILE: &str = "underframe-state.json";
/// How often Underframe's version is checked.
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

#[derive(Default, Serialize, Deserialize)]
struct FetchState {
    version: Option<String>,
    checked_unix: u64,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn write(path: &Path, bytes: &[u8]) {
    if let Err(error) =
        AtomicFile::new(path, OverwriteBehavior::AllowOverwrite).write(|file| file.write_all(bytes))
    {
        log::warn!("builds: write failed: {error}");
    }
}

/// Bring the data file up to date if a day has passed, then return when it was written.
fn refresh(app_data: &Path) {
    let state_path = app_data.join(STATE_FILE);
    let data_path = app_data.join(DATA_FILE);
    let mut state: FetchState = fs::read(&state_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let have_data = data_path.exists();
    if have_data && now_unix().saturating_sub(state.checked_unix) < CHECK_EVERY_SECS {
        return;
    }
    match warframe_acquisition::fetch_underframe_version() {
        Ok(version) => {
            if !have_data || state.version.as_deref() != Some(version.as_str()) {
                match warframe_acquisition::fetch_underframe_data() {
                    Ok(bytes) => {
                        write(&data_path, &bytes);
                        state.version = Some(version);
                        log::info!("builds: Underframe data updated");
                    }
                    Err(error) => log::warn!("builds: Underframe data unavailable: {error}"),
                }
            }
            state.checked_unix = now_unix();
            if let Ok(bytes) = serde_json::to_vec(&state) {
                write(&state_path, &bytes);
            }
        }
        Err(error) => log::warn!("builds: Underframe version unavailable: {error}"),
    }
}

type BuildCache = Mutex<Option<(SystemTime, Arc<Vec<CuratedBuild>>)>>;
static BUILDS: BuildCache = Mutex::new(None);

fn builds(app_data: &Path) -> Option<Arc<Vec<CuratedBuild>>> {
    refresh(app_data);
    let path = app_data.join(DATA_FILE);
    let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
    let mut cache = BUILDS.lock().ok()?;
    if let Some((stamp, builds)) = cache.as_ref()
        && *stamp == modified
    {
        return Some(Arc::clone(builds));
    }
    let parsed = Arc::new(warframe_acquisition::curated_builds(&fs::read(&path).ok()?).ok()?);
    *cache = Some((modified, Arc::clone(&parsed)));
    Some(parsed)
}

/// A build with what of it the account already has.
#[derive(Serialize)]
pub struct BuildView {
    #[serde(flatten)]
    build: CuratedBuild,
    /// For each of `mods`, whether a copy is held.
    mods_owned: Vec<bool>,
    arcanes_owned: Vec<bool>,
    /// For exactly this item, not its Prime or base version.
    exact: bool,
}

/// "Ash Prime" → "Ash".
fn base_name(name: &str) -> &str {
    name.strip_suffix(" Prime").unwrap_or(name)
}

/// Underframe's featured builds for an item, its own first, then those for its Prime or base
/// version.
#[tauri::command]
pub async fn get_builds(
    item_name: String,
    state: State<'_, SharedRuntime>,
) -> Result<Vec<BuildView>, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, collection) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (
                runtime.app_data.clone(),
                runtime
                    .core
                    .collection_for_reconciliation()
                    .map_err(|error| error.to_string())?,
            )
        };
        let Some(builds) = builds(&app_data) else {
            return Err("Underframe's builds are not downloaded yet".to_owned());
        };
        let held: HashSet<String> = collection
            .entries()
            .filter(|entry| matches!(entry.item.category, Category::Mod | Category::Arcane))
            .map(|entry| entry.item.name.to_lowercase())
            .collect();
        let owns = |name: &str| held.contains(&name.to_lowercase());
        let base = base_name(&item_name);
        let mut views: Vec<BuildView> = builds
            .iter()
            .filter(|build| build.item == item_name || base_name(&build.item) == base)
            .map(|build| BuildView {
                mods_owned: build.mods.iter().map(|entry| owns(&entry.name)).collect(),
                arcanes_owned: build.arcanes.iter().map(|name| owns(name)).collect(),
                exact: build.item == item_name,
                build: build.clone(),
            })
            .collect();
        views.sort_by_key(|view| !view.exact);
        Ok(views)
    })
    .await
    .map_err(|_| "builds task failed".to_owned())?
}
