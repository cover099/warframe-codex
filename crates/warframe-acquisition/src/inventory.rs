use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Read,
    time::Duration,
};

use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use url::Url;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

use crate::{
    AcquisitionError, CatalogIndex, InventoryAuthorization, InventoryTransport, SnapshotDecoder,
};

pub const INVENTORY_ENDPOINT: &str = "https://mobile.warframe.com/api/inventory.php";
pub const MAX_INVENTORY_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(20);

/// Blocking HTTPS adapter for the one pinned Warframe inventory endpoint.
///
/// Redirects are rejected so credentials in the query cannot be forwarded to
/// another origin. The returned bytes exist only in the caller's memory.
pub struct InventoryHttpTransport {
    client: Client,
}

impl InventoryHttpTransport {
    pub fn new() -> Result<Self, AcquisitionError> {
        let client = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(Policy::none())
            .build()
            .map_err(|_| AcquisitionError::InventoryRequestFailed)?;
        Ok(Self { client })
    }

    pub const fn connect_timeout(&self) -> Duration {
        CONNECT_TIMEOUT
    }

    pub const fn total_timeout(&self) -> Duration {
        TOTAL_TIMEOUT
    }

    pub const fn response_limit(&self) -> usize {
        MAX_INVENTORY_RESPONSE_BYTES
    }

    pub const fn follows_redirects(&self) -> bool {
        false
    }
}

impl InventoryTransport for InventoryHttpTransport {
    fn fetch(&self, authorization: &InventoryAuthorization) -> Result<Vec<u8>, AcquisitionError> {
        let mut url =
            Url::parse(INVENTORY_ENDPOINT).map_err(|_| AcquisitionError::InventoryRequestFailed)?;
        if url.scheme() != "https" || url.host_str() != Some("mobile.warframe.com") {
            return Err(AcquisitionError::InventoryRequestFailed);
        }
        url.query_pairs_mut()
            .append_pair("accountId", authorization.account_id())
            .append_pair("nonce", authorization.nonce());

        let response = self
            .client
            .get(url)
            .send()
            .map_err(|_| AcquisitionError::InventoryRequestFailed)?;
        if !response.status().is_success() {
            return Err(AcquisitionError::InventoryRequestFailed);
        }

        read_bounded(response, MAX_INVENTORY_RESPONSE_BYTES)
    }
}

fn read_bounded(reader: impl Read, limit: usize) -> Result<Vec<u8>, AcquisitionError> {
    let limit_u64 = u64::try_from(limit).map_err(|_| AcquisitionError::InventoryRequestFailed)?;
    let mut bytes = Vec::new();
    reader
        .take(limit_u64.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| AcquisitionError::InventoryRequestFailed)?;
    if bytes.len() > limit {
        return Err(AcquisitionError::InventoryResponseTooLarge);
    }
    Ok(bytes)
}

#[derive(Default)]
pub struct InventoryJsonDecoder<'a> {
    catalog: Option<&'a CatalogIndex>,
}

impl<'a> InventoryJsonDecoder<'a> {
    pub const fn with_catalog(catalog: &'a CatalogIndex) -> Self {
        Self {
            catalog: Some(catalog),
        }
    }
}

/// What the inventory says that the snapshot does not keep: affinity per item, and builds
/// waiting in the foundry. Held in memory for this run only; never persisted.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MasteryFacts {
    xp: BTreeMap<String, u64>,
    pending: BTreeMap<String, u32>,
    /// Unveiled rivens with their rolled stats, which the snapshot collapses to a rank.
    rivens: Vec<crate::RivenRecord>,
    /// Star chart, intrinsics and account rank. Boxed: it is carried inside every refresh result.
    progress: Box<AccountProgress>,
}

/// One star chart node the account has completed.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, Deserialize)]
pub struct NodeCompletion {
    pub node: String,
    pub completes: u32,
    pub steel_path: bool,
}

/// What the account has done outside its equipment that mastery counts.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, Deserialize)]
pub struct AccountProgress {
    pub nodes: Vec<NodeCompletion>,
    /// Intrinsic skill → rank, as the game keys them (`LPS_PILOTING`, `LPS_DRIFT_COMBAT`).
    pub intrinsics: BTreeMap<String, u32>,
    pub mastery_rank: Option<u32>,
    /// Standing held with each syndicate, by tag. Can be negative.
    #[serde(default)]
    pub standing: BTreeMap<String, i64>,
    #[serde(default)]
    pub credits: Option<u64>,
    /// Endo, platinum and ducats held, from the same inventory response.
    #[serde(default)]
    pub endo: Option<u64>,
    #[serde(default)]
    pub platinum: Option<u64>,
    #[serde(default)]
    pub ducats: Option<u64>,
    /// What this week's chores the inventory shows as done; defaulted for files saved before it.
    #[serde(default)]
    pub weekly: WeeklyAccountState,
}

/// One Duviri Circuit reward track (`EndlessXP`): normal or Steel Path, and how far along it is.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, Deserialize)]
pub struct CircuitTrack {
    /// `EXC_NORMAL` or `EXC_HARD`.
    pub category: String,
    /// When this track's week ends, unix seconds.
    pub expiry_unix: i64,
    /// Rewards earned so far this week.
    pub tier: u32,
    /// Rewards on offer this week.
    pub max_tier: u32,
}

/// The weekly-chore evidence `inventory.php` carries, read defensively: every field defaults, and
/// a shape this does not expect leaves that field empty rather than failing the inventory.
///
/// Nothing here is matched against the current week; the app does that against the world state.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, Deserialize)]
#[serde(default)]
pub struct WeeklyAccountState {
    /// The Archon hunt whose final reward was collected (`LastLiteSortieReward`), or whose three
    /// missions `CompletedSorties` lists.
    pub archon_sortie_id: Option<String>,
    /// Archon hunt id → missions of it the account has completed (`CompletedSorties`).
    pub archon_missions: BTreeMap<String, u32>,
    /// When the shared Search Pulse count was last reset (`EntratiVaultCountResetDate`).
    pub entrati_vault_reset_unix: Option<i64>,
    /// Search Pulses spent in that period (`EntratiVaultCountLastPeriod`), 0..=5.
    pub entrati_vault_count: u32,
    /// Deep Archimedea cache score (`EntratiLabConquestCacheScoreMission`); above 0 once run.
    pub deep_archimedea_score: u32,
    /// Temporal Archimedea cache score (`EchoesHexConquestCacheScoreMission`).
    pub temporal_archimedea_score: u32,
    /// Duviri Circuit tracks (`EndlessXP`).
    pub circuit: Vec<CircuitTrack>,
    /// Lowercased Nightwave weekly challenges completed in the latest season week on record.
    pub nightwave_completed_weeklies: Vec<String>,
    /// That season week, as the history's 8-digit id prefix: `00190017` is season 19 week 17.
    pub nightwave_season_week: Option<String>,
    /// 1999 Calendar season (`CST_SUMMER` …) and progress through it.
    pub calendar_season: Option<String>,
    pub calendar_last_day: i32,
    pub calendar_last_challenge_day: i32,
    /// Vendor manifest path → when its latest limited purchase resets, unix seconds. Permanent
    /// purchase limits (the year-2035 sentinel) are left out.
    pub vendor_purchase_expiries: BTreeMap<String, i64>,
    /// Periodic mission tag → when it was last completed, unix seconds.
    pub periodic_completions: BTreeMap<String, i64>,
    /// When the Descendia normal / Steel Path reward weeks recorded in `DescentRewards` end.
    pub descent_normal_expiry: Option<i64>,
    pub descent_steel_expiry: Option<i64>,
}

