# Changelog

All notable changes to `poe2-mcp` are documented in this file.

## [1.2.2] - 2026-12-20

### Fixed
- **MCP App CSP on `resources/read` (`src/server.rs`)**: attached `_meta.ui.csp.resourceDomains: ["https://cdn.poe2db.tw"]` directly to the `resources/read` response for `ui://poe2/passive-tree.html` so real PoE 2 passive `.webp` icons load inside sandboxed MCP App iframes.

## [1.2.1] - 2026-12-20

### Improved
- **Authentic PoE 2 / poe.ninja Visuals for Interactive Passive Tree MCP App (`src/tree.rs`, `assets/passive_tree_app.html`)**:
  - True curved orbital arcs (`connections[].orbit` + same-group circular arcs) matching the in-game PoE 2 tree geometry.
  - Engraved bronze-obsidian cluster medallions (`medallions`) behind skill clusters.
  - Three-pass golden-amber bloomed allocated paths and theme-colored ornate node bezels (octagonal Keystones, double-ringed Notables, diamond Jewel Sockets, element/defense inner glows).
  - Real Path of Exile 2 passive skill `.webp` icons (including class-specific `isSwitchable` icons) loaded directly inside sculpted bronze-gold bezels via `cdn.poe2db.tw` (with MCP App CSP `resourceDomains` and automatic offline vector sigil fallback).
  - Diegetic `Sanctum` HUD: 96% unobstructed full-bleed canvas, Central Class Wheel at `(0, 0)`, floating bronze top pill dock with animated route command palette, contextual bottom-right route stepper (`‹`/`›`), and authentic PoE 2 tooltips with serif titles and classic mod-blue (`#88aaff`) stat lines.

## [1.2.0] - 2026-12-20

### Added
- **Interactive Passive Tree Map + MCP App (`export_passive_tree_map` & `ui://poe2/passive-tree.html`)**: renders your live PoE 2 passive tree on an interactive HTML5 Canvas with pan/zoom, allocated golden path, class/ascendancy-resolved nodes, numbered color-coded upgrade routes, clickable sidebar fly-to, live search, hover tooltips with Distilled Emotions anoint recipes, and "Ask AI" integration via `@modelcontextprotocol/ext-apps` (renders inline/side-pane in Antigravity and also exports a standalone offline HTML file).
- **`max_req_level` filter in `search_trade` (`src/trade.rs`)**: filter Trade2 listings by maximum required character level (`req_filters.filters.lvl.max`) for campaign leveling upgrades.

