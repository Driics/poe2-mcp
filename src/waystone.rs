use crate::clipboard::read_clipboard_text;
use crate::pob::{PobBuildSummary, decode_pob2};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct WaystoneAuditReport {
    pub kind: &'static str, // "waystone" | "precursor_tablet"
    pub name: String,
    pub tier: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tablet_info: Option<PrecursorTabletInfo>,
    pub is_corrupted: bool,
    pub danger_score: u32,         // 0..=100
    pub juice_score: u32,          // 0..=100
    pub verdict: &'static str,     // "safe" | "caution" | "dangerous" | "rip_reroll"
    pub risk_reward: &'static str, // "high_value_safe" | "worth_running" | "high_risk_high_reward" | "bad_ratio_reroll"
    pub juice: WaystoneJuice,
    pub dangers: Vec<WaystoneFinding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_context: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PrecursorTabletInfo {
    pub mechanic: String,
    pub maps_in_range: Option<u32>,
    pub notable_mods: Vec<String>,
}

#[derive(Debug, Serialize, Default)]
pub struct WaystoneJuice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waystone_drop_chance_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_rarity_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_quantity_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack_size_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delirium_pct: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revives_available: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct WaystoneFinding {
    pub severity: &'static str, // "critical" | "warning" | "info"
    pub category: &'static str,
    pub mod_text: String,
    pub reason: String,
}

pub fn audit_waystone(
    explicit_text: Option<&str>,
    pob_input: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<WaystoneAuditReport, String> {
    let raw = match explicit_text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => t.to_string(),
        None => read_clipboard_text()?,
    };
    if raw.trim().is_empty() {
        return Err("No Waystone text provided and clipboard is empty.".into());
    }

    let build = if pob_input.is_some() {
        decode_pob2(pob_input, builds_dir_env).ok()
    } else {
        decode_pob2(None, builds_dir_env).ok()
    };

    Ok(analyze_waystone(&raw, build.as_ref()))
}

pub(crate) fn analyze_waystone(raw: &str, build: Option<&PobBuildSummary>) -> WaystoneAuditReport {
    let mut name_lines = Vec::new();
    let mut tier: Option<u32> = None;
    let mut juice = WaystoneJuice::default();
    let mut is_corrupted = false;
    let mut dangers = Vec::new();
    let mut score: u32 = 0;

    let mut extra_damage_mods = 0usize;
    let mut has_crit_chance = false;
    let mut has_crit_bonus = false;
    let mut has_minus_max_res = false;
    let mut has_penetration = false;

    let min_ele_res = build.and_then(|b| {
        let f = b.stats.get("FireResist")?.parse::<f64>().ok()?;
        let c = b.stats.get("ColdResist")?.parse::<f64>().ok()?;
        let l = b.stats.get("LightningResist")?.parse::<f64>().ok()?;
        Some(f.min(c).min(l))
    });
    let is_es_build = build
        .and_then(|b| b.stats.get("EnergyShield")?.parse::<f64>().ok())
        .is_some_and(|es| es > 1000.0);

    let (is_ele_build, is_ailment_build) = build
        .map(|b| {
            let all_gems: Vec<String> = b
                .skills
                .iter()
                .filter(|sg| sg.enabled)
                .flat_map(|sg| sg.gems.iter().map(|g| g.name.to_lowercase()))
                .collect();
            let ele = all_gems.iter().any(|n| {
                n.contains("lightning")
                    || n.contains("fire")
                    || n.contains("cold")
                    || n.contains("spark")
                    || n.contains("frost")
                    || n.contains("flame")
            });
            let ailment = all_gems.iter().any(|n| {
                n.contains("freeze")
                    || n.contains("ignite")
                    || n.contains("shock")
                    || n.contains("herald of ice")
                    || n.contains("herald of thunder")
                    || n.contains("cast on ")
            });
            (ele, ailment)
        })
        .unwrap_or((false, false));

    let sections: Vec<Vec<&str>> = raw
        .split("--------")
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect())
        .filter(|s: &Vec<&str>| !s.is_empty())
        .collect();

    if let Some(first) = sections.first() {
        for &line in first {
            if !line.starts_with("Item Class:")
                && !line.starts_with("Класс предмета:")
                && !line.starts_with("Rarity:")
                && !line.starts_with("Редкость:")
            {
                name_lines.push(line);
            }
        }
    }

    let raw_low = raw.to_lowercase();
    let is_tablet = raw_low.contains("tablet")
        || raw_low.contains("плитк")
        || raw_low.contains("таблетк")
        || raw_low.contains("maps in range");

    let mut tablet_maps_in_range: Option<u32> = None;
    let mut tablet_notable_mods: Vec<String> = Vec::new();

    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let low = line.to_lowercase();

        if is_tablet {
            if low.contains("maps in range") || low.contains("карт в радиусе") {
                tablet_maps_in_range = parse_first_u32(line);
            }
            if low.contains("quantity of items")
                || low.contains("rarity of items")
                || low.contains("pack size")
                || low.contains("rare monsters")
                || low.contains("breaches")
                || low.contains("splinters")
                || low.contains("tribute")
                || low.contains("logbook")
                || low.contains("количества найденных")
                || low.contains("редкости найденных")
                || low.contains("размера групп")
            {
                tablet_notable_mods.push(line.to_string());
            }
        }

        if low == "corrupted" || low == "осквернено" {
            is_corrupted = true;
            continue;
        }
        if let Some(v) = strip_any(line, &["Waystone Tier:", "Уровень путеводного камня:"])
        {
            tier = parse_first_u32(v);
            continue;
        }
        if let Some(v) = strip_any(
            line,
            &["Waystone Drop Chance:", "Шанс выпадения путеводных камней:"],
        ) {
            juice.waystone_drop_chance_pct = parse_first_i32(v);
            continue;
        }
        if let Some(v) = strip_any(line, &["Revives Available:", "Доступно возрождений:"])
        {
            juice.revives_available = parse_first_u32(v);
            continue;
        }
        if low.contains("increased rarity of items found")
            || low.contains("повышение редкости найденных предметов")
        {
            juice.item_rarity_pct = parse_first_i32(line);
        }
        if low.contains("increased quantity of items found")
            || low.contains("увеличение количества найденных предметов")
        {
            juice.item_quantity_pct = parse_first_i32(line);
        }
        if low.contains("increased pack size") || low.contains("увеличение размера групп")
        {
            juice.pack_size_pct = parse_first_i32(line);
        }
        if low.contains("delirious") || low.contains("делириум") {
            let pct = parse_first_i32(line);
            juice.delirium_pct = pct;
            if pct.is_some_and(|p| p >= 40) {
                score += 20;
                dangers.push(WaystoneFinding {
                    severity: "warning",
                    category: "delirium",
                    mod_text: line.to_string(),
                    reason: "High Delirium % heavily scales monster damage and damage reduction."
                        .into(),
                });
            }
        }

        // Danger rule evaluation
        if (low.contains("maximum player resistances")
            || low.contains("к максимуму сопротивлений игроков"))
            && (low.contains('-') || low.contains("minus") || low.contains("уменьш"))
        {
            has_minus_max_res = true;
            score += 35;
            dangers.push(WaystoneFinding {
                severity: "critical",
                category: "resistances",
                mod_text: line.to_string(),
                reason: "Lowered max resistances multiplies all incoming elemental damage (e.g. -10% max res = +40% ele damage taken)."
                    .into(),
            });
        } else if low.contains("penetrate") && low.contains("resistance")
            || (low.contains("пробивают") && low.contains("сопротивлен"))
        {
            has_penetration = true;
            score += 30;
            dangers.push(WaystoneFinding {
                severity: "critical",
                category: "resistances",
                mod_text: line.to_string(),
                reason: "Monster elemental penetration bypasses resistance cap and causes sudden one-shots."
                    .into(),
            });
        } else if low.contains("elemental weakness") || low.contains("уязвимостью к стихиям")
        {
            let sev = if min_ele_res.is_some_and(|r| r < 90.0) {
                score += 25;
                "critical"
            } else {
                score += 12;
                "warning"
            };
            dangers.push(WaystoneFinding {
                severity: sev,
                category: "curse",
                mod_text: line.to_string(),
                reason: if min_ele_res.is_some_and(|r| r < 90.0) {
                    "Your build is not heavily overcapped on elemental resists — Elemental Weakness will drop you below 75%."
                        .into()
                } else {
                    "Curses players with Elemental Weakness (make sure resists are overcapped or bring curse removal)."
                        .into()
                },
            });
        } else if (low.contains("extra fire damage")
            || low.contains("extra cold damage")
            || low.contains("extra lightning damage")
            || low.contains("extra chaos damage")
            || low.contains("дополнительного урона от огня")
            || low.contains("дополнительного урона от холода")
            || low.contains("дополнительного урона от молнии")
            || low.contains("дополнительного урона хаосом"))
            && (low.contains("monsters") || low.contains("монстр"))
        {
            extra_damage_mods += 1;
            score += 15;
            dangers.push(WaystoneFinding {
                severity: "warning",
                category: "damage",
                mod_text: line.to_string(),
                reason: "Adds extra elemental/chaos damage to monster hits.".into(),
            });
        } else if (low.contains("critical hit chance") || low.contains("шанс крит"))
            && (low.contains("monsters") || low.contains("монстр"))
        {
            has_crit_chance = true;
            score += 15;
            dangers.push(WaystoneFinding {
                severity: "warning",
                category: "crit",
                mod_text: line.to_string(),
                reason: "Monsters crit much more frequently (very dangerous when paired with crit bonus or extra damage)."
                    .into(),
            });
        } else if (low.contains("critical damage bonus") || low.contains("множитель крит"))
            && (low.contains("monsters") || low.contains("монстр"))
        {
            has_crit_bonus = true;
            score += 15;
            dangers.push(WaystoneFinding {
                severity: "warning",
                category: "crit",
                mod_text: line.to_string(),
                reason: "Higher monster critical damage multiplier.".into(),
            });
        } else if low.contains("less recovery rate")
            || low.contains("снижение скорости восстановления")
        {
            score += if is_es_build { 25 } else { 18 };
            dangers.push(WaystoneFinding {
                severity: if is_es_build { "critical" } else { "warning" },
                category: "recovery",
                mod_text: line.to_string(),
                reason: "Severely cuts life regeneration, leech, and Energy Shield recharge rate."
                    .into(),
            });
        } else if (low.contains("additional projectiles") || low.contains("дополнительных снаряд"))
            && (low.contains("monsters") || low.contains("монстр"))
        {
            score += 18;
            dangers.push(WaystoneFinding {
                severity: "warning",
                category: "projectiles",
                mod_text: line.to_string(),
                reason:
                    "Extra monster projectiles can shotgun in tight corridors and Ritual/Breach."
                        .into(),
            });
        } else if low.contains("burning ground")
            || low.contains("chilled ground")
            || low.contains("shocked ground")
            || low.contains("горящая земля")
            || low.contains("охлаждённая земля")
            || low.contains("шокирующая земля")
        {
            score += 12;
            dangers.push(WaystoneFinding {
                severity: "warning",
                category: "ground_effect",
                mod_text: line.to_string(),
                reason: "Ground hazards apply constant DoT, Chill, or Shock (especially punishing for ES recharge)."
                    .into(),
            });
        } else if (low.contains("monsters deal") && low.contains("increased damage"))
            || (low.contains("монстры наносят") && low.contains("увеличенный урон"))
        {
            score += 14;
            dangers.push(WaystoneFinding {
                severity: "warning",
                category: "damage",
                mod_text: line.to_string(),
                reason: "Flat multiplier to all monster damage.".into(),
            });
        } else if (low.contains("monster") && low.contains("elemental resistances"))
            || (low.contains("монстр") && low.contains("сопротивлению стихиям"))
        {
            if is_ele_build {
                score += 10;
            }
            dangers.push(WaystoneFinding {
                severity: if is_ele_build { "warning" } else { "info" },
                category: "dps_brick",
                mod_text: line.to_string(),
                reason: if is_ele_build {
                    "Your elemental build will deal noticeably less DPS without Penetration/Exposure/Curse."
                        .into()
                } else {
                    "Monsters have elevated elemental resistances.".into()
                },
            });
        } else if low.contains("avoid elemental ailments")
            || low.contains("избежать стихийных состояний")
        {
            if is_ailment_build {
                score += 15;
            }
            dangers.push(WaystoneFinding {
                severity: if is_ailment_build { "warning" } else { "info" },
                category: "dps_brick",
                mod_text: line.to_string(),
                reason: if is_ailment_build {
                    "Disrupts Freeze/Shock/Ignite triggers (Heralds / Cast-on) on your build."
                        .into()
                } else {
                    "Monsters resist elemental ailments.".into()
                },
            });
        }
    }

    // Lethal combo escalations
    if extra_damage_mods >= 2 {
        score += 20;
        dangers.push(WaystoneFinding {
            severity: "critical",
            category: "combo",
            mod_text: format!("{}x Extra Damage mods stacked", extra_damage_mods),
            reason: "Multiple 'Gain Extra Damage' mods stack into extreme burst damage.".into(),
        });
    }
    if has_crit_chance && has_crit_bonus {
        score += 15;
        dangers.push(WaystoneFinding {
            severity: "critical",
            category: "combo",
            mod_text: "Monster Crit Chance + Crit Bonus combo".into(),
            reason: "Combined crit chance and crit damage bonus is a classic one-shot rip combo."
                .into(),
        });
    }
    if has_minus_max_res && (has_penetration || extra_damage_mods >= 1) {
        score += 20;
        dangers.push(WaystoneFinding {
            severity: "critical",
            category: "combo",
            mod_text: "Minus Max Res + Elemental Penetration/Extra Damage".into(),
            reason: "Multiplicative elemental lethality — strongly consider skipping or rerolling."
                .into(),
        });
    }

    let danger_score = score.min(100);
    let tablet_info = if is_tablet {
        let mechanic = if raw_low.contains("breach") || raw_low.contains("разлом") {
            "Breach"
        } else if raw_low.contains("ritual") || raw_low.contains("ритуал") {
            "Ritual"
        } else if raw_low.contains("delirium") || raw_low.contains("делириум") {
            "Delirium"
        } else if raw_low.contains("expedition") || raw_low.contains("экспедиц") {
            "Expedition"
        } else if raw_low.contains("overseer")
            || raw_low.contains("boss")
            || raw_low.contains("босс")
        {
            "Overseer / Boss"
        } else {
            "Irradiated / General"
        };
        Some(PrecursorTabletInfo {
            mechanic: mechanic.to_string(),
            maps_in_range: tablet_maps_in_range,
            notable_mods: tablet_notable_mods,
        })
    } else {
        None
    };

    let mut juice_raw: i32 = juice.waystone_drop_chance_pct.unwrap_or(0) / 4
        + juice.item_rarity_pct.unwrap_or(0) / 2
        + juice.item_quantity_pct.unwrap_or(0)
        + juice.pack_size_pct.unwrap_or(0)
        + juice.delirium_pct.unwrap_or(0) / 2;
    if let Some(ref ti) = tablet_info {
        juice_raw += (ti.maps_in_range.unwrap_or(0) as i32) * 3;
        juice_raw += (ti.notable_mods.len() as i32) * 15;
    }
    let juice_score = (juice_raw.max(0) as u32).min(100);

    let verdict = match danger_score {
        0..=19 => "safe",
        20..=44 => "caution",
        45..=69 => "dangerous",
        _ => "rip_reroll",
    };

    let risk_reward = if danger_score <= 25 && juice_score >= 45 {
        "high_value_safe"
    } else if danger_score >= 60 && juice_score < 50 {
        "bad_ratio_reroll"
    } else if danger_score >= 55 && juice_score >= 50 {
        "high_risk_high_reward"
    } else {
        "worth_running"
    };

    let build_context =
        build.map(|b| format!("Level {} {} ({})", b.level, b.class_name, b.ascendancy));

    WaystoneAuditReport {
        kind: if is_tablet {
            "precursor_tablet"
        } else {
            "waystone"
        },
        name: name_lines.join(" — "),
        tier,
        tablet_info,
        is_corrupted,
        danger_score,
        juice_score,
        verdict,
        risk_reward,
        juice,
        dangers,
        build_context,
    }
}

