//! The timers panel: open-world cycles, Baro, Varzia, resets and fissures, from warframestat.us.
//! Fetched at most every two minutes; the panel counts down between fetches on its own.
//!
//! While Baro is visiting, his stock is joined against the synced collection, the item catalogue
//! and the daily price table, so the panel can say what is owned, what is still to master and what
//! each offer is worth in platinum per ducat. That join is redone on every call (it is cheap and
//! local); only the world state itself is cached.
//!
//! The weekly checklist's auto-ticks are joined the same way: the last inventory sync's weekly
//! evidence, saved with the mastery facts, read against this week's reset window and the live
//! Archon hunt and Nightwave acts.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tauri::State;
use warframe_acquisition::{CatalogIndex, PriceTable, Trader, WeeklyAccountState, WorldTimers};
use warframe_domain::InventoryEntry;

use crate::SharedRuntime;

const REFRESH: Duration = Duration::from_secs(120);
const WEEK: i64 = 7 * 86_400;
/// 1970-01-05T00:00Z, the first Monday after the epoch: every weekly reset lands on this grid.
const MONDAY: i64 = 4 * 86_400;
const SEARCH_PULSES: u32 = 5;
const ARCHIMEDEA_PULSES: u32 = 2;

static CACHE: Mutex<Option<(Instant, WorldTimers)>> = Mutex::new(None);

/// The world timers plus what the last inventory sync says of this week's chores.
#[derive(Serialize)]
pub struct WorldView {
    #[serde(flatten)]
    timers: WorldTimers,
    /// `None` before any inventory sync.
    weekly_auto: Option<WeeklyAutoProgress>,
}

/// This week's chores as the last inventory sync shows them, keyed by the checklist's chore ids.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WeeklyAutoProgress {
    pub synced_unix: u64,
    /// Chore id → auto-detected count (1 for a single tick, 1..=5 for Netracells).
    pub done: BTreeMap<String, u32>,
    /// Chore id → live progress note ("2/7 acts", "SP 10/10", "3/5 pulses").
    pub notes: BTreeMap<String, String>,
}

#[tauri::command]
pub async fn get_world_timers(state: State<'_, SharedRuntime>) -> Result<WorldView, String> {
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
    let app_data = state
        .lock()
        .map_err(|_| "application state is unavailable".to_owned())?
        .app_data
        .clone();
    let saved = tauri::async_runtime::spawn_blocking(move || {
        crate::mastery_progress::saved_progress_at(&app_data)
    })
    .await
    .map_err(|_| "timer task failed".to_owned())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        });
    let weekly_auto = saved.map(|(synced_unix, progress)| {
        weekly_auto(
            &progress.weekly,
            &timers,
            synced_unix,
            weekly_ends(&timers, now),
        )
    });
    Ok(WorldView {
        timers,
        weekly_auto,
    })
}

/// The next Monday 00:00 UTC strictly after `now`.
fn next_monday(now: i64) -> i64 {
    MONDAY + ((now - MONDAY).div_euclid(WEEK) + 1) * WEEK
}

/// When this week's chores run out, as the checklist reckons it: the live Archon hunt expiry (or
/// Teshin's), moved on by whole weeks once it has passed, else the next Monday.
fn weekly_ends(timers: &WorldTimers, now: i64) -> i64 {
    let live = |name: &str| {
        timers
            .resets
            .iter()
            .find(|reset| reset.name == name && reset.ends > 0)
            .map(|reset| reset.ends)
    };
    let mut ends = live("Archon hunt")
        .or_else(|| live("Teshin's weekly"))
        .unwrap_or_else(|| next_monday(now));
    if ends <= now {
        // Both sides are positive here, so this is a ceiling division.
        ends += (now - ends + WEEK) / WEEK * WEEK;
    }
    ends
}

