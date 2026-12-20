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
}
