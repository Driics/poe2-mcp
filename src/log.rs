use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct ClientLogSummary {
    pub log_path: String,
    pub current_zone: Option<String>,
    pub recent_level_ups: Vec<String>,
    pub recent_deaths: Vec<String>,
    pub recent_whispers: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct SessionStatsReport {
    pub log_path: String,
    pub session_start: Option<String>,
    pub current_zone: Option<String>,
    pub total_zone_transitions: usize,
    pub unique_zones_visited: Vec<String>,
    pub total_deaths: usize,
    pub deaths_by_zone: BTreeMap<String, usize>,
    pub level_ups: Vec<String>,
    pub recent_whispers: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct FarmingStatsReport {
    pub log_path: String,
    pub session_start: Option<String>,
    pub session_duration_mins: f64,
    pub current_zone: Option<String>,
    pub combat_zones_entered: usize,
    pub combat_zones_per_hour: f64,
    pub avg_combat_zone_secs: f64,
    pub hideout_time_pct: f64,
    pub total_deaths: usize,
    pub levels_gained: usize,
    pub trade_whispers_count: usize,
    pub recent_runs: Vec<ZoneRun>,
}

#[derive(Debug, Serialize)]
pub struct ZoneRun {
    pub zone: String,
    pub entered_at: String,
    pub duration_secs: u64,
    pub deaths: usize,
}

pub fn read_client_log(
    explicit_path: Option<&str>,
    tail_kb: usize,
) -> Result<ClientLogSummary, String> {
    let path = resolve_client_log(explicit_path)?;
    let text = read_log_tail(&path, tail_kb, 16, 4096)?;
    Ok(summarize_client_log(&path.display().to_string(), &text))
}

pub fn session_stats(
    explicit_path: Option<&str>,
    tail_kb: usize,
) -> Result<SessionStatsReport, String> {
    let path = resolve_client_log(explicit_path)?;
    let text = read_log_tail(&path, tail_kb, 64, 8192)?;
    Ok(compute_session_stats(&path.display().to_string(), &text))
}

pub fn farming_stats(
    explicit_path: Option<&str>,
    tail_kb: usize,
) -> Result<FarmingStatsReport, String> {
    let path = resolve_client_log(explicit_path)?;
    let text = read_log_tail(&path, tail_kb, 64, 8192)?;
    Ok(compute_farming_stats(&path.display().to_string(), &text))
}

pub(crate) fn read_log_tail(
    path: &Path,
    tail_kb: usize,
    min_kb: usize,
    max_kb: usize,
) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open '{}': {}", path.display(), e))?;
    let len = file
        .metadata()
        .map_err(|e| format!("Failed to stat '{}': {}", path.display(), e))?
        .len();

    let read_bytes = (tail_kb.clamp(min_kb, max_kb) as u64) * 1024;
    let sought = len > read_bytes;
    if sought {
        file.seek(SeekFrom::End(-(read_bytes as i64)))
            .map_err(|e| format!("Failed to seek '{}': {}", path.display(), e))?;
    }

    let mut raw = Vec::new();
    file.read_to_end(&mut raw)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;

    // Drop potentially split UTF-8 sequence / partial first line when seeking mid-file
    let slice = if sought {
        match raw.iter().position(|&b| b == b'\n') {
            Some(pos) => &raw[pos + 1..],
            None => &raw[..],
        }
    } else {
        &raw[..]
    };

    Ok(String::from_utf8_lossy(slice).into_owned())
}

pub(crate) fn summarize_client_log(log_path: &str, text: &str) -> ClientLogSummary {
    let mut current_zone = None;
    let mut level_ups = Vec::new();
    let mut deaths = Vec::new();
    let mut whispers = Vec::new();

    for line in text.lines() {
        let msg = extract_log_message(line);
        if let Some(zone) = extract_entered_zone(msg) {
            current_zone = Some(zone);
        } else if is_level_up(msg) {
            level_ups.push(msg.to_string());
        } else if is_death_message(msg) {
            deaths.push(msg.to_string());
        } else if is_incoming_whisper(msg) {
            whispers.push(msg.to_string());
        }
    }

    let keep_last = |v: Vec<String>, n: usize| -> Vec<String> {
        let skip = v.len().saturating_sub(n);
        v.into_iter().skip(skip).collect()
    };

    ClientLogSummary {
        log_path: log_path.to_string(),
        current_zone,
        recent_level_ups: keep_last(level_ups, 5),
        recent_deaths: keep_last(deaths, 5),
        recent_whispers: keep_last(whispers, 8),
    }
}

pub(crate) fn compute_session_stats(log_path: &str, text: &str) -> SessionStatsReport {
    let lines: Vec<&str> = text.lines().collect();
    let start_idx = lines
        .iter()
        .rposition(|l| l.contains("***** LOG FILE OPENING *****"))
        .unwrap_or(0);
    let session_lines = &lines[start_idx..];

    let session_start = session_lines.first().and_then(|l| extract_timestamp(l));

    let mut current_zone: Option<String> = None;
    let mut total_zone_transitions = 0usize;
    let mut unique_zones: Vec<String> = Vec::new();
    let mut deaths_by_zone: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_deaths = 0usize;
    let mut level_ups = Vec::new();
    let mut whispers = Vec::new();

    for &line in session_lines {
        let msg = extract_log_message(line);
        if let Some(zone) = extract_entered_zone(msg) {
            total_zone_transitions += 1;
            if !unique_zones.contains(&zone) {
                unique_zones.push(zone.clone());
            }
            current_zone = Some(zone);
        } else if is_level_up(msg) {
            level_ups.push(msg.to_string());
        } else if is_death_message(msg) {
            total_deaths += 1;
            let z = current_zone.clone().unwrap_or_else(|| "Unknown".into());
            *deaths_by_zone.entry(z).or_insert(0) += 1;
        } else if is_incoming_whisper(msg) {
            whispers.push(msg.to_string());
        }
    }

    let skip = whispers.len().saturating_sub(10);
    let recent_whispers = whispers.into_iter().skip(skip).collect();

    SessionStatsReport {
        log_path: log_path.to_string(),
        session_start,
        current_zone,
        total_zone_transitions,
        unique_zones_visited: unique_zones,
        total_deaths,
        deaths_by_zone,
        level_ups,
        recent_whispers,
    }
}

fn extract_timestamp(line: &str) -> Option<String> {
    let mut parts = line.split_whitespace();
    let date = parts.next()?;
    let time = parts.next()?;
    if date.len() == 10 && date.contains('/') && time.contains(':') {
        Some(format!("{} {}", date, time))
    } else {
        None
    }
}

fn parse_timestamp_secs(ts: &str) -> Option<i64> {
    let mut parts = ts.split_whitespace();
    let date = parts.next()?;
    let time = parts.next()?;
    let mut d = date.split('/');
    let y: i64 = d.next()?.parse().ok()?;
    let m: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    let mut t = time.split(':');
    let hh: i64 = t.next()?.parse().ok()?;
    let mm: i64 = t.next()?.parse().ok()?;
    let ss: i64 = t.next()?.parse().ok()?;

    // Howard Hinnant's civil-from-days formula
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss)
}

