//! The timers panel: open-world cycles, Baro, Varzia, resets and fissures, from warframestat.us.
//! Fetched at most every two minutes; the panel counts down between fetches on its own.
//!
//! While Baro is visiting, his stock is joined against the synced collection, the item catalogue
//! and the daily price table, so the panel can say what is owned, what is still to master and what
//! each offer is worth in platinum per ducat. That join is redone on every call (it is cheap and
//! local); only the world state itself is cached.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tauri::State;
use warframe_acquisition::{CatalogIndex, PriceTable, Trader, WorldTimers};
use warframe_domain::InventoryEntry;

use crate::SharedRuntime;

const REFRESH: Duration = Duration::from_secs(120);

static CACHE: Mutex<Option<(Instant, WorldTimers)>> = Mutex::new(None);

#[tauri::command]
pub async fn get_world_timers(state: State<'_, SharedRuntime>) -> Result<WorldTimers, String> {
    let mut timers = cached_or_fetched().await?;
    if let Some(baro) = timers
        .baro
        .as_mut()
        .filter(|baro| !baro.inventory.is_empty())
    {
        let shared = Arc::clone(state.inner());
        let mut stock = std::mem::take(baro);
        *baro = tauri::async_runtime::spawn_blocking(move || {
            enrich_from_runtime(&shared, &mut stock);
            stock
        })
        .await
        .map_err(|_| "timer task failed".to_owned())?;
    }
    Ok(timers)
}

/// The raw world state, from the cache while it is fresh.
async fn cached_or_fetched() -> Result<WorldTimers, String> {
    if let Some((at, timers)) = CACHE
        .lock()
        .map_err(|_| "timer cache unavailable")?
        .as_ref()
        && at.elapsed() < REFRESH
    {
        return Ok(timers.clone());
    }
    let fetched = tauri::async_runtime::spawn_blocking(|| {
        warframe_acquisition::fetch_world_state()
            .and_then(|bytes| warframe_acquisition::parse_world(&bytes))
    })
    .await
    .map_err(|error| error.to_string())?;
    let mut cache = CACHE.lock().map_err(|_| "timer cache unavailable")?;
    match fetched {
        Ok(timers) => {
            *cache = Some((Instant::now(), timers.clone()));
            Ok(timers)
        }
        // Keep showing the last good timers when the site is briefly down.
        Err(error) => match cache.as_ref() {
            Some((_, timers)) => {
                log::warn!("world timers: {error}");
                Ok(timers.clone())
            }
            None => Err(format!("timers unavailable: {error}")),
        },
    }
}

/// Read what the account and market know under the lock, then join outside it.
fn enrich_from_runtime(shared: &SharedRuntime, trader: &mut Trader) {
    let (collection, catalog, prices) = {
        let Ok(runtime) = shared.lock() else {
            log::warn!("world timers: application state unavailable, Baro stock left plain");
            return;
        };
        (
            runtime.core.collection_for_reconciliation().ok(),
            runtime.core.catalog(),
            runtime.core.collection_prices(),
        )
    };
    // An empty collection is one that has never been synced, not an account that owns nothing.
    let holdings = collection.as_ref().filter(|held| held.entries().len() > 0);
    enrich_baro(
        trader,
        holdings.map(|held| held.entries()),
        catalog.as_deref(),
        prices.as_deref(),
    );
}

