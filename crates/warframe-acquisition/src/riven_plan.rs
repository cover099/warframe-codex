//! A cycling plan for a riven: the steps, locks and splices to reach a set of stats, with the
//! expected cycles and Kuva for each.
//!
//! Mechanics, from the official wiki (Update 44 and 44.1):
//! - one trait can be locked while cycling, at double the Kuva; while anything is locked the
//!   riven keeps its count of positives and negatives;
//! - a Riven Splicer combines two traits into one spliced trait, always positive, which stays
//!   locked for free, keeps the layout, and still allows one manual lock; both inputs are consumed
//!   and replaced by a random trait; a negative can be an input;
//! - only one splice per riven, and spliced traits never come from cycling.
//!
//! The odds treat each free slot as a draw without replacement from the traits that can roll.
//! The chance of a given layout (2 or 3 positives, with or without a negative) is taken as an
//! even split, which the planner says is an approximation.

use serde::Serialize;

/// Spliced trait → the pairs of traits that make it.
/// A spliced trait, the input pairs that make it, and the weapons it applies to.
type Splice = (&'static str, &'static [(&'static str, &'static str)], Scope);

const SPLICES: [Splice; 18] = [
    (
        "WeaponWeakpointDamage",
        &[
            ("WeaponDamageAmountMod", "WeaponZoomFovMod"),
            ("WeaponDamageAmountMod", "WeaponFireIterationsMod"),
        ],
        Scope::Ranged,
    ),
    (
        "WeaponWeakpointCriticalChance",
        &[
            ("WeaponCritChanceMod", "WeaponZoomFovMod"),
            ("WeaponCritChanceMod", "WeaponFireIterationsMod"),
        ],
        Scope::Ranged,
    ),
    (
        "WeaponAmmoEfficiency",
        &[
            ("WeaponClipMaxMod", "WeaponReloadSpeedMod"),
            ("WeaponRecoilReductionMod", "WeaponAmmoMaxMod"),
        ],
        Scope::Ranged,
    ),
    (
        "WeaponMagazineReloadHolstered",
        &[
            ("WeaponAmmoMaxMod", "WeaponReloadSpeedMod"),
            ("WeaponAmmoMaxMod", "WeaponClipMaxMod"),
        ],
        Scope::Ranged,
    ),
    (
        "WeaponStatusDamage",
        &[
            ("WeaponDamageAmountMod", "WeaponStunChanceMod"),
            ("WeaponMeleeDamageMod", "WeaponStunChanceMod"),
        ],
        Scope::All,
    ),
    (
        "WeaponMeleeHeavyAttackDamageMod",
        &[(
            "WeaponMeleeComboEfficiencyMod",
            "WeaponMeleeComboBonusOnHitMod",
        )],
        Scope::Melee,
    ),
    (
        "WeaponMeleeHeavyAttackChargeMod",
        &[("WeaponMeleeComboEfficiencyMod", "ComboDurationMod")],
        Scope::Melee,
    ),
    (
        "WeaponMeleeParryAngleMod",
        &[("WeaponFireRateMod", "WeaponMeleeRangeIncMod")],
        Scope::Melee,
    ),
    (
        "WeaponMeleeSlamDamageMod",
        &[("WeaponMeleeDamageMod", "WeaponFireRateMod")],
        Scope::Melee,
    ),
    (
        "WeaponGasDamageMod",
        &[("WeaponToxinDamageMod", "WeaponFireDamageMod")],
        Scope::All,
    ),
    (
        "WeaponCorrosiveDamageMod",
        &[("WeaponToxinDamageMod", "WeaponElectricityDamageMod")],
        Scope::All,
    ),
    (
        "WeaponViralDamageMod",
        &[("WeaponToxinDamageMod", "WeaponFreezeDamageMod")],
        Scope::All,
    ),
    (
        "WeaponRadiationDamageMod",
        &[("WeaponFireDamageMod", "WeaponElectricityDamageMod")],
        Scope::All,
    ),
    (
        "WeaponBlastDamageMod",
        &[("WeaponFireDamageMod", "WeaponFreezeDamageMod")],
        Scope::All,
    ),
    (
        "WeaponMagneticDamageMod",
        &[("WeaponElectricityDamageMod", "WeaponFreezeDamageMod")],
        Scope::All,
    ),
    (
        "WeaponFactionDamageOrokin",
        &[
            ("WeaponFactionDamageCorpus", "WeaponFactionDamageGrineer"),
            (
                "WeaponMeleeFactionDamageCorpus",
                "WeaponMeleeFactionDamageGrineer",
            ),
        ],
        Scope::All,
    ),
    (
        "WeaponFactionDamageTechrot",
        &[
            ("WeaponFactionDamageCorpus", "WeaponFactionDamageInfested"),
            (
                "WeaponMeleeFactionDamageCorpus",
                "WeaponMeleeFactionDamageInfested",
            ),
        ],
        Scope::All,
    ),
    (
        "WeaponFactionDamageScaldra",
        &[
            ("WeaponFactionDamageInfested", "WeaponFactionDamageGrineer"),
            (
                "WeaponMeleeFactionDamageInfested",
                "WeaponMeleeFactionDamageGrineer",
            ),
        ],
        Scope::All,
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Ranged,
    Melee,
    All,
}

/// Kuva per cycle by how many times the riven has been cycled, capped at the last.
const CYCLE_KUVA: [u64; 10] = [900, 1000, 1200, 1400, 1700, 2000, 2350, 2750, 3150, 3500];
/// Chance a cycle lands on one particular layout: 2 or 3 positives, with or without a negative.
const LAYOUT_CHANCE: f64 = 0.25;

/// Whether a tag is a spliced trait, which cycling never rolls.
pub fn is_spliced(tag: &str) -> bool {
    SPLICES.iter().any(|(result, _, _)| *result == tag)
}

/// The input pairs that make a spliced trait on a riven of this type, keeping only pairs whose
/// inputs the type can roll.
pub fn splice_inputs<'a>(result: &str, melee: bool, pool: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    SPLICES
        .iter()
        .filter(|(tag, _, scope)| {
            *tag == result
                && match scope {
                    Scope::Ranged => !melee,
                    Scope::Melee => melee,
                    Scope::All => true,
                }
        })
        .flat_map(|(_, pairs, _)| pairs.iter())
        .filter_map(|(a, b)| {
            let a = pool.iter().find(|tag| *tag == a)?;
            let b = pool.iter().find(|tag| *tag == b)?;
            Some((*a, *b))
        })
        .collect()
}

