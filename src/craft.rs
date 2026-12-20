use crate::api::{fetch_poe2_economy, resolve_active_league};
use crate::clipboard::read_clipboard_text;
use crate::item::{ParsedItem, parse_poe2_item};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct CraftAdviceReport {
    pub league: String,
    pub goal: String,
    pub verdict: &'static str, // "craft_worthy" | "quick_upgrade_only" | "do_not_invest" | "already_finished"
    pub item_summary: CraftItemSummary,
    pub steps: Vec<CraftStep>,
    pub recommended_runes: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub currency_prices: BTreeMap<String, Value>,
}

#[derive(Debug, Serialize)]
pub struct CraftItemSummary {
    pub name: String,
    pub item_class: Option<String>,
    pub rarity: String,
    pub item_level: Option<u32>,
    pub quality: u32,
    pub sockets_count: usize,
    pub mod_count: usize,
    pub estimated_open_affixes: usize,
    pub is_corrupted: bool,
}

#[derive(Debug, Serialize)]
pub struct CraftStep {
    pub step: usize,
    pub action: String,
    pub currency: String,
    pub reason: String,
    pub risk: &'static str, // "none" | "low" | "medium" | "high"
}

pub fn advise_craft(
    explicit_text: Option<&str>,
    goal: Option<&str>,
    league: Option<&str>,
) -> Result<CraftAdviceReport, String> {
    let raw = match explicit_text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => t.to_string(),
        None => read_clipboard_text()?,
    };
    if raw.trim().is_empty() {
        return Err("No item text provided and clipboard is empty.".into());
    }

    let resolved_league = resolve_active_league(league);
    let parsed = parse_poe2_item(&raw);
    let resolved_goal = goal
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("auto");

    let mut report = build_craft_advice(&parsed, &raw, resolved_goal, &resolved_league);

    // Best-effort live currency price snapshot (cached 5 min)
    if let Ok(econ) = fetch_poe2_economy(&resolved_league, "Currency", None) {
        report.currency_prices = extract_craft_currency_prices(&econ);
    }

    Ok(report)
}

