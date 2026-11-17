//! The Foundry tab: every buildable item, what it takes, what is missing and where to get it.

use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use serde::Serialize;
use tauri::State;
use warframe_acquisition::{
    ComponentSources, FoundryCatalog, FoundryItem, Holdings, PartRecipes, RelicTable,
};
use warframe_domain::Category;

use crate::SharedRuntime;

const CATALOG_FILE: &str = "catalog/catalog-generation.json";
const RELIC_FILE: &str = "catalog/relic-generation.json";
const RECIPES_FILE: &str = "export-recipes.json";
/// How long DE's recipe export is reused before it is downloaded again.
const RECIPES_TTL_SECS: u64 = 7 * 24 * 60 * 60;

type Cache<T> = Mutex<Option<(SystemTime, Arc<T>)>>;
static CATALOG: Cache<FoundryCatalog> = Mutex::new(None);
static RELICS: Cache<RelicTable> = Mutex::new(None);
static RECIPES: Cache<PartRecipes> = Mutex::new(None);

/// The part recipes, downloaded weekly. `None` when they have never been fetched: the Foundry
/// still works, without what each crafted part takes.
fn part_recipes(app_data: &Path) -> Option<Arc<PartRecipes>> {
    let path = app_data.join(RECIPES_FILE);
    let age = fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .map(|age| age.as_secs());
    if age.is_none_or(|age| age >= RECIPES_TTL_SECS) {
        match warframe_acquisition::fetch_public_export(warframe_acquisition::EXPORT_RECIPES_URL) {
            Ok(bytes) => {
                if let Err(error) = atomicwrites::AtomicFile::new(
                    &path,
                    atomicwrites::OverwriteBehavior::AllowOverwrite,
                )
                .write(|file| std::io::Write::write_all(file, &bytes))
                {
                    log::warn!("foundry: recipe cache write failed: {error}");
                }
            }
            Err(error) => log::warn!("foundry: recipe export unavailable: {error}"),
        }
    }
    cached(&RECIPES, &path, |bytes| {
        PartRecipes::from_export(bytes)
            .ok()
            .filter(|recipes| !recipes.is_empty())
    })
}

/// Parse a cached file once per change to it.
fn cached<T>(
    cache: &Cache<T>,
    path: &Path,
    parse: impl FnOnce(&[u8]) -> Option<T>,
) -> Option<Arc<T>> {
    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    let mut slot = cache.lock().ok()?;
    if let Some((stamp, value)) = slot.as_ref()
        && *stamp == modified
    {
        return Some(Arc::clone(value));
    }
    let parsed = Arc::new(parse(&fs::read(path).ok()?)?);
    *slot = Some((modified, Arc::clone(&parsed)));
    Some(parsed)
}

fn catalog(app_data: &Path) -> Option<Arc<FoundryCatalog>> {
    cached(&CATALOG, &app_data.join(CATALOG_FILE), |bytes| {
        FoundryCatalog::from_wfcd_json(bytes)
            .ok()
            .filter(|catalog| !catalog.is_empty())
    })
}

fn relics(app_data: &Path) -> Option<Arc<RelicTable>> {
    cached(&RELICS, &app_data.join(RELIC_FILE), |bytes| {
        RelicTable::from_wfcd_json(bytes).ok()
    })
}

#[derive(Serialize)]
pub struct FoundryView {
    catalog_ready: bool,
    /// False before an inventory has been read: nothing can be marked owned or buildable.
    holdings_known: bool,
    /// False when DE's recipe export could not be fetched: parts show no resources.
    part_recipes: bool,
    items: Vec<FoundryItem>,
}

/// What the stored collection holds, and the relics in it by name ("Axi B1" → count).
fn holdings(shared: &SharedRuntime) -> Result<(Holdings, BTreeMap<String, u32>, bool), String> {
    let runtime = shared
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?;
    let collection = runtime
        .core
        .collection_for_reconciliation()
        .map_err(|error| error.to_string())?;
    let mut relics_held = BTreeMap::new();
    let mut any = false;
    for entry in collection.entries() {
        any = true;
        if entry.item.category == Category::Relic && entry.quantity > 0 {
            // "Axi B1 Radiant" → "Axi B1".
            let base = entry
                .item
                .name
                .rsplit_once(' ')
                .map_or(entry.item.name.as_str(), |(base, _)| base);
            *relics_held.entry(base.to_owned()).or_default() += entry.quantity;
        }
    }
    Ok((
        Holdings::from_entries(collection.entries()),
        relics_held,
        any,
    ))
}

#[tauri::command]
pub async fn get_foundry(state: State<'_, SharedRuntime>) -> Result<FoundryView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let app_data = shared
            .lock()
            .map_err(|_| "application state is unavailable".to_owned())?
            .app_data
            .clone();
        let Some(catalog) = catalog(&app_data) else {
            return Ok(FoundryView {
                catalog_ready: false,
                holdings_known: false,
                part_recipes: false,
                items: Vec::new(),
            });
        };
        let (holdings, _, known) = holdings(&shared)?;
        let recipes = part_recipes(&app_data);
        Ok(FoundryView {
            catalog_ready: true,
            holdings_known: known,
            part_recipes: recipes.is_some(),
            items: catalog.status(&holdings, recipes.as_deref()),
        })
    })
    .await
    .map_err(|_| "foundry task failed".to_owned())?
}

