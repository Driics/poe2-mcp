use crate::api::{http_agent, url_encode_segment};
use crate::clipboard::read_clipboard_text;
use crate::item::{ParsedItem, parse_poe2_item};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_TRADE_BODY_BYTES: u64 = 4 * 1024 * 1024;
const MIN_REQUEST_GAP_MS: u64 = 1200;
const STATS_CACHE_TTL_SECS: u64 = 3600;

#[derive(Debug, Clone)]
pub struct CustomModFilter {
    pub text: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Debug, Clone)]
pub(crate) struct TradeStatEntry {
    pub id: String,
    pub text_lower: String,
    pub priority: u8,
}

struct CachedStatsCatalog {
    entries: Vec<TradeStatEntry>,
    expires_at: Instant,
}

#[derive(Debug, Clone, Default)]
pub struct TradeSearchQuery {
    pub league: String,
    pub category: Option<String>,
    pub item_type: Option<String>,
    pub min_dps: Option<f64>,
    pub min_pdps: Option<f64>,
    pub min_edps: Option<f64>,
    pub min_armour: Option<u32>,
    pub min_evasion: Option<u32>,
    pub min_es: Option<u32>,
    pub min_spirit: Option<u32>,
    pub min_life: Option<i32>,
    pub min_mana: Option<i32>,
    pub min_item_rarity: Option<i32>,
    pub min_total_ele_res: Option<i32>,
    pub min_chaos_res: Option<i32>,
    pub min_movement_speed: Option<i32>,
    pub custom_mods: Vec<CustomModFilter>,
    pub max_req_level: Option<u32>,
    pub max_price_exalted: Option<f64>,
    pub max_price_divine: Option<f64>,
    pub online_only: bool,
    pub limit: usize,
}

#[derive(Debug, Serialize)]
pub struct TradeSearchReport {
    pub league: String,
    pub query_id: String,
    pub trade_url: String,
    pub total_matches: u64,
    pub listings: Vec<TradeListing>,
}

#[derive(Debug, Serialize)]
pub struct TradeListing {
    pub name: String,
    pub base_type: String,
    pub price: String,
    pub seller: String,
    pub indexed: String,
    pub ilvl: Option<u64>,
    pub mods: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RarePriceCheckReport {
    pub parsed: ParsedItem,
    pub search_filters_used: Value,
    pub trade_result: TradeSearchReport,
}

fn rate_gate() -> &'static Mutex<Instant> {
    static NEXT_ALLOWED: OnceLock<Mutex<Instant>> = OnceLock::new();
    NEXT_ALLOWED.get_or_init(|| Mutex::new(Instant::now()))
}

fn wait_for_rate_slot() {
    if let Ok(mut next) = rate_gate().lock() {
        let now = Instant::now();
        if *next > now {
            let sleep_dur = *next - now;
            drop(next);
            std::thread::sleep(sleep_dur);
            if let Ok(mut next2) = rate_gate().lock() {
                *next2 = Instant::now() + Duration::from_millis(MIN_REQUEST_GAP_MS);
            }
        } else {
            *next = now + Duration::from_millis(MIN_REQUEST_GAP_MS);
        }
    }
}

fn apply_retry_after(secs: u64) {
    if let Ok(mut next) = rate_gate().lock() {
        *next = Instant::now() + Duration::from_secs(secs.clamp(1, 60));
    }
}