/// Case-, space- and apostrophe-insensitive spelling of an item name, so "Prisma  gorgon" and
/// the catalogue's "Prisma Gorgon" (or a curly "Ki’Teer") meet.
fn normalized(name: &str) -> String {
    name.split_whitespace()
        .map(|word| word.replace(['\u{2018}', '\u{2019}'], "'").to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the collection says about one item: copies held across every rank, and whether it has
/// been mastered (which a mastered-and-sold item still records at quantity zero).
#[derive(Default)]
struct Held {
    owned: u32,
    mastered: bool,
}

/// Fill each offer's `owned`, `mastered`, `masterable`, `platinum` and `plat_per_ducat`.
///
/// An offer is matched by its store path first, which names the exact item, then by normalized
/// name, which is all the world state gives for most of the stock. `holdings` is `None` when no
/// collection has been read, and the offers then claim nothing about ownership.
fn enrich_baro<'a>(
    trader: &mut Trader,
    holdings: Option<impl IntoIterator<Item = &'a InventoryEntry>>,
    catalog: Option<&CatalogIndex>,
    prices: Option<&PriceTable>,
) {
    trader.holdings_known = holdings.is_some();
    let mut held: HashMap<String, Held> = HashMap::new();
    // Normalized name → the catalogue's own spelling, which is the one the price table keys on.
    let mut canonical: HashMap<String, String> = HashMap::new();
    for entry in holdings.into_iter().flatten() {
        let key = normalized(&entry.item.name);
        let slot = held.entry(key.clone()).or_default();
        slot.owned = slot.owned.saturating_add(entry.quantity);
        slot.mastered |= entry.mastered;
        canonical
            .entry(key)
            .or_insert_with(|| entry.item.name.clone());
    }
    let masterables: HashMap<String, String> = catalog
        .and_then(|catalog| catalog.unowned_masterables(std::iter::empty()).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|entry| (normalized(&entry.item.name), entry.item.name))
        .collect();

    for offer in &mut trader.inventory {
        let by_path = offer
            .catalog_path()
            .and_then(|path| catalog?.resolve(&path).cloned());
        let key = normalized(by_path.as_ref().map_or(&offer.item, |meta| meta.name()));
        let name = by_path
            .as_ref()
            .map(|meta| meta.name().to_owned())
            .or_else(|| canonical.get(&key).cloned())
            .or_else(|| masterables.get(&key).cloned())
            .unwrap_or_else(|| offer.item.clone());

        let held = held.get(&key);
        offer.owned = held.map_or(0, |held| held.owned);
        offer.mastered = held.is_some_and(|held| held.mastered);
        offer.masterable = offer.mastered
            || masterables.contains_key(&key)
            || by_path.as_ref().is_some_and(|meta| meta.masterable());
        offer.platinum = prices.and_then(|prices| {
            prices
                .price_for(&name)
                .or_else(|| prices.price_for(&offer.item))
        });
        offer.plat_per_ducat = offer
            .platinum
            .filter(|_| offer.ducats > 0)
            .map(|platinum| f64::from(platinum) / f64::from(offer.ducats));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use warframe_domain::{CatalogItem, Category, ItemId};

    const CATALOG: &[u8] = br#"[
      {"uniqueName": "/Lotus/Weapons/VoidTrader/PrismaGorgon", "name": "Prisma Gorgon", "type": "Rifle", "category": "Primary", "masterable": true},
      {"uniqueName": "/Lotus/Weapons/VoidTrader/PrismaGrakata", "name": "Prisma Grakata", "type": "Rifle", "category": "Primary", "masterable": true},
      {"uniqueName": "/Lotus/Types/Sentinels/SentinelPowersuits/PrismaShadePowerSuit", "name": "Prisma Shade", "type": "Sentinel", "category": "Sentinels", "masterable": true}
    ]"#;

    const DUMP: &[u8] = br#"{
      "Primed Continuity": [{"order_type": "sell", "median": 35}],
      "Prisma Gorgon": [{"order_type": "sell", "median": 60}],
      "Prisma Shade": [{"order_type": "sell", "median": 90}]
    }"#;

    const WORLD: &[u8] = br#"{"voidTrader": {
      "character": "Baro Ki'Teer", "location": "Strata Relay (Earth)",
      "activation": "2026-11-27T14:00:00.000Z", "expiry": "2026-11-29T14:00:00.000Z",
      "inventory": [
        {"uniqueName": "/Lotus/StoreItems/Weapons/VoidTrader/PrismaGorgon", "item": "Prisma Gorgon", "ducats": 600, "credits": 250000},
        {"item": "PRISMA GRAKATA", "ducats": 500, "credits": 200000},
        {"item": "Primed  Continuity", "ducats": 350, "credits": 110000},
        {"item": "Prisma Shade", "ducats": 0, "credits": 300000},
        {"item": "Noble Animal Glyph", "ducats": 50, "credits": 25000}
      ]
    }}"#;

    fn entry(
        path: &str,
        name: &str,
        category: Category,
        quantity: u32,
        mastered: bool,
    ) -> InventoryEntry {
        let item = CatalogItem::new(ItemId::new(path).unwrap(), name, category).unwrap();
        let mut entry = InventoryEntry::new(item, quantity);
        entry.mastered = mastered;
        entry
    }

    fn baro() -> Trader {
        warframe_acquisition::parse_world(WORLD)
            .unwrap()
            .baro
            .unwrap()
    }

    #[test]
    fn enriches_baro_stock_from_collection_catalog_and_prices() {
        let holdings = [
            // Mastered, then sold: on record at zero.
            entry(
                "/Lotus/Weapons/VoidTrader/PrismaGorgon",
                "Prisma Gorgon",
                Category::Weapon,
                0,
                true,
            ),
            // Held, levelled, not yet mastered.
            entry(
                "/Lotus/Weapons/VoidTrader/PrismaGrakata",
                "Prisma Grakata",
                Category::Weapon,
                1,
                false,
            ),
            // A mod held at two ranks counts both stacks.
            entry(
                "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarAbilityDurationModExpert",
                "Primed Continuity",
                Category::Mod,
                1,
                false,
            ),
            entry(
                "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarAbilityDurationModExpert#10",
                "Primed Continuity",
                Category::Mod,
                2,
                false,
            ),
        ];
        let catalog = CatalogIndex::from_wfcd_json(CATALOG).unwrap();
        let prices = PriceTable::from_dump_json(DUMP, "2026-11-28").unwrap();
        let mut baro = baro();
        enrich_baro(&mut baro, Some(&holdings), Some(&catalog), Some(&prices));

        assert!(baro.holdings_known);
        let row = |name: &str| {
            let offer = baro
                .inventory
                .iter()
                .find(|offer| offer.item.contains(name))
                .unwrap();
            (
                offer.owned,
                offer.mastered,
                offer.masterable,
                offer.platinum,
                offer.plat_per_ducat,
            )
        };
        assert_eq!(row("Gorgon"), (0, true, true, Some(60), Some(0.1)));
        // Matched despite the shouting: the collection's spelling, unpriced.
        assert_eq!(row("GRAKATA"), (1, false, true, None, None));
        assert_eq!(row("Continuity"), (3, false, false, Some(35), Some(0.1)));
        // Masterable from the catalogue though never held; no ducat cost means no ratio.
        assert_eq!(row("Shade"), (0, false, true, Some(90), None));
        assert_eq!(row("Glyph"), (0, false, false, None, None));
    }

    #[test]
    fn without_a_collection_claims_nothing_about_ownership() {
        let catalog = CatalogIndex::from_wfcd_json(CATALOG).unwrap();
        let mut baro = baro();
        enrich_baro(&mut baro, None::<&[InventoryEntry]>, Some(&catalog), None);
        assert!(!baro.holdings_known);
        assert!(
            baro.inventory
                .iter()
                .all(|offer| offer.owned == 0 && !offer.mastered && offer.platinum.is_none())
        );
        // Masterability is the catalogue's, so it is still known.
        assert!(baro.inventory[0].masterable);
    }

    #[test]
    fn normalizes_names() {
        assert_eq!(normalized("  Prisma   GORGON "), "prisma gorgon");
        assert_eq!(normalized("Baro Ki\u{2019}Teer"), "baro ki'teer");
    }
}
