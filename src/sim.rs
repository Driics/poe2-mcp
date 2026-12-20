use crate::clipboard::{
    compute_mod_deltas, compute_upgrade_warnings, guess_slot_from_item, read_clipboard_text,
};
use crate::item::{ParsedItem, parse_poe2_item};
use crate::pob::{PobBuildSummary, decode_pob2};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct UpgradeSimulationReport {
    pub build_source: String,
    pub compared_slot: String,
    pub verdict: &'static str, // "clear_upgrade" | "sidegrade" | "downgrade"
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub detected_archetypes: Vec<String>,
    pub candidate_item: String,
    pub equipped_item: String,
    pub dps_projection: Option<StatProjection>,
    pub life_projection: Option<StatProjection>,
    pub es_projection: Option<StatProjection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_projection: Option<StatProjection>,
    pub ehp_projection: Option<StatProjection>,
    pub resistances_projection: ResistProjection,
    pub movement_speed_delta: i32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct StatProjection {
    pub before: f64,
    pub projected_after: f64,
    pub delta: f64,
    pub delta_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct ResistProjection {
    pub fire: Option<(f64, f64)>,
    pub cold: Option<(f64, f64)>,
    pub lightning: Option<(f64, f64)>,
    pub chaos: Option<(f64, f64)>,
}

pub fn simulate_upgrade(
    item_text: Option<&str>,
    pob_input: Option<&str>,
    explicit_slot: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<UpgradeSimulationReport, String> {
    let raw = match item_text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => t.to_string(),
        None => read_clipboard_text()?,
    };
    if raw.trim().is_empty() {
        return Err("No item text provided and clipboard is empty.".into());
    }

    let build = decode_pob2(pob_input, builds_dir_env)?;
    let candidate = parse_poe2_item(&raw);
    simulate_upgrade_on_build(&build, &candidate, explicit_slot)
}

pub(crate) fn simulate_upgrade_on_build(
    build: &PobBuildSummary,
    candidate: &ParsedItem,
    explicit_slot: Option<&str>,
) -> Result<UpgradeSimulationReport, String> {
    let target_slot = explicit_slot
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| guess_slot_from_item(candidate))
        .unwrap_or_else(|| "Weapon 1".to_string());

    let equipped = build
        .equipped_items
        .iter()
        .find(|it| it.slot.eq_ignore_ascii_case(&target_slot))
        .ok_or_else(|| {
            format!(
                "Slot '{}' not found in equipped PoB2 items (pass `slot` explicitly).",
                target_slot
            )
        })?;

    let eq_raw = equipped.lines.join("\n");
    let eq_parsed = parse_poe2_item(&eq_raw);

    let mod_deltas = compute_mod_deltas(
        candidate.mod_summary.as_ref(),
        eq_parsed.mod_summary.as_ref(),
    );
    let warnings = compute_upgrade_warnings(&equipped.slot, mod_deltas.as_ref(), &build.stats);

    let mut notes = Vec::new();

    // Detect build archetypes (CI, Archmage, MoM, Eldritch Battery)
    let cur_life = stat_f64(build, "Life").unwrap_or(0.0);
    let cur_es = stat_f64(build, "EnergyShield").unwrap_or(0.0);
    let cur_mana = stat_f64(build, "Mana").unwrap_or(0.0);
    let is_ci = cur_life <= 1.0 && cur_es > 100.0;
    let is_archmage = build.skills.iter().any(|sg| {
        sg.enabled
            && sg
                .gems
                .iter()
                .any(|g| g.enabled && g.name.to_lowercase().contains("archmage"))
    });
    let is_mom = cur_mana >= 1500.0 && (is_archmage || cur_mana > cur_life * 1.2);
    let is_eb = cur_es <= 1.0 && cur_mana >= 2000.0;

    let mut detected_archetypes = Vec::new();
    if is_ci {
        detected_archetypes.push("Chaos Inoculation".into());
    }
    if is_archmage {
        detected_archetypes.push("Archmage".into());
    }
    if is_mom {
        detected_archetypes.push("Mind over Matter".into());
    }
    if is_eb {
        detected_archetypes.push("Eldritch Battery".into());
    }

    // Compute Mana projection early so Archmage DPS & MoM EHP can use it
    let flat_mana_delta = mod_deltas
        .as_ref()
        .map(|d| d.mana_delta as f64)
        .unwrap_or(0.0);
    let mana_scale = if cur_mana >= 1500.0 { 1.45 } else { 1.1 };
    let proj_mana = (cur_mana + flat_mana_delta * mana_scale).max(0.0);
    let mana_projection = if cur_mana > 0.0 && flat_mana_delta.abs() > 0.0 {
        Some(make_proj(cur_mana, proj_mana))
    } else {
        None
    };

    // 1. Projected Total DPS (weapon DPS + base crit + +Levels to Skills + Archmage Mana + non-weapon speed/crit)
    let base_dps = stat_f64(build, "CombinedDPS").or_else(|| stat_f64(build, "TotalDPS"));
    let dps_projection = base_dps.filter(|&d| d > 0.0).and_then(|cur_dps| {
        let mut multiplier = 1.0_f64;
        let mut changed = false;

        if is_archmage && cur_mana > 100.0 && flat_mana_delta.abs() > 0.0 {
            let mana_ratio = (proj_mana / cur_mana).powf(0.85);
            multiplier *= mana_ratio;
            changed = true;
            notes.push(format!(
                "Archmage Mana scaling {:.0} -> {:.0} (~{:+.1}% Spell DPS).",
                cur_mana,
                proj_mana,
                (mana_ratio - 1.0) * 100.0
            ));
        }

        if let (Some(new_w), Some(old_w)) = (&candidate.weapon_dps, &eq_parsed.weapon_dps)
            && old_w.total_dps > 0.0
        {
            let ratio = new_w.total_dps / old_w.total_dps;
            multiplier *= ratio;
            changed = true;
            notes.push(format!(
                "Weapon DPS ratio {:.2}x ({:.1} -> {:.1} local weapon DPS).",
                ratio, old_w.total_dps, new_w.total_dps
            ));

            if let (Some(new_c), Some(old_c)) = (new_w.crit_chance, old_w.crit_chance)
                && old_c > 0.0
                && (new_c - old_c).abs() >= 0.1
            {
                let cur_crit_pct = stat_f64(build, "CritChance").unwrap_or(15.0) / 100.0;
                let crit_mult = stat_f64(build, "CritMultiplier").unwrap_or(2.0);
                let bonus = (crit_mult - 1.0).max(0.5);
                let new_crit_pct = (cur_crit_pct * (new_c / old_c)).clamp(0.0, 1.0);
                let crit_ratio = (1.0 + new_crit_pct * bonus) / (1.0 + cur_crit_pct * bonus);
                multiplier *= crit_ratio;
                notes.push(format!(
                    "Weapon base crit {:.2}% -> {:.2}% (~{:+.1}% effective DPS).",
                    old_c,
                    new_c,
                    (crit_ratio - 1.0) * 100.0
                ));
            }
        }

        if let Some(ref d) = mod_deltas {
            if d.skill_levels_delta != 0 {
                let lvl_mult = 1.12_f64.powi(d.skill_levels_delta);
                multiplier *= lvl_mult;
                changed = true;
                notes.push(format!(
                    "{:+} to Level of Skills (~{:+.1}% DPS at ~12%/lvl).",
                    d.skill_levels_delta,
                    (lvl_mult - 1.0) * 100.0
                ));
            }
            if candidate.weapon_dps.is_none() && d.attack_cast_speed_delta != 0 {
                let spd_mult = 1.0 + (d.attack_cast_speed_delta as f64) * 0.005;
                multiplier *= spd_mult.max(0.5);
                changed = true;
                notes.push(format!(
                    "{:+}% Attack/Cast Speed on slot (~{:+.1}% DPS).",
                    d.attack_cast_speed_delta,
                    (spd_mult - 1.0) * 100.0
                ));
            }
            if d.crit_bonus_delta != 0 {
                let cur_crit_pct = stat_f64(build, "CritChance").unwrap_or(15.0) / 100.0;
                let crit_mult = stat_f64(build, "CritMultiplier").unwrap_or(2.0);
                let old_factor = 1.0 + cur_crit_pct * (crit_mult - 1.0).max(0.0);
                let new_factor = 1.0
                    + cur_crit_pct
                        * ((crit_mult - 1.0) + (d.crit_bonus_delta as f64) / 100.0).max(0.0);
                let cb_ratio = new_factor / old_factor.max(1.0);
                multiplier *= cb_ratio;
                changed = true;
            }
        }

        if changed {
            Some(make_proj(cur_dps, cur_dps * multiplier))
        } else {
            None
        }
    });

    // 2. Projected Life & ES (dynamic scaling estimated from build stats & equipped gear)
    let (life_scale, es_scale) = estimate_pool_scalers(build, cur_life, cur_es);

    let flat_life_delta = mod_deltas
        .as_ref()
        .map(|d| d.life_delta as f64)
        .unwrap_or(0.0);
    let proj_life = (cur_life + flat_life_delta * life_scale).max(1.0);
    let life_projection = if cur_life > 1.0 && flat_life_delta.abs() > 0.0 {
        Some(make_proj(cur_life, proj_life))
    } else {
        None
    };

    let flat_es_delta = match (&candidate.defenses, &eq_parsed.defenses) {
        (Some(n), Some(o)) => {
            n.energy_shield.unwrap_or(0) as f64 - o.energy_shield.unwrap_or(0) as f64
        }
        (Some(n), None) => n.energy_shield.unwrap_or(0) as f64,
        (None, Some(o)) => -(o.energy_shield.unwrap_or(0) as f64),
        (None, None) => 0.0,
    };
    let proj_es = (cur_es + flat_es_delta * es_scale).max(0.0);
    let es_projection = if flat_es_delta.abs() > 0.0 {
        Some(make_proj(cur_es, proj_es))
    } else {
        None
    };

    // 3. Resistances & EHP projection
    let project_res = |key: &str, delta: i32| -> Option<(f64, f64)> {
        let cur = stat_f64(build, key)?;
        Some((round1(cur), round1(cur + delta as f64)))
    };

    let fire = project_res(
        "FireResist",
        mod_deltas.as_ref().map(|d| d.fire_res_delta).unwrap_or(0),
    );
    let cold = project_res(
        "ColdResist",
        mod_deltas.as_ref().map(|d| d.cold_res_delta).unwrap_or(0),
    );
    let lightning = project_res(
        "LightningResist",
        mod_deltas
            .as_ref()
            .map(|d| d.lightning_res_delta)
            .unwrap_or(0),
    );
    let chaos = project_res(
        "ChaosResist",
        mod_deltas.as_ref().map(|d| d.chaos_res_delta).unwrap_or(0),
    );

    let cur_ehp = stat_f64(build, "TotalEHP");
    let ehp_projection = cur_ehp.filter(|&e| e > 0.0).map(|ehp_before| {
        let cur_pool = (cur_life + cur_es + if is_mom { cur_mana } else { 0.0 }).max(1.0);
        let new_pool = (proj_life + proj_es + if is_mom { proj_mana } else { 0.0 }).max(1.0);
        let pool_ratio = new_pool / cur_pool;

        let taken = |r: Option<(f64, f64)>| -> (f64, f64) {
            match r {
                Some((a, b)) => (
                    1.0 - a.clamp(-100.0, 75.0) / 100.0,
                    1.0 - b.clamp(-100.0, 75.0) / 100.0,
                ),
                None => (0.25, 0.25),
            }
        };
        let (f1, f2) = taken(fire);
        let (c1, c2) = taken(cold);
        let (l1, l2) = taken(lightning);
        let old_avg_taken = (f1 + c1 + l1) / 3.0;
        let new_avg_taken = (f2 + c2 + l2) / 3.0;
        let mit_ratio = if new_avg_taken > 0.01 {
            old_avg_taken / new_avg_taken
        } else {
            1.0
        };

        // Secondary Armour/Evasion mitigation adjustment
        let cur_ar = stat_f64(build, "Armour").unwrap_or(0.0);
        let cur_ev = stat_f64(build, "Evasion").unwrap_or(0.0);
        let ar_delta = match (&candidate.defenses, &eq_parsed.defenses) {
            (Some(n), Some(o)) => n.armour.unwrap_or(0) as f64 - o.armour.unwrap_or(0) as f64,
            (Some(n), None) => n.armour.unwrap_or(0) as f64,
            (None, Some(o)) => -(o.armour.unwrap_or(0) as f64),
            (None, None) => 0.0,
        };
        let ev_delta = match (&candidate.defenses, &eq_parsed.defenses) {
            (Some(n), Some(o)) => n.evasion.unwrap_or(0) as f64 - o.evasion.unwrap_or(0) as f64,
            (Some(n), None) => n.evasion.unwrap_or(0) as f64,
            (None, Some(o)) => -(o.evasion.unwrap_or(0) as f64),
            (None, None) => 0.0,
        };
        let mut def_ratio = 1.0_f64;
        if cur_ar > 500.0 && ar_delta.abs() >= 50.0 {
            def_ratio *= (1.0 + (ar_delta * 1.3) / (cur_ar + 5000.0)).clamp(0.85, 1.2);
        }
        if cur_ev > 500.0 && ev_delta.abs() >= 50.0 {
            def_ratio *= (1.0 + (ev_delta * 1.4) / (cur_ev + 5000.0)).clamp(0.85, 1.25);
        }

        make_proj(ehp_before, ehp_before * pool_ratio * mit_ratio * def_ratio)
    });

    let movement_speed_delta = mod_deltas
        .as_ref()
        .map(|d| d.movement_speed_delta)
        .unwrap_or(0);

    // 4. Overall verdict
    let dps_pct = dps_projection.as_ref().map(|p| p.delta_pct).unwrap_or(0.0);
    let ehp_pct = ehp_projection.as_ref().map(|p| p.delta_pct).unwrap_or(0.0);
    let breaks_cap = warnings.iter().any(|w| w.contains("below 75% cap"));

    let verdict = if (dps_pct >= 5.0 || ehp_pct >= 5.0 || movement_speed_delta >= 5)
        && dps_pct >= -2.0
        && ehp_pct >= -5.0
        && !breaks_cap
    {
        "clear_upgrade"
    } else if dps_pct <= -5.0 || ehp_pct <= -10.0 || (breaks_cap && dps_pct < 10.0) {
        "downgrade"
    } else {
        "sidegrade"
    };

    notes.push("Projection uses PoB2 base stats + resist cap mitigation math; import into PoB2 for exact skill/keystone interaction.".into());

    Ok(UpgradeSimulationReport {
        build_source: build.source.clone(),
        compared_slot: equipped.slot.clone(),
        verdict,
        detected_archetypes,
        candidate_item: candidate.name.join(" — "),
        equipped_item: eq_parsed.name.join(" — "),
        dps_projection,
        life_projection,
        es_projection,
        mana_projection,
        ehp_projection,
        resistances_projection: ResistProjection {
            fire,
            cold,
            lightning,
            chaos,
        },
        movement_speed_delta,
        warnings,
        notes,
    })
}

fn estimate_pool_scalers(build: &PobBuildSummary, cur_life: f64, cur_es: f64) -> (f64, f64) {
    let level = build.level.parse::<f64>().unwrap_or(1.0);
    let str_stat = stat_f64(build, "Str").unwrap_or(0.0);
    let mut gear_life = 0.0;
    let mut gear_es = 0.0;
    for item in &build.equipped_items {
        let p = parse_poe2_item(&item.lines.join("\n"));
        if let Some(m) = p.mod_summary {
            gear_life += m.life.max(0) as f64;
        }
        if let Some(d) = p.defenses {
            gear_es += d.energy_shield.unwrap_or(0) as f64;
        }
    }
    let base_life = 28.0 + level * 12.0 + str_stat * 2.0 + gear_life;
    let life_scale = if cur_life <= 1.0 {
        0.0
    } else if base_life > 50.0 {
        (cur_life / base_life).clamp(1.0, 2.2)
    } else {
        1.15
    };
    let es_scale = if gear_es > 50.0 && cur_es > 50.0 {
        (cur_es / gear_es).clamp(1.0, 3.0)
    } else if cur_es > 500.0 {
        1.6
    } else {
        1.1
    };
    (life_scale, es_scale)
}

fn stat_f64(b: &PobBuildSummary, key: &str) -> Option<f64> {
    b.stats.get(key).and_then(|v| v.parse::<f64>().ok())
}

fn make_proj(before: f64, after: f64) -> StatProjection {
    let delta = after - before;
    let delta_pct = if before.abs() > 0.001 {
        (delta / before) * 100.0
    } else {
        0.0
    };
    StatProjection {
        before: round1(before),
        projected_after: round1(after),
        delta: round1(delta),
        delta_pct: round1(delta_pct),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob::PobEquippedItem;
    use std::collections::BTreeMap;

    #[test]
    fn simulate_upgrade_projects_weapon_dps_and_verdict() {
        let mut stats = BTreeMap::new();
        stats.insert("TotalDPS".into(), "100000".into());
        stats.insert("Life".into(), "2000".into());
        stats.insert("TotalEHP".into(), "15000".into());
        stats.insert("FireResist".into(), "75".into());
        stats.insert("ColdResist".into(), "75".into());
        stats.insert("LightningResist".into(), "75".into());

        let build = PobBuildSummary {
            source: "test".into(),
            class_name: "Ranger".into(),
            ascendancy: "Deadeye".into(),
            level: "85".into(),
            stats,
            skills: vec![],
            equipped_items: vec![PobEquippedItem {
                slot: "Weapon 1".into(),
                lines: vec![
                    "Rarity: RARE".into(),
                    "Old Bow".into(),
                    "Dualstring Bow".into(),
                    "Physical Damage: 100-100".into(),
                    "Attacks per Second: 1.50".into(),
                ],
            }],
            passive_nodes_count: 0,
            passive_nodes: vec![],
        };

        let new_bow = parse_poe2_item(
            "Item Class: Bows\nRarity: Rare\nGod Bow\nDualstring Bow\n--------\nPhysical Damage: 150-150\nAttacks per Second: 1.50\n--------\n+50 to maximum Life\n",
        );

        let report = simulate_upgrade_on_build(&build, &new_bow, None).unwrap();
        assert_eq!(report.verdict, "clear_upgrade");
        let dps = report.dps_projection.unwrap();
        assert_eq!(dps.projected_after, 150000.0);
        assert_eq!(dps.delta_pct, 50.0);
        assert!(report.ehp_projection.unwrap().delta > 0.0);
    }

    #[test]
    fn simulate_upgrade_projects_skill_levels_on_amulet() {
        let mut stats = BTreeMap::new();
        stats.insert("TotalDPS".into(), "100000".into());
        stats.insert("Life".into(), "2000".into());

        let build = PobBuildSummary {
            source: "test".into(),
            class_name: "Sorceress".into(),
            ascendancy: "Stormweaver".into(),
            level: "88".into(),
            stats,
            skills: vec![],
            equipped_items: vec![PobEquippedItem {
                slot: "Amulet".into(),
                lines: vec![
                    "Rarity: RARE".into(),
                    "Old Amulet".into(),
                    "+50 to maximum Life".into(),
                ],
            }],
            passive_nodes_count: 0,
            passive_nodes: vec![],
        };

        let new_ammy = parse_poe2_item(
            "Item Class: Amulets\nRarity: Rare\nGod Amulet\n--------\n+2 to Level of all Spell Skills\n+60 to maximum Life\n",
        );

        let report = simulate_upgrade_on_build(&build, &new_ammy, Some("Amulet")).unwrap();
        assert_eq!(report.verdict, "clear_upgrade");
        let dps = report
            .dps_projection
            .expect("dps projection from +2 skills");
        assert!(dps.delta_pct > 24.0);
    }

    #[test]
    fn simulate_upgrade_detects_archmage_mom_and_scales_mana_into_dps_and_ehp() {
        let mut stats = BTreeMap::new();
        stats.insert("TotalDPS".into(), "200000".into());
        stats.insert("Life".into(), "1500".into());
        stats.insert("Mana".into(), "4000".into());
        stats.insert("TotalEHP".into(), "20000".into());
        stats.insert("FireResist".into(), "75".into());
        stats.insert("ColdResist".into(), "75".into());
        stats.insert("LightningResist".into(), "75".into());

        let build = PobBuildSummary {
            source: "test".into(),
            class_name: "Sorceress".into(),
            ascendancy: "Stormweaver".into(),
            level: "92".into(),
            stats,
            skills: vec![crate::pob::PobSkillGroup {
                slot: "Body Armour".into(),
                enabled: true,
                gems: vec![crate::pob::PobGem {
                    name: "Archmage".into(),
                    level: "20".into(),
                    enabled: true,
                }],
            }],
            equipped_items: vec![PobEquippedItem {
                slot: "Ring 1".into(),
                lines: vec![
                    "Rarity: RARE".into(),
                    "Old Ring".into(),
                    "+60 to maximum Mana".into(),
                ],
            }],
            passive_nodes_count: 100,
            passive_nodes: vec![],
        };

        let new_ring = parse_poe2_item(
            "Item Class: Rings\nRarity: Rare\nMana Ring\n--------\n+260 to maximum Mana\n",
        );

        let report = simulate_upgrade_on_build(&build, &new_ring, Some("Ring 1")).unwrap();
        assert!(report.detected_archetypes.iter().any(|a| a == "Archmage"));
        assert!(
            report
                .detected_archetypes
                .iter()
                .any(|a| a == "Mind over Matter")
        );
        assert!(report.dps_projection.unwrap().delta_pct > 5.0);
        assert!(report.ehp_projection.unwrap().delta_pct > 4.0);
        assert_eq!(report.verdict, "clear_upgrade");
    }
}
