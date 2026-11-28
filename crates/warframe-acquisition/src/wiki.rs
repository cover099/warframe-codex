//! "How to get" guides from the official Warframe wiki.
//!
//! The wiki's MediaWiki API returns a page as plain text with `== Heading ==` markers. The guide is
//! its Acquisition section (resources call it Locations), with sub-headings kept and the drop
//! table boilerplate dropped. Only the page title is sent.

use std::{io::Read, time::Duration};

use serde::{Deserialize, Serialize};

pub const WIKI_BASE: &str = "https://wiki.warframe.com";
const MAX_PAGE_BYTES: u64 = 4 * 1024 * 1024;
/// The section headings that hold a page's how-to-get text, in preference order.
const GUIDE_SECTIONS: [&str; 5] = [
    "Acquisition",
    "Locations",
    "Location",
    "Obtaining",
    "Sources",
];
/// Lines the drop table templates leave behind in plain text.
const BOILERPLATE: [&str; 5] = [
    "All drop rates data is obtained from",
    "See Mission Rewards#",
    "For more detailed definitions",
    "visit here.",
    "Expected number of runs",
];

/// A page title as the wiki addresses it: spaces become underscores.
pub fn page_url(title: &str) -> String {
    let path = url::form_urlencoded::byte_serialize(title.replace(' ', "_").as_bytes())
        .collect::<String>()
        .replace("%2F", "/");
    format!("{WIKI_BASE}/w/{path}")
}

/// Download one page as plain text. `Ok(None)` when the wiki has no such page.
pub fn fetch_page_text(title: &str) -> Result<Option<String>, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .user_agent(concat!(
            "TennoScope/",
            env!("CARGO_PKG_VERSION"),
            " (local companion app)"
        ))
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get(format!("{WIKI_BASE}/api.php"))
        .query(&[
            ("action", "query"),
            ("prop", "extracts"),
            ("titles", title),
            ("explaintext", "1"),
            ("exsectionformat", "wiki"),
            ("redirects", "1"),
            ("format", "json"),
        ])
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let mut body = Vec::new();
    response
        .take(MAX_PAGE_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_PAGE_BYTES {
        return Err("wiki page is larger than expected".to_owned());
    }
    #[derive(Deserialize)]
    struct Envelope {
        query: Query,
    }
    #[derive(Deserialize)]
    struct Query {
        pages: std::collections::BTreeMap<String, Page>,
    }
    #[derive(Deserialize)]
    struct Page {
        #[serde(default)]
        missing: Option<serde_json::Value>,
        extract: Option<String>,
    }
    let envelope: Envelope =
        serde_json::from_slice(&body).map_err(|_| "the wiki sent a response this cannot read")?;
    Ok(envelope
        .query
        .pages
        .into_values()
        .next()
        .filter(|page| page.missing.is_none())
        .and_then(|page| page.extract))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum GuideLine {
    Heading(String),
    Text(String),
}

/// `== Acquisition ==` → Some((2, "Acquisition")).
fn heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let level = line.chars().take_while(|c| *c == '=').count();
    if level < 2 || !line.ends_with('=') {
        return None;
    }
    let title = line.trim_matches('=').trim();
    (!title.is_empty()).then_some((level, title))
}

/// The how-to-get section of a page's plain text, or `None` when it has none.
pub fn guide_from_text(text: &str) -> Option<Vec<GuideLine>> {
    let lines: Vec<&str> = text.lines().collect();
    let start = GUIDE_SECTIONS.iter().find_map(|wanted| {
        lines.iter().position(|line| {
            heading(line).is_some_and(|(level, title)| level == 2 && title == *wanted)
        })
    })?;
    let mut guide = Vec::new();
    for line in &lines[start + 1..] {
        if let Some((level, title)) = heading(line) {
            if level <= 2 {
                break;
            }
            guide.push(GuideLine::Heading(title.to_owned()));
            continue;
        }
        // Icons leave double spaces where they stood: "the  Neuroptics".
        let text = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() || BOILERPLATE.iter().any(|noise| text.starts_with(noise)) {
            continue;
        }
        guide.push(GuideLine::Text(text));
    }
    // A sub-heading with nothing under it says nothing.
    let mut cleaned: Vec<GuideLine> = Vec::with_capacity(guide.len());
    for (index, line) in guide.iter().enumerate() {
        let followed_by_text = matches!(guide.get(index + 1), Some(GuideLine::Text(_)));
        if matches!(line, GuideLine::Heading(_)) && !followed_by_text {
            continue;
        }
        cleaned.push(line.clone());
    }
    (!cleaned.is_empty()).then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_acquisition_section_and_drops_boilerplate() {
        let page = "Intro text.\n\n== Acquisition ==\nMesa's main blueprint can be purchased from the Market.  Parts drop from  Mutalist Alad V.\n\nAll drop rates data is obtained from DE's official drop tables.\nSee Mission Rewards#Standard Missions for definitions.\nvisit here.\n=== Vaulted ===\nNot vaulted.\n=== Empty ===\n\n== Crafting ==\nOrokin Cell.\n";
        let guide = guide_from_text(page).unwrap();
        assert_eq!(
            guide,
            [
                GuideLine::Text(
                    "Mesa's main blueprint can be purchased from the Market. Parts drop from Mutalist Alad V.".into()
                ),
                GuideLine::Heading("Vaulted".into()),
                GuideLine::Text("Not vaulted.".into()),
            ]
        );
    }

    #[test]
    fn falls_back_to_a_resource_pages_locations_section() {
        let page = "== Locations ==\nDrops on Venus.\n== Usage ==\nEverything.";
        assert_eq!(
            guide_from_text(page).unwrap(),
            [GuideLine::Text("Drops on Venus.".into())]
        );
        assert!(guide_from_text("== Notes ==\nNothing about getting it.").is_none());
    }

    #[test]
    fn addresses_pages_by_title() {
        assert_eq!(
            page_url("Ash Prime"),
            "https://wiki.warframe.com/w/Ash_Prime"
        );
        assert_eq!(
            page_url("Nitain Extract"),
            "https://wiki.warframe.com/w/Nitain_Extract"
        );
    }
}

