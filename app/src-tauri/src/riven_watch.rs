//! Watches the riven cycle screen and grades both versions, for the riven overlay.
//!
//! While switched on, it captures the game window every couple of seconds through the same
//! capture the reward overlay uses, reads the two cards' text with Tesseract, and grades each stat
//! against the riven's own type and rank from the last inventory sync. Screen pixels only: no
//! memory read, no request.

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use image::{DynamicImage, GrayImage, Luma};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use warframe_acquisition::{ReadStat, RivenTables, parse_read_lines};

static WATCHING: AtomicBool = AtomicBool::new(false);
static LATEST: Mutex<Option<CycleReading>> = Mutex::new(None);
/// The roll target the overlay advises towards, chosen in the Rivens tab.
#[derive(Clone)]
struct OverlayGoal {
    riven_type: String,
    targets: Vec<String>,
    negative: bool,
}
static GOAL: Mutex<Option<OverlayGoal>> = Mutex::new(None);

/// Why the last poll could not look at the screen, if it could not.
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

fn set_problem(problem: Option<String>) {
    if let Ok(mut slot) = PROBLEM.lock() {
        *slot = problem;
    }
}
const POLL: Duration = Duration::from_millis(1800);
/// Misses in a row before the overlay goes away.
const MISSES_TO_HIDE: u32 = 2;

#[derive(Clone, Serialize)]
pub struct CardReading {
    title: String,
    stats: Vec<ReadStat>,
}

#[derive(Clone, Serialize)]
pub struct CycleReading {
    weapon: Option<String>,
    /// The rank the values were graded at; `None` when it was assumed.
    rank: Option<u32>,
    /// False when the riven was not found among the synced ones, so rank 8 was assumed.
    matched: bool,
    current: Option<CardReading>,
    rolled: CardReading,
    /// The target being rolled for, in words: "Blast + Critical Damage + Multishot, 3+1".
    goal: Option<String>,
    /// What to do next towards it.
    advice: Option<warframe_acquisition::Advice>,
}

/// The stats in the form the advice reads.
fn on_riven(stats: &[(String, bool, f64)]) -> Vec<warframe_acquisition::OnRiven<'_>> {
    stats
        .iter()
        .map(|(tag, curse, roll)| warframe_acquisition::OnRiven {
            tag,
            curse: *curse,
            roll: *roll,
        })
        .collect()
}

/// Advice for a reading, towards the goal set in the Rivens tab.
fn advise(tables: &RivenTables, reading: &mut CycleReading) {
    let Some(goal) = GOAL.lock().ok().and_then(|goal| goal.clone()) else {
        return;
    };
    let options = tables.stat_options(&goal.riven_type);
    let label = |tag: &str| {
        options
            .iter()
            .find(|(known, _)| known == tag)
            .map_or_else(|| tag.to_owned(), |(_, label)| label.clone())
    };
    let target = warframe_acquisition::Target {
        stats: goal.targets.iter().map(String::as_str).collect(),
        negative: goal.negative,
        melee: goal.riven_type.contains("Melee"),
        pool: options
            .iter()
            .map(|(tag, _)| tag.as_str())
            .filter(|tag| !warframe_acquisition::is_spliced(tag))
            .collect(),
    };
    let on = |card: &CardReading| -> Vec<(String, bool, f64)> {
        card.stats
            .iter()
            .filter_map(|stat| Some((stat.tag.clone()?, stat.curse, stat.roll)))
            .collect()
    };
    let rolled = on(&reading.rolled);
    let current = reading.current.as_ref().map(on);
    let rolled_view = on_riven(&rolled);
    let current_view = current.as_deref().map(on_riven);
    reading.advice = Some(warframe_acquisition::advise(
        &target,
        current_view.as_deref(),
        &rolled_view,
        &label,
    ));
    reading.goal = Some(format!(
        "{}, {}+{}",
        goal.targets
            .iter()
            .map(|tag| label(tag))
            .collect::<Vec<_>>()
            .join(" + "),
        goal.targets.len(),
        u8::from(goal.negative)
    ));
}

/// What a riven card's text can contain. Narrowing it stops a minus turning into a tilde.
const CARD_CHARACTERS: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-x.%' ";

/// A card's text box, in fractions of the game window's height from its centre (x) and top (y).
/// Measured on the cycle screen: the rolled card is centred, the current one to its left.
struct CardBox {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    /// Brightness thresholds to try, best first: the current card is drawn dimmer.
    thresholds: &'static [u8],
}

const ROLLED: CardBox = CardBox {
    left: -0.16,
    right: 0.16,
    top: 0.62,
    bottom: 0.77,
    thresholds: &[120, 100, 140],
};
const CURRENT: CardBox = CardBox {
    left: -0.52,
    right: -0.24,
    top: 0.62,
    bottom: 0.74,
    thresholds: &[70, 60, 85],
};

