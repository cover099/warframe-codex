//! The Relics tab: every relic held, valued to open at each refinement, and planned against the
//! Prime parts the account still needs for mastery.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use serde::Serialize;
use tauri::State;
use warframe_acquisition::{
    CatalogIndex, Holdings, MasteryEvidence, MasteryFacts, MasteryLedger, RelicReward, RelicTable,
    RelicValue, is_founders_exclusive,
};
use warframe_domain::{Category, MasteryMark};

use crate::SharedRuntime;

const RELIC_FILE: &str = "catalog/relic-generation.json";

/// The parsed relic table, kept until the file changes.
type TableCache = Mutex<Option<(SystemTime, Arc<RelicTable>)>>;
static TABLE: TableCache = Mutex::new(None);

fn table(app_data: &Path) -> Option<Arc<RelicTable>> {
    let path = app_data.join(RELIC_FILE);
    let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
    let mut cache = TABLE.lock().ok()?;
    if let Some((stamp, table)) = cache.as_ref()
        && *stamp == modified
    {
        return Some(Arc::clone(table));
    }
    let parsed = match RelicTable::from_wfcd_json(&fs::read(&path).ok()?) {
        Ok(table) if !table.is_empty() => Arc::new(table),
        Ok(_) => return None,
        Err(error) => {
            log::warn!("relics: relic table unreadable: {error}");
            return None;
        }
    };
    *cache = Some((modified, Arc::clone(&parsed)));
    Some(parsed)
}

#[derive(Serialize)]
pub struct RelicsView {
    /// False before the relic table has been downloaded.
    table_ready: bool,
    /// False before the daily prices have loaded: every average reads 0 until then.
    prices_ready: bool,
    /// The date of the trades the prices come from.
    prices_date: Option<String>,
    /// Where the planner's needs come from: "live" (this run's inventory sync), "saved" (the
    /// saved collection, so a build started since may still read as needed) or "none" (no
    /// catalogue or no collection, so no reward is marked).
    mastery: &'static str,
    relics: Vec<PlannedRelic>,
}

/// What a reward means to the account's mastery. Serialised as the reward's `mastery_state`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MasteryState {
    /// A part of a Prime the account has not mastered, built or queued, with copies short.
    Needed,
    /// The Prime is built or in the foundry, or enough copies of this part are already held.
    Owned,
    Mastered,
}

/// The planner's verdict on one reward name.
#[derive(Clone, Debug, PartialEq)]
pub struct RewardNeed {
    state: MasteryState,
    /// The unmastered Prime this part goes towards, only while it is needed: "Wisp Prime".
    needed_for: Option<String>,
    /// Copies of this slot still short, only while it is needed.
    missing: Option<u32>,
}

impl RewardNeed {
    const fn settled(state: MasteryState) -> Self {
        Self {
            state,
            needed_for: None,
            missing: None,
        }
    }
}

/// Decide what a reward's mastery mark means for planning. `None` for a reward that is no part
/// of a masterable Prime (Forma), and while the mark cannot say (no evidence).
///
/// A chain mark (Bronco Prime parts while Akbronco Prime waits on a second Bronco) names the
/// consumer: that is the unmastered Prime the run works towards. An unowned Founders exclusive
/// is not needed while the player hides them, since the account cannot build it.
pub fn reward_need(
    catalog: &CatalogIndex,
    reward_name: &str,
    mark: Option<MasteryMark>,
    hide_founders: bool,
) -> Option<RewardNeed> {
    match mark? {
        MasteryMark::Unknown => None,
        MasteryMark::Mastered => Some(RewardNeed::settled(MasteryState::Mastered)),
        MasteryMark::Built { .. } | MasteryMark::InFoundry => {
            Some(RewardNeed::settled(MasteryState::Owned))
        }
        MasteryMark::Unmastered { missing: false, .. } => {
            Some(RewardNeed::settled(MasteryState::Owned))
        }
        MasteryMark::Unmastered { subject, parts, .. } => {
            let (recipe, _) = catalog.part_parent(catalog.part_path_for_reward(reward_name)?)?;
            let target = match subject.as_deref() {
                None => (recipe.parent.as_str(), recipe.parent_name.clone()),
                Some(subject) => consumer_named(catalog, &recipe.parent, subject)
                    .unwrap_or_else(|| (recipe.parent.as_str(), format!("{subject} Prime"))),
            };
            if hide_founders && is_founders_exclusive(target.0) {
                return None;
            }
            let missing = parts
                .iter()
                .find(|slot| slot.this)
                .map(|slot| slot.uses.saturating_sub(slot.held))
                .filter(|short| *short > 0);
            Some(RewardNeed {
                state: MasteryState::Needed,
                needed_for: Some(target.1),
                missing,
            })
        }
    }
}

