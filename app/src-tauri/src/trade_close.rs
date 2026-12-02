//! Automatic warframe.market order closing when an in-game trade completes.
//!
//! Comparing two consecutive inventory snapshots lets us tell with high confidence when a
//! player-to-player trade just happened: Warframe decrements `TradesRemaining` by 1 on every
//! trade (and never on mission drops, foundry crafts, Baro visits, or mod dissolution). When
//! `TradesRemaining` drops between syncs, any visible WFM sell order whose held quantity dropped
//! (or buy order whose held quantity rose) is closed via `POST /v2/order/{id}/close` for the
//! traded quantity—recording the trade on warframe.market and automatically deleting the order
//! once its remaining quantity hits zero.
#![forbid(unsafe_code)]

use std::collections::HashMap;

use serde::Serialize;
use warframe_domain::Collection;
use warframe_market::{MarketItems, MarketOrder, OrderKind};

/// Inventory snapshot summary retained across consecutive syncs to detect completed trades.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TradeBaseline {
    pub trades_remaining: Option<u64>,
    pub by_path: HashMap<String, u32>,
    pub by_path_rank: HashMap<(String, u32), u32>,
}

impl TradeBaseline {
    pub fn capture(collection: &Collection, raw_inventory: Option<&[u8]>) -> Self {
        let mut by_path: HashMap<String, u32> = HashMap::new();
        let mut by_path_rank: HashMap<(String, u32), u32> = HashMap::new();
        for entry in collection.entries() {
            let path = entry.item.id.catalog_path();
            *by_path.entry(path.to_owned()).or_default() += entry.quantity;
            let rank = entry.rank.unwrap_or(0);
            *by_path_rank.entry((path.to_owned(), rank)).or_default() += entry.quantity;
        }
        let trades_remaining = raw_inventory.and_then(parse_trades_remaining);
        Self {
            trades_remaining,
            by_path,
            by_path_rank,
        }
    }

    pub fn held_for(&self, catalog_path: &str, rank: Option<u32>) -> u32 {
        match rank {
            Some(r) => self
                .by_path_rank
                .get(&(catalog_path.to_owned(), r))
                .copied()
                .unwrap_or(0),
            None => self.by_path.get(catalog_path).copied().unwrap_or(0),
        }
    }

    /// True strictly when `TradesRemaining` was known in both snapshots and went down.
    pub fn trade_occurred_since(&self, previous: &Self) -> bool {
        matches!(
            (previous.trades_remaining, self.trades_remaining),
            (Some(before), Some(after)) if after < before
        )
    }
}

/// One WFM order close to execute after a trade is detected.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlannedClosure {
    pub order_id: String,
    pub item_name: String,
    pub kind: ClosureKind,
    pub quantity: u32,
    pub platinum: u32,
    pub removes_order: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosureKind {
    Sold,
    Bought,
}

/// Extract `TradesRemaining` from Warframe's raw inventory JSON.
pub fn parse_trades_remaining(raw: &[u8]) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_slice(raw).ok()?;
    value.get("TradesRemaining")?.as_u64()
}

/// Decide which active warframe.market orders were fulfilled by the trade between `previous` and
/// `current`. Returns an empty list if no trade occurred (`TradesRemaining` did not decrease).
pub fn plan_order_closures(
    orders: &[MarketOrder],
    items: &MarketItems,
    previous: &TradeBaseline,
    current: &TradeBaseline,
) -> Vec<PlannedClosure> {
    if !current.trade_occurred_since(previous) {
        return Vec::new();
    }

    // Track remaining delta per (catalog_path, rank, is_sell) so multiple orders on the same item
    // never close more units than actually moved in the trade.
    let mut remaining_delta: HashMap<(String, Option<u32>, bool), u32> = HashMap::new();
    let mut planned = Vec::new();

    for order in orders {
        if !order.visible || order.quantity == 0 {
            continue;
        }
        let Some(path) = items.catalog_path(&order.item_id) else {
            continue;
        };
        if !items.comparable(&order.item_id) {
            continue;
        }

        let is_sell = order.kind == OrderKind::Sell;
        let key = (path.to_owned(), order.rank, is_sell);
        let available = *remaining_delta.entry(key.clone()).or_insert_with(|| {
            let before = previous.held_for(path, order.rank);
            let after = current.held_for(path, order.rank);
            match order.kind {
                OrderKind::Sell => before.saturating_sub(after),
                OrderKind::Buy => after.saturating_sub(before),
            }
        });

        if available == 0 {
            continue;
        }

        let close_qty = available.min(order.quantity);
        if close_qty == 0 {
            continue;
        }

        if let Some(rem) = remaining_delta.get_mut(&key) {
            *rem = rem.saturating_sub(close_qty);
        }

        let item_name = items
            .name(&order.item_id)
            .unwrap_or(&order.item_id)
            .to_owned();
        planned.push(PlannedClosure {
            order_id: order.id.clone(),
            item_name,
            kind: match order.kind {
                OrderKind::Sell => ClosureKind::Sold,
                OrderKind::Buy => ClosureKind::Bought,
            },
            quantity: close_qty,
            platinum: order.platinum,
            removes_order: close_qty >= order.quantity,
        });
    }

    planned
}

#[cfg(test)]
mod tests {
    use super::*;
    use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

    const BRATON_PATH: &str = "/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint";
    const BRATON_ID: &str = "54a73e65e779893a797fff33";
    const ARCANE_PATH: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/MeleeSpeedOnHit";
    const ARCANE_ID: &str = "551085e4e7798972c7353fb0";
    const SET_ID: &str = "54a73e65e779893a797ffef1";