fn strip_any<'a>(line: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    for p in prefixes {
        if let Some(rest) = line.strip_prefix(p) {
            return Some(rest.trim());
        }
    }
    None
}

fn parse_first_u32(s: &str) -> Option<u32> {
    let digits: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn parse_first_i32(s: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            let neg = i > 0 && bytes[i - 1] == b'-';
            let digits: String = s[i..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = digits.parse::<i32>() {
                return Some(if neg { -v } else { v });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_waystone_detects_lethal_combo_and_juice() {
        let raw = "\
Item Class: Waystones
Rarity: Rare
Blighted Path
Waystone (Tier 15)
--------
Waystone Tier: 15
Waystone Drop Chance: +210%
--------
-12% maximum Player Resistances
Monsters Penetrate 15% Elemental Resistances
Monsters gain 35% of Damage as Extra Lightning Damage
Monsters have +300% increased Critical Hit Chance
+40% to Monster Critical Damage Bonus
65% increased Rarity of Items found in this Area
--------
Corrupted
";
        let report = analyze_waystone(raw, None);
        assert_eq!(report.tier, Some(15));
        assert!(report.is_corrupted);
        assert_eq!(report.juice.waystone_drop_chance_pct, Some(210));
        assert_eq!(report.juice.item_rarity_pct, Some(65));
        assert_eq!(report.verdict, "rip_reroll");
        assert!(report.danger_score >= 70);
        assert!(report.dangers.iter().any(|d| d.category == "combo"));
    }

    #[test]
    fn audit_waystone_marks_clean_map_safe() {
        let raw = "\
Item Class: Waystones
Rarity: Magic
Waystone (Tier 10)
--------
Waystone Tier: 10
Waystone Drop Chance: +60%
--------
25% increased Pack Size
30% increased Rarity of Items found in this Area
";
        let report = analyze_waystone(raw, None);
        assert_eq!(report.verdict, "safe");
        assert_eq!(report.danger_score, 0);
        assert_eq!(report.juice.pack_size_pct, Some(25));
        assert!(report.juice_score > 0);
        assert_eq!(report.risk_reward, "high_value_safe");
    }

    #[test]
    fn audit_waystone_recognizes_precursor_tablet() {
        let raw = "\
Item Class: Tablet
Rarity: Magic
Bountiful Breach Precursor Tablet of the Horde
--------
8 Maps in Range are affected by Breach
7% increased Quantity of Items found in your Maps
18% increased Rarity of Items found in your Maps
";
        let report = analyze_waystone(raw, None);
        assert_eq!(report.kind, "precursor_tablet");
        let ti = report.tablet_info.expect("tablet info");
        assert_eq!(ti.mechanic, "Breach");
        assert_eq!(ti.maps_in_range, Some(8));
        assert_eq!(ti.notable_mods.len(), 2);
        assert!(report.juice_score >= 50);
    }
}
