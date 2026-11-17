//! Riven listings: what the cheapest rivens for a weapon are selling for right now.
//!
//! warframe.market keeps rivens apart from ordinary orders, as auctions. The weapon list and
//! the stat names are on v2; the auction search is still only on v1. All of it is public, so
//! nothing here sends a credential.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{API_V1, API_V2, MarketError, MarketRequest, MarketTransport, Method};

const MAX_REFERENCE_BYTES: usize = 2 * 1024 * 1024;
const MAX_AUCTIONS_BYTES: usize = 2 * 1024 * 1024;

fn get(transport: &dyn MarketTransport, url: String, cap: usize) -> Result<Vec<u8>, MarketError> {
    let response = transport.send(MarketRequest {
        method: Method::Get,
        url,
        token: None,
        body: None,
    })?;
    match response.status {
        200..=299 if response.body.len() <= cap => Ok(response.body),
        200..=299 => Err(MarketError::Malformed),
        429 => Err(MarketError::RateLimited),
        _ => Err(MarketError::Unreachable),
    }
}

#[derive(Deserialize)]
struct Names {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WeaponRecord {
    slug: String,
    game_ref: Option<String>,
    i18n: BTreeMap<String, Names>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttributeRecord {
    slug: String,
    game_ref: Option<String>,
    i18n: BTreeMap<String, Names>,
}

#[derive(Deserialize)]
struct DataEnvelope<T> {
    data: Vec<T>,
}

/// The market's riven weapon list and stat names: how to ask about a weapon, and how to read the
/// answer. Changes only when the game adds weapons, so one fetch serves a session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RivenReference {
    /// Game path → market slug.
    slugs: BTreeMap<String, String>,
    /// Market slug → English name.
    weapon_names: BTreeMap<String, String>,
    /// Stat slug → English name.
    attributes: BTreeMap<String, String>,
    /// The game's stat tag → stat slug.
    #[serde(default)]
    attribute_slugs: BTreeMap<String, String>,
}

impl RivenReference {
    pub fn from_responses(weapons: &[u8], attributes: &[u8]) -> Result<Self, MarketError> {
        let weapons = serde_json::from_slice::<DataEnvelope<WeaponRecord>>(weapons)
            .map_err(|_| MarketError::Malformed)?;
        let attributes = serde_json::from_slice::<DataEnvelope<AttributeRecord>>(attributes)
            .map_err(|_| MarketError::Malformed)?;
        let mut reference = Self::default();
        for weapon in weapons.data {
            if let Some(name) = weapon.i18n.get("en") {
                reference
                    .weapon_names
                    .insert(weapon.slug.clone(), name.name.clone());
            }
            if let Some(path) = weapon.game_ref {
                reference.slugs.insert(path, weapon.slug);
            }
        }
        for attribute in attributes.data {
            if let Some(tag) = attribute.game_ref {
                reference
                    .attribute_slugs
                    .insert(tag, attribute.slug.clone());
            }
            if let Some(name) = attribute.i18n.get("en") {
                reference
                    .attributes
                    .insert(attribute.slug, name.name.clone());
            }
        }
        Ok(reference)
    }

    pub fn fetch(transport: &dyn MarketTransport) -> Result<Self, MarketError> {
        let weapons = get(
            transport,
            format!("{API_V2}/riven/weapons"),
            MAX_REFERENCE_BYTES,
        )?;
        let attributes = get(
            transport,
            format!("{API_V2}/riven/attributes"),
            MAX_REFERENCE_BYTES,
        )?;
        Self::from_responses(&weapons, &attributes)
    }

    /// The market's slug for the weapon at a game path.
    pub fn slug_for(&self, game_path: &str) -> Option<&str> {
        self.slugs.get(game_path).map(String::as_str)
    }

    /// Every riven weapon the market lists, as (slug, name), sorted by name.
    pub fn weapons(&self) -> Vec<(&str, &str)> {
        let mut weapons: Vec<(&str, &str)> = self
            .weapon_names
            .iter()
            .map(|(slug, name)| (slug.as_str(), name.as_str()))
            .collect();
        weapons.sort_by(|a, b| a.1.cmp(b.1));
        weapons
    }