impl Default for WeeklyAccountState {
    fn default() -> Self {
        Self {
            archon_sortie_id: None,
            archon_missions: BTreeMap::new(),
            entrati_vault_reset_unix: None,
            entrati_vault_count: 0,
            deep_archimedea_score: 0,
            temporal_archimedea_score: 0,
            circuit: Vec::new(),
            nightwave_completed_weeklies: Vec::new(),
            nightwave_season_week: None,
            calendar_season: None,
            calendar_last_day: -1,
            calendar_last_challenge_day: -1,
            vendor_purchase_expiries: BTreeMap::new(),
            periodic_completions: BTreeMap::new(),
            descent_normal_expiry: None,
            descent_steel_expiry: None,
        }
    }
}

/// Anything at or past this is a permanent purchase limit, not a weekly one (2033-05-18).
const PERMANENT_EXPIRY: i64 = 2_000_000_000;

/// A Mongo extended-JSON date as unix seconds: `{"$date": {"$numberLong": "1795392000000"}}`,
/// with the millisecond count as a string or a number, or `{"$date": ms}`, or `{"sec": s}`.
fn mongo_unix(value: &serde_json::Value) -> Option<i64> {
    use serde_json::Value;
    let millis = |value: &Value| match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    if let Some(date) = value.get("$date") {
        return date
            .get("$numberLong")
            .map_or_else(|| millis(date), millis)
            .map(|ms| ms.div_euclid(1000));
    }
    if let Some(seconds) = value.get("sec").and_then(Value::as_i64) {
        return Some(seconds);
    }
    value
        .get("$numberLong")
        .and_then(millis)
        .map(|ms| ms.div_euclid(1000))
}

/// `{"$oid": "…"}` or a plain id string.
fn object_id(value: &serde_json::Value) -> Option<String> {
    value
        .get("$oid")
        .unwrap_or(value)
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn small_count(value: &serde_json::Value) -> u32 {
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
        .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
}

fn value_rows(value: &serde_json::Value) -> &[serde_json::Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

impl WeeklyAccountState {
    fn from_raw(raw: &RawInventory) -> Self {
        let mut state = Self::default();
        state.read_archon(&raw.last_lite_sortie_reward, &raw.completed_sorties);
        state.entrati_vault_reset_unix = mongo_unix(&raw.entrati_vault_count_reset_date);
        state.entrati_vault_count = small_count(&raw.entrati_vault_count_last_period);
        state.deep_archimedea_score = small_count(&raw.entrati_lab_conquest_cache_score_mission);
        state.temporal_archimedea_score = small_count(&raw.echoes_hex_conquest_cache_score_mission);
        state.circuit = value_rows(&raw.endless_xp)
            .iter()
            .filter_map(circuit_track)
            .collect();
        state.read_nightwave(&raw.season_challenge_history);
        state.read_calendar(&raw.calendar_progress);
        state.vendor_purchase_expiries = vendor_expiries(&raw.recent_vendor_purchases);
        state.periodic_completions = periodic_completions(&raw.periodic_mission_completions);
        let (normal, steel) = descent_expiries(&raw.descent_rewards);
        state.descent_normal_expiry = normal;
        state.descent_steel_expiry = steel;
        state
    }

    fn read_archon(&mut self, rewards: &serde_json::Value, completed: &serde_json::Value) {
        for mission in value_rows(completed)
            .iter()
            .filter_map(serde_json::Value::as_str)
        {
            if let Some((_, id)) = mission.split_once("_Lite_")
                && !id.is_empty()
            {
                *self.archon_missions.entry(id.to_owned()).or_default() += 1;
            }
        }
        // Object ids lead with their creation time, so the greatest is the latest hunt.
        let rewarded = value_rows(rewards)
            .iter()
            .filter_map(|row| row.get("SortieId").and_then(object_id))
            .max();
        let finished = self
            .archon_missions
            .iter()
            .filter(|(_, missions)| **missions >= 3)
            .map(|(id, _)| id.clone())
            .max();
        self.archon_sortie_id = rewarded.into_iter().chain(finished).max();
    }

    fn read_nightwave(&mut self, history: &serde_json::Value) {
        let entries: Vec<(&str, &str)> = value_rows(history)
            .iter()
            .filter_map(|row| {
                let id = row.get("id")?.as_str()?;
                let prefix = id.get(..8)?;
                prefix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit())
                    .then_some((prefix, row.get("challenge")?.as_str()?))
            })
            .collect();
        let Some(latest) = entries.iter().map(|(prefix, _)| *prefix).max() else {
            return;
        };
        let mut done: Vec<String> = entries
            .iter()
            .filter(|(prefix, _)| *prefix == latest)
            .map(|(_, challenge)| challenge.to_lowercase())
            .collect();
        done.sort();
        done.dedup();
        self.nightwave_completed_weeklies = done;
        self.nightwave_season_week = Some(latest.to_owned());
    }

    fn read_calendar(&mut self, calendar: &serde_json::Value) {
        let Some(season) = calendar.get("SeasonProgress") else {
            return;
        };
        let day = |key: &str| {
            season
                .get(key)
                .and_then(serde_json::Value::as_i64)
                .and_then(|day| i32::try_from(day).ok())
                .unwrap_or(-1)
        };
        self.calendar_season = season
            .get("SeasonType")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.calendar_last_day = day("LastCompletedDayIdx");
        self.calendar_last_challenge_day = day("LastCompletedChallengeDayIdx");
    }
}

fn circuit_track(row: &serde_json::Value) -> Option<CircuitTrack> {
    let category = row.get("Category")?.as_str()?.to_owned();
    let earned = row
        .get("Earn")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let rewards = value_rows(
        row.get("PendingRewards")
            .unwrap_or(&serde_json::Value::Null),
    );
    let tier = rewards
        .iter()
        .filter(|reward| {
            reward
                .get("RequiredTotalXp")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|required| earned >= required)
        })
        .count();
    Some(CircuitTrack {
        category,
        expiry_unix: row.get("Expiry").and_then(mongo_unix).unwrap_or(0),
        tier: u32::try_from(tier).unwrap_or(u32::MAX),
        max_tier: u32::try_from(rewards.len()).unwrap_or(u32::MAX),
    })
}

