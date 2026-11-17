//! Where gear can be bought: syndicate standing shops, item-currency vendors and the Market.
//!
//! DE's `ExportSyndicates` lists each syndicate's offerings with their standing cost, credit cost
//! and rank; `ExportVendors` lists the vendors that take items (bounty tokens, Coda currency) or
//! credits. Both come from the warframe-public-export-plus mirror. Market blueprints are priced in
//! credits by WFCD's `bpCost`, which the Foundry catalogue reads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const EXPORT_SYNDICATES_URL: &str = "https://raw.githubusercontent.com/calamity-inc/warframe-public-export-plus/senpai/ExportSyndicates.json";
pub const EXPORT_VENDORS_URL: &str = "https://raw.githubusercontent.com/calamity-inc/warframe-public-export-plus/senpai/ExportVendors.json";

/// Syndicates by tag, as players name them. Events and Nightwave are left out: their shops come
/// and go.
const SYNDICATES: [(&str, &str); 19] = [
    ("ArbitersSyndicate", "Arbiters of Hexis"),
    ("CephalonSudaSyndicate", "Cephalon Suda"),
    ("ConclaveSyndicate", "Conclave"),
    ("EntratiSyndicate", "Entrati"),
    ("NecraloidSyndicate", "Necraloid"),
    ("EntratiLabSyndicate", "Cavia"),
    ("HexSyndicate", "The Hex"),
    ("KahlSyndicate", "Kahl's Garrison"),
    ("LibrarySyndicate", "Cephalon Simaris"),
    ("NewLokaSyndicate", "New Loka"),
    ("CetusSyndicate", "Ostron"),
    ("QuillsSyndicate", "The Quills"),
    ("PerrinSyndicate", "The Perrin Sequence"),
    ("RedVeilSyndicate", "Red Veil"),
    ("SolarisSyndicate", "Solaris United"),
    ("VentKidsSyndicate", "Ventkids"),
    ("VoxSyndicate", "Vox Solaris"),
    ("SteelMeridianSyndicate", "Steel Meridian"),
    ("ZarimanSyndicate", "The Holdfasts"),
];

/// What a price is paid in.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Currency {
    /// Standing with a syndicate, by its tag.
    Standing {
        syndicate: String,
        name: String,
    },
    /// An item, by its path.
    Item {
        path: String,
        name: String,
    },
    Credits,
}

/// One way to buy one thing.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    /// Who sells it: a syndicate, a vendor, or the Market.
    pub vendor: String,
    pub currency: Currency,
    pub cost: u64,
    /// Credits on top, where a standing offer asks for both.
    pub credits: u64,
    /// The syndicate rank it needs, where it needs one.
    pub rank: Option<u32>,
    /// Only sometimes in stock.
    pub rotating: bool,
}

/// Every offer, by the game path of what it sells.
#[derive(Clone, Debug, Default)]
pub struct Shops {
    by_item: BTreeMap<String, Vec<Offer>>,
}

/// `/Lotus/StoreItems/Types/Recipes/X` → `/Lotus/Types/Recipes/X`.
fn game_path(store_item: &str) -> String {
    store_item.replacen("/Lotus/StoreItems/", "/Lotus/", 1)
}

/// `/…/InfestedLichWeaponVendorManifest` → `Infested Lich Weapon vendor`.
fn vendor_name(manifest: &str) -> String {
    let key = manifest.rsplit('/').next().unwrap_or(manifest);
    let key = key
        .trim_end_matches("Manifest")
        .trim_end_matches("Vendor")
        .trim_end_matches("Shop");
    let mut out = String::new();
    for (index, ch) in key.chars().enumerate() {
        if index > 0 && ch.is_uppercase() {
            out.push(' ');
        }
        out.push(ch);
    }
    format!("{} vendor", out.trim())
}

