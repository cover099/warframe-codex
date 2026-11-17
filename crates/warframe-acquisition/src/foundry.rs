//! The Foundry: every buildable piece of equipment, what it takes, and what is missing.
//!
//! Read straight from WFCD's item catalogue, which lists each item's components with counts,
//! resources included, and where each one drops: relics with their refinement and chance, or
//! mission rotations. The prime-only recipe index in `catalog` skips resources and normal gear,
//! so this keeps its own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The equipment categories the Foundry shows, as WFCD names them, and the tab each goes under.
const CATEGORIES: [(&str, &str); 10] = [
    ("Warframes", "warframe"),
    ("Primary", "primary"),
    ("Secondary", "secondary"),
    ("Melee", "melee"),
    ("Sentinels", "companion"),
    ("Pets", "companion"),
    ("Archwing", "archwing"),
    ("Arch-Gun", "archwing"),
    ("Arch-Melee", "archwing"),
    // Kitgun chambers and the like.
    ("Misc", "other"),
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    unique_name: String,
    name: String,
    category: Option<String>,
    #[serde(default)]
    is_prime: bool,
    vaulted: Option<bool>,
    #[serde(default)]
    masterable: bool,
    image_name: Option<String>,
    mastery_req: Option<u32>,
    build_price: Option<u64>,
    /// What the main blueprint costs in credits, where the Market or a dojo lab sells it.
    bp_cost: Option<u64>,
    #[serde(default)]
    components: Vec<RawComponent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComponent {
    unique_name: String,
    name: String,
    item_count: Option<u32>,
    image_name: Option<String>,
    #[serde(default)]
    tradable: bool,
    #[serde(default)]
    drops: Vec<RawDrop>,
}

#[derive(Clone, Debug, Deserialize)]
struct RawDrop {
    location: String,
    #[serde(rename = "type")]
    reward: Option<String>,
    chance: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentRole {
    Blueprint,
    /// A crafted part: a frame's Chassis, a weapon's Barrel.
    Part,
    /// A whole item the build consumes: Akbronco Prime takes Bronco Prime.
    Item,
    Resource,
}

#[derive(Clone, Debug)]
struct Component {
    path: String,
    name: String,
    role: ComponentRole,
    count: u32,
    image_name: Option<String>,
    tradable: bool,
    /// What the market and relic tables call it: "Ash Prime Chassis Blueprint".
    market_name: Option<String>,
    drops: Vec<RawDrop>,
}

#[derive(Clone, Debug)]
struct Buildable {
    path: String,
    name: String,
    tab: &'static str,
    prime: bool,
    vaulted: bool,
    image_name: Option<String>,
    mastery_req: u32,
    credits: u64,
    components: Vec<Component>,
    /// Mastery per level: 200 for frames, companions and Archwings, 100 for weapons.
    xp_per_rank: u32,
    max_rank: u32,
    bp_cost: Option<u64>,
}

/// Every buildable item WFCD knows, with its recipe.
#[derive(Clone, Debug, Default)]
pub struct FoundryCatalog {
    items: Vec<Buildable>,
    /// Whole-item paths, so a component that is itself equipment is recognised as one.
    equipment: std::collections::BTreeSet<String>,
    /// Every catalogue path's display name, for the resources part recipes take.
    names: std::collections::HashMap<String, String>,
    /// Quest, resource, node and planet names, for highlighting in how-to-get guides.
    glossary: Vec<(String, crate::SpanKind)>,
    /// Ability path → name, from every frame's ability list.
    abilities: std::collections::HashMap<String, String>,
    /// Frame path → its four abilities' names, in order.
    frame_abilities: std::collections::HashMap<String, Vec<String>>,
}

/// What building one crafted part takes, from DE's recipe export.
#[derive(Clone, Debug)]
struct PartRecipe {
    credits: u64,
    ingredients: Vec<(String, u32)>,
}

/// The recipes that build parts, keyed by the part they make. WFCD lists a build's parts but not
/// what each part takes; DE's `ExportRecipes` does (mirrored by warframe-public-export-plus).
#[derive(Clone, Debug, Default)]
pub struct PartRecipes {
    by_result: std::collections::HashMap<String, PartRecipe>,
}

pub const EXPORT_RECIPES_URL: &str = "https://raw.githubusercontent.com/calamity-inc/warframe-public-export-plus/senpai/ExportRecipes.json";

impl PartRecipes {
    pub fn from_export(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawRecipe {
            result_type: Option<String>,
            build_price: Option<u64>,
            #[serde(default)]
            ingredients: Vec<RawIngredient>,
        }
        #[derive(Deserialize)]
        struct RawIngredient {
            #[serde(rename = "ItemType")]
            item_type: String,
            #[serde(rename = "ItemCount")]
            item_count: u32,
        }
        let raw: std::collections::HashMap<String, serde_json::Value> =
            serde_json::from_slice(bytes)?;
        let mut by_result = std::collections::HashMap::new();
        for value in raw.into_values() {
            let Ok(recipe) = serde_json::from_value::<RawRecipe>(value) else {
                continue;
            };
            let Some(result) = recipe.result_type else {
                continue;
            };
            by_result.insert(
                result,
                PartRecipe {
                    credits: recipe.build_price.unwrap_or(0),
                    ingredients: recipe
                        .ingredients
                        .into_iter()
                        .map(|ingredient| (ingredient.item_type, ingredient.item_count))
                        .collect(),
                },
            );
        }
        Ok(Self { by_result })
    }

    pub fn is_empty(&self) -> bool {
        self.by_result.is_empty()
    }
}

fn role_of(
    component: &RawComponent,
    equipment: &std::collections::BTreeSet<String>,
) -> ComponentRole {
    if component.name == "Blueprint" {
        ComponentRole::Blueprint
    } else if equipment.contains(&component.unique_name) {
        ComponentRole::Item
    } else if component.unique_name.contains("/Recipes/") {
        ComponentRole::Part
    } else {
        ComponentRole::Resource
    }
}

impl FoundryCatalog {
    /// Read WFCD's catalogue: the bare array, or the app's cached generation file.
    pub fn from_wfcd_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Shape {
            Bare(Vec<serde_json::Value>),
            Generation { catalog: Vec<serde_json::Value> },
        }
        let rows = match serde_json::from_slice::<Shape>(bytes)? {
            Shape::Bare(rows) | Shape::Generation { catalog: rows } => rows,
        };
        let mut glossary = Vec::new();
        let mut abilities = std::collections::HashMap::new();
        let mut frame_abilities = std::collections::HashMap::new();
        for row in &rows {
            if let (Some(path), Some(list)) = (
                row.get("uniqueName").and_then(serde_json::Value::as_str),
                row.get("abilities").and_then(serde_json::Value::as_array),
            ) {
                frame_abilities.insert(
                    path.to_owned(),
                    list.iter()
                        .filter_map(|ability| Some(ability.get("name")?.as_str()?.to_owned()))
                        .collect::<Vec<_>>(),
                );
            }
            for ability in row
                .get("abilities")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
            {
                if let (Some(path), Some(name)) = (
                    ability
                        .get("uniqueName")
                        .and_then(serde_json::Value::as_str),
                    ability.get("name").and_then(serde_json::Value::as_str),
                ) {
                    abilities.insert(path.to_owned(), name.to_owned());
                }
            }
            let field = |key: &str| row.get(key).and_then(serde_json::Value::as_str);
            let (Some(name), Some(path)) = (field("name"), field("uniqueName")) else {
                continue;
            };
            match field("category") {
                Some("Quests") => glossary.push((name.to_owned(), crate::SpanKind::Quest)),
                Some("Node") => {
                    glossary.push((name.to_owned(), crate::SpanKind::Place));
                    if let Some(planet) = field("systemName") {
                        glossary.push((planet.to_owned(), crate::SpanKind::Place));
                    }
                }
                Some("Resources") => glossary.push((name.to_owned(), crate::SpanKind::Resource)),
                _ if path.contains("/MiscItems/")
                    || path.contains("/Gameplay/") && path.contains("/Resources/") =>
                {
                    glossary.push((name.to_owned(), crate::SpanKind::Resource));
                }
                _ => {}
            }
        }
        let names = rows
            .iter()
            .filter_map(|row| {
                Some((
                    row.get("uniqueName")?.as_str()?.to_owned(),
                    row.get("name")?.as_str()?.to_owned(),
                ))
            })
            .collect();
        let raws: Vec<(RawItem, &'static str)> = rows
            .into_iter()
            .filter(|row| {
                row.get("category")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|category| CATEGORIES.iter().any(|(name, _)| *name == category))
            })
            .filter_map(|row| serde_json::from_value::<RawItem>(row).ok())
            .filter(|item| item.masterable)
            .filter_map(|item| {
                let tab = CATEGORIES
                    .iter()
                    .find(|(name, _)| Some(*name) == item.category.as_deref())?
                    .1;
                Some((item, tab))
            })
            .collect();
        let equipment = raws
            .iter()
            .map(|(item, _)| item.unique_name.clone())
            .collect();
        let mut catalog = Self {
            items: Vec::new(),
            equipment,
            names,
            glossary,
            abilities,
            frame_abilities,
        };
        for (item, tab) in raws {
            let mut components: Vec<Component> = Vec::new();
            for raw in item.components {
                let role = role_of(&raw, &catalog.equipment);
                let count = raw.item_count.unwrap_or(1).max(1);
                // WFCD repeats some entries instead of counting them: sum by path.
                if let Some(existing) = components.iter_mut().find(|c| c.path == raw.unique_name) {
                    existing.count += count;
                    continue;
                }
                let market_name = raw
                    .drops
                    .iter()
                    .find_map(|drop| drop.reward.clone())
                    .filter(|_| raw.tradable)
                    .or_else(|| {
                        raw.tradable.then(|| match role {
                            ComponentRole::Blueprint => format!("{} Blueprint", item.name),
                            _ => format!("{} {}", item.name, raw.name),
                        })
                    });
                components.push(Component {
                    path: raw.unique_name,
                    name: raw.name,
                    role,
                    count,
                    image_name: raw.image_name,
                    tradable: raw.tradable,
                    market_name,
                    drops: raw.drops,
                });
            }
            // Blueprint first, then parts, whole items, and resources last.
            components.sort_by_key(|component| match component.role {
                ComponentRole::Blueprint => 0,
                ComponentRole::Part => 1,
                ComponentRole::Item => 2,
                ComponentRole::Resource => 3,
            });
            catalog.items.push(Buildable {
                path: item.unique_name,
                tab,
                prime: item.is_prime,
                vaulted: item.vaulted.unwrap_or(false),
                image_name: item.image_name,
                mastery_req: item.mastery_req.unwrap_or(0),
                credits: item.build_price.unwrap_or(0),
                xp_per_rank: match item.category.as_deref() {
                    Some("Warframes" | "Sentinels" | "Pets" | "Archwing") => 200,
                    _ => 100,
                },
                max_rank: crate::catalog::catalog_max_rank(&item.name),
                bp_cost: item.bp_cost.filter(|cost| *cost > 0),
                name: item.name,
                components,
            });
        }
        catalog.items.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(catalog)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Main blueprints sold for credits, with their price.
    pub fn credit_blueprints(&self) -> impl Iterator<Item = (&str, u64)> {
        self.items.iter().filter_map(|item| {
            let cost = item.bp_cost?;
            let blueprint = item
                .components
                .iter()
                .find(|component| component.role == ComponentRole::Blueprint)?;
            Some((blueprint.path.as_str(), cost))
        })
    }

    /// An ability's name, by its path.
    pub fn ability_name(&self, path: &str) -> Option<&str> {
        self.abilities.get(path).map(String::as_str)
    }

    /// The name of a frame's ability at a 0-based slot.
    pub fn frame_ability(&self, frame: &str, index: usize) -> Option<&str> {
        self.frame_abilities
            .get(frame)?
            .get(index)
            .map(String::as_str)
    }

    /// A catalogue path's display name.
    pub fn name_of(&self, path: &str) -> Option<String> {
        self.names.get(path).cloned()
    }

    /// Names worth highlighting in how-to-get guides.
    pub fn glossary(&self) -> Option<crate::Glossary> {
        crate::Glossary::new(self.glossary.iter().cloned())
    }

    /// Every item with what the account holds against its recipe.
    /// Every item with what the account holds against its recipe. With `parts`, a crafted part's
    /// own recipe counts too: its resources for every copy still to build from a blueprint.
    pub fn status(
        &self,
        holdings: &dyn FoundryHoldings,
        parts: Option<&PartRecipes>,
    ) -> Vec<FoundryItem> {
        let name = |path: &str| {
            self.names
                .get(path)
                .cloned()
                .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).to_owned())
        };
        self.items
            .iter()
            .map(|item| {
                // Resource path → (needed, held), across the main recipe and every part's.
                let mut totals: BTreeMap<String, u32> = BTreeMap::new();
                let mut credits = item.credits;
                let components: Vec<ComponentStatus> = item
                    .components
                    .iter()
                    .map(|component| {
                        let built = holdings.quantity(&component.path);
                        let recipe = (component.role == ComponentRole::Part)
                            .then(|| parts?.by_result.get(&component.path))
                            .flatten()
                            .map(|recipe| {
                                let to_build = component.count.saturating_sub(built);
                                credits += recipe.credits * u64::from(to_build);
                                PartRecipeStatus {
                                    built,
                                    credits: recipe.credits,
                                    ingredients: recipe
                                        .ingredients
                                        .iter()
                                        .map(|(path, count)| {
                                            let needed = count * to_build;
                                            *totals.entry(path.clone()).or_default() += needed;
                                            Ingredient {
                                                path: path.clone(),
                                                name: name(path),
                                                needed,
                                                held: holdings.quantity(path),
                                            }
                                        })
                                        .collect(),
                                }
                            });
                        if component.role == ComponentRole::Resource {
                            *totals.entry(component.path.clone()).or_default() += component.count;
                        }
                        ComponentStatus {
                            path: component.path.clone(),
                            name: component.name.clone(),
                            role: component.role,
                            needed: component.count,
                            held: held(component, holdings),
                            image_name: component.image_name.clone(),
                            tradable: component.tradable,
                            recipe,
                        }
                    })
                    .collect();
                let total_resources: Vec<Ingredient> = totals
                    .into_iter()
                    .filter(|(_, needed)| *needed > 0)
                    .map(|(path, needed)| Ingredient {
                        name: name(&path),
                        held: holdings.quantity(&path),
                        needed,
                        path,
                    })
                    .collect();
                let missing_parts = components
                    .iter()
                    .filter(|c| c.role != ComponentRole::Resource && c.held < c.needed)
                    .count();
                let missing_resources = total_resources
                    .iter()
                    .filter(|ingredient| ingredient.held < ingredient.needed)
                    .count();
                FoundryItem {
                    path: item.path.clone(),
                    name: item.name.clone(),
                    tab: item.tab.to_owned(),
                    prime: item.prime,
                    vaulted: item.vaulted,
                    image_name: item.image_name.clone(),
                    mastery_req: item.mastery_req,
                    credits: item.credits,
                    total_credits: credits,
                    owned: holdings.quantity(&item.path) > 0,
                    mastered: holdings.mastered(&item.path),
                    // Affinity per level squared is 5x the mastery a level gives.
                    rank: holdings.xp(&item.path).map(|xp| {
                        let per_level_squared = u64::from(item.xp_per_rank) * 5;
                        (xp / per_level_squared)
                            .isqrt()
                            .min(u64::from(item.max_rank)) as u32
                    }),
                    max_rank: item.max_rank,
                    xp_per_rank: item.xp_per_rank,
                    // Something with no recipe is got whole, never built.
                    craftable: !components.is_empty(),
                    ready: !components.is_empty() && missing_parts == 0 && missing_resources == 0,
                    missing_parts,
                    missing_resources,
                    components,
                    total_resources,
                }
            })
            .collect()
    }

    /// Where each of an item's components comes from. `None` for an unknown path.
    pub fn sources(&self, item_path: &str) -> Option<Vec<ComponentSources>> {
        let item = self.items.iter().find(|item| item.path == item_path)?;
        Some(
            item.components
                .iter()
                .map(|component| {
                    let mut relics: BTreeMap<String, RelicSource> = BTreeMap::new();
                    let mut missions = Vec::new();
                    for drop in &component.drops {
                        let chance = drop.chance.unwrap_or(0.0);
                        if let Some((relic, refinement)) = relic_location(&drop.location) {
                            let entry =
                                relics
                                    .entry(relic.to_owned())
                                    .or_insert_with(|| RelicSource {
                                        relic: relic.to_owned(),
                                        chances: [0.0; 4],
                                    });
                            entry.chances[refinement] = chance;
                        } else {
                            missions.push(MissionSource {
                                location: drop.location.clone(),
                                chance,
                            });
                        }
                    }
                    missions.sort_by(|a, b| b.chance.total_cmp(&a.chance));
                    ComponentSources {
                        path: component.path.clone(),
                        name: component.name.clone(),
                        market_name: component.market_name.clone(),
                        relics: relics.into_values().collect(),
                        missions,
                    }
                })
                .collect(),
        )
    }
}