fn vendor_expiries(purchases: &serde_json::Value) -> BTreeMap<String, i64> {
    let mut expiries = BTreeMap::new();
    for vendor in value_rows(purchases) {
        let Some(path) = vendor.get("VendorType").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let latest = value_rows(
            vendor
                .get("PurchaseHistory")
                .unwrap_or(&serde_json::Value::Null),
        )
        .iter()
        .filter_map(|purchase| purchase.get("Expiry").and_then(mongo_unix))
        .filter(|expiry| *expiry > 0 && *expiry < PERMANENT_EXPIRY)
        .max();
        if let Some(latest) = latest {
            let slot = expiries.entry(path.to_owned()).or_insert(latest);
            *slot = (*slot).max(latest);
        }
    }
    expiries
}

fn periodic_completions(completions: &serde_json::Value) -> BTreeMap<String, i64> {
    let mut latest = BTreeMap::new();
    for row in value_rows(completions) {
        let (Some(tag), Some(date)) = (
            row.get("tag").and_then(serde_json::Value::as_str),
            row.get("date").and_then(mongo_unix),
        ) else {
            continue;
        };
        let slot = latest.entry(tag.to_owned()).or_insert(date);
        *slot = (*slot).max(date);
    }
    latest
}

/// Best effort over a section whose shape is not pinned down: a list of rows or an object keyed
/// by difficulty. A row is Steel Path when its key or any of its text says hard or steel.
fn descent_expiries(rewards: &serde_json::Value) -> (Option<i64>, Option<i64>) {
    use serde_json::Value;
    fn stamp(row: &Value) -> Option<i64> {
        ["Expiry", "Date", "Completed"]
            .iter()
            .find_map(|key| row.get(*key).and_then(mongo_unix))
            .filter(|stamp| *stamp > 0)
    }
    fn says_steel(text: &str) -> bool {
        let text = text.to_ascii_lowercase();
        text.contains("hard") || text.contains("steel")
    }
    fn row_text(row: &Value) -> String {
        row.as_object()
            .map(|fields| {
                fields
                    .iter()
                    .flat_map(|(key, value)| [key.as_str(), value.as_str().unwrap_or_default()])
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default()
    }
    let rows: Vec<(String, &Value)> = match rewards {
        Value::Array(rows) => rows.iter().map(|row| (row_text(row), row)).collect(),
        Value::Object(fields) if stamp(rewards).is_none() => fields
            .iter()
            .filter(|(_, row)| row.is_object())
            .map(|(key, row)| (format!("{key} {}", row_text(row)), row))
            .collect(),
        Value::Object(_) => vec![(row_text(rewards), rewards)],
        _ => Vec::new(),
    };
    let (mut normal, mut steel) = (None::<i64>, None::<i64>);
    for (text, row) in rows {
        let Some(at) = stamp(row) else { continue };
        let slot = if says_steel(&text) {
            &mut steel
        } else {
            &mut normal
        };
        *slot = Some(slot.map_or(at, |seen| seen.max(at)));
    }
    (normal, steel)
}

impl AccountProgress {
    fn from_raw(
        missions: &[serde_json::Value],
        skills: &serde_json::Value,
        level: &serde_json::Value,
        affiliations: &serde_json::Value,
        credits: &serde_json::Value,
        balances: [&serde_json::Value; 3],
    ) -> Self {
        let nodes = missions
            .iter()
            .filter_map(|row| {
                Some(NodeCompletion {
                    node: row.get("Tag")?.as_str()?.to_owned(),
                    completes: row
                        .get("Completes")
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|count| u32::try_from(count).ok())
                        .unwrap_or(0),
                    steel_path: row
                        .get("Tier")
                        .and_then(serde_json::Value::as_u64)
                        .is_some_and(|tier| tier >= 1),
                })
            })
            .collect();
        let intrinsics = skills
            .as_object()
            .map(|skills| {
                skills
                    .iter()
                    // `LPP_` keys are unspent point pools, not ranks.
                    .filter(|(key, _)| key.starts_with("LPS_"))
                    .filter_map(|(key, value)| {
                        Some((key.clone(), u32::try_from(value.as_u64()?).ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let standing = affiliations
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        Some((
                            row.get("Tag")?.as_str()?.to_owned(),
                            row.get("Standing")?.as_i64()?,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            nodes,
            intrinsics,
            mastery_rank: level.as_u64().and_then(|rank| u32::try_from(rank).ok()),
            standing,
            credits: credits.as_u64(),
            endo: balances[0].as_u64(),
            platinum: balances[1].as_u64(),
            ducats: balances[2].as_u64(),
            weekly: WeeklyAccountState::default(),
        }
    }
}

impl MasteryFacts {
    pub fn from_parts(xp: BTreeMap<String, u64>, pending: BTreeMap<String, u32>) -> Self {
        Self {
            xp,
            pending,
            rivens: Vec::new(),
            progress: Box::default(),
        }
    }

    pub fn with_progress(mut self, progress: AccountProgress) -> Self {
        self.progress = Box::new(progress);
        self
    }

    pub fn progress(&self) -> &AccountProgress {
        &self.progress
    }

    /// Affinity per item path, for every item the inventory reported any for.
    pub fn all_xp(&self) -> &BTreeMap<String, u64> {
        &self.xp
    }

    pub fn with_rivens(mut self, rivens: Vec<crate::RivenRecord>) -> Self {
        self.rivens = rivens;
        self
    }

    /// The unveiled rivens the inventory reported.
    pub fn rivens(&self) -> &[crate::RivenRecord] {
        &self.rivens
    }

    /// The affinity the inventory reports for an item, or 0 when it reports none.
    pub fn xp(&self, item: &str) -> u64 {
        self.xp.get(item).copied().unwrap_or(0)
    }

    /// How many builds of a recipe are waiting in the foundry, or 0 when none are.
    pub fn pending(&self, recipe: &str) -> u32 {
        self.pending.get(recipe).copied().unwrap_or(0)
    }
}

/// The rank an item's affinity reaches, capped at its max rank; `None` for categories without
/// mastery. Rank r costs r² times the rank-1 threshold that `mastery_threshold` defines.
pub fn mastery_rank(category: Category, xp: u64, max_rank: u32) -> Option<u32> {
    let affinity_per_rank_squared = mastery_threshold(category, 1)?;
    Some(max_rank.min((xp / affinity_per_rank_squared).isqrt() as u32))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawEntry {
    item_type: String,
    #[serde(default)]
    item_count: Option<i64>,
    /// Where a ranked copy records the rank it was fused to, as JSON inside a JSON string.
    #[serde(default)]
    upgrade_fingerprint: Option<String>,
    /// Built modular items (Kitguns, Zaws, Amps, K-Drives, MOAs, Hounds) carry a generic wrapper
    /// `ItemType` and list the actual component paths here.
    #[serde(default, deserialize_with = "string_list")]
    modular_parts: Vec<String>,
}

fn string_list<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawXpEntry {
    item_type: String,
    #[serde(rename = "XP")]
    xp: u64,
}

/// One inventory response.
///
/// Every section is defaulted *and* holds raw rows rather than decoded ones. `inventory.php` omits
/// a section entirely when the account holds nothing in it (no Necramech means no `MechSuits`),
/// and it also emits rows the game's own client refuses: a Steam Deck report carried
/// `Inventory has NULL item` in Warframe's `EE.log` against the very response we were reading, and
/// one `"ItemType": null` failed the entire account's snapshot. The client skips such a row and
/// carries on, so we do too; each row is converted in `add_*` where a failure costs that row only.
///
/// The sync marker stays required because it is what distinguishes an inventory response from any
/// other JSON the endpoint could return; a payload that decodes to no holdings at all is refused in
/// `decode` rather than here.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawInventory {
    last_inventory_sync: serde_json::Value,
    /// Star chart progress: one row per node completed, `Tier` 1 once done on the Steel Path.
    #[serde(default, deserialize_with = "rows")]
    missions: Vec<serde_json::Value>,
    /// Railjack and Drifter intrinsics, by skill. Read as a value so a shape this does not
    /// expect costs these and not the inventory.
    #[serde(default)]
    player_skills: serde_json::Value,
    #[serde(default)]
    player_level: serde_json::Value,
    /// Standing per syndicate: `[{"Tag": "EntratiSyndicate", "Standing": 12000}]`.
    #[serde(default)]
    affiliations: serde_json::Value,
    #[serde(default)]
    regular_credits: serde_json::Value,
    #[serde(default)]
    fusion_points: serde_json::Value,
    #[serde(default)]
    premium_credits: serde_json::Value,
    #[serde(default)]
    prime_tokens: serde_json::Value,
    #[serde(default, deserialize_with = "rows")]
    suits: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    long_guns: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    pistols: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    melee: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    sentinels: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    misc_items: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    recipes: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    pending_recipes: Vec<serde_json::Value>,
    #[serde(rename = "XPInfo", default, deserialize_with = "rows")]
    xp_info: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    space_suits: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    space_melee: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    space_guns: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    sentinel_weapons: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    kubrow_pets: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    operator_amps: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    mech_suits: Vec<serde_json::Value>,
    /// Unranked mods and arcanes, stacked by type. The largest holding in the response by value.
    #[serde(default, deserialize_with = "rows")]
    raw_upgrades: Vec<serde_json::Value>,
    /// Mods and arcanes carrying a rank, plus rivens: one row per copy, no `ItemCount`.
    #[serde(default, deserialize_with = "rows")]
    upgrades: Vec<serde_json::Value>,
    /// Ayatan sculptures and stars.
    #[serde(default, deserialize_with = "rows")]
    fusion_treasures: Vec<serde_json::Value>,
    /// Built Railjack armaments.
    #[serde(default, deserialize_with = "rows")]
    crew_ship_weapons: Vec<serde_json::Value>,
    // Read for their builds only, never as holdings: an exalted weapon, the Parazon, a K-Drive, a
    // Railjack or the Operator keeps its mods here.
    #[serde(default, deserialize_with = "rows")]
    special_items: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    hoverboards: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    antiques: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    moa_pets: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    scoops: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    horses: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    drifter_guns: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    drifter_melee: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    motorcycles: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    crew_ships: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    data_knives: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    crew_ship_harnesses: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    crew_ship_salvaged_weapons: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    operator_suits: Vec<serde_json::Value>,
    /// Loadouts whose rows are themselves configs, rather than items carrying `Configs`.
    #[serde(default, deserialize_with = "rows")]
    operator_load_outs: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    adult_operator_load_outs: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "rows")]
    kahl_load_outs: Vec<serde_json::Value>,
    // Weekly-chore evidence, read as values: a shape this does not expect costs that chore only.
    #[serde(default)]
    last_lite_sortie_reward: serde_json::Value,
    #[serde(default)]
    completed_sorties: serde_json::Value,
    #[serde(default)]
    entrati_vault_count_reset_date: serde_json::Value,
    #[serde(default)]
    entrati_vault_count_last_period: serde_json::Value,
    #[serde(default)]
    entrati_lab_conquest_cache_score_mission: serde_json::Value,
    #[serde(default)]
    echoes_hex_conquest_cache_score_mission: serde_json::Value,
    #[serde(rename = "EndlessXP", default)]
    endless_xp: serde_json::Value,
    #[serde(default)]
    season_challenge_history: serde_json::Value,
    #[serde(default)]
    calendar_progress: serde_json::Value,
    #[serde(default)]
    recent_vendor_purchases: serde_json::Value,
    #[serde(default)]
    periodic_mission_completions: serde_json::Value,
    #[serde(default)]
    descent_rewards: serde_json::Value,
}

/// A section, tolerating the two shapes that are not a list of rows.
///
/// `null` is not the same as absent to serde. `#[serde(default)]` covers a missing key and
/// nothing else, and the endpoint emits both. Anything that is neither a list nor null is a
/// section we did not understand, and reads as empty rather than failing its siblings.
fn rows<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<serde_json::Value>, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Array(rows) => rows,
        _ => Vec::new(),
    })
}

/// What a decode had to throw away, so a failed read can be explained without the payload.
///
/// Counts and paths only: the response is one account's holdings, and the credential that fetched
/// it never reaches here at all.
#[derive(Default)]
struct DecodeReport {
    rows_seen: usize,
    rows_skipped: usize,
    first_skip: Option<String>,
}

impl DecodeReport {
    fn skip(&mut self, reason: &str, row: &serde_json::Value) {
        self.rows_skipped += 1;
        if self.first_skip.is_none() {
            self.first_skip = Some(format!("{reason} ({})", row_label(row)));
        }
    }

    fn summary(&self) -> String {
        let first = self.first_skip.as_deref().unwrap_or("none");
        format!(
            "rows_seen={} rows_skipped={} first_skip={first}",
            self.rows_seen, self.rows_skipped
        )
    }
}

/// A skipped row named by its `ItemType` alone.
///
/// The rest of a row can carry a riven's rolled stats or a trade's counterparty, so only the item
/// path, which is game content identical for every account that owns one, is ever quoted.
fn row_label(row: &serde_json::Value) -> String {
    match row.get("ItemType").and_then(serde_json::Value::as_str) {
        Some(path) if path.len() <= 128 => format!("ItemType={path}"),
        Some(_) => "ItemType=<overlong>".to_owned(),
        None => "ItemType absent".to_owned(),
    }
}

/// One row, or the reason it cannot be one.
fn parse_entry(row: serde_json::Value, report: &mut DecodeReport) -> Option<RawEntry> {
    report.rows_seen += 1;
    match serde_json::from_value::<RawEntry>(row.clone()) {
        Ok(entry) if validate_item_type(&entry.item_type) => Some(entry),
        Ok(_) => {
            report.skip("item path is not canonical", &row);
            None
        }
        Err(_) => {
            report.skip("row does not have an item type", &row);
            None
        }
    }
}

struct AccumulatedEntry {
    /// The catalogue path these copies came from, which is the map key for everything except a
    /// ranked mod. That one is keyed per rank, and still has to look its artwork and name up here.
    path: String,
    name: Option<String>,
    category: Category,
    quantity: i64,
    mastered: bool,
    masterable: bool,
    max_rank: Option<u32>,
    rank: Option<u32>,
    fusion_limit: Option<u32>,
    image_name: Option<String>,
    /// Copies installed in a build. Stays `None` unless the read established it; see
    /// `installed_copies`.
    equipped: Option<u32>,
}

impl SnapshotDecoder for InventoryJsonDecoder<'_> {
    fn decode(&self, response: &[u8]) -> Result<InventorySnapshot, AcquisitionError> {
        self.decode_with_facts(response)
            .map(|(snapshot, _)| snapshot)
    }
}

impl InventoryJsonDecoder<'_> {
    /// The snapshot plus the affinity and pending builds it does not keep. The raw payload
    /// is parsed once; callers that only need holdings use `decode`.
    pub fn decode_with_facts(
        &self,
        response: &[u8],
    ) -> Result<(InventorySnapshot, MasteryFacts), AcquisitionError> {
        let raw: RawInventory = match serde_json::from_slice(response) {
            Ok(raw) => raw,
            Err(error) => {
                // Not `{error}`: serde's type-error text quotes the offending value, which
                // here is account data ("invalid type: string \"<their handle>\"").
                log::warn!(
                    "inventory decode failed: {:?} at line {} column {} payload_bytes={}",
                    error.classify(),
                    error.line(),
                    error.column(),
                    response.len()
                );
                return Err(AcquisitionError::SnapshotInvalid);
            }
        };
        if raw.last_inventory_sync.is_null() {
            log::warn!(
                "inventory sync timestamp missing payload_bytes={}",
                response.len()
            );
            return Err(AcquisitionError::SnapshotInvalid);
        }
        // Before the `add_*` calls below take the sections.
        let installed = installed_copies(&raw);
        let rivens = crate::riven::extract_rivens(&raw.upgrades);
        let mut progress = AccountProgress::from_raw(
            &raw.missions,
            &raw.player_skills,
            &raw.player_level,
            &raw.affiliations,
            &raw.regular_credits,
            [&raw.fusion_points, &raw.premium_credits, &raw.prime_tokens],
        );
        progress.weekly = WeeklyAccountState::from_raw(&raw);
        let mut entries = BTreeMap::<String, AccumulatedEntry>::new();
        let report = &mut DecodeReport::default();

        add_unique_section(
            &mut entries,
            raw.suits,
            Category::Frame,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.long_guns,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.pistols,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.melee,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.sentinels,
            Category::Companion,
            self.catalog,
            report,
        );
        add_misc_section(&mut entries, raw.misc_items, self.catalog, report);
        add_stackable_section(
            &mut entries,
            raw.recipes,
            Category::Blueprint,
            1,
            self.catalog,
            report,
        );
        // Pending builds run through the same section as the recipes, so the two counts agree
        // by construction; a scratch report keeps those rows out of the real one.
        let mut pending_holdings = BTreeMap::<String, AccumulatedEntry>::new();
        add_stackable_section(
            &mut pending_holdings,
            raw.pending_recipes.clone(),
            Category::Blueprint,
            1,
            None,
            &mut DecodeReport::default(),
        );
        let pending = pending_holdings
            .into_iter()
            .map(|(path, accumulated)| (path, accumulated.quantity.max(0) as u32))
            .collect::<BTreeMap<_, _>>();

        add_stackable_section(
            &mut entries,
            raw.pending_recipes,
            Category::Blueprint,
            -1,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.space_suits,
            Category::Frame,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.space_melee,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.space_guns,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.sentinel_weapons,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.kubrow_pets,
            Category::Companion,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.operator_amps,
            Category::Weapon,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.mech_suits,
            Category::Frame,
            self.catalog,
            report,
        );
        add_upgrade_section(&mut entries, raw.raw_upgrades, self.catalog, report);
        // One row per copy and no `ItemCount`. Copies that carry a rank get a row per rank rather
        // than joining the unranked stack, because the market prices the ranks separately.
        add_upgrade_section(&mut entries, raw.upgrades, self.catalog, report);
        add_stackable_section(
            &mut entries,
            raw.fusion_treasures,
            Category::Resource,
            1,
            self.catalog,
            report,
        );
        add_unique_section(
            &mut entries,
            raw.crew_ship_weapons,
            Category::Weapon,
            self.catalog,
            report,
        );
        // Built MOAs, Hounds, and K-Drives store a generic suit `ItemType` and record the
        // masterable head or deck under `ModularParts`. Only the masterable parts are added so
        // non-masterable wrapper suits do not clutter the collection.
        add_modular_parts_section(
            &mut entries,
            raw.moa_pets,
            Category::Companion,
            self.catalog,
            report,
        );
        add_modular_parts_section(
            &mut entries,
            raw.hoverboards,
            Category::Vehicle,
            self.catalog,
            report,
        );
        for row in raw.crew_ship_harnesses {
            let Some(item) = parse_entry(row, report) else {
                continue;
            };
            if item.item_type == crate::catalog::RAILJACK_PLEXUS_PATH {
                let resolved = accumulated_entry(&item.item_type, Category::Vehicle, self.catalog);
                let entry = entries.entry(item.item_type).or_insert(resolved);
                entry.quantity = entry.quantity.saturating_add(1);
            }
        }

        let mut affinity = BTreeMap::<String, u64>::new();
        for row in raw.xp_info {
            report.rows_seen += 1;
            let Ok(xp_row) = serde_json::from_value::<RawXpEntry>(row.clone()) else {
                report.skip("row does not have an item type and XP", &row);
                continue;
            };
            if !validate_item_type(&xp_row.item_type) {
                report.skip("item path is not canonical", &row);
                continue;
            }
            // A repeated path keeps the larger affinity: the facts answer "how much", and the
            // larger reading is the one the game last wrote.
            affinity
                .entry(xp_row.item_type.clone())
                .and_modify(|kept| *kept = (*kept).max(xp_row.xp))
                .or_insert(xp_row.xp);
            let xp = xp_row;
            let path = xp.item_type;
            let fallback = category_from_path(&path);
            let entry = entries
                .entry(path.clone())
                .or_insert_with(|| accumulated_entry(&path, fallback, self.catalog));
            if entry.masterable
                && entry
                    .max_rank
                    .and_then(|rank| mastery_threshold(entry.category, rank))
                    .is_some_and(|threshold| xp.xp >= threshold)
            {
                entry.mastered = true;
            }
        }

        // Zero in use is a claim. Unless some build reference lands on a held row, every row
        // stays unknown: a young account's empty builds, or a shape this no longer reads.
        let resolved = installed
            .counts
            .keys()
            .any(|key| entries.get(key).is_some_and(|entry| entry.quantity > 0));
        if resolved {
            for (key, entry) in &mut entries {
                entry.equipped = match entry.category {
                    // Gear is in use by sitting in a loadout, which this does not read.
                    Category::Frame
                    | Category::Weapon
                    | Category::Companion
                    | Category::Vehicle => None,
                    Category::PrimePart
                    | Category::Relic
                    | Category::Resource
                    | Category::Blueprint
                    | Category::Mod
                    | Category::Arcane => Some(installed.counts.get(key).copied().unwrap_or(0)),
                };
            }
        }
        // An unread slot shape undercounts what is in use, which offers an installed copy for sale.
        if installed.not_understood > 0 || (!resolved && installed.slots > 0) {
            trace_decode(&format!(
                "[decode] installed copies: resolved={resolved} slots={} not_understood={}",
                installed.slots, installed.not_understood
            ));
        }

        let domain_entries = entries
            .into_iter()
            .filter(|(_, accumulated)| accumulated.quantity >= 0)
            .filter_map(|(path, accumulated)| {
                build_entry(path, accumulated).or_else(|| {
                    report.rows_skipped += 1;
                    None
                })
            })
            .collect::<Vec<_>>();
        // Every section being optional is what lets a young account read at all, but it also means
        // a response whose shape we stopped understanding would decode quietly to nothing. No
        // logged-in account owns nothing, so an empty snapshot is a failed read, not a poor one.
        if domain_entries.is_empty() {
            trace_decode(&format!("[decode] rejected empty: {}", report.summary()));
            return Err(AcquisitionError::SnapshotInvalid);
        }
        if report.rows_skipped != 0 {
            trace_decode(&format!("[decode] tolerated: {}", report.summary()));
        }
        let snapshot = InventorySnapshot::coherent(domain_entries)
            .map_err(|_| AcquisitionError::SnapshotInvalid)?;
        Ok((
            snapshot,
            MasteryFacts::from_parts(affinity, pending)
                .with_rivens(rivens)
                .with_progress(progress),
        ))
    }
}

/// One accumulated holding as a domain entry, or nothing if it cannot become one.
fn build_entry(path: String, accumulated: AccumulatedEntry) -> Option<InventoryEntry> {
    let name = match accumulated.name {
        Some(name) => name,
        None => display_label(&accumulated.path)?,
    };
    let item = CatalogItem::new(ItemId::new(path).ok()?, name, accumulated.category).ok()?;
    let item = match accumulated.image_name {
        Some(image_name) => item.with_image_name(image_name).ok()?,
        None => item,
    };
    let quantity = u32::try_from(accumulated.quantity).ok()?;
    let entry = InventoryEntry::new(item, quantity)
        .with_mastered(accumulated.mastered)
        // A path slot and an id slot can both land on a stack that holds a single copy.
        .with_equipped(accumulated.equipped.map(|count| count.min(quantity)));
    Some(match accumulated.rank {
        Some(rank) => entry.with_rank(rank, accumulated.fusion_limit),
        None => entry,
    })
}

/// Copies installed in some build, keyed the way `add_upgrade_section` keys their holdings.
struct InstalledCopies {
    counts: HashMap<String, u32>,
    /// References read from slots, before deduplication.
    slots: usize,
    /// Slots holding something that is neither a copy nor empty.
    not_understood: usize,
}

/// Copies slotted in any build, counted once each: one copy serves every build that names it, by
/// instance id or, for an unranked copy, by path. The ids are per-account and never leave here.
fn installed_copies(raw: &RawInventory) -> InstalledCopies {
    let mut ids = HashSet::<&str>::new();
    let mut paths = HashSet::<&str>::new();
    let mut slots = 0;
    let mut not_understood = 0;
    let equipment = [
        &raw.suits,
        &raw.long_guns,
        &raw.pistols,
        &raw.melee,
        &raw.special_items,
        &raw.sentinels,
        &raw.sentinel_weapons,
        &raw.space_suits,
        &raw.space_guns,
        &raw.space_melee,
        &raw.hoverboards,
        &raw.operator_amps,
        &raw.antiques,
        &raw.moa_pets,
        &raw.scoops,
        &raw.horses,
        &raw.drifter_guns,
        &raw.drifter_melee,
        &raw.motorcycles,
        &raw.crew_ships,
        &raw.data_knives,
        &raw.mech_suits,
        &raw.crew_ship_harnesses,
        &raw.kubrow_pets,
        &raw.crew_ship_weapons,
        &raw.crew_ship_salvaged_weapons,
        &raw.operator_suits,
    ];
    let configs = equipment
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("Configs")?.as_array())
        .flatten()
        .chain(
            [
                &raw.operator_load_outs,
                &raw.adult_operator_load_outs,
                &raw.kahl_load_outs,
            ]
            .into_iter()
            .flatten(),
        );
    for config in configs {
        // Conclave builds keep their own slots, and a copy used only there is still in use.
        for key in ["Upgrades", "PvpUpgrades"] {
            let Some(slotted) = config.get(key).and_then(serde_json::Value::as_array) else {
                continue;
            };
            for slot in slotted {
                match slot {
                    serde_json::Value::Null => {}
                    serde_json::Value::String(text) if text.is_empty() => {}
                    serde_json::Value::String(text) if is_object_id(text) => {
                        slots += 1;
                        ids.insert(text);
                    }
                    serde_json::Value::String(text) if text.starts_with("/Lotus/") => {
                        slots += 1;
                        paths.insert(text);
                    }
                    serde_json::Value::Object(_) => match instance_id(slot) {
                        Some(id) => {
                            slots += 1;
                            ids.insert(id);
                        }
                        None => not_understood += 1,
                    },
                    _ => not_understood += 1,
                }
            }
        }
    }

    let mut counts = HashMap::<String, u32>::new();
    for row in &raw.upgrades {
        if ids.is_empty() {
            break;
        }
        let Some(id) = row.get("ItemId").and_then(instance_id) else {
            continue;
        };
        // Removed as it is found, so a duplicated row cannot count the same copy twice.
        if !ids.remove(id) {
            continue;
        }
        let Some(path) = row.get("ItemType").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let fingerprint = row
            .get("UpgradeFingerprint")
            .and_then(serde_json::Value::as_str);
        let key = match fused_rank(fingerprint) {
            0 => path.to_owned(),
            rank => format!("{path}#{rank}"),
        };
        *counts.entry(key).or_default() += 1;
    }
    for path in paths {
        *counts.entry(path.to_owned()).or_default() += 1;
    }
    InstalledCopies {
        counts,
        slots,
        not_understood,
    }
}

