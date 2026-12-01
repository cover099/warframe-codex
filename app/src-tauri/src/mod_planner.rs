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
struct PricedMod {
    #[serde(flatten)]
    info: ModInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    r0_platinum: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_platinum: Option<u32>,
}

#[derive(Serialize)]
pub struct ModPlannerView {
    mods: Vec<PricedMod>,
    endo: Option<u64>,
    credits: Option<u64>,
}

#[tauri::command]
pub async fn get_mod_planner(state: State<'_, SharedRuntime>) -> Result<ModPlannerView, String> {
    let (app_data, prices) = {
        let runtime = state
            .lock()
            .map_err(|_| "application state is unavailable".to_owned())?;
        (runtime.app_data.clone(), runtime.core.collection_prices())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let progress = crate::mastery_progress::saved_progress(&app_data);
        let catalog = mods(&app_data)?;
        let priced = catalog
            .iter()
            .map(|entry| {
                let r0_platinum = prices
                    .as_deref()
                    .and_then(|table| table.price_for(&entry.name));
                let max_platinum = prices
                    .as_deref()
                    .and_then(|table| table.max_rank_price_for(&entry.name));
                PricedMod {
                    info: entry.clone(),
                    r0_platinum,
                    max_platinum,
                }
            })
            .collect();
        Ok(ModPlannerView {
            mods: priced,
            endo: progress.as_ref().and_then(|progress| progress.endo),
            credits: progress.as_ref().and_then(|progress| progress.credits),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}