fn choose(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    (0..k).fold(1.0, |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

/// Chance at least one of `wanted` traits shows in `slots` draws from `pool` traits.
fn any_of(slots: u64, wanted: u64, pool: u64) -> f64 {
    if slots == 0 || wanted == 0 {
        return 0.0;
    }
    1.0 - choose(pool.saturating_sub(wanted), slots) / choose(pool, slots)
}

/// Chance all `wanted` traits show in `slots` draws from `pool` traits.
fn all_of(slots: u64, wanted: u64, pool: u64) -> f64 {
    if wanted > slots {
        return 0.0;
    }
    choose(pool.saturating_sub(wanted), slots - wanted) / choose(pool, slots)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanStep {
    /// What to do, e.g. "Cycle until a Heat or Cold appears, then lock it".
    pub action: String,
    /// Expected cycles for this step; 0 for a step that is an action, not cycling.
    pub cycles: f64,
    /// Kuva for those cycles, at this riven's cycle count.
    pub kuva: u64,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    pub steps: Vec<PlanStep>,
    pub cycles: f64,
    pub kuva: u64,
    /// One Riven Splicer used.
    pub splicer: bool,
}

/// What the player is after.
pub struct PlanRequest<'a> {
    /// Every trait this riven type can roll, spliced ones excluded.
    pub pool: Vec<&'a str>,
    pub melee: bool,
    /// The positives wanted: two or three, at most one of them spliced.
    pub targets: Vec<&'a str>,
    pub negative: bool,
    /// How many times the riven has been cycled already.
    pub rerolls: u32,
    /// Display name for a tag.
    pub label: &'a dyn Fn(&str) -> String,
}

struct Builder<'a> {
    steps: Vec<PlanStep>,
    cycles_done: u32,
    label: &'a dyn Fn(&str) -> String,
}

impl Builder<'_> {
    fn cycle(&mut self, action: String, chance: f64, locked: bool) {
        let cycles = if chance > 0.0 {
            1.0 / chance
        } else {
            f64::INFINITY
        };
        let count = if cycles.is_finite() {
            cycles.ceil() as u32
        } else {
            0
        };
        let kuva = (0..count)
            .map(|i| {
                let index = (self.cycles_done + i) as usize;
                CYCLE_KUVA[index.min(CYCLE_KUVA.len() - 1)] * if locked { 2 } else { 1 }
            })
            .sum();
        self.cycles_done += count;
        self.steps.push(PlanStep {
            action,
            cycles,
            kuva,
            locked,
        });
    }

    fn act(&mut self, action: String) {
        self.steps.push(PlanStep {
            action,
            cycles: 0.0,
            kuva: 0,
            locked: false,
        });
    }

    fn names(&self, tags: &[&str]) -> String {
        let names: Vec<String> = tags.iter().map(|tag| (self.label)(tag)).collect();
        match names.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
        }
    }
}