/// The consumer of `item` whose name, " Prime" trimmed the way a chain mark spells it, is
/// `subject`: its path and full name.
fn consumer_named<'a>(
    catalog: &'a CatalogIndex,
    item: &str,
    subject: &str,
) -> Option<(&'a str, String)> {
    catalog
        .consumers_of(item)
        .iter()
        .filter_map(|(consumer, _)| catalog.recipe(consumer))
        .find(|recipe| {
            recipe
                .parent_name
                .strip_suffix(" Prime")
                .unwrap_or(&recipe.parent_name)
                == subject
        })
        .map(|recipe| (recipe.parent.as_str(), recipe.parent_name.clone()))
}

/// One reward of a relic: every `RelicReward` field, plus what it means for mastery.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlannedReward {
    #[serde(flatten)]
    reward: RelicReward,
    needed_for: Option<String>,
    needed_missing: Option<u32>,
    mastery_state: Option<MasteryState>,
}

/// One relic held: every `RelicValue` field under the same name, with rewards marked, plus the
/// odds a single run drops a part still needed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlannedRelic {
    name: String,
    era: String,
    vaulted: bool,
    image_name: Option<String>,
    held: [u32; 4],
    platinum_per_run: [f64; 4],
    ducats_per_run: [f64; 4],
    refine_gain: f64,
    radshare: f64,
    unpriced: usize,
    rewards: Vec<PlannedReward>,
    /// Distinct reward names still needed for an unmastered Prime, most common first.
    needed_parts: Vec<String>,
    /// Percent chance one run drops any needed part, at Intact, Exceptional, Flawless, Radiant.
    needed_chance: [f64; 4],
    /// The best of `needed_chance` among the refinements held, intact when none is.
    needed_held_chance: f64,
    /// `needed_chance` at Radiant.
    needed_best_chance: f64,
}

/// Mark a valued relic's rewards with `need`, which answers per reward name.
pub fn plan_relic(
    relic: RelicValue,
    need: &mut impl FnMut(&str) -> Option<RewardNeed>,
) -> PlannedRelic {
    let rewards: Vec<PlannedReward> = relic
        .rewards
        .into_iter()
        .map(|reward| {
            let need = need(&reward.name);
            PlannedReward {
                needed_for: need.as_ref().and_then(|need| need.needed_for.clone()),
                needed_missing: need.as_ref().and_then(|need| need.missing),
                mastery_state: need.map(|need| need.state),
                reward,
            }
        })
        .collect();

    let mut needed_parts: Vec<String> = Vec::new();
    let mut needed_chance = [0.0; 4];
    for reward in rewards.iter().filter(|reward| reward.needed_for.is_some()) {
        if !needed_parts.contains(&reward.reward.name) {
            needed_parts.push(reward.reward.name.clone());
        }
        for (sum, chance) in needed_chance.iter_mut().zip(reward.reward.chances) {
            *sum += chance;
        }
    }
    let needed_held_chance = relic
        .held
        .iter()
        .zip(needed_chance)
        .filter(|(count, _)| **count > 0)
        .map(|(_, chance)| chance)
        .reduce(f64::max)
        .unwrap_or(needed_chance[0]);

    PlannedRelic {
        name: relic.name,
        era: relic.era,
        vaulted: relic.vaulted,
        image_name: relic.image_name,
        held: relic.held,
        platinum_per_run: relic.platinum_per_run,
        ducats_per_run: relic.ducats_per_run,
        refine_gain: relic.refine_gain,
        radshare: relic.radshare,
        unpriced: relic.unpriced,
        rewards,
        needed_parts,
        needed_chance,
        needed_held_chance,
        needed_best_chance: needed_chance[3],
    }
}