    /// The market's slug for a stat the game calls `tag`. Melee rivens spell damage and faction
    /// damage with their own tags, which the market files under the general ones.
    pub fn attribute_slug(&self, tag: &str) -> Option<&str> {
        let general = if tag == "WeaponMeleeDamageMod" {
            "WeaponDamageAmountMod".to_owned()
        } else if let Some(faction) = tag.strip_prefix("WeaponMeleeFactionDamage") {
            format!("WeaponFactionDamage{faction}")
        } else {
            tag.to_owned()
        };
        self.attribute_slugs.get(&general).map(String::as_str)
    }

    fn attribute_name(&self, slug: &str) -> String {
        self.attributes
            .get(slug)
            .cloned()
            .unwrap_or_else(|| slug.replace('_', " "))
    }
}

#[derive(Deserialize)]
struct AuctionsEnvelope {
    payload: AuctionsPayload,
}

#[derive(Deserialize)]
struct AuctionsPayload {
    auctions: Vec<RawAuction>,
}

#[derive(Deserialize)]
struct RawAuction {
    id: String,
    starting_price: Option<u32>,
    buyout_price: Option<u32>,
    #[serde(default)]
    is_direct_sell: bool,
    #[serde(default = "yes")]
    visible: bool,
    #[serde(default)]
    closed: bool,
    item: RawRiven,
    owner: RawOwner,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct RawRiven {
    name: Option<String>,
    #[serde(default)]
    attributes: Vec<RawAttribute>,
    mastery_level: Option<u32>,
    re_rolls: Option<u32>,
    mod_rank: Option<u32>,
    polarity: Option<String>,
}

#[derive(Deserialize)]
struct RawAttribute {
    url_name: String,
    value: f64,
    positive: bool,
}

#[derive(Deserialize)]
struct RawOwner {
    ingame_name: Option<String>,
    status: Option<String>,
    #[serde(default)]
    reputation: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SellerStatus {
    Ingame,
    Online,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RivenListingStat {
    pub name: String,
    pub value: f64,
    pub positive: bool,
}

/// One riven for sale.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RivenListing {
    pub id: String,
    /// The buyout, or the starting bid for an auction that has none.
    pub price: u32,
    /// True for a bidding auction rather than a fixed-price sale.
    pub auction: bool,
    pub seller: String,
    pub status: SellerStatus,
    pub reputation: i64,
    pub name: String,
    pub stats: Vec<RivenListingStat>,
    pub mastery_req: Option<u32>,
    pub rerolls: Option<u32>,
    pub rank: Option<u32>,
    pub polarity: Option<String>,
}

/// The cheapest listings for one weapon, overall and among sellers in game now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RivenPrices {
    pub slug: String,
    pub cheapest: Vec<RivenListing>,
    pub cheapest_ingame: Vec<RivenListing>,
    /// How many open listings the search returned (the market caps a search at 100).
    pub listed: usize,
}

impl RivenPrices {
    /// Read an auction search sorted cheapest first, keeping `keep` of each list.
    pub fn from_response(
        slug: &str,
        body: &[u8],
        reference: &RivenReference,
        keep: usize,
    ) -> Result<Self, MarketError> {
        let envelope =
            serde_json::from_slice::<AuctionsEnvelope>(body).map_err(|_| MarketError::Malformed)?;
        let mut listings: Vec<RivenListing> = envelope
            .payload
            .auctions
            .into_iter()
            .filter(|auction| auction.visible && !auction.closed)
            .filter_map(|auction| {
                let price = auction.buyout_price.or(auction.starting_price)?;
                let status = match auction.owner.status.as_deref() {
                    Some("ingame") => SellerStatus::Ingame,
                    Some("online") => SellerStatus::Online,
                    _ => SellerStatus::Offline,
                };
                Some(RivenListing {
                    id: auction.id,
                    price,
                    auction: !auction.is_direct_sell,
                    seller: auction.owner.ingame_name.unwrap_or_default(),
                    status,
                    reputation: auction.owner.reputation,
                    name: auction.item.name.unwrap_or_default(),
                    stats: auction
                        .item
                        .attributes
                        .into_iter()
                        .map(|attribute| RivenListingStat {
                            name: reference.attribute_name(&attribute.url_name),
                            value: attribute.value,
                            positive: attribute.positive,
                        })
                        .collect(),
                    mastery_req: auction.item.mastery_level,
                    rerolls: auction.item.re_rolls,
                    rank: auction.item.mod_rank,
                    polarity: auction.item.polarity,
                })
            })
            .collect();
        // Sorted by the market already; sorted again so the order is the price shown, buyout or
        // starting bid, and not whichever of the two the market sorted by.
        listings.sort_by_key(|listing| listing.price);
        let listed = listings.len();
        let cheapest_ingame = listings
            .iter()
            .filter(|listing| listing.status == SellerStatus::Ingame)
            .take(keep)
            .cloned()
            .collect();
        listings.truncate(keep);
        Ok(Self {
            slug: slug.to_owned(),
            cheapest: listings,
            cheapest_ingame,
            listed,
        })
    }

