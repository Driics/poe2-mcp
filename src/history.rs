use crate::log::farming_stats;
use crate::pob::{PobBuildSummary, decode_pob2};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct SnapshotRecordReport {
    pub db_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_snapshot: Option<BuildSnapshotRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_delta_vs_previous: Option<BuildTrend>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub farming_snapshot: Option<FarmingSnapshotRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct BuildSnapshotRow {
    pub id: i64,
    pub recorded_at: String,
    pub class_name: String,
    pub ascendancy: String,
    pub level: i64,
    pub life: f64,
    pub energy_shield: f64,
    pub total_dps: f64,
    pub total_ehp: f64,
    pub fire_res: f64,
    pub cold_res: f64,
    pub lightning_res: f64,
    pub chaos_res: f64,
    pub source: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct FarmingSnapshotRow {
    pub id: i64,
    pub recorded_at: String,
    pub session_start: Option<String>,
    pub duration_mins: f64,
    pub combat_zones: i64,
    pub zones_per_hour: f64,
    pub avg_zone_secs: f64,
    pub hideout_pct: f64,
    pub deaths: i64,
    pub levels_gained: i64,
    pub whispers: i64,
}

#[derive(Debug, Serialize)]
pub struct BuildTrend {
    pub level_delta: i64,
    pub life_delta: f64,
    pub es_delta: f64,
    pub dps_delta: f64,
    pub dps_delta_pct: Option<f64>,
    pub ehp_delta: f64,
}

#[derive(Debug, Serialize)]
pub struct FarmingTotals {
    pub sessions_recorded: usize,
    pub total_combat_zones: i64,
    pub avg_zones_per_hour: f64,
    pub total_deaths: i64,
    pub total_levels_gained: i64,
}

#[derive(Debug, Serialize)]
pub struct ProgressHistoryReport {
    pub db_path: String,
    pub build_snapshots: Vec<BuildSnapshotRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_trend: Option<BuildTrend>,
    pub farming_sessions: Vec<FarmingSnapshotRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub farming_totals: Option<FarmingTotals>,
}

pub(crate) fn default_db_path() -> PathBuf {
    if let Ok(p) = std::env::var("POE2_HISTORY_DB")
        && !p.trim().is_empty()
    {
        return PathBuf::from(p);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("poe2-mcp").join("history.db");
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        #[cfg(target_os = "macos")]
        {
            return h
                .join("Library")
                .join("Application Support")
                .join("poe2-mcp")
                .join("history.db");
        }
        #[cfg(not(target_os = "macos"))]
        {
            return h
                .join(".local")
                .join("share")
                .join("poe2-mcp")
                .join("history.db");
        }
    }
    PathBuf::from("poe2-mcp-history.db")
}

fn open_db(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating history dir '{}': {}", parent.display(), e))?;
    }
    let conn = Connection::open(path)
        .map_err(|e| format!("Failed opening SQLite DB '{}': {}", path.display(), e))?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS build_snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            class_name TEXT NOT NULL,
            ascendancy TEXT NOT NULL,
            level INTEGER NOT NULL,
            life REAL NOT NULL,
            energy_shield REAL NOT NULL,
            total_dps REAL NOT NULL,
            total_ehp REAL NOT NULL,
            fire_res REAL NOT NULL,
            cold_res REAL NOT NULL,
            lightning_res REAL NOT NULL,
            chaos_res REAL NOT NULL,
            source TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS farming_sessions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
            session_start TEXT,
            duration_mins REAL NOT NULL,
            combat_zones INTEGER NOT NULL,
            zones_per_hour REAL NOT NULL,
            avg_zone_secs REAL NOT NULL,
            hideout_pct REAL NOT NULL,
            deaths INTEGER NOT NULL,
            levels_gained INTEGER NOT NULL,
            whispers INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| format!("Failed initializing SQLite schema: {}", e))?;

    Ok(conn)
}

pub fn record_snapshot(
    pob_input: Option<&str>,
    include_farming: bool,
    log_path: Option<&str>,
    builds_dir_env: Option<&str>,
    db_path_override: Option<&Path>,
) -> Result<SnapshotRecordReport, String> {
    let db_path = db_path_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_db_path);
    let conn = open_db(&db_path)?;
    let mut warnings = Vec::new();

    let (build_snapshot, build_delta_vs_previous) = match decode_pob2(pob_input, builds_dir_env) {
        Ok(build) => {
            let prev = fetch_build_snapshots(&conn, 1)?.into_iter().next();
            let saved = insert_build_snapshot(&conn, &build)?;
            let delta = prev.as_ref().map(|p| compute_trend(p, &saved));
            (Some(saved), delta)
        }
        Err(e) => {
            warnings.push(format!("Skipped build snapshot: {}", e));
            (None, None)
        }
    };

    let farming_snapshot = if include_farming {
        match farming_stats(log_path, 2048) {
            Ok(stats) => Some(insert_farming_snapshot(&conn, &stats)?),
            Err(e) => {
                warnings.push(format!("Skipped farming snapshot: {}", e));
                None
            }
        }
    } else {
        None
    };

    if build_snapshot.is_none() && farming_snapshot.is_none() {
        return Err(format!("Nothing was recorded: {}", warnings.join(" | ")));
    }

    Ok(SnapshotRecordReport {
        db_path: db_path.display().to_string(),
        build_snapshot,
        build_delta_vs_previous,
        farming_snapshot,
        warnings,
    })
}

