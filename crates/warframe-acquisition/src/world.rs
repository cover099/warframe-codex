//! Live timers (open-world cycles, Baro, Varzia, sortie, fissures) from warframestat.us, the public
//! WFCD world-state API. Nothing here talks to the game or to DE.

use std::{io::Read, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const WORLD_STATE_URL: &str = "https://api.warframestat.us/pc/?language=en";
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Cycle {
    /// "Earth", "Orb Vallis" …
    pub place: String,
    /// "Cetus cycle", "Venus" …
    pub detail: String,
    /// "Night", "Cold", "Vome", "Grineer", "Joy" …
    pub state: String,
    /// What comes next, when it is a simple two-way cycle.
    pub next: Option<String>,
    pub ends: i64,
}

/// One offer in a trader's stock. The first three fields come from the world state; the rest are
/// what the app knows about the account and the market, filled in after parsing and left at their
/// defaults here.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TraderItem {
    /// "Prisma Gorgon", "Primed Continuity" …
    pub item: String,
    /// The world state's store path, "/Lotus/StoreItems/Weapons/…", where it gives one.
    #[serde(default)]
    pub unique_name: Option<String>,
    pub ducats: u32,
    pub credits: u64,
    /// Copies held, every rank together.
    #[serde(default)]
    pub owned: u32,
    #[serde(default)]
    pub mastered: bool,
    /// Whether the item earns mastery at all: weapons, Sentinels; not mods or cosmetics.
    #[serde(default)]
    pub masterable: bool,
    /// What it sells for on warframe.market, where it is traded.
    #[serde(default)]
    pub platinum: Option<u32>,
    #[serde(default)]
    pub plat_per_ducat: Option<f64>,
}

