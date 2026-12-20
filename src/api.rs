use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const HTTP_TIMEOUT_SECS: u64 = 12;
const MAX_HTTP_BODY_BYTES: u64 = 10 * 1024 * 1024;
const ECONOMY_CACHE_TTL_SECS: u64 = 300;
const LEAGUE_CACHE_TTL_SECS: u64 = 1800;
const MAX_CACHE_ENTRIES: usize = 64;

struct CacheEntry {
    body: String,
    expires_at: Instant,
}

pub(crate) fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_SECS)))
            .user_agent(concat!(
                "poe2-mcp/",
                env!("CARGO_PKG_VERSION"),
                " (local-assistant)"
            ))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

fn response_cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn http_get_text(url: &str, bearer: Option<&str>) -> Result<String, String> {
    let delays_ms = [0u64, 300, 800];
    let mut last_err = String::new();

    for (attempt, &delay) in delays_ms.iter().enumerate() {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }

        let mut req = http_agent().get(url);
        if let Some(tok) = bearer {
            req = req.header("Authorization", &format!("Bearer {}", tok));
        }
        match req.call() {
            Ok(mut resp) => {
                let mut body = String::new();
                resp.body_mut()
                    .as_reader()
                    .take(MAX_HTTP_BODY_BYTES + 1)
                    .read_to_string(&mut body)
                    .map_err(|e| format!("Failed reading response body from '{}': {}", url, e))?;

                if body.len() as u64 > MAX_HTTP_BODY_BYTES {
                    return Err(format!(
                        "Response body from '{}' exceeded {} bytes limit",
                        url, MAX_HTTP_BODY_BYTES
                    ));
                }
                return Ok(body);
            }
            Err(e) => {
                let err_str = e.to_string();
                let is_client_error = err_str.contains("status code 4");
                last_err = format!("HTTP GET '{}' failed: {}", url, err_str);
                if is_client_error || attempt + 1 == delays_ms.len() {
                    break;
                }
                tracing::debug!(url = %url, attempt = attempt + 1, "retrying transient HTTP error");
            }
        }
    }

    Err(last_err)
}

pub fn http_get_text_cached(
    url: &str,
    bearer: Option<&str>,
    ttl_secs: u64,
) -> Result<String, String> {
    let can_cache = bearer.is_none() && ttl_secs > 0;
    if can_cache
        && let Ok(guard) = response_cache().lock()
        && let Some(entry) = guard.get(url)
        && Instant::now() < entry.expires_at
    {
        return Ok(entry.body.clone());
    }

    let body = http_get_text(url, bearer)?;

    if can_cache && let Ok(mut guard) = response_cache().lock() {
        let now = Instant::now();
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.retain(|_, v| now < v.expires_at);
            if guard.len() >= MAX_CACHE_ENTRIES {
                guard.clear();
            }
        }
        guard.insert(
            url.to_string(),
            CacheEntry {
                body: body.clone(),
                expires_at: now + Duration::from_secs(ttl_secs),
            },
        );
    }

    Ok(body)
}

pub fn http_get_json(url: &str, bearer: Option<&str>) -> Result<Value, String> {
    let text = http_get_text(url, bearer)?;
    serde_json::from_str(&text).map_err(|e| format!("Invalid JSON from '{}': {}", url, e))
}

pub fn http_get_json_cached(
    url: &str,
    bearer: Option<&str>,
    ttl_secs: u64,
) -> Result<Value, String> {
    let text = http_get_text_cached(url, bearer, ttl_secs)?;
    serde_json::from_str(&text).map_err(|e| format!("Invalid JSON from '{}': {}", url, e))
}

pub fn fetch_ggg_character(character_name: &str) -> Result<Value, String> {
    let token = std::env::var("POE_OAUTH_TOKEN").map_err(|_| {
        "POE_OAUTH_TOKEN env var is not set. Authorize with GGG OAuth 2.1 (scope: account:characters) or use decode_pob2.".to_string()
    })?;
    let url = format!(
        "https://api.pathofexile.com/character/poe2/{}",
        url_encode_segment(character_name)
    );
    http_get_json(&url, Some(&token))
}

pub fn resolve_active_league(explicit: Option<&str>) -> String {
    if let Some(l) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return l.to_string();
    }
    if let Ok(env_l) = std::env::var("POE2_LEAGUE")
        && !env_l.trim().is_empty()
    {
        return env_l.trim().to_string();
    }
    detect_live_challenge_league().unwrap_or_else(|| "Standard".to_string())
}