impl Shops {
    /// Read the syndicate and vendor exports. `names` turns an item currency's path into its name.
    pub fn from_exports(
        syndicates: &[u8],
        vendors: &[u8],
        names: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, serde_json::Error> {
        let mut shops = Self::default();

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Favour {
            store_item: String,
            #[serde(default)]
            standing_cost: u64,
            #[serde(default)]
            credits_cost: u64,
            required_level: Option<u32>,
        }
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_slice(syndicates)?;
        for (path, value) in raw {
            let tag = path.rsplit('/').next().unwrap_or(&path);
            let Some((_, name)) = SYNDICATES.iter().find(|(known, _)| *known == tag) else {
                continue;
            };
            let favours = value
                .get("favours")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            for favour in favours
                .into_iter()
                .filter_map(|favour| serde_json::from_value::<Favour>(favour).ok())
            {
                if favour.standing_cost == 0 {
                    continue;
                }
                shops.add(
                    game_path(&favour.store_item),
                    Offer {
                        vendor: (*name).to_owned(),
                        currency: Currency::Standing {
                            syndicate: tag.to_owned(),
                            name: format!("{name} standing"),
                        },
                        cost: favour.standing_cost,
                        credits: favour.credits_cost,
                        rank: favour.required_level,
                        rotating: false,
                    },
                );
            }
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Stock {
            store_item: String,
            #[serde(default)]
            item_prices: Vec<Price>,
            credits: Option<u64>,
            #[serde(default)]
            always_offered: bool,
        }
        #[derive(Deserialize)]
        struct Price {
            #[serde(rename = "ItemType")]
            item_type: String,
            #[serde(rename = "ItemCount")]
            item_count: u64,
        }
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_slice(vendors)?;
        for (manifest, value) in raw {
            if manifest.contains("/Events/") || manifest.contains("RadioLegion") {
                continue;
            }
            let vendor = vendor_name(&manifest);
            let items = value
                .get("items")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            for stock in items
                .into_iter()
                .filter_map(|stock| serde_json::from_value::<Stock>(stock).ok())
            {
                let path = game_path(&stock.store_item);
                // A price in one item; vendors asking several at once are left out rather than
                // shown as a guess.
                if let [price] = stock.item_prices.as_slice() {
                    let name = names(&price.item_type).unwrap_or_else(|| {
                        price.item_type.rsplit('/').next().unwrap_or("").to_owned()
                    });
                    shops.add(
                        path,
                        Offer {
                            vendor: vendor.clone(),
                            currency: Currency::Item {
                                path: price.item_type.clone(),
                                name,
                            },
                            cost: price.item_count,
                            credits: stock.credits.unwrap_or(0),
                            rank: None,
                            rotating: !stock.always_offered,
                        },
                    );
                } else if stock.item_prices.is_empty()
                    && let Some(credits) = stock.credits.filter(|credits| *credits > 0)
                {
                    shops.add(
                        path,
                        Offer {
                            vendor: vendor.clone(),
                            currency: Currency::Credits,
                            cost: credits,
                            credits: 0,
                            rank: None,
                            rotating: !stock.always_offered,
                        },
                    );
                }
            }
        }
        Ok(shops)
    }

    fn add(&mut self, path: String, offer: Offer) {
        let offers = self.by_item.entry(path).or_default();
        if !offers.contains(&offer) {
            offers.push(offer);
        }
    }

    /// The Market's own blueprints, priced in credits.
    pub fn add_market(&mut self, blueprint: String, credits: u64) {
        self.add(
            blueprint,
            Offer {
                vendor: "Market".to_owned(),
                currency: Currency::Credits,
                cost: credits,
                credits: 0,
                rank: None,
                rotating: false,
            },
        );
    }

    /// Every way to buy what is at `path`. A frame part is sold as its blueprint, so a
    /// `…Component` path also finds its `…Blueprint`.
    pub fn offers(&self, path: &str) -> &[Offer] {
        if let Some(offers) = self.by_item.get(path) {
            return offers;
        }
        path.strip_suffix("Component")
            .and_then(|stem| self.by_item.get(&format!("{stem}Blueprint")))
            .map_or(&[], Vec::as_slice)
    }

    pub fn is_empty(&self) -> bool {
        self.by_item.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shops() -> Shops {
        let syndicates = serde_json::json!({
            "/Lotus/Syndicates/EntratiSyndicate": {"favours": [
                {"storeItem": "/Lotus/StoreItems/Types/Recipes/WarframeRecipes/LavosChassisBlueprint", "standingCost": 5000, "creditsCost": 0, "requiredLevel": 3},
                {"storeItem": "/Lotus/StoreItems/Types/Items/Free", "standingCost": 0}
            ]},
            "/Lotus/Syndicates/RadioLegionSyndicate": {"favours": [
                {"storeItem": "/Lotus/StoreItems/Types/Recipes/WarframeRecipes/LavosChassisBlueprint", "standingCost": 10}
            ]}
        });
        let vendors = serde_json::json!({
            "/Lotus/Types/Game/VendorManifests/Hollvania/InfestedLichWeaponVendorManifest": {"items": [
                {"storeItem": "/Lotus/StoreItems/Weapons/Infested/InfestedLich/Pistols/CodaTysis",
                 "itemPrices": [{"ItemCount": 10, "ItemType": "/Lotus/Types/Items/MiscItems/CodaWeaponBucks"}], "alwaysOffered": false}
            ]},
            "/Lotus/Types/Game/VendorManifests/Events/WaterFightVendorManifest": {"items": [
                {"storeItem": "/Lotus/StoreItems/Weapons/Infested/InfestedLich/Pistols/CodaTysis",
                 "itemPrices": [{"ItemCount": 1, "ItemType": "/Lotus/Types/Items/MiscItems/WaterFightBucks"}]}
            ]}
        });
        Shops::from_exports(
            &serde_json::to_vec(&syndicates).unwrap(),
            &serde_json::to_vec(&vendors).unwrap(),
            &|path| (path.ends_with("CodaWeaponBucks")).then(|| "Coda Bucks".to_owned()),
        )
        .unwrap()
    }

    #[test]
    fn reads_standing_shops_and_item_vendors_but_not_events() {
        let shops = shops();
        let lavos = shops.offers("/Lotus/Types/Recipes/WarframeRecipes/LavosChassisComponent");
        assert_eq!(
            lavos.len(),
            1,
            "a part finds its blueprint; Nightwave is left out"
        );
        assert_eq!(lavos[0].vendor, "Entrati");
        assert_eq!((lavos[0].cost, lavos[0].rank), (5000, Some(3)));
        let tysis = shops.offers("/Lotus/Weapons/Infested/InfestedLich/Pistols/CodaTysis");
        assert_eq!(tysis.len(), 1, "event vendors are left out");
        assert_eq!(tysis[0].vendor, "Infested Lich Weapon vendor");
        assert!(tysis[0].rotating);
        assert_eq!(
            tysis[0].currency,
            Currency::Item {
                path: "/Lotus/Types/Items/MiscItems/CodaWeaponBucks".into(),
                name: "Coda Bucks".into()
            }
        );
        assert!(shops.offers("/Lotus/Types/Items/Free").is_empty());
    }
}
