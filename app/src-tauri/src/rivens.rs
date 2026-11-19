//! The riven explorer's backend: keeps the last sync's unveiled rivens on disk and reads them back
//! through the riven stat tables.
//!
//! Rivens live in their own file beside the price cache rather than in the database, so the
//! upstream schema stays untouched.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use warframe_acquisition::{RivenRecord, RivenTables, RivenView};

pub(crate) const RIVENS_FILE: &str = "rivens.json";
const CATALOG_FILE: &str = "catalog/catalog-generation.json";

#[derive(Serialize, Deserialize)]
pub(crate) struct SavedRivens {
    synced_unix: u64,
    pub(crate) rivens: Vec<RivenRecord>,
}

/// Write the rivens one sync found. A failure is logged and otherwise ignored: losing the riven
/// list must never fail an inventory refresh.
pub fn save(app_data: &Path, rivens: &[RivenRecord]) {
    let synced_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let bytes = match serde_json::to_vec(&SavedRivens {
        synced_unix,
        rivens: rivens.to_vec(),
    }) {
        Ok(bytes) => bytes,
        Err(error) => {
            log::warn!("rivens: encode failed: {error}");
            return;
        }
    };
    let result = AtomicFile::new(
        app_data.join(RIVENS_FILE),
        OverwriteBehavior::AllowOverwrite,
    )
    .write(|file| file.write_all(&bytes));
    match result {
        Ok(()) => log::info!("rivens: saved {}", rivens.len()),
        Err(error) => log::warn!("rivens: save failed: {error}"),
    }
}

/// The parsed stat tables, kept until the catalog file changes. Parsing the full WFCD catalog takes
/// long enough that doing it on every visit to the tab would be noticeable.
type TableCache = Mutex<Option<(SystemTime, Arc<RivenTables>)>>;
static TABLES: TableCache = Mutex::new(None);

pub(crate) fn tables(app_data: &Path) -> Option<Arc<RivenTables>> {
    let path: PathBuf = app_data.join(CATALOG_FILE);
    let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
    let mut cache = TABLES.lock().ok()?;
    if let Some((stamp, tables)) = cache.as_ref()
        && *stamp == modified
    {
        return Some(Arc::clone(tables));
    }
    let bytes = fs::read(&path).ok()?;
    let parsed = match RivenTables::from_wfcd_json(&bytes) {
        Ok(tables) if !tables.is_empty() => Arc::new(tables),
        Ok(_) => {
            log::warn!("rivens: catalog has no riven stat tables");
            return None;
        }
        Err(error) => {
            log::warn!("rivens: catalog unreadable: {error}");
            return None;
        }
    };
    *cache = Some((modified, Arc::clone(&parsed)));
    Some(parsed)
}

#[derive(Serialize)]
pub struct RivensView {
    /// When the rivens were read, or `None` before the first sync under Full access.
    synced_unix: Option<u64>,
    /// False when the catalog has not been downloaded yet, so stats cannot be read.
    catalog_ready: bool,
    rivens: Vec<RivenView>,
    /// Rivens whose type the tables do not know, left out of `rivens`.
    unreadable: usize,
}

fn load(app_data: &Path) -> RivensView {
    let saved = fs::read(app_data.join(RIVENS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SavedRivens>(&bytes).ok());
    let Some(saved) = saved else {
        return RivensView {
            synced_unix: None,
            catalog_ready: tables(app_data).is_some(),
            rivens: Vec::new(),
            unreadable: 0,
        };
    };
    let Some(tables) = tables(app_data) else {
        return RivensView {
            synced_unix: Some(saved.synced_unix),
            catalog_ready: false,
            rivens: Vec::new(),
            unreadable: saved.rivens.len(),
        };
    };
    let mut rivens: Vec<RivenView> = saved
        .rivens
        .iter()
        .filter_map(|record| tables.view(record))
        .collect();
    let unreadable = saved.rivens.len() - rivens.len();
    rivens.sort_by(|a, b| a.weapon.cmp(&b.weapon).then_with(|| a.name.cmp(&b.name)));
    RivensView {
        synced_unix: Some(saved.synced_unix),
        catalog_ready: true,
        rivens,
        unreadable,
    }
}

#[tauri::command]
pub async fn get_rivens(app: AppHandle) -> Result<RivensView, String> {
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || load(&app_data))
        .await
        .map_err(|error| error.to_string())
}

