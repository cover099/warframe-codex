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
const FILLER: [(&str, &str); 12] = [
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

fn condense_sentence(sentence: &str, item: &str) -> String {
    // "Alternatively, upon completion of X, Mesa's … from Y" → "Or: … Y, after X".
    static LEAD: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let lead = LEAD.get_or_init(|| {
        regex::Regex::new(r"^(?P<or>Alternatively, )?(?i:upon|on|after) (?i:the )?complet(?:ion of|ing) (?P<q>[^,]+), (?P<rest>.+)$").ok()
    });
    if let Some(captures) = lead.as_ref().and_then(|lead| lead.captures(sentence)) {
        let rest = condense_sentence(&captures["rest"], item);
        let or = if captures.name("or").is_some() {
            "Or: "
        } else {
            ""
        };
        return format!("{or}{rest}, after {}", captures["q"].trim_end_matches('.'));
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
    for (from, to) in FILLER {
        text = text.replace(from, to);
    }
    for (rule, template) in rewrites() {
        if rule.is_match(&text) {
            text = rule.replace(&text, *template).into_owned();
            break;
        }
    }
    let text = text.replace("It: ", "").replace("It ", "");
    capitalised(text.trim())
}

/// The guide as short points: one per sentence, wordy phrasing cut, and a sentence that lists
/// several sources ("X: a, b; c") broken into a point and its details.
pub fn condense(guide: &[GuideLine], item: &str) -> Vec<GuidePoint> {
    let mut points = Vec::new();
    // Inside a "History" sub-section: what used to be true, skipped.
    let mut skipping = false;
    // After a sentence ending "…as follows:", short lines are its list.
    let mut list_open = false;
    for line in guide {
        match line {
            GuideLine::Heading(title) => {
                skipping = title.to_lowercase().contains("history");
                list_open = false;
                if !skipping {
                    points.push(GuidePoint {
                        text: title.clone(),
                        depth: 0,
                        heading: true,
                    });
                }
            }
            GuideLine::Text(_) if skipping => {}
            GuideLine::Text(paragraph)
                if list_open && paragraph.len() <= 140 && sentences(paragraph).len() == 1 =>
            {
                points.push(GuidePoint {
                    text: condense_sentence(paragraph, item),
                    depth: 1,
                    heading: false,
                });
            }
            GuideLine::Text(paragraph) => {
                list_open = paragraph.trim_end().ends_with(':');
                for sentence in sentences(paragraph) {
                    // "Other possible sources:" introduces the lines after it.
                    if sentence.ends_with(':') && sentence.len() < 40 {
                        points.push(GuidePoint {
                            text: capitalised(sentence.trim_end_matches(':').trim()),
                            depth: 0,
                            heading: true,
                        });
                        continue;
                    }
                    let mut parts = sentence.split("; ");
                    let first = parts.next().unwrap_or_default();
                    let (head, detail) = match first.split_once(": ") {
                        Some((head, detail)) if detail.len() > 40 => (head, Some(detail)),
                        _ => (first, None),
                    };
                    points.push(GuidePoint {
                        text: condense_sentence(head, item),
                        depth: 0,
                        heading: false,
                    });
                    let details = detail
                        .into_iter()
                        .flat_map(|detail| detail.split(", "))
                        // "… lvl 30-40 and Chassis from …": a list's last item.
                        .flat_map(|item| {
                            let mut pieces = Vec::new();
                            let mut rest = item;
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
                        let text = condense_sentence(detail.trim_start_matches("and "), item);
                        if !text.is_empty() {
                            points.push(GuidePoint {
                                text,
                                depth: 1,
                                heading: false,
                            });
                        }
                    }
                }
            }
        }
    }
    points.retain(|point| !point.text.is_empty());
    points
}

#[cfg(test)]
mod condense_tests {
    use super::*;

    fn show(item: &str, text: &str) -> Vec<String> {
        condense(&[GuideLine::Text(text.into())], item)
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
        assert_eq!(
            nataruk[0],
            "Reward for The New War, complete with a free weapon slot and a pre-installed Orokin Catalyst"
        );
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
}