/// One condensed point. `depth` 1 is a detail under the point before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuidePoint {
    pub text: String,
    pub depth: u8,
    /// A sub-heading from the page ("Vaulted", "Market"), not a point.
    pub heading: bool,
    /// `text` split into plain runs and the key words worth picking out.
    pub spans: Vec<Span>,
}

/// What a highlighted word is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanKind {
    Text,
    Quest,
    Resource,
    Vendor,
    Place,
    Enemy,
    Number,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Span {
    pub text: String,
    pub kind: SpanKind,
}

/// The people who sell things. "Eleanor of The Hex" is cut to "Eleanor": the person is who you
/// go to, the group is just who they belong to.
const VENDOR_PEOPLE: &[&str] = &[
    "Eleanor",
    "Arthur",
    "Aoi",
    "Quincy",
    "Amir",
    "Lettie",
    "Flare",
    "Kaya",
    "Minerva",
    "Velimir",
    "Aspirant Zorba",
    "Cephalon Melica",
    "Hunhow",
    "Chipper",
    "Ergo Glast",
    "Palladino",
    "Nakak",
    "Hai-Luk",
    "Fisher Hai-Luk",
    "Old Man Suumbaat",
    "Master Teasonai",
    "Smokefinger",
    "Rude Zuud",
    "Legs",
    "Daughter",
    "Son",
    "Roky",
    "The Business",
    "Darvo",
    "Maroo",
    "Ordis",
    "Tagfer",
    "Bonne",
    "Hombask",
    "Marie Leroux",
    "Marie",
    "Lyon Allard",
    "Lyon",
    "Cephalon Cy",
    "Clem",
    "Nora Night",
    "Fibonacci",
    "Archimedean Yonta",
    "Dominus Thrax",
];
/// Enemies and bosses something drops from.
const ENEMIES: [&str; 46] = [
    "Technocyte Coda",
    "Technocyte",
    "Kuva Lich",
    "Sister of Parvos",
    "Mutalist Alad V",
    "Alad V",
    "Nihil",
    "Entropic Eximus",
    "Hollow Thrax Centurion",
    "Hollow Thrax Legatus",
    "Thrax Centurion",
    "Thrax Legatus",
    "Necramech",
    "Necramechs",
    "Eidolon Teralyst",
    "Eidolon Gantulyst",
    "Eidolon Hydrolyst",
    "Teralyst",
    "Gantulyst",
    "Hydrolyst",
    "Profit-Taker",
    "Exploiter Orb",
    "Lephantis",
    "Ropalolyst",
    "Corrupted Vor",
    "Captain Vor",
    "Lech Kril",
    "Kela De Thaym",
    "Tyl Regor",
    "Vay Hek",
    "Sargas Ruk",
    "Ambulas",
    "Raptors",
    "Hyena Pack",
    "Jackal",
    "Phorid",
    "Orowyrm",
    "Archon Amar",
    "Archon Boreal",
    "Archon Nira",
    "Zealoid Prelate",
    "Juggernaut",
    "Wolf of Saturn Six",
    "Fragmented One",
    "Acolyte",
    "Stalker",
];
/// Vendors, dojo labs and other places to buy or research from, which no catalogue lists.
const VENDORS: &[&str] = &[
    "Cephalon Simaris",
    "Baro Ki'Teer",
    "Little Duck",
    "Father",
    "Ticker",
    "Market",
    "Nightwave",
    "Arbitration Honors",
    "Teshin's Cave",
    "Teshin",
    "Varzia",
    "Cavalero",
    "Bird 3",
    "Loid",
    "Archimedean Yonta",
    "Acrithis",
    "Nightcap",
    "Grandmother",
    "Hok",
    "Konzu",
    "Eudico",
    "Mother",
    "Otak",
    "Roathe",
    "Fibonacci",
    "Koumei's Shrine",
    "Tenno Lab",
    "Bio Lab",
    "Chem Lab",
    "Energy Lab",
    "Orokin Lab",
    "Ventkids' Bash Lab",
    "Bash Lab",
    "Dagath's Hollow",
    "Crimson Branch",
    "Dojo",
    "Ventkids",
    "Quill Onkko",
    "Solaris United",
    "Vox Solaris",
    "Entrati",
    "Ostron",
    "The Quills",
    "Necraloid",
    "The Holdfasts",
    "Cavia",
    "The Hex",
    "Conclave",
    "Steel Meridian",
    "Arbiters of Hexis",
    "Cephalon Suda",
    "The Perrin Sequence",
    "Red Veil",
    "New Loka",
];
/// Places the node list does not name.
const PLACES: [&str; 31] = [
    "Cambion Drift",
    "Orb Vallis",
    "Plains of Eidolon",
    "Narmer",
    "Steel Path",
    "Void Storm",
    "Railjack",
    "Duviri",
    "The Circuit",
    "Zariman",
    "Sanctum Anatomica",
    "Höllvania",
    "Kuva Fortress",
    "Relay",
    "Höllvania Central Mall",
    "La Cathédrale",
    "La Cathėdrale",
    "Scoria's Angel",
    "The Kuva Wytch",
    "Pontis Tower",
    "Dormizone",
    "Isleweaver",
    "Chrysalith",
    "Zariman Ten Zero",
    "Yuvan Peak",
    "Conjunction Survival",
    "Isolation Vault",
    "Isolation Vaults",
    "The Perita Rebellion",
    "The Descendia",
    "Kahl's Garrison",
];
/// Currencies and standing, which are not items.
const CURRENCIES: [&str; 12] = [
    "Vitus Essence",
    "Nitain Extract",
    "Orokin Cell",
    "Standing",
    "Void Traces",
    "Ducats",
    "Credits",
    "Platinum",
    "Endo",
    "Steel Essence",
    "Regal Aya",
    "Aya",
];

