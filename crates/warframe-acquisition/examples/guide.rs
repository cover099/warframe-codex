//! Dev tool: print an item's how-to-get guide as the app shows it, with highlights marked.
//! `cargo run -p warframe-acquisition --example guide -- "Coda Pathocyst" Revenant`
fn main() {
    let home = std::env::var("HOME").expect("HOME");
    let bytes = std::fs::read(format!(
        "{home}/.local/share/local.tennoscope-local/catalog/catalog-generation.json"
    ))
    .expect("the app's catalogue");
    let catalog = warframe_acquisition::FoundryCatalog::from_wfcd_json(&bytes).expect("catalogue");
    let glossary = catalog.glossary();
    for title in std::env::args().skip(1) {
        println!("===== {title}");
        let text = warframe_acquisition::fetch_page_text(&title)
            .ok()
            .flatten()
            .unwrap_or_default();
        let Some(guide) = warframe_acquisition::guide_from_text(&text) else {
            println!("(no guide)");
            continue;
        };
        for point in warframe_acquisition::condense(&guide, &title, glossary.as_ref()) {
            let marked: String = point
                .spans
                .iter()
                .map(|span| match span.kind {
                    warframe_acquisition::SpanKind::Text => span.text.clone(),
                    kind => format!("[{}:{kind:?}]", span.text),
                })
                .collect();
            let lead = if point.heading { "# " } else { "- " };
            println!("{}{lead}{marked}", "  ".repeat(usize::from(point.depth)));
        }
    }
}