/// Plan the cycling for a request.
pub fn plan(request: &PlanRequest<'_>) -> Result<Plan, String> {
    let positives = request.targets.len() as u64;
    if !(2..=3).contains(&positives) {
        return Err("Pick two or three positive stats.".to_owned());
    }
    let spliced: Vec<&str> = request
        .targets
        .iter()
        .copied()
        .filter(|tag| is_spliced(tag))
        .collect();
    if spliced.len() > 1 {
        return Err("A riven can hold only one spliced stat.".to_owned());
    }
    for target in request.targets.iter().filter(|tag| !is_spliced(tag)) {
        if !request.pool.contains(target) {
            return Err(format!(
                "{} cannot roll on this riven.",
                (request.label)(target)
            ));
        }
    }
    let pool = request.pool.len() as u64;
    let layout = format!("{positives}+{}", u8::from(request.negative));
    let mut b = Builder {
        steps: Vec::new(),
        cycles_done: request.rerolls,
        label: request.label,
    };
    let mut rest: Vec<&str> = request
        .targets
        .iter()
        .copied()
        .filter(|tag| !is_spliced(tag))
        .collect();

    if let Some(result) = spliced.first().copied() {
        let pairs = splice_inputs(result, request.melee, &request.pool);
        // Splicing consumes both inputs, so a pair that spends nothing else wanted is better.
        let Some(&(a, b_input)) = pairs
            .iter()
            .find(|(a, b)| !rest.contains(a) && !rest.contains(b))
            .or_else(|| pairs.first())
        else {
            return Err(format!(
                "{} cannot be spliced on this riven.",
                (request.label)(result)
            ));
        };
        let inputs = [a, b_input];
        if request.negative {
            b.cycle(
                format!("Cycle until the riven is {layout}"),
                LAYOUT_CHANCE,
                false,
            );
            b.act("Lock the negative, to keep the layout".to_owned());
            b.cycle(
                format!("Cycle until {} appears", b.names(&inputs)),
                any_of(positives, 2, pool - 1),
                true,
            );
        } else {
            b.cycle(
                format!(
                    "Cycle until the riven is {layout} with {} on it",
                    b.names(&inputs)
                ),
                LAYOUT_CHANCE * any_of(positives, 2, pool),
                false,
            );
        }
        b.act("Lock it (move the lock onto it)".to_owned());
        // The other input may land in a free positive slot, or as the negative.
        let as_positive = any_of(positives - 1, 1, pool - 1);
        let as_negative = if request.negative {
            1.0 / (pool - 1) as f64
        } else {
            0.0
        };
        b.cycle(
            "Cycle until the other one appears (it can be the negative)".to_owned(),
            1.0 - (1.0 - as_positive) * (1.0 - as_negative),
            true,
        );
        b.act(format!(
            "Splice {} and {} into {}. It stays locked for free; both inputs are replaced at random",
            (b.label)(a),
            (b.label)(b_input),
            (b.label)(result)
        ));
        // Wanted stats that were splice inputs are gone with the splice.
        rest.retain(|tag| !inputs.contains(tag));
        let free = positives - 1;
        place_rest(&mut b, &rest, free, pool, false);
    } else {
        let free = positives;
        if request.negative {
            b.cycle(
                format!("Cycle until the riven is {layout}"),
                LAYOUT_CHANCE,
                false,
            );
            b.act("Lock the negative, to keep the layout".to_owned());
            place_rest(&mut b, &rest, free, pool - 1, true);
        } else {
            let first = rest.len() as u64;
            b.cycle(
                format!(
                    "Cycle until the riven is {layout} with {} on it",
                    b.names(&rest)
                ),
                LAYOUT_CHANCE * any_of(free, first, pool),
                false,
            );
            b.act("Lock it".to_owned());
            rest.remove(0);
            finish_rest(&mut b, &rest, free - 1, pool - 1);
        }
    }

    let cycles = b.steps.iter().map(|step| step.cycles).sum();
    let kuva = b.steps.iter().map(|step| step.kuva).sum();
    Ok(Plan {
        steps: b.steps,
        cycles,
        kuva,
        splicer: !spliced.is_empty(),
    })
}