/// The names worth highlighting, matched whole-word and ignoring case.
pub struct Glossary {
    matcher: aho_corasick::AhoCorasick,
    kinds: Vec<SpanKind>,
}

impl Glossary {
    /// `entries` from the catalogue (quests, resources, nodes, planets); vendors, places and
    /// currencies are added here, and win where a name is both.
    pub fn new(entries: impl IntoIterator<Item = (String, SpanKind)>) -> Option<Self> {
        let mut seen = std::collections::HashSet::new();
        let mut names = Vec::new();
        let mut kinds = Vec::new();
        let fixed = VENDOR_PEOPLE
            .iter()
            .chain(VENDORS.iter())
            .map(|name| ((*name).to_owned(), SpanKind::Vendor))
            .chain(
                ENEMIES
                    .iter()
                    .map(|name| ((*name).to_owned(), SpanKind::Enemy)),
            )
            .chain(
                PLACES
                    .iter()
                    .map(|name| ((*name).to_owned(), SpanKind::Place)),
            )
            .chain(
                CURRENCIES
                    .iter()
                    .map(|name| ((*name).to_owned(), SpanKind::Resource)),
            );
        for (name, kind) in fixed.chain(entries) {
            if name.chars().count() < 3 || !seen.insert(name.to_lowercase()) {
                continue;
            }
            names.push(name);
            kinds.push(kind);
        }
        let matcher = aho_corasick::AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .match_kind(aho_corasick::MatchKind::LeftmostLongest)
            .build(&names)
            .ok()?;
        Some(Self { matcher, kinds })
    }
}

fn number_pattern() -> &'static regex::Regex {
    static NUMBER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    NUMBER.get_or_init(|| {
        regex::Regex::new(
            r"(?:lvl |Rank |Tier )?\d[\d,.]*(?:-\d[\d,.]*)?%?(?: - [A-Z][a-z]+(?: [A-Z][a-z]+)?)?",
        )
        .expect("number pattern")
    })
}

/// Cut a point into plain text and highlighted names and numbers.
pub fn spans(text: &str, glossary: Option<&Glossary>) -> Vec<Span> {
    let is_word = |c: char| c.is_alphanumeric();
    let mut marks: Vec<(usize, usize, SpanKind)> = Vec::new();
    if let Some(glossary) = glossary {
        for found in glossary.matcher.find_iter(text) {
            let before = text[..found.start()].chars().next_back();
            let after = text[found.end()..].chars().next();
            if before.is_some_and(is_word) || after.is_some_and(is_word) {
                continue;
            }
            let mut kind = glossary.kinds[found.pattern().as_usize()];
            // "The Hex Quest": the group's name is the quest's name.
            if kind == SpanKind::Vendor && text[found.end()..].to_lowercase().starts_with(" quest")
            {
                kind = SpanKind::Quest;
            }
            marks.push((found.start(), found.end(), kind));
        }
    }
    for found in number_pattern().find_iter(text) {
        let before = text[..found.start()].chars().next_back();
        if before.is_some_and(char::is_alphabetic) {
            continue;
        }
        let number = found.as_str().trim_end_matches(['.', ',']);
        let end = found.start() + number.len();
        if marks
            .iter()
            .all(|(start, stop, _)| end <= *start || found.start() >= *stop)
        {
            marks.push((found.start(), end, SpanKind::Number));
        }
    }
    marks.sort_by_key(|(start, _, _)| *start);
    let mut out = Vec::new();
    let mut at = 0;
    for (start, end, kind) in marks {
        if start < at {
            continue;
        }
        if start > at {
            out.push(Span {
                text: text[at..start].to_owned(),
                kind: SpanKind::Text,
            });
        }
        out.push(Span {
            text: text[start..end].to_owned(),
            kind,
        });
        at = end;
    }
    if at < text.len() {
        out.push(Span {
            text: text[at..].to_owned(),
            kind: SpanKind::Text,
        });
    }
    out
}

