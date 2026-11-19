//! Live timers (open-world cycles, Baro, Varzia, sortie, fissures) from warframestat.us, the public
//! WFCD world-state API. Nothing here talks to the game or to DE.

use std::{io::Read, time::Duration};

use serde::Serialize;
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

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Trader {
    pub name: String,
    pub location: String,
    pub arrives: i64,
    pub leaves: i64,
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

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct WorldTimers {
    pub cycles: Vec<Cycle>,
    pub baro: Option<Trader>,
    pub varzia: Option<Trader>,
    pub resets: Vec<Reset>,
    pub fissures: Vec<Fissure>,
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

fn trader(value: Option<&Value>) -> Option<Trader> {
    let value = value?;
    Some(Trader {
        name: text(value, "character"),
        location: text(value, "location"),
        arrives: time(value, "activation"),
        leaves: time(value, "expiry"),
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
    })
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
}
