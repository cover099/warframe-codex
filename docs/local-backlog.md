# TennoScope Local: backlog

Things to come back to in this fork, newest first. Each line says what is wrong or missing and,
where known, where to start.

## Foundry

- ~~Vendor names are derived from DE's manifest keys~~: mapped to in-game NPC/station names in
  `crates/warframe-acquisition/src/shops.rs` (2026-11-28).
- ~~Credit blueprints can't tell the Market from a dojo lab~~: separated via `excludeFromMarket` in
  `ExportRecipes` and mapped to each Clan Dojo lab (Tenno/Bio/Chem/Energy Lab, Dagath's Hollow,
  Ventkids' Bash Lab) in `crates/warframe-acquisition/src/shops.rs` (2026-11-28).

- **How-to-get summaries are rule-based and still uneven.** `condense` in
  `crates/warframe-acquisition/src/wiki.rs` rewrites the wiki's Acquisition prose by regex and
  scores points to drop commentary. Long pages (Grendel, Ignis Wraith) still keep a long point or
  two, and a phrasing no rule knows stays verbatim. Add rules per page reported; the
  `condense_tests` module holds real sentences as fixtures.
- **Highlighting has gaps.** Vendors, syndicates and places are fixed lists in `wiki.rs`
  (`VENDORS`, `PLACES`, `CURRENCIES`); quests, resources and nodes come from the WFCD catalogue.
  Missing names stay plain; a name shared by two kinds (Vox Solaris is a quest and a syndicate)
  takes the fixed list's kind.
- ~~No source for market, dojo, quest and vendor blueprints~~: `get_foundry_sources` now returns
  direct Market, Dojo lab, Syndicate and NPC vendor offers (shown in Foundry component panels,
  uncraftable item details, and the Farming list); quest blueprints stay covered by the wiki guide
  (2026-11-28).
- **Normal frames' crafted parts have no wiki page,** so their rows show drops only.
- ~~Crafting tree is one level deep~~: nested recipes for crafted resources (Mutagen Mass,
  Fieldron, Forma, refined alloys/gems), sub-parts and consumed items now expand recursively with
  yield batching (2026-11-28).

## Mastery

- ~~Mastery XP is an estimate~~: `equipment_xp` now sums all `XPInfo` mastery directly (including
  Plexus, Venari/Venari Prime, Operator Amp Prisms, Infested Kitguns, Zaws, MOAs, Hounds,
  Necramechs, and K-Drives at 200 XP/rank), plus Dual Coda Torxica at max rank 40 (2026-11-28).
- **Relic odds treat parts independently** and assume every held copy is opened for this item;
  two items wanting the same relics both count them.

- **Star chart node names for Railjack** are not resolved (none of them give mastery, so they are
  not listed, but a future completion view would need them).

## Arsenal

- **Removed 2026-11-19** as bloat, with the Underframe builds and the overlay's roll guide (the
  overlay keeps its grades; Plan rolls stays in the Rivens tab). Restorable from git history:
  commits 29b9d43 to fd4e509 and 1460953.

## Rivens

- **Riven cycle overlay** card boxes were measured on one ultrawide (3438x1331) screenshot, as
  fractions of window height from centre (`riven_watch.rs` `ROLLED`/`CURRENT`). Check on 16:9 and
  Steam Deck; widen or re-measure if a card is cut off.
- **Cycle overlay: DPS comparison** of the two versions (user's ask: e.g. Fire Rate instead of
  Multishot). Underframe's simulator is their compiled code; ask them before using it, or link to
  Underframe with the build filled in.
- ~~Riven weapon search~~: done as Rivens → Finder (2026-11-19).

## Release prep (before uploading publicly)

Only needed if the app is shared. Copying another tool's layout is low risk; these remove any doubt
and cover the licences.

- ~~Rename copied UI labels~~: renamed in `App.tsx`, `ResourcesPage.tsx`, `RivenExtras.tsx`,
  `ArbyAlerts.tsx` and `ModPlannerPage.tsx` (2026-11-28).
- ~~Shift the accent colour~~: switched from violet to void-teal (`--accent*` in `index.css`,
  `theme.css`, `App.css`) (2026-11-28).
- ~~Remove third-party app mentions from code comments~~: cleaned up in `App.tsx`, `index.css`,
  `theme.css` and `riven.rs` (2026-11-28).
- ~~GPL-3.0 & Credits on the About page~~: added upstream attribution (`Deftera186/tennoscope`),
  GPL-3.0-only notice, and clickable credits for Warframe Wiki (CC BY-SA 4.0), WFCD,
  warframestat.us, warframe-public-export-plus, browse.wf + Arbitration Goons, warframe.market,
  and relics.run in `App.tsx` + `capabilities/default.json` (2026-11-28).
- **warframe.market load**: with many users the polling adds up; keep the request pacing and
  caches, and check their API terms.
- **Updater signing key**: updater endpoints, issue URLs and opener capabilities now point at
  `cover099/tennoscope-local` (2026-11-28), but `plugins.updater.pubkey` in
  `app/src-tauri/tauri.conf.json` still holds upstream's public key—replace it with your own
  `tauri signer generate` keypair before publishing signed releases.
- ~~README~~: rewritten for TennoScope Local with fork attribution, access/read-only disclosures,
  non-affiliation, build instructions and data credits (2026-11-28).