/// Words that mark a sentence as saying where something comes from.
const SOURCE_WORDS: [&str; 24] = [
    "buy",
    "purchase",
    "reward",
    "research",
    "drop",
    "bount",
    "quest",
    "market",
    "vendor",
    "standing",
    "simaris",
    "baro",
    "relic",
    "nightwave",
    "invasion",
    "mission",
    "assassinat",
    "lab",
    "obtain",
    "acquire",
    "craft",
    "earn",
    "farm",
    "sold",
];
/// Openings of sentences that comment rather than inform.
const ASIDES: [&str; 21] = [
    "Following",
    "Previously",
    "Prior to",
    "However",
    "Unlike",
    "Thus",
    "While",
    "Even",
    "Note",
    "Once",
    "These",
    "This ",
    "Also unlike",
    "A second",
    "To unlock",
    "After the",
    "The trade",
    "Each mission is guaranteed",
    "Purchasing",
    "It is",
    "Baro Ki'Teer's stock",
];

/// How much a point is worth keeping in the summary.
fn relevance(point: &GuidePoint, rewritten: bool) -> i32 {
    let lower = point.text.to_lowercase();
    let mut score = 0;
    if rewritten {
        score += 3;
    }
    if SOURCE_WORDS.iter().any(|word| lower.contains(word)) {
        score += 2;
    }
    if point
        .spans
        .iter()
        .any(|span| matches!(span.kind, SpanKind::Quest | SpanKind::Vendor))
    {
        score += 1;
    }
    if ASIDES.iter().any(|aside| point.text.starts_with(aside)) {
        score -= 6;
    }
    if point.text.len() > 140 {
        score -= 1;
    }
    score
}

/// Abbreviations whose full stop does not end a sentence.
const ABBREVIATIONS: [&str; 8] = ["lvl", "e.g", "i.e", "approx", "vs", "etc", "no", "Lv"];