/// Read one sync's weekly evidence against the week that ends at `weekly_ends`.
///
/// Every rule needs proof the evidence belongs to *this* week: a matching hunt id, or a
/// timestamp inside the window. A sync from before the week began proves nothing at all.
fn weekly_auto(
    weekly: &WeeklyAccountState,
    world: &WorldTimers,
    synced_unix: u64,
    weekly_ends: i64,
) -> WeeklyAutoProgress {
    let week_start = weekly_ends - WEEK;
    let mut auto = WeeklyAutoProgress {
        synced_unix,
        ..WeeklyAutoProgress::default()
    };
    if i64::try_from(synced_unix).unwrap_or(i64::MAX) < week_start {
        return auto;
    }
    let mut tick = |id: &str, count: u32| {
        auto.done.insert(id.to_owned(), count);
    };
    let this_period = |at: i64| at > week_start && at <= weekly_ends + 3600;
    let mut notes = BTreeMap::new();

    if let Some(hunt) = world.archon_hunt_id.as_deref() {
        if weekly.archon_sortie_id.as_deref() == Some(hunt) {
            tick("archon", 1);
        } else if let Some(missions) = weekly.archon_missions.get(hunt).filter(|n| **n > 0) {
            notes.insert(
                "archon".to_owned(),
                format!("{}/3 missions", missions.min(&3)),
            );
        }
    }

    if weekly.entrati_vault_reset_unix.is_some_and(this_period) {
        let deep = weekly.deep_archimedea_score > 0;
        let temporal = weekly.temporal_archimedea_score > 0;
        if deep {
            tick("deep-archimedea", 1);
        }
        if temporal {
            tick("temporal-archimedea", 1);
        }
        let archimedea =
            u32::from(deep) * ARCHIMEDEA_PULSES + u32::from(temporal) * ARCHIMEDEA_PULSES;
        let netracells = weekly
            .entrati_vault_count
            .saturating_sub(archimedea)
            .min(SEARCH_PULSES.saturating_sub(archimedea));
        if netracells > 0 {
            tick("netracells", netracells);
        }
        if weekly.entrati_vault_count > 0 {
            notes.insert(
                "netracells".to_owned(),
                format!(
                    "{}/{SEARCH_PULSES} pulses",
                    weekly.entrati_vault_count.min(SEARCH_PULSES)
                ),
            );
        }
    }

    let tracks: Vec<_> = weekly
        .circuit
        .iter()
        .filter(|track| this_period(track.expiry_unix))
        .collect();
    let progress: Vec<String> = tracks
        .iter()
        .filter(|track| track.tier > 0)
        .map(|track| {
            let label = if track.category.eq_ignore_ascii_case("EXC_HARD") {
                "SP"
            } else {
                "Normal"
            };
            format!("{label} {}/{}", track.tier, track.max_tier)
        })
        .collect();
    if !progress.is_empty() {
        notes.insert("duviri-circuit".to_owned(), progress.join(" · "));
    }
    if tracks
        .iter()
        .any(|track| track.max_tier > 0 && track.tier >= track.max_tier)
    {
        tick("duviri-circuit", 1);
    }

    if !world.nightwave_weeklies.is_empty() && !weekly.nightwave_completed_weeklies.is_empty() {
        let matched = world
            .nightwave_weeklies
            .iter()
            .filter(|act| {
                weekly
                    .nightwave_completed_weeklies
                    .iter()
                    .any(|done| done.eq_ignore_ascii_case(act))
            })
            .count();
        let total = world.nightwave_weeklies.len();
        if matched > 0 {
            notes.insert("nightwave".to_owned(), format!("{matched}/{total} acts"));
        }
        if matched >= total {
            tick("nightwave", 1);
        }
    }

    for (vendor, expiry) in &weekly.vendor_purchase_expiries {
        if *expiry <= week_start || *expiry > weekly_ends + 86_400 {
            continue;
        }
        let names = |needles: &[&str]| needles.iter().any(|needle| vendor.contains(needle));
        if names(&["TeshinHardMode"]) {
            tick("teshin", 1);
        }
        if names(&["EntratiLab", "Bird3", "Cavia"]) {
            tick("bird3", 1);
        }
        if names(&["IronWake", "Palladino"]) {
            tick("iron-wake", 1);
        }
        if names(&["Duviri", "Acrithis"]) {
            tick("acrithis", 1);
        }
        if names(&["VoidTrader", "Baro"]) {
            tick("baro", 1);
        }
    }

    for (tag, at) in &weekly.periodic_completions {
        if *at < week_start || *at > weekly_ends {
            continue;
        }
        let tag = tag.to_lowercase();
        if tag.contains("kahl") || tag.contains("narmer") {
            tick("kahl", 1);
        }
        if ["treasure", "ayatan", "maroo"]
            .iter()
            .any(|needle| tag.contains(needle))
        {
            tick("ayatan", 1);
        }
    }

    if weekly.descent_steel_expiry.is_some_and(this_period) {
        tick("descendia-sp", 1);
    }
    if weekly.descent_normal_expiry.is_some_and(this_period) {
        tick("descendia", 1);
    }

    auto.notes = notes;
    auto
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

    /// 2026-12-07T00:00:00Z, a Monday: the weekly reset.
    const RESET: i64 = 1_796_601_600;
    const WEEK_START: i64 = RESET - WEEK;
    const SYNCED: u64 = (RESET - 3 * 86_400) as u64;

    fn timers() -> WorldTimers {
        WorldTimers {
            resets: vec![warframe_acquisition::Reset {
                name: "Archon hunt".into(),
                detail: Some("Archon Nira".into()),
                ends: RESET,
            }],
            archon_hunt_id: Some("6afa43fe561ba20390474f32".into()),
            nightwave_weeklies: [
                "seasonweeklyshotgunoffense",
                "seasonweeklyhardkillenemies",
                "seasonweeklyopenworld",
                "seasonweeklycaches",
                "seasonweeklyhardsyndicate",
                "seasonweeklyrelics",
                "seasonweeklymobiledefense",
            ]
            .map(str::to_owned)
            .to_vec(),
            ..WorldTimers::default()
        }
    }

    fn track(category: &str, expiry_unix: i64, tier: u32, max_tier: u32) -> CircuitTrack {
        CircuitTrack {
            category: category.into(),
            expiry_unix,
            tier,
            max_tier,
        }
    }

    fn done(auto: &WeeklyAutoProgress) -> Vec<(&str, u32)> {
        auto.done.iter().map(|(id, n)| (id.as_str(), *n)).collect()
    }

    use warframe_acquisition::CircuitTrack;

    #[test]
    fn weekly_ends_follows_the_archon_hunt_and_rolls_over_on_the_clock() {
        let world = timers();
        assert_eq!(weekly_ends(&world, WEEK_START + 10), RESET);
        // A stale fetch: the hunt has expired, so the next week's boundary is used.
        assert_eq!(weekly_ends(&world, RESET + 5), RESET + WEEK);
        assert_eq!(weekly_ends(&world, RESET), RESET + WEEK);
        // No timers at all: the next Monday.
        assert_eq!(
            weekly_ends(&WorldTimers::default(), WEEK_START + 12 * 3600),
            RESET
        );
    }

    #[test]
    fn ticks_everything_this_weeks_inventory_proves() {
        let weekly = WeeklyAccountState {
            archon_sortie_id: Some("6afa43fe561ba20390474f32".into()),
            entrati_vault_reset_unix: Some(RESET),
            entrati_vault_count: 5,
            deep_archimedea_score: 34,
            temporal_archimedea_score: 0,
            circuit: vec![
                track("EXC_NORMAL", RESET, 4, 10),
                track("EXC_HARD", RESET, 10, 10),
            ],
            nightwave_completed_weeklies: vec![
                "seasonweeklyshotgunoffense".into(),
                "SeasonWeeklyRelics".into(),
                "seasonweeklysomethingelse".into(),
            ],
            vendor_purchase_expiries: [
                (
                    "/Lotus/Types/Game/VendorManifests/Hubs/TeshinHardModeVendorManifest",
                    RESET,
                ),
                (
                    "/Lotus/Types/Game/VendorManifests/Hubs/EntratiLabVendorManifest",
                    RESET + 3600,
                ),
                (
                    "/Lotus/Types/Game/VendorManifests/Hubs/IronWakeDondaVendorManifest",
                    RESET + 86_400,
                ),
                (
                    "/Lotus/Types/Game/VendorManifests/Duviri/AcrithisVendorManifest",
                    RESET - 86_400,
                ),
            ]
            .map(|(path, at)| (path.to_owned(), at))
            .into(),
            periodic_completions: [
                ("KahlGarrisonWeekly".to_owned(), WEEK_START + 86_400),
                ("MarooTreasureHunt".to_owned(), WEEK_START + 2 * 86_400),
            ]
            .into(),
            descent_steel_expiry: Some(RESET),
            descent_normal_expiry: None,
            ..WeeklyAccountState::default()
        };
        let auto = weekly_auto(&weekly, &timers(), SYNCED, RESET);
        assert_eq!(auto.synced_unix, SYNCED);
        assert_eq!(
            done(&auto),
            [
                ("acrithis", 1),
                ("archon", 1),
                ("ayatan", 1),
                ("bird3", 1),
                ("deep-archimedea", 1),
                ("descendia-sp", 1),
                ("duviri-circuit", 1),
                ("iron-wake", 1),
                ("kahl", 1),
                // 5 pulses spent, 2 of them on Deep Archimedea: 3 Netracells.
                ("netracells", 3),
                ("teshin", 1),
            ]
        );
        assert_eq!(auto.notes["nightwave"], "2/7 acts");
        assert_eq!(auto.notes["duviri-circuit"], "Normal 4/10 · SP 10/10");
        assert_eq!(auto.notes["netracells"], "5/5 pulses");
    }

    #[test]
    fn search_pulses_are_shared_between_archimedea_and_netracells() {
        let pulses = |count: u32, deep: u32, temporal: u32| {
            let weekly = WeeklyAccountState {
                entrati_vault_reset_unix: Some(RESET),
                entrati_vault_count: count,
                deep_archimedea_score: deep,
                temporal_archimedea_score: temporal,
                ..WeeklyAccountState::default()
            };
            let auto = weekly_auto(&weekly, &timers(), SYNCED, RESET);
            (
                auto.done.get("deep-archimedea").copied(),
                auto.done.get("temporal-archimedea").copied(),
                auto.done.get("netracells").copied(),
            )
        };
        assert_eq!(pulses(2, 0, 0), (None, None, Some(2)));
        assert_eq!(pulses(4, 34, 37), (Some(1), Some(1), None));
        assert_eq!(pulses(5, 34, 37), (Some(1), Some(1), Some(1)));
        // A count past the cap never credits more Netracells than the pulses left.
        assert_eq!(pulses(9, 0, 0), (None, None, Some(5)));
        assert_eq!(pulses(0, 0, 0), (None, None, None));
    }

    #[test]
    fn last_weeks_evidence_never_ticks_this_week() {
        let weekly = WeeklyAccountState {
            // Last week's hunt, last week's Search Pulse period, last week's circuit and vendors.
            archon_sortie_id: Some("6af0000000000000000000aa".into()),
            entrati_vault_reset_unix: Some(WEEK_START),
            entrati_vault_count: 5,
            deep_archimedea_score: 34,
            temporal_archimedea_score: 37,
            circuit: vec![track("EXC_HARD", WEEK_START, 10, 10)],
            vendor_purchase_expiries: [(
                "/Lotus/Types/Game/VendorManifests/Hubs/TeshinHardModeVendorManifest".to_owned(),
                WEEK_START,
            )]
            .into(),
            periodic_completions: [("KahlGarrisonWeekly".to_owned(), WEEK_START - 1)].into(),
            descent_normal_expiry: Some(WEEK_START),
            descent_steel_expiry: Some(RESET + WEEK),
            ..WeeklyAccountState::default()
        };
        let auto = weekly_auto(&weekly, &timers(), SYNCED, RESET);
        assert!(auto.done.is_empty(), "{:?}", auto.done);
        assert!(auto.notes.is_empty(), "{:?}", auto.notes);
    }

    #[test]
    fn a_sync_from_before_the_week_began_proves_nothing() {
        let weekly = WeeklyAccountState {
            archon_sortie_id: Some("6afa43fe561ba20390474f32".into()),
            nightwave_completed_weeklies: vec!["seasonweeklyshotgunoffense".into()],
            ..WeeklyAccountState::default()
        };
        let stale = weekly_auto(&weekly, &timers(), (WEEK_START - 60) as u64, RESET);
        assert!(stale.done.is_empty() && stale.notes.is_empty());
        let fresh = weekly_auto(&weekly, &timers(), SYNCED, RESET);
        assert_eq!(done(&fresh), [("archon", 1)]);
        assert_eq!(fresh.notes["nightwave"], "1/7 acts");
    }

    #[test]
    fn partial_progress_is_a_note_not_a_tick() {
        let mut world = timers();
        world.nightwave_weeklies.truncate(2);
        let weekly = WeeklyAccountState {
            archon_missions: [("6afa43fe561ba20390474f32".to_owned(), 2)].into(),
            circuit: vec![
                track("EXC_NORMAL", RESET, 4, 10),
                track("EXC_HARD", RESET, 0, 10),
            ],
            nightwave_completed_weeklies: vec![
                "seasonweeklyshotgunoffense".into(),
                "seasonweeklyhardkillenemies".into(),
            ],
            ..WeeklyAccountState::default()
        };
        let auto = weekly_auto(&weekly, &world, SYNCED, RESET);
        assert_eq!(done(&auto), [("nightwave", 1)]);
        assert_eq!(auto.notes["archon"], "2/3 missions");
        assert_eq!(auto.notes["duviri-circuit"], "Normal 4/10");
        assert_eq!(auto.notes["nightwave"], "2/2 acts");
    }

    #[test]
    fn the_view_flattens_the_timers_and_carries_the_auto_ticks() {
        let view = WorldView {
            timers: timers(),
            weekly_auto: Some(WeeklyAutoProgress {
                synced_unix: SYNCED,
                done: [("archon".to_owned(), 1)].into(),
                notes: BTreeMap::new(),
            }),
        };
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["resets"][0]["name"], "Archon hunt");
        assert_eq!(json["archon_hunt_id"], "6afa43fe561ba20390474f32");
        assert_eq!(json["weekly_auto"]["done"]["archon"], 1);
    }

    #[test]
    fn normalizes_names() {
        assert_eq!(normalized("  Prisma   GORGON "), "prisma gorgon");
        assert_eq!(normalized("Baro Ki\u{2019}Teer"), "baro ki'teer");
    }
}