pub fn detect_live_challenge_league() -> Option<String> {
    let url = "https://poe.ninja/poe2/api/data/build-index-state";
    let data = http_get_json_cached(url, None, LEAGUE_CACHE_TTL_SECS).ok()?;
    pick_primary_challenge_league(&data)
}

pub(crate) fn pick_primary_challenge_league(data: &Value) -> Option<String> {
    let builds = data.get("leagueBuilds")?.as_array()?;
    let mut fallback: Option<String> = None;

    for entry in builds {
        let Some(name) = entry.get("leagueName").and_then(Value::as_str) else {
            continue;
        };
        let low = name.to_lowercase();
        if fallback.is_none() {
            fallback = Some(name.to_string());
        }
        let is_standard = low.contains("standard");
        let is_hc = low.contains("hardcore") || low.starts_with("hc ");
        let is_ssf = low.contains("ssf");
        if !is_standard && !is_hc && !is_ssf {
            return Some(name.to_string());
        }
    }
    fallback
}

pub fn fetch_poe2_economy(
    league: &str,
    category: &str,
    search: Option<&str>,
) -> Result<Value, String> {
    let url = format!(
        "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={}&type={}",
        url_encode_segment(league),
        url_encode_segment(category)
    );
    let data = http_get_json_cached(&url, None, ECONOMY_CACHE_TTL_SECS)?;
    Ok(filter_economy_response(data, league, category, search))
}

pub(crate) fn filter_economy_response(
    data: Value,
    league: &str,
    category: &str,
    search: Option<&str>,
) -> Value {
    let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) else {
        return data;
    };

    let q_low = q.to_lowercase();
    let item_names: HashMap<String, String> = data
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    let id = it.get("id").and_then(Value::as_str)?;
                    let name = it.get("name").and_then(Value::as_str)?;
                    Some((id.to_string(), name.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();

    if let Some(lines) = data.get("lines").and_then(Value::as_array) {
        let filtered: Vec<Value> = lines
            .iter()
            .filter_map(|item| {
                let id_str = item.get("id").and_then(Value::as_str);
                let looked_up_name = id_str.and_then(|id| item_names.get(id)).map(String::as_str);
                let candidate_fields = [
                    looked_up_name,
                    item.get("name").and_then(Value::as_str),
                    item.get("currencyTypeName").and_then(Value::as_str),
                    item.get("detailsId").and_then(Value::as_str),
                    id_str,
                ];
                let has_named_field = candidate_fields.iter().any(Option::is_some);
                let matched = if has_named_field {
                    candidate_fields
                        .iter()
                        .flatten()
                        .any(|s| s.to_lowercase().contains(&q_low))
                } else {
                    item.to_string().to_lowercase().contains(&q_low)
                };

                if !matched {
                    return None;
                }

                let mut entry = item.clone();
                if let (Some(name), Some(obj)) = (looked_up_name, entry.as_object_mut()) {
                    obj.entry("name".to_string())
                        .or_insert_with(|| Value::String(name.to_string()));
                }
                Some(entry)
            })
            .take(25)
            .collect();

        return serde_json::json!({
            "league": league,
            "category": category,
            "query": q,
            "matches": filtered
        });
    }

    data
}

pub(crate) fn url_encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encode_handles_spaces_and_symbols() {
        assert_eq!(
            url_encode_segment("Dawn of the Hunt"),
            "Dawn%20of%20the%20Hunt"
        );
        assert_eq!(url_encode_segment("a-b_c.d~1"), "a-b_c.d~1");
    }

    #[test]
    fn filter_economy_uses_items_lookup_and_avoids_noise() {
        let data = serde_json::json!({
            "items": [
                { "id": "divine", "name": "Divine Orb" },
                { "id": "exalted", "name": "Exalted Orb" }
            ],
            "lines": [
                { "id": "divine", "primaryValue": 120.5, "icon": "https://cdn/exalted-ref.png" },
                { "id": "exalted", "primaryValue": 1.0 }
            ]
        });

        let filtered = filter_economy_response(data, "Standard", "Currency", Some("Exalted"));
        let matches = filtered["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0]["id"], "exalted");
        assert_eq!(matches[0]["name"], "Exalted Orb");
    }

    #[test]
    fn pick_primary_challenge_league_skips_standard_hc_ssf() {
        let data = serde_json::json!({
            "leagueBuilds": [
                { "leagueName": "Standard" },
                { "leagueName": "HC Dawn of the Hunt" },
                { "leagueName": "SSF Dawn of the Hunt" },
                { "leagueName": "Dawn of the Hunt" }
            ]
        });
        assert_eq!(
            pick_primary_challenge_league(&data).as_deref(),
            Some("Dawn of the Hunt")
        );
    }
}