fn sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for index in 0..chars.len() {
        if !matches!(chars[index], '.' | '!' | '?') {
            continue;
        }
        let next_is_space = chars.get(index + 1).is_some_and(|c| c.is_whitespace());
        let then_upper = chars
            .get(index + 2)
            .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit());
        if !(next_is_space && then_upper) {
            continue;
        }
        let word: String = chars[start..index]
            .iter()
            .rev()
            .take_while(|c| !c.is_whitespace())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if ABBREVIATIONS
            .iter()
            .any(|abbr| word.eq_ignore_ascii_case(abbr))
        {
            continue;
        }
        out.push(
            chars[start..=index]
                .iter()
                .collect::<String>()
                .trim()
                .to_owned(),
        );
        start = index + 1;
    }
    let rest: String = chars[start..].iter().collect();
    if !rest.trim().is_empty() {
        out.push(rest.trim().to_owned());
    }
    out
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Wordy phrasings and what they mean, tried in order on each sentence. `{s}` is the thing being
/// got, `{o}` where from.
fn rewrites() -> &'static [(regex::Regex, &'static str)] {
    static RULES: std::sync::OnceLock<Vec<(regex::Regex, &'static str)>> =
        std::sync::OnceLock::new();
    RULES.get_or_init(|| {
        [
            (r"(?i)^additional copies(?: of [^,]+?)? can (?:also )?be (?:bought|purchased) from (?-i:the )?(?P<o>.+)$", "Extra copies: buy from ${o}"),
            (r"(?i)^additional (?P<s>.+?) can (?:also )?be (?:bought|purchased) from (?-i:the )?(?P<o>.+)$", "Extra ${s}: buy from ${o}"),
            (r"(?i)^(?P<s>.+?) (?:is|are) (?:awarded|given|rewarded|received)(?: to players)? (?:up)?on (?-i:the )?complet(?:ion of|ing) (?-i:the )?(?P<o>.+)$", "${s}: reward for ${o}"),
            (r"(?i)^(?P<s>.+?) (?:is|are) (?:awarded|given|rewarded|received)(?: to players)? (?:from|by|for|after) (?-i:the )?(?P<o>.+)$", "${s}: reward from ${o}"),
            (r"(?i)^(?P<s>.+?) (?:can|may|could) (?:also )?be (?:purchased|bought)(?: directly)? (?:from|at|in) (?-i:the )?(?P<o>.+)$", "${s}: buy from ${o}"),
            (r"(?i)^(?P<s>.+?) (?:can|may) (?:also )?be researched (?:from|in|at) (?-i:the )?(?P<o>.+)$", "${s}: research in ${o}"),
            (r"(?i)^(?P<s>.+?) (?:is|are|can be|may be|can also be) (?:acquired|obtained|earned|found|dropped|farmed) by (?P<v>defeating|completing|vanquishing|killing|playing) (?P<o>.+)$", "${s}: ${v} ${o}"),
            (r"(?i)^(?P<s>.+?) (?:is|are|can be|may be|can also be) (?:acquired|obtained|earned|found|dropped|farmed) (?:(?:from|during|in|through|via) (?-i:the )?)?(?P<o>.+)$", "${s}: ${o}"),
            (r"(?i)^(?P<s>.+?) (?:is|are) (?:available|sold) for (?P<c>[\d,]+(?: [A-Za-z']+)?) (?:from|at) (?-i:the )?(?P<o>.+)$", "${s}: buy from ${o} for ${c}"),
            (r"(?i)^(?P<s>.+?) (?:is|are) (?:obtainable|available|sold) (?:from|during|in|through|by|at) (?-i:the )?(?P<o>.+)$", "${s}: ${o}"),
            (r"(?i)^(?P<s>.+?) (?:is|are) (?:purchased|bought) (?:from|at) (?-i:the )?(?P<o>.+)$", "${s}: buy from ${o}"),
            (r"(?i)^(?P<s>.+?) drops? from (?-i:the )?(?P<o>.+)$", "${s}: drops from ${o}"),
            (r"(?i)^(?P<s>[^,]+?) (?:is|are) obtained by (?P<o>.+)$", "${s}: ${o}"),
            (r"(?i)^(?:primarily|mainly) (?:obtained|acquired) from (?P<o>.+)$", "Mainly from ${o}"),
            (r"(?i)^(?:it )?(?:can|may) (?:also )?be (?:purchased|bought)(?: directly)? (?:from|at|in) (?-i:the )?(?P<o>.+)$", "Buy from ${o}"),
            (r"(?i)^(?:it )?(?:can|may) (?:also )?be (?:acquired|obtained|earned|found|farmed) (?:from|in|during|through|via) (?-i:the )?(?P<o>.+)$", "From ${o}"),
            (r"(?i)^(?:it )?(?:can|may) (?:also )?be researched (?:from|in|at) (?-i:the )?(?P<o>.+)$", "Research in ${o}"),
            (r"(?i)^additionally,? requires (?P<o>.+)$", "Also needs ${o}"),
            (r"(?i)^requires (?P<o>.+)$", "Needs ${o}"),
            // A list item: "Systems from lvl 30-40", "Chassis - from lvl 40-60".
            (r"^(?P<s>[A-Z][\w']*(?: [A-Z][\w']*){0,3})(?: -)? from (?P<o>.+)$", "${s}: ${o}"),
        ]
        .into_iter()
        .filter_map(|(pattern, template)| Some((regex::Regex::new(pattern).ok()?, template)))
        .collect()
    })
}

/// Phrases that add nothing, removed wherever they appear.
const FILLER: [(&str, &str); 14] = [
    ("Alternatively ", "Or: "),
    (" which are dropped by ", " dropped by "),
    ("Note that ", ""),
    ("Additionally, ", ""),
    ("Alternatively, ", "Or: "),
    ("It should be noted that ", ""),
    (" in order to ", " to "),
    (" upon ", " on "),
    (" either ", " "),
    ("players can ", "you can "),
    ("Players can ", "You can "),
    (" the player's ", " your "),
    ("component blueprints", "part blueprints"),
    (" - from ", " from "),
];

/// "Xaku's main blueprint …" → "main blueprint …": the item is already named above.
fn without_subject(sentence: &str, item: &str) -> String {
    for prefix in [
        format!("The {item}'s "),
        format!("{item}'s "),
        format!("The {item} "),
        format!("{item} "),
    ] {
        if let Some(rest) = sentence.strip_prefix(&prefix) {
            // "Nataruk is given …" keeps a subject to hang the point on.
            return if rest.starts_with("is ")
                || rest.starts_with("can ")
                || rest.starts_with("are ")
            {
                format!("It {rest}")
            } else {
                rest.to_owned()
            };
        }
    }
    sentence.to_owned()
}

/// Cuts that make a point shorter without losing where to go: the group after a vendor's name,
/// access requirements in brackets, per-rotation quantities, and leftover pronouns.
fn trim_detail(text: &str) -> String {
    static RULES: std::sync::OnceLock<Vec<(regex::Regex, String)>> = std::sync::OnceLock::new();
    let rules = RULES.get_or_init(|| {
        let people = VENDOR_PEOPLE
            .iter()
            .map(|person| regex::escape(person))
            .collect::<Vec<_>>()
            .join("|");
        [
            // "Eleanor of The Hex" → "Eleanor".
            (format!(r"\b(?P<p>{people}) of (?:the |The )?[A-Z][\w']*(?: [A-Z][\w']*)*"), "${p}".to_owned()),
            // "(requires completion of X to access)".
            (r"\s*\([^()]*(?:requires|access|complet)[^()]*\)".to_owned(), String::new()),
            // "in quantities of 3 (Yuvarium), 5 (…) per rotation".
            (r"\s*in quantities of .*? per rotation".to_owned(), String::new()),
            (r"\s*that appears? at the end of [^,.]*".to_owned(), String::new()),
            (r",? (?:obtained|awarded|earned) (?:from|by) (?:vanquishing|defeating|killing) (?:an? |the )?".to_owned(), " from ".to_owned()),
            (r", awarded from ".to_owned(), ", from ".to_owned()),
            // "130 for the each component blueprint and 400 for the warframe blueprint, 790 in total".
            (r"(?P<a>[\d,]+) for (?:the )?each (?:component|part) blueprint and (?P<b>[\d,]+) for the (?:\w+ )?blueprint, (?P<t>[\d,]+) in total".to_owned(), "${t} total (${a} per part, ${b} main)".to_owned()),
            (r"(?i)\b(?:they|these|them): ".to_owned(), String::new()),
            (r"Or: Or: ".to_owned(), "Or: ".to_owned()),
            (r",? whose access requires [^,.]*".to_owned(), String::new()),
            (r",? requiring (?:players|you) to be at (?P<r>Rank [^,]+?) to (?:purchase|buy)".to_owned(), ", at ${r}".to_owned()),
            (r" available after completing ".to_owned(), " after ".to_owned()),
            (r"(?i)^while (?:the )?".to_owned(), String::new()),
            (r" from mission completion plus shooting down targets from [^,.]*".to_owned(), String::new()),
            (r" respectively".to_owned(), String::new()),
            (r"(?i)^Or: the blueprints: ".to_owned(), "Or: ".to_owned()),
        ]
        .into_iter()
        .filter_map(|(pattern, to)| Some((regex::Regex::new(&pattern).ok()?, to)))
        .collect()
    });
    let mut text = text.to_owned();
    for (rule, to) in rules {
        text = rule.replace_all(&text, to.as_str()).into_owned();
    }
    text
}

/// The condensed sentence, and whether a rewrite rule recognised it as a source.
fn condense_sentence_marked(sentence: &str, item: &str) -> (String, bool) {
    // "Alternatively, upon completion of X, Mesa's … from Y" → "Or: … Y, after X".
    static LEAD: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let lead = LEAD.get_or_init(|| {
        regex::Regex::new(r"^(?P<or>Alternatively, )?(?i:upon|on|after) (?i:the )?complet(?:ion of|ing) (?P<q>[^,]+), (?P<rest>.+)$").ok()
    });
    if let Some(captures) = lead.as_ref().and_then(|lead| lead.captures(sentence)) {
        let (rest, rewritten) = condense_sentence_marked(&captures["rest"], item);
        let or = if captures.name("or").is_some() {
            "Or: "
        } else {
            ""
        };
        return (
            format!("{or}{rest}, after {}", captures["q"].trim_end_matches('.')),
            rewritten,
        );
    }
    let sentence = sentence.trim_end_matches('.');
    let sentence = sentence.strip_prefix("the ").unwrap_or(sentence);
    let sentence = ["His ", "Her ", "Its ", "Their "]
        .iter()
        .find_map(|pronoun| sentence.strip_prefix(pronoun))
        .unwrap_or(sentence);
    let mut text = without_subject(sentence, item);
    // The item named mid-sentence, after a leading word: "Mesa's main …".
    text = text.replace(&format!("{item}'s "), "");
    text = text
        .replace(&format!(" for the {item}"), "")
        .replace(&format!(" for {item}"), "");
    text = text.replace(&format!(" {item} blueprint"), " blueprint");
    for (from, to) in FILLER {
        text = text.replace(from, to);
    }
    let mut rewritten = false;
    for (rule, template) in rewrites() {
        if rule.is_match(&text) {
            text = rule.replace(&text, *template).into_owned();
            rewritten = true;
            break;
        }
    }
    // A trailing aside on a source line: ", complete with a free weapon slot ...".
    if let Some(cut) = text.find(", complete with ") {
        text.truncate(cut);
    }
    let text = trim_detail(&text.replace("It: ", "").replace("It ", ""));
    (capitalised(text.trim()), rewritten)
}

/// The guide as short points: one per sentence, wordy phrasing cut, a sentence that lists
/// several sources ("X: a, b; c") broken into a point and its details, and commentary left out.
/// Names and numbers worth noticing are split out as spans.
pub fn condense(guide: &[GuideLine], item: &str, glossary: Option<&Glossary>) -> Vec<GuidePoint> {
    // (point, recognised as a source).
    let mut raw: Vec<(GuidePoint, bool)> = Vec::new();
    let point = |text: String, depth: u8, heading: bool| GuidePoint {
        spans: spans(&text, glossary),
        text,
        depth,
        heading,
    };
    // Inside a "History" sub-section: what used to be true, skipped.
    let mut skipping = false;
    // After a sentence ending "...as follows:", short lines are its list.
    let mut list_open = false;
    for line in guide {
        match line {
            GuideLine::Heading(title) => {
                skipping = title.to_lowercase().contains("history");
                list_open = false;
                if !skipping {
                    raw.push((point(title.clone(), 0, true), false));
                }
            }
            GuideLine::Text(_) if skipping => {}
            GuideLine::Text(paragraph)
                if list_open && paragraph.len() <= 140 && sentences(paragraph).len() == 1 =>
            {
                let (text, rewritten) = condense_sentence_marked(paragraph, item);
                raw.push((point(text, 1, false), rewritten));
            }
            GuideLine::Text(paragraph) => {
                list_open = paragraph.trim_end().ends_with(':');
                for sentence in sentences(paragraph) {
                    if sentence.ends_with(':') && sentence.len() < 40 {
                        raw.push((
                            point(capitalised(sentence.trim_end_matches(':').trim()), 0, true),
                            false,
                        ));
                        continue;
                    }
                    let mut parts = sentence.split("; ");
                    let first = parts.next().unwrap_or_default();
                    let (head, detail) = match first.split_once(": ") {
                        Some((head, detail)) if detail.len() > 40 => (head, Some(detail)),
                        _ => (first, None),
                    };
                    let (text, rewritten) = condense_sentence_marked(head, item);
                    raw.push((point(text, 0, false), rewritten));
                    let details = detail
                        .into_iter()
                        .flat_map(|detail| detail.split(", "))
                        .flat_map(|piece| {
                            let mut pieces = Vec::new();
                            let mut rest = piece;
                            while let Some(at) = rest
                                .find(" and ")
                                .filter(|at| rest[at + 5..].starts_with(|c: char| c.is_uppercase()))
                            {
                                pieces.push(&rest[..at]);
                                rest = &rest[at + 5..];
                            }
                            pieces.push(rest);
                            pieces
                        })
                        .map(str::to_owned)
                        .chain(parts.map(str::to_owned));
                    for detail in details {
                        let (text, rewritten) =
                            condense_sentence_marked(detail.trim_start_matches("and "), item);
                        if !text.is_empty() {
                            raw.push((point(text, 1, false), rewritten));
                        }
                    }
                }
            }
        }
    }

    // Keep what says where to get it; a detail only under a kept point, short, and a few at most.
    let mut kept: Vec<GuidePoint> = Vec::new();
    let mut parent_kept = false;
    let mut details_under = 0;
    for (point, rewritten) in raw {
        if point.text.is_empty() || (!point.heading && !point.text.contains(' ')) {
            continue;
        }
        if point.heading {
            kept.push(point);
            parent_kept = false;
            continue;
        }
        if point.depth == 0 {
            parent_kept = relevance(&point, rewritten) >= 2;
            details_under = 0;
            if parent_kept {
                kept.push(point);
            }
        } else if parent_kept && point.text.len() <= 90 && details_under < 4 {
            details_under += 1;
            kept.push(point);
        }
    }
    // A heading left with nothing under it.
    let mut out: Vec<GuidePoint> = Vec::with_capacity(kept.len());
    for (index, point) in kept.iter().enumerate() {
        let empty_heading = point.heading && kept.get(index + 1).is_none_or(|next| next.heading);
        if !empty_heading {
            out.push(point.clone());
        }
    }
    out
}

#[cfg(test)]
mod condense_tests {
    use super::*;

    fn show(item: &str, text: &str) -> Vec<String> {
        condense(&[GuideLine::Text(text.into())], item, None)
            .into_iter()
            .map(|p| format!("{}{}", "  ".repeat(p.depth.into()), p.text))
            .collect()
    }

    #[test]
    fn real_wiki_sentences_come_out_short() {
        let xaku = show(
            "Xaku",
            "Xaku's main blueprint is awarded upon completion of the Heart of Deimos quest. Xaku's component blueprints are acquired from Cambion Drift Bounties: the Neuroptics are obtained from Bounties lvl 15-25, Systems from lvl 30-40 and Chassis - from either lvl 40-60 or Steel Path lvl 100; each of those can be acquired from any stage beyond the first one.",
        );
        let nataruk = show(
            "Nataruk",
            "Nataruk is given upon completion of The New War, complete with a free weapon slot and a pre-installed Orokin Catalyst. Additional copies of Nataruk can be bought from Cephalon Simaris for 100,000.",
        );
        let zakti = show(
            "Zakti",
            "The Zakti's blueprint can be researched from the Tenno Lab in the dojo.",
        );
        let gyromag = show(
            "Gyromag Systems",
            "Can be purchased from Little Duck for 1,000 at Rank 1 - Operative.",
        );
        let mesa = show(
            "Mesa",
            "Mesa's main blueprint can be purchased from the Market. Alternatively, upon completion of The Duviri Paradox, Mesa's main and component blueprints can be earned from The Circuit.",
        );
        for lines in [&xaku, &nataruk, &zakti, &gyromag, &mesa] {
            println!("{}\n", lines.join("\n"));
        }
        assert_eq!(xaku[0], "Main blueprint: reward for Heart of Deimos quest");
        assert_eq!(xaku[1], "Part blueprints: Cambion Drift Bounties");
        assert_eq!(xaku[2], "  Neuroptics: Bounties lvl 15-25");
        assert_eq!(xaku[3], "  Systems: lvl 30-40");
        assert_eq!(xaku[4], "  Chassis: lvl 40-60 or Steel Path lvl 100");
        assert_eq!(nataruk[0], "Reward for The New War");
        assert_eq!(
            mesa[1],
            "Or: Main and part blueprints: The Circuit, after The Duviri Paradox"
        );
        assert_eq!(
            nataruk[1],
            "Extra copies: buy from Cephalon Simaris for 100,000"
        );
        assert_eq!(zakti[0], "Blueprint: research in Tenno Lab in the dojo");
        assert_eq!(
            gyromag[0],
            "Buy from Little Duck for 1,000 at Rank 1 - Operative"
        );
        assert_eq!(mesa[0], "Main blueprint: buy from Market");
    }

    #[test]
    fn splits_sentences_but_not_abbreviations() {
        assert_eq!(
            sentences("Bounties lvl. 15. Then more."),
            ["Bounties lvl. 15.", "Then more."]
        );
    }

    fn glossary() -> Glossary {
        Glossary::new([
            ("Heart Of Deimos".to_owned(), SpanKind::Quest),
            ("Gyromag Systems".to_owned(), SpanKind::Resource),
            ("Sedna".to_owned(), SpanKind::Place),
        ])
        .unwrap()
    }

    #[test]
    fn highlights_quests_vendors_resources_places_and_numbers() {
        let spans = spans(
            "Reward for Heart of Deimos quest; buy Gyromag Systems from Little Duck for 1,000 on Sedna.",
            Some(&glossary()),
        );
        let marked: Vec<(&str, SpanKind)> = spans
            .iter()
            .filter(|span| span.kind != SpanKind::Text)
            .map(|span| (span.text.as_str(), span.kind))
            .collect();
        assert_eq!(
            marked,
            [
                ("Heart of Deimos", SpanKind::Quest),
                ("Gyromag Systems", SpanKind::Resource),
                ("Little Duck", SpanKind::Vendor),
                ("1,000", SpanKind::Number),
                ("Sedna", SpanKind::Place),
            ]
        );
        let joined: String = spans.iter().map(|span| span.text.as_str()).collect();
        assert!(joined.ends_with("Sedna."), "nothing is lost between spans");
    }

    #[test]
    fn commentary_is_left_out_of_the_summary() {
        let points = condense(
            &[GuideLine::Text(
                "Kuva Ogris is obtained by vanquishing a Kuva Lich who generated with one equipped. While the weapon itself is not tradeable, a converted Kuva Lich can be traded. However, the recipient must not have any active Lich.".into(),
            )],
            "Kuva Ogris",
            Some(&glossary()),
        );
        let texts: Vec<&str> = points.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            texts,
            ["Vanquishing a Kuva Lich who generated with one equipped"]
        );
    }
}