/// An `Upgrades` row's id as a slot or an `ItemId` writes it: bare, or as `{"$oid"}` or `{"$id"}`.
fn instance_id(value: &serde_json::Value) -> Option<&str> {
    match value {
        serde_json::Value::String(text) => Some(text),
        serde_json::Value::Object(object) => {
            object.get("$oid").or_else(|| object.get("$id"))?.as_str()
        }
        _ => None,
    }
}

/// Whether a bare slot string is an instance id rather than an item path.
fn is_object_id(text: &str) -> bool {
    text.len() == 24 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// One line about what a decode had to throw away.
///
/// A failed read reaches the player as "Inventory snapshot was invalid" and reaches us as nothing
/// at all: the serde error was discarded at the parse, so the one report that mattered could not
/// be answered from the app's own output. This is counts and item paths only; see `row_label`.
fn trace_decode(line: &str) {
    log::warn!("{line}");
}

fn add_misc_section(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    rows: Vec<serde_json::Value>,
    catalog: Option<&CatalogIndex>,
    report: &mut DecodeReport,
) {
    for row in rows {
        let Some(item) = parse_entry(row, report) else {
            continue;
        };
        let category = if item.item_type.contains("/Projections/") {
            Category::Relic
        } else {
            Category::Resource
        };
        add_stackable_item(output, item, category, 1, catalog, report);
    }
}

/// Mods, arcanes and rivens, whether they carry a rank or not.
///
/// Both sections mix the two kinds, and only the path tells them apart. WFCD files an arcane
/// under `/Upgrades/CosmeticEnhancers/`. The fallback is what an unresolved path gets: 12 of this
/// account's 1,011 rows are newer than the cached catalog, and "a mod" is a better guess for them
/// than "a resource".
fn add_upgrade_section(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    rows: Vec<serde_json::Value>,
    catalog: Option<&CatalogIndex>,
    report: &mut DecodeReport,
) {
    for row in rows {
        let Some(item) = parse_entry(row, report) else {
            continue;
        };
        let category = if item.item_type.contains("/CosmeticEnhancers/") {
            Category::Arcane
        } else {
            Category::Mod
        };
        match fused_rank(item.upgrade_fingerprint.as_deref()) {
            0 => add_stackable_item(output, item, category, 1, catalog, report),
            rank => add_ranked_copy(output, item.item_type, category, rank, catalog),
        }
    }
}

/// The rank a copy was fused to, from the fingerprint the game stores it in.
///
/// The fingerprint is a JSON document inside a JSON string, and an unranked copy omits `lvl`
/// entirely rather than writing zero. A riven's fingerprint carries its rolled stats in the same
/// field, so this has to read one key rather than assume a shape.
fn fused_rank(fingerprint: Option<&str>) -> u32 {
    fingerprint
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|parsed| parsed.get("lvl")?.as_u64())
        .and_then(|rank| u32::try_from(rank).ok())
        .unwrap_or(0)
}