pub fn search_trade(query: &TradeSearchQuery) -> Result<TradeSearchReport, String> {
    let catalog = if !query.custom_mods.is_empty() {
        get_trade_stats_catalog().ok()
    } else {
        None
    };
    let payload = build_trade_payload_with_stats(query, catalog.as_deref());
    let league_enc = url_encode_segment(&query.league);
    let search_url = format!(
        "https://www.pathofexile.com/api/trade2/search/poe2/{}",
        league_enc
    );

    let search_json = trade_post_json(&search_url, &payload)?;
    let query_id = search_json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "Trade2 search response missing 'id'".to_string())?
        .to_string();
    let total_matches = search_json
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let trade_url = format!(
        "https://www.pathofexile.com/trade2/search/poe2/{}/{}",
        league_enc, query_id
    );

    let limit = query.limit.clamp(1, 10);
    let ids: Vec<&str> = search_json
        .get("result")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).take(limit).collect())
        .unwrap_or_default();

    if ids.is_empty() {
        return Ok(TradeSearchReport {
            league: query.league.clone(),
            query_id,
            trade_url,
            total_matches,
            listings: Vec::new(),
        });
    }

    let fetch_url = format!(
        "https://www.pathofexile.com/api/trade2/fetch/{}?query={}",
        ids.join(","),
        url_encode_segment(&query_id)
    );
    let fetch_json = trade_get_json(&fetch_url)?;
    let listings = parse_trade_listings(&fetch_json);

    Ok(TradeSearchReport {
        league: query.league.clone(),
        query_id,
        trade_url,
        total_matches,
        listings,
    })
}

pub fn price_check_rare(
    league: &str,
    explicit_text: Option<&str>,
    limit: usize,
) -> Result<RarePriceCheckReport, String> {
    let raw = match explicit_text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => t.to_string(),
        None => read_clipboard_text()?,
    };
    if raw.trim().is_empty() {
        return Err("No item text provided and clipboard is empty.".into());
    }

    let parsed = parse_poe2_item(&raw);
    let query = build_rare_query_from_item(league, &parsed, limit);
    let filters_used = build_trade_payload(&query);
    let trade_result = search_trade(&query)?;

    Ok(RarePriceCheckReport {
        parsed,
        search_filters_used: filters_used,
        trade_result,
    })
}

pub(crate) fn build_rare_query_from_item(
    league: &str,
    parsed: &ParsedItem,
    limit: usize,
) -> TradeSearchQuery {
    let category = parsed
        .item_class
        .as_deref()
        .and_then(normalize_trade_category);

    let relax_f64 = |v: f64| -> Option<f64> {
        if v >= 20.0 {
            Some(((v * 0.85) * 10.0).floor() / 10.0)
        } else {
            None
        }
    };
    let relax_u32 = |v: u32| -> Option<u32> {
        if v >= 50 {
            Some(((v as f64) * 0.85).floor() as u32)
        } else {
            None
        }
    };
    let relax_i32 = |v: i32, min_thresh: i32| -> Option<i32> {
        if v >= min_thresh {
            Some(((v as f64) * 0.85).floor() as i32)
        } else {
            None
        }
    };

    let mut q = TradeSearchQuery {
        league: league.to_string(),
        category,
        online_only: true,
        limit: limit.clamp(1, 10),
        ..Default::default()
    };

    if let Some(ref w) = parsed.weapon_dps {
        q.min_dps = relax_f64(w.total_dps);
        if w.phys_dps > w.ele_dps * 1.5 {
            q.min_pdps = relax_f64(w.phys_dps);
        } else if w.ele_dps > w.phys_dps * 1.5 {
            q.min_edps = relax_f64(w.ele_dps);
        }
    }

    if let Some(ref d) = parsed.defenses {
        q.min_armour = d.armour.and_then(relax_u32);
        q.min_evasion = d.evasion.and_then(relax_u32);
        q.min_es = d.energy_shield.and_then(relax_u32);
        q.min_spirit = d.spirit.filter(|&s| s >= 20);
    }

    if let Some(ref m) = parsed.mod_summary {
        q.min_life = relax_i32(m.life, 40);
        q.min_mana = relax_i32(m.mana, 80);
        q.min_item_rarity = relax_i32(m.item_rarity, 25);
        if q.min_spirit.is_none() && m.spirit >= 25 {
            q.min_spirit = Some(m.spirit as u32);
        }
        q.min_total_ele_res = relax_i32(m.total_ele_res, 40);
        q.min_chaos_res = relax_i32(m.chaos_res, 15);
        if m.movement_speed >= 15 {
            q.min_movement_speed = Some(m.movement_speed);
        }
    }

    // Automatically attach high-value "+X to Level of all ... Skills" mods as custom_mods
    for mod_line in &parsed.mods {
        let low = mod_line.to_lowercase();
        if low.contains("to level of all") && low.contains("skill") {
            let val = mod_line
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<f64>()
                .ok();
            q.custom_mods.push(CustomModFilter {
                text: mod_line.clone(),
                min: val,
                max: None,
            });
        }
    }

    q
}