pub(crate) fn build_craft_advice(
    parsed: &ParsedItem,
    raw: &str,
    goal: &str,
    league: &str,
) -> CraftAdviceReport {
    let raw_low = raw.to_lowercase();
    let is_corrupted = raw_low.contains("\ncorrupted")
        || raw_low.ends_with("corrupted")
        || raw_low.contains("осквернено");

    let rarity = parsed
        .rarity
        .clone()
        .unwrap_or_else(|| "Unknown".to_string());
    let rarity_low = rarity.to_lowercase();
    let is_normal = rarity_low.contains("normal") || rarity_low.contains("обычн");
    let is_magic = rarity_low.contains("magic") || rarity_low.contains("волшебн");
    let is_rare = rarity_low.contains("rare") || rarity_low.contains("редк");
    let is_unique = rarity_low.contains("unique") || rarity_low.contains("уникальн");

    let quality = parsed.quality.unwrap_or(0);
    let sockets_count = parsed
        .sockets
        .as_deref()
        .map(|s| s.chars().filter(|c| c.is_ascii_alphabetic()).count())
        .unwrap_or(0);

    let mod_count = parsed.mods.len();
    let estimated_open_affixes = if is_rare {
        6usize.saturating_sub(mod_count)
    } else if is_magic {
        2usize.saturating_sub(mod_count)
    } else if is_normal {
        6
    } else {
        0
    };

    let ilvl = parsed.item_level;
    let is_weapon = parsed.weapon_dps.is_some();
    let is_armour = parsed.defenses.is_some() && !is_weapon;
    let max_sockets = expected_max_sockets(parsed);

    let mut steps: Vec<CraftStep> = Vec::new();
    let mut add_step = |action: &str, currency: &str, reason: &str, risk: &'static str| {
        steps.push(CraftStep {
            step: steps.len() + 1,
            action: action.to_string(),
            currency: currency.to_string(),
            reason: reason.to_string(),
            risk,
        });
    };

    let verdict = if is_corrupted {
        add_step(
            "Do not craft further",
            "None",
            "Item is Corrupted — currency cannot modify it (only socketed runes can be replaced in PoE 2).",
            "none",
        );
        "already_finished"
    } else if is_unique {
        if quality < 20 && (is_weapon || is_armour) {
            let mat = if is_weapon {
                "Blacksmith's Whetstone"
            } else {
                "Armourer's Scrap"
            };
            add_step(
                "Raise quality to 20%",
                mat,
                "Free multiplicative scaling on weapon physical damage or base armour/evasion/ES.",
                "none",
            );
        }
        if max_sockets > 0 && sockets_count < max_sockets {
            add_step(
                "Add rune sockets",
                "Artificer's Orb",
                &format!(
                    "Item has {}/{} rune sockets; adding sockets is deterministic and safe.",
                    sockets_count, max_sockets
                ),
                "none",
            );
        }
        add_step(
            "Optional endgame Vaal gamble",
            "Vaal Orb",
            "Can add an extra socket, corruption implicit, or reroll ranges — only Vaal if you can afford a replacement.",
            "high",
        );
        "quick_upgrade_only"
    } else if ilvl.is_some_and(|l| l < 55) {
        if is_normal {
            add_step(
                "Quick campaign upgrade only",
                "Orb of Transmutation + Orb of Augmentation",
                "Low item level base — spend only cheap campaign orbs, save Exalted Orbs for ilvl 65+ bases.",
                "none",
            );
        } else if is_magic {
            add_step(
                "Optional Regal if base has 2 strong rolls",
                "Regal Orb",
                "Only upgrade if both current mods directly fit your build; otherwise save currency for higher ilvl.",
                "low",
            );
        } else {
            add_step(
                "Use as-is or socket a cheap rune",
                "Runes / Artificer's Orb",
                "Item level is below endgame tier — avoid heavy Exalted/Omen investment.",
                "none",
            );
        }
        "do_not_invest"
    } else {
        // Endgame-tier craftable base (ilvl >= 55 or unknown)
        if quality < 20 && (is_weapon || is_armour) {
            let mat = if is_weapon {
                "Blacksmith's Whetstone"
            } else {
                "Armourer's Scrap"
            };
            add_step(
                "Quality to 20% first",
                mat,
                "Maximizes base weapon physical damage or armour/evasion/ES before investing further.",
                "none",
            );
        }

        if max_sockets > 0 && sockets_count < max_sockets {
            add_step(
                "Max out rune sockets",
                "Artificer's Orb",
                &format!(
                    "Currently {}/{} sockets. Deterministic power boost via Runes or Soul Cores.",
                    sockets_count, max_sockets
                ),
                "none",
            );
        }

        if is_normal {
            add_step(
                "Start with targeted Essence or Transmute + Augment",
                "Essence (or Transmutation + Augmentation)",
                "An Essence guarantees a target mod (Life, Speed, Fire/Cold/Lightning, Physical) when upgrading Normal -> Magic.",
                "none",
            );
            add_step(
                "Upgrade Magic -> Rare",
                "Greater Essence or Regal Orb",
                "Use Greater Essence if you want a second guaranteed mod tag; otherwise Regal Orb.",
                "low",
            );
        } else if is_magic {
            if estimated_open_affixes > 0 {
                add_step(
                    "Fill second Magic affix",
                    "Orb of Augmentation",
                    "Always Augment before Regaling so you see both rolls before committing.",
                    "none",
                );
            }
            add_step(
                "Promote to Rare",
                "Greater Essence or Regal Orb",
                "Adds a 3rd affix and unlocks Exalted Orb slamming.",
                "low",
            );
        } else if is_rare {
            if estimated_open_affixes > 0 {
                add_step(
                    &format!("Fill open affix slot(s) (~{} open)", estimated_open_affixes),
                    "Exalted Orb (optionally + Omen of Sinistral/Dextral Exaltation)",
                    "Slamming Exalted Orbs is the core PoE 2 crafting step; pair with Sinistral (prefix) or Dextral (suffix) Omen if targeting a specific side.",
                    "low",
                );
            } else {
                add_step(
                    "Targeted mod swap (only for high-value bases)",
                    "Omen of Whittling + Chaos Orb",
                    "All 6 affix slots appear full. Omen of Whittling removes the lowest-level mod deterministically before rolling a new one.",
                    "medium",
                );
            }
        }

        if is_rare && estimated_open_affixes == 0 {
            "already_finished"
        } else {
            "craft_worthy"
        }
    };

    let recommended_runes = recommend_runes(parsed, goal);

    CraftAdviceReport {
        league: league.to_string(),
        goal: goal.to_string(),
        verdict,
        item_summary: CraftItemSummary {
            name: parsed.name.join(" — "),
            item_class: parsed.item_class.clone(),
            rarity,
            item_level: ilvl,
            quality,
            sockets_count,
            mod_count,
            estimated_open_affixes,
            is_corrupted,
        },
        steps,
        recommended_runes,
        currency_prices: BTreeMap::new(),
    }
}