/// One fused copy, on a row of its own for its rank.
///
/// Ranks are not a detail of the same holding: `Serration` sells for 3p unranked and 48p at rank
/// 10, and the two are separate listings on warframe.market. Summing them onto one row forces one
/// price onto both, and the only price a merged row can honestly show is the lower.
fn add_ranked_copy(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    path: String,
    category: Category,
    rank: u32,
    catalog: Option<&CatalogIndex>,
) {
    let mut resolved = accumulated_entry(&path, category, catalog);
    resolved.rank = Some(rank);
    // The key, not the path: the path is what the catalogue is asked about, and several rows share
    // it. `#` cannot occur in an item path, which `validate_item_type` has already established.
    let entry = output.entry(format!("{path}#{rank}")).or_insert(resolved);
    entry.quantity = entry.quantity.saturating_add(1);
}

fn add_unique_section(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    rows: Vec<serde_json::Value>,
    category: Category,
    catalog: Option<&CatalogIndex>,
    report: &mut DecodeReport,
) {
    for row in rows {
        let Some(item) = parse_entry(row, report) else {
            continue;
        };
        record_masterable_modular_parts(output, &item.modular_parts, category, catalog);
        let path = item.item_type;
        let resolved = accumulated_entry(&path, category, catalog);
        let entry = output.entry(path).or_insert(resolved);
        entry.quantity = entry.quantity.saturating_add(1);
    }
}