/// Get `rest` into `free` positive slots, one manual lock available. `already_locked` is true
/// when the negative holds the lock and cycles cost double from the start.
fn place_rest(b: &mut Builder<'_>, rest: &[&str], free: u64, pool: u64, already_locked: bool) {
    match rest {
        [] => {}
        [only] => b.cycle(
            format!("Cycle until {} appears, then stop", (b.label)(only)),
            any_of(free, 1, pool),
            already_locked,
        ),
        _ => {
            b.cycle(
                format!("Cycle until {} appears", b.names(rest)),
                any_of(free, rest.len() as u64, pool),
                already_locked,
            );
            b.act("Lock it (move the lock onto it)".to_owned());
            finish_rest(b, &rest[1..], free - 1, pool - 1);
        }
    }
}

/// With one wanted stat locked, roll the rest into the remaining slots together.
fn finish_rest(b: &mut Builder<'_>, rest: &[&str], free: u64, pool: u64) {
    if rest.is_empty() {
        return;
    }
    let names = b.names(rest).replace(" or ", " and ");
    b.cycle(
        format!(
            "Cycle until {names} {} too, then stop",
            if rest.len() == 1 { "appears" } else { "appear" }
        ),
        all_of(free, rest.len() as u64, pool),
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIFLE: [&str; 23] = [
        "WeaponArmorPiercingDamageMod",
        "WeaponCritChanceMod",
        "WeaponCritDamageMod",
        "WeaponElectricityDamageMod",
        "WeaponFireDamageMod",
        "WeaponFireRateMod",
        "WeaponFreezeDamageMod",
        "WeaponImpactDamageMod",
        "WeaponProcTimeMod",
        "WeaponSlashDamageMod",
        "WeaponStunChanceMod",
        "WeaponToxinDamageMod",
        "WeaponAmmoMaxMod",
        "WeaponClipMaxMod",
        "WeaponDamageAmountMod",
        "WeaponFireIterationsMod",
        "WeaponProjectileSpeedMod",
        "WeaponPunctureDepthMod",
        "WeaponRecoilReductionMod",
        "WeaponReloadSpeedMod",
        "WeaponFactionDamageCorpus",
        "WeaponFactionDamageGrineer",
        "WeaponFactionDamageInfested",
    ];

    fn label(tag: &str) -> String {
        tag.trim_start_matches("Weapon")
            .trim_end_matches("Mod")
            .to_owned()
    }

    #[test]
    fn plans_the_blast_example() {
        let request = PlanRequest {
            pool: RIFLE.to_vec(),
            melee: false,
            targets: vec![
                "WeaponBlastDamageMod",
                "WeaponCritDamageMod",
                "WeaponFireIterationsMod",
            ],
            negative: true,
            rerolls: 0,
            label: &label,
        };
        let plan = plan(&request).unwrap();
        let actions: Vec<&str> = plan.steps.iter().map(|step| step.action.as_str()).collect();
        assert!(actions[0].contains("3+1"));
        assert!(actions[1].contains("Lock the negative"));
        assert!(actions[2].contains("FireDamage or FreezeDamage"));
        assert!(actions.iter().any(|action| {
            action.starts_with("Splice FireDamage and FreezeDamage into BlastDamage")
        }));
        assert!(plan.splicer);
        assert!(plan.cycles.is_finite() && plan.cycles > 4.0);
        // Locked cycles cost double.
        let locked = plan
            .steps
            .iter()
            .find(|step| step.locked && step.cycles > 0.0)
            .unwrap();
        assert!(locked.kuva >= 1800);
    }

    #[test]
    fn plans_without_a_splice_or_negative() {
        let request = PlanRequest {
            pool: RIFLE.to_vec(),
            melee: false,
            targets: vec!["WeaponCritChanceMod", "WeaponCritDamageMod"],
            negative: false,
            rerolls: 12,
            label: &label,
        };
        let plan = plan(&request).unwrap();
        assert!(!plan.splicer);
        assert!(plan.steps[0].action.contains("2+0"));
        // Past ten cycles every cycle costs the cap.
        assert_eq!(plan.steps[0].kuva % 3500, 0);
    }

    #[test]
    fn refuses_impossible_requests() {
        let request = |targets: Vec<&'static str>| PlanRequest {
            pool: RIFLE.to_vec(),
            melee: false,
            targets,
            negative: true,
            rerolls: 0,
            label: &label,
        };
        assert!(plan(&request(vec!["WeaponCritChanceMod"])).is_err());
        assert!(plan(&request(vec!["WeaponBlastDamageMod", "WeaponGasDamageMod"])).is_err());
        assert!(
            plan(&request(vec![
                "WeaponMeleeSlamDamageMod",
                "WeaponCritChanceMod"
            ]))
            .is_err()
        );
    }

    #[test]
    fn odds_add_up() {
        assert!((any_of(3, 1, 23) - 3.0 / 23.0).abs() < 1e-9);
        assert!((all_of(2, 2, 22) - 1.0 / choose(22, 2)).abs() < 1e-9);
        assert_eq!(any_of(0, 2, 20), 0.0);
    }
}