/// How many listings to keep in each list.
const LISTINGS_KEPT: usize = 5;
/// How old a weapon's listings may be when the player opens one of its rivens.
const OPENED_TTL_SECS: u64 = 30 * 60;
/// How old they may be for the price line on a card, which is filled in the background.
const CARD_TTL_SECS: u64 = 2 * 60 * 60;
/// How long the market's weapon list is reused. It changes only when the game adds weapons.
const REFERENCE_TTL_SECS: u64 = 24 * 60 * 60;
/// Spacing between auction searches. Measured: about eight searches go through back to back,
/// then everything is refused for over a minute. Background card filling stays well clear of
/// that; a riven the player opens goes almost at once.
const BACKGROUND_GAP: Duration = Duration::from_secs(10);
const OPENED_GAP: Duration = Duration::from_millis(1500);
/// How long every search waits after the market refuses one. Asking again sooner extends it.
const COOLDOWN: Duration = Duration::from_secs(120);
const PRICES_FILE: &str = "riven-prices.json";
const REFERENCE_FILE: &str = "riven-reference-v2.json";
const RATE_LIMITED: &str = "warframe.market is rate limiting this client";

#[derive(Default, Serialize, Deserialize)]
struct PriceFile {
    /// Market slug → (fetched at, listings).
    prices: std::collections::HashMap<String, (u64, warframe_market::RivenPrices)>,
}

#[derive(Serialize, Deserialize)]
struct ReferenceFile {
    fetched_unix: u64,
    reference: warframe_market::RivenReference,
}

/// Guards the cache files only; never held across a network call.
static MARKET_CACHE: Mutex<()> = Mutex::new(());

/// When the last auction search was let through, and until when the market is refusing.
struct Gate {
    last: Option<Instant>,
    cooldown_until: Option<Instant>,
}
static GATE: Mutex<Gate> = Mutex::new(Gate {
    last: None,
    cooldown_until: None,
});

/// Claim a slot for one search, `gap` after the previous one, and wait for it. Fails at once
/// during a cooldown.
fn take_search_slot(gap: Duration) -> Result<(), String> {
    let wait = {
        let mut gate = GATE.lock().map_err(|_| RATE_LIMITED.to_owned())?;
        let now = Instant::now();
        if gate.cooldown_until.is_some_and(|until| until > now) {
            return Err(RATE_LIMITED.to_owned());
        }
        let at = gate.last.map_or(now, |last| (last + gap).max(now));
        gate.last = Some(at);
        at - now
    };
    std::thread::sleep(wait);
    Ok(())
}

