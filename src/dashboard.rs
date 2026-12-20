use crate::audit::{BuildAuditReport, audit_build_summary};
use crate::history::{ProgressHistoryReport, default_db_path, get_progress_history};
use crate::pob::{PobBuildSummary, decode_pob2};
use crate::tree::{PassiveTreeMapData, build_passive_tree_map};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const PASSIVE_TREE_APP_URI: &str = "ui://poe2/passive-tree.html";
pub const PASSIVE_TREE_APP_HTML: &str = include_str!("../assets/passive_tree_app.html");

#[derive(Debug, Serialize)]
pub struct PassiveTreeMapExport {
    pub output_path: String,
    pub bytes_written: usize,
    pub map_data: PassiveTreeMapData,
}

#[allow(clippy::too_many_arguments)]
pub fn export_passive_tree_map(
    pob_input: Option<&str>,
    search: Option<&str>,
    max_hops: usize,
    max_routes: usize,
    output_path: Option<&str>,
    tree_path: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<PassiveTreeMapExport, String> {
    let build = decode_pob2(pob_input, builds_dir_env)?;
    let build_title = format!(
        "Lv {} {} ({})",
        build.level, build.class_name, build.ascendancy
    );
    let node_ids: Vec<u32> = build
        .passive_nodes
        .iter()
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();

    let map_data = build_passive_tree_map(
        &node_ids,
        &build_title,
        &build.class_name,
        &build.ascendancy,
        &build.level,
        search,
        max_hops,
        max_routes,
        tree_path,
    )?;

    let json = serde_json::to_string(&map_data)
        .map_err(|e| format!("Failed serializing tree map data: {}", e))?
        .replace("</script>", "<\\/script>");
    let injection = format!("<script>window.__POE2_INITIAL_DATA__ = {};</script>", json);
    let html = PASSIVE_TREE_APP_HTML.replace("<!--__POE2_DATA_SLOT__-->", &injection);

    let out_path = output_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_passive_tree_path);

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating dir '{}': {}", parent.display(), e))?;
    }
    std::fs::write(&out_path, &html)
        .map_err(|e| format!("Failed writing tree map '{}': {}", out_path.display(), e))?;

    Ok(PassiveTreeMapExport {
        output_path: out_path.display().to_string(),
        bytes_written: html.len(),
        map_data,
    })
}

fn default_passive_tree_path() -> PathBuf {
    let db = default_db_path();
    db.parent()
        .map(|p| p.join("passive-tree.html"))
        .unwrap_or_else(|| Path::new("poe2-passive-tree.html").to_path_buf())
}

#[derive(Debug, Serialize)]
pub struct DashboardExportReport {
    pub output_path: String,
    pub bytes_written: usize,
    pub build_title: String,
    pub findings_count: usize,
}

pub fn export_dashboard(
    pob_input: Option<&str>,
    output_path: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<DashboardExportReport, String> {
    let build = decode_pob2(pob_input, builds_dir_env)?;
    let build_title = format!(
        "Lv {} {} ({})",
        build.level, build.class_name, build.ascendancy
    );
    let full_audit = audit_build_summary(build.clone());
    let history = get_progress_history(15, None).ok();

    let html = render_dashboard_html(&build, &full_audit, history.as_ref());

    let out_path = output_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_dashboard_path);

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating dir '{}': {}", parent.display(), e))?;
    }

    std::fs::write(&out_path, &html)
        .map_err(|e| format!("Failed writing dashboard '{}': {}", out_path.display(), e))?;

    Ok(DashboardExportReport {
        output_path: out_path.display().to_string(),
        bytes_written: html.len(),
        build_title,
        findings_count: full_audit.findings.len(),
    })
}

fn default_dashboard_path() -> PathBuf {
    let db = default_db_path();
    db.parent()
        .map(|p| p.join("dashboard.html"))
        .unwrap_or_else(|| Path::new("poe2-dashboard.html").to_path_buf())
}