    const ITEMS: &str = r#"{"apiVersion":"0.25.0","data":[
        {"id":"54a73e65e779893a797fff33",
         "gameRef":"/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint",
         "i18n":{"en":{"name":"Braton Prime Blueprint"}}},
        {"id":"551085e4e7798972c7353fb0",
         "gameRef":"/Lotus/Upgrades/CosmeticEnhancers/Offensive/MeleeSpeedOnHit",
         "maxRank":5,
         "i18n":{"en":{"name":"Arcane Strike"}}},
        {"id":"54a73e65e779893a797ffef1",
         "gameRef":"/Lotus/Weapons/Tenno/Rifle/BratonPrime",
         "i18n":{"en":{"name":"Braton Prime Set"}}}
    ],"error":null}"#;

    fn market_items() -> MarketItems {
        MarketItems::from_response(ITEMS.as_bytes()).unwrap()
    }

    fn baseline(entries: Vec<(&str, u32, Option<u32>)>, trades_remaining: u64) -> TradeBaseline {
        let items = entries
            .into_iter()
            .map(|(path, quantity, rank)| {
                let id = match rank {
                    Some(r) => ItemId::new(format!("{path}#{r}")).unwrap(),
                    None => ItemId::new(path).unwrap(),
                };
                let cat = CatalogItem::new(id, "Item", Category::PrimePart).unwrap();
                let entry = InventoryEntry::new(cat, quantity);
                match rank {
                    Some(r) => entry.with_rank(r, Some(5)),
                    None => entry,
                }
            })
            .collect();
        let mut collection = Collection::default();
        collection.replace(InventorySnapshot::coherent(items).unwrap());
        let raw = format!(r#"{{"TradesRemaining":{trades_remaining}}}"#);
        TradeBaseline::capture(&collection, Some(raw.as_bytes()))
    }

    fn order(
        id: &str,
        item_id: &str,
        kind: OrderKind,
        quantity: u32,
        rank: Option<u32>,
    ) -> MarketOrder {
        MarketOrder {
            id: id.to_owned(),
            item_id: item_id.to_owned(),
            kind,
            platinum: 50,
            quantity,
            per_trade: 1,
            rank,
            subtype: None,
            visible: true,
            updated_at: None,
        }
    }

    #[test]
    fn closes_sold_order_when_trades_remaining_drops() {
        let prev = baseline(vec![(BRATON_PATH, 2, None)], 20);
        let curr = baseline(vec![(BRATON_PATH, 1, None)], 19);
        let orders = vec![order("o1", BRATON_ID, OrderKind::Sell, 2, None)];

        let planned = plan_order_closures(&orders, &market_items(), &prev, &curr);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].order_id, "o1");
        assert_eq!(planned[0].kind, ClosureKind::Sold);
        assert_eq!(planned[0].quantity, 1);
        assert!(!planned[0].removes_order);
    }

    #[test]
    fn closes_bought_order_when_quantity_increases_during_trade() {
        let prev = baseline(vec![(BRATON_PATH, 0, None)], 20);
        let curr = baseline(vec![(BRATON_PATH, 1, None)], 19);
        let orders = vec![order("o2", BRATON_ID, OrderKind::Buy, 1, None)];

        let planned = plan_order_closures(&orders, &market_items(), &prev, &curr);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].order_id, "o2");
        assert_eq!(planned[0].kind, ClosureKind::Bought);
        assert_eq!(planned[0].quantity, 1);
        assert!(planned[0].removes_order);
    }

    #[test]
    fn ignores_inventory_changes_when_no_trade_occurred() {
        let prev = baseline(vec![(BRATON_PATH, 2, None)], 20);
        let curr = baseline(vec![(BRATON_PATH, 1, None)], 20);
        let orders = vec![order("o1", BRATON_ID, OrderKind::Sell, 2, None)];

        assert!(plan_order_closures(&orders, &market_items(), &prev, &curr).is_empty());

        // Daily reset raises TradesRemaining: not a trade.
        let reset = baseline(vec![(BRATON_PATH, 1, None)], 30);
        assert!(plan_order_closures(&orders, &market_items(), &prev, &reset).is_empty());
    }

    #[test]
    fn distinguishes_ranked_arcane_orders_from_unranked_stack() {
        let prev = baseline(vec![(ARCANE_PATH, 3, None), (ARCANE_PATH, 2, Some(5))], 15);
        let curr = baseline(vec![(ARCANE_PATH, 3, None), (ARCANE_PATH, 1, Some(5))], 14);
        let orders = vec![
            order("r0", ARCANE_ID, OrderKind::Sell, 3, Some(0)),
            order("r5", ARCANE_ID, OrderKind::Sell, 1, Some(5)),
        ];

        let planned = plan_order_closures(&orders, &market_items(), &prev, &curr);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].order_id, "r5");
        assert_eq!(planned[0].quantity, 1);
        assert!(planned[0].removes_order);
    }

    #[test]
    fn skips_hidden_and_uncomparable_set_orders() {
        let prev = baseline(vec![(BRATON_PATH, 2, None)], 10);
        let curr = baseline(vec![(BRATON_PATH, 1, None)], 9);
        let mut hidden = order("o-hidden", BRATON_ID, OrderKind::Sell, 1, None);
        hidden.visible = false;
        let set_ord = order("o-set", SET_ID, OrderKind::Sell, 1, None);

        let planned = plan_order_closures(&[hidden, set_ord], &market_items(), &prev, &curr);
        assert!(planned.is_empty());
    }
}
