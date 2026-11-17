# TennoScope Local: backlog

Things to come back to in this fork, newest first. Each line says what is wrong or missing and,
where known, where to start.

## Foundry

- **Vendor names are derived from DE's manifest keys** ("Infested Lich Weapon vendor",
  "Archimedean Void Eclipse vendor") rather than the in-game name of the NPC; map the common ones.
- **Credit blueprints can't tell the Market from a dojo lab:** WFCD's `bpCost` covers both, so
  the Vendors view labels them together.

- **How-to-get summaries are rule-based and still uneven.** `condense` in
  `crates/warframe-acquisition/src/wiki.rs` rewrites the wiki's Acquisition prose by regex and
  scores points to drop commentary. Long pages (Grendel, Ignis Wraith) still keep a long point or
  two, and a phrasing no rule knows stays verbatim. Add rules per page reported; the
  `condense_tests` module holds real sentences as fixtures.
- **Highlighting has gaps.** Vendors, syndicates and places are fixed lists in `wiki.rs`
  (`VENDORS`, `PLACES`, `CURRENCIES`); quests, resources and nodes come from the WFCD catalogue.
  Missing names stay plain; a name shared by two kinds (Vox Solaris is a quest and a syndicate)
  takes the fixed list's kind.
- **No source for market, dojo, quest and vendor blueprints.** WFCD lists no drops for them, so
  the component panel only says "usually the market, a dojo lab, a quest or a vendor". The item's
  wiki guide covers it in prose.
- **Normal frames' crafted parts have no wiki page,** so their rows show drops only.
- **Crafting tree is one level deep.** Part recipes come from DE's `ExportRecipes`; a resource
  that is itself crafted (Mutagen Mass, Fieldron) is not expanded into its own ingredients.

## Mastery

- **Mastery XP is an estimate.** It sums equipment levels from the Foundry list, star chart and
  intrinsics; assembled modular gear (kitguns, zaws, amps, MOAs, hounds), Necramechs and Plexus are
  not in that list, so the total reads low and "XP to next MR" high.
- **Relic odds treat parts independently** and assume every held copy is opened for this item;
  two items wanting the same relics both count them.

- **Star chart node names for Railjack** are not resolved (none of them give mastery, so they are
  not listed, but a future completion view would need them).

## Arsenal

- **Arsenal and Underframe builds "could use some work"** (user, 2026-11-17): no specifics yet;
  ask what bothers them before changing it. Candidates: compare a build's mods with the item's own
  loadout, show builds for frames not owned, slot layout instead of a flat list, polarities
  (`Polarity` field is read but not shown), Incarnon evolutions (`SkillTree`), focus lens.

## Rivens

- **Riven cycle overlay** card boxes were measured on one ultrawide (3438x1331) screenshot, as
  fractions of window height from centre (`riven_watch.rs` `ROLLED`/`CURRENT`). Check on 16:9 and
  Steam Deck; widen or re-measure if a card is cut off.
- **Cycle overlay: DPS comparison** of the two versions (user's ask: e.g. Fire Rate instead of
  Multishot). Underframe's simulator is their compiled code; ask them before using it, or link to
  Underframe with the build filled in.
- **Arsenal section with riven weapon search**: search any weapon and see its riven prices.
  `RivenReference::weapons()` in `crates/warframe-market/src/rivens.rs` already lists them.
