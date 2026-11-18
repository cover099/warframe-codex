//! The Arbys tab: the arbitration running now and the ones coming up, with their tiers.
//!
//! browse.wf's schedule runs years ahead, so it and the tier list are fetched once a week and kept.

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::Serialize;
use tauri::State;
use warframe_acquisition::{Arbitration, NodeInfo};

use crate::SharedRuntime;

const SCHEDULE_FILE: &str = "arbys-schedule.txt";
const TIERS_FILE: &str = "arbys-tiers.js";
const CATALOG_FILE: &str = "catalog/catalog-generation.json";
const REFRESH_SECS: u64 = 7 * 24 * 60 * 60;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// A browse.wf file from disk, downloaded again once it is a week old.
fn weekly(app_data: &Path, file: &str, url: &str) -> Option<String> {
    let path = app_data.join(file);
    let stale = fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_none_or(|age| age.as_secs() >= REFRESH_SECS);
    if stale {
        match warframe_acquisition::fetch_browse_wf(url) {
            Ok(bytes) => {
                if let Err(error) = AtomicFile::new(&path, OverwriteBehavior::AllowOverwrite)
                    .write(|file| file.write_all(&bytes))
                {
                    log::warn!("arbys: {file} write failed: {error}");
                }
            }
            Err(error) => log::warn!("arbys: {file} unavailable: {error}"),
        }
    }
    fs::read_to_string(&path).ok()
}

type NodeCache = Mutex<Option<(Option<SystemTime>, Arc<BTreeMap<String, NodeInfo>>)>>;
static NODES: NodeCache = Mutex::new(None);

/// Node names and details, parsed once per catalogue download.
fn nodes(app_data: &Path) -> Result<Arc<BTreeMap<String, NodeInfo>>, String> {
    let stamp = fs::metadata(app_data.join(CATALOG_FILE))
        .and_then(|meta| meta.modified())
        .ok();
    let mut cache = NODES.lock().map_err(|_| "node cache unavailable")?;
    if let Some((cached, nodes)) = cache.as_ref()
        && *cached == stamp
    {
        return Ok(Arc::clone(nodes));
    }
    let regions = crate::mastery_progress::regions(app_data)?;
    let catalog = fs::read(app_data.join(CATALOG_FILE)).ok();
    let parsed = Arc::new(
        warframe_acquisition::node_infos(&regions, catalog.as_deref())
            .map_err(|error| format!("node data unreadable: {error}"))?,
    );
    *cache = Some((stamp, Arc::clone(&parsed)));
    Ok(parsed)
}

#[derive(Serialize)]
pub struct ArbysView {
    now: u64,
    arbitrations: Vec<Arbitration>,
}

/// The arbitration running now and the next `hours` of them.
#[tauri::command]
pub async fn get_arbitrations(
    hours: u64,
    state: State<'_, SharedRuntime>,
) -> Result<ArbysView, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let schedule = weekly(
            &app_data,
            SCHEDULE_FILE,
            warframe_acquisition::ARBYS_SCHEDULE_URL,
        )
        .ok_or("the arbitration schedule is not downloaded yet")?;
        let tiers = weekly(&app_data, TIERS_FILE, warframe_acquisition::ARBYS_TIERS_URL)
            .map(|text| warframe_acquisition::parse_tiers(&text))
            .unwrap_or_default();
        let nodes = nodes(&app_data)?;
        let now = now_unix();
        Ok(ArbysView {
            now,
            arbitrations: warframe_acquisition::upcoming(
                &warframe_acquisition::parse_schedule(&schedule),
                &tiers,
                &nodes,
                now,
                hours.min(24 * 14),
            ),
        })
    })
    .await
    .map_err(|_| "arbitration task failed".to_owned())?
}
