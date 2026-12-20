use crate::api::{fetch_poe2_economy, http_get_json_cached, url_encode_segment};
use crate::pob::decode_pob2;
use serde::Serialize;
use serde_json::Value;

const META_CACHE_TTL_SECS: u64 = 900;

#[derive(Debug, Serialize)]
pub struct MetaComparisonReport {
    pub league: String,
    pub ascendancy: Option<String>,
    pub main_skill: Option<String>,
    pub poe_ninja_url: String,
    pub available_leagues: Vec<MetaLeagueSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub league_currency_benchmarks: Vec<BenchmarkPrice>,
    pub build_context: Option<BuildMetaContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BenchmarkPrice {
    pub name: String,
    pub value: f64,
}

#[derive(Debug, Serialize)]
pub struct MetaLeagueSummary {
    pub league_name: String,
    pub url_slug: String,
    pub total_characters: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct BuildMetaContext {
    pub level: String,
    pub class_name: String,
    pub ascendancy: String,
    pub main_skill: Option<String>,
    pub equipped_uniques: Vec<String>,
    pub stats_snapshot: std::collections::BTreeMap<String, String>,
}

pub fn compare_meta_builds(
    league: &str,
    ascendancy: Option<&str>,
    skill: Option<&str>,
    pob_input: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<MetaComparisonReport, String> {
    let build_ctx = if pob_input.is_some() || (ascendancy.is_none() && skill.is_none()) {
        decode_pob2(pob_input, builds_dir_env).ok().map(|b| {
            let main_skill = b
                .skills
                .iter()
                .filter(|sg| sg.enabled && !sg.gems.is_empty())
                .max_by_key(|sg| sg.gems.len())
                .and_then(|sg| sg.gems.first().map(|g| g.name.clone()));

            let equipped_uniques = b
                .equipped_items
                .iter()
                .filter(|it| {
                    it.lines
                        .iter()
                        .any(|l| l.to_lowercase().contains("rarity: unique"))
                })
                .filter_map(|it| it.lines.iter().find(|l| !l.starts_with("Rarity:")).cloned())
                .collect();

            BuildMetaContext {
                level: b.level,
                class_name: b.class_name,
                ascendancy: b.ascendancy,
                main_skill,
                equipped_uniques,
                stats_snapshot: b.stats,
            }
        })
    } else {
        None
    };

    let resolved_asc = ascendancy
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            build_ctx
                .as_ref()
                .map(|c| c.ascendancy.clone())
                .filter(|s| !s.is_empty() && s != "None")
        });

    let resolved_skill = skill
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| build_ctx.as_ref().and_then(|c| c.main_skill.clone()));

    let (available_leagues, note) = match fetch_build_index_state() {
        Ok(leagues) => (leagues, None),
        Err(err) => (
            Vec::new(),
            Some(format!(
                "Could not fetch live poe.ninja build index ({}); constructed direct filter URL.",
                err
            )),
        ),
    };

    let league_slug = resolve_league_slug(league, &available_leagues);
    let poe_ninja_url = build_poe_ninja_url(
        &league_slug,
        resolved_asc.as_deref(),
        resolved_skill.as_deref(),
    );

    let league_currency_benchmarks = fetch_poe2_economy(league, "Currency", None)
        .map(|d| extract_top_benchmarks(&d, 8))
        .unwrap_or_default();

    Ok(MetaComparisonReport {
        league: league.to_string(),
        ascendancy: resolved_asc,
        main_skill: resolved_skill,
        poe_ninja_url,
        available_leagues,
        league_currency_benchmarks,
        build_context: build_ctx,
        note,
    })
}

fn extract_top_benchmarks(data: &Value, limit: usize) -> Vec<BenchmarkPrice> {
    let items: std::collections::HashMap<String, String> = data
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|it| {
                    let id = it.get("id").and_then(Value::as_str)?;
                    let name = it.get("name").and_then(Value::as_str)?;
                    Some((id.to_string(), name.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();

    let mut out: Vec<BenchmarkPrice> = data
        .get("lines")
        .and_then(Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .filter_map(|l| {
                    let id = l.get("id").and_then(Value::as_str).unwrap_or("");
                    let name = items.get(id).cloned().or_else(|| {
                        l.get("currencyTypeName")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })?;
                    let val = l
                        .get("primaryValue")
                        .or_else(|| l.get("chaosEquivalent"))
                        .and_then(Value::as_f64)?;
                    Some(BenchmarkPrice { name, value: val })
                })
                .collect()
        })
        .unwrap_or_default();

    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out.truncate(limit);
    out
}

fn fetch_build_index_state() -> Result<Vec<MetaLeagueSummary>, String> {
    let url = "https://poe.ninja/poe2/api/data/build-index-state";
    let data = http_get_json_cached(url, None, META_CACHE_TTL_SECS)?;
    Ok(parse_build_index_leagues(&data))
}

pub(crate) fn parse_build_index_leagues(data: &Value) -> Vec<MetaLeagueSummary> {
    let Some(builds) = data.get("leagueBuilds").and_then(Value::as_array) else {
        return Vec::new();
    };
    builds
        .iter()
        .filter_map(|entry| {
            let league_name = entry.get("leagueName").and_then(Value::as_str)?.to_string();
            let url_slug = entry
                .get("leagueUrl")
                .and_then(Value::as_str)
                .unwrap_or(&league_name)
                .to_string();
            let total_characters = entry
                .get("statistics")
                .and_then(|s| s.get("totalCharacters"))
                .and_then(Value::as_u64)
                .or_else(|| entry.get("total").and_then(Value::as_u64));
            Some(MetaLeagueSummary {
                league_name,
                url_slug,
                total_characters,
            })
        })
        .collect()
}

pub(crate) fn resolve_league_slug(league: &str, available: &[MetaLeagueSummary]) -> String {
    let low = league.trim().to_lowercase();
    if let Some(found) = available
        .iter()
        .find(|l| l.league_name.to_lowercase() == low || l.url_slug.to_lowercase() == low)
    {
        return found.url_slug.clone();
    }
    if let Some(first) = available.first()
        && (low.is_empty() || low == "standard")
    {
        return first.url_slug.clone();
    }
    low.replace(' ', "-")
}

pub(crate) fn build_poe_ninja_url(
    league_slug: &str,
    ascendancy: Option<&str>,
    skill: Option<&str>,
) -> String {
    let mut url = format!(
        "https://poe.ninja/poe2/builds/{}",
        url_encode_segment(league_slug)
    );
    let mut params = Vec::new();
    if let Some(asc) = ascendancy.filter(|s| !s.trim().is_empty()) {
        params.push(format!("class={}", url_encode_segment(asc.trim())));
    }
    if let Some(sk) = skill.filter(|s| !s.trim().is_empty()) {
        params.push(format!("skills={}", url_encode_segment(sk.trim())));
    }
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_build_index_and_construct_ninja_url() {
        let data = serde_json::json!({
            "leagueBuilds": [
                { "leagueName": "Dawn of the Hunt", "leagueUrl": "dawn", "total": 42000 },
                { "leagueName": "Standard", "leagueUrl": "standard", "total": 5000 }
            ]
        });
        let leagues = parse_build_index_leagues(&data);
        assert_eq!(leagues.len(), 2);
        let slug = resolve_league_slug("Dawn of the Hunt", &leagues);
        assert_eq!(slug, "dawn");

        let url = build_poe_ninja_url(&slug, Some("Deadeye"), Some("Lightning Arrow"));
        assert_eq!(
            url,
            "https://poe.ninja/poe2/builds/dawn?class=Deadeye&skills=Lightning%20Arrow"
        );
    }
}