fn crop_text(image: &DynamicImage, area: &CardBox, threshold: u8) -> Option<GrayImage> {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let centre = width / 2.0;
    let x = (centre + area.left * height).max(0.0) as u32;
    let y = (area.top * height) as u32;
    let w = ((area.right - area.left) * height) as u32;
    let h = ((area.bottom - area.top) * height) as u32;
    if x + w > image.width() || y + h > image.height() || w == 0 || h == 0 {
        return None;
    }
    let grey = image.crop_imm(x, y, w, h).to_luma8();
    let big = image::imageops::resize(&grey, w * 3, h * 3, image::imageops::FilterType::Lanczos3);
    // Dark text on white, as Tesseract is trained.
    Some(GrayImage::from_fn(big.width(), big.height(), |px, py| {
        if big.get_pixel(px, py).0[0] > threshold {
            Luma([0])
        } else {
            Luma([255])
        }
    }))
}

fn ocr(image: &GrayImage, name: &str) -> Option<String> {
    // A name of its own per read: two readers (the watcher, a debug read, a test) must never
    // overwrite each other's image mid-read.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let path: PathBuf = std::env::temp_dir().join(format!(
        "tennoscope-riven-{}-{serial}-{name}.png",
        std::process::id()
    ));
    image.save(&path).ok()?;
    let text = crate::reward_ocr::ocr_crop_block_limited(&path, CARD_CHARACTERS).ok();
    let _ = std::fs::remove_file(&path);
    text
}

/// The first line that reads as a title: two or more words, no digits.
fn title(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| {
            line.split_whitespace().count() >= 2
                && !line.chars().any(|c| c.is_ascii_digit())
                && line.chars().filter(char::is_ascii_alphabetic).count() >= 6
        })
        .map(|line| {
            line.chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-')
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
}

/// Read one card, trying each threshold and keeping the reading that makes sense of the most
/// stats; a reading that makes sense of every line ends the search early.
fn read_card(
    image: &DynamicImage,
    area: &CardBox,
    name: &str,
    score: &dyn Fn(&str) -> (usize, usize),
) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for (attempt, threshold) in area.thresholds.iter().enumerate() {
        let Some(text) = crop_text(image, area, *threshold).and_then(|crop| ocr(&crop, name))
        else {
            continue;
        };
        let (known, lines) = score(&text);
        if attempt == 0 && lines == 0 {
            // Nothing at the best threshold: not the cycle screen, spend no more OCR on it.
            return None;
        }
        if best.as_ref().is_none_or(|(kept, _)| known > *kept) {
            let complete = known == lines && lines >= 2;
            best = Some((known, text));
            if complete {
                break;
            }
        }
    }
    best.map(|(_, text)| text)
}

/// Read the cycle screen off one frame. `None` when it is not on screen.
fn read_frame(
    image: &DynamicImage,
    tables: &RivenTables,
    rivens: &[(String, String, u32, String)],
) -> Option<CycleReading> {
    // A first, untyped score: lines that parse as stats and make sense for some riven type.
    let any_type = |text: &str| {
        let lines = parse_read_lines(text);
        let known = tables
            .riven_types()
            .map(|kind| {
                tables
                    .grade_read(kind, 8, &lines)
                    .iter()
                    .filter(|stat| stat.known)
                    .count()
            })
            .max()
            .unwrap_or(0);
        (known, lines.len())
    };
    let rolled_text = read_card(image, &ROLLED, "rolled", &any_type)?;
    let rolled_lines = parse_read_lines(&rolled_text);
    if rolled_lines.len() < 2 {
        return None;
    }
    let current_text = read_card(image, &CURRENT, "current", &any_type);
    let rolled_title = title(&rolled_text);
    let current_title = current_text.as_deref().map(title).unwrap_or_default();
    // The current card carries the riven's name from the last sync; failing that, its weapon.
    let lower = |text: &str| text.to_lowercase();
    let matched = rivens
        .iter()
        .find(|(full, ..)| !current_title.is_empty() && lower(full) == lower(&current_title))
        .or_else(|| {
            let weapon = rolled_title
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_lowercase();
            let mut same = rivens.iter().filter(|(_, weapon_name, ..)| {
                !weapon.is_empty() && lower(weapon_name).starts_with(&weapon)
            });
            let first = same.next();
            first.filter(|_| same.next().is_none())
        });
    let (riven_type, rank, weapon) = match matched {
        Some((_, weapon, rank, riven_type)) => {
            (riven_type.clone(), Some(*rank), Some(weapon.clone()))
        }
        // Not among the synced rivens: the weapon in the title gives the type; the rank is taken
        // as the maximum, which the overlay says.
        None => {
            let (kind, weapon) = tables
                .riven_type_for_title(&rolled_title)
                .or_else(|| tables.riven_type_for_title(&current_title))?;
            (kind.to_owned(), None, Some(weapon.to_owned()))
        }
    };
    // "Show Ranked" shows every value at rank 8 whatever the riven's own rank, and the toggle is
    // not read, so the rank that makes sense of the most stats is the one shown.
    let known_at = |rank: u32| {
        tables
            .grade_read(&riven_type, rank, &rolled_lines)
            .iter()
            .filter(|stat| stat.known)
            .count()
    };
    let rank_used = [rank.unwrap_or(8), 8]
        .into_iter()
        .max_by_key(|candidate| (known_at(*candidate), *candidate == 8))
        .unwrap_or(8);
    let rolled = CardReading {
        title: rolled_title,
        stats: tables.grade_read(&riven_type, rank_used, &rolled_lines),
    };
    if rolled.stats.iter().filter(|stat| stat.known).count() < 2 {
        return None;
    }
    let current = current_text.map(|text| CardReading {
        stats: tables.grade_read(&riven_type, rank_used, &parse_read_lines(&text)),
        title: current_title,
    });
    let mut reading = CycleReading {
        goal: None,
        advice: None,
        weapon,
        rank: (matched.is_some() || rank_used != 8).then_some(rank_used),
        matched: matched.is_some(),
        current: current.filter(|card| !card.stats.is_empty()),
        rolled,
    };
    advise(tables, &mut reading);
    Some(reading)
}