/// One relic that drops a component, with what the account knows about it.
#[derive(Serialize)]
pub struct RelicOption {
    relic: String,
    chances: [f64; 4],
    vaulted: Option<bool>,
    /// Copies of this relic held, any refinement.
    held: u32,
}

#[derive(Serialize)]
pub struct SourcesView {
    path: String,
    name: String,
    market_name: Option<String>,
    /// What the part sold for on the last day of trades.
    platinum: Option<u32>,
    relics: Vec<RelicOption>,
    missions: Vec<warframe_acquisition::MissionSource>,
}

#[tauri::command]
pub async fn get_foundry_sources(
    item_path: String,
    state: State<'_, SharedRuntime>,
) -> Result<Vec<SourcesView>, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, prices) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (runtime.app_data.clone(), runtime.core.collection_prices())
        };
        let catalog = catalog(&app_data).ok_or("the item catalog is not loaded")?;
        let sources = catalog
            .sources(&item_path)
            .ok_or("that item is not in the catalog")?;
        let relic_table = relics(&app_data);
        let (_, relics_held, _) = holdings(&shared)?;
        Ok(sources
            .into_iter()
            .map(|component: ComponentSources| {
                let mut relics: Vec<RelicOption> = component
                    .relics
                    .into_iter()
                    .map(|source| RelicOption {
                        vaulted: relic_table
                            .as_ref()
                            .and_then(|table| table.vaulted(&source.relic)),
                        held: relics_held.get(&source.relic).copied().unwrap_or(0),
                        relic: source.relic,
                        chances: source.chances,
                    })
                    .collect();
                // Relics in hand first, then those still dropping, then the rest.
                relics.sort_by(|a, b| {
                    (b.held > 0)
                        .cmp(&(a.held > 0))
                        .then((a.vaulted == Some(true)).cmp(&(b.vaulted == Some(true))))
                        .then(b.chances[3].total_cmp(&a.chances[3]))
                        .then(a.relic.cmp(&b.relic))
                });
                SourcesView {
                    platinum: component
                        .market_name
                        .as_deref()
                        .and_then(|name| prices.as_ref().and_then(|prices| prices.price_for(name))),
                    path: component.path,
                    name: component.name,
                    market_name: component.market_name,
                    relics,
                    missions: component.missions,
                }
            })
            .collect())
    })
    .await
    .map_err(|_| "foundry task failed".to_owned())?
}

const WIKI_FILE: &str = "wiki-guides.json";
/// How long a guide, or the lack of one, is reused before the wiki is asked again.
const WIKI_TTL_SECS: u64 = 7 * 24 * 60 * 60;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct WikiCache {
    guides: std::collections::HashMap<String, (u64, Option<Vec<warframe_acquisition::GuideLine>>)>,
}
static WIKI_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct WikiGuideView {
    url: String,
    /// `None` when the page has no how-to-get section, or there is no such page.
    guide: Option<Vec<warframe_acquisition::GuideLine>>,
    /// The same guide as short points.
    points: Option<Vec<warframe_acquisition::GuidePoint>>,
}

impl WikiGuideView {
    fn new(
        url: String,
        guide: Option<Vec<warframe_acquisition::GuideLine>>,
        title: &str,
        glossary: Option<&warframe_acquisition::Glossary>,
    ) -> Self {
        let points = guide
            .as_deref()
            .map(|guide| warframe_acquisition::condense(guide, title, glossary))
            .filter(|points| !points.is_empty());
        Self { url, guide, points }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// The wiki's how-to-get section for a page, cached on disk for a week.
#[tauri::command]
pub async fn get_wiki_guide(
    title: String,
    state: State<'_, SharedRuntime>,
) -> Result<WikiGuideView, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = app_data.join(WIKI_FILE);
        let url = warframe_acquisition::page_url(&title);
        let glossary = catalog(&app_data).and_then(|catalog| catalog.glossary());
        let read_cache = || -> WikiCache {
            fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        };
        let cached = {
            let _guard = WIKI_LOCK.lock().map_err(|_| "wiki cache unavailable")?;
            read_cache().guides.remove(&title)
        };
        if let Some((fetched, guide)) = &cached
            && now_unix().saturating_sub(*fetched) < WIKI_TTL_SECS
        {
            return Ok(WikiGuideView::new(
                url,
                guide.clone(),
                &title,
                glossary.as_ref(),
            ));
        }
        let guide = match warframe_acquisition::fetch_page_text(&title) {
            Ok(text) => text
                .as_deref()
                .and_then(warframe_acquisition::guide_from_text),
            // Offline: an old guide beats none.
            Err(error) => {
                return cached
                    .map(|(_, guide)| {
                        WikiGuideView::new(url.clone(), guide, &title, glossary.as_ref())
                    })
                    .ok_or(error);
            }
        };
        let _guard = WIKI_LOCK.lock().map_err(|_| "wiki cache unavailable")?;
        let mut cache = read_cache();
        cache
            .guides
            .insert(title.clone(), (now_unix(), guide.clone()));
        if let Ok(bytes) = serde_json::to_vec(&cache)
            && let Err(error) = atomicwrites::AtomicFile::new(
                &path,
                atomicwrites::OverwriteBehavior::AllowOverwrite,
            )
            .write(|file| std::io::Write::write_all(file, &bytes))
        {
            log::warn!("foundry: wiki cache write failed: {error}");
        }
        Ok(WikiGuideView::new(url, guide, &title, glossary.as_ref()))
    })
    .await
    .map_err(|_| "wiki task failed".to_owned())?
}
