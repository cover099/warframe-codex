//! The live order book shown beside the sell form: who is selling and buying an item right now.

use std::sync::Arc;

use tauri::State;

use crate::{SharedRuntime, market_account};

/// Which item to read the book for: a collection row about to be listed, or an existing order.
#[derive(serde::Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum BookTarget {
    /// Resolved exactly as listing it would be, so the book is for the rank and refinement held.
    Row { collection_id: String },
    Order {
        item_id: String,
        rank: Option<u32>,
        subtype: Option<String>,
    },
}

#[tauri::command]
pub async fn get_order_book(
    target: BookTarget,
    state: State<'_, SharedRuntime>,
) -> Result<warframe_market::OrderBook, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let failure = |error| market_account::failure_message(error).to_owned();
        let (pacer, target) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            let target = match target {
                BookTarget::Order {
                    item_id,
                    rank,
                    subtype,
                } => (item_id, rank, subtype),
                BookTarget::Row { collection_id } => {
                    let items = runtime
                        .market
                        .cached_items()
                        .ok_or_else(|| failure(warframe_market::MarketError::Unreachable))?;
                    let collection = runtime
                        .core
                        .collection_for_reconciliation()
                        .map_err(|error| error.to_string())?;
                    let listing =
                        market_account::authorize_sell(&items, &collection, &collection_id)
                            .map_err(str::to_owned)?;
                    (
                        listing.item_id.to_owned(),
                        listing.rank,
                        listing.subtype.map(str::to_owned),
                    )
                }
            };
            (runtime.live_prices.pacer(), target)
        };
        let (item_id, rank, subtype) = target;
        let transport = warframe_market::MarketHttp::new(pacer).map_err(failure)?;
        warframe_market::OrderBook::fetch(&transport, &item_id, rank, subtype.as_deref())
            .map_err(failure)
    })
    .await
    .map_err(|_| "order book task failed".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::BookTarget;

    /// The shapes `getOrderBook` in backend.ts sends.
    #[test]
    fn reads_the_frontend_targets() {
        let row: BookTarget =
            serde_json::from_str(r#"{"kind":"row","collectionId":"/Lotus/X"}"#).unwrap();
        assert!(matches!(row, BookTarget::Row { collection_id } if collection_id == "/Lotus/X"));
        let order: BookTarget =
            serde_json::from_str(r#"{"kind":"order","itemId":"54a7","rank":10,"subtype":null}"#)
                .unwrap();
        assert!(matches!(
            order,
            BookTarget::Order { item_id, rank: Some(10), subtype: None } if item_id == "54a7"
        ));
    }
}

/// One player selling a part right now.
#[derive(serde::Serialize)]
pub struct PartSeller {
    user: String,
    /// Per unit.
    platinum: u32,
    quantity: u32,
    status: warframe_market::SellerStatus,
    reputation: i64,
}

#[derive(serde::Serialize)]
pub struct PartSellers {
    /// The market's name for it, which is what a whisper asks for.
    market_name: String,
    /// Cheapest first, players in game ahead of those only online.
    sellers: Vec<PartSeller>,
}

/// Who is selling a foundry part on warframe.market right now. `None` when the market does not
/// list it. A frame part is listed under its blueprint, so `…Component` falls back to
/// `…Blueprint`.
#[tauri::command]
pub async fn get_part_sellers(
    part_path: String,
    state: State<'_, SharedRuntime>,
) -> Result<Option<PartSellers>, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let failure = |error| market_account::failure_message(error).to_owned();
        let (pacer, cached) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (runtime.live_prices.pacer(), runtime.market.cached_items())
        };
        let transport = warframe_market::MarketHttp::new(pacer).map_err(failure)?;
        let items = match cached {
            Some(items) => items,
            None => {
                let items =
                    Arc::new(warframe_market::MarketItems::fetch(&transport).map_err(failure)?);
                if let Ok(mut runtime) = shared.lock() {
                    runtime.market.set_items(Arc::clone(&items));
                }
                items
            }
        };
        let sibling = part_path
            .strip_suffix("Component")
            .map(|stem| format!("{stem}Blueprint"));
        let Some(listing) = items.listing_for(&part_path, false).or_else(|| {
            sibling
                .as_deref()
                .and_then(|path| items.listing_for(path, false))
        }) else {
            return Ok(None);
        };
        let market_name = items.name(listing.item_id).unwrap_or(&part_path).to_owned();
        let book = warframe_market::OrderBook::fetch(
            &transport,
            listing.item_id,
            listing.rank,
            listing.subtype,
        )
        .map_err(failure)?;
        let mut sellers: Vec<PartSeller> = book
            .sell
            .into_iter()
            .map(|order| PartSeller {
                user: order.user,
                platinum: order.unit_price,
                quantity: order.quantity,
                status: order.status,
                reputation: order.reputation,
            })
            .collect();
        sellers.sort_by_key(|seller| {
            (
                seller.status != warframe_market::SellerStatus::Ingame,
                seller.platinum,
            )
        });
        Ok(Some(PartSellers {
            market_name,
            sellers,
        }))
    })
    .await
    .map_err(|_| "seller lookup failed".to_owned())?
}