fn add_modular_parts_section(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    rows: Vec<serde_json::Value>,
    category: Category,
    catalog: Option<&CatalogIndex>,
    report: &mut DecodeReport,
) {
    for row in rows {
        let Some(item) = parse_entry(row, report) else {
            continue;
        };
        record_masterable_modular_parts(output, &item.modular_parts, category, catalog);
    }
}

/// Record ownership of the masterable barrel/strike/prism/deck/head inside a built modular item so
/// unlevelled Kitguns, Zaws, Amps, K-Drives, MOAs, and Hounds show as owned in Mastery & Foundry.
fn record_masterable_modular_parts(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    modular_parts: &[String],
    fallback_category: Category,
    catalog: Option<&CatalogIndex>,
) {
    for part in modular_parts {
        if !validate_item_type(part) {
            continue;
        }
        let is_masterable = catalog
            .and_then(|catalog| catalog.resolve(part))
            .is_some_and(crate::CatalogMetadata::masterable)
            || crate::catalog::extra_mastery_spec(part).is_some();
        if !is_masterable {
            continue;
        }
        let resolved = accumulated_entry(part, fallback_category, catalog);
        let entry = output.entry(part.clone()).or_insert(resolved);
        entry.quantity = entry.quantity.saturating_add(1);
    }
}