pub(crate) fn build_trade_payload(q: &TradeSearchQuery) -> Value {
    build_trade_payload_with_stats(q, None)
}

pub(crate) fn build_trade_payload_with_stats(
    q: &TradeSearchQuery,
    catalog: Option<&[TradeStatEntry]>,
) -> Value {
    let mut query_obj = serde_json::Map::new();
    query_obj.insert(
        "status".into(),
        json!({ "option": if q.online_only { "online" } else { "any" } }),
    );

    if let Some(ref item_type) = q.item_type
        && !item_type.trim().is_empty()
    {
        query_obj.insert("type".into(), json!(item_type.trim()));
    }

    let mut filters = serde_json::Map::new();

    if let Some(ref cat) = q.category
        && let Some(norm) = normalize_trade_category(cat)
    {
        filters.insert(
            "type_filters".into(),
            json!({ "filters": { "category": { "option": norm } } }),
        );
    }

    let mut equip = serde_json::Map::new();
    if let Some(v) = q.min_dps {
        equip.insert("dps".into(), json!({ "min": v }));
    }
    if let Some(v) = q.min_pdps {
        equip.insert("pdps".into(), json!({ "min": v }));
    }
    if let Some(v) = q.min_edps {
        equip.insert("edps".into(), json!({ "min": v }));
    }
    if let Some(v) = q.min_armour {
        equip.insert("ar".into(), json!({ "min": v }));
    }
    if let Some(v) = q.min_evasion {
        equip.insert("ev".into(), json!({ "min": v }));
    }
    if let Some(v) = q.min_es {
        equip.insert("es".into(), json!({ "min": v }));
    }
    if let Some(v) = q.min_spirit {
        equip.insert("spirit".into(), json!({ "min": v }));
    }
    if !equip.is_empty() {
        filters.insert("equipment_filters".into(), json!({ "filters": equip }));
    }

    if let Some(max_lvl) = q.max_req_level {
        filters.insert(
            "req_filters".into(),
            json!({ "filters": { "lvl": { "max": max_lvl } } }),
        );
    }

    if let Some(max_div) = q.max_price_divine {
        filters.insert(
            "trade_filters".into(),
            json!({ "filters": { "price": { "option": "divine", "max": max_div } } }),
        );
    } else if let Some(max_ex) = q.max_price_exalted {
        filters.insert(
            "trade_filters".into(),
            json!({ "filters": { "price": { "option": "exalted", "max": max_ex } } }),
        );
    }

    if !filters.is_empty() {
        query_obj.insert("filters".into(), Value::Object(filters));
    }

    let mut stat_filters = Vec::new();
    if let Some(life) = q.min_life {
        stat_filters.push(json!({
            "id": "explicit.stat_3299347043",
            "value": { "min": life }
        }));
    }
    if let Some(mana) = q.min_mana {
        stat_filters.push(json!({
            "id": "explicit.stat_1050105434",
            "value": { "min": mana }
        }));
    }
    if let Some(rarity) = q.min_item_rarity {
        stat_filters.push(json!({
            "id": "explicit.stat_3917489142",
            "value": { "min": rarity }
        }));
    }
    if let Some(ms) = q.min_movement_speed {
        stat_filters.push(json!({
            "id": "explicit.stat_2250533757",
            "value": { "min": ms }
        }));
    }
    if let Some(chaos) = q.min_chaos_res {
        stat_filters.push(json!({
            "id": "explicit.stat_2923486259",
            "value": { "min": chaos }
        }));
    }
    if let Some(ele_res) = q.min_total_ele_res {
        stat_filters.push(json!({
            "id": "pseudo.pseudo_total_elemental_resistance",
            "value": { "min": ele_res }
        }));
    }

    for cm in &q.custom_mods {
        let resolved_id = if cm.text.contains('.') && cm.text.contains("stat_") {
            Some(cm.text.trim().to_string())
        } else {
            catalog.and_then(|cat| resolve_stat_id(&cm.text, cat))
        };
        if let Some(stat_id) = resolved_id {
            let mut val_obj = serde_json::Map::new();
            if let Some(mn) = cm.min {
                val_obj.insert("min".into(), json!(mn));
            }
            if let Some(mx) = cm.max {
                val_obj.insert("max".into(), json!(mx));
            }
            stat_filters.push(json!({
                "id": stat_id,
                "value": Value::Object(val_obj)
            }));
        }
    }

    if !stat_filters.is_empty() {
        query_obj.insert(
            "stats".into(),
            json!([{ "type": "and", "filters": stat_filters }]),
        );
    }

    json!({
        "query": Value::Object(query_obj),
        "sort": { "price": "asc" }
    })
}

