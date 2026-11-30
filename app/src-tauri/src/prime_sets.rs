//! Prime set builder: which Prime sets the parts held already complete, which are one part away,
//! and what each is worth as a set against the sum of its parts.

use std::{collections::BTreeMap, sync::Arc};

use serde::Serialize;
use tauri::State;
use warframe_acquisition::{ComponentRole, FoundryHoldings, FoundryItem, Holdings};

use crate::SharedRuntime;

/// One tradable slot of a set: a blueprint or a part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PrimeSetPart {
    /// "Blueprint", "Chassis", "Blade".
    pub name: String,
    /// What warframe.market calls it: "Wisp Prime Chassis Blueprint", "Braton Prime Barrel".
    pub market_name: String,
    /// Copies one set takes.
    pub needed: u32,
    /// Tradable copies held.
    pub held: u32,
    /// Copies short of one set.
    pub missing: u32,
    /// What one copy sells for.
    pub platinum: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SetStatus {
    /// At least one full set is held and can be traded now.
    Complete,
    /// Exactly one part short of a full set.
    OnePartAway,
    /// Some parts held, more than one missing.
    Partial,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PrimeSetEntry {
    pub path: String,
    pub name: String,
    /// "Wisp Prime Set".
    pub market_set_name: String,
    pub image_name: Option<String>,
    /// warframe, primary, secondary, melee, companion or archwing.
    pub tab: String,
    pub owned: bool,
    pub mastered: bool,
    pub vaulted: bool,
    pub status: SetStatus,
    /// Full sets that can be traded right now.
    pub complete_sets: u32,
    /// Parts short of one set; 0 when a set is complete.
    pub missing_parts: u32,
    /// Tradable parts held across every slot.
    pub held_parts: u32,
    /// What the whole set sells for.
    pub set_platinum: Option<u32>,
    /// One set's parts sold separately; unpriced parts count as 0.
    pub parts_platinum: u32,
    /// Whether every slot has a price, so `parts_platinum` is the full sum.
    pub parts_priced: bool,
    /// The set price minus its parts: positive when selling as a set earns more.
    pub set_bonus: Option<i32>,
    /// Platinum to buy what is missing for one set. `None` for a complete set, or when a missing
    /// part has no price.
    pub missing_cost: Option<u32>,
    pub parts: Vec<PrimeSetPart>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PrimeSetsSummary {
    /// Every full set held, counting duplicates.
    pub complete_sets: u32,
    /// What every full set held sells for.
    pub complete_platinum: u32,
    /// Full sets of items already mastered: safe to sell without losing mastery.
    pub mastered_complete_sets: u32,
    pub mastered_complete_platinum: u32,
    /// Sets exactly one part away.
    pub one_part_away: u32,
}

#[derive(Serialize)]
pub struct PrimeSetsView {
    /// False before the item catalogue has been downloaded.
    catalog_ready: bool,
    /// False before an inventory has been read: nothing can be held.
    holdings_known: bool,
    /// False before the daily prices have loaded.
    prices_ready: bool,
    summary: PrimeSetsSummary,
    sets: Vec<PrimeSetEntry>,
}

/// A slot as read from the catalogue, before pricing.
#[derive(Clone, Debug)]
pub struct SlotInput {
    pub name: String,
    pub market_name: String,
    pub needed: u32,
    pub held: u32,
}

/// An item's identity and flags, before its slots are priced.
#[derive(Clone, Debug, Default)]
pub struct ItemInput {
    pub path: String,
    pub name: String,
    pub image_name: Option<String>,
    pub tab: String,
    pub owned: bool,
    pub mastered: bool,
    pub vaulted: bool,
}

/// Tradable copies of a component. A frame or archwing part (`…Component`) counts only its
/// blueprint: a built Chassis cannot be traded. Weapon parts trade built, so they count as held.
fn tradable_held(
    path: &str,
    role: ComponentRole,
    held: u32,
    quantity: &dyn Fn(&str) -> u32,
) -> u32 {
    match (role, path.strip_suffix("Component")) {
        (ComponentRole::Part, Some(stem)) => quantity(&format!("{stem}Blueprint")),
        _ => held,
    }
}

/// The market name for a component the catalogue gives none for.
fn fallback_market_name(item: &str, component: &str, path: &str, role: ComponentRole) -> String {
    match role {
        ComponentRole::Blueprint => format!("{item} Blueprint"),
        _ if path.ends_with("Component") => format!("{item} {component} Blueprint"),
        _ => format!("{item} {component}"),
    }
}

/// Price a set and decide where it stands. `None` when it has no tradable slot or nothing is held.
pub fn build_set(
    item: ItemInput,
    slots: Vec<SlotInput>,
    price: &dyn Fn(&str) -> Option<u32>,
) -> Option<PrimeSetEntry> {
    let slots: Vec<SlotInput> = slots.into_iter().filter(|slot| slot.needed > 0).collect();
    if slots.is_empty() {
        return None;
    }
    let held_parts: u32 = slots.iter().map(|slot| slot.held).sum();
    if held_parts == 0 {
        return None;
    }
    let parts: Vec<PrimeSetPart> = slots
        .into_iter()
        .map(|slot| PrimeSetPart {
            platinum: price(&slot.market_name),
            missing: slot.needed.saturating_sub(slot.held),
            name: slot.name,
            market_name: slot.market_name,
            needed: slot.needed,
            held: slot.held,
        })
        .collect();
    let complete_sets = parts
        .iter()
        .map(|part| part.held / part.needed)
        .min()
        .unwrap_or(0);
    let missing_parts: u32 = parts.iter().map(|part| part.missing).sum();
    let market_set_name = format!("{} Set", item.name);
    let set_platinum = price(&market_set_name);
    let parts_platinum: u32 = parts
        .iter()
        .map(|part| part.platinum.unwrap_or(0) * part.needed)
        .sum();
    let parts_priced = parts.iter().all(|part| part.platinum.is_some());
    let set_bonus = set_platinum.map(|set| set as i32 - parts_platinum as i32);
    let missing_cost = (complete_sets == 0)
        .then(|| {
            parts
                .iter()
                .filter(|part| part.missing > 0)
                .map(|part| Some(part.platinum? * part.missing))
                .sum::<Option<u32>>()
        })
        .flatten();
    let status = if complete_sets >= 1 {
        SetStatus::Complete
    } else if missing_parts == 1 {
        SetStatus::OnePartAway
    } else {
        SetStatus::Partial
    };
    Some(PrimeSetEntry {
        path: item.path,
        name: item.name,
        market_set_name,
        image_name: item.image_name,
        tab: item.tab,
        owned: item.owned,
        mastered: item.mastered,
        vaulted: item.vaulted,
        status,
        complete_sets,
        missing_parts,
        held_parts,
        set_platinum,
        parts_platinum,
        parts_priced,
        set_bonus,
        missing_cost,
        parts,
    })
}

/// Complete sets first, then one part away, then partial; dearest set first within each, and the
/// partial ones nearest to done first.
pub fn sort_sets(sets: &mut [PrimeSetEntry]) {
    sets.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| {
                if a.status == SetStatus::Partial {
                    a.missing_parts.cmp(&b.missing_parts)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| b.set_platinum.cmp(&a.set_platinum))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// What one complete set sells for: the set price, else its parts when every one is priced.
pub fn sale_value(entry: &PrimeSetEntry) -> Option<u32> {
    entry
        .set_platinum
        .or_else(|| entry.parts_priced.then_some(entry.parts_platinum))
}

pub fn summarize(sets: &[PrimeSetEntry]) -> PrimeSetsSummary {
    let mut summary = PrimeSetsSummary::default();
    for set in sets {
        match set.status {
            SetStatus::Complete => {
                let value = sale_value(set).unwrap_or(0) * set.complete_sets;
                summary.complete_sets += set.complete_sets;
                summary.complete_platinum += value;
                if set.mastered {
                    summary.mastered_complete_sets += set.complete_sets;
                    summary.mastered_complete_platinum += value;
                }
            }
            SetStatus::OnePartAway => summary.one_part_away += 1,
            SetStatus::Partial => {}
        }
    }
    summary
}

/// The tradable slots of one catalogue item, merged by path, with market names.
fn slots_of(
    item: &FoundryItem,
    market_names: &BTreeMap<String, Option<String>>,
    quantity: &dyn Fn(&str) -> u32,
) -> Vec<SlotInput> {
    let mut slots: Vec<(String, SlotInput)> = Vec::new();
    for component in item.components.iter().filter(|component| {
        component.tradable
            && matches!(
                component.role,
                ComponentRole::Blueprint | ComponentRole::Part
            )
    }) {
        if let Some((_, slot)) = slots.iter_mut().find(|(path, _)| *path == component.path) {
            slot.needed += component.needed;
            continue;
        }
        let market_name = market_names
            .get(&component.path)
            .cloned()
            .flatten()
            .unwrap_or_else(|| {
                fallback_market_name(&item.name, &component.name, &component.path, component.role)
            });
        slots.push((
            component.path.clone(),
            SlotInput {
                name: component.name.clone(),
                market_name,
                needed: component.needed,
                held: tradable_held(&component.path, component.role, component.held, quantity),
            },
        ));
    }
    slots.into_iter().map(|(_, slot)| slot).collect()
}

/// The collection plus each item's affinity, so a maxed rank counts as mastered.
struct WithXp {
    holdings: Holdings,
    xp: BTreeMap<String, u64>,
}

impl FoundryHoldings for WithXp {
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

#[tauri::command]
pub async fn get_prime_sets(state: State<'_, SharedRuntime>) -> Result<PrimeSetsView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let unavailable = || "application state is unavailable".to_owned();
        let (app_data, prices, collection) = {
            let runtime = shared.lock().map_err(|_| unavailable())?;
            (
                runtime.app_data.clone(),
                runtime.core.collection_prices(),
                runtime
                    .core
                    .collection_for_reconciliation()
                    .map_err(|error| error.to_string())?,
            )
        };
        let Some(catalog) = crate::foundry::catalog(&app_data) else {
            return Ok(PrimeSetsView {
                catalog_ready: false,
                holdings_known: false,
                prices_ready: prices.is_some(),
                summary: PrimeSetsSummary::default(),
                sets: Vec::new(),
            });
        };
        let holdings_known = collection.entries().next().is_some();
        let with_xp = WithXp {
            holdings: Holdings::from_entries(collection.entries()),
            xp: crate::mastery_progress::saved_xp(&app_data),
        };
        let price = |name: &str| prices.as_ref().and_then(|prices| prices.price_for(name));
        let quantity = |path: &str| with_xp.holdings.quantity(path);
        let mut sets: Vec<PrimeSetEntry> = catalog
            .status(&with_xp, None)
            .into_iter()
            .filter(|item| item.prime)
            .filter_map(|item| {
                let market_names: BTreeMap<String, Option<String>> = catalog
                    .sources(&item.path)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|source| (source.path, source.market_name))
                    .collect();
                let slots = slots_of(&item, &market_names, &quantity);
                build_set(
                    ItemInput {
                        path: item.path,
                        name: item.name,
                        image_name: item.image_name,
                        tab: item.tab,
                        owned: item.owned,
                        mastered: item.mastered,
                        vaulted: item.vaulted,
                    },
                    slots,
                    &price,
                )
            })
            .collect();
        sort_sets(&mut sets);
        Ok(PrimeSetsView {
            catalog_ready: true,
            holdings_known,
            prices_ready: prices.is_some(),
            summary: summarize(&sets),
            sets,
        })
    })
    .await
    .map_err(|_| "prime sets task failed".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(name: &str, market: &str, needed: u32, held: u32) -> SlotInput {
        SlotInput {
            name: name.to_owned(),
            market_name: market.to_owned(),
            needed,
            held,
        }
    }

    fn item(name: &str, mastered: bool) -> ItemInput {
        ItemInput {
            path: format!("/Lotus/{}", name.replace(' ', "")),
            name: name.to_owned(),
            tab: "melee".to_owned(),
            mastered,
            ..ItemInput::default()
        }
    }

    fn prices(table: &'static [(&'static str, u32)]) -> impl Fn(&str) -> Option<u32> {
        move |name: &str| {
            table
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, price)| *price)
        }
    }

    fn kamas(blades: u32, handles: u32, blueprints: u32) -> Vec<SlotInput> {
        vec![
            slot("Blueprint", "Dual Kamas Prime Blueprint", 1, blueprints),
            slot("Blade", "Dual Kamas Prime Blade", 2, blades),
            slot("Handle", "Dual Kamas Prime Handle", 2, handles),
        ]
    }

    const KAMAS_PRICES: &[(&str, u32)] = &[
        ("Dual Kamas Prime Set", 40),
        ("Dual Kamas Prime Blueprint", 6),
        ("Dual Kamas Prime Blade", 5),
        ("Dual Kamas Prime Handle", 4),
    ];

    #[test]
    fn complete_sets_divide_by_copies_a_set_takes() {
        let price = prices(KAMAS_PRICES);
        // Five blades make two sets of two; four handles make two; three blueprints make three.
        let set = build_set(item("Dual Kamas Prime", false), kamas(5, 4, 3), &price).unwrap();
        assert_eq!(set.complete_sets, 2);
        assert_eq!(set.status, SetStatus::Complete);
        assert_eq!(set.missing_parts, 0);
        assert_eq!(set.missing_cost, None);
        assert_eq!(set.held_parts, 12);

        // One blade short of a pair is no set at all.
        let set = build_set(item("Dual Kamas Prime", false), kamas(1, 2, 1), &price).unwrap();
        assert_eq!(set.complete_sets, 0);
        assert_eq!(set.status, SetStatus::OnePartAway);
    }

    #[test]
    fn one_part_away_prices_the_flip() {
        let price = prices(KAMAS_PRICES);
        let set = build_set(item("Dual Kamas Prime", false), kamas(1, 2, 1), &price).unwrap();
        assert_eq!(set.missing_parts, 1);
        assert_eq!(set.missing_cost, Some(5));
        let blade = set.parts.iter().find(|part| part.name == "Blade").unwrap();
        assert_eq!((blade.held, blade.missing), (1, 1));

        // Two parts short is partial, and the cost covers both copies.
        let set = build_set(item("Dual Kamas Prime", false), kamas(0, 2, 1), &price).unwrap();
        assert_eq!(set.status, SetStatus::Partial);
        assert_eq!(set.missing_parts, 2);
        assert_eq!(set.missing_cost, Some(10));
    }

    #[test]
    fn missing_cost_is_unknown_when_a_missing_part_has_no_price() {
        let price = prices(&[("Dual Kamas Prime Set", 40)]);
        let set = build_set(item("Dual Kamas Prime", false), kamas(1, 2, 1), &price).unwrap();
        assert_eq!(set.missing_cost, None);
        assert!(!set.parts_priced);
    }

    #[test]
    fn set_bonus_is_set_price_less_its_parts() {
        let price = prices(KAMAS_PRICES);
        let set = build_set(item("Dual Kamas Prime", false), kamas(2, 2, 1), &price).unwrap();
        // 6 + 2×5 + 2×4 = 24 for the parts against 40 for the set.
        assert_eq!(set.parts_platinum, 24);
        assert_eq!(set.set_platinum, Some(40));
        assert_eq!(set.set_bonus, Some(16));
        assert!(set.parts_priced);

        let cheap = prices(&[
            ("Dual Kamas Prime Set", 20),
            ("Dual Kamas Prime Blueprint", 6),
            ("Dual Kamas Prime Blade", 5),
            ("Dual Kamas Prime Handle", 4),
        ]);
        let set = build_set(item("Dual Kamas Prime", false), kamas(2, 2, 1), &cheap).unwrap();
        assert_eq!(set.set_bonus, Some(-4));

        let unpriced = prices(&[]);
        let set = build_set(item("Dual Kamas Prime", false), kamas(2, 2, 1), &unpriced).unwrap();
        assert_eq!(set.set_bonus, None);
        assert_eq!(set.parts_platinum, 0);
    }

    #[test]
    fn nothing_held_or_nothing_tradable_is_no_set() {
        let price = prices(KAMAS_PRICES);
        assert!(build_set(item("Dual Kamas Prime", false), kamas(0, 0, 0), &price).is_none());
        assert!(build_set(item("Dual Kamas Prime", false), Vec::new(), &price).is_none());
    }

    #[test]
    fn complete_first_then_one_away_then_partial_dearest_first() {
        let price = prices(&[
            ("A Prime Set", 10),
            ("B Prime Set", 50),
            ("C Prime Set", 90),
        ]);
        let two = |held_a: u32, held_b: u32| {
            vec![
                slot("Blueprint", "x", 1, held_a),
                slot("Barrel", "y", 1, held_b),
            ]
        };
        let three = vec![
            slot("Blueprint", "x", 1, 1),
            slot("Barrel", "y", 1, 0),
            slot("Stock", "z", 1, 0),
        ];
        let mut sets = vec![
            build_set(item("C Prime", false), three, &price).unwrap(),
            build_set(item("B Prime", false), two(1, 0), &price).unwrap(),
            build_set(item("A Prime", false), two(1, 1), &price).unwrap(),
            build_set(item("C Prime", false), two(1, 1), &price).unwrap(),
        ];
        sort_sets(&mut sets);
        let order: Vec<(&str, SetStatus)> = sets
            .iter()
            .map(|set| (set.name.as_str(), set.status))
            .collect();
        assert_eq!(
            order,
            vec![
                ("C Prime", SetStatus::Complete),
                ("A Prime", SetStatus::Complete),
                ("B Prime", SetStatus::OnePartAway),
                ("C Prime", SetStatus::Partial),
            ]
        );
    }

    #[test]
    fn summary_separates_mastered_sets_from_ones_still_needed() {
        let price = prices(KAMAS_PRICES);
        let sets = vec![
            build_set(item("Dual Kamas Prime", true), kamas(4, 4, 2), &price).unwrap(),
            build_set(item("Dual Kamas Prime", false), kamas(2, 2, 1), &price).unwrap(),
            build_set(item("Dual Kamas Prime", true), kamas(1, 2, 1), &price).unwrap(),
        ];
        let summary = summarize(&sets);
        assert_eq!(summary.complete_sets, 3);
        assert_eq!(summary.complete_platinum, 120);
        assert_eq!(summary.mastered_complete_sets, 2);
        assert_eq!(summary.mastered_complete_platinum, 80);
        assert_eq!(summary.one_part_away, 1);
    }

    #[test]
    fn sale_value_falls_back_to_fully_priced_parts() {
        let price = prices(&[
            ("Dual Kamas Prime Blueprint", 6),
            ("Dual Kamas Prime Blade", 5),
            ("Dual Kamas Prime Handle", 4),
        ]);
        let set = build_set(item("Dual Kamas Prime", false), kamas(2, 2, 1), &price).unwrap();
        assert_eq!(sale_value(&set), Some(24));
        let set = build_set(
            item("Dual Kamas Prime", false),
            kamas(2, 2, 1),
            &prices(&[]),
        )
        .unwrap();
        assert_eq!(sale_value(&set), None);
    }

    #[test]
    fn frame_parts_count_only_their_tradable_blueprint() {
        let quantity = |path: &str| match path {
            "/Lotus/WispPrimeChassisBlueprint" => 1,
            _ => 0,
        };
        // Two built chassis and one blueprint: only the blueprint trades.
        assert_eq!(
            tradable_held(
                "/Lotus/WispPrimeChassisComponent",
                ComponentRole::Part,
                3,
                &quantity
            ),
            1
        );
        // A weapon part trades built.
        assert_eq!(
            tradable_held(
                "/Lotus/BratonPrimeBarrel",
                ComponentRole::Part,
                2,
                &quantity
            ),
            2
        );
        assert_eq!(
            tradable_held(
                "/Lotus/WispPrimeBlueprint",
                ComponentRole::Blueprint,
                1,
                &quantity
            ),
            1
        );
    }

    #[test]
    fn fallback_market_names_follow_market_conventions() {
        assert_eq!(
            fallback_market_name(
                "Wisp Prime",
                "Chassis",
                "/Lotus/WispPrimeChassisComponent",
                ComponentRole::Part
            ),
            "Wisp Prime Chassis Blueprint"
        );
        assert_eq!(
            fallback_market_name(
                "Braton Prime",
                "Barrel",
                "/Lotus/BratonPrimeBarrel",
                ComponentRole::Part
            ),
            "Braton Prime Barrel"
        );
        assert_eq!(
            fallback_market_name(
                "Wisp Prime",
                "Blueprint",
                "/Lotus/WispPrimeBlueprint",
                ComponentRole::Blueprint
            ),
            "Wisp Prime Blueprint"
        );
    }
}
