use crate::{
    api, audit, campaign, clipboard, craft, dashboard, history, item, log, meta, pob, sim, trade,
    tree, waystone,
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, GetPromptRequestParams, GetPromptResponse, GetPromptResult,
        Implementation, ListPromptsResult, ListResourcesResult, MetaObject, PaginatedRequestParams,
        Prompt, PromptArgument, PromptMessage, ReadResourceRequestParams, ReadResourceResponse,
        ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportPassiveTreeMapParams {
    /// Optional pobb.in URL, PoB2 export code, or local XML path (omit for newest local PoB2 build).
    pub pob_input: Option<String>,
    /// Optional keyword to filter recommended passive paths (e.g. 'Lightning', 'Cold', 'Blind', 'Life', 'Evasion').
    pub search: Option<String>,
    /// Maximum passive points away to search for recommended routes (default 6, max 20).
    pub max_hops: Option<usize>,
    /// Maximum number of recommended routes to highlight on the map (default 6, max 10).
    pub max_routes: Option<usize>,
    /// Optional output path for the standalone offline HTML file (defaults to %LOCALAPPDATA%/poe2-mcp/passive-tree.html).
    pub output_path: Option<String>,
    /// Optional explicit path to PoB2 tree.json (overrides POB2_TREE_JSON and auto-detection).
    pub tree_path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AuditBuildParams {
    /// Optional pobb.in URL, raw PoB2 code, or XML path. Omit to audit newest local PoB2 build.
    pub input: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DiffBuildsParams {
    /// Earlier build: pobb.in URL, raw PoB2 code, or XML path.
    pub before: String,
    /// Newer build: pobb.in URL, raw PoB2 code, or XML path. Omit to use newest local PoB2 build.
    pub after: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PriceCheckClipboardParams {
    /// League name (defaults to POE2_LEAGUE or 'Standard').
    pub league: Option<String>,
    /// Optional explicit poe.ninja category (e.g. 'Currency', 'Runes', 'Essences', 'Fragments'). Auto-detected if omitted.
    pub category: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionStatsParams {
    /// Optional explicit path to PoE 2 Client.txt.
    pub log_path: Option<String>,
    /// Kilobytes to inspect from the end of Client.txt (default 1024).
    pub tail_kb: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DecodePob2Params {
    /// Optional pobb.in URL, raw PoB2 base64 code, or path to local .xml file. Omit to read latest local PoB2 build.
    pub input: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadClipboardItemParams {
    /// Optional pobb.in URL, PoB2 export code, or local XML path to compare the clipboard item against.
    pub compare_pob: Option<String>,
    /// Optional slot name (e.g. 'Weapon 1', 'Boots', 'Amulet'). Auto-detected if omitted.
    pub compare_slot: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResolvePassiveTreeParams {
    /// Optional pobb.in URL, PoB2 export code, or local XML path. If omitted, provide node_ids or it reads the newest local PoB2 build.
    pub pob_input: Option<String>,
    /// Optional explicit array of passive node IDs instead of pob_input.
    pub node_ids: Option<Vec<u32>>,
    /// Optional keyword to filter nearest Notables/Keystones (e.g. 'Lightning', 'Bow', 'Accuracy', 'Evasion', 'Movement').
    pub search: Option<String>,
    /// Maximum passive points away to search (default 8, max 20).
    pub max_hops: Option<usize>,
    /// Optional explicit path to PoB2 tree.json (overrides POB2_TREE_JSON and auto-detection).
    pub tree_path: Option<String>,
    /// Optional character class name (e.g. 'Shadow', 'Monk', 'Ranger') to resolve class-specific switchable starting nodes. Auto-detected when using pob_input.
    pub class_name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ParseItemParams {
    /// Raw item tooltip text copied from Path of Exile 2.
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadClientLogParams {
    /// Optional explicit path to PoE 2 Client.txt. Auto-detects standard Steam/Standalone paths or POE2_CLIENT_LOG.
    pub log_path: Option<String>,
    /// Kilobytes to read from the end of Client.txt (default 256).
    pub tail_kb: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FetchEconomyParams {
    /// League name (defaults to POE2_LEAGUE env var or 'Standard').
    pub league: Option<String>,
    /// Economy category (default: 'Currency', e.g. 'Currency', 'Runes', 'Fragments').
    pub category: Option<String>,
    /// Optional substring filter (e.g. 'Exalted', 'Divine').
    pub search: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FetchGggCharacterParams {
    /// Character name (defaults to POE2_CHARACTER env var).
    pub character_name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FarmingStatsParams {
    /// Optional explicit path to PoE 2 Client.txt.
    pub log_path: Option<String>,
    /// Kilobytes to inspect from the end of Client.txt (default 2048).
    pub tail_kb: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CustomModFilterParam {
    /// Mod text (e.g. 'to Level of all Minion Skills', 'Increased Effect of Socketed Items') or explicit Trade2 stat ID.
    pub text: String,
    /// Optional minimum value.
    pub min: Option<f64>,
    /// Optional maximum value.
    pub max: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchTradeParams {
    /// League name (defaults to POE2_LEAGUE or 'Standard').
    pub league: Option<String>,
    /// Item category (e.g. 'Boots', 'Bow', 'Body Armour', 'Ring', 'Amulet', 'Quiver', 'Crossbow', 'Focus').
    pub category: Option<String>,
    /// Optional exact base type or unique name.
    pub item_type: Option<String>,
    /// Minimum total weapon DPS.
    pub min_dps: Option<f64>,
    /// Minimum physical DPS.
    pub min_pdps: Option<f64>,
    /// Minimum elemental DPS.
    pub min_edps: Option<f64>,
    /// Minimum Armour.
    pub min_armour: Option<u32>,
    /// Minimum Evasion.
    pub min_evasion: Option<u32>,
    /// Minimum Energy Shield.
    pub min_es: Option<u32>,
    /// Minimum Spirit.
    pub min_spirit: Option<u32>,
    /// Minimum +maximum Life.
    pub min_life: Option<i32>,
    /// Minimum +maximum Mana.
    pub min_mana: Option<i32>,
    /// Minimum % increased Rarity of Items found.
    pub min_item_rarity: Option<i32>,
    /// Minimum total elemental resistances (pseudo sum of Fire+Cold+Lightning).
    pub min_total_ele_res: Option<i32>,
    /// Minimum Chaos Resistance.
    pub min_chaos_res: Option<i32>,
    /// Minimum % increased Movement Speed.
    pub min_movement_speed: Option<i32>,
    /// Optional arbitrary Trade2 mod filters resolved dynamically via /api/trade2/data/stats (e.g. [{"text": "to Level of all Minion Skills", "min": 2}]).
    pub custom_mods: Option<Vec<CustomModFilterParam>>,
    /// Optional maximum required character level (useful while leveling through campaign).
    pub max_req_level: Option<u32>,
    /// Maximum price in Exalted Orbs.
    pub max_price_exalted: Option<f64>,
    /// Maximum price in Divine Orbs (takes priority over max_price_exalted).
    pub max_price_divine: Option<f64>,
    /// Only show online sellers (default true).
    pub online_only: Option<bool>,
    /// Number of listings to fetch (default 8, max 10).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PriceCheckRareParams {
    /// League name (defaults to POE2_LEAGUE or 'Standard').
    pub league: Option<String>,
    /// Optional raw item tooltip text. Omit to read from the OS clipboard (Ctrl+C in PoE 2).
    pub text: Option<String>,
    /// Number of comparable listings to fetch (default 8, max 10).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CompareMetaBuildsParams {
    /// League name (defaults to POE2_LEAGUE or auto-detected active league).
    pub league: Option<String>,
    /// Optional ascendancy name (auto-detected from PoB2 build if omitted).
    pub ascendancy: Option<String>,
    /// Optional main skill name (auto-detected from PoB2 build if omitted).
    pub skill: Option<String>,
    /// Optional pobb.in URL, PoB2 export code, or XML path to compare against meta.
    pub pob_input: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CraftAdvisorParams {
    /// Optional raw item tooltip text. Omit to read from the OS clipboard (Ctrl+C in PoE 2).
    pub text: Option<String>,
    /// Optional crafting goal: 'auto', 'phys_dps', 'ele_dps', 'es_defense', 'life_res', 'movespeed'.
    pub goal: Option<String>,
    /// Optional league name for live crafting currency prices (auto-detected if omitted).
    pub league: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SimulateUpgradeParams {
    /// Optional raw candidate item tooltip text. Omit to read from the OS clipboard (Ctrl+C in PoE 2).
    pub text: Option<String>,
    /// Optional pobb.in URL, PoB2 export code, or local XML path (omit for newest local PoB2 build).
    pub pob_input: Option<String>,
    /// Optional target slot name (e.g. 'Weapon 1', 'Boots', 'Body Armour'). Auto-detected if omitted.
    pub slot: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AuditWaystoneParams {
    /// Optional raw Waystone tooltip text. Omit to read from the OS clipboard (Ctrl+C on a Waystone in PoE 2).
    pub text: Option<String>,
    /// Optional pobb.in URL, PoB2 code, or XML path for build-specific danger checks (resist overcap, ES recovery).
    pub pob_input: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecordSnapshotParams {
    /// Optional pobb.in URL, PoB2 export code, or local XML path (omit for newest local PoB2 build).
    pub pob_input: Option<String>,
    /// Also record the latest Client.txt farming session metrics (default true).
    pub include_farming: Option<bool>,
    /// Optional explicit path to Client.txt.
    pub log_path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetProgressHistoryParams {
    /// Maximum number of recent build snapshots and farming sessions to return (default 20, max 100).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportDashboardParams {
    /// Optional pobb.in URL, PoB2 export code, or local XML path (omit for newest local PoB2 build).
    pub pob_input: Option<String>,
    /// Optional output .html file path (defaults to local app data poe2-mcp/dashboard.html).
    pub output_path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateCraftPlanParams {
    /// Ordered list of crafting steps to validate against PoE 2 rules (e.g. ["Use Essence", "Exalt", "Omen of Whittling"]).
    pub steps: Vec<String>,
    /// Optional raw item text (Ctrl+C or Ctrl+Alt+C) to validate steps against the item's rarity, corruption, and prefix/suffix slots.
    pub item_text: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CampaignBonusesParams {
    /// Optional act number filter (1, 2, or 3). Omit to list all permanent campaign bonuses.
    pub act: Option<u8>,
    /// Optional explicit path to Client.txt to check which bonus zones were visited.
    pub log_path: Option<String>,
}

#[derive(Clone)]
pub struct Poe2Server {
    tool_router: ToolRouter<Self>,
}

async fn run_blocking_json<T, F>(tool_name: &'static str, f: F) -> Result<CallToolResult, ErrorData>
where
    T: Serialize + Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tracing::debug!(tool = tool_name, "handling tool call");
    let joined = tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ErrorData::internal_error(format!("Worker task failed: {}", e), None))?;

    match joined {
        Ok(val) => {
            let text = serde_json::to_string_pretty(&val).map_err(|e| {
                ErrorData::internal_error(format!("JSON serialize failed: {}", e), None)
            })?;
            Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
        }
        Err(msg) => {
            tracing::warn!(tool = tool_name, error = %msg, "tool returned error");
            Ok(CallToolResult::error(vec![ContentBlock::text(msg)]))
        }
    }
}

#[tool_router]
impl Poe2Server {
    pub fn new() -> Self {
        let mut tool_router = Self::tool_router();
        if let Some(route) = tool_router.map.get_mut("export_passive_tree_map") {
            let mut meta = serde_json::Map::new();
            meta.insert(
                "ui".into(),
                serde_json::json!({ "resourceUri": dashboard::PASSIVE_TREE_APP_URI }),
            );
            meta.insert(
                "com.google.antigravity/ui".into(),
                serde_json::json!({
                    "entrypoints": [
                        { "type": "aux_pane", "title": "PoE 2 Passive Tree" }
                    ]
                }),
            );
            route.attr.meta = Some(MetaObject(meta));
        }
        Self { tool_router }
    }

    #[tool(
        description = "Run a fast automated audit on a PoB2 build (pobb.in URL, raw PoB2 code, or newest local XML) to flag critical issues: support conflicts (like Brutality on elemental builds), low resists/life/hit chance, white/outdated gear, missing boot movespeed, and unused ascendancy synergies.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn audit_build(
        &self,
        Parameters(params): Parameters<AuditBuildParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("audit_build", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            audit::audit_build(params.input.as_deref(), env_dir.as_deref())
        })
        .await
    }

    #[tool(
        description = "Compare two PoB2 builds (before vs after) and report exact stat deltas, changed gear slots, and added/removed passive node IDs.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn diff_builds(
        &self,
        Parameters(params): Parameters<DiffBuildsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("diff_builds", move || {
            if params.before.trim().is_empty() {
                return Err("Missing required argument 'before'".to_string());
            }
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            audit::diff_builds(&params.before, params.after.as_deref(), env_dir.as_deref())
        })
        .await
    }

    #[tool(
        description = "Read the current OS clipboard (Ctrl+C on a currency, rune, essence, fragment, or omen in PoE 2) and look up its live exchange rate on poe.ninja's public PoE 2 economy API.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn price_check_clipboard(
        &self,
        Parameters(params): Parameters<PriceCheckClipboardParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("price_check_clipboard", move || {
            let league = api::resolve_active_league(params.league.as_deref());
            clipboard::price_check_clipboard(&league, params.category.as_deref())
        })
        .await
    }

    #[tool(
        description = "Analyze the latest PoE 2 play session from local Client.txt: current zone, unique zones visited, deaths grouped by zone, level-ups, and recent trade whispers.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn session_stats(
        &self,
        Parameters(params): Parameters<SessionStatsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("session_stats", move || {
            let tail_kb = params.tail_kb.unwrap_or(1024);
            log::session_stats(params.log_path.as_deref(), tail_kb)
        })
        .await
    }

    #[tool(
        description = "Decode a Path of Building 2 build from a pobb.in URL, raw PoB2 export code, or local .xml file (defaults to the newest XML in POB2_BUILDS_DIR). Returns level, class, stats, equipped items, skills/supports, and passive node count.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn decode_pob2(
        &self,
        Parameters(params): Parameters<DecodePob2Params>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("decode_pob2", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            pob::decode_pob2(params.input.as_deref(), env_dir.as_deref())
        })
        .await
    }

    #[tool(
        description = "Read the current OS clipboard (after pressing Ctrl+C on an item in Path of Exile 2), parse its stats/DPS, and optionally compare it directly against an equipped slot from a PoB2 build or pobb.in URL.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn read_clipboard_item(
        &self,
        Parameters(params): Parameters<ReadClipboardItemParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("read_clipboard_item", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            clipboard::read_and_parse_clipboard(
                params.compare_pob.as_deref(),
                params.compare_slot.as_deref(),
                env_dir.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Resolve allocated passive node IDs using local Path of Building 2 tree.json, list all allocated Notables/Keystones, and run shortest-path BFS to find nearest Jewel Sockets and Notables matching a search query (e.g. 'Lightning', 'Bow', 'Accuracy', 'Movement Speed').",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn resolve_passive_tree(
        &self,
        Parameters(params): Parameters<ResolvePassiveTreeParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("resolve_passive_tree", move || {
            let max_hops = params.max_hops.unwrap_or(8);
            let (node_ids, class_name, ascendancy): (Vec<u32>, Option<String>, Option<String>) =
                if let Some(ids) = params.node_ids {
                    (ids, params.class_name, None)
                } else {
                    let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
                    let b = pob::decode_pob2(params.pob_input.as_deref(), env_dir.as_deref())?;
                    let ids = b
                        .passive_nodes
                        .iter()
                        .filter_map(|s| s.parse::<u32>().ok())
                        .collect();
                    let cls = params.class_name.or_else(|| {
                        let c = b.class_name.trim();
                        if c.is_empty() {
                            None
                        } else {
                            Some(c.to_string())
                        }
                    });
                    let asc = {
                        let a = b.ascendancy.trim();
                        if a.is_empty() {
                            None
                        } else {
                            Some(a.to_string())
                        }
                    };
                    (ids, cls, asc)
                };
            tree::resolve_passive_tree(
                &node_ids,
                params.search.as_deref(),
                max_hops,
                params.tree_path.as_deref(),
                class_name.as_deref(),
                ascendancy.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Parse a Path of Exile 2 item copied from in-game via Ctrl+C (supports Russian and English clients) and compute exact weapon DPS (pDPS, eDPS, chaosDPS, totalDPS), APS, crit, requirements, sockets, and mods.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn parse_item(
        &self,
        Parameters(params): Parameters<ParseItemParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("parse_item", move || {
            if params.text.trim().is_empty() {
                return Err("Missing required argument 'text'".to_string());
            }
            Ok(item::parse_poe2_item(&params.text))
        })
        .await
    }

    #[tool(
        description = "Read the tail of Path of Exile 2's local Client.txt log to see current zone/area, recent level-ups, deaths, and trade whispers.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn read_client_log(
        &self,
        Parameters(params): Parameters<ReadClientLogParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("read_client_log", move || {
            let tail_kb = params.tail_kb.unwrap_or(256);
            log::read_client_log(params.log_path.as_deref(), tail_kb)
        })
        .await
    }

    #[tool(
        description = "Query poe.ninja's public PoE 2 economy API for currency/rune/item exchange rates.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn fetch_economy(
        &self,
        Parameters(params): Parameters<FetchEconomyParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("fetch_economy", move || {
            let league = api::resolve_active_league(params.league.as_deref());
            let category = params
                .category
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Currency".to_string());
            api::fetch_poe2_economy(&league, &category, params.search.as_deref())
        })
        .await
    }

    #[tool(
        description = "Fetch live PoE 2 character data from GGG's official OAuth 2.1 API (requires POE_OAUTH_TOKEN env var).",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn fetch_ggg_character(
        &self,
        Parameters(params): Parameters<FetchGggCharacterParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("fetch_ggg_character", move || {
            let char_name = params
                .character_name
                .filter(|s| !s.trim().is_empty())
                .or_else(|| std::env::var("POE2_CHARACTER").ok())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Pass 'character_name' or set POE2_CHARACTER env var.".to_string()
                })?;
            api::fetch_ggg_character(&char_name)
        })
        .await
    }

    #[tool(
        description = "Compute live farming efficiency metrics from local Client.txt: session duration, combat zones/maps per hour, average zone clear time, hideout time %, deaths per run, and recent runs.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn farming_stats(
        &self,
        Parameters(params): Parameters<FarmingStatsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("farming_stats", move || {
            let tail_kb = params.tail_kb.unwrap_or(2048);
            log::farming_stats(params.log_path.as_deref(), tail_kb)
        })
        .await
    }

    #[tool(
        description = "Search Path of Exile 2's official Trade2 API for gear upgrades by category, DPS, defenses, life, total elemental/chaos resistances, movement speed, and max price (Exalted/Divine). Rate-limited and returns live listings + clickable trade URL.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn search_trade(
        &self,
        Parameters(params): Parameters<SearchTradeParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("search_trade", move || {
            let league = api::resolve_active_league(params.league.as_deref());
            let q = trade::TradeSearchQuery {
                league,
                category: params.category,
                item_type: params.item_type,
                min_dps: params.min_dps,
                min_pdps: params.min_pdps,
                min_edps: params.min_edps,
                min_armour: params.min_armour,
                min_evasion: params.min_evasion,
                min_es: params.min_es,
                min_spirit: params.min_spirit,
                min_life: params.min_life,
                min_mana: params.min_mana,
                min_item_rarity: params.min_item_rarity,
                min_total_ele_res: params.min_total_ele_res,
                min_chaos_res: params.min_chaos_res,
                min_movement_speed: params.min_movement_speed,
                custom_mods: params
                    .custom_mods
                    .unwrap_or_default()
                    .into_iter()
                    .map(|m| trade::CustomModFilter {
                        text: m.text,
                        min: m.min,
                        max: m.max,
                    })
                    .collect(),
                max_req_level: params.max_req_level,
                max_price_exalted: params.max_price_exalted,
                max_price_divine: params.max_price_divine,
                online_only: params.online_only.unwrap_or(true),
                limit: params.limit.unwrap_or(8),
            };
            trade::search_trade(&q)
        })
        .await
    }

    #[tool(
        description = "Price-check a rare PoE 2 item from clipboard (Ctrl+C) or raw text by automatically generating a relaxed Trade2 search query (85% of item DPS/defenses/life/resists) and returning comparable live listings + trade URL.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn price_check_rare(
        &self,
        Parameters(params): Parameters<PriceCheckRareParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("price_check_rare", move || {
            let league = api::resolve_active_league(params.league.as_deref());
            trade::price_check_rare(&league, params.text.as_deref(), params.limit.unwrap_or(8))
        })
        .await
    }

    #[tool(
        description = "Compare a PoB2 build (or ascendancy + main skill) against poe.ninja's PoE 2 meta build index and return league snapshots, build context, and a direct filtered poe.ninja builds URL.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn compare_meta_builds(
        &self,
        Parameters(params): Parameters<CompareMetaBuildsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("compare_meta_builds", move || {
            let league = api::resolve_active_league(params.league.as_deref());
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            meta::compare_meta_builds(
                &league,
                params.ascendancy.as_deref(),
                params.skill.as_deref(),
                params.pob_input.as_deref(),
                env_dir.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Analyze a PoE 2 item (from clipboard Ctrl+C or raw text) and produce a step-by-step crafting plan (Quality, Artificer's Orb sockets, Runes/Soul Cores, Essences, Regal, Exalted slams, Omens) annotated with live currency prices.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn craft_advisor(
        &self,
        Parameters(params): Parameters<CraftAdvisorParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("craft_advisor", move || {
            craft::advise_craft(
                params.text.as_deref(),
                params.goal.as_deref(),
                params.league.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Simulate equipping a candidate item (from clipboard Ctrl+C or raw text) on a PoB2 build: projects build-level Total DPS, Life/ES, EHP (with resist cap mitigation), movement speed delta, warnings, and clear_upgrade/sidegrade/downgrade verdict.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn simulate_upgrade(
        &self,
        Parameters(params): Parameters<SimulateUpgradeParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("simulate_upgrade", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            sim::simulate_upgrade(
                params.text.as_deref(),
                params.pob_input.as_deref(),
                params.slot.as_deref(),
                env_dir.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Audit a Path of Exile 2 Waystone/Map (from clipboard Ctrl+C or raw text, EN/RU) for lethal mods and combos (-max res, penetration, Elemental Weakness vs overcap, crit+extra damage, less recovery) and juice stats (drop chance, rarity, pack size, delirium).",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn audit_waystone(
        &self,
        Parameters(params): Parameters<AuditWaystoneParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("audit_waystone", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            waystone::audit_waystone(
                params.text.as_deref(),
                params.pob_input.as_deref(),
                env_dir.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Save a timestamped snapshot of your current PoB2 build stats and/or Client.txt farming session into the local SQLite history database and return deltas vs the previous snapshot.",
        annotations(read_only_hint = false, open_world_hint = false)
    )]
    async fn record_snapshot(
        &self,
        Parameters(params): Parameters<RecordSnapshotParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("record_snapshot", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            history::record_snapshot(
                params.pob_input.as_deref(),
                params.include_farming.unwrap_or(true),
                params.log_path.as_deref(),
                env_dir.as_deref(),
                None,
            )
        })
        .await
    }

    #[tool(
        description = "Read historical PoB2 build snapshots and farming sessions from the local SQLite database with DPS/Life/ES/EHP progression trends and aggregate farming totals.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_progress_history(
        &self,
        Parameters(params): Parameters<GetProgressHistoryParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("get_progress_history", move || {
            history::get_progress_history(params.limit.unwrap_or(20), None)
        })
        .await
    }

    #[tool(
        description = "Generate a self-contained dark-fantasy HTML build dashboard (stats, resistance bars, audit findings, gear, skills, and SQLite progress history) and save it to disk.",
        annotations(read_only_hint = false, open_world_hint = false)
    )]
    async fn export_dashboard(
        &self,
        Parameters(params): Parameters<ExportDashboardParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("export_dashboard", move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            dashboard::export_dashboard(
                params.pob_input.as_deref(),
                params.output_path.as_deref(),
                env_dir.as_deref(),
            )
        })
        .await
    }

    #[tool(
        description = "Validate a proposed Path of Exile 2 crafting plan against real PoE 2 rules: blocks PoE 1 hallucinations (Alteration, Scouring, Crafting Bench, Metacrafting, Harvest, Fossils) and checks item state (Corrupted, Rarity, full Prefixes/Suffixes, Omen of Whittling warnings).",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn validate_craft_plan(
        &self,
        Parameters(params): Parameters<ValidateCraftPlanParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("validate_craft_plan", move || {
            craft::validate_craft_plan(&params.steps, params.item_text.as_deref())
        })
        .await
    }

    #[tool(
        description = "Generate an interactive Path of Exile 2 Passive Tree map (renders inline/side-pane as an MCP App UI and also writes a standalone offline HTML file) showing all allocated nodes, class-specific switchable variants, pan/zoom, hover tooltips, and numbered color-coded upgrade routes for your next passive points.",
        annotations(read_only_hint = false, open_world_hint = false)
    )]
    async fn export_passive_tree_map(
        &self,
        Parameters(params): Parameters<ExportPassiveTreeMapParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let started = std::time::Instant::now();
        tracing::info!(tool = "export_passive_tree_map", "executing tool");
        let res = tokio::task::spawn_blocking(move || {
            let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
            dashboard::export_passive_tree_map(
                params.pob_input.as_deref(),
                params.search.as_deref(),
                params.max_hops.unwrap_or(6),
                params.max_routes.unwrap_or(6),
                params.output_path.as_deref(),
                params.tree_path.as_deref(),
                env_dir.as_deref(),
            )
        })
        .await
        .map_err(|e| ErrorData::internal_error(format!("Worker panicked: {}", e), None))?;

        tracing::info!(
            tool = "export_passive_tree_map",
            elapsed_ms = started.elapsed().as_millis() as u64,
            ok = res.is_ok(),
            "tool finished"
        );

        match res {
            Ok(export) => {
                let summary = serde_json::json!({
                    "output_path": export.output_path,
                    "bytes_written": export.bytes_written,
                    "build_title": export.map_data.build_title,
                    "allocated_count": export.map_data.allocated_count,
                    "nodes_rendered": export.map_data.nodes.len(),
                    "routes": export.map_data.routes,
                });
                let text = serde_json::to_string_pretty(&summary).map_err(|e| {
                    ErrorData::internal_error(format!("Serialization error: {}", e), None)
                })?;
                let structured = serde_json::to_value(&export.map_data).map_err(|e| {
                    ErrorData::internal_error(
                        format!("Structured serialization error: {}", e),
                        None,
                    )
                })?;
                let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
                result.structured_content = Some(structured);
                Ok(result)
            }
            Err(msg) => {
                tracing::warn!(tool = "export_passive_tree_map", error = %msg, "tool returned error");
                Ok(CallToolResult::error(vec![ContentBlock::text(msg)]))
            }
        }
    }

    #[tool(
        description = "List all permanent Path of Exile 2 campaign bonuses (Passive Skill Points, Spirit, Maximum Life, permanent Resistances, Venom Draught) by Act and cross-reference which zones were visited in local Client.txt.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn campaign_bonuses(
        &self,
        Parameters(params): Parameters<CampaignBonusesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        run_blocking_json("campaign_bonuses", move || {
            Ok(campaign::check_campaign_bonuses(
                params.act,
                params.log_path.as_deref(),
            ))
        })
        .await
    }
}

fn passive_tree_ui_meta() -> MetaObject {
    let mut ui_meta = serde_json::Map::new();
    ui_meta.insert(
        "ui".into(),
        serde_json::json!({
            "prefersBorder": false,
            "csp": {
                "resourceDomains": ["https://cdn.poe2db.tw"]
            }
        }),
    );
    MetaObject(ui_meta)
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Poe2Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_prompts()
                .build(),
        )
        .with_server_info(Implementation::new("poe2-mcp", env!("CARGO_PKG_VERSION")))
        .with_instructions(
            "Local Path of Exile 2 MCP assistant: PoB2 build decoding/auditing/diffing, passive tree BFS, in-game clipboard item parsing & price checks, Client.txt session stats, and poe.ninja economy.",
        )
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let mut build_res = Resource::new("poe2://build/latest", "Latest Local PoB2 Build");
        build_res.description =
            Some("Decoded summary of the newest local Path of Building 2 .xml build.".into());
        build_res.mime_type = Some("application/json".into());

        let mut session_res = Resource::new("poe2://session/current", "Current Play Session");
        session_res.description =
            Some("Current Path of Exile 2 play session summary parsed from Client.txt.".into());
        session_res.mime_type = Some("application/json".into());

        let mut econ_res = Resource::new("poe2://economy/currency", "PoE 2 Currency Economy");
        econ_res.description =
            Some("Cached poe.ninja Currency exchange overview for the configured league.".into());
        econ_res.mime_type = Some("application/json".into());

        let mut hist_res = Resource::new("poe2://history/progress", "Build & Farming History");
        hist_res.description =
            Some("Historical build snapshots and farming sessions from local SQLite DB.".into());
        hist_res.mime_type = Some("application/json".into());

        let mut tree_app_res = Resource::new(
            dashboard::PASSIVE_TREE_APP_URI,
            "PoE 2 Interactive Passive Tree App",
        );
        tree_app_res.description = Some(
            "Interactive MCP App UI for visualizing PoE 2 passive tree allocations and recommended next routes."
                .into(),
        );
        tree_app_res.mime_type = Some("text/html;profile=mcp-app".into());
        tree_app_res.meta = Some(passive_tree_ui_meta());

        Ok(ListResourcesResult::with_all_items(vec![
            build_res,
            session_res,
            econ_res,
            hist_res,
            tree_app_res,
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let uri = request.uri;
        tracing::debug!(uri = %uri, "reading MCP resource");

        if uri == dashboard::PASSIVE_TREE_APP_URI {
            return Ok(
                ReadResourceResult::new(vec![ResourceContents::TextResourceContents {
                    uri,
                    mime_type: Some("text/html;profile=mcp-app".into()),
                    text: dashboard::PASSIVE_TREE_APP_HTML.to_string(),
                    meta: Some(passive_tree_ui_meta()),
                }])
                .into(),
            );
        }

        let json_result = match uri.as_str() {
            "poe2://build/latest" => tokio::task::spawn_blocking(|| {
                let env_dir = std::env::var("POB2_BUILDS_DIR").ok();
                let build = pob::decode_pob2(None, env_dir.as_deref())?;
                serde_json::to_string_pretty(&build).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| ErrorData::internal_error(format!("Worker failed: {}", e), None))?,
            "poe2://session/current" => tokio::task::spawn_blocking(|| {
                let stats = log::session_stats(None, 1024)?;
                serde_json::to_string_pretty(&stats).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| ErrorData::internal_error(format!("Worker failed: {}", e), None))?,
            "poe2://economy/currency" => tokio::task::spawn_blocking(|| {
                let league = api::resolve_active_league(None);
                let data = api::fetch_poe2_economy(&league, "Currency", None)?;
                serde_json::to_string_pretty(&data).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| ErrorData::internal_error(format!("Worker failed: {}", e), None))?,
            "poe2://history/progress" => tokio::task::spawn_blocking(|| {
                let report = history::get_progress_history(20, None)?;
                serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| ErrorData::internal_error(format!("Worker failed: {}", e), None))?,
            _ => {
                return Err(ErrorData::resource_not_found(
                    format!("Unknown resource URI: {}", uri),
                    None,
                ));
            }
        };

        let text = json_result.map_err(|e| ErrorData::internal_error(e, None))?;
        Ok(
            ReadResourceResult::new(vec![ResourceContents::TextResourceContents {
                uri,
                mime_type: Some("application/json".into()),
                text,
                meta: None,
            }])
            .into(),
        )
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        let audit_prompt = Prompt::new(
            "audit_my_build",
            Some("Audit a PoB2 build and prioritize concrete survivability, skill, and gear upgrades."),
            Some(vec![
                PromptArgument::new("input").with_description(
                    "Optional pobb.in URL, PoB2 export code, or XML path (omit for latest local build).",
                ),
            ]),
        );

        let upgrade_prompt = Prompt::new(
            "evaluate_clipboard_upgrade",
            Some(
                "Compare the item currently copied to the clipboard (Ctrl+C in PoE 2) against the equipped slot.",
            ),
            Some(vec![PromptArgument::new("compare_pob").with_description(
                "Optional pobb.in URL, PoB2 code, or XML path to compare against.",
            )]),
        );

        let passives_prompt = Prompt::new(
            "plan_next_passives",
            Some("Suggest the best next passive tree nodes and nearest Jewel Sockets for a build."),
            Some(vec![
                PromptArgument::new("focus").with_description(
                    "Target stat/theme, e.g. 'Lightning', 'Evasion', 'Life', 'Crit'.",
                ),
                PromptArgument::new("points")
                    .with_description("Approximate passive points budget (default: 6)."),
            ]),
        );

        let waystone_prompt = Prompt::new(
            "check_waystone_safety",
            Some("Audit the Waystone copied to clipboard (Ctrl+C) for lethal mods against your current build."),
            Some(vec![
                PromptArgument::new("pob_input").with_description(
                    "Optional pobb.in URL, PoB2 code, or XML path to check resist overcap and ES recovery.",
                ),
            ]),
        );

        Ok(ListPromptsResult::with_all_items(vec![
            audit_prompt,
            upgrade_prompt,
            passives_prompt,
            waystone_prompt,
        ]))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let arg = |key: &str| -> Option<String> {
            request
                .arguments
                .as_ref()
                .and_then(|m| m.get(key))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };

        match request.name.as_str() {
            "audit_my_build" => {
                let target = arg("input")
                    .map(|s| format!("the build at `{}`", s))
                    .unwrap_or_else(|| "my newest local PoB2 build".into());
                let text = format!(
                    "Run `audit_build` and `decode_pob2` on {}. Summarize the build's stage, defenses, DPS, and skills, then list the top 5 highest-impact upgrades ordered by priority (critical fixes first, then cheap gear/gem/rune wins).",
                    target
                );
                Ok(
                    GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                        .with_description("Guided PoB2 build audit")
                        .into(),
                )
            }
            "evaluate_clipboard_upgrade" => {
                let pob_hint = arg("compare_pob")
                    .map(|s| format!(" with `compare_pob` set to `{}`", s))
                    .unwrap_or_default();
                let text = format!(
                    "Call `read_clipboard_item`{} to inspect the item I just copied in Path of Exile 2. Compare its DPS, defenses, resists, and utility mods against my currently equipped slot and give a clear Equip / Skip / Craft verdict.",
                    pob_hint
                );
                Ok(
                    GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                        .with_description("Evaluate clipboard item upgrade")
                        .into(),
                )
            }
            "plan_next_passives" => {
                let focus = arg("focus").unwrap_or_else(|| "damage and survivability".into());
                let points = arg("points").unwrap_or_else(|| "6".into());
                let text = format!(
                    "Call `export_passive_tree_map` (and `resolve_passive_tree`) with `search` matching '{}' and `max_hops` = {}. Show the interactive passive tree map, review my currently allocated Notables/Keystones and nearest Jewel Sockets, then recommend the best path for my next {} passive points.",
                    focus, points, points
                );
                Ok(
                    GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                        .with_description("Plan next passive points")
                        .into(),
                )
            }
            "check_waystone_safety" => {
                let pob_hint = arg("pob_input")
                    .map(|s| format!(" with `pob_input` set to `{}`", s))
                    .unwrap_or_default();
                let text = format!(
                    "Call `audit_waystone`{} on the Waystone I just copied in Path of Exile 2. Explain any lethal mod combos for my build, summarize the map juice (drop chance, rarity, pack size, delirium), and give a clear Run / Caution / Reroll verdict.",
                    pob_hint
                );
                Ok(
                    GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                        .with_description("Audit copied Waystone safety")
                        .into(),
                )
            }
            other => Err(ErrorData::invalid_params(
                format!("Unknown prompt: {}", other),
                None,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_registers_all_twenty_four_tools_and_mcp_app_meta() {
        let server = Poe2Server::new();
        let tools = server.tool_router.list_all();
        assert_eq!(tools.len(), 24);
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
        for expected in [
            "audit_build",
            "diff_builds",
            "price_check_clipboard",
            "session_stats",
            "decode_pob2",
            "read_clipboard_item",
            "resolve_passive_tree",
            "parse_item",
            "read_client_log",
            "fetch_economy",
            "fetch_ggg_character",
            "farming_stats",
            "search_trade",
            "price_check_rare",
            "compare_meta_builds",
            "craft_advisor",
            "simulate_upgrade",
            "audit_waystone",
            "record_snapshot",
            "get_progress_history",
            "export_dashboard",
            "export_passive_tree_map",
            "validate_craft_plan",
            "campaign_bonuses",
        ] {
            assert!(
                names.contains(&expected),
                "missing tool '{}' in {:?}",
                expected,
                names
            );
        }

        let map_tool = server
            .tool_router
            .get("export_passive_tree_map")
            .expect("export_passive_tree_map registered");
        let meta = map_tool.meta.as_ref().expect("MCP App _meta set");
        assert_eq!(
            meta.0["ui"]["resourceUri"],
            serde_json::json!(dashboard::PASSIVE_TREE_APP_URI)
        );
    }
}