pub(crate) fn normalize_trade_category(raw: &str) -> Option<String> {
    let low = raw.trim().to_lowercase();
    if low.contains('.') {
        return Some(low);
    }
    let mapped = match low.as_str() {
        "bow" | "bows" | "луки" => "weapon.bow",
        "crossbow" | "crossbows" | "арбалеты" => "weapon.crossbow",
        "quarterstaff" | "quarterstaves" | "боевые посохи" => "weapon.warstaff",
        "staff" | "staves" | "посохи" => "weapon.staff",
        "wand" | "wands" | "жезлы" => "weapon.wand",
        "sceptre" | "sceptres" | "скипетры" => "weapon.sceptre",
        "quiver" | "quivers" | "колчаны" => "armour.quiver",
        "shield" | "shields" | "щиты" => "armour.shield",
        "focus" | "foci" | "фокусы" => "armour.focus",
        "helmet" | "helmets" | "шлемы" => "armour.helmet",
        "body" | "body armour" | "body armours" | "body_armour" | "нательные доспехи" => {
            "armour.chest"
        }
        "gloves" | "перчатки" => "armour.gloves",
        "boots" | "сапоги" => "armour.boots",
        "amulet" | "amulets" | "амулеты" => "accessory.amulet",
        "ring" | "rings" | "кольца" => "accessory.ring",
        "belt" | "belts" | "пояса" => "accessory.belt",
        _ => return None,
    };
    Some(mapped.to_string())
}

fn stats_catalog_cache() -> &'static Mutex<Option<CachedStatsCatalog>> {
    static CACHE: OnceLock<Mutex<Option<CachedStatsCatalog>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn get_trade_stats_catalog() -> Result<Vec<TradeStatEntry>, String> {
    if let Ok(guard) = stats_catalog_cache().lock()
        && let Some(ref cached) = *guard
        && Instant::now() < cached.expires_at
    {
        return Ok(cached.entries.clone());
    }

    let url = "https://www.pathofexile.com/api/trade2/data/stats";
    let data = trade_get_json(url)?;
    let entries = parse_trade_stats_catalog(&data);

    if let Ok(mut guard) = stats_catalog_cache().lock() {
        *guard = Some(CachedStatsCatalog {
            entries: entries.clone(),
            expires_at: Instant::now() + Duration::from_secs(STATS_CACHE_TTL_SECS),
        });
    }
    Ok(entries)
}

pub(crate) fn parse_trade_stats_catalog(data: &Value) -> Vec<TradeStatEntry> {
    let mut out = Vec::new();
    let Some(groups) = data.get("result").and_then(Value::as_array) else {
        return out;
    };
    for group in groups {
        let group_id = group
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let priority = match group_id.as_str() {
            "explicit" => 0,
            "pseudo" => 1,
            "implicit" => 2,
            "rune" | "enchant" => 3,
            _ => 5,
        };
        if let Some(entries) = group.get("entries").and_then(Value::as_array) {
            for e in entries {
                if let (Some(id), Some(text)) = (
                    e.get("id").and_then(Value::as_str),
                    e.get("text").and_then(Value::as_str),
                ) {
                    out.push(TradeStatEntry {
                        id: id.to_string(),
                        text_lower: text.to_lowercase(),
                        priority,
                    });
                }
            }
        }
    }
    out
}

