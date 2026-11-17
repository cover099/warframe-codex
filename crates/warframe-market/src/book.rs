//! What an item is trading at right now: the cheapest sellers and best buyers who are online.
//!
//! One request to the `/top` endpoint, which returns at most five of each side from players
//! online or in game. Public, so no credential is sent.

use serde::{Deserialize, Serialize};

use crate::{API_V2, MarketError, MarketRequest, MarketTransport, Method, SellerStatus};

const MAX_BOOK_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
struct Envelope {
    data: Sides,
}

#[derive(Deserialize)]
struct Sides {
    #[serde(default)]
    sell: Vec<RawOrder>,
    #[serde(default)]
    buy: Vec<RawOrder>,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawOrder {
    id: String,
    platinum: u32,
    #[serde(default = "one")]
    quantity: u32,
    #[serde(default = "one")]
    per_trade: u32,
    #[serde(default)]
    rank: Option<u32>,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default = "yes")]
    visible: bool,
    user: RawUser,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUser {
    #[serde(default)]
    ingame_name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    reputation: i64,
}

/// One order on the book.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BookOrder {
    pub id: String,
    /// What one unit costs. Equal to `platinum` unless the order trades in batches.
    pub unit_price: u32,
    /// The order's own price, for `per_trade` units.
    pub platinum: u32,
    pub per_trade: u32,
    pub quantity: u32,
    pub rank: Option<u32>,
    pub user: String,
    pub status: SellerStatus,
    pub reputation: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrderBook {
    /// Cheapest first.
    pub sell: Vec<BookOrder>,
    /// Highest first.
    pub buy: Vec<BookOrder>,
}

impl OrderBook {
    /// Read a `/top` response, keeping only orders for exactly this rank and subtype. The server
    /// is asked for both too, but it ignores a parameter it does not recognise, and a maxed mod's
    /// price must never be the unranked one served under its name.
    pub fn from_response(
        body: &[u8],
        rank: Option<u32>,
        subtype: Option<&str>,
    ) -> Result<Self, MarketError> {
        let envelope =
            serde_json::from_slice::<Envelope>(body).map_err(|_| MarketError::Malformed)?;
        let keep = |orders: Vec<RawOrder>| -> Vec<BookOrder> {
            orders
                .into_iter()
                .filter(|order| order.visible)
                .filter(|order| rank.is_none_or(|wanted| order.rank == Some(wanted)))
                .filter(|order| {
                    subtype.is_none_or(|wanted| order.subtype.as_deref() == Some(wanted))
                })
                .map(|order| {
                    let per_trade = order.per_trade.max(1);
                    BookOrder {
                        id: order.id,
                        // Rounded to nearest and floored at 1p, as the collection prices are.
                        unit_price: ((order.platinum + per_trade / 2) / per_trade).max(1),
                        platinum: order.platinum,
                        per_trade,
                        quantity: order.quantity,
                        rank: order.rank,
                        user: order.user.ingame_name,
                        status: match order.user.status.as_str() {
                            "ingame" => SellerStatus::Ingame,
                            "online" => SellerStatus::Online,
                            _ => SellerStatus::Offline,
                        },
                        reputation: order.user.reputation,
                    }
                })
                .collect()
        };
        let mut sell = keep(envelope.data.sell);
        let mut buy = keep(envelope.data.buy);
        sell.sort_by_key(|order| order.unit_price);
        buy.sort_by_key(|order| std::cmp::Reverse(order.unit_price));
        Ok(Self { sell, buy })
    }

    /// The book for one market item, at one rank and subtype when the item has them.
    pub fn fetch(
        transport: &dyn MarketTransport,
        item_id: &str,
        rank: Option<u32>,
        subtype: Option<&str>,
    ) -> Result<Self, MarketError> {
        // Both go into the URL, so both are held to the alphabet the market itself uses for them.
        let safe = |value: &str| {
            !value.is_empty()
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        };
        if !safe(item_id) || subtype.is_some_and(|subtype| !safe(subtype)) {
            return Err(MarketError::Rejected);
        }
        let mut query = Vec::new();
        if let Some(rank) = rank {
            query.push(format!("rank={rank}"));
        }
        if let Some(subtype) = subtype {
            query.push(format!("subtype={subtype}"));
        }
        let url = if query.is_empty() {
            format!("{API_V2}/orders/item/{item_id}/top")
        } else {
            format!("{API_V2}/orders/item/{item_id}/top?{}", query.join("&"))
        };
        let response = transport.send(MarketRequest {
            method: Method::Get,
            url,
            token: None,
            body: None,
        })?;
        match response.status {
            200..=299 if response.body.len() <= MAX_BOOK_BYTES => {
                Self::from_response(&response.body, rank, subtype)
            }
            200..=299 => Err(MarketError::Malformed),
            429 => Err(MarketError::RateLimited),
            _ => Err(MarketError::Unreachable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(
        id: &str,
        platinum: u32,
        rank: u32,
        status: &str,
        per_trade: u32,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id, "platinum": platinum, "quantity": 3, "perTrade": per_trade, "rank": rank,
            "visible": true, "user": {"ingameName": id, "status": status, "reputation": 4}
        })
    }

    #[test]
    fn keeps_only_the_asked_rank_and_sorts_each_side() {
        let body = serde_json::json!({"data": {
            "sell": [order("a", 40, 10, "ingame", 1), order("b", 32, 10, "online", 1), order("c", 5, 0, "ingame", 1)],
            "buy": [order("d", 17, 10, "ingame", 1), order("e", 25, 10, "online", 1)]
        }});
        let book =
            OrderBook::from_response(&serde_json::to_vec(&body).unwrap(), Some(10), None).unwrap();
        let ids = |orders: &[BookOrder]| orders.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&book.sell), ["b", "a"]);
        assert_eq!(ids(&book.buy), ["e", "d"]);
        assert_eq!(book.sell[1].status, SellerStatus::Ingame);
    }

    #[test]
    fn prices_batches_per_unit() {
        let body =
            serde_json::json!({"data": {"sell": [order("a", 12, 0, "ingame", 5)], "buy": []}});
        let book =
            OrderBook::from_response(&serde_json::to_vec(&body).unwrap(), None, None).unwrap();
        assert_eq!(book.sell[0].unit_price, 2);
        assert_eq!(book.sell[0].platinum, 12);
    }
}