pub fn get_progress_history(
    limit: usize,
    db_path_override: Option<&Path>,
) -> Result<ProgressHistoryReport, String> {
    let db_path = db_path_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_db_path);
    let conn = open_db(&db_path)?;
    let cap = limit.clamp(1, 100);

    let build_snapshots = fetch_build_snapshots(&conn, cap)?;
    let build_trend = if build_snapshots.len() >= 2 {
        let newest = &build_snapshots[0];
        let oldest = &build_snapshots[build_snapshots.len() - 1];
        Some(compute_trend(oldest, newest))
    } else {
        None
    };

    let farming_sessions = fetch_farming_snapshots(&conn, cap)?;
    let farming_totals = if !farming_sessions.is_empty() {
        let count = farming_sessions.len();
        let total_zones: i64 = farming_sessions.iter().map(|s| s.combat_zones).sum();
        let total_deaths: i64 = farming_sessions.iter().map(|s| s.deaths).sum();
        let total_levels: i64 = farming_sessions.iter().map(|s| s.levels_gained).sum();
        let avg_zph = farming_sessions
            .iter()
            .map(|s| s.zones_per_hour)
            .sum::<f64>()
            / (count as f64);
        Some(FarmingTotals {
            sessions_recorded: count,
            total_combat_zones: total_zones,
            avg_zones_per_hour: round1(avg_zph),
            total_deaths,
            total_levels_gained: total_levels,
        })
    } else {
        None
    };

    Ok(ProgressHistoryReport {
        db_path: db_path.display().to_string(),
        build_snapshots,
        build_trend,
        farming_sessions,
        farming_totals,
    })
}

pub(crate) fn insert_build_snapshot(
    conn: &Connection,
    build: &PobBuildSummary,
) -> Result<BuildSnapshotRow, String> {
    let level: i64 = build.level.parse().unwrap_or(1);
    let stat = |k: &str| -> f64 {
        build
            .stats
            .get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let life = stat("Life");
    let es = stat("EnergyShield");
    let total_dps = if stat("CombinedDPS") > 0.0 {
        stat("CombinedDPS")
    } else {
        stat("TotalDPS")
    };
    let total_ehp = stat("TotalEHP");
    let fire_res = stat("FireResist");
    let cold_res = stat("ColdResist");
    let lightning_res = stat("LightningResist");
    let chaos_res = stat("ChaosResist");

    conn.execute(
        "INSERT INTO build_snapshots (class_name, ascendancy, level, life, energy_shield, total_dps, total_ehp, fire_res, cold_res, lightning_res, chaos_res, source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            build.class_name,
            build.ascendancy,
            level,
            life,
            es,
            total_dps,
            total_ehp,
            fire_res,
            cold_res,
            lightning_res,
            chaos_res,
            build.source
        ],
    )
    .map_err(|e| format!("Failed inserting build snapshot: {}", e))?;

    let id = conn.last_insert_rowid();
    let recorded_at: String = conn
        .query_row(
            "SELECT recorded_at FROM build_snapshots WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap_or_default();

    Ok(BuildSnapshotRow {
        id,
        recorded_at,
        class_name: build.class_name.clone(),
        ascendancy: build.ascendancy.clone(),
        level,
        life,
        energy_shield: es,
        total_dps,
        total_ehp,
        fire_res,
        cold_res,
        lightning_res,
        chaos_res,
        source: build.source.clone(),
    })
}

fn insert_farming_snapshot(
    conn: &Connection,
    stats: &crate::log::FarmingStatsReport,
) -> Result<FarmingSnapshotRow, String> {
    conn.execute(
        "INSERT INTO farming_sessions (session_start, duration_mins, combat_zones, zones_per_hour, avg_zone_secs, hideout_pct, deaths, levels_gained, whispers)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            stats.session_start,
            stats.session_duration_mins,
            stats.combat_zones_entered as i64,
            stats.combat_zones_per_hour,
            stats.avg_combat_zone_secs,
            stats.hideout_time_pct,
            stats.total_deaths as i64,
            stats.levels_gained as i64,
            stats.trade_whispers_count as i64
        ],
    )
    .map_err(|e| format!("Failed inserting farming snapshot: {}", e))?;

    let id = conn.last_insert_rowid();
    let recorded_at: String = conn
        .query_row(
            "SELECT recorded_at FROM farming_sessions WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap_or_default();

    Ok(FarmingSnapshotRow {
        id,
        recorded_at,
        session_start: stats.session_start.clone(),
        duration_mins: stats.session_duration_mins,
        combat_zones: stats.combat_zones_entered as i64,
        zones_per_hour: stats.combat_zones_per_hour,
        avg_zone_secs: stats.avg_combat_zone_secs,
        hideout_pct: stats.hideout_time_pct,
        deaths: stats.total_deaths as i64,
        levels_gained: stats.levels_gained as i64,
        whispers: stats.trade_whispers_count as i64,
    })
}

fn fetch_build_snapshots(conn: &Connection, limit: usize) -> Result<Vec<BuildSnapshotRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, recorded_at, class_name, ascendancy, level, life, energy_shield, total_dps, total_ehp, fire_res, cold_res, lightning_res, chaos_res, source
             FROM build_snapshots ORDER BY id DESC LIMIT ?1",
        )
        .map_err(|e| format!("Failed preparing build query: {}", e))?;

    let rows = stmt
        .query_map(params![limit as i64], |r| {
            Ok(BuildSnapshotRow {
                id: r.get(0)?,
                recorded_at: r.get(1)?,
                class_name: r.get(2)?,
                ascendancy: r.get(3)?,
                level: r.get(4)?,
                life: r.get(5)?,
                energy_shield: r.get(6)?,
                total_dps: r.get(7)?,
                total_ehp: r.get(8)?,
                fire_res: r.get(9)?,
                cold_res: r.get(10)?,
                lightning_res: r.get(11)?,
                chaos_res: r.get(12)?,
                source: r.get(13)?,
            })
        })
        .map_err(|e| format!("Failed reading build snapshots: {}", e))?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Row decode error: {}", e))
}