pub(crate) fn render_dashboard_html(
    build: &PobBuildSummary,
    audit: &BuildAuditReport,
    history: Option<&ProgressHistoryReport>,
) -> String {
    let stat = |k: &str| -> String {
        build
            .stats
            .get(k)
            .cloned()
            .unwrap_or_else(|| "—".to_string())
    };
    let stat_num = |k: &str| -> f64 {
        build
            .stats
            .get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };

    let dps = if stat_num("CombinedDPS") > 0.0 {
        format!("{:.0}", stat_num("CombinedDPS"))
    } else if stat_num("TotalDPS") > 0.0 {
        format!("{:.0}", stat_num("TotalDPS"))
    } else {
        "—".into()
    };

    let res_bar = |label: &str, key: &str, color: &str| -> String {
        let val = stat_num(key);
        let pct = ((val + 60.0) / 135.0 * 100.0).clamp(4.0, 100.0);
        let status = if val >= 75.0 {
            "capped"
        } else if val < 0.0 {
            "danger"
        } else {
            "warn"
        };
        format!(
            r#"<div class="res-row">
                <div class="res-head"><span>{label}</span><span class="res-val {status}">{val:.0}%</span></div>
                <div class="bar-bg"><div class="bar-fill" style="width:{pct:.1}%;background:{color};"></div></div>
            </div>"#,
            label = esc(label),
            val = val,
            status = status,
            pct = pct,
            color = color
        )
    };

    let mut findings_html = String::new();
    if audit.findings.is_empty() {
        findings_html.push_str(r#"<p class="muted">No critical or warning issues detected.</p>"#);
    } else {
        for f in &audit.findings {
            findings_html.push_str(&format!(
                r#"<div class="finding {sev}"><span class="badge {sev}">{sev}</span> <span class="cat">[{cat}]</span> {msg}</div>"#,
                sev = esc(f.severity),
                cat = esc(f.category),
                msg = esc(&f.message)
            ));
        }
    }

    let mut gear_html = String::new();
    for item in &build.equipped_items {
        let title = item
            .lines
            .iter()
            .find(|l| !l.starts_with("Rarity:"))
            .cloned()
            .unwrap_or_default();
        gear_html.push_str(&format!(
            r#"<tr><td class="slot">{slot}</td><td>{title}</td></tr>"#,
            slot = esc(&item.slot),
            title = esc(&title)
        ));
    }

    let mut skills_html = String::new();
    for sg in build
        .skills
        .iter()
        .filter(|s| s.enabled && !s.gems.is_empty())
    {
        let gems: Vec<String> = sg
            .gems
            .iter()
            .filter(|g| g.enabled)
            .map(|g| format!("{} (L{})", esc(&g.name), esc(&g.level)))
            .collect();
        skills_html.push_str(&format!(
            r#"<div class="skill-group">{}</div>"#,
            gems.join(" <span class=\"plus\">+</span> ")
        ));
    }

    let mut history_html = String::new();
    if let Some(h) = history
        && !h.build_snapshots.is_empty()
    {
        for row in h.build_snapshots.iter().take(10) {
            history_html.push_str(&format!(
                r#"<tr><td>{}</td><td>{}</td><td>{:.0}</td><td>{:.0}</td><td>{:.0}</td></tr>"#,
                esc(&row.recorded_at),
                row.level,
                row.life,
                row.total_dps,
                row.total_ehp
            ));
        }
    } else {
        history_html.push_str(
            r#"<tr><td colspan="5" class="muted">No snapshots recorded yet. Run `record_snapshot` to track progress.</td></tr>"#,
        );
    }

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>poe2-mcp — {class} ({asc}) Lv {level}</title>
<style>
  :root {{
    --bg: #0b0c10; --card: #13151c; --border: #2b251c;
    --gold: #d4a657; --gold-soft: #9e7b3d; --text: #e8e2d5; --muted: #8f8a80;
    --crit: #e05252; --warn: #e0a452; --ok: #52c47c;
  }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; padding: 28px; background: radial-gradient(circle at top, #181410, var(--bg) 60%); color: var(--text); font-family: system-ui, -apple-system, Segoe UI, sans-serif; }}
  .wrap {{ max-width: 1120px; margin: 0 auto; }}
  header {{ display: flex; justify-content: space-between; align-items: baseline; border-bottom: 1px solid var(--border); padding-bottom: 16px; margin-bottom: 24px; }}
  h1 {{ margin: 0; color: var(--gold); letter-spacing: 0.04em; font-size: 1.9rem; }}
  .sub {{ color: var(--muted); font-size: 0.95rem; }}
  .stage {{ border: 1px solid var(--gold-soft); color: var(--gold); padding: 4px 10px; border-radius: 999px; font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.08em; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 14px; margin-bottom: 24px; }}
  .stat-card {{ background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 14px 16px; }}
  .stat-label {{ color: var(--muted); font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.06em; }}
  .stat-val {{ color: var(--gold); font-size: 1.55rem; font-weight: 700; margin-top: 4px; }}
  .cols {{ display: grid; grid-template-columns: 1fr 1fr; gap: 20px; margin-bottom: 20px; }}
  @media (max-width: 820px) {{ .cols {{ grid-template-columns: 1fr; }} }}
  .panel {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 18px; margin-bottom: 20px; }}
  .panel h2 {{ margin: 0 0 14px; font-size: 1.05rem; color: var(--gold); text-transform: uppercase; letter-spacing: 0.06em; }}
  .res-row {{ margin-bottom: 12px; }}
  .res-head {{ display: flex; justify-content: space-between; font-size: 0.9rem; margin-bottom: 4px; }}
  .res-val.capped {{ color: var(--ok); }} .res-val.warn {{ color: var(--warn); }} .res-val.danger {{ color: var(--crit); }}
  .bar-bg {{ background: #1e2029; height: 8px; border-radius: 4px; overflow: hidden; }}
  .bar-fill {{ height: 100%; border-radius: 4px; }}
  .finding {{ padding: 8px 10px; border-left: 3px solid var(--border); background: #181a22; border-radius: 6px; margin-bottom: 8px; font-size: 0.9rem; }}
  .finding.critical {{ border-left-color: var(--crit); }} .finding.warning {{ border-left-color: var(--warn); }} .finding.tip {{ border-left-color: var(--gold-soft); }}
  .badge {{ font-size: 0.72rem; text-transform: uppercase; padding: 2px 6px; border-radius: 4px; font-weight: 700; margin-right: 6px; }}
  .badge.critical {{ background: rgba(224,82,82,.2); color: var(--crit); }}
  .badge.warning {{ background: rgba(224,164,82,.2); color: var(--warn); }}
  .badge.tip {{ background: rgba(212,166,87,.18); color: var(--gold); }}
  .cat {{ color: var(--muted); font-size: 0.82rem; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 0.9rem; }}
  th, td {{ text-align: left; padding: 8px 10px; border-bottom: 1px solid #20222c; }}
  th {{ color: var(--muted); font-weight: 600; font-size: 0.8rem; text-transform: uppercase; }}
  .slot {{ color: var(--gold-soft); width: 130px; font-weight: 600; }}
  .skill-group {{ padding: 8px 10px; background: #181a22; border-radius: 6px; margin-bottom: 8px; font-size: 0.9rem; }}
  .plus {{ color: var(--gold-soft); margin: 0 4px; }}
  .muted {{ color: var(--muted); }}
  footer {{ text-align: center; color: var(--muted); font-size: 0.8rem; margin-top: 24px; }}
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div>
      <h1>{class} — {asc} <span class="sub">Level {level}</span></h1>
      <div class="sub">Source: {source} · Passive Nodes: {nodes}</div>
    </div>
    <span class="stage">{stage}</span>
  </header>

  <section class="grid">
    <div class="stat-card"><div class="stat-label">Total DPS</div><div class="stat-val">{dps}</div></div>
    <div class="stat-card"><div class="stat-label">Total EHP</div><div class="stat-val">{ehp}</div></div>
    <div class="stat-card"><div class="stat-label">Life</div><div class="stat-val">{life}</div></div>
    <div class="stat-card"><div class="stat-label">Energy Shield</div><div class="stat-val">{es}</div></div>
    <div class="stat-card"><div class="stat-label">Evasion</div><div class="stat-val">{ev}</div></div>
    <div class="stat-card"><div class="stat-label">Armour</div><div class="stat-val">{ar}</div></div>
  </section>

  <div class="cols">
    <section class="panel">
      <h2>Resistances</h2>
      {fire_bar}
      {cold_bar}
      {light_bar}
      {chaos_bar}
    </section>
    <section class="panel">
      <h2>Build Audit ({findings_len})</h2>
      {findings}
    </section>
  </div>

  <div class="cols">
    <section class="panel">
      <h2>Equipped Gear</h2>
      <table><tbody>{gear}</tbody></table>
    </section>
    <section class="panel">
      <h2>Active Skill Groups</h2>
      {skills}
    </section>
  </div>

  <section class="panel">
    <h2>Progress History (SQLite)</h2>
    <table>
      <thead><tr><th>Recorded At</th><th>Level</th><th>Life</th><th>DPS</th><th>EHP</th></tr></thead>
      <tbody>{history}</tbody>
    </table>
  </section>

  <footer>Generated by poe2-mcp v{ver}</footer>
</div>
</body>
</html>"##,
        class = esc(&build.class_name),
        asc = esc(&build.ascendancy),
        level = esc(&build.level),
        source = esc(&build.source),
        nodes = build.passive_nodes_count,
        stage = esc(audit.stage),
        dps = esc(&dps),
        ehp = esc(&stat("TotalEHP")),
        life = esc(&stat("Life")),
        es = esc(&stat("EnergyShield")),
        ev = esc(&stat("Evasion")),
        ar = esc(&stat("Armour")),
        fire_bar = res_bar("Fire", "FireResist", "#d9534f"),
        cold_bar = res_bar("Cold", "ColdResist", "#5bc0de"),
        light_bar = res_bar("Lightning", "LightningResist", "#f0ad4e"),
        chaos_bar = res_bar("Chaos", "ChaosResist", "#9b59b6"),
        findings_len = audit.findings.len(),
        findings = findings_html,
        gear = gear_html,
        skills = skills_html,
        history = history_html,
        ver = env!("CARGO_PKG_VERSION"),
    )
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn render_dashboard_escapes_html_and_includes_stats() {
        let mut stats = BTreeMap::new();
        stats.insert("Life".into(), "2500".into());
        stats.insert("TotalDPS".into(), "125000".into());
        stats.insert("FireResist".into(), "75".into());
        let build = PobBuildSummary {
            source: "test".into(),
            class_name: "Ranger".into(),
            ascendancy: "Deadeye <Test>".into(),
            level: "88".into(),
            stats,
            skills: vec![],
            equipped_items: vec![],
            passive_nodes_count: 100,
            passive_nodes: vec![],
        };
        let audit = audit_build_summary(PobBuildSummary {
            source: build.source.clone(),
            class_name: build.class_name.clone(),
            ascendancy: build.ascendancy.clone(),
            level: build.level.clone(),
            stats: build.stats.clone(),
            skills: vec![],
            equipped_items: vec![],
            passive_nodes_count: 100,
            passive_nodes: vec![],
        });

        let html = render_dashboard_html(&build, &audit, None);
        assert!(html.contains("Deadeye &lt;Test&gt;"));
        assert!(html.contains("125000"));
        assert!(html.contains("2500"));
    }
}
