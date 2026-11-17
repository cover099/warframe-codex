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