fn fetch_farming_snapshots(
    conn: &Connection,
    limit: usize,
) -> Result<Vec<FarmingSnapshotRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, recorded_at, session_start, duration_mins, combat_zones, zones_per_hour, avg_zone_secs, hideout_pct, deaths, levels_gained, whispers
             FROM farming_sessions ORDER BY id DESC LIMIT ?1",
        )
        .map_err(|e| format!("Failed preparing farming query: {}", e))?;

    let rows = stmt
        .query_map(params![limit as i64], |r| {
            Ok(FarmingSnapshotRow {
                id: r.get(0)?,
                recorded_at: r.get(1)?,
                session_start: r.get(2)?,
                duration_mins: r.get(3)?,
                combat_zones: r.get(4)?,
                zones_per_hour: r.get(5)?,
                avg_zone_secs: r.get(6)?,
                hideout_pct: r.get(7)?,
                deaths: r.get(8)?,
                levels_gained: r.get(9)?,
                whispers: r.get(10)?,
            })
        })
        .map_err(|e| format!("Failed reading farming snapshots: {}", e))?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Row decode error: {}", e))
}

fn compute_trend(earlier: &BuildSnapshotRow, later: &BuildSnapshotRow) -> BuildTrend {
    let dps_delta = round1(later.total_dps - earlier.total_dps);
    let dps_delta_pct = if earlier.total_dps > 0.0 {
        Some(round1((dps_delta / earlier.total_dps) * 100.0))
    } else {
        None
    };
    BuildTrend {
        level_delta: later.level - earlier.level,
        life_delta: round1(later.life - earlier.life),
        es_delta: round1(later.energy_shield - earlier.energy_shield),
        dps_delta,
        dps_delta_pct,
        ehp_delta: round1(later.total_ehp - earlier.total_ehp),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn sqlite_history_records_and_computes_trend() {
        let db = std::env::temp_dir().join("poe2_mcp_test_history.db");
        let _ = std::fs::remove_file(&db);

        let conn = open_db(&db).unwrap();
        let mut s1 = BTreeMap::new();
        s1.insert("Life".into(), "1800".into());
        s1.insert("TotalDPS".into(), "50000".into());
        s1.insert("TotalEHP".into(), "12000".into());
        let b1 = PobBuildSummary {
            source: "v1".into(),
            class_name: "Ranger".into(),
            ascendancy: "Deadeye".into(),
            level: "75".into(),
            stats: s1,
            skills: vec![],
            equipped_items: vec![],
            passive_nodes_count: 80,
            passive_nodes: vec![],
        };
        insert_build_snapshot(&conn, &b1).unwrap();

        let mut s2 = BTreeMap::new();
        s2.insert("Life".into(), "2200".into());
        s2.insert("TotalDPS".into(), "100000".into());
        s2.insert("TotalEHP".into(), "18000".into());
        let b2 = PobBuildSummary {
            source: "v2".into(),
            class_name: "Ranger".into(),
            ascendancy: "Deadeye".into(),
            level: "85".into(),
            stats: s2,
            skills: vec![],
            equipped_items: vec![],
            passive_nodes_count: 95,
            passive_nodes: vec![],
        };
        insert_build_snapshot(&conn, &b2).unwrap();
        drop(conn);

        let report = get_progress_history(10, Some(&db)).unwrap();
        let _ = std::fs::remove_file(&db);

        assert_eq!(report.build_snapshots.len(), 2);
        let trend = report.build_trend.unwrap();
        assert_eq!(trend.level_delta, 10);
        assert_eq!(trend.life_delta, 400.0);
        assert_eq!(trend.dps_delta, 50000.0);
        assert_eq!(trend.dps_delta_pct, Some(100.0));
    }
}