/// One stat on a riven as the cycle screen shows it.
#[derive(Clone, Debug)]
pub struct OnRiven<'a> {
    pub tag: &'a str,
    pub curse: bool,
    pub roll: f64,
}

/// Which version to keep after a cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    Rolled,
    Current,
}

/// What to do next on the cycle screen, in as few words as possible.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Advice {
    pub keep: Option<Keep>,
    /// e.g. ["Lock Cold", "Roll"].
    pub steps: Vec<String>,
    pub done: bool,
}

/// The wanted outcome.
pub struct Target<'a> {
    pub stats: Vec<&'a str>,
    pub negative: bool,
    pub melee: bool,
    /// Traits this riven type can roll.
    pub pool: Vec<&'a str>,
}

fn has(riven: &[OnRiven<'_>], tag: &str, curse: Option<bool>) -> bool {
    riven
        .iter()
        .any(|stat| stat.tag == tag && curse.is_none_or(|curse| stat.curse == curse))
}

fn layout_ok(target: &Target<'_>, riven: &[OnRiven<'_>]) -> bool {
    let positives = riven.iter().filter(|stat| !stat.curse).count();
    let negative = riven.iter().any(|stat| stat.curse);
    positives == target.stats.len() && negative == target.negative
}

/// The splice input pair this riven is closest to, and how many of it are on it.
fn best_pair<'a>(
    target: &Target<'a>,
    spliced: &str,
    riven: &[OnRiven<'_>],
) -> Option<((&'a str, &'a str), usize)> {
    splice_inputs(spliced, target.melee, &target.pool)
        .into_iter()
        .map(|(a, b)| {
            let count = usize::from(has(riven, a, None)) + usize::from(has(riven, b, None));
            ((a, b), count)
        })
        .max_by_key(|(_, count)| *count)
}