fn is_town_or_hideout(zone: &str) -> bool {
    let low = zone.to_lowercase();
    [
        "hideout",
        "убежищ",
        "encampment",
        "лагерь",
        "caravan",
        "караван",
        "refuge",
        "приют",
        "kingsmarch",
    ]
    .iter()
    .any(|k| low.contains(k))
}

pub(crate) fn compute_farming_stats(log_path: &str, text: &str) -> FarmingStatsReport {
    let lines: Vec<&str> = text.lines().collect();
    let start_idx = lines
        .iter()
        .rposition(|l| l.contains("***** LOG FILE OPENING *****"))
        .unwrap_or(0);
    let session_lines = &lines[start_idx..];

    let session_start = session_lines.first().and_then(|l| extract_timestamp(l));
    let mut first_ts: Option<i64> = None;
    let mut last_ts: Option<i64> = None;

    struct ActiveRun {
        zone: String,
        entered_at: String,
        start_secs: i64,
        deaths: usize,
        is_town: bool,
    }

    let mut active: Option<ActiveRun> = None;
    let mut completed_runs: Vec<(ZoneRun, bool)> = Vec::new();
    let mut total_deaths = 0usize;
    let mut levels_gained = 0usize;
    let mut trade_whispers_count = 0usize;
    let mut current_zone: Option<String> = None;

    for &line in session_lines {
        let ts_str = extract_timestamp(line);
        let ts_secs = ts_str.as_deref().and_then(parse_timestamp_secs);
        if let Some(s) = ts_secs {
            if first_ts.is_none() {
                first_ts = Some(s);
            }
            last_ts = Some(s);
        }

        let msg = extract_log_message(line);
        if let Some(zone) = extract_entered_zone(msg) {
            if let (Some(prev), Some(now_s)) = (active.take(), ts_secs) {
                let dur = (now_s - prev.start_secs).max(0) as u64;
                completed_runs.push((
                    ZoneRun {
                        zone: prev.zone,
                        entered_at: prev.entered_at,
                        duration_secs: dur,
                        deaths: prev.deaths,
                    },
                    prev.is_town,
                ));
            }
            let is_town = is_town_or_hideout(&zone);
            current_zone = Some(zone.clone());
            if let (Some(ts_s), Some(t_str)) = (ts_secs, ts_str) {
                active = Some(ActiveRun {
                    zone,
                    entered_at: t_str,
                    start_secs: ts_s,
                    deaths: 0,
                    is_town,
                });
            }
        } else if is_death_message(msg) {
            total_deaths += 1;
            if let Some(ref mut run) = active {
                run.deaths += 1;
            }
        } else if is_level_up(msg) {
            levels_gained += 1;
        } else if is_incoming_whisper(msg) {
            trade_whispers_count += 1;
        }
    }

    if let (Some(prev), Some(end_s)) = (active.take(), last_ts) {
        let dur = (end_s - prev.start_secs).max(0) as u64;
        completed_runs.push((
            ZoneRun {
                zone: prev.zone,
                entered_at: prev.entered_at,
                duration_secs: dur,
                deaths: prev.deaths,
            },
            prev.is_town,
        ));
    }

    let session_secs = match (first_ts, last_ts) {
        (Some(a), Some(b)) if b > a => (b - a) as f64,
        _ => 0.0,
    };
    let session_duration_mins = ((session_secs / 60.0) * 10.0).round() / 10.0;

    let mut combat_count = 0usize;
    let mut combat_secs = 0u64;
    let mut town_secs = 0u64;
    let mut combat_runs: Vec<ZoneRun> = Vec::new();

    for (run, is_town) in completed_runs {
        if is_town {
            town_secs += run.duration_secs;
        } else {
            combat_count += 1;
            combat_secs += run.duration_secs;
            combat_runs.push(run);
        }
    }

    let total_tracked = (combat_secs + town_secs) as f64;
    let hideout_time_pct = if total_tracked > 0.0 {
        (((town_secs as f64) / total_tracked) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let avg_combat_zone_secs = if combat_count > 0 {
        (((combat_secs as f64) / (combat_count as f64)) * 10.0).round() / 10.0
    } else {
        0.0
    };
    let combat_zones_per_hour = if session_secs >= 60.0 {
        (((combat_count as f64) / (session_secs / 3600.0)) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let skip = combat_runs.len().saturating_sub(15);
    let recent_runs = combat_runs.into_iter().skip(skip).collect();

    FarmingStatsReport {
        log_path: log_path.to_string(),
        session_start,
        session_duration_mins,
        current_zone,
        combat_zones_entered: combat_count,
        combat_zones_per_hour,
        avg_combat_zone_secs,
        hideout_time_pct,
        total_deaths,
        levels_gained,
        trade_whispers_count,
        recent_runs,
    }
}

fn is_chat_message(msg: &str) -> bool {
    let first = msg.chars().next();
    matches!(first, Some('#' | '$' | '%' | '&' | '@')) || msg.contains(": ")
}

fn is_level_up(msg: &str) -> bool {
    if is_chat_message(msg) {
        return false;
    }
    msg.contains("is now level ")
        || msg.contains("достигает уровня ")
        || (msg.contains("достигает ") && msg.contains(" уровня"))
        || msg.contains("теперь имеет уровень ")
        || msg.contains("получает уровень ")
}

fn is_death_message(msg: &str) -> bool {
    if is_chat_message(msg) {
        return false;
    }
    msg.contains("has been slain.") || msg.contains("погиб")
}

fn is_incoming_whisper(msg: &str) -> bool {
    msg.starts_with("@From ") || msg.starts_with("@От ")
}

fn extract_entered_zone(msg: &str) -> Option<String> {
    if let Some(idx) = msg.find("[SCENE] Set Source [") {
        let rest = &msg[idx + "[SCENE] Set Source [".len()..];
        if let Some(end) = rest.find(']') {
            let zone = rest[..end].trim();
            if !zone.is_empty()
                && zone != "(null)"
                && !zone.eq_ignore_ascii_case("login")
                && !zone.eq_ignore_ascii_case("characterselect")
            {
                return Some(zone.to_string());
            }
        }
        return None;
    }

    if is_chat_message(msg) {
        return None;
    }
    for prefix in [
        "You have entered ",
        "Вы вошли в область ",
        "Вы вошли в ",
        "Вы перешли в область ",
        "Вы перешли в ",
    ] {
        if let Some(idx) = msg.find(prefix) {
            let zone = msg[idx + prefix.len()..].trim().trim_end_matches('.');
            if !zone.is_empty() {
                return Some(zone.to_string());
            }
        }
    }
    None
}

fn extract_log_message(line: &str) -> &str {
    let body = if let Some(pos) = line.find("] ") {
        line[pos + 2..].trim()
    } else {
        line.trim()
    };
    body.strip_prefix(": ").unwrap_or(body)
}

pub(crate) fn resolve_client_log(explicit: Option<&str>) -> Result<PathBuf, String> {
    if let Some(p) = explicit.filter(|s| !s.trim().is_empty()) {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Ok(pb);
        }
        return Err(format!("Configured Client.txt not found at '{}'", p));
    }

    if let Ok(env_p) = std::env::var("POE2_CLIENT_LOG") {
        let pb = PathBuf::from(&env_p);
        if pb.exists() {
            return Ok(pb);
        }
    }

    let mut defaults: Vec<PathBuf> = vec![
        PathBuf::from(
            r"C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        ),
        PathBuf::from(r"D:\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt"),
        PathBuf::from(r"E:\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt"),
        PathBuf::from(
            r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile 2\logs\Client.txt",
        ),
        PathBuf::from(r"D:\Games\Path of Exile 2\logs\Client.txt"),
        PathBuf::from(r"E:\Games\Path of Exile 2\logs\Client.txt"),
    ];

    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        defaults
            .push(h.join(".local/share/Steam/steamapps/common/Path of Exile 2/logs/Client.txt"));
        defaults.push(h.join(".steam/steam/steamapps/common/Path of Exile 2/logs/Client.txt"));
        defaults.push(h.join(
            "Library/Application Support/Steam/steamapps/common/Path of Exile 2/logs/Client.txt",
        ));
    }

    for pb in defaults {
        if pb.exists() {
            return Ok(pb);
        }
    }

    Err(
        "Could not auto-locate PoE 2 Client.txt. Set POE2_CLIENT_LOG env var or pass `log_path`."
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_stats_slices_latest_session_and_ignores_chat_deaths() {
        let log_text = "\
2026/05/01 10:00:00 100 [INFO Client 1] : You have entered Old Zone.
2026/05/01 10:05:00 101 [INFO Client 1] : Hero has been slain.
2026/05/01 12:00:00 200 [INFO Client 2] ***** LOG FILE OPENING *****
2026/05/01 12:01:00 201 [INFO Client 2] : Вы вошли в область Заброшенный лагерь.
2026/05/01 12:02:00 202 [INFO Client 2] #GlobalGuy: я вчера погиб на боссе
2026/05/01 12:03:00 203 [INFO Client 2] : Персонаж погиб.
2026/05/01 12:04:00 204 [INFO Client 2] : Персонаж достигает уровня 45.
2026/05/01 12:05:00 205 [INFO Client 2] @From Buyer: Hi, WTB item
";
        let stats = compute_session_stats("Client.txt", log_text);
        assert_eq!(stats.session_start.as_deref(), Some("2026/05/01 12:00:00"));
        assert_eq!(stats.current_zone.as_deref(), Some("Заброшенный лагерь"));
        assert_eq!(stats.total_zone_transitions, 1);
        assert_eq!(stats.total_deaths, 1);
        assert_eq!(stats.deaths_by_zone.get("Заброшенный лагерь"), Some(&1));
        assert_eq!(stats.level_ups.len(), 1);
        assert_eq!(stats.recent_whispers.len(), 1);
    }

    #[test]
    fn read_log_tail_handles_cyrillic_seek_cleanly() {
        let path = std::env::temp_dir().join("poe2_mcp_test_client.txt");
        let line =
            "2026/05/01 12:01:00 201 [INFO Client 2] : Вы вошли в область Заброшенный лагерь.\n";
        // Write > 16 KB so seek triggers
        let content = line.repeat(300);
        std::fs::write(&path, &content).unwrap();

        let tail = read_log_tail(&path, 16, 16, 64).unwrap();
        let _ = std::fs::remove_file(&path);

        assert!(!tail.is_empty());
        assert!(tail.lines().all(|l| l.starts_with("2026/05/01")));
    }

    #[test]
    fn farming_stats_computes_runs_and_hideout_ratio() {
        let log_text = "\
2026/05/01 12:00:00 100 [INFO Client 2] ***** LOG FILE OPENING *****
2026/05/01 12:00:00 101 [INFO Client 2] : You have entered Limestone Hideout.
2026/05/01 12:02:00 102 [INFO Client 2] : You have entered Blooming Field.
2026/05/01 12:07:00 103 [INFO Client 2] : Hero has been slain.
2026/05/01 12:08:00 104 [INFO Client 2] : You have entered Limestone Hideout.
2026/05/01 12:10:00 105 [INFO Client 2] : You have entered Sandspit.
2026/05/01 12:16:00 106 [INFO Client 2] : Hero is now level 85.
";
        let stats = compute_farming_stats("Client.txt", log_text);
        assert_eq!(stats.combat_zones_entered, 2);
        assert_eq!(stats.total_deaths, 1);
        assert_eq!(stats.levels_gained, 1);
        assert_eq!(stats.avg_combat_zone_secs, 360.0);
        assert_eq!(stats.hideout_time_pct, 25.0);
        assert_eq!(stats.recent_runs.len(), 2);
        assert_eq!(stats.recent_runs[0].deaths, 1);
    }

    #[test]
    fn poe2_live_scene_and_ru_level_up_format_parsed() {
        let log_text = "\
2026/12/20 16:17:23 22568406 775ae813 [INFO Client 23272] [SCENE] Set Source [(null)]
2026/12/20 16:17:23 22568421 775ae813 [INFO Client 23272] [SCENE] Set Source [Топи химеридов]
2026/12/20 16:18:13 22618750 3ef23181 [INFO Client 23272] : StealthDik (Лазутчик) достигает 34 уровня
";
        let stats = compute_farming_stats("Client.txt", log_text);
        assert_eq!(stats.current_zone.as_deref(), Some("Топи химеридов"));
        assert_eq!(stats.combat_zones_entered, 1);
        assert_eq!(stats.levels_gained, 1);
    }
}
