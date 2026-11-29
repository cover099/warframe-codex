<div align="center">

# TennoScope Local

**A free, open-source, Rust-based Warframe companion for Linux, Windows and the Steam Deck.
No Overwolf, no cloud account, no telemetry.**

[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)
[![Platform: Linux | Windows | Steam Deck](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20Steam%20Deck-informational.svg)](#build-and-install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584)](https://www.rust-lang.org/)

</div>

TennoScope Local is an expanded fork of [TennoScope](https://github.com/Deftera186/tennoscope) by
Deftera186. It keeps the original project's **GPL-3.0-only** license, local-first storage, and
strict read-only design while adding Foundry crafting trees, a Farming list, Mastery tracking,
Riven grading & overlays, Relics, Arbitrations, world timers, Mod upgrades, Materials & Archon
shards, daily balance stats, and a background tray / `Alt+O` overlay mode.

---

## Features

- **Foundry & Crafting Trees** — Browse every masterable Warframe, weapon, companion, Archwing,
  K-Drive, Necramech, Kitgun, Zaw and Operator Amp Prism. Expands nested recipes recursively
  (Fieldron, Mutagen Mass, Forma, multi-yield refined alloys/gems, sub-parts and consumed items),
  shows direct Market, Clan Dojo lab, Syndicate and NPC vendor prices, live `warframe.market`
  sellers with copyable whispers, and condensed how-to-get guides from the Warframe Wiki.
- **Farming List** — Star items in the Foundry to track missing parts (best held relic, vendor/lab
  offer, mission drop or market price) and aggregated resource shortfalls in one place.
- **Mastery Progress** — Tracks Mastery Rank, total Mastery XP across all `XPInfo` equipment
  (including modular gear, Necramechs, Venari, Amp Prisms, K-Drives and the Railjack Plexus),
  mastery-granting Star Chart nodes (Normal + Steel Path), Railjack & Drifter Intrinsics, and
  Quick Wins.
- **Rivens & Live Overlays** — Unveiled & veiled riven views, stat roll percentages & grades,
  weapon price lookup, roll planner with trait locking and splicing, plus live OCR overlays for
  both the riven cycle screen and single rivens opened from chat links.
- **Void Fissure Reward & Ducat Kiosk Overlays** — Translucent click-through overlays pricing
  fissure rewards in platinum and ducats (with mastery/ownership marks) and Ducat Kiosk grids.
- **Relics, Inventory & warframe.market** — Relic expected platinum/ducat values, full collection
  browser with live order book in the sell form, listing reconciliation, and online presence toggle.
- **Arbitrations, World Timers, Mod Upgrades, Materials & Stats** — Live arbitration schedule and
  desktop alerts, world cycles/fissures/resets sidebar beside the Foundry, Mod upgrade planner with
  wiki guides, Materials & Archon shards overview, and daily Platinum/Ducat/Endo/Credit history.
- **Background Mode & `Alt+O` Overlay** — Minimizes to the system tray, optional start on login,
  and a global `Alt+O` shortcut to show/hide the app over Warframe.

---

## Access modes & safety

> [!IMPORTANT]
> **TennoScope Local never writes to Warframe, automates input, or sends telemetry.**
> It is a free, unofficial community project and is **not affiliated with or endorsed by Digital
> Extremes or AlecaFrame**.

First run lets you choose one of three access modes before anything observes the game, and you can
change modes at any time in **Settings**:

- **Companion** — Never inspects Warframe, `EE.log`, or the screen. Uses saved snapshots and
  reference data only.
- **Overlay** — Reads `EE.log` and visible screen pixels (via Tesseract OCR) for the Reward, Ducat
  Kiosk and Riven overlays. Does not read process memory.
- **Full** — Inherited from upstream TennoScope: performs read-only memory inspection of the
  Warframe process to read an account ID and nonce, sending them only to `mobile.warframe.com`'s
  inventory endpoint to synchronize your inventory locally. Read-only process inspection still
  carries general third-party tool risk under game policies; use Companion or Overlay if you prefer
  zero process access.

---

## Build and install

- **Linux (local user install):**
  ```bash
  ./scripts/install-local.sh
  ```
  Installs `tennoscope-local` to `~/.local/bin` and registers the desktop launcher for tray,
  autostart and global shortcut support. Overlays require `tesseract` with English traineddata
  (and `xwininfo` under Wine virtual desktop).
- **Windows:** Use Borderless Windowed mode in Warframe (exclusive fullscreen blocks overlays).
  The easiest build is the **Windows test build** workflow in GitHub Actions (Actions → *Windows
  test build* → *Run workflow*); it uploads a per-user NSIS installer with Tesseract bundled.
  To build locally on Windows (PowerShell, with Rust, Node, pnpm and 7-Zip installed):
  ```powershell
  ./scripts/vendor-windows-tesseract.ps1
  cd app; pnpm install --frozen-lockfile
  $cfg = Join-Path $env:TEMP 'test-build.conf.json'
  Set-Content $cfg '{"bundle":{"createUpdaterArtifacts":false}}'
  pnpm tauri build --config $cfg
  ```
  The installer lands in `target/release/bundle/nsis/`. It is unsigned, so SmartScreen shows
  *Windows protected your PC* on first run: choose *More info → Run anyway*.
  `Alt+O` toggles the app over the game; closing the window keeps it running in the tray.
- **Language:** OCR overlays match English item names in the catalog.

See [docs/install.md](docs/install.md) for full dependency and build details.

---

## Credits & license

- **License:** [GPL-3.0-only](LICENSE). Forked from
  [Deftera186/tennoscope](https://github.com/Deftera186/tennoscope); see
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- **Warframe Wiki** ([wiki.warframe.com](https://wiki.warframe.com/)) — Condensed how-to-get guides
  are derived from Warframe Wiki articles under
  [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
- **WFCD** ([warframe-items](https://github.com/WFCD/warframe-items)) &
  **[warframestat.us](https://warframestat.us/)** — Item catalog, drop tables, and world timers.
- **[warframe-public-export-plus](https://github.com/calamity-inc/warframe-public-export-plus)** —
  Mirrored Digital Extremes public exports (recipes, regions, syndicates, vendors).
- **[browse.wf](https://browse.wf/)** & **Arbitration Goons** — Arbitration schedule and tier list.
- **[warframe.market](https://warframe.market/)** — Live orders, riven listings, and trading API.
- **[relics.run](https://relics.run/)** — Daily warframe.market trade price history.

Warframe and its artwork belong to Digital Extremes.