fn expected_max_sockets(parsed: &ParsedItem) -> usize {
    let cls = parsed.item_class.as_deref().unwrap_or("").to_lowercase();
    if cls.contains("ring")
        || cls.contains("amulet")
        || cls.contains("belt")
        || cls.contains("quiver")
        || cls.contains("flask")
        || cls.contains("charm")
        || cls.contains("jewel")
    {
        return 0;
    }
    if cls.contains("body")
        || cls.contains("bow")
        || cls.contains("crossbow")
        || cls.contains("staff")
        || cls.contains("two hand")
        || cls.contains("доспех")
        || cls.contains("лук")
        || cls.contains("арбалет")
        || cls.contains("посох")
    {
        2
    } else if parsed.weapon_dps.is_some() || parsed.defenses.is_some() {
        1
    } else {
        0
    }
}

fn recommend_runes(parsed: &ParsedItem, goal: &str) -> Vec<String> {
    let g = goal.to_lowercase();
    if parsed.weapon_dps.is_some() {
        if g.contains("ele") || g.contains("lightning") {
            vec![
                "Storm Rune (+Lightning Damage)".into(),
                "Soul Core of Azcapa / Citaqualotl (for endgame elemental scaling)".into(),
            ]
        } else {
            vec![
                "Iron Rune (+20% increased Physical Damage)".into(),
                "Storm / Glacial / Desert Rune (if scaling elemental weapon damage)".into(),
            ]
        }
    } else if parsed.defenses.is_some() {
        if g.contains("es") {
            vec![
                "Iron Rune (+20% Armour/Evasion/Energy Shield)".into(),
                "Mind Rune (+Maximum Mana) or Resist Runes to cap 75%".into(),
            ]
        } else {
            vec![
                "Desert / Glacial / Storm Rune (+12% Fire/Cold/Lightning Resistance to cap 75%)"
                    .into(),
                "Body Rune (+25 Maximum Life) or Soul Core of Tacati (+7% Chaos Resistance)".into(),
            ]
        }
    } else {
        Vec::new()
    }
}

fn extract_craft_currency_prices(econ: &Value) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let targets = [
        "exalted",
        "divine",
        "chaos",
        "regal",
        "vaal",
        "artificer",
        "annulment",
    ];
    let items: std::collections::HashMap<String, String> = econ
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

    if let Some(lines) = econ.get("lines").and_then(Value::as_array) {
        for line in lines {
            let id = line.get("id").and_then(Value::as_str).unwrap_or("");
            let name = items
                .get(id)
                .map(String::as_str)
                .or_else(|| line.get("currencyTypeName").and_then(Value::as_str))
                .unwrap_or(id);
            let low = name.to_lowercase();
            if targets.iter().any(|t| low.contains(t))
                && let Some(val) = line
                    .get("primaryValue")
                    .or_else(|| line.get("chaosEquivalent"))
            {
                out.insert(name.to_string(), val.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn craft_advisor_recommends_quality_sockets_and_exalt_on_open_rare() {
        let raw = "\
Item Class: Bows
Rarity: Rare
Storm Song
Expert Dualstring Bow
--------
Physical Damage: 120-210
Attacks per Second: 1.50
--------
Item Level: 80
--------
+2 to Level of all Projectile Skills
110% increased Physical Damage
Adds 15 to 30 Physical Damage
";
        let parsed = parse_poe2_item(raw);
        let report = build_craft_advice(&parsed, raw, "phys_dps", "Standard");

        assert_eq!(report.verdict, "craft_worthy");
        assert_eq!(report.item_summary.estimated_open_affixes, 3);
        assert!(
            report
                .steps
                .iter()
                .any(|s| s.currency.contains("Whetstone"))
        );
        assert!(
            report
                .steps
                .iter()
                .any(|s| s.currency.contains("Artificer"))
        );
        assert!(report.steps.iter().any(|s| s.currency.contains("Exalted")));
    }

    #[test]
    fn craft_advisor_stops_on_corrupted_item() {
        let raw = "\
Item Class: Boots
Rarity: Rare
Wind Stride
--------
Item Level: 75
--------
+80 to maximum Life
--------
Corrupted
";
        let parsed = parse_poe2_item(raw);
        let report = build_craft_advice(&parsed, raw, "auto", "Standard");
        assert_eq!(report.verdict, "already_finished");
        assert!(report.item_summary.is_corrupted);
    }
}