fn start_cooldown() {
    if let Ok(mut gate) = GATE.lock() {
        gate.cooldown_until = Some(Instant::now() + COOLDOWN);
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) {
    let Ok(bytes) = serde_json::to_vec(value) else {
        return;
    };
    if let Err(error) = AtomicFile::new(path, OverwriteBehavior::AllowOverwrite)
        .write(|file| file.write_all(&bytes))
    {
        log::warn!("rivens: cache write failed: {error}");
    }
}

fn market_error(error: warframe_market::MarketError) -> String {
    if error == warframe_market::MarketError::RateLimited {
        start_cooldown();
    }
    error.to_string()
}

fn reference(
    app_data: &Path,
    transport: &warframe_market::MarketHttp,
) -> Result<warframe_market::RivenReference, String> {
    let path = app_data.join(REFERENCE_FILE);
    let cached = {
        let _guard = MARKET_CACHE
            .lock()
            .map_err(|_| "riven cache is unavailable".to_owned())?;
        read_json::<ReferenceFile>(&path)
    };
    if let Some(file) = &cached
        && now_unix().saturating_sub(file.fetched_unix) < REFERENCE_TTL_SECS
    {
        return Ok(file.reference.clone());
    }
    match warframe_market::RivenReference::fetch(transport) {
        Ok(reference) => {
            let _guard = MARKET_CACHE
                .lock()
                .map_err(|_| "riven cache is unavailable".to_owned())?;
            write_json(
                &path,
                &ReferenceFile {
                    fetched_unix: now_unix(),
                    reference: reference.clone(),
                },
            );
            Ok(reference)
        }
        // An old list beats none: weapons are rarely removed.
        Err(error) => cached
            .map(|file| file.reference)
            .ok_or_else(|| market_error(error)),
    }
}

fn prices(
    app_data: &Path,
    pacer: warframe_acquisition::RequestPacer,
    weapon_path: &str,
    opened: bool,
) -> Result<Option<warframe_market::RivenPrices>, String> {
    let transport = warframe_market::MarketHttp::new(pacer).map_err(market_error)?;
    let reference = reference(app_data, &transport)?;
    let Some(slug) = reference.slug_for(weapon_path).map(str::to_owned) else {
        return Ok(None);
    };
    let path = app_data.join(PRICES_FILE);
    let ttl = if opened {
        OPENED_TTL_SECS
    } else {
        CARD_TTL_SECS
    };
    let cached = {
        let _guard = MARKET_CACHE
            .lock()
            .map_err(|_| "riven cache is unavailable".to_owned())?;
        read_json::<PriceFile>(&path).and_then(|mut file| file.prices.remove(&slug))
    };
    if let Some((fetched, cached)) = &cached
        && now_unix().saturating_sub(*fetched) < ttl
    {
        return Ok(Some(cached.clone()));
    }
    let fetched =
        take_search_slot(if opened { OPENED_GAP } else { BACKGROUND_GAP }).and_then(|()| {
            warframe_market::RivenPrices::fetch(&transport, &reference, &slug, LISTINGS_KEPT)
                .map_err(market_error)
        });
    let fresh = match fetched {
        Ok(fresh) => fresh,
        // Stale listings beat an error on a card.
        Err(error) => return cached.map(|(_, prices)| Some(prices)).ok_or(error),
    };
    let now = now_unix();
    let _guard = MARKET_CACHE
        .lock()
        .map_err(|_| "riven cache is unavailable".to_owned())?;
    let mut file = read_json::<PriceFile>(&path).unwrap_or_default();
    file.prices
        .retain(|_, (fetched, _)| now.saturating_sub(*fetched) < CARD_TTL_SECS);
    file.prices.insert(slug, (now, fresh.clone()));
    write_json(&path, &file);
    Ok(Some(fresh))
}

/// The cheapest rivens listed for a weapon, overall and from sellers in game. `None` when the
/// market does not list rivens for that weapon. `opened` is true when the player opened one of
/// its rivens, which asks for fresher listings and skips the background spacing.
#[derive(Serialize)]
pub struct RivenWeapon {
    path: String,
    name: String,
    kind: &'static str,
    image: Option<String>,
}

/// Every weapon that can take a riven, for the Finder.
#[tauri::command]
pub async fn get_riven_weapons(
    state: tauri::State<'_, crate::SharedRuntime>,
) -> Result<Vec<RivenWeapon>, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let tables = tables(&app_data).ok_or("the item catalogue has not downloaded yet")?;
        Ok(tables
            .riven_weapons()
            .into_iter()
            .map(|(path, name, kind, image)| RivenWeapon {
                path,
                name,
                kind,
                image: image.map(|file| {
                    format!("https://raw.githubusercontent.com/WFCD/warframe-items/master/data/img/{file}")
                }),
            })
            .collect())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn get_riven_prices(
    weapon_path: String,
    opened: bool,
    state: tauri::State<'_, crate::SharedRuntime>,
) -> Result<Option<warframe_market::RivenPrices>, String> {
    let (pacer, app_data) = {
        let runtime = state
            .lock()
            .map_err(|_| "application state is unavailable".to_owned())?;
        (runtime.live_prices.pacer(), runtime.app_data.clone())
    };
    tauri::async_runtime::spawn_blocking(move || prices(&app_data, pacer, &weapon_path, opened))
        .await
        .map_err(|error| error.to_string())?
}

fn round_to(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// The listing for one of the player's own rivens, exactly as the last sync read it.
fn auction_for(
    app_data: &Path,
    reference: &warframe_market::RivenReference,
    riven_id: &str,
    platinum: u32,
) -> Result<warframe_market::NewRivenAuction, String> {
    let saved = read_json::<SavedRivens>(&app_data.join(RIVENS_FILE))
        .ok_or("no rivens have been read yet")?;
    let record = saved
        .rivens
        .iter()
        .find(|record| record.id == riven_id)
        .ok_or("that riven is not in the last inventory read")?;
    let tables = tables(app_data).ok_or("the item catalog is not loaded")?;
    let view = tables
        .view(record)
        .ok_or("this riven's type is not in the catalog")?;
    let weapon_slug = reference
        .slug_for(&record.weapon)
        .ok_or("warframe.market does not list rivens for this weapon")?
        .to_owned();
    let scale = f64::from(view.rank + 1) / f64::from(view.max_rank + 1);
    let attributes = view
        .stats
        .iter()
        .map(|stat| {
            let slug = reference
                .attribute_slug(&stat.tag)
                .ok_or_else(|| format!("warframe.market has no stat for {}", stat.label))?;
            let value = stat.max_rank_value * scale;
            let value = match stat.format {
                warframe_acquisition::StatFormat::Percent => round_to(value * 100.0, 1),
                warframe_acquisition::StatFormat::Multiplier => round_to(1.0 + value, 2),
                warframe_acquisition::StatFormat::Plain => round_to(value, 1),
            };
            Ok(warframe_market::NewRivenAttribute {
                url_name: slug.to_owned(),
                value,
                positive: !stat.curse,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(warframe_market::NewRivenAuction {
        weapon_slug,
        name: view.name.to_lowercase(),
        attributes,
        mastery_level: view.mastery_req,
        re_rolls: view.rerolls,
        mod_rank: view.rank,
        polarity: view.polarity.as_deref().unwrap_or("madurai").to_lowercase(),
        platinum,
    })
}

/// Put one of the player's rivens up for sale at a fixed price.
#[tauri::command]
pub async fn list_riven(
    riven_id: String,
    platinum: u32,
    state: tauri::State<'_, crate::SharedRuntime>,
) -> Result<(), String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (pacer, app_data) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            crate::market_inventory_writes_authorized(&runtime)?;
            (runtime.live_prices.pacer(), runtime.app_data.clone())
        };
        let transport = warframe_market::MarketHttp::new(pacer).map_err(market_error)?;
        let reference = reference(&app_data, &transport)?;
        let auction = auction_for(&app_data, &reference, &riven_id, platinum)?;
        log::info!(
            "market: listing riven weapon={} stats={} platinum={}",
            auction.weapon_slug,
            auction.attributes.len(),
            platinum
        );
        crate::write_then_refresh(&shared, "riven", |transport, token| {
            warframe_market::create_riven_auction(transport, token, &auction)
        })
        .map(|_| ())
    })
    .await
    .map_err(|_| "listing task failed".to_owned())?
}

#[derive(Serialize)]
pub struct StatChoice {
    tag: String,
    label: String,
    /// For a spliced stat, what makes it: "Heat + Cold".
    recipe: Option<String>,
}

#[derive(Serialize)]
pub struct PlanOptions {
    /// Stats that can roll on this riven.
    rollable: Vec<StatChoice>,
    /// Stats only a splice can make.
    spliced: Vec<StatChoice>,
}

fn riven_record(app_data: &Path, riven_id: &str) -> Result<RivenRecord, String> {
    read_json::<SavedRivens>(&app_data.join(RIVENS_FILE))
        .ok_or("no rivens have been read yet")?
        .rivens
        .into_iter()
        .find(|record| record.id == riven_id)
        .ok_or_else(|| "that riven is not in the last inventory read".to_owned())
}

/// The stats a riven can be planned for: what it can roll, and what it could be spliced into.
#[tauri::command]
pub async fn riven_plan_options(
    riven_id: String,
    state: tauri::State<'_, crate::SharedRuntime>,
) -> Result<PlanOptions, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let record = riven_record(&app_data, &riven_id)?;
        let tables = tables(&app_data).ok_or("the item catalog is not loaded")?;
        let options = tables.stat_options(&record.riven_type);
        let label = |tag: &str| {
            options
                .iter()
                .find(|(known, _)| known == tag)
                .map_or_else(|| tag.to_owned(), |(_, label)| label.clone())
        };
        let melee = record.riven_type.contains("Melee");
        let pool: Vec<&str> = options
            .iter()
            .map(|(tag, _)| tag.as_str())
            .filter(|tag| !warframe_acquisition::is_spliced(tag))
            .collect();
        let rollable = pool
            .iter()
            .map(|tag| StatChoice {
                tag: (*tag).to_owned(),
                label: label(tag),
                recipe: None,
            })
            .collect();
        let spliced = options
            .iter()
            .filter(|(tag, _)| warframe_acquisition::is_spliced(tag))
            .filter_map(|(tag, name)| {
                let pairs = warframe_acquisition::splice_inputs(tag, melee, &pool);
                (!pairs.is_empty()).then(|| StatChoice {
                    tag: tag.clone(),
                    label: name.clone(),
                    recipe: Some(
                        pairs
                            .iter()
                            .map(|(a, b)| format!("{} + {}", label(a), label(b)))
                            .collect::<Vec<_>>()
                            .join(" or "),
                    ),
                })
            })
            .collect();
        Ok(PlanOptions { rollable, spliced })
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The steps, locks and splices to reach the wanted stats on one of the account's rivens.
#[tauri::command]
pub async fn plan_riven_rolls(
    riven_id: String,
    targets: Vec<String>,
    negative: bool,
    state: tauri::State<'_, crate::SharedRuntime>,
) -> Result<warframe_acquisition::Plan, String> {
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let record = riven_record(&app_data, &riven_id)?;
        let tables = tables(&app_data).ok_or("the item catalog is not loaded")?;
        let options = tables.stat_options(&record.riven_type);
        let label = |tag: &str| {
            options
                .iter()
                .find(|(known, _)| known == tag)
                .map_or_else(|| tag.to_owned(), |(_, label)| label.clone())
        };
        let pool: Vec<&str> = options
            .iter()
            .map(|(tag, _)| tag.as_str())
            .filter(|tag| !warframe_acquisition::is_spliced(tag))
            .collect();
        warframe_acquisition::plan_riven(&warframe_acquisition::PlanRequest {
            pool,
            melee: record.riven_type.contains("Melee"),
            targets: targets.iter().map(String::as_str).collect(),
            negative,
            rerolls: record.rerolls,
            label: &label,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}