/// How close a riven is to the target: the layout, each wanted positive, and a splice or its
/// inputs. Ties go to the better rolls on the wanted stats.
fn progress(target: &Target<'_>, riven: &[OnRiven<'_>]) -> f64 {
    let mut score = if layout_ok(target, riven) { 1.0 } else { 0.0 };
    for stat in &target.stats {
        if is_spliced(stat) {
            if has(riven, stat, Some(false)) {
                score += 4.0;
            } else if let Some((_, count)) = best_pair(target, stat, riven) {
                score += 1.5 * count as f64;
            }
        } else if has(riven, stat, Some(false)) {
            score += 2.0;
        }
    }
    let wanted: Vec<f64> = riven
        .iter()
        .filter(|stat| !stat.curse && target.stats.contains(&stat.tag))
        .map(|stat| stat.roll)
        .collect();
    let average = if wanted.is_empty() {
        0.0
    } else {
        wanted.iter().sum::<f64>() / wanted.len() as f64
    };
    score + average / 1000.0
}

/// The next move on the cycle screen.
pub fn advise(
    target: &Target<'_>,
    current: Option<&[OnRiven<'_>]>,
    rolled: &[OnRiven<'_>],
    label: &dyn Fn(&str) -> String,
) -> Advice {
    let (keep, kept) = match current {
        Some(current) if progress(target, current) >= progress(target, rolled) => {
            (Some(Keep::Current), current)
        }
        Some(_) => (Some(Keep::Rolled), rolled),
        None => (None, rolled),
    };
    let mut steps = Vec::new();
    if let Some(keep) = keep {
        steps.push(match keep {
            Keep::Rolled => "Keep new".to_owned(),
            Keep::Current => "Keep old".to_owned(),
        });
    }
    let layout = layout_ok(target, kept);
    let spliced = target.stats.iter().copied().find(|stat| is_spliced(stat));
    let missing: Vec<&str> = target
        .stats
        .iter()
        .copied()
        .filter(|stat| !has(kept, stat, Some(false)))
        .collect();
    if missing.is_empty() && layout {
        steps.push("Done: keep it".to_owned());
        return Advice {
            keep,
            steps,
            done: true,
        };
    }
    if !layout {
        // A lock would freeze the wrong layout, so nothing is locked until it is right.
        let shape = format!("{}+{}", target.stats.len(), u8::from(target.negative));
        steps.push(format!("Roll for {shape}"));
        return Advice {
            keep,
            steps,
            done: false,
        };
    }
    if let Some(spliced) = spliced.filter(|stat| missing.contains(stat)) {
        if let Some(((a, b), count)) = best_pair(target, spliced, kept) {
            match count {
                2 => {
                    steps.push(format!("Splice {} + {}", label(a), label(b)));
                    steps.push("Roll".to_owned());
                    return Advice {
                        keep,
                        steps,
                        done: false,
                    };
                }
                1 => {
                    let held = if has(kept, a, None) { a } else { b };
                    let other = if held == a { b } else { a };
                    steps.push(format!("Lock {}", label(held)));
                    steps.push(format!("Roll for {}", label(other)));
                    return Advice {
                        keep,
                        steps,
                        done: false,
                    };
                }
                _ => {}
            }
            if target.negative {
                steps.push("Lock the negative".to_owned());
            }
            steps.push(format!("Roll for {} or {}", label(a), label(b)));
            return Advice {
                keep,
                steps,
                done: false,
            };
        }
    }
    // The splice, if any, is in and locked for free; lock one wanted stat and roll for the rest.
    let lockable = target
        .stats
        .iter()
        .copied()
        .find(|stat| !is_spliced(stat) && has(kept, stat, Some(false)));
    let rest: Vec<String> = missing.iter().map(|stat| label(stat)).collect();
    match lockable {
        Some(stat) => steps.push(format!("Lock {}", label(stat))),
        None if target.negative && spliced.is_none() => steps.push("Lock the negative".to_owned()),
        None => {}
    }
    steps.push(format!("Roll for {}", rest.join(" + ")));
    Advice {
        keep,
        steps,
        done: false,
    }
}

#[cfg(test)]
mod advice_tests {
    use super::*;

    fn label(tag: &str) -> String {
        match tag {
            "WeaponFireDamageMod" => "Heat",
            "WeaponFreezeDamageMod" => "Cold",
            "WeaponBlastDamageMod" => "Blast",
            "WeaponCritDamageMod" => "Crit Damage",
            "WeaponFireIterationsMod" => "Multishot",
            "WeaponZoomFovMod" => "Zoom",
            "WeaponReloadSpeedMod" => "Reload",
            other => other,
        }
        .to_owned()
    }

    fn target() -> Target<'static> {
        Target {
            stats: vec![
                "WeaponBlastDamageMod",
                "WeaponCritDamageMod",
                "WeaponFireIterationsMod",
            ],
            negative: true,
            melee: false,
            pool: vec![
                "WeaponFireDamageMod",
                "WeaponFreezeDamageMod",
                "WeaponCritDamageMod",
                "WeaponFireIterationsMod",
                "WeaponZoomFovMod",
                "WeaponReloadSpeedMod",
            ],
        }
    }

    fn stat(tag: &'static str, curse: bool) -> OnRiven<'static> {
        OnRiven {
            tag,
            curse,
            roll: 50.0,
        }
    }

    #[test]
    fn keeps_the_version_closer_to_the_goal_and_locks_a_splice_input() {
        let current = [
            stat("WeaponFreezeDamageMod", false),
            stat("WeaponReloadSpeedMod", false),
            stat("WeaponZoomFovMod", false),
            stat("WeaponZoomFovMod", true),
        ];
        let rolled = [
            stat("WeaponReloadSpeedMod", false),
            stat("WeaponZoomFovMod", false),
            stat("WeaponCritDamageMod", false),
            stat("WeaponReloadSpeedMod", true),
        ];
        let advice = advise(&target(), Some(&current), &rolled, &label);
        // A splice input is worth less than a wanted stat on its own, so the new one wins here.
        assert_eq!(advice.keep, Some(Keep::Rolled));
        assert_eq!(advice.steps[1], "Lock the negative");

        let current = [
            stat("WeaponFreezeDamageMod", false),
            stat("WeaponCritDamageMod", false),
            stat("WeaponZoomFovMod", false),
            stat("WeaponZoomFovMod", true),
        ];
        let advice = advise(&target(), Some(&current), &rolled, &label);
        assert_eq!(advice.keep, Some(Keep::Current));
        assert_eq!(advice.steps, ["Keep old", "Lock Cold", "Roll for Heat"]);
    }

    #[test]
    fn splices_when_both_inputs_are_there() {
        let rolled = [
            stat("WeaponFreezeDamageMod", false),
            stat("WeaponFireDamageMod", false),
            stat("WeaponZoomFovMod", false),
            stat("WeaponZoomFovMod", true),
        ];
        let advice = advise(&target(), None, &rolled, &label);
        assert_eq!(advice.steps, ["Splice Heat + Cold", "Roll"]);
    }

    #[test]
    fn rolls_for_the_layout_first_and_says_when_done() {
        let rolled = [
            stat("WeaponCritDamageMod", false),
            stat("WeaponZoomFovMod", false),
        ];
        assert_eq!(
            advise(&target(), None, &rolled, &label).steps,
            ["Roll for 3+1"]
        );
        let rolled = [
            stat("WeaponBlastDamageMod", false),
            stat("WeaponCritDamageMod", false),
            stat("WeaponFireIterationsMod", false),
            stat("WeaponZoomFovMod", true),
        ];
        let advice = advise(&target(), None, &rolled, &label);
        assert!(advice.done);
        let rolled = [
            stat("WeaponBlastDamageMod", false),
            stat("WeaponCritDamageMod", false),
            stat("WeaponZoomFovMod", false),
            stat("WeaponZoomFovMod", true),
        ];
        assert_eq!(
            advise(&target(), None, &rolled, &label).steps,
            ["Lock Crit Damage", "Roll for Multishot"]
        );
    }
}
