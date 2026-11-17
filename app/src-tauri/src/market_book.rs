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