impl TraderItem {
    /// The catalog path the store path names: the world state lists what the market sells, which
    /// is the item's own path with `/StoreItems` added.
    pub fn catalog_path(&self) -> Option<String> {
        let path = self.unique_name.as_deref()?;
        Some(
            path.strip_prefix("/Lotus/StoreItems/")
                .map_or_else(|| path.to_owned(), |rest| format!("/Lotus/{rest}")),
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Trader {
    pub name: String,
    pub location: String,
    pub arrives: i64,
    pub leaves: i64,
    /// What the trader is selling. Empty while Baro is away: the world state lists stock only
    /// during a visit.
    #[serde(default)]
    pub inventory: Vec<TraderItem>,
    /// Whether `owned` and `mastered` were read against a synced collection. False before one, so
    /// "not owned" is not claimed for an account the app has not seen.
    #[serde(default)]
    pub holdings_known: bool,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Fissure {
    pub node: String,
    pub mission: String,
    pub enemy: String,
    pub tier: String,
    pub tier_num: i64,
    pub ends: i64,
    pub storm: bool,
    pub hard: bool,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Reset {
    pub name: String,
    pub detail: Option<String>,
    pub ends: i64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct NightwaveAct {
    pub id: String,
    pub title: String,
    pub desc: String,
    pub standing: u32,
    pub daily: bool,
    pub elite: bool,
    pub ends: i64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct WorldAlert {
    pub id: String,
    pub node: String,
    pub mission: String,
    pub faction: String,
    pub reward: String,
    pub ends: i64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Invasion {
    pub id: String,
    pub node: String,
    pub desc: String,
    pub attacking_faction: String,
    pub defending_faction: String,
    pub attacker_reward: Option<String>,
    pub defender_reward: Option<String>,
    pub vs_infestation: bool,
    pub completion: f64,
    /// True when either side rewards a Catalyst, Reactor, Forma, or Exilus Adapter.
    pub notable: bool,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct SortieMission {
    pub node: String,
    pub mission: String,
    pub modifier: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct SortieInfo {
    pub boss: String,
    pub faction: String,
    pub ends: i64,
    pub missions: Vec<SortieMission>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct WorldTimers {
    pub cycles: Vec<Cycle>,
    pub baro: Option<Trader>,
    pub varzia: Option<Trader>,
    pub resets: Vec<Reset>,
    pub fissures: Vec<Fissure>,
    /// Active special Alerts (e.g. Gift of the Lotus).
    #[serde(default)]
    pub alerts: Vec<WorldAlert>,
    /// Active Invasions, notable (Catalyst/Reactor/Forma/Exilus) first.
    #[serde(default)]
    pub invasions: Vec<Invasion>,
    /// Today's Sortie boss, faction, and 3 missions.
    #[serde(default)]
    pub sortie: Option<SortieInfo>,
    /// This week's Archon Hunt boss, faction, and 3 missions.
    #[serde(default)]
    pub archon_hunt: Option<SortieInfo>,
    /// The live Archon hunt's id, which the inventory names once its reward is collected.
    #[serde(default)]
    pub archon_hunt_id: Option<String>,
    /// This week's Nightwave weekly and elite acts, lowercased without the id's timestamp:
    /// `seasonweeklyshotgunoffense`, as the inventory's challenge history spells them.
    #[serde(default)]
    pub nightwave_weeklies: Vec<String>,
    /// Live Nightwave acts (Elite Weekly, Weekly, Daily) for the Weekly checklist viewer.
    #[serde(default)]
    pub nightwave_acts: Vec<NightwaveAct>,
}

pub fn fetch_world_state() -> Result<Vec<u8>, String> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!(
            "TennoScope-Local/",
            env!("CARGO_PKG_VERSION"),
            " (personal Warframe companion)"
        ))
        .build()
        .map_err(|error| error.to_string())?
        .get(WORLD_STATE_URL)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let mut body = Vec::new();
    response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_BYTES {
        return Err("world state is larger than expected".to_owned());
    }
    Ok(body)
}

/// "2026-11-19T11:37:00.000Z" → unix seconds.
pub fn iso_unix(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn time(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(Value::as_str)
        .and_then(iso_unix)
        .unwrap_or(0)
}

fn title(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn cycle(
    root: &Value,
    key: &str,
    place: &str,
    detail: &str,
    pair: Option<(&str, &str)>,
) -> Option<Cycle> {
    let value = root.get(key)?;
    let state = text(value, "state");
    if state.is_empty() {
        return None;
    }
    let next = pair.map(|(a, b)| title(if state.eq_ignore_ascii_case(a) { b } else { a }));
    Some(Cycle {
        place: place.into(),
        detail: detail.into(),
        state: title(&state),
        next,
        ends: time(value, "expiry"),
    })
}

fn trader_item(value: &Value) -> Option<TraderItem> {
    let item = text(value, "item").trim().to_owned();
    if item.is_empty() {
        return None;
    }
    let number = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    Some(TraderItem {
        item,
        unique_name: Some(text(value, "uniqueName")).filter(|path| !path.is_empty()),
        ducats: u32::try_from(number("ducats")).unwrap_or(u32::MAX),
        credits: number("credits"),
        ..TraderItem::default()
    })
}

fn trader(value: Option<&Value>) -> Option<Trader> {
    let value = value.filter(|value| value.is_object())?;
    Some(Trader {
        name: text(value, "character"),
        location: text(value, "location"),
        arrives: time(value, "activation"),
        leaves: time(value, "expiry"),
        inventory: value
            .get("inventory")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(trader_item)
            .collect(),
        holdings_known: false,
    })
}

pub fn parse_world(bytes: &[u8]) -> Result<WorldTimers, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let cycles = [
        cycle(
            &root,
            "cetusCycle",
            "Earth",
            "Cetus cycle",
            Some(("day", "night")),
        ),
        cycle(
            &root,
            "vallisCycle",
            "Orb Vallis",
            "Venus",
            Some(("warm", "cold")),
        ),
        cycle(
            &root,
            "cambionCycle",
            "Cambion Drift",
            "Deimos",
            Some(("fass", "vome")),
        ),
        cycle(
            &root,
            "zarimanCycle",
            "Zariman",
            "Faction control",
            Some(("grineer", "corpus")),
        ),
        cycle(&root, "duviriCycle", "Duviri", "Spiral", None),
    ]
    .into_iter()
    .flatten()
    .collect();

    let mut resets = Vec::new();
    if let Some(sortie) = root.get("sortie") {
        resets.push(Reset {
            name: "Sortie".into(),
            detail: None,
            ends: time(sortie, "expiry"),
        });
    }
    if let Some(hunt) = root.get("archonHunt") {
        let boss = text(hunt, "boss");
        resets.push(Reset {
            name: "Archon hunt".into(),
            detail: (!boss.is_empty()).then_some(boss),
            ends: time(hunt, "expiry"),
        });
    }
    if let Some(path) = root.get("steelPath") {
        let reward = path
            .pointer("/currentReward/name")
            .and_then(Value::as_str)
            .map(str::to_owned);
        resets.push(Reset {
            name: "Teshin's weekly".into(),
            detail: reward,
            ends: time(path, "expiry"),
        });
    }
    if let Some(wave) = root.get("nightwave").filter(|wave| !wave.is_null()) {
        let ends = time(wave, "expiry");
        if ends > 0 {
            resets.push(Reset {
                name: "Nightwave season".into(),
                detail: None,
                ends,
            });
        }
    }

    let mut fissures: Vec<Fissure> = root
        .get("fissures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|fissure| {
            !fissure
                .get("expired")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .map(|fissure| Fissure {
            node: text(fissure, "node"),
            mission: text(fissure, "missionType"),
            enemy: text(fissure, "enemy"),
            tier: text(fissure, "tier"),
            tier_num: fissure.get("tierNum").and_then(Value::as_i64).unwrap_or(0),
            ends: time(fissure, "expiry"),
            storm: fissure
                .get("isStorm")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            hard: fissure
                .get("isHard")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
        .collect();
    fissures.sort_by(|a, b| a.tier_num.cmp(&b.tier_num).then(a.ends.cmp(&b.ends)));

    Ok(WorldTimers {
        cycles,
        baro: trader(root.get("voidTrader")),
        varzia: trader(root.get("vaultTrader")),
        resets,
        fissures,
        alerts: parse_alerts(&root),
        invasions: parse_invasions(&root),
        sortie: parse_sortie(root.get("sortie"), "variants"),
        archon_hunt: parse_sortie(root.get("archonHunt"), "missions"),
        archon_hunt_id: root
            .get("archonHunt")
            .and_then(|hunt| hunt.get("id"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        nightwave_weeklies: nightwave_weeklies(&root),
        nightwave_acts: nightwave_acts(&root),
    })
}

fn non_empty_text(value: &Value, key: &str) -> Option<String> {
    let s = text(value, key);
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn reward_string(value: Option<&Value>) -> Option<String> {
    let reward = value?;
    if let Some(s) = non_empty_text(reward, "asString") {
        return Some(s);
    }
    if let Some(s) = non_empty_text(reward, "itemString") {
        return Some(s);
    }
    None
}

fn is_notable_reward(reward: Option<&str>) -> bool {
    let Some(text) = reward else {
        return false;
    };
    let lower = text.to_lowercase();
    ["orokin catalyst", "orokin reactor", "forma", "exilus"]
        .iter()
        .any(|needle| lower.contains(needle))
}

fn parse_alerts(root: &Value) -> Vec<WorldAlert> {
    let mut alerts: Vec<WorldAlert> = root
        .get("alerts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|alert| {
            !alert
                .get("expired")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|alert| {
            let mission = alert.get("mission")?;
            let node = non_empty_text(mission, "node")?;
            let reward = reward_string(mission.get("reward"))?;
            let id = non_empty_text(alert, "id").unwrap_or_else(|| format!("{node}:{reward}"));
            Some(WorldAlert {
                id,
                node,
                mission: text(mission, "type"),
                faction: text(mission, "faction"),
                reward,
                ends: time(alert, "expiry"),
            })
        })
        .collect();
    alerts.sort_by(|a, b| a.ends.cmp(&b.ends).then(a.node.cmp(&b.node)));
    alerts
}

fn parse_invasions(root: &Value) -> Vec<Invasion> {
    let mut invasions: Vec<Invasion> = root
        .get("invasions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|inv| {
            !inv.get("completed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|inv| {
            let node = non_empty_text(inv, "node")?;
            let attacker_reward = reward_string(inv.get("attackerReward"));
            let defender_reward = reward_string(inv.get("defenderReward"));
            if attacker_reward.is_none() && defender_reward.is_none() {
                return None;
            }
            let notable = is_notable_reward(attacker_reward.as_deref())
                || is_notable_reward(defender_reward.as_deref());
            let id = non_empty_text(inv, "id").unwrap_or_else(|| {
                format!(
                    "{node}:{}:{}",
                    attacker_reward.as_deref().unwrap_or(""),
                    defender_reward.as_deref().unwrap_or("")
                )
            });
            let completion = inv
                .get("completion")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .clamp(0.0, 100.0);
            Some(Invasion {
                id,
                node,
                desc: text(inv, "desc"),
                attacking_faction: text(inv, "attackingFaction"),
                defending_faction: text(inv, "defendingFaction"),
                attacker_reward,
                defender_reward,
                vs_infestation: inv
                    .get("vsInfestation")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                completion,
                notable,
            })
        })
        .collect();
    invasions.sort_by(|a, b| b.notable.cmp(&a.notable).then(a.node.cmp(&b.node)));
    invasions
}

fn parse_sortie(value: Option<&Value>, list_key: &str) -> Option<SortieInfo> {
    let value = value.filter(|v| v.is_object())?;
    let boss = non_empty_text(value, "boss")?;
    let missions: Vec<SortieMission> = value
        .get(list_key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let node = non_empty_text(entry, "node")?;
            let mission = non_empty_text(entry, "missionType")
                .or_else(|| non_empty_text(entry, "type"))
                .unwrap_or_default();
            let modifier = non_empty_text(entry, "modifier");
            Some(SortieMission {
                node,
                mission,
                modifier,
            })
        })
        .collect();
    if missions.is_empty() {
        return None;
    }
    Some(SortieInfo {
        boss,
        faction: text(value, "faction"),
        ends: time(value, "expiry"),
        missions,
    })
}

fn nightwave_acts(root: &Value) -> Vec<NightwaveAct> {
    let mut acts: Vec<NightwaveAct> = root
        .get("nightwave")
        .and_then(|wave| wave.get("activeChallenges"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|act| {
            let id = text(act, "id").trim().to_owned();
            let title = text(act, "title").trim().to_owned();
            if id.is_empty() || title.is_empty() {
                return None;
            }
            let standing = act
                .get("reputation")
                .and_then(Value::as_u64)
                .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
            Some(NightwaveAct {
                id,
                title,
                desc: text(act, "desc").trim().to_owned(),
                standing,
                daily: act.get("isDaily").and_then(Value::as_bool).unwrap_or(false),
                elite: act.get("isElite").and_then(Value::as_bool).unwrap_or(false),
                ends: time(act, "expiry"),
            })
        })
        .collect();
    // Elite weeklies first, then standard weeklies, then dailies; soonest expiry first within each.
    acts.sort_by(|a, b| {
        let rank = |act: &NightwaveAct| match (act.daily, act.elite) {
            (false, true) => 0u8,
            (false, false) => 1u8,
            (true, _) => 2u8,
        };
        rank(a)
            .cmp(&rank(b))
            .then(a.ends.cmp(&b.ends))
            .then(a.title.cmp(&b.title))
    });
    acts
}

/// `"1796601600000seasonweeklyshotgunoffense"` → `"seasonweeklyshotgunoffense"`, for every act
/// that is not a daily.
fn nightwave_weeklies(root: &Value) -> Vec<String> {
    let mut weeklies: Vec<String> = Vec::new();
    for act in root
        .get("nightwave")
        .and_then(|wave| wave.get("activeChallenges"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|act| act.get("isDaily").and_then(Value::as_bool) != Some(true))
    {
        let Some(id) = act.get("id").and_then(Value::as_str) else {
            continue;
        };
        let tag = id
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .to_lowercase();
        if !tag.is_empty() && !weeklies.contains(&tag) {
            weeklies.push(tag);
        }
    }
    weeklies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_iso_times() {
        assert_eq!(iso_unix("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(iso_unix("2026-11-19T11:37:00.000Z"), Some(1_795_088_220));
    }

    #[test]
    fn parses_cycles_traders_and_fissures() {
        let json = br#"{
          "cetusCycle": {"state": "night", "expiry": "2026-11-19T11:37:00.000Z"},
          "vallisCycle": {"state": "cold", "expiry": "2026-11-19T11:20:08.000Z"},
          "voidTrader": {"character": "Baro Ki'Teer", "location": "Strata Relay (Earth)", "activation": "2026-11-27T14:00:00.000Z", "expiry": "2026-11-29T14:00:00.000Z"},
          "steelPath": {"currentReward": {"name": "50,000 Kuva"}, "expiry": "2026-11-22T23:59:59.000Z"},
          "fissures": [
            {"node": "B", "missionType": "Survival", "enemy": "Corpus", "tier": "Axi", "tierNum": 4, "expiry": "2026-11-19T12:00:00.000Z"},
            {"node": "A", "missionType": "Capture", "enemy": "Grineer", "tier": "Lith", "tierNum": 1, "expiry": "2026-11-19T12:00:00.000Z", "isHard": true},
            {"node": "C", "tier": "Meso", "tierNum": 2, "expired": true}
          ]
        }"#;
        let world = parse_world(json).unwrap();
        assert_eq!(world.cycles.len(), 2);
        assert_eq!(world.cycles[0].state, "Night");
        assert_eq!(world.cycles[0].next.as_deref(), Some("Day"));
        assert_eq!(world.baro.unwrap().name, "Baro Ki'Teer");
        assert_eq!(world.resets[0].detail.as_deref(), Some("50,000 Kuva"));
        assert_eq!(
            world
                .fissures
                .iter()
                .map(|f| f.node.as_str())
                .collect::<Vec<_>>(),
            ["A", "B"]
        );
        assert!(world.fissures[0].hard);
    }

    #[test]
    fn parses_baro_stock() {
        let json = br#"{
          "voidTrader": {
            "character": "Baro Ki'Teer", "location": "Larunda Relay (Mercury)",
            "activation": "2026-11-27T14:00:00.000Z", "expiry": "2026-11-29T14:00:00.000Z",
            "inventory": [
              {"uniqueName": "/Lotus/StoreItems/Weapons/VoidTrader/PrismaGorgon", "item": "Prisma Gorgon", "ducats": 600, "credits": 250000},
              {"item": "Primed Continuity", "ducats": 350, "credits": 110000},
              {"item": "  ", "ducats": 100, "credits": 1000},
              {"ducats": 100, "credits": 1000},
              {"item": "Void Surplus", "credits": 75000}
            ]
          }
        }"#;
        let baro = parse_world(json).unwrap().baro.unwrap();
        assert_eq!(
            baro.inventory
                .iter()
                .map(|offer| (offer.item.as_str(), offer.ducats, offer.credits))
                .collect::<Vec<_>>(),
            [
                ("Prisma Gorgon", 600, 250_000),
                ("Primed Continuity", 350, 110_000),
                ("Void Surplus", 0, 75_000),
            ]
        );
        assert_eq!(
            baro.inventory[0].catalog_path().as_deref(),
            Some("/Lotus/Weapons/VoidTrader/PrismaGorgon")
        );
        assert_eq!(baro.inventory[1].catalog_path(), None);
        // Enrichment is the app's job: parsing claims nothing about the account.
        assert!(baro.inventory.iter().all(|offer| offer.owned == 0
            && !offer.mastered
            && !offer.masterable
            && offer.platinum.is_none()
            && offer.plat_per_ducat.is_none()));
        assert!(!baro.holdings_known);
    }

    #[test]
    fn reads_the_archon_hunt_id_and_nightwave_weeklies() {
        let json = br#"{
          "archonHunt": {"id": "6afa43fe561ba20390474f32", "boss": "Archon Nira", "expiry": "2026-12-07T00:00:00.000Z"},
          "nightwave": {"expiry": "2027-02-01T00:00:00.000Z", "activeChallenges": [
            {"id": "1796601600000seasondailykillenemies", "isDaily": true},
            {"id": "1796601600000seasonweeklyshotgunoffense", "isDaily": false},
            {"id": "1796601600000SeasonWeeklyHardKillEnemies"},
            {"id": "1796601600001seasonweeklyshotgunoffense"},
            {"id": "1796601600000"},
            {"isDaily": false}
          ]}
        }"#;
        let world = parse_world(json).unwrap();
        assert_eq!(
            world.archon_hunt_id.as_deref(),
            Some("6afa43fe561ba20390474f32")
        );
        assert_eq!(
            world.nightwave_weeklies,
            ["seasonweeklyshotgunoffense", "seasonweeklyhardkillenemies"]
        );

        let bare = parse_world(br#"{"archonHunt": {"boss": "x"}, "nightwave": null}"#).unwrap();
        assert_eq!(bare.archon_hunt_id, None);
        assert!(bare.nightwave_weeklies.is_empty());
        assert!(bare.nightwave_acts.is_empty());
    }

    #[test]
    fn parses_and_orders_nightwave_acts() {
        let json = br#"{
          "nightwave": {"activeChallenges": [
            {"id": "1796083200000daily", "title": "Thrill Rider", "desc": "Kill 20 enemies", "reputation": 1000, "isDaily": true, "isElite": false, "expiry": "2026-12-01T00:00:00.000Z"},
            {"id": "1796601600000weekly", "title": "Jailer", "desc": "Complete 3 Captures", "reputation": 4500, "isDaily": false, "isElite": false, "expiry": "2026-12-07T00:00:00.000Z"},
            {"id": "1796601600000elite", "title": "Antiquarian", "desc": "Open 4 relics", "reputation": 7000, "isDaily": false, "isElite": true, "expiry": "2026-12-07T00:00:00.000Z"},
            {"id": "missing-title", "reputation": 1000}
          ]}
        }"#;
        let acts = parse_world(json).unwrap().nightwave_acts;
        assert_eq!(
            acts.iter()
                .map(|a| (a.title.as_str(), a.standing, a.elite, a.daily))
                .collect::<Vec<_>>(),
            [
                ("Antiquarian", 7000, true, false),
                ("Jailer", 4500, false, false),
                ("Thrill Rider", 1000, false, true),
            ]
        );
    }

    #[test]
    fn baro_away_has_no_stock() {
        let absent = br#"{"voidTrader": {"character": "Baro Ki'Teer", "activation": "2026-12-11T14:00:00.000Z", "expiry": "2026-12-13T14:00:00.000Z"}}"#;
        let empty = br#"{"voidTrader": {"character": "Baro Ki'Teer", "inventory": []}}"#;
        let malformed =
            br#"{"voidTrader": {"character": "Baro Ki'Teer", "inventory": {"item": "x"}}}"#;
        for json in [&absent[..], &empty[..], &malformed[..]] {
            let baro = parse_world(json).unwrap().baro.unwrap();
            assert_eq!(baro.name, "Baro Ki'Teer");
            assert!(baro.inventory.is_empty());
        }
        assert_eq!(parse_world(br#"{"voidTrader": null}"#).unwrap().baro, None);
    }

    #[test]
    fn parses_alerts_invasions_sortie_and_archon_hunt() {
        let json = br#"{
          "alerts": [
            {
              "id": "alert-1",
              "expired": false,
              "expiry": "2026-12-02T12:00:00.000Z",
              "mission": {
                "node": "E Prime (Earth)",
                "type": "Exterminate",
                "faction": "Grineer",
                "reward": {"asString": "Orokin Catalyst Blueprint + 10,000cr"}
              }
            },
            {
              "id": "alert-expired",
              "expired": true,
              "expiry": "2026-12-01T00:00:00.000Z",
              "mission": {"node": "Old", "type": "Capture", "faction": "Corpus", "reward": {"asString": "100cr"}}
            }
          ],
          "invasions": [
            {
              "id": "inv-regular",
              "completed": false,
              "node": "Ares (Mars)",
              "desc": "Corpus Siege",
              "attackingFaction": "Corpus",
              "defendingFaction": "Grineer",
              "vsInfestation": false,
              "completion": 42.5,
              "attackerReward": {"asString": "3x Fieldron"},
              "defenderReward": {"asString": "3x Detonite Injector"}
            },
            {
              "id": "inv-potato",
              "completed": false,
              "node": "Olympus (Mars)",
              "desc": "Grineer Offensive",
              "attackingFaction": "Grineer",
              "defendingFaction": "Corpus",
              "vsInfestation": false,
              "completion": 65.0,
              "attackerReward": {"asString": "Orokin Reactor Blueprint"},
              "defenderReward": {"asString": "Orokin Catalyst Blueprint"}
            },
            {
              "id": "inv-done",
              "completed": true,
              "node": "Done (Mars)",
              "defenderReward": {"asString": "Forma Blueprint"}
            }
          ],
          "sortie": {
            "boss": "Lech Kril",
            "faction": "Grineer",
            "expiry": "2026-12-01T16:00:00.000Z",
            "variants": [
              {"node": "A", "missionType": "Spy", "modifier": "Radiation Hazard"},
              {"node": "B", "missionType": "Defense", "modifier": "Eximus Stronghold"},
              {"node": "C", "missionType": "Assassination", "modifier": "Augmented Enemy Armor"}
            ]
          },
          "archonHunt": {
            "id": "hunt-1",
            "boss": "Archon Boreal",
            "faction": "Narmer",
            "expiry": "2026-12-07T00:00:00.000Z",
            "missions": [
              {"node": "X", "type": "Sabotage"},
              {"node": "Y", "type": "Excavation"},
              {"node": "Z", "type": "Assassination"}
            ]
          }
        }"#;
        let world = parse_world(json).unwrap();
        assert_eq!(world.alerts.len(), 1);
        assert_eq!(world.alerts[0].id, "alert-1");
        assert!(world.alerts[0].reward.contains("Orokin Catalyst"));

        // Notable invasion sorts first; completed invasion is dropped.
        assert_eq!(world.invasions.len(), 2);
        assert_eq!(world.invasions[0].id, "inv-potato");
        assert!(world.invasions[0].notable);
        assert_eq!(world.invasions[1].id, "inv-regular");
        assert!(!world.invasions[1].notable);

        let sortie = world.sortie.unwrap();
        assert_eq!(sortie.boss, "Lech Kril");
        assert_eq!(sortie.missions.len(), 3);
        assert_eq!(
            sortie.missions[0].modifier.as_deref(),
            Some("Radiation Hazard")
        );

        let hunt = world.archon_hunt.unwrap();
        assert_eq!(hunt.boss, "Archon Boreal");
        assert_eq!(hunt.missions.len(), 3);
        assert_eq!(hunt.missions[2].mission, "Assassination");
    }
}
