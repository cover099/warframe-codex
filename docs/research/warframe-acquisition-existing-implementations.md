# Existing Warframe acquisition implementations

Research date: 2026-07-24. This report uses first-party documentation and source code. “Verified” means the behavior is visible in cited code or official documentation.

## Executive conclusion

For a Linux-native implementation, the strongest already-demonstrated route is:

1. discover the Wine/Proton Warframe process;
2. read its memory without writing to it;
3. locate `accountId=<24 hex characters>&nonce=<digits>` (optionally `steamId`/platform context);
4. request the game's undocumented `https://api.warframe.com/api/inventory.php` or `https://mobile.warframe.com/api/inventory.php`; and
5. parse the authoritative account JSON.

This is implemented directly by `Sainan/warframe-api-helper`, while `Sikewyrm/FrameForge` implements both credential/API acquisition and direct capture of the in-memory full-account JSON. Local experimentation in this project independently corroborated Linux process discovery, auth-tuple discovery, and receipt of a structurally complete inventory response of roughly 964 KB; no credentials or player-specific values are recorded here.

## Reusable acquisition implementations

### `Sainan/warframe-api-helper` (cross-platform proof, restricted license)

This small C++ program is the clearest proof of the API route. `gruzzleAuthz` scans every readable allocation for the ASCII marker `?accountId=`, reads the 24-character account ID and following numeric nonce, then requests `/api/inventory.php` from `mobile.warframe.com` and writes the decoded JSON. [Implementation at commit `ca43440` (2026-03-12)](https://github.com/Sainan/warframe-api-helper/blob/ca43440400d331e890dae7704feee3960c555906/main.cpp#L17-L125)

On non-Windows systems it first tries `Warframe.x64.exe`, then Wine's truncated `/proc/<pid>/comm` name `Warframe.x64.ex`. [Process selection](https://github.com/Sainan/warframe-api-helper/blob/ca43440400d331e890dae7704feee3960c555906/main.cpp#L60-L72) Its pinned Soup library enumerates numeric `/proc` entries and reads `/proc/<pid>/comm`; it gets mappings from `/proc/<pid>/maps` and reads bytes through `/proc/<pid>/mem`. [Soup `Process.cpp`](https://github.com/calamity-inc/Soup/blob/11de3330f97c5adbf0041851a52710f86955135a/soup/Process.cpp#L26-L94) · [Soup `ProcessHandle.cpp`](https://github.com/calamity-inc/Soup/blob/11de3330f97c5adbf0041851a52710f86955135a/soup/ProcessHandle.cpp#L25-L84)

Its license is MIT plus Commons Clause, which prohibits selling the software's functionality. That is not an OSI-approved FOSS license and should be treated as incompatible with this project's intended GPLv3 distribution. Reuse the documented technique, not its code, unless legal review says otherwise. [License](https://github.com/Sainan/warframe-api-helper/blob/ca43440400d331e890dae7704feee3960c555906/LICENSE)

### `Sikewyrm/FrameForge` (GPLv3, Windows implementation)

FrameForge 2.6.0 (commit `0949f53`, 2026-07-24) is a GPLv3 Rust/Tauri companion. It uses `OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION)`, `VirtualQueryEx`, and `ReadProcessMemory`; process detection enumerates processes with Toolhelp and selects names beginning with `warframe` while excluding launchers/companions. [PID detection](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/memory_scanner.rs#L1449-L1486) · [GPLv3 license](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/LICENSE)

Its auth scanner searches both login-response JSON (`"id":"<24 hex>"` near `"Nonce":<digits>`) and URL-encoded `accountId=...&nonce=...`; it can also find `steamId=`. [Credential patterns](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/memory_scanner.rs#L204-L298) The Tauri command then calls the inventory endpoint using those values. [API fetch path](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/lib.rs#L851-L893)

FrameForge also scans for a full JSON account blob directly in memory. It uses stable semantic needles such as `"RegularCredits":`, reconstructs blobs across adjacent regions, finds a terminator near `"DeathSquadable":`, requires a large minimum size, and only accepts JSON that parses into its structured `BlobInventory`. Its parsed categories include unique equipment, stackable items, mods by rank, mastery from `XPInfo`, pending recipes, consumed suits, and rivens. [Parser and schema](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/memory_scanner.rs#L89-L154) · [blob parser](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/memory_scanner.rs#L525-L842) · [multi-region scan](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/memory_scanner.rs#L855-L1247)

Important limitation: FrameForge's process-memory implementation is currently compiled only for Windows; non-Windows functions return no result. Its algorithms and GPLv3 schemas are reusable, but Linux needs a native `/proc`/`process_vm_readv` backend. [Platform guards](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/src-tauri/src/memory_scanner.rs#L299-L302)

### Reward-only tools: useful supporting patterns, not inventory solutions

`soramanew/wfinfo-linux` (commit `9c8169e`, 2024-09-04) discovers the newest `EE.log` under the user's home directory, tails it, triggers on `Pause countdown done`, `Got rewards`, or creation of `ProjectionRewardChoice.swf`, captures the relevant wlroots output with `grim`, then OCRs the screenshot. Its README warns that Warframe buffers log output, so automatic detection can be inconsistent. [Linux implementation](https://github.com/soramanew/wfinfo-linux/blob/9c8169e09b74eaaa19a416b610960e36fbb92f44/ags/modules/fissure_display.js#L9-L14) · [trigger/capture/OCR](https://github.com/soramanew/wfinfo-linux/blob/9c8169e09b74eaaa19a416b610960e36fbb92f44/ags/modules/fissure_display.js#L121-L171) · [buffering warning](https://github.com/soramanew/wfinfo-linux/blob/9c8169e09b74eaaa19a416b610960e36fbb92f44/README.md#L46-L54)

The main `WFCD/WFInfo` project similarly treats `EE.log`/Warframe's debug-log stream as a reward-screen trigger and uses screenshots plus OCR. It scans profile screens only when the user explicitly invokes mastery scanning; it is not evidence that `EE.log` contains the full inventory. [Process finder](https://github.com/WFCD/WFInfo/blob/161f371422fde5aa68ed02f6d827ec6dabda9cc0/WFInfo/Services/WarframeProcess/WarframeProcessFinder.cs#L103-L183) · [reward trigger](https://github.com/WFCD/WFInfo/blob/161f371422fde5aa68ed02f6d827ec6dabda9cc0/WFInfo/Data.cs#L1568-L1606)

## Schema and design implications

- The authoritative inventory shape is a large account snapshot, not a stream of per-item events. Useful stable top-level fields visible in FrameForge include `LastInventorySync`, `Suits`, `LongGuns`, `Pistols`, `Melee`, `Sentinels`, `MiscItems`, `XPInfo`, `Recipes`, `PendingRecipes`, `RawUpgrades`, and `Upgrades`.
- `LastInventorySync` is useful as a freshness/version indicator, but correctness should come from successful full JSON parsing plus structural checks. A valid snapshot should authoritatively replace prior quantities, including real removals.
- Prefer API acquisition when a valid ephemeral auth tuple is found: it avoids heuristically reconstructing a megabyte-scale blob. Keep direct full-blob scanning as a fallback and as an empirical cross-check.
- Never persist or log `accountId`, nonce, Steam ID, raw login responses, or full raw snapshots by default. Treat the nonce as a live session credential.
- Linux process discovery must handle Proton/Wine naming and permissions. `/proc/<pid>/mem` is demonstrated, but `process_vm_readv` is a cleaner Rust backend where permitted; both may be constrained by Yama `ptrace_scope`, UID boundaries, Flatpak, or launch context.
- Inventory acquisition and reward recognition should remain separate modules: memory/API snapshot for inventory/mastery, and EE.log plus portal screenshot/OCR for relic rewards.

## Policy and risk evidence

Digital Extremes' official third-party-software guidance does not provide a blanket safe list and says external software is used at the player's own risk; enforcement can change and automated systems may react to software that interacts with the game. [Official forum policy thread](https://forums.warframe.com/topic/1383123-third-party-software-usage/)

FrameForge labels memory reading a EULA grey area, keeps it opt-in, and says DE did not clarify whether the undocumented companion endpoint is permitted; its API feature was suspended pending clearer guidance. This is a maintainer statement, not an official DE ruling. [FrameForge EULA section](https://github.com/Sikewyrm/FrameForge/blob/0949f53e8e5e0e24268184d5adea74f813312623/README.md#eula-transparency)

## Recommended next experiment

Implement a small read-only Linux spike before more product work: enumerate Warframe's Proton process, list readable regions, scan chunk boundaries for both auth encodings, call the inventory endpoint once without persisting credentials, validate a conservative set of structural fields, and hash/redact any diagnostics. Then compare that API snapshot against a direct full-account-blob capture after one controlled inventory change. This validates completeness and deletion semantics while avoiding assumptions about Overwolf's private provider.