fn add_stackable_section(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    rows: Vec<serde_json::Value>,
    category: Category,
    direction: i64,
    catalog: Option<&CatalogIndex>,
    report: &mut DecodeReport,
) {
    for row in rows {
        let Some(item) = parse_entry(row, report) else {
            continue;
        };
        add_stackable_item(output, item, category, direction, catalog, report);
    }
}

fn add_stackable_item(
    output: &mut BTreeMap<String, AccumulatedEntry>,
    item: RawEntry,
    category: Category,
    direction: i64,
    catalog: Option<&CatalogIndex>,
    report: &mut DecodeReport,
) {
    let quantity = item.item_count.unwrap_or(1);
    if quantity < 0 {
        report.skip(
            "negative count",
            &serde_json::json!({"ItemType": item.item_type}),
        );
        return;
    }
    if quantity == 0 {
        return;
    }
    let path = item.item_type;
    let resolved = accumulated_entry(&path, category, catalog);
    let entry = output.entry(path).or_insert(resolved);
    entry.quantity = entry
        .quantity
        .saturating_add(quantity.saturating_mul(direction));
}

/// Whether a path is one the game could have written.
///
/// A row failing this is a row we cannot key, name, or price, so it is dropped, but the account
/// around it is untouched. Rejecting the snapshot over one such path is what a real read hit.
fn validate_item_type(path: &str) -> bool {
    path.starts_with("/Lotus/")
        && path.len() <= 512
        && path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-'))
        && path
            .rsplit('/')
            .next()
            .is_some_and(|segment| !segment.is_empty())
}