fn watch(app: AppHandle) {
    let Ok(app_data) = app.path().app_data_dir() else {
        return;
    };
    log::info!("riven watch: started");
    let mut capture = crate::reward_capture::GameCapture::new();
    let mut misses = 0;
    let mut shown = false;
    let mut polls: u32 = 0;
    let mut last_problem: Option<String> = None;
    while WATCHING.load(Ordering::Relaxed) {
        polls += 1;
        // Every tenth poll, the first included, says what it saw, and keeps the frame it saw, so
        // a screen that will not read can be looked at.
        let report = polls % 10 == 1;
        let reading = (|| {
            let Some(tables) = crate::rivens::tables(&app_data) else {
                set_problem(Some("The item catalog is not loaded yet.".to_owned()));
                return None;
            };
            let saved = std::fs::read(app_data.join(crate::rivens::RIVENS_FILE))
                .ok()
                .and_then(|bytes| {
                    serde_json::from_slice::<crate::rivens::SavedRivens>(&bytes).ok()
                });
            let rivens: Vec<(String, String, u32, String)> = saved
                .map(|saved| {
                    saved
                        .rivens
                        .iter()
                        .filter_map(|record| {
                            let view = tables.view(record)?;
                            Some((
                                format!("{} {}", view.weapon, view.name),
                                view.weapon,
                                record.rank,
                                record.riven_type.clone(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let frames = match capture.capture_candidates() {
                Ok(frames) => {
                    set_problem(None);
                    frames
                }
                Err(problem) => {
                    let problem = format!("Screen capture unavailable: {problem}");
                    if last_problem.as_deref() != Some(problem.as_str()) {
                        log::warn!("riven watch: {problem}");
                        last_problem = Some(problem.clone());
                    }
                    set_problem(Some(problem));
                    return None;
                }
            };
            if report {
                log::info!(
                    "riven watch: poll {polls}, {} frame(s): {}",
                    frames.len(),
                    frames
                        .iter()
                        .map(|frame| format!("{}x{}", frame.image.width(), frame.image.height()))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if let Some(frame) = frames.first() {
                    let _ = frame.image.save(app_data.join("riven-debug.png"));
                    if let Some(text) = crop_text(&frame.image, &ROLLED, ROLLED.thresholds[0])
                        .and_then(|crop| ocr(&crop, "debug"))
                    {
                        log::info!(
                            "riven watch: rolled card read {} stat line(s)",
                            parse_read_lines(&text).len()
                        );
                    }
                }
            }
            // The frame the cards were read from places the overlay: on Wayland that is the only
            // way the overlay learns where the game is, as the reward reader does it.
            frames.iter().find_map(|frame| {
                let reading = read_frame(&frame.image, &tables, &rivens)?;
                crate::reward_ocr::publish_latest_matched_rect(frame.rect);
                Some(reading)
            })
        })();
        match reading {
            Some(reading) => {
                if misses > 0 || !shown {
                    log::info!(
                        "riven watch: cycle screen read, {} stat(s) rolled",
                        reading.rolled.stats.len()
                    );
                }
                misses = 0;
                if let Ok(mut latest) = LATEST.lock() {
                    *latest = Some(reading);
                }
                let _ = app.emit("riven-cycle", ());
                if !shown {
                    crate::overlay_window::show_riven_overlay(&app);
                    shown = true;
                }
            }
            None => {
                misses += 1;
                if shown && misses >= MISSES_TO_HIDE {
                    crate::overlay_window::hide_riven_overlay(&app);
                    shown = false;
                }
            }
        }
        std::thread::sleep(POLL);
    }
    if shown {
        crate::overlay_window::hide_riven_overlay(&app);
    }
    log::info!("riven watch: stopped after {polls} poll(s)");
}

/// Set, or with no targets clear, what the overlay advises towards. `riven_id` names one of the
/// synced rivens, for its type.
#[tauri::command]
pub fn set_overlay_goal(
    riven_id: String,
    targets: Vec<String>,
    negative: bool,
    app: AppHandle,
) -> Result<(), String> {
    let goal = if targets.is_empty() {
        None
    } else {
        let app_data = app
            .path()
            .app_data_dir()
            .map_err(|error| error.to_string())?;
        let saved: crate::rivens::SavedRivens =
            std::fs::read(app_data.join(crate::rivens::RIVENS_FILE))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .ok_or("no rivens have been read yet")?;
        let record = saved
            .rivens
            .iter()
            .find(|record| record.id == riven_id)
            .ok_or("that riven is not in the last inventory read")?;
        Some(OverlayGoal {
            riven_type: record.riven_type.clone(),
            targets,
            negative,
        })
    };
    if let Ok(mut slot) = GOAL.lock() {
        *slot = goal;
    }
    Ok(())
}

/// Start or stop watching the cycle screen.
#[tauri::command]
pub fn set_riven_watch(on: bool, app: AppHandle) -> bool {
    let was = WATCHING.swap(on, Ordering::Relaxed);
    if on && !was {
        std::thread::spawn(move || watch(app));
    }
    on
}

#[derive(Serialize)]
pub struct WatchState {
    watching: bool,
    problem: Option<String>,
}

#[tauri::command]
pub fn riven_watch_state() -> WatchState {
    WatchState {
        watching: WATCHING.load(Ordering::Relaxed),
        problem: PROBLEM.lock().ok().and_then(|problem| problem.clone()),
    }
}

/// The last reading of the cycle screen.
#[tauri::command]
pub fn get_riven_cycle() -> Option<CycleReading> {
    LATEST.lock().ok().and_then(|latest| latest.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screenshot this was measured on, when it is present.
    #[test]
    #[ignore]
    fn reads_the_measured_screenshot() {
        let path = std::env::var("RIVEN_SHOT").expect("set RIVEN_SHOT to a cycle screenshot");
        let image = image::open(path).unwrap();
        for (name, area) in [("rolled", &ROLLED), ("current", &CURRENT)] {
            let text = ocr(&crop_text(&image, area, area.thresholds[0]).unwrap(), name).unwrap();
            println!("== {name}\n{text}\n{:?}", parse_read_lines(&text));
        }
    }

    #[test]
    #[ignore]
    fn reads_the_screenshot_end_to_end() {
        let path = std::env::var("RIVEN_SHOT").expect("set RIVEN_SHOT");
        let app_data = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join(".local/share/local.tennoscope-local");
        let tables = crate::rivens::tables(&app_data).unwrap();
        let saved: crate::rivens::SavedRivens = serde_json::from_slice(
            &std::fs::read(app_data.join(crate::rivens::RIVENS_FILE)).unwrap(),
        )
        .unwrap();
        let rivens: Vec<(String, String, u32, String)> = saved
            .rivens
            .iter()
            .filter_map(|record| {
                let view = tables.view(record)?;
                Some((
                    format!("{} {}", view.weapon, view.name),
                    view.weapon,
                    record.rank,
                    record.riven_type.clone(),
                ))
            })
            .collect();
        *super::GOAL.lock().unwrap() = Some(super::OverlayGoal {
            riven_type: "/Lotus/Upgrades/Mods/Randomized/LotusShotgunRandomModRare".into(),
            targets: vec![
                "WeaponFreezeDamageMod".into(),
                "WeaponCritChanceMod".into(),
                "WeaponElectricityDamageMod".into(),
            ],
            negative: true,
        });
        let reading = read_frame(&image::open(path).unwrap(), &tables, &rivens).expect("reads");
        println!("advice {:?} goal {:?}", reading.advice, reading.goal);
        println!(
            "weapon {:?} rank {:?} matched {}",
            reading.weapon, reading.rank, reading.matched
        );
        for (side, card) in [
            ("current", reading.current.as_ref()),
            ("rolled", Some(&reading.rolled)),
        ] {
            let card = card.unwrap();
            println!("{side}: {}", card.title);
            for stat in &card.stats {
                println!(
                    "   {:>8} {:<22} roll {:>5.1}% grade {:<3} curse {} known {}",
                    stat.shown, stat.label, stat.roll, stat.grade, stat.curse, stat.known
                );
            }
        }
    }
}
