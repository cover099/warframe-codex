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
