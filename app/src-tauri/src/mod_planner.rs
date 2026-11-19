//! The Mod Planner: every rankable mod, with Endo and credits held from the last sync.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use serde::Serialize;
use tauri::State;
use warframe_acquisition::ModInfo;

use crate::SharedRuntime;

const CATALOG_FILE: &str = "catalog/catalog-generation.json";

type ModCache = Mutex<Option<(SystemTime, Arc<Vec<ModInfo>>)>>;
static MODS: ModCache = Mutex::new(None);

fn mods(app_data: &Path) -> Result<Arc<Vec<ModInfo>>, String> {
    let path = app_data.join(CATALOG_FILE);
    let stamp = fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .map_err(|_| "the item catalogue has not downloaded yet")?;
    let mut cache = MODS.lock().map_err(|_| "mod cache unavailable")?;
    if let Some((cached, mods)) = cache.as_ref()
        && *cached == stamp
    {
        return Ok(Arc::clone(mods));
    }
    let bytes = fs::read(&path).map_err(|error| error.to_string())?;
    let parsed = Arc::new(
        warframe_acquisition::mod_catalog(&bytes)
            .map_err(|error| format!("catalogue unreadable: {error}"))?,
    );
    *cache = Some((stamp, Arc::clone(&parsed)));
    Ok(parsed)
}

#[derive(Serialize)]
pub struct ModPlannerView {
    mods: Arc<Vec<ModInfo>>,
    endo: Option<u64>,
    credits: Option<u64>,
}

#[tauri::command]
pub async fn get_mod_planner(state: State<'_, SharedRuntime>) -> Result<ModPlannerView, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let progress = crate::mastery_progress::saved_progress(&app_data);
        Ok(ModPlannerView {
            mods: mods(&app_data)?,
            endo: progress.as_ref().and_then(|progress| progress.endo),
            credits: progress.as_ref().and_then(|progress| progress.credits),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}
