<p align="center">
  <img src="assets/banner.jpg" alt="poe2-mcp — Rust MCP Server for Path of Exile 2" width="100%" />
</p>

# poe2-mcp

[![CI](https://github.com/Driics/poe2-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/Driics/poe2-mcp/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Driics/poe2-mcp)](https://github.com/Driics/poe2-mcp/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![M8ven Verified](https://m8ven.ai/badge/mcp/driics-poe2-mcp-vu9uaj?variant=verified&v=23dfab55fb31e86258cea58ac7748103)](https://m8ven.ai/mcp/driics-poe2-mcp-vu9uaj?s=readme)

*Read this in [Russian (Русский)](README.ru.md).*

Fast, cross-platform local **Model Context Protocol (MCP)** server written in Rust (`rmcp` + `tokio`) for **Path of Exile 2**. Give any MCP-compatible AI assistant (Antigravity, Claude Desktop, Cursor) instant, browser-free access to your Path of Building 2 builds, passive tree graph, in-game clipboard items, `Client.txt` farming stats, `poe.ninja` economy, and the official Trade2 API.

---

## Features

### 23 MCP Tools
| Category | Tool | What it does |
| --- | --- | --- |
| **PoB 2 Builds** | `decode_pob2` | Decodes `pobb.in/<id>`, raw PoB2 export codes, or the newest local `.xml` build (respecting `activeItemSet`, `activeSpec`, `activeSkillSet`). |
| | `audit_build` | Stage-aware (`campaign` / `endgame`) build audit: flags Brutality conflicts, uncapped elemental & negative Chaos resists, CI/ES-safe life checks, white/outdated slots, missing boot movespeed, charms, and low gem levels. |
| | `diff_builds` | Compares two builds (`before` vs `after`): exact stat deltas, mod-level recraft diffs per slot, skill/support changes, and passive node diffs resolved to node names via `tree.json`. |
| **Passive Tree** | `resolve_passive_tree` | Loads and caches local PoB2 `tree.json`, lists allocated Notables/Keystones, and runs multi-source BFS (skipping foreign Ascendancies) to find nearest Jewel Sockets and matching Notables. |
| **Clipboard & Items** | `parse_item` | Parses English and Russian PoE 2 tooltips (`Ctrl+C`) and PoB XML items: weapon `pDPS`/`eDPS`/`chaosDPS`/`totalDPS`, defenses (`Armour`/`Evasion`/`ES`/`Block`/`Spirit`), and mod totals (`Life`, resists, attributes, movespeed). |
| | `read_clipboard_item` | Reads the OS clipboard (`arboard`) and optionally compares against an equipped PoB2 slot with DPS/defense/mod deltas and cap-break warnings. |
| | `simulate_upgrade` | Simulates equipping a candidate item (`Ctrl+C` or text) on your PoB2 build: projects build-level Total DPS, Life/ES, EHP (with resist-cap mitigation), movespeed delta, and `clear_upgrade`/`sidegrade`/`downgrade` verdict. |
| | `craft_advisor` | Analyzes a copied item base (`Ctrl+C` or `Ctrl+Alt+C` for exact prefix/suffix slots & roll perfection) and builds a step-by-step PoE 2 crafting plan annotated with live currency prices. |
| | `validate_craft_plan` | Deterministic PoE 2 anti-hallucination craft validator: blocks PoE 1 mechanics (Alt-spam, Scouring, Crafting Bench, Metacrafting, Harvest, Fossils) and checks Corrupted/Rarity/full-affix/Omen constraints. |
| | `price_check_clipboard` | Looks up live `poe.ninja` exchange rates for copied currencies, runes, essences, fragments, and omens (includes RU→EN translation). |
| **Trade2 & Economy** | `search_trade` | Rate-limited search against `pathofexile.com/api/trade2` by category, DPS, defenses, life, total elemental/chaos resists, movespeed, and max price (Exalted/Divine), returning live listings + clickable trade URL. |
| | `price_check_rare` | Automatically builds a relaxed (85% roll) Trade2 query from a copied rare item and returns comparable live listings + trade URL. |
| | `fetch_economy` | Cached (5-min TTL) `poe.ninja` PoE 2 exchange overview with clean `items` lookup filtering. |
| | `compare_meta_builds` | Fetches `poe.ninja` PoE 2 build league snapshots, extracts your PoB2 ascendancy/skill/uniques, and builds a filtered meta link. |
| **Client.txt & Live** | `read_client_log` | Reads the tail of local `Client.txt` for current zone, recent level-ups, deaths, and trade whispers. |
| | `session_stats` | Summarizes the latest play session: unique zones, deaths grouped by zone, level-ups, and whispers. |
| | `farming_stats` | Live farming metrics: session duration, combat zones/maps per hour, avg zone time, hideout time %, and per-run deaths. |
| | `audit_waystone` | Audits a copied Waystone/Map (`Ctrl+C`, EN/RU) for lethal mods & combos, build-specific DPS bricks, and `juice_score` / `risk_reward`. |
| | `campaign_bonuses` | Checklist of all permanent PoE 2 campaign rewards (Passive Skill Points, Spirit, Life, Resistances, Venom Draught) cross-referenced with visited zones in `Client.txt`. |
| | `fetch_ggg_character` | Fetches live character data from GGG's official OAuth 2.1 API (`POE_OAUTH_TOKEN`). |
| **History & UI** | `record_snapshot` | Saves timestamped PoB2 build stats and/or `Client.txt` farming sessions into local SQLite (`history.db`) with delta vs previous snapshot. |
| | `get_progress_history` | Returns historical build snapshots, DPS/Life/ES/EHP trends, and aggregate farming totals from SQLite. |
| | `export_dashboard` | Generates a self-contained dark-fantasy HTML build dashboard (stats, resistance bars, audit, gear, skills, and SQLite history). |

### 4 MCP Resources & 4 Prompts
- **Resources:** `poe2://build/latest`, `poe2://session/current`, `poe2://economy/currency`, `poe2://history/progress`
- **Prompts:** `audit_my_build`, `evaluate_clipboard_upgrade`, `plan_next_passives`, `check_waystone_safety`

---

## What You Can Ask Your AI

- *"Audit my latest PoB2 build and list the top 5 cheapest upgrades."* → `audit_build` + `decode_pob2`
- *"I just pressed `Ctrl+Alt+C` on these boots — are they an upgrade, and what's the safest way to finish crafting them?"* → `simulate_upgrade` + `craft_advisor` + `validate_craft_plan`
- *"Check this Waystone / Precursor Tablet I copied — will it rip my build?"* → `audit_waystone`
- *"Price-check the rare bow in my clipboard and find a better one under 25 Exalted."* → `price_check_rare` + `search_trade`
- *"What are the best next 6 passive points and best Amulet Anoint for Lightning damage?"* → `resolve_passive_tree`
- *"How fast am I farming tonight, and save a progress snapshot + HTML dashboard."* → `farming_stats` + `record_snapshot` + `export_dashboard`
- *"Did I miss any permanent Spirit or Passive Skill Book bosses in Act 1–3?"* → `campaign_bonuses`

---

## Quickstart

### 1. Download or Build
- **Prebuilt binaries (Windows / Linux / macOS):** download from [GitHub Releases](https://github.com/Driics/poe2-mcp/releases).
- **Build from source:**
  ```bash
  git clone https://github.com/Driics/poe2-mcp.git
  cd poe2-mcp
  cargo build --release
  ```

### 2. Verify Local Environment
```bash
poe2-mcp doctor
```
Checks auto-detected paths for PoB2 builds, `tree.json`, `Client.txt`, OS clipboard availability, and environment variables.

### 3. Configure Your MCP Client
Generate a config snippet (or pass `--write` to merge it automatically):
```bash
poe2-mcp init --client antigravity   # or: claude | cursor
poe2-mcp init --client antigravity --write
```

Manual JSON example:
```json
{
  "mcpServers": {
    "poe2": {
      "command": "/path/to/poe2-mcp",
      "env": {
        "POE2_LEAGUE": "Standard"
      }
    }
  }
}
```

### Optional Environment Variables
| Variable | Purpose |
| --- | --- |
| `POB2_BUILDS_DIR` | Directory containing Path of Building 2 `.xml` builds |
| `POB2_TREE_JSON` | Explicit path to PoB2 `tree.json` |
| `POE2_CLIENT_LOG` | Explicit path to Path of Exile 2 `Client.txt` |
| `POE2_LEAGUE` | Override league for `poe.ninja` & Trade2 queries (auto-detected from `poe.ninja` if unset) |
| `POE2_CHARACTER` | Default character name for `fetch_ggg_character` |
| `POE_OAUTH_TOKEN` | GGG OAuth 2.1 Bearer token (`scope: account:characters`) |
| `POE_SESSION_ID` | Optional `POESESSID` cookie for official Trade2 API |
| `POE2_HISTORY_DB` | Optional explicit path to SQLite progress history DB |
| `RUST_LOG` | Tracing log filter written to `stderr` (default: `info`) |

---

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

## License

[MIT](LICENSE)