    pub fn fetch(
        transport: &dyn MarketTransport,
        reference: &RivenReference,
        slug: &str,
        keep: usize,
    ) -> Result<Self, MarketError> {
        // The slug comes from the market's own weapon list, so it is URL-safe as given.
        let body = get(
            transport,
            format!("{API_V1}/auctions/search?type=riven&weapon_url_name={slug}&sort_by=price_asc"),
            MAX_AUCTIONS_BYTES,
        )?;
        Self::from_response(slug, &body, reference, keep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> RivenReference {
        RivenReference::from_responses(
            br#"{"data":[{"slug":"akmagnus","gameRef":"/Lotus/Weapons/Tenno/Akimbo/DualMagnus","i18n":{"en":{"name":"Akmagnus"}}}]}"#,
            br#"{"data":[{"slug":"critical_chance","i18n":{"en":{"name":"Critical Chance"}}}]}"#,
        )
        .unwrap()
    }

    fn auction(id: &str, price: u32, status: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "starting_price": price, "buyout_price": price, "is_direct_sell": true,
            "visible": true, "closed": false,
            "item": {"name": "critado", "attributes": [{"url_name": "critical_chance", "value": 120.5, "positive": true}],
                     "mastery_level": 12, "re_rolls": 3, "mod_rank": 0, "polarity": "madurai"},
            "owner": {"ingame_name": "Seller", "status": status, "reputation": 5}
        })
    }

    #[test]
    fn keeps_the_cheapest_overall_and_in_game() {
        let body = serde_json::json!({"payload": {"auctions": [
            auction("a", 40, "offline"), auction("b", 10, "offline"), auction("c", 25, "ingame"),
            auction("d", 30, "online"), auction("e", 90, "ingame"), auction("f", 95, "ingame"),
        ]}});
        let prices = RivenPrices::from_response(
            "akmagnus",
            &serde_json::to_vec(&body).unwrap(),
            &reference(),
            2,
        )
        .unwrap();
        assert_eq!(prices.listed, 6);
        let ids = |list: &[RivenListing]| list.iter().map(|l| l.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&prices.cheapest), ["b", "c"]);
        assert_eq!(ids(&prices.cheapest_ingame), ["c", "e"]);
        assert_eq!(prices.cheapest[0].stats[0].name, "Critical Chance");
    }