/// "Axi B1 Relic (Radiant)" → ("Axi B1", 3); "Lith S3 Relic" → ("Lith S3", 0).
fn relic_location(location: &str) -> Option<(&str, usize)> {
    let (base, rest) = location.split_once(" Relic")?;
    let refinement = match rest.trim() {
        "" | "(Intact)" => 0,
        "(Exceptional)" => 1,
        "(Flawless)" => 2,
        "(Radiant)" => 3,
        _ => return None,
    };
    Some((base, refinement))
}

/// What the account holds, by catalogue path.
pub trait FoundryHoldings {
    fn quantity(&self, path: &str) -> u32;
    fn mastered(&self, path: &str) -> bool;
    /// Affinity the account has put into an item, where known.
    fn xp(&self, _path: &str) -> Option<u64> {
        None
    }
}

impl FoundryHoldings for crate::Holdings {
    fn quantity(&self, path: &str) -> u32 {
        crate::Holdings::quantity(self, path)
    }
    fn mastered(&self, path: &str) -> bool {
        crate::Holdings::mastered(self, path)
    }
}

/// A part counts built copies and its unbuilt blueprint (`…Component` / `…Blueprint`).
fn held(component: &Component, holdings: &dyn FoundryHoldings) -> u32 {
    let own = holdings.quantity(&component.path);
    match component.role {
        ComponentRole::Part => {
            own + component
                .path
                .strip_suffix("Component")
                .map(|stem| holdings.quantity(&format!("{stem}Blueprint")))
                .unwrap_or(0)
        }
        _ => own,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComponentStatus {
    pub path: String,
    pub name: String,
    pub role: ComponentRole,
    pub needed: u32,
    pub held: u32,
    pub image_name: Option<String>,
    pub tradable: bool,
    /// A crafted part's own recipe, where DE publishes one.
    pub recipe: Option<PartRecipeStatus>,
}

/// One resource and how much of it a build takes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ingredient {
    pub path: String,
    pub name: String,
    pub needed: u32,
    pub held: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartRecipeStatus {
    /// Built copies held, which need no resources.
    pub built: u32,
    /// Credits to build one.
    pub credits: u64,
    /// For every copy still to build; 0 needed once all are built.
    pub ingredients: Vec<Ingredient>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FoundryItem {
    pub path: String,
    pub name: String,
    /// warframe, primary, secondary, melee, companion or archwing.
    pub tab: String,
    pub prime: bool,
    pub vaulted: bool,
    pub image_name: Option<String>,
    pub mastery_req: u32,
    pub credits: u64,
    /// Credits for the build plus every part still to build.
    pub total_credits: u64,
    pub owned: bool,
    pub mastered: bool,
    /// The level reached, from the affinity the last sync read. `None` when never levelled.
    pub rank: Option<u32>,
    pub max_rank: u32,
    pub xp_per_rank: u32,
    /// False for what is only ever got whole: Coda weapons, Baro's Prisma gear, most pets.
    pub craftable: bool,
    /// Every component and resource is in hand.
    pub ready: bool,
    pub missing_parts: usize,
    pub missing_resources: usize,
    pub components: Vec<ComponentStatus>,
    /// Every resource the build and its unbuilt parts take, summed.
    pub total_resources: Vec<Ingredient>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RelicSource {
    /// "Axi B1".
    pub relic: String,
    /// Percent chance at Intact, Exceptional, Flawless, Radiant; 0 where WFCD lists none.
    pub chances: [f64; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MissionSource {
    pub location: String,
    pub chance: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComponentSources {
    pub path: String,
    pub name: String,
    pub market_name: Option<String>,
    pub relics: Vec<RelicSource>,
    /// Highest chance first.
    pub missions: Vec<MissionSource>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    struct Held(BTreeMap<&'static str, u32>, BTreeSet<&'static str>);
    impl FoundryHoldings for Held {
        fn quantity(&self, path: &str) -> u32 {
            self.0.get(path).copied().unwrap_or(0)
        }
        fn mastered(&self, path: &str) -> bool {
            self.1.contains(path)
        }
    }

    fn catalog() -> FoundryCatalog {
        let rows = serde_json::json!([
            {"uniqueName": "/Lotus/Powersuits/Ninja/AshPrime", "name": "Ash Prime", "category": "Warframes",
             "isPrime": true, "vaulted": true, "masterable": true, "buildPrice": 25000,
             "components": [
                {"uniqueName": "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeBlueprint", "name": "Blueprint", "itemCount": 1, "tradable": true,
                 "drops": [{"location": "Lith S3 Relic", "type": "Ash Prime Blueprint", "chance": 11}]},
                {"uniqueName": "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeChassisComponent", "name": "Chassis", "itemCount": 1, "tradable": true,
                 "drops": [{"location": "Axi B1 Relic", "type": "Ash Prime Chassis Blueprint", "chance": 11},
                           {"location": "Axi B1 Relic (Radiant)", "type": "Ash Prime Chassis Blueprint", "chance": 20}]},
                {"uniqueName": "/Lotus/Types/Items/MiscItems/OrokinCell", "name": "Orokin Cell", "itemCount": 1, "tradable": false}
             ]},
            {"uniqueName": "/Lotus/Weapons/Tenno/Akimbo/AkBroncoPrime", "name": "Akbronco Prime", "category": "Secondary",
             "isPrime": true, "masterable": true,
             "components": [
                {"uniqueName": "/Lotus/Weapons/Tenno/Pistol/BroncoPrime", "name": "Bronco Prime", "itemCount": 1},
                {"uniqueName": "/Lotus/Weapons/Tenno/Pistol/BroncoPrime", "name": "Bronco Prime", "itemCount": 1},
                {"uniqueName": "/Lotus/Types/Recipes/Weapons/AkBroncoPrimeBlueprint", "name": "Blueprint", "itemCount": 1,
                 "drops": [{"location": "Venus/Somewhere, Rotation A", "chance": 5}]}
             ]},
            {"uniqueName": "/Lotus/Weapons/Tenno/Pistol/BroncoPrime", "name": "Bronco Prime", "category": "Secondary",
             "masterable": true, "components": [{"uniqueName": "/Lotus/Types/Recipes/Weapons/BroncoPrimeBlueprint", "name": "Blueprint"}]},
            {"uniqueName": "/Lotus/Skins/Thing", "name": "Not Gear", "category": "Skins", "masterable": false}
        ]);
        FoundryCatalog::from_wfcd_json(&serde_json::to_vec(&rows).unwrap()).unwrap()
    }

    #[test]
    fn reads_what_each_build_takes_and_what_is_missing() {
        let held = Held(
            [
                ("/Lotus/Types/Recipes/WarframeRecipes/AshPrimeBlueprint", 1),
                // An unbuilt part blueprint counts towards the part.
                (
                    "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeChassisBlueprint",
                    1,
                ),
                ("/Lotus/Weapons/Tenno/Pistol/BroncoPrime", 1),
            ]
            .into_iter()
            .collect(),
            ["/Lotus/Powersuits/Ninja/AshPrime"].into_iter().collect(),
        );
        let items = catalog().status(&held, None);
        assert_eq!(items.len(), 3, "skins and other non-gear are left out");
        assert!(items.iter().all(|item| item.craftable));
        let ash = items.iter().find(|item| item.name == "Ash Prime").unwrap();
        assert!(ash.mastered && !ash.owned && ash.vaulted);
        assert_eq!(ash.tab, "warframe");
        assert_eq!((ash.missing_parts, ash.missing_resources), (0, 1));
        assert!(!ash.ready);
        assert_eq!(ash.components[1].role, ComponentRole::Part);
        assert_eq!(ash.components.last().unwrap().role, ComponentRole::Resource);

        let akbronco = items
            .iter()
            .find(|item| item.name == "Akbronco Prime")
            .unwrap();
        let bronco = akbronco
            .components
            .iter()
            .find(|c| c.role == ComponentRole::Item)
            .unwrap();
        assert_eq!(
            (bronco.needed, bronco.held),
            (2, 1),
            "repeated entries are summed"
        );
        assert_eq!(akbronco.missing_parts, 2);
    }

    #[test]
    fn groups_relic_drops_by_relic_and_keeps_mission_drops() {
        let sources = catalog()
            .sources("/Lotus/Powersuits/Ninja/AshPrime")
            .unwrap();
        let chassis = &sources[1];
        assert_eq!(
            chassis.market_name.as_deref(),
            Some("Ash Prime Chassis Blueprint")
        );
        assert_eq!(chassis.relics.len(), 1);
        assert_eq!(chassis.relics[0].relic, "Axi B1");
        assert_eq!(chassis.relics[0].chances, [11.0, 0.0, 0.0, 20.0]);
        let akbronco = catalog()
            .sources("/Lotus/Weapons/Tenno/Akimbo/AkBroncoPrime")
            .unwrap();
        let blueprint = akbronco.iter().find(|c| c.name == "Blueprint").unwrap();
        assert_eq!(
            blueprint.missions[0].location,
            "Venus/Somewhere, Rotation A"
        );
    }

    #[test]
    fn an_unbuilt_part_needs_its_own_resources_and_totals_sum_them() {
        let recipes = PartRecipes::from_export(
            &serde_json::to_vec(&serde_json::json!({
                "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeChassisBlueprint": {
                    "resultType": "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeChassisComponent",
                    "buildPrice": 15000,
                    "ingredients": [
                        {"ItemType": "/Lotus/Types/Items/MiscItems/Rubedo", "ItemCount": 400},
                        {"ItemType": "/Lotus/Types/Items/MiscItems/OrokinCell", "ItemCount": 2}
                    ]
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let blueprint_only = Held(
            [
                (
                    "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeChassisBlueprint",
                    1,
                ),
                ("/Lotus/Types/Items/MiscItems/Rubedo", 500),
                ("/Lotus/Types/Items/MiscItems/OrokinCell", 2),
            ]
            .into_iter()
            .collect(),
            BTreeSet::new(),
        );
        let items = catalog().status(&blueprint_only, Some(&recipes));
        let ash = items.iter().find(|item| item.name == "Ash Prime").unwrap();
        let chassis = ash.components.iter().find(|c| c.name == "Chassis").unwrap();
        let recipe = chassis.recipe.as_ref().unwrap();
        assert_eq!(recipe.built, 0);
        assert_eq!(recipe.ingredients[0].needed, 400);
        // The main build's Orokin Cell and the chassis's two share one total: 3 needed, 2 held.
        let cells = ash
            .total_resources
            .iter()
            .find(|r| r.path.ends_with("OrokinCell"))
            .unwrap();
        assert_eq!((cells.needed, cells.held), (3, 2));
        assert_eq!(ash.total_credits, 25000 + 15000);
        assert!(!ash.ready);

        let built = Held(
            [(
                "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeChassisComponent",
                1,
            )]
            .into_iter()
            .collect(),
            BTreeSet::new(),
        );
        let items = catalog().status(&built, Some(&recipes));
        let ash = items.iter().find(|item| item.name == "Ash Prime").unwrap();
        let chassis = ash.components.iter().find(|c| c.name == "Chassis").unwrap();
        assert_eq!(chassis.recipe.as_ref().unwrap().ingredients[0].needed, 0);
        assert!(
            ash.total_resources
                .iter()
                .all(|r| !r.path.ends_with("Rubedo"))
        );
        assert_eq!(ash.total_credits, 25000);
    }
}