#[cfg(test)]
mod number_tests {
    use super::*;

    #[test]
    fn numbers_keep_ranges_decimals_and_rank_titles_whole() {
        let numbers: Vec<String> = spans(
            "3.57-4.72% at Rank 5 - Old Mate, then lvl 15-25 for 1,000.",
            None,
        )
        .into_iter()
        .filter(|span| span.kind == SpanKind::Number)
        .map(|span| span.text)
        .collect();
        assert_eq!(
            numbers,
            ["3.57-4.72%", "Rank 5 - Old Mate", "lvl 15-25", "1,000"]
        );
    }

    #[test]
    fn names_the_vendor_not_their_group_and_marks_enemies() {
        let glossary = Glossary::new([("Live Heartcell".to_owned(), SpanKind::Resource)]).unwrap();
        let guide = [GuideLine::Text("Coda Pathocyst is purchased from Eleanor of The Hex in the Höllvania Central Mall for 10 Live Heartcell obtained from vanquishing a Technocyte Coda.".to_owned())];
        let points = condense(&guide, "Coda Pathocyst", Some(&glossary));
        assert_eq!(
            points[0].text,
            "Buy from Eleanor in the Höllvania Central Mall for 10 Live Heartcell from Technocyte Coda"
        );
        let kind = |word: &str| {
            points[0]
                .spans
                .iter()
                .find(|span| span.text == word)
                .map(|span| span.kind)
        };
        assert_eq!(kind("Eleanor"), Some(SpanKind::Vendor));
        assert_eq!(kind("Technocyte Coda"), Some(SpanKind::Enemy));
    }
}
