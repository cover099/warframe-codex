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

pub(crate) fn catalog(app_data: &Path) -> Option<Arc<FoundryCatalog>> {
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

/// The collection plus each item's affinity from the last sync.
struct WithXp {
    holdings: Holdings,
    xp: BTreeMap<String, u64>,
}

impl warframe_acquisition::FoundryHoldings for WithXp {
    fn quantity(&self, path: &str) -> u32 {
        self.holdings.quantity(path)
    }
    fn mastered(&self, path: &str) -> bool {
        self.holdings.mastered(path)
    }
    fn xp(&self, path: &str) -> Option<u64> {
        self.xp.get(path).copied()
    }
}

/// One item with what finishing it would take beyond what is held.
#[derive(Serialize)]
pub struct FoundryEntry {
    #[serde(flatten)]
    item: FoundryItem,
    /// Platinum to buy every missing part at its sold price. `None` when a missing part cannot be
    /// bought or has no price; resources are not counted.
    plat_to_finish: Option<u32>,
    /// The chance the relics held drop every missing part, opened at the refinement held.
    /// `None` when some missing part drops from no relic held.
    relic_odds: Option<f64>,
}

/// Plat and relic odds for what an item is missing.
fn finishing(
    item: &FoundryItem,
    sources: &[ComponentSources],
    relics_held: &BTreeMap<String, [u32; 4]>,
    price: &dyn Fn(&str) -> Option<u32>,
) -> (Option<u32>, Option<f64>) {
    let missing: Vec<(&warframe_acquisition::ComponentStatus, u32)> = item
        .components
        .iter()
        .filter(|c| c.role != warframe_acquisition::ComponentRole::Resource && c.held < c.needed)
        .map(|c| (c, c.needed - c.held))
        .collect();
    if missing.is_empty() {
        return (Some(0), None);
    }
    let mut plat = Some(0u32);
    let mut odds = Some(1.0f64);
    for (component, count) in missing {
        let source = sources.iter().find(|source| source.path == component.path);
        plat = plat.and_then(|total| {
            let each = price(source?.market_name.as_deref()?)?;
            Some(total + each * count)
        });
        // The chance that no relic copy held drops this part.
        let miss: f64 = source
            .map(|source| {
                source
                    .relics
                    .iter()
                    .filter_map(|relic| Some((relic, relics_held.get(&relic.relic)?)))
                    .map(|(relic, held)| {
                        (0..4)
                            .map(|tier| {
                                let chance = if relic.chances[tier] > 0.0 {
                                    relic.chances[tier]
                                } else {
                                    relic.chances[0]
                                };
                                (1.0 - chance / 100.0).powi(held[tier] as i32)
                            })
                            .product::<f64>()
                    })
                    .product()
            })
            .unwrap_or(1.0);
        let hit = 1.0 - miss;
        odds = odds
            .map(|odds| odds * hit.powi(count as i32))
            .filter(|odds| *odds > 0.0);
    }
    (plat, odds)
}

#[derive(Serialize)]
pub struct FoundryView {
    catalog_ready: bool,
    /// False before an inventory has been read: nothing can be marked owned or buildable.
    holdings_known: bool,
    /// False when DE's recipe export could not be fetched: parts show no resources.
    part_recipes: bool,
    items: Vec<FoundryEntry>,
}

/// What the stored collection holds, and the relics in it by name ("Axi B1" → count).
type RelicsHeld = BTreeMap<String, [u32; 4]>;

fn holdings(shared: &SharedRuntime) -> Result<(Holdings, RelicsHeld, bool), String> {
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
            // "Axi B1 Radiant" → ("Axi B1", 3).
            let (base, tier) = entry
                .item
                .name
                .rsplit_once(' ')
                .map_or((entry.item.name.as_str(), ""), |(base, tier)| (base, tier));
            let index = match tier {
                "Exceptional" => 1,
                "Flawless" => 2,
                "Radiant" => 3,
                _ => 0,
            };
            relics_held.entry(base.to_owned()).or_insert([0; 4])[index] += entry.quantity;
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
        let (app_data, hide_founders) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (
                runtime.app_data.clone(),
                runtime.preferences.hide_unowned_founders,
            )
        };
        let Some(catalog) = catalog(&app_data) else {
            return Ok(FoundryView {
                catalog_ready: false,
                holdings_known: false,
                part_recipes: false,
                items: Vec::new(),
            });
        };
        let (holdings, relics_held, known) = holdings(&shared)?;
        let prices = shared
            .lock()
            .map_err(|_| "application state is unavailable".to_owned())?
            .core
            .collection_prices();
        let price = |name: &str| prices.as_ref().and_then(|prices| prices.price_for(name));
        let recipes = part_recipes(&app_data);
        let with_xp = WithXp {
            holdings,
            xp: crate::mastery_progress::saved_xp(&app_data),
        };
        let items = catalog
            .status(&with_xp, recipes.as_deref())
            .into_iter()
            .filter(|item| {
                !(hide_founders
                    && warframe_acquisition::is_founders_exclusive(&item.path)
                    && !item.owned
                    && !item.mastered)
            })
            .map(|item| {
                let (plat_to_finish, relic_odds) = if item.craftable && !item.mastered {
                    let sources = catalog.sources(&item.path).unwrap_or_default();
                    finishing(&item, &sources, &relics_held, &price)
                } else {
                    (None, None)
                };
                FoundryEntry {
                    item,
                    plat_to_finish,
                    relic_odds,
                }
            })
            .collect();
        Ok(FoundryView {
            catalog_ready: true,
            holdings_known: known,
            part_recipes: recipes.is_some(),
            items,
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
    /// Vendors, syndicates, Market or Dojo labs that sell this blueprint/part/item directly.
    offers: Vec<warframe_acquisition::Offer>,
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
        let shop_table = shops(&app_data, &catalog);
        let (_, relics_held, _) = holdings(&shared)?;
        let mut views: Vec<SourcesView> = sources
            .into_iter()
            .map(|component: ComponentSources| {
                let mut relics: Vec<RelicOption> = component
                    .relics
                    .into_iter()
                    .map(|source| RelicOption {
                        vaulted: relic_table
                            .as_ref()
                            .and_then(|table| table.vaulted(&source.relic)),
                        held: relics_held
                            .get(&source.relic)
                            .map_or(0, |held| held.iter().sum()),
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
                let offers = shop_table
                    .as_deref()
                    .map(|table| table.offers(&component.path).to_vec())
                    .unwrap_or_default();
                SourcesView {
                    platinum: component
                        .market_name
                        .as_deref()
                        .and_then(|name| prices.as_ref().and_then(|prices| prices.price_for(name))),
                    offers,
                    path: component.path,
                    name: component.name,
                    market_name: component.market_name,
                    relics,
                    missions: component.missions,
                }
            })
            .collect();
        // Whole items bought directly from a vendor (e.g. Coda weapons from Eleanor, Tenet melees
        // from Ergo Glast) have no crafting components, so expose their vendor offers directly.
        if views.is_empty()
            && let Some(offers) = shop_table
                .as_deref()
                .map(|table| table.offers(&item_path).to_vec())
                .filter(|offers| !offers.is_empty())
        {
            views.push(SourcesView {
                path: item_path,
                name: "Whole item".to_owned(),
                market_name: None,
                platinum: None,
                offers,
                relics: Vec::new(),
                missions: Vec::new(),
            });
        }
        Ok(views)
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

const SYNDICATES_FILE: &str = "export-syndicates.json";
const VENDORS_FILE: &str = "export-vendors.json";
/// File stamps of the syndicate, vendor and recipe exports, and the shops built from them.
type ShopCache = Mutex<
    Option<(
        (Option<SystemTime>, Option<SystemTime>, Option<SystemTime>),
        Arc<warframe_acquisition::Shops>,
    )>,
>;
static SHOPS: ShopCache = Mutex::new(None);

/// A public export file, downloaded weekly and kept on disk. `None` when it has never arrived.
fn weekly_export(app_data: &Path, file: &str, url: &str) -> Option<SystemTime> {
    let path = app_data.join(file);
    let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok();
    let stale = modified
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_none_or(|age| age.as_secs() >= RECIPES_TTL_SECS);
    if stale {
        match warframe_acquisition::fetch_public_export(url) {
            Ok(bytes) => {
                if let Err(error) = atomicwrites::AtomicFile::new(
                    &path,
                    atomicwrites::OverwriteBehavior::AllowOverwrite,
                )
                .write(|file| std::io::Write::write_all(file, &bytes))
                {
                    log::warn!("foundry: {file} write failed: {error}");
                }
            }
            Err(error) => log::warn!("foundry: {file} unavailable: {error}"),
        }
    }
    fs::metadata(&path).and_then(|meta| meta.modified()).ok()
}

/// Every shop, from the syndicate and vendor exports plus the catalogue's credit blueprints.
fn shops(app_data: &Path, catalog: &FoundryCatalog) -> Option<Arc<warframe_acquisition::Shops>> {
    let recipes = part_recipes(app_data);
    let stamps = (
        weekly_export(
            app_data,
            SYNDICATES_FILE,
            warframe_acquisition::EXPORT_SYNDICATES_URL,
        ),
        weekly_export(
            app_data,
            VENDORS_FILE,
            warframe_acquisition::EXPORT_VENDORS_URL,
        ),
        fs::metadata(app_data.join(RECIPES_FILE))
            .and_then(|meta| meta.modified())
            .ok(),
    );
    let mut cache = SHOPS.lock().ok()?;
    if let Some((cached, shops)) = cache.as_ref()
        && *cached == stamps
    {
        return Some(Arc::clone(shops));
    }
    let syndicates = fs::read(app_data.join(SYNDICATES_FILE)).ok()?;
    let vendors = fs::read(app_data.join(VENDORS_FILE)).ok()?;
    let mut shops = warframe_acquisition::Shops::from_exports(&syndicates, &vendors, &|path| {
        catalog.name_of(path)
    })
    .ok()?;
    for (blueprint, credits) in catalog.credit_blueprints() {
        let excluded = recipes
            .as_deref()
            .is_some_and(|recipes| recipes.is_excluded_from_market(blueprint));
        shops.add_credit_blueprint(blueprint.to_owned(), credits, excluded);
    }
    let shops = Arc::new(shops);
    *cache = Some((stamps, Arc::clone(&shops)));
    Some(shops)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PurchaseKind {
    FramePart,
    WeaponPart,
    /// A whole weapon, frame or companion, sold built.
    Whole,
}

#[derive(Serialize)]
pub struct Purchase {
    item_path: String,
    item: String,
    /// The part bought, or `None` for the whole item.
    part: Option<String>,
    kind: PurchaseKind,
    vendor: String,
    count: u32,
    /// For all `count`.
    cost: u64,
    credits: u64,
    rank: Option<u32>,
    rotating: bool,
}

/// Everything missing that one currency buys.
#[derive(Serialize)]
pub struct CurrencyPlan {
    currency: warframe_acquisition::Currency,
    /// What the account holds of it, where the last sync said.
    held: Option<i64>,
    cost: u64,
    credits: u64,
    frame_parts: u32,
    weapon_parts: u32,
    whole: u32,
    vendors: Vec<String>,
    purchases: Vec<Purchase>,
}

#[derive(Serialize)]
pub struct VendorsView {
    ready: bool,
    currencies: Vec<CurrencyPlan>,
}

/// Purchases grouped by currency, most purchases first.
fn vendor_plan(
    items: &[FoundryItem],
    shops: &warframe_acquisition::Shops,
    holdings: &Holdings,
    progress: Option<&warframe_acquisition::AccountProgress>,
) -> Vec<CurrencyPlan> {
    let mut plans: BTreeMap<warframe_acquisition::Currency, CurrencyPlan> = BTreeMap::new();
    let mut add = |offer: &warframe_acquisition::Offer, purchase: Purchase| {
        let plan = plans
            .entry(offer.currency.clone())
            .or_insert_with(|| CurrencyPlan {
                held: match &offer.currency {
                    warframe_acquisition::Currency::Standing { syndicate, .. } => {
                        progress.and_then(|progress| progress.standing.get(syndicate).copied())
                    }
                    warframe_acquisition::Currency::Item { path, .. } => {
                        Some(i64::from(holdings.quantity(path)))
                    }
                    warframe_acquisition::Currency::Credits => progress
                        .and_then(|progress| progress.credits)
                        .and_then(|credits| i64::try_from(credits).ok()),
                },
                currency: offer.currency.clone(),
                cost: 0,
                credits: 0,
                frame_parts: 0,
                weapon_parts: 0,
                whole: 0,
                vendors: Vec::new(),
                purchases: Vec::new(),
            });
        plan.cost += purchase.cost;
        plan.credits += purchase.credits;
        match purchase.kind {
            PurchaseKind::FramePart => plan.frame_parts += purchase.count,
            PurchaseKind::WeaponPart => plan.weapon_parts += purchase.count,
            PurchaseKind::Whole => plan.whole += purchase.count,
        }
        if !plan.vendors.contains(&purchase.vendor) {
            plan.vendors.push(purchase.vendor.clone());
        }
        plan.purchases.push(purchase);
    };

    for item in items.iter().filter(|item| !item.owned && !item.mastered) {
        let whole = shops.offers(&item.path);
        if !whole.is_empty() {
            for offer in whole {
                add(
                    offer,
                    Purchase {
                        item_path: item.path.clone(),
                        item: item.name.clone(),
                        part: None,
                        kind: PurchaseKind::Whole,
                        vendor: offer.vendor.clone(),
                        count: 1,
                        cost: offer.cost,
                        credits: offer.credits,
                        rank: offer.rank,
                        rotating: offer.rotating,
                    },
                );
            }
            continue;
        }
        for component in item.components.iter().filter(|component| {
            matches!(
                component.role,
                warframe_acquisition::ComponentRole::Blueprint
                    | warframe_acquisition::ComponentRole::Part
            ) && component.held < component.needed
        }) {
            let count = component.needed - component.held;
            for offer in shops.offers(&component.path) {
                add(
                    offer,
                    Purchase {
                        item_path: item.path.clone(),
                        item: item.name.clone(),
                        part: Some(component.name.clone()),
                        kind: if item.tab == "warframe" {
                            PurchaseKind::FramePart
                        } else {
                            PurchaseKind::WeaponPart
                        },
                        vendor: offer.vendor.clone(),
                        count,
                        cost: offer.cost * u64::from(count),
                        credits: offer.credits * u64::from(count),
                        rank: offer.rank,
                        rotating: offer.rotating,
                    },
                );
            }
        }
    }
    let mut currencies: Vec<CurrencyPlan> = plans.into_values().collect();
    currencies.sort_by_key(|plan| std::cmp::Reverse(plan.purchases.len()));
    currencies
}

/// What would have to be bought, and with what, to build every item neither built nor mastered.
#[tauri::command]
pub async fn get_vendor_plan(state: State<'_, SharedRuntime>) -> Result<VendorsView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, hide_founders) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (
                runtime.app_data.clone(),
                runtime.preferences.hide_unowned_founders,
            )
        };
        let Some(catalog) = catalog(&app_data) else {
            return Ok(VendorsView {
                ready: false,
                currencies: Vec::new(),
            });
        };
        let Some(shops) = shops(&app_data, &catalog) else {
            return Ok(VendorsView {
                ready: false,
                currencies: Vec::new(),
            });
        };
        let (held, _, _) = holdings(&shared)?;
        let progress = crate::mastery_progress::saved_progress(&app_data);
        let with_xp = WithXp {
            holdings: held,
            xp: BTreeMap::new(),
        };
        let items: Vec<_> = catalog
            .status(&with_xp, part_recipes(&app_data).as_deref())
            .into_iter()
            .filter(|item| {
                !(hide_founders
                    && warframe_acquisition::is_founders_exclusive(&item.path)
                    && !item.owned
                    && !item.mastered)
            })
            .collect();
        let holdings = &with_xp.holdings;

        let currencies = vendor_plan(&items, &shops, holdings, progress.as_ref());
        Ok(VendorsView {
            ready: true,
            currencies,
        })
    })
    .await
    .map_err(|_| "vendor plan failed".to_owned())?
}
