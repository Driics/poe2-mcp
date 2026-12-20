use crate::item::parse_poe2_item;
use crate::pob::{PobBuildSummary, decode_pob2};
use crate::tree;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Serialize)]
pub struct AuditFinding {
    pub severity: &'static str, // "critical" | "warning" | "tip"
    pub category: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct BuildAuditReport {
    pub source: String,
    pub class_name: String,
    pub ascendancy: String,
    pub level: u32,
    pub stage: &'static str, // "campaign" | "endgame"
    pub summary_stats: BTreeMap<String, String>,
    pub findings: Vec<AuditFinding>,
}

#[derive(Debug, Serialize)]
pub struct BuildDiffReport {
    pub before_source: String,
    pub after_source: String,
    pub level_before: String,
    pub level_after: String,
    pub stat_deltas: BTreeMap<String, String>,
    pub changed_slots: Vec<SlotDiff>,
    pub skill_changes: Vec<String>,
    pub added_passive_nodes: Vec<String>,
    pub removed_passive_nodes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct SlotDiff {
    pub slot: String,
    pub before: Option<String>,
    pub after: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added_mods: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed_mods: Vec<String>,
}

pub fn audit_build(
    input: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<BuildAuditReport, String> {
    let build = decode_pob2(input, builds_dir_env)?;
    Ok(audit_build_summary(build))
}

pub(crate) fn audit_build_summary(build: PobBuildSummary) -> BuildAuditReport {
    let level: u32 = build.level.parse().unwrap_or(1);
    let is_endgame = level >= 65;
    let stage = if is_endgame { "endgame" } else { "campaign" };
    let mut findings = Vec::new();

    // 1. Check Life/ES pool vs Level heuristic (skip CI / strong ES builds)
    if let Some(life) = stat_f64(&build, "Life") {
        let es = stat_f64(&build, "EnergyShield").unwrap_or(0.0);
        let min_target = (level as f64) * 20.0;
        let is_ci = life <= 1.0 && es > 100.0;
        if !is_ci && (life + es) < min_target {
            findings.push(AuditFinding {
                severity: "warning",
                category: "survivability",
                message: format!(
                    "Low Life/ES pool ({:.0} Life, {:.0} ES) for level {} (aim for {:.0}+).",
                    life, es, level, min_target
                ),
            });
        }
    }

    // 2. Check Hit Chance
    if let Some(hit) = stat_f64(&build, "HitChance")
        && hit > 0.0
        && hit < 85.0
    {
        findings.push(AuditFinding {
            severity: "warning",
            category: "offense",
            message: format!(
                "Low Hit Chance ({:.0}%). Look for Accuracy/Dexterity on passive tree, quiver, gloves, or weapon.",
                hit
            ),
        });
    }

    // 3. Stage-aware Resistances check
    for (res_key, label) in [
        ("FireResist", "Fire"),
        ("ColdResist", "Cold"),
        ("LightningResist", "Lightning"),
    ] {
        if let Some(val) = stat_f64(&build, res_key) {
            if is_endgame {
                if val < 50.0 {
                    findings.push(AuditFinding {
                        severity: "critical",
                        category: "resistances",
                        message: format!(
                            "{} Resistance is dangerously low for endgame ({:.0}%, cap is 75%).",
                            label, val
                        ),
                    });
                } else if val < 75.0 {
                    findings.push(AuditFinding {
                        severity: "warning",
                        category: "resistances",
                        message: format!(
                            "{} Resistance is uncapped ({:.0}% / 75%). Add runes or upgrade jewelry/belt.",
                            label, val
                        ),
                    });
                }
            } else if val < -20.0 {
                findings.push(AuditFinding {
                    severity: "critical",
                    category: "resistances",
                    message: format!(
                        "{} Resistance is very low (PoB value {:.0}%). Add runes or upgrade jewelry/boots/belt.",
                        label, val
                    ),
                });
            }
        }
    }

    if is_endgame
        && let Some(chaos) = stat_f64(&build, "ChaosResist")
        && chaos < 0.0
    {
        findings.push(AuditFinding {
            severity: "warning",
            category: "resistances",
            message: format!(
                "Negative Chaos Resistance ({:.0}%) in endgame. Aim for 0%+ (ideally 40-75%).",
                chaos
            ),
        });
    }

    // 4. Check Gear slots (white/normal items, missing movespeed on boots, outdated ilvl, charms)
    let mut has_ele_weapon_or_quiver = false;
    let mut has_charm = false;
    for item in &build.equipped_items {
        let joined = item.lines.join(" | ");
        let low = joined.to_lowercase();

        if item.slot.starts_with("Charm") {
            has_charm = true;
        }

        if (item.slot == "Weapon 1" || item.slot == "Weapon 2")
            && (low.contains("lightning damage")
                || low.contains("fire damage")
                || low.contains("cold damage"))
        {
            has_ele_weapon_or_quiver = true;
        }

        if low.contains("rarity: normal") {
            findings.push(AuditFinding {
                severity: "critical",
                category: "gear",
                message: format!(
                    "Slot [{}] has a NORMAL (white) item — use Transmutation + Augmentation orbs or replace it.",
                    item.slot
                ),
            });
        }

        if item.slot == "Boots" && !low.contains("movement speed") {
            findings.push(AuditFinding {
                severity: "warning",
                category: "gear",
                message: "Boots have NO Movement Speed modifier (aim for +15-25% Movement Speed)."
                    .into(),
            });
        }

        if let Some(ilvl) = extract_item_level(&item.lines)
            && level > 15
            && ilvl + 12 < level
            && !low.contains("rarity: unique")
            && !item.slot.starts_with("Flask")
            && !item.slot.starts_with("Charm")
        {
            findings.push(AuditFinding {
                severity: "tip",
                category: "gear",
                message: format!(
                    "Slot [{}] is outdated (ilvl {} vs character level {}). Good candidate for upgrade.",
                    item.slot, ilvl, level
                ),
            });
        }

        if is_endgame && !low.contains("corrupted") {
            let parsed_it = parse_poe2_item(&joined.replace(" | ", "\n"));
            let sockets_count = parsed_it
                .sockets
                .as_deref()
                .map(|s| s.chars().filter(|c| c.is_ascii_alphabetic()).count())
                .unwrap_or(0);
            let has_rune = low.contains("{rune}")
                || low.contains("rune:")
                || low.contains("soul core")
                || low.contains("руна");
            if sockets_count > 0 && !has_rune {
                findings.push(AuditFinding {
                    severity: "tip",
                    category: "gear",
                    message: format!(
                        "Slot [{}] has {} rune socket(s) with no Rune/Soul Core detected.",
                        item.slot, sockets_count
                    ),
                });
            }

            if (item.slot == "Weapon 1" || item.slot == "Body Armour")
                && parsed_it.quality.unwrap_or(0) < 20
            {
                findings.push(AuditFinding {
                    severity: "tip",
                    category: "gear",
                    message: format!(
                        "Slot [{}] has Quality {}% (< 20%) — use Whetstones/Scraps for free base scaling.",
                        item.slot,
                        parsed_it.quality.unwrap_or(0)
                    ),
                });
            }
        }
    }

    if is_endgame && !build.equipped_items.is_empty() && !has_charm {
        findings.push(AuditFinding {
            severity: "tip",
            category: "gear",
            message: "No Charm detected in equipped slots — equip Freeze/Stun/Chaos charms for endgame survivability.".into(),
        });
    }

    // 5. Check Skill & Support conflicts (Brutality, Elemental Focus, duplicate supports, unsupported skills, low gem levels)
    let mut has_blind_source = false;
    let mut has_spirit_skill = false;
    let mut support_usage: HashMap<String, Vec<String>> = HashMap::new();
    for sg in &build.skills {
        if !sg.enabled || sg.gems.is_empty() {
            continue;
        }
        let main_name = sg.gems[0].name.clone();
        let gem_names: Vec<String> = sg
            .gems
            .iter()
            .filter(|g| g.enabled)
            .map(|g| g.name.to_lowercase())
            .collect();
        if gem_names.iter().any(|n| {
            n.contains("blind")
                || n.contains("surprise attack")
                || n.contains("ослепл")
                || n.contains("внезапн")
        }) {
            has_blind_source = true;
        }
        if gem_names.iter().any(|n| {
            n.contains("herald")
                || n.contains("cast on")
                || n.contains("ghost dance")
                || n.contains("wind dancer")
                || n.contains("grim feast")
                || n.contains("archmage")
                || n.contains("blasphemy")
                || n.contains("skeletal")
                || n.contains("raging spirits")
                || n.contains("combat frenzy")
        }) {
            has_spirit_skill = true;
        }

        // Track support gems (gems after index 0) for PoE 2 duplicate support check
        for sup in sg.gems.iter().skip(1).filter(|g| g.enabled) {
            support_usage
                .entry(sup.name.clone())
                .or_default()
                .push(main_name.clone());
        }

        let has_brutality = gem_names
            .iter()
            .any(|n| n.contains("brutality") || n.contains("жестокост"));
        let is_ele_skill = gem_names.iter().any(|n| {
            n.contains("lightning")
                || n.contains("fire")
                || n.contains("cold")
                || n.contains("frost")
                || n.contains("spark")
        });

        if has_brutality && (is_ele_skill || has_ele_weapon_or_quiver) {
            findings.push(AuditFinding {
                severity: "critical",
                category: "skills",
                message: format!(
                    "Skill group [{}] uses Brutality, which zeroes out elemental damage on your elemental skill/weapon/quiver!",
                    sg.gems[0].name
                ),
            });
        }

        let has_ele_focus = gem_names
            .iter()
            .any(|n| n.contains("elemental focus") || n.contains("концентрация стихий"));
        let needs_ailment = gem_names.iter().any(|n| {
            n.contains("freeze")
                || n.contains("ignite")
                || n.contains("shock")
                || n.contains("herald of ice")
                || n.contains("herald of thunder")
                || n.contains("cast on ")
        });
        if has_ele_focus && needs_ailment {
            findings.push(AuditFinding {
                severity: "warning",
                category: "skills",
                message: format!(
                    "Skill group [{}] links Elemental Focus on an ailment-reliant skill — Elemental Focus prevents Freeze/Shock/Ignite!",
                    sg.gems[0].name
                ),
            });
        }

        if sg.gems.len() == 1 && sg.gems[0].name != "ThornsPlayer" {
            findings.push(AuditFinding {
                severity: "tip",
                category: "skills",
                message: format!("Skill [{}] has 0 support gems linked.", sg.gems[0].name),
            });
        }

        if level >= 70
            && sg.gems.len() >= 3
            && let Ok(gem_lvl) = sg.gems[0].level.parse::<u32>()
            && gem_lvl < 14
        {
            findings.push(AuditFinding {
                severity: "tip",
                category: "skills",
                message: format!(
                    "Main skill [{}] is only level {} at character level {} — upgrade with higher-tier Uncut Skill Gems.",
                    sg.gems[0].name, gem_lvl, level
                ),
            });
        }
    }

    let mut dup_supports: Vec<(String, Vec<String>)> = support_usage
        .into_iter()
        .filter(|(_, owners)| owners.len() > 1)
        .collect();
    dup_supports.sort_by(|a, b| a.0.cmp(&b.0));
    for (sup_name, owners) in dup_supports {
        findings.push(AuditFinding {
            severity: "warning",
            category: "skills",
            message: format!(
                "Duplicate support gem [{}] used in multiple skills ({}) — PoE 2 restricts most support gems to 1 copy per character.",
                sup_name,
                owners.join(", ")
            ),
        });
    }

    if let Some(spirit) = stat_f64(&build, "Spirit")
        && spirit >= 60.0
        && !build.skills.is_empty()
        && !has_spirit_skill
    {
        findings.push(AuditFinding {
            severity: "tip",
            category: "skills",
            message: format!(
                "Character has {:.0} Spirit but no persistent aura/Herald/Cast-on/Minion skill detected — allocate Spirit gems for free power.",
                spirit
            ),
        });
    }

    // 6. Check Ascendancy synergy (Infiltrator + Blind if Stolen Sight allocated)
    if build.ascendancy.to_lowercase().contains("infiltrator") && !has_blind_source {
        findings.push(AuditFinding {
            severity: "tip",
            category: "ascendancy",
            message: "Infiltrator detected with no Blind support gem found in skills — if you allocated Stolen Sight, link Blind / Surprise Attack to trigger its buff.".into(),
        });
    }

    BuildAuditReport {
        source: build.source,
        class_name: build.class_name,
        ascendancy: build.ascendancy,
        level,
        stage,
        summary_stats: build.stats,
        findings,
    }
}

pub fn diff_builds(
    before_input: &str,
    after_input: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<BuildDiffReport, String> {
    let before = decode_pob2(Some(before_input), builds_dir_env)?;
    let after = decode_pob2(after_input, builds_dir_env)?;
    Ok(diff_build_summaries(&before, &after, true))
}

pub(crate) fn diff_build_summaries(
    before: &PobBuildSummary,
    after: &PobBuildSummary,
    resolve_tree_names: bool,
) -> BuildDiffReport {
    let mut stat_deltas = BTreeMap::new();
    let keys: HashSet<&String> = before.stats.keys().chain(after.stats.keys()).collect();
    for k in keys {
        let v1 = before.stats.get(k).and_then(|s| s.parse::<f64>().ok());
        let v2 = after.stats.get(k).and_then(|s| s.parse::<f64>().ok());
        if let (Some(a), Some(b)) = (v1, v2) {
            let d = b - a;
            if d.abs() >= 0.01 {
                stat_deltas.insert(k.clone(), format!("{:.1} -> {:.1} ({:+.1})", a, b, d));
            }
        }
    }

    struct SlotInfo {
        title: String,
        mods: Vec<String>,
        raw: String,
    }

    let map_items = |b: &PobBuildSummary| -> HashMap<String, SlotInfo> {
        b.equipped_items
            .iter()
            .map(|it| {
                let title = it
                    .lines
                    .iter()
                    .find(|l| !l.starts_with("Rarity:"))
                    .cloned()
                    .unwrap_or_else(|| it.lines.first().cloned().unwrap_or_default());
                let raw = it.lines.join("\n");
                let parsed = parse_poe2_item(&raw);
                (
                    it.slot.clone(),
                    SlotInfo {
                        title,
                        mods: parsed.mods,
                        raw,
                    },
                )
            })
            .collect()
    };

    let m1 = map_items(before);
    let m2 = map_items(after);
    let mut all_slots: Vec<String> = m1.keys().chain(m2.keys()).cloned().collect();
    all_slots.sort();
    all_slots.dedup();

    let mut changed_slots = Vec::new();
    for slot in all_slots {
        let a = m1.get(&slot);
        let b = m2.get(&slot);
        let raw_changed = a.map(|x| x.raw.as_str()) != b.map(|x| x.raw.as_str());
        if raw_changed {
            let a_mods: HashSet<&String> = a.map(|x| x.mods.iter().collect()).unwrap_or_default();
            let b_mods: HashSet<&String> = b.map(|x| x.mods.iter().collect()).unwrap_or_default();
            let mut added_mods: Vec<String> =
                b_mods.difference(&a_mods).map(|s| (*s).clone()).collect();
            let mut removed_mods: Vec<String> =
                a_mods.difference(&b_mods).map(|s| (*s).clone()).collect();
            added_mods.sort();
            removed_mods.sort();

            changed_slots.push(SlotDiff {
                slot,
                before: a.map(|x| x.title.clone()),
                after: b.map(|x| x.title.clone()),
                added_mods,
                removed_mods,
            });
        }
    }

    let skill_changes = diff_skills(before, after);

    let s1: HashSet<&String> = before.passive_nodes.iter().collect();
    let s2: HashSet<&String> = after.passive_nodes.iter().collect();
    let mut added_ids: Vec<String> = s2.difference(&s1).map(|s| (*s).clone()).collect();
    let mut removed_ids: Vec<String> = s1.difference(&s2).map(|s| (*s).clone()).collect();
    added_ids.sort();
    removed_ids.sort();

    let name_map = if resolve_tree_names {
        let numeric_ids: Vec<u32> = added_ids
            .iter()
            .chain(removed_ids.iter())
            .filter_map(|s| s.parse::<u32>().ok())
            .collect();
        tree::resolve_node_names(
            &numeric_ids,
            Some(after.class_name.as_str()),
            Some(after.ascendancy.as_str()),
            None,
        )
    } else {
        HashMap::new()
    };

    let format_node = |id_str: String| -> String {
        if let Ok(id) = id_str.parse::<u32>()
            && let Some(name) = name_map.get(&id)
        {
            return format!("{} ({})", id_str, name);
        }
        id_str
    };

    BuildDiffReport {
        before_source: before.source.clone(),
        after_source: after.source.clone(),
        level_before: before.level.clone(),
        level_after: after.level.clone(),
        stat_deltas,
        changed_slots,
        skill_changes,
        added_passive_nodes: added_ids.into_iter().map(format_node).collect(),
        removed_passive_nodes: removed_ids.into_iter().map(format_node).collect(),
    }
}

fn diff_skills(before: &PobBuildSummary, after: &PobBuildSummary) -> Vec<String> {
    let summarize = |b: &PobBuildSummary| -> HashSet<String> {
        b.skills
            .iter()
            .filter(|sg| sg.enabled && !sg.gems.is_empty())
            .map(|sg| {
                let gems: Vec<String> = sg
                    .gems
                    .iter()
                    .filter(|g| g.enabled)
                    .map(|g| format!("{} (L{})", g.name, g.level))
                    .collect();
                gems.join(" + ")
            })
            .filter(|s| !s.is_empty())
            .collect()
    };

    let b_set = summarize(before);
    let a_set = summarize(after);
    let mut changes = Vec::new();
    for added in a_set.difference(&b_set) {
        changes.push(format!("+ {}", added));
    }
    for removed in b_set.difference(&a_set) {
        changes.push(format!("- {}", removed));
    }
    changes.sort();
    changes
}

fn stat_f64(b: &PobBuildSummary, key: &str) -> Option<f64> {
    b.stats.get(key).and_then(|v| v.parse::<f64>().ok())
}

fn extract_item_level(lines: &[String]) -> Option<u32> {
    for l in lines {
        if let Some(rest) = l.strip_prefix("Item Level:")
            && let Ok(v) = rest.trim().parse::<u32>()
        {
            return Some(v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pob::{PobEquippedItem, PobGem, PobSkillGroup};

    fn sample_build(life: &str, es: &str, brutality: bool) -> PobBuildSummary {
        let mut stats = BTreeMap::new();
        stats.insert("Life".into(), life.into());
        stats.insert("EnergyShield".into(), es.into());
        stats.insert("FireResist".into(), "75".into());
        stats.insert("ColdResist".into(), "75".into());
        stats.insert("LightningResist".into(), "75".into());
        stats.insert("ChaosResist".into(), "-10".into());

        let mut gems = vec![PobGem {
            name: "Lightning Arrow".into(),
            level: "20".into(),
            enabled: true,
        }];
        if brutality {
            gems.push(PobGem {
                name: "Brutality".into(),
                level: "20".into(),
                enabled: true,
            });
        }

        PobBuildSummary {
            source: "test".into(),
            class_name: "Ranger".into(),
            ascendancy: "Deadeye".into(),
            level: "80".into(),
            stats,
            skills: vec![PobSkillGroup {
                slot: "Weapon 1".into(),
                enabled: true,
                gems,
            }],
            equipped_items: vec![PobEquippedItem {
                slot: "Boots".into(),
                lines: vec![
                    "Rarity: RARE".into(),
                    "Wind Stride".into(),
                    "+40 to maximum Life".into(),
                ],
            }],
            passive_nodes_count: 2,
            passive_nodes: vec!["10".into(), "20".into()],
        }
    }

    #[test]
    fn audit_flags_brutality_chaos_res_and_movespeed_but_skips_ci_life_warning() {
        let ci_build = sample_build("1", "5500", true);
        let report = audit_build_summary(ci_build);

        assert_eq!(report.stage, "endgame");
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.category == "survivability")
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.category == "skills" && f.severity == "critical")
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.category == "resistances" && f.message.contains("Chaos"))
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.category == "gear" && f.message.contains("Movement Speed"))
        );
    }

    #[test]
    fn diff_builds_tracks_deltas_mod_recrafts_skills_and_nodes() {
        let before = sample_build("1500", "0", false);
        let mut after = sample_build("2000", "0", true);
        after.passive_nodes = vec!["10".into(), "30".into()];
        // Same title ("Wind Stride") but recrafted with Movement Speed
        after.equipped_items[0]
            .lines
            .push("25% increased Movement Speed".into());

        let diff = diff_build_summaries(&before, &after, false);
        assert_eq!(
            diff.stat_deltas.get("Life").map(String::as_str),
            Some("1500.0 -> 2000.0 (+500.0)")
        );
        assert_eq!(diff.changed_slots.len(), 1);
        assert_eq!(
            diff.changed_slots[0].added_mods,
            vec!["25% increased Movement Speed"]
        );
        assert!(!diff.skill_changes.is_empty());
        assert_eq!(diff.added_passive_nodes, vec!["30"]);
        assert_eq!(diff.removed_passive_nodes, vec!["20"]);
    }

    #[test]
    fn audit_flags_duplicate_supports_and_elemental_focus_on_herald() {
        let mut build = sample_build("2200", "0", false);
        build.skills = vec![
            PobSkillGroup {
                slot: "Weapon 1".into(),
                enabled: true,
                gems: vec![
                    PobGem {
                        name: "Spark".into(),
                        level: "20".into(),
                        enabled: true,
                    },
                    PobGem {
                        name: "Arcane Tempo".into(),
                        level: "20".into(),
                        enabled: true,
                    },
                ],
            },
            PobSkillGroup {
                slot: "Body Armour".into(),
                enabled: true,
                gems: vec![
                    PobGem {
                        name: "Herald of Ice".into(),
                        level: "20".into(),
                        enabled: true,
                    },
                    PobGem {
                        name: "Arcane Tempo".into(),
                        level: "20".into(),
                        enabled: true,
                    },
                    PobGem {
                        name: "Elemental Focus".into(),
                        level: "20".into(),
                        enabled: true,
                    },
                ],
            },
        ];

        let report = audit_build_summary(build);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.message.contains("Duplicate support gem [Arcane Tempo]"))
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.message.contains("Elemental Focus"))
        );
    }
}