#[tauri::command]
pub async fn get_relics(state: State<'_, SharedRuntime>) -> Result<RelicsView, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let (app_data, collection, prices, catalog, live_view, hide_founders) = {
            let runtime = shared
                .lock()
                .map_err(|_| "application state is unavailable".to_owned())?;
            (
                runtime.app_data.clone(),
                runtime
                    .core
                    .collection_for_reconciliation()
                    .map_err(|error| error.to_string())?,
                runtime.core.collection_prices(),
                runtime.core.catalog(),
                runtime
                    .core
                    .mastery_view()
                    .ok()
                    .filter(|view| view.evidence() == MasteryEvidence::Live),
                runtime.preferences.hide_unowned_founders,
            )
        };
        let Some(table) = table(&app_data) else {
            return Ok(RelicsView {
                table_ready: false,
                prices_ready: prices.is_some(),
                prices_date: None,
                mastery: "none",
                relics: Vec::new(),
            });
        };
        let holdings: Vec<(String, u32)> = collection
            .entries()
            .filter(|entry| entry.item.category == Category::Relic && entry.quantity > 0)
            .map(|entry| (entry.item.id.as_str().to_owned(), entry.quantity))
            .collect();
        let ducat_table = catalog.as_ref().map(|catalog| catalog.ducat_table());
        // Each reward name is looked up once: the same parts recur across many relics, and the
        // catalogue lookup is a scan.
        let ducat_cache = Mutex::new(HashMap::<String, Option<u32>>::new());
        let ducats = |name: &str| -> Option<u32> {
            let (catalog, table) = (catalog.as_ref()?, ducat_table.as_ref()?);
            let mut cache = ducat_cache.lock().ok()?;
            *cache
                .entry(name.to_owned())
                .or_insert_with(|| table.get(catalog.part_path_for_reward(name)?))
        };
        let price = |name: &str| prices.as_ref().and_then(|prices| prices.price_for(name));
        let relics = table.value_holdings(
            holdings.iter().map(|(path, count)| (path.as_str(), *count)),
            price,
            ducats,
        );

        // Without this run's facts, the saved collection stands in for them. The rest of this
        // page already counts relics from it, and a planner that waits for a live sync says
        // nothing at all under an access mode that never reads the inventory. Foundry builds
        // are what it cannot see.
        let saved = Holdings::from_entries(collection.entries());
        let no_facts = MasteryFacts::default();
        let mastery = match (&catalog, &live_view) {
            (None, _) => "none",
            (Some(_), Some(_)) => "live",
            (Some(_), None) if !saved.is_empty() => "saved",
            (Some(_), None) => "none",
        };
        let mark = |name: &str| -> Option<MasteryMark> {
            match mastery {
                "live" => live_view.as_ref()?.reward_mark(name),
                "saved" => MasteryLedger::new(catalog.as_deref()?, &saved, Some(&no_facts))
                    .reward_mark(name),
                _ => None,
            }
        };
        let mut need_cache = HashMap::<String, Option<RewardNeed>>::new();
        let mut need = |name: &str| -> Option<RewardNeed> {
            need_cache
                .entry(name.to_owned())
                .or_insert_with(|| {
                    reward_need(catalog.as_deref()?, name, mark(name), hide_founders)
                })
                .clone()
        };
        Ok(RelicsView {
            table_ready: true,
            prices_ready: prices.is_some(),
            prices_date: prices.as_ref().map(|prices| prices.dump_date().to_owned()),
            mastery,
            relics: relics
                .into_iter()
                .map(|relic| plan_relic(relic, &mut need))
                .collect(),
        })
    })
    .await
    .map_err(|_| "relics task failed".to_owned())?
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const WISP: &str = "/Lotus/Powersuits/Wisp/WispPrime";
    const WISP_BP: &str = "/Lotus/Types/Recipes/WarframeRecipes/WispPrimeBlueprint";
    const WISP_CHASSIS: &str = "/Lotus/Types/Recipes/WarframeRecipes/WispPrimeChassisComponent";
    const WISP_CHASSIS_BP: &str = "/Lotus/Types/Recipes/WarframeRecipes/WispPrimeChassisBlueprint";
    const WISP_SYSTEMS: &str = "/Lotus/Types/Recipes/WarframeRecipes/WispPrimeSystemsComponent";
    const GUANDAO: &str = "/Lotus/Weapons/Tenno/Melee/Polearms/GuandaoPrime";
    const GUANDAO_BP: &str = "/Lotus/Types/Recipes/Weapons/GuandaoPrimeBlueprint";
    const GUANDAO_BLADE: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/GuandaoPrimeBlade";
    const BRONCO: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";
    const BRONCO_BP: &str = "/Lotus/Types/Recipes/Weapons/BroncoPrimeBlueprint";
    const BRONCO_BARREL: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/BroncoPrimeBarrel";
    const AKBRONCO: &str = "/Lotus/Weapons/Tenno/Pistol/AkbroncoPrime";
    const AKBRONCO_BP: &str = "/Lotus/Types/Recipes/Weapons/AkbroncoPrimeBlueprint";
    const LATO: &str = "/Lotus/Weapons/Tenno/Pistol/LatoPrime";
    const LATO_BARREL: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/LatoPrimeBarrel";
    const RELIC: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionWispA";

    fn catalog() -> CatalogIndex {
        let part = |path: &str, name: &str, count: u32| serde_json::json!({"uniqueName": path, "name": name, "itemCount": count, "tradable": true, "ducats": 45});
        let json = serde_json::json!([
            {"uniqueName": WISP, "name": "Wisp Prime", "category": "Warframes", "type": "Warframe",
             "masterable": true, "components": [
                part(WISP_BP, "Blueprint", 1), part(WISP_CHASSIS, "Chassis", 1),
                part(WISP_SYSTEMS, "Systems", 1)]},
            {"uniqueName": GUANDAO, "name": "Guandao Prime", "category": "Melee", "type": "Melee",
             "masterable": true, "components": [
                part(GUANDAO_BP, "Blueprint", 1), part(GUANDAO_BLADE, "Blade", 2)]},
            {"uniqueName": BRONCO, "name": "Bronco Prime", "category": "Secondary", "type": "Pistol",
             "masterable": true, "components": [
                part(BRONCO_BP, "Blueprint", 1), part(BRONCO_BARREL, "Barrel", 1)]},
            {"uniqueName": AKBRONCO, "name": "Akbronco Prime", "category": "Secondary", "type": "Pistol",
             "masterable": true, "components": [
                part(AKBRONCO_BP, "Blueprint", 1),
                {"uniqueName": BRONCO, "name": "Bronco Prime", "itemCount": 2, "tradable": false}]},
            {"uniqueName": LATO, "name": "Lato Prime", "category": "Secondary", "type": "Pistol",
             "masterable": true, "components": [part(LATO_BARREL, "Barrel", 1)]},
            {"uniqueName": "/Lotus/Types/Recipes/Components/FormaBlueprint", "name": "Forma Blueprint",
             "category": "Misc", "type": "Misc", "tradable": true}
        ]);
        CatalogIndex::from_wfcd_json(json.to_string().as_bytes()).expect("fixture parses")
    }

    fn holdings(quantity: &[(&str, u32)], mastered: &[&str]) -> Holdings {
        Holdings::from_parts(
            quantity
                .iter()
                .map(|(path, count)| ((*path).to_owned(), *count))
                .collect(),
            mastered.iter().map(|path| (*path).to_owned()).collect(),
        )
    }

    fn need_of(catalog: &CatalogIndex, held: &Holdings, name: &str) -> Option<RewardNeed> {
        let facts = MasteryFacts::from_parts(BTreeMap::new(), BTreeMap::new());
        let mark = MasteryLedger::new(catalog, held, Some(&facts)).reward_mark(name);
        reward_need(catalog, name, mark, true)
    }

    /// A relic with one reward per rarity tier worth testing, held intact and flawless.
    fn relic() -> RelicValue {
        let tiers = [
            ("Intact", "Bronze", [25.33, 11.0, 2.0]),
            ("Exceptional", "Silver", [23.33, 13.0, 4.0]),
            ("Flawless", "Gold", [20.0, 17.0, 6.0]),
            ("Radiant", "Platinum", [16.67, 20.0, 10.0]),
        ];
        let rows: Vec<_> = tiers
            .iter()
            .map(|(word, suffix, [common, uncommon, rare])| {
                serde_json::json!({
                    "uniqueName": format!("{RELIC}{suffix}"),
                    "name": format!("Axi W1 {word}"),
                    "rewards": [
                        {"chance": common, "item": {"name": "Forma Blueprint"}},
                        {"chance": common, "item": {"name": "Guandao Prime Blade"}},
                        {"chance": common, "item": {"name": "Bronco Prime Barrel"}},
                        {"chance": uncommon, "item": {"name": "Wisp Prime Systems Blueprint"}},
                        {"chance": uncommon, "item": {"name": "Lato Prime Barrel"}},
                        {"chance": rare, "item": {"name": "Wisp Prime Chassis Blueprint"}}
                    ]
                })
            })
            .collect();
        let table = RelicTable::from_wfcd_json(&serde_json::to_vec(&rows).unwrap()).unwrap();
        let held = [(format!("{RELIC}Bronze"), 2), (format!("{RELIC}Gold"), 1)];
        table
            .value_holdings(
                held.iter().map(|(path, count)| (path.as_str(), *count)),
                |_| Some(10),
                |_| None,
            )
            .remove(0)
    }

    fn plan(held: &Holdings) -> PlannedRelic {
        let catalog = catalog();
        plan_relic(relic(), &mut |name| need_of(&catalog, held, name))
    }

    fn reward<'a>(relic: &'a PlannedRelic, name: &str) -> &'a PlannedReward {
        relic
            .rewards
            .iter()
            .find(|reward| reward.reward.name == name)
            .expect("reward present")
    }

    #[test]
    fn a_part_of_an_unmastered_prime_is_needed_for_it() {
        let need = need_of(
            &catalog(),
            &holdings(&[], &[]),
            "Wisp Prime Chassis Blueprint",
        );
        assert_eq!(
            need,
            Some(RewardNeed {
                state: MasteryState::Needed,
                needed_for: Some("Wisp Prime".into()),
                missing: Some(1),
            })
        );
        let two_blades = need_of(
            &catalog(),
            &holdings(&[(GUANDAO_BLADE, 1)], &[]),
            "Guandao Prime Blade",
        );
        assert_eq!(
            two_blades.and_then(|need| need.missing),
            Some(1),
            "one of two Blades held"
        );
    }

    #[test]
    fn a_part_held_in_full_or_of_an_owned_or_mastered_prime_is_not_needed() {
        let catalog = catalog();
        let part_held = holdings(&[(WISP_CHASSIS_BP, 1)], &[]);
        assert_eq!(
            need_of(&catalog, &part_held, "Wisp Prime Chassis Blueprint"),
            Some(RewardNeed::settled(MasteryState::Owned))
        );
        let crafted = holdings(&[(WISP_CHASSIS, 1)], &[]);
        assert_eq!(
            need_of(&catalog, &crafted, "Wisp Prime Chassis Blueprint").map(|need| need.state),
            Some(MasteryState::Owned),
            "a crafted Chassis answers for its blueprint"
        );
        let built = holdings(&[(WISP, 1)], &[]);
        assert_eq!(
            need_of(&catalog, &built, "Wisp Prime Chassis Blueprint").map(|need| need.state),
            Some(MasteryState::Owned)
        );
        let mastered = holdings(&[], &[WISP]);
        assert_eq!(
            need_of(&catalog, &mastered, "Wisp Prime Chassis Blueprint").map(|need| need.state),
            Some(MasteryState::Mastered)
        );
        assert_eq!(need_of(&catalog, &mastered, "Forma Blueprint"), None);
    }

    #[test]
    fn a_chain_part_is_needed_for_the_prime_that_consumes_it() {
        // Bronco Prime is mastered and built once; Akbronco Prime still takes two.
        let held = holdings(&[(BRONCO, 1)], &[BRONCO]);
        let need = need_of(&catalog(), &held, "Bronco Prime Barrel").expect("a chain need");
        assert_eq!(need.state, MasteryState::Needed);
        assert_eq!(need.needed_for.as_deref(), Some("Akbronco Prime"));
        assert_eq!(need.missing, Some(1));
    }

    #[test]
    fn an_unowned_founders_exclusive_is_needed_only_when_shown() {
        let catalog = catalog();
        let facts = MasteryFacts::default();
        let none = holdings(&[], &[]);
        let mark =
            || MasteryLedger::new(&catalog, &none, Some(&facts)).reward_mark("Lato Prime Barrel");
        assert_eq!(
            reward_need(&catalog, "Lato Prime Barrel", mark(), true),
            None
        );
        assert_eq!(
            reward_need(&catalog, "Lato Prime Barrel", mark(), false)
                .and_then(|need| need.needed_for),
            Some("Lato Prime".into())
        );
    }

    #[test]
    fn no_mark_or_an_unknown_mark_says_nothing() {
        let catalog = catalog();
        assert_eq!(
            reward_need(&catalog, "Wisp Prime Chassis Blueprint", None, true),
            None
        );
        assert_eq!(
            reward_need(
                &catalog,
                "Wisp Prime Chassis Blueprint",
                Some(MasteryMark::Unknown),
                true
            ),
            None
        );
    }

    #[test]
    fn needed_chance_sums_the_needed_rewards_at_each_refinement() {
        // Needed: Guandao Blade (common), Wisp Systems (uncommon), Wisp Chassis (rare).
        // Not needed: Forma, Bronco (mastered, nothing consumes a second), Lato (hidden Founders).
        let held = holdings(&[(BRONCO, 1), (AKBRONCO, 1)], &[BRONCO, AKBRONCO]);
        let relic = plan(&held);
        assert_eq!(
            relic.needed_parts,
            [
                "Guandao Prime Blade",
                "Wisp Prime Systems Blueprint",
                "Wisp Prime Chassis Blueprint"
            ]
        );
        let expected = [
            25.33 + 11.0 + 2.0,
            23.33 + 13.0 + 4.0,
            20.0 + 17.0 + 6.0,
            16.67 + 20.0 + 10.0,
        ];
        for (got, want) in relic.needed_chance.iter().zip(expected) {
            assert!((got - want).abs() < 1e-9, "{got} vs {want}");
        }
        assert!((relic.needed_best_chance - expected[3]).abs() < 1e-9);
        // Held at Intact and Flawless: the flawless odds are the best the player can run.
        assert!((relic.needed_held_chance - expected[2]).abs() < 1e-9);

        let blade = reward(&relic, "Guandao Prime Blade");
        assert_eq!(blade.needed_for.as_deref(), Some("Guandao Prime"));
        assert_eq!(blade.needed_missing, Some(2));
        assert_eq!(blade.mastery_state, Some(MasteryState::Needed));
        let bronco = reward(&relic, "Bronco Prime Barrel");
        assert_eq!(bronco.mastery_state, Some(MasteryState::Mastered));
        assert_eq!(bronco.needed_for, None);
        assert_eq!(reward(&relic, "Forma Blueprint").mastery_state, None);
    }

    #[test]
    fn a_relic_with_nothing_needed_reads_zero() {
        let everything = holdings(&[], &[WISP, GUANDAO, BRONCO, AKBRONCO, LATO]);
        let relic = plan(&everything);
        assert!(relic.needed_parts.is_empty());
        assert_eq!(relic.needed_chance, [0.0; 4]);
        assert_eq!(relic.needed_held_chance, 0.0);
    }

    #[test]
    fn needed_held_chance_falls_back_to_intact_when_no_refinement_is_held() {
        let catalog = catalog();
        let none = holdings(&[], &[]);
        let mut value = relic();
        value.held = [0; 4];
        let relic = plan_relic(value, &mut |name| {
            (name == "Wisp Prime Chassis Blueprint")
                .then(|| need_of(&catalog, &none, name))
                .flatten()
        });
        assert_eq!(relic.needed_chance, [2.0, 4.0, 6.0, 10.0]);
        assert_eq!(relic.needed_held_chance, 2.0);
    }

    #[test]
    fn serialises_every_relic_value_field_unchanged() {
        let value = serde_json::to_value(relic()).unwrap();
        let planned = serde_json::to_value(plan(&holdings(&[], &[]))).unwrap();
        for (key, field) in value.as_object().unwrap() {
            if key == "rewards" {
                continue;
            }
            assert_eq!(planned.get(key), Some(field), "relic field {key}");
        }
        for (old, new) in value["rewards"]
            .as_array()
            .unwrap()
            .iter()
            .zip(planned["rewards"].as_array().unwrap())
        {
            for (key, field) in old.as_object().unwrap() {
                assert_eq!(new.get(key), Some(field), "reward field {key}");
            }
        }
        let chassis = planned["rewards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|reward| reward["name"] == "Wisp Prime Chassis Blueprint")
            .unwrap();
        assert_eq!(chassis["mastery_state"], "needed");
        assert_eq!(chassis["needed_for"], "Wisp Prime");
        assert!(planned["needed_chance"].is_array());
    }
}