pub(crate) fn normalize_mod_for_stat_lookup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_num = false;
    for ch in text.trim().chars() {
        if ch.is_ascii_digit() || ch == '.' {
            if !in_num {
                out.push('#');
                in_num = true;
            }
        } else {
            in_num = false;
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

pub(crate) fn resolve_stat_id(query: &str, catalog: &[TradeStatEntry]) -> Option<String> {
    let norm = normalize_mod_for_stat_lookup(query);
    let q_low = query.trim().to_lowercase();

    // 1. Exact normalized match (highest priority group wins)
    let mut exact: Vec<&TradeStatEntry> = catalog
        .iter()
        .filter(|e| e.text_lower == norm || e.text_lower == q_low)
        .collect();
    if !exact.is_empty() {
        exact.sort_by_key(|e| e.priority);
        return Some(exact[0].id.clone());
    }

    // 2. Substring match on normalized or raw query
    let mut partial: Vec<&TradeStatEntry> = catalog
        .iter()
        .filter(|e| e.text_lower.contains(&norm) || e.text_lower.contains(&q_low))
        .collect();
    if !partial.is_empty() {
        partial.sort_by_key(|e| (e.priority, e.text_lower.len()));
        return Some(partial[0].id.clone());
    }

    None
}

fn trade_post_json(url: &str, payload: &Value) -> Result<Value, String> {
    wait_for_rate_slot();
    let mut req = http_agent()
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json");
    if let Ok(sess) = std::env::var("POE_SESSION_ID")
        && !sess.trim().is_empty()
    {
        req = req.header("Cookie", &format!("POESESSID={}", sess.trim()));
    }

    let mut resp = req.send_json(payload).map_err(|e| {
        apply_retry_after(5);
        format!(
            "Trade2 POST '{}' failed: {} (if blocked by GGG/Cloudflare, set POE_SESSION_ID env var)",
            url, e
        )
    })?;

    if let Some(ra) = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
    {
        apply_retry_after(ra);
    }

    read_bounded_json(resp.body_mut(), url)
}

fn trade_get_json(url: &str) -> Result<Value, String> {
    wait_for_rate_slot();
    let mut req = http_agent().get(url).header("Accept", "application/json");
    if let Ok(sess) = std::env::var("POE_SESSION_ID")
        && !sess.trim().is_empty()
    {
        req = req.header("Cookie", &format!("POESESSID={}", sess.trim()));
    }

    let mut resp = req.call().map_err(|e| {
        apply_retry_after(5);
        format!("Trade2 GET '{}' failed: {}", url, e)
    })?;

    read_bounded_json(resp.body_mut(), url)
}

fn read_bounded_json(body: &mut ureq::Body, url: &str) -> Result<Value, String> {
    let mut text = String::new();
    body.as_reader()
        .take(MAX_TRADE_BODY_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("Failed reading Trade2 response from '{}': {}", url, e))?;
    if text.len() as u64 > MAX_TRADE_BODY_BYTES {
        return Err(format!(
            "Trade2 response from '{}' exceeded size limit",
            url
        ));
    }
    serde_json::from_str(&text).map_err(|e| format!("Invalid JSON from Trade2 '{}': {}", url, e))
}

pub(crate) fn parse_trade_listings(fetch_json: &Value) -> Vec<TradeListing> {
    let Some(arr) = fetch_json.get("result").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|entry| {
            let listing = entry.get("listing")?;
            let item = entry.get("item")?;
            let price_obj = listing.get("price");
            let price = match (
                price_obj.and_then(|p| p.get("amount")),
                price_obj
                    .and_then(|p| p.get("currency"))
                    .and_then(Value::as_str),
            ) {
                (Some(amt), Some(cur)) => format!("{} {}", amt, cur),
                _ => "unpriced".into(),
            };
            let seller = listing
                .get("account")
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let indexed = listing
                .get("indexed")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let base_type = item
                .get("typeLine")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let ilvl = item.get("ilvl").and_then(Value::as_u64);
            let mut mods = Vec::new();
            for key in ["implicitMods", "explicitMods", "runeMods"] {
                if let Some(m_arr) = item.get(key).and_then(Value::as_array) {
                    for m in m_arr.iter().filter_map(Value::as_str) {
                        mods.push(m.to_string());
                    }
                }
            }
            Some(TradeListing {
                name,
                base_type,
                price,
                seller,
                indexed,
                ilvl,
                mods,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_trade_payload_populates_filters_and_stats() {
        let q = TradeSearchQuery {
            league: "Standard".into(),
            category: Some("Boots".into()),
            min_evasion: Some(250),
            min_life: Some(70),
            min_total_ele_res: Some(60),
            min_movement_speed: Some(25),
            max_price_exalted: Some(20.0),
            online_only: true,
            limit: 5,
            ..Default::default()
        };
        let payload = build_trade_payload(&q);
        assert_eq!(payload["query"]["status"]["option"], "online");
        assert_eq!(
            payload["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "armour.boots"
        );
        assert_eq!(
            payload["query"]["filters"]["equipment_filters"]["filters"]["ev"]["min"],
            250
        );
        assert_eq!(
            payload["query"]["filters"]["trade_filters"]["filters"]["price"]["option"],
            "exalted"
        );
        assert_eq!(
            payload["query"]["stats"][0]["filters"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn parse_trade_listings_extracts_price_and_mods() {
        let sample = json!({
            "result": [{
                "listing": {
                    "indexed": "2026-05-01T12:00:00Z",
                    "account": { "name": "ExileTrader" },
                    "price": { "amount": 15, "currency": "exalted" }
                },
                "item": {
                    "name": "Storm Stride",
                    "typeLine": "Expert Lizardscale Boots",
                    "ilvl": 80,
                    "explicitMods": ["+85 to maximum Life", "25% increased Movement Speed"]
                }
            }]
        });
        let listings = parse_trade_listings(&sample);
        assert_eq!(listings.len(), 1);
        assert_eq!(listings[0].price, "15 exalted");
        assert_eq!(listings[0].seller, "ExileTrader");
        assert_eq!(listings[0].mods.len(), 2);
    }

    #[test]
    fn build_rare_query_relaxes_rolls_by_15_pct() {
        let raw = "\
Item Class: Boots
Rarity: Rare
Wind Stride
Expert Boots
--------
Evasion Rating: 200
--------
Item Level: 80
--------
+100 to maximum Life
+40% to Fire Resistance
+40% to Cold Resistance
25% increased Movement Speed
";
        let item = parse_poe2_item(raw);
        let q = build_rare_query_from_item("Standard", &item, 8);
        assert_eq!(q.category.as_deref(), Some("armour.boots"));
        assert_eq!(q.min_evasion, Some(170));
        assert_eq!(q.min_life, Some(85));
        assert_eq!(q.min_total_ele_res, Some(68));
        assert_eq!(q.min_movement_speed, Some(25));
    }

    #[test]
    fn resolve_stat_id_matches_arbitrary_poe2_mod_from_catalog() {
        let catalog_json = json!({
            "result": [
                {
                    "id": "monster",
                    "entries": [
                        { "id": "monster.stat_1", "text": "+# to Level of all Minion Skills" }
                    ]
                },
                {
                    "id": "explicit",
                    "entries": [
                        { "id": "explicit.stat_999", "text": "+# to Level of all Minion Skills" },
                        { "id": "explicit.stat_888", "text": "#% increased Effect of Socketed Items" }
                    ]
                }
            ]
        });
        let catalog = parse_trade_stats_catalog(&catalog_json);
        let id = resolve_stat_id("+3 to Level of all Minion Skills", &catalog);
        // Must prefer explicit over monster
        assert_eq!(id.as_deref(), Some("explicit.stat_999"));

        let partial = resolve_stat_id("Effect of Socketed Items", &catalog);
        assert_eq!(partial.as_deref(), Some("explicit.stat_888"));
    }

    #[test]
    fn build_trade_payload_includes_max_req_level() {
        let q = TradeSearchQuery {
            league: "Standard".into(),
            category: Some("Bow".into()),
            max_req_level: Some(38),
            max_price_exalted: Some(5.0),
            online_only: true,
            limit: 5,
            ..Default::default()
        };
        let payload = build_trade_payload(&q);
        assert_eq!(
            payload["query"]["filters"]["req_filters"]["filters"]["lvl"]["max"],
            json!(38)
        );
    }
}
