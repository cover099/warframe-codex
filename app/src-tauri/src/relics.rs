//! The Relics tab: every relic held, valued to open at each refinement.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use serde::Serialize;
use tauri::State;
use warframe_acquisition::{RelicTable, RelicValue};
use warframe_domain::Category;

use crate::SharedRuntime;

const RELIC_FILE: &str = "catalog/relic-generation.json";

/// The parsed relic table, kept until the file changes.
type TableCache = Mutex<Option<(SystemTime, Arc<RelicTable>)>>;
static TABLE: TableCache = Mutex::new(None);

fn table(app_data: &Path) -> Option<Arc<RelicTable>> {
    let path = app_data.join(RELIC_FILE);
    let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
    let mut cache = TABLE.lock().ok()?;
    if let Some((stamp, table)) = cache.as_ref()
        && *stamp == modified
    {
        return Some(Arc::clone(table));
    }
    let parsed = match RelicTable::from_wfcd_json(&fs::read(&path).ok()?) {
        Ok(table) if !table.is_empty() => Arc::new(table),
        Ok(_) => return None,
        Err(error) => {
            log::warn!("relics: relic table unreadable: {error}");
            return None;
        }
    };
    *cache = Some((modified, Arc::clone(&parsed)));
    Some(parsed)
}

#[derive(Serialize)]
pub struct RelicsView {
    /// False before the relic table has been downloaded.
    table_ready: bool,
    /// False before the daily prices have loaded: every average reads 0 until then.
    prices_ready: bool,
    /// The date of the trades the prices come from.
    prices_date: Option<String>,
    relics: Vec<RelicValue>,
}

#[tauri::command]
pub async fn get_relics(state: State<'_, SharedRuntime>) -> Result<RelicsView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, collection, prices, catalog) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (
                runtime.app_data.clone(),
                runtime
                    .core
                    .collection_for_reconciliation()
                    .map_err(|error| error.to_string())?,
                runtime.core.collection_prices(),
                runtime.core.catalog(),
            )
        };
        let Some(table) = table(&app_data) else {
            return Ok(RelicsView {
                table_ready: false,
                prices_ready: prices.is_some(),
                prices_date: None,
                relics: Vec::new(),
            });
        };
        let holdings: Vec<(String, u32)> = collection
            .entries()
            .filter(|entry| entry.item.category == Category::Relic && entry.quantity > 0)
            .map(|entry| (entry.item.id.as_str().to_owned(), entry.quantity))
            .collect();
        let ducat_table = catalog.as_ref().map(|catalog| catalog.ducat_table());
        // Each reward name is looked up once: the same parts recur across many relics, and the
        // catalogue lookup is a scan.
        let ducat_cache = Mutex::new(HashMap::<String, Option<u32>>::new());
        let ducats = |name: &str| -> Option<u32> {
            let (catalog, table) = (catalog.as_ref()?, ducat_table.as_ref()?);
            let mut cache = ducat_cache.lock().ok()?;
            *cache
                .entry(name.to_owned())
                .or_insert_with(|| table.get(catalog.part_path_for_reward(name)?))
        };
        let price = |name: &str| prices.as_ref().and_then(|prices| prices.price_for(name));
        let relics = table.value_holdings(
            holdings.iter().map(|(path, count)| (path.as_str(), *count)),
            price,
            ducats,
        );
        Ok(RelicsView {
            table_ready: true,
            prices_ready: prices.is_some(),
            prices_date: prices.as_ref().map(|prices| prices.dump_date().to_owned()),
            relics,
        })
    })
    .await
    .map_err(|_| "relics task failed".to_owned())?
}