    #[test]
    fn maps_melee_stat_tags_to_the_general_slugs() {
        let reference = RivenReference::from_responses(
            br#"{"data":[]}"#,
            br#"{"data":[{"slug":"base_damage_/_melee_damage","gameRef":"WeaponDamageAmountMod","i18n":{"en":{"name":"Damage"}}},
                         {"slug":"damage_vs_corpus","gameRef":"WeaponFactionDamageCorpus","i18n":{"en":{"name":"Damage to Corpus"}}}]}"#,
        )
        .unwrap();
        assert_eq!(
            reference.attribute_slug("WeaponMeleeDamageMod"),
            Some("base_damage_/_melee_damage")
        );
        assert_eq!(
            reference.attribute_slug("WeaponMeleeFactionDamageCorpus"),
            Some("damage_vs_corpus")
        );
        assert_eq!(
            reference.attribute_slug("WeaponFactionDamageCorpus"),
            Some("damage_vs_corpus")
        );
        assert_eq!(reference.attribute_slug("Nope"), None);
    }

    #[test]
    fn maps_game_paths_to_slugs() {
        let reference = reference();
        assert_eq!(
            reference.slug_for("/Lotus/Weapons/Tenno/Akimbo/DualMagnus"),
            Some("akmagnus")
        );
        assert_eq!(reference.weapons(), [("akmagnus", "Akmagnus")]);
    }

    #[test]
    fn skips_closed_and_hidden_listings() {
        let mut closed = auction("x", 1, "ingame");
        closed["closed"] = true.into();
        let body =
            serde_json::json!({"payload": {"auctions": [closed, auction("y", 2, "offline")]}});
        let prices = RivenPrices::from_response(
            "akmagnus",
            &serde_json::to_vec(&body).unwrap(),
            &reference(),
            5,
        )
        .unwrap();
        assert_eq!(prices.listed, 1);
        assert!(prices.cheapest_ingame.is_empty());
    }
}

/// One stat of a riven being listed, in the market's units: percent as a number (26.2), faction
/// damage as its multiplier (1.04), negatives signed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewRivenAttribute {
    pub url_name: String,
    pub value: f64,
    pub positive: bool,
}

/// A riven to put up for direct sale at a fixed price.
#[derive(Clone, Debug, PartialEq)]
pub struct NewRivenAuction {
    pub weapon_slug: String,
    /// Lower case, as the market spells it: `toxi-satitron`.
    pub name: String,
    pub attributes: Vec<NewRivenAttribute>,
    pub mastery_level: u32,
    pub re_rolls: u32,
    pub mod_rank: u32,
    /// Lower case: `madurai`.
    pub polarity: String,
    pub platinum: u32,
}

impl NewRivenAuction {
    pub fn body(&self) -> String {
        serde_json::json!({
            "note": "",
            "starting_price": self.platinum,
            "buyout_price": self.platinum,
            "minimal_reputation": 0,
            "private": false,
            "item": {
                "type": "riven",
                "weapon_url_name": self.weapon_slug,
                "name": self.name,
                "attributes": self.attributes,
                "mastery_level": self.mastery_level,
                "re_rolls": self.re_rolls,
                "mod_rank": self.mod_rank,
                "polarity": self.polarity,
            }
        })
        .to_string()
    }
}

/// List a riven for direct sale: starting price and buyout are the same, so it sells to the
/// first buyer at that price rather than taking bids.
pub fn create_riven_auction(
    transport: &dyn MarketTransport,
    token: &crate::MarketToken,
    auction: &NewRivenAuction,
) -> Result<crate::MarketToken, MarketError> {
    if !(1..=900_000).contains(&auction.platinum) || auction.attributes.is_empty() {
        return Err(MarketError::Rejected);
    }
    let response = transport.send(MarketRequest {
        method: Method::Post,
        url: format!("{API_V1}/auctions/create"),
        token: Some(token.expose().to_owned()),
        body: Some(auction.body()),
    })?;
    if !(200..=299).contains(&response.status) {
        // The body says which field was refused; logged by length only, in keeping with the
        // crate, but the status is what tells a bad listing from an expired login.
        log::warn!(
            "market: riven auction refused status={} body_len={}",
            response.status,
            response.body.len()
        );
    }
    crate::orders::write_outcome(response, token)
}