fn category_from_path(path: &str) -> Category {
    if path.contains("/Projections/") {
        Category::Relic
    } else if path.contains("/Recipes/") {
        // Prime recipe holdings are the tradeable blueprint itself, not an instruction category.
        // Keeping them with Prime Parts puts their market and Ducat decisions in one place even
        // when a stale catalogue cannot provide richer metadata for a newly released item.
        if path
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains("Prime"))
        {
            Category::PrimePart
        } else {
            Category::Blueprint
        }
    } else if path.contains("/Powersuits/") || path.contains("/MechSuits/") {
        Category::Frame
    } else if path.contains("/Weapons/")
        || path.contains("/SentinelWeapons/")
        || path.contains("/OperatorAmp")
    {
        Category::Weapon
    } else if path.contains("/Sentinel") || path.contains("/Kubrow") || path.contains("/Pets/") {
        Category::Companion
    } else {
        Category::Resource
    }
}

fn mastery_threshold(category: Category, max_rank: u32) -> Option<u64> {
    let max_rank = u64::from(max_rank);
    let affinity_per_rank_squared = match category {
        Category::Frame | Category::Companion | Category::Vehicle => 1_000_u64,
        Category::Weapon => 500_u64,
        Category::PrimePart
        | Category::Relic
        | Category::Resource
        | Category::Blueprint
        | Category::Mod
        | Category::Arcane => {
            return None;
        }
    };
    affinity_per_rank_squared
        .checked_mul(max_rank)?
        .checked_mul(max_rank)
}

fn accumulated_entry(
    path: &str,
    fallback_category: Category,
    catalog: Option<&CatalogIndex>,
) -> AccumulatedEntry {
    let path_category = category_from_path(path);
    let metadata = catalog.and_then(|catalog| catalog.resolve(path));
    let extra = if metadata.is_none() {
        crate::catalog::extra_mastery_spec(path)
    } else {
        None
    };
    let category =
        if fallback_category == Category::Blueprint && path_category == Category::PrimePart {
            Category::PrimePart
        } else {
            metadata
                .and_then(|metadata| metadata.category())
                .or_else(|| extra.map(|(category, _)| category))
                .unwrap_or(fallback_category)
        };
    let name = metadata
        .map(|metadata| metadata.name().to_owned())
        .or_else(|| (path == crate::catalog::RAILJACK_PLEXUS_PATH).then(|| "Plexus".to_owned()));
    AccumulatedEntry {
        path: path.to_owned(),
        name,
        category,
        quantity: 0,
        mastered: false,
        masterable: metadata.is_some_and(|metadata| metadata.masterable()) || extra.is_some(),
        max_rank: metadata
            .map(|metadata| metadata.max_rank())
            .or_else(|| extra.map(|(_, max_rank)| max_rank)),
        rank: None,
        fusion_limit: metadata.and_then(|metadata| metadata.fusion_limit()),
        image_name: metadata
            .and_then(|metadata| metadata.image_name())
            .map(str::to_owned),
        equipped: None,
    }
}

fn display_label(path: &str) -> Option<String> {
    let segment = path.rsplit('/').next()?;
    let chars: Vec<char> = segment.chars().collect();
    let mut label = String::with_capacity(segment.len() + 8);
    for (index, &current) in chars.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let next = chars.get(index + 1).copied();
        let boundary = previous.is_some_and(|previous| {
            (previous.is_ascii_lowercase() && current.is_ascii_uppercase())
                || (previous.is_ascii_alphabetic() && current.is_ascii_digit())
                || (previous.is_ascii_digit() && current.is_ascii_alphabetic())
                || (previous.is_ascii_uppercase()
                    && current.is_ascii_uppercase()
                    && next.is_some_and(|next| next.is_ascii_lowercase()))
                || previous == '_'
                || previous == '-'
        });
        if boundary && !label.ends_with(' ') {
            label.push(' ');
        }
        if !matches!(current, '_' | '-') {
            label.push(current);
        }
    }
    let label = label.trim().to_owned();
    (!label.is_empty()).then_some(label)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::read_bounded;
    use crate::AcquisitionError;

    #[test]
    fn bounded_reader_accepts_complete_body_at_limit() {
        assert_eq!(read_bounded(Cursor::new(b"1234"), 4).unwrap(), b"1234");
    }

    #[test]
    fn bounded_reader_rejects_body_one_byte_over_limit() {
        assert_eq!(
            read_bounded(Cursor::new(b"12345"), 4),
            Err(AcquisitionError::InventoryResponseTooLarge)
        );
    }
}