### Fixed
- **Class & Ascendancy Switchable Passive Nodes (`src/tree.rs`)**: `resolve_passive_tree`, `export_passive_tree_map`, and `diff_builds` now resolve `isSwitchable` starting-area nodes via `options[ascendancy]` / `options[class_name]` (e.g. Shadow's `Paralysed in Fear` / `Shadewalk`, `Abyssal Lich` variants), skip decorative `isOnlyImage` nodes, and include Distilled Emotions `anoint_recipe` on `anoint_candidates`.
- **Redirected Windows `Documents` Folder (`src/pob.rs`)**: auto-detects redirected `Personal` shell folders (e.g. `E:\Documents`) from Windows Registry (`User Shell Folders`) so local PoB2 builds are found without manually setting `POB2_BUILDS_DIR`.
- **Russian Item & `Ctrl+Alt+C` Parsing (`src/item.rs`)**: added support for `{ Уникальное свойство ... }`, `{ Unique Modifier ... }`, `{ Свойство руны ... }`, `{ Свойство зачарования ... }` headers and Russian PoE 2 wording for movement speed, attack/cast speed, crit chance, and crit damage bonus (`повышение скорости передвижения`, `повышение скорости атаки`, `повышение шанса крит`, `бонусу критического урона`).

## [1.1.1] - 2026-12-20

### Fixed
- **Live PoE 2 `Client.txt` Parsing (`src/log.rs`)**: added support for `[SCENE] Set Source [<zone>]` zone transitions and Russian level-up lines (`достигает N уровня`) so `read_client_log`, `session_stats`, and `farming_stats` accurately track live PoE 2 runs.

## [1.1.0] - 2026-12-20

### Added
- **Dynamic Trade2 Stat Dictionary (`/api/trade2/data/stats`)**: cached 1-hour catalog enabling arbitrary `custom_mods` in `search_trade` and automatic `+Level of all ... Skills` resolution in `price_check_rare`.
- **Non-linear Archetype Simulation (`src/sim.rs`)**: detects `Archmage`, `Mind over Matter`, `Eldritch Battery`, and `Chaos Inoculation` — scales Mana directly into Spell DPS (`Archmage`) and EHP (`MoM`), plus secondary Armour/Evasion mitigation in EHP.
- **Craft Breakpoints & Craft-vs-Buy Economics (`src/craft.rs`)**: `ilvl` tier breakpoint checks (82+ boots/weapons, 81+ armour/res, 79+ amulets) and estimated Exalted cost vs Trade2 guidance.
- **HTTP Retry with Backoff (`src/api.rs`)**: automatic retry on transient network/5xx errors without retrying 4xx.
- **League Currency Benchmarks (`src/meta.rs`)**: `compare_meta_builds` now includes live top currency benchmarks from `poe.ninja`.

## [1.0.0] - 2026-12-20

First stable production release — 23 MCP Tools, 4 MCP Resources, 4 MCP Prompts, cross-platform Windows/Linux/macOS support, 39 automated unit + stdio E2E tests.

### Added
- **Precursor Tablet evaluation** inside `audit_waystone` (auto-detects Breach/Ritual/Delirium/Expedition/Overseer tablets, maps in range, and high-value juice mods).
- `CHANGELOG.md` and "What You Can Ask Your AI" workflow examples in `README.md` / `README.ru.md`.

## [0.8.0] - 2026-12-20
- **`Ctrl+Alt+C` Advanced Tooltip Parser** (`src/item.rs`): exact Prefix/Suffix counts (`0..=3`), open prefix/suffix slots, mod tiers (`T1–T10`), Fractured detection, and `roll_perfection_pct` (`0–100%`).
- **`validate_craft_plan`** (`src/craft.rs`): deterministic PoE 2 anti-hallucination craft validator blocking PoE 1 mechanics (Alt-spam, Scouring, Crafting Bench, Metacrafting, Harvest, Fossils) and checking Corrupted/Rarity/affix-slot/Omen constraints.
- **`campaign_bonuses`** (`src/campaign.rs`): permanent campaign reward checklist (Acts 1–3) cross-referenced with `Client.txt`.
- Removed duplicate PoB2 XML decoding in `export_dashboard`.

## [0.7.0] - 2026-12-20
- Expanded `ItemModSummary`, `ModDeltas`, and Trade2 filters for `+Level of Skills`, `Spirit`, `Item Rarity`, `Mana`, `Attack/Cast Speed`, `Crit Chance`, and `Crit Damage Bonus`.
- Upgraded `simulate_upgrade` with weapon base-crit scaling, `+Levels to Skills` (~12%/lvl), non-weapon speed/crit impact, and dynamic Life/ES pool scalers.
- Upgraded `audit_build` with duplicate support gem detection, `Elemental Focus` anti-synergy checks, empty rune socket checks, `< 20%` quality checks, and unused Spirit tips.
- Added global **Anoint / Instilled Notable Finder** (`anoint_candidates`) + `value_per_point` in `resolve_passive_tree`, and build-specific DPS bricks + `juice_score` / `risk_reward` in `audit_waystone`.

## [0.6.0] - 2026-12-20
- Added `audit_waystone` (Waystone danger & combo analysis, EN/RU).
- Added bundled SQLite progress history (`record_snapshot`, `get_progress_history`, `poe2://history/progress`).
- Added self-contained dark-fantasy HTML build dashboard (`export_dashboard`).

## [0.5.0] - 2026-12-20
- Added automatic active challenge league detection from `poe.ninja` (`resolve_active_league`).
- Added `craft_advisor` with live currency price annotations.
- Added `simulate_upgrade` build-level DPS/Life/ES/EHP projection.

## [0.4.0] - 2026-12-20
- Added official Trade2 API client (`search_trade`, `price_check_rare`) with rate limiting.
- Added live `farming_stats` tracker and `compare_meta_builds`.
- Added `poe2-mcp init` CLI, GitHub Release workflow, and stdio E2E integration test.

## [0.2.0 – 0.3.0] - 2026-12-20
- Migrated MCP transport to official Rust SDK (`rmcp` + `tokio`), cross-platform clipboard (`arboard`), structured `tracing` logs to `stderr`, and `poe2-mcp doctor`.
- Added MCP Resources & Prompts, item defense parsing, RU→EN economy lookup, HTTP timeouts/TTL caching, `tree.json` mtime caching, and PoB2 active set parsing (`activeItemSet`/`activeSpec`/`activeSkillSet`).
