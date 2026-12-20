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
    pub economics: CraftEconomics,
    pub steps: Vec<CraftStep>,
    pub recommended_runes: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub currency_prices: BTreeMap<String, Value>,
}

#[derive(Debug, Serialize)]
pub struct CraftEconomics {
    pub ilvl_tier_status: String,
    pub estimated_exalted_cost: u32,
    pub craft_vs_buy_hint: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_prefixes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_suffixes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_roll_perfection_pct: Option<f64>,
    pub is_corrupted: bool,
}

#[derive(Debug, Serialize)]
pub struct CraftValidationReport {
    pub is_valid: bool,
    pub blocked_count: usize,
    pub warning_count: usize,
    pub issues: Vec<CraftValidationIssue>,
}

#[derive(Debug, Serialize)]
pub struct CraftValidationIssue {
    pub step_index: usize,
    pub step_text: String,
    pub severity: &'static str, // "blocked" | "warning"
    pub rule: &'static str,
    pub message: String,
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
    let (open_prefixes, open_suffixes, estimated_open_affixes) =
        if let Some(ref adv) = parsed.advanced_mods {
            (
                Some(adv.open_prefixes),
                Some(adv.open_suffixes),
                adv.open_prefixes + adv.open_suffixes,
            )
        } else if is_rare {
            (None, None, 6usize.saturating_sub(mod_count))
        } else if is_magic {
            (None, None, 2usize.saturating_sub(mod_count))
        } else if is_normal {
            (None, None, 6)
        } else {
            (None, None, 0)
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
                match (open_prefixes, open_suffixes) {
                    (Some(op), Some(0)) if op > 0 => {
                        add_step(
                            &format!("Slam guaranteed Prefix ({} open, Suffixes full)", op),
                            "Exalted Orb (no Sinistral Omen needed)",
                            "All 3 Suffixes are full, so an Exalted Orb is guaranteed to roll a Prefix.",
                            "low",
                        );
                    }
                    (Some(0), Some(os)) if os > 0 => {
                        add_step(
                            &format!("Slam guaranteed Suffix ({} open, Prefixes full)", os),
                            "Exalted Orb (no Dextral Omen needed)",
                            "All 3 Prefixes are full, so an Exalted Orb is guaranteed to roll a Suffix.",
                            "low",
                        );
                    }
                    (Some(op), Some(os)) => {
                        add_step(
                            &format!("Fill open affixes ({} open Prefix, {} open Suffix)", op, os),
                            "Exalted Orb (+ Omen of Sinistral/Dextral Exaltation to target side)",
                            "Exact affix slots parsed from Ctrl+Alt+C. Pair Exalted Orb with Sinistral (prefix) or Dextral (suffix) Omen if targeting one side.",
                            "low",
                        );
                    }
                    _ => {
                        add_step(
                            &format!("Fill open affix slot(s) (~{} open)", estimated_open_affixes),
                            "Exalted Orb (optionally + Omen of Sinistral/Dextral Exaltation)",
                            "Slamming Exalted Orbs is the core PoE 2 crafting step; copy with Ctrl+Alt+C for exact prefix/suffix counts.",
                            "low",
                        );
                    }
                }
            } else {
                add_step(
                    "Targeted mod swap (only for high-value bases)",
                    "Omen of Whittling + Chaos Orb",
                    "All 6 affix slots appear full. Omen of Whittling removes the lowest-required-level mod before rolling a new one (verify which mod has the lowest level requirement first!).",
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
    let economics = compute_craft_economics(
        parsed,
        ilvl,
        estimated_open_affixes,
        is_corrupted,
        is_unique,
    );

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
            open_prefixes,
            open_suffixes,
            avg_roll_perfection_pct: parsed
                .advanced_mods
                .as_ref()
                .and_then(|a| a.avg_roll_perfection_pct),
            is_corrupted,
        },
        economics,
        steps,
        recommended_runes,
        currency_prices: BTreeMap::new(),
    }
}

fn compute_craft_economics(
    parsed: &ParsedItem,
    ilvl: Option<u32>,
    open_affixes: usize,
    is_corrupted: bool,
    is_unique: bool,
) -> CraftEconomics {
    let cls = parsed.item_class.as_deref().unwrap_or("").to_lowercase();
    let (target_ilvl, breakpoint_desc) = if cls.contains("boot") || cls.contains("сапог") {
        (82, "ilvl 82+ unlocks 35% Movement Speed (ilvl 65+ for 30%)")
    } else if parsed.weapon_dps.is_some() {
        (
            82,
            "ilvl 82+ unlocks top T1 Weapon Phys/Ele & +Skill Level tiers",
        )
    } else if cls.contains("amulet") || cls.contains("амулет") {
        (
            79,
            "ilvl 79+ unlocks +3 to Level of Skills and top T1 Life/Res",
        )
    } else {
        (
            81,
            "ilvl 81+ unlocks top T1 Life, ES, and 41-45% Resistance tiers",
        )
    };

    let ilvl_tier_status = match ilvl {
        Some(l) if l >= target_ilvl => format!(
            "T1-capable (ilvl {} >= {} — {})",
            l, target_ilvl, breakpoint_desc
        ),
        Some(l) if l >= 65 => format!(
            "Mid-endgame base (ilvl {} < {} — {})",
            l, target_ilvl, breakpoint_desc
        ),
        Some(l) => format!("Campaign/low base (ilvl {} — avoid heavy investment)", l),
        None => format!("Unknown ilvl ({})", breakpoint_desc),
    };

    let (estimated_exalted_cost, craft_vs_buy_hint) = if is_corrupted {
        (
            0,
            "Corrupted item — no currency cost; replace via Trade2 if needed.".into(),
        )
    } else if is_unique {
        (
            2,
            "Only spend Whetstones/Scraps/Artificer's Orbs (~1-2 Exalted equivalent).".into(),
        )
    } else if ilvl.is_some_and(|l| l < 55) {
        (1, "Low ilvl base — do not spend Exalted Orbs; buy a ready-made upgrade for 1-5 Exalted on Trade2.".into())
    } else if open_affixes > 0 {
        let est = (open_affixes as u32).max(1) + 1;
        (
            est,
            format!(
                "Finishing {} open affix(es) via Exalted slams costs ~{} Exalted. If the base lacks 2+ strong existing mods, compare against `search_trade` before slamming.",
                open_affixes, est
            ),
        )
    } else {
        (
            40,
            "All 6 affixes full — Omen of Whittling + Chaos swaps are expensive (~30-60+ Exalted per try); usually cheaper to buy a better item via `search_trade` unless this is a T1 endgame base.".into(),
        )
    };

    CraftEconomics {
        ilvl_tier_status,
        estimated_exalted_cost,
        craft_vs_buy_hint,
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

pub fn validate_craft_plan(
    steps: &[String],
    explicit_item_text: Option<&str>,
) -> Result<CraftValidationReport, String> {
    if steps.is_empty() {
        return Err("Provide at least one crafting step in `steps`.".into());
    }
    let parsed_item = explicit_item_text
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|t| (parse_poe2_item(t), t.to_lowercase()));

    Ok(run_craft_validation(steps, parsed_item.as_ref()))
}

pub(crate) fn run_craft_validation(
    steps: &[String],
    item: Option<&(ParsedItem, String)>,
) -> CraftValidationReport {
    let mut issues = Vec::new();

    let is_corrupted = item.is_some_and(|(_, raw)| {
        raw.contains("\ncorrupted") || raw.ends_with("corrupted") || raw.contains("осквернено")
    });
    let rarity = item
        .and_then(|(p, _)| p.rarity.as_deref())
        .unwrap_or("")
        .to_lowercase();
    let is_rare = rarity.contains("rare") || rarity.contains("редк");
    let is_normal = rarity.contains("normal") || rarity.contains("обычн");
    let adv = item.and_then(|(p, _)| p.advanced_mods.as_ref());

    const POE1_HALLUCINATIONS: &[(&str, &str)] = &[
        (
            "alteration",
            "Orb of Alteration does NOT exist in Path of Exile 2.",
        ),
        (
            "alt-spam",
            "Alt-spamming is a PoE 1 mechanic and does not exist in PoE 2.",
        ),
        (
            "scouring",
            "Orb of Scouring does NOT exist in Path of Exile 2 (items cannot be scoured back to Normal).",
        ),
        (
            "crafting bench",
            "The PoE 1 Crafting Bench does NOT exist in PoE 2 (use Runes / Soul Cores in sockets instead).",
        ),
        (
            "bench craft",
            "The PoE 1 Crafting Bench does NOT exist in PoE 2.",
        ),
        (
            "prefixes cannot be changed",
            "PoE 1 Metacrafting ('Prefixes Cannot Be Changed') does NOT exist in PoE 2; use Omens instead.",
        ),
        (
            "suffixes cannot be changed",
            "PoE 1 Metacrafting ('Suffixes Cannot Be Changed') does NOT exist in PoE 2; use Omens instead.",
        ),
        (
            "harvest",
            "Harvest bench reforging is a PoE 1 mechanic and does not exist in PoE 2.",
        ),
        ("fossil", "Delve Fossils/Resonators do not exist in PoE 2."),
        (
            "aisling",
            "Aisling / Veiled Orb crafting is a PoE 1 mechanic.",
        ),
        ("veiled orb", "Veiled Orb is a PoE 1 mechanic."),
        (
            "orb of fusing",
            "Orb of Fusing does not exist in PoE 2 (skill sockets are on Gems, item sockets use Artificer's Orb).",
        ),
        ("chromatic orb", "Chromatic Orb does not exist in PoE 2."),
    ];

    for (idx, step) in steps.iter().enumerate() {
        let low = step.to_lowercase();
        let step_num = idx + 1;

        for &(needle, msg) in POE1_HALLUCINATIONS {
            if low.contains(needle) {
                issues.push(CraftValidationIssue {
                    step_index: step_num,
                    step_text: step.clone(),
                    severity: "blocked",
                    rule: "poe1_mechanic_not_in_poe2",
                    message: msg.to_string(),
                });
            }
        }

        if is_corrupted && !low.contains("rune") && !low.contains("soul core") {
            issues.push(CraftValidationIssue {
                step_index: step_num,
                step_text: step.clone(),
                severity: "blocked",
                rule: "corrupted_item",
                message: "Item is Corrupted — currency cannot modify it (only socketed runes can be replaced in PoE 2).".into(),
            });
        }

        if is_rare && (low.contains("transmut") || low.contains("augment")) {
            issues.push(CraftValidationIssue {
                step_index: step_num,
                step_text: step.clone(),
                severity: "blocked",
                rule: "wrong_rarity_for_orb",
                message: "Transmutation/Augmentation Orbs only work on Normal/Magic items, not Rare items.".into(),
            });
        }

        if is_rare && low.contains("essence") && !low.contains("greater") {
            issues.push(CraftValidationIssue {
                step_index: step_num,
                step_text: step.clone(),
                severity: "blocked",
                rule: "essence_on_rare",
                message: "In PoE 2, regular Essences only upgrade Normal -> Magic (and Greater Essences upgrade Magic -> Rare); they cannot reroll a Rare item.".into(),
            });
        }

        if (is_normal || is_rare) && low.contains("regal") {
            issues.push(CraftValidationIssue {
                step_index: step_num,
                step_text: step.clone(),
                severity: "blocked",
                rule: "regal_wrong_rarity",
                message: "Regal Orb only upgrades Magic -> Rare items.".into(),
            });
        }

        if let Some(a) = adv {
            if low.contains("exalt") && a.open_prefixes == 0 && a.open_suffixes == 0 {
                issues.push(CraftValidationIssue {
                    step_index: step_num,
                    step_text: step.clone(),
                    severity: "blocked",
                    rule: "no_open_affixes",
                    message: "Item already has 3/3 Prefixes and 3/3 Suffixes — cannot Exalt without removing a mod first.".into(),
                });
            }
            if low.contains("sinistral exalt") && a.open_prefixes == 0 {
                issues.push(CraftValidationIssue {
                    step_index: step_num,
                    step_text: step.clone(),
                    severity: "blocked",
                    rule: "prefixes_full",
                    message: "Prefixes are already full (3/3) — Omen of Sinistral Exaltation cannot add a Prefix.".into(),
                });
            }
            if low.contains("dextral exalt") && a.open_suffixes == 0 {
                issues.push(CraftValidationIssue {
                    step_index: step_num,
                    step_text: step.clone(),
                    severity: "blocked",
                    rule: "suffixes_full",
                    message: "Suffixes are already full (3/3) — Omen of Dextral Exaltation cannot add a Suffix.".into(),
                });
            }
        }

        if low.contains("whittling") {
            issues.push(CraftValidationIssue {
                step_index: step_num,
                step_text: step.clone(),
                severity: "warning",
                rule: "whittling_level_check",
                message: "Omen of Whittling targets the modifier with the LOWEST required item level — double-check in-game highlight before clicking Chaos Orb.".into(),
            });
        }

        if low.contains("vaal") {
            issues.push(CraftValidationIssue {
                step_index: step_num,
                step_text: step.clone(),
                severity: "warning",
                rule: "vaal_irreversible",
                message: "Vaal Orb permanently corrupts the item and can brick key modifiers — only use as a final step if replaceable.".into(),
            });
        }
    }

    let blocked_count = issues.iter().filter(|i| i.severity == "blocked").count();
    let warning_count = issues.iter().filter(|i| i.severity == "warning").count();

    CraftValidationReport {
        is_valid: blocked_count == 0,
        blocked_count,
        warning_count,
        issues,
    }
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

    #[test]
    fn validate_craft_plan_blocks_poe1_hallucinations_and_full_prefixes() {
        let item_raw = "\
Item Class: Boots
Rarity: Rare
Wind Stride
--------
{ Prefix Modifier \"A\" (Tier: 1) }
+75 to maximum Life
{ Prefix Modifier \"B\" (Tier: 1) }
30% increased Movement Speed
{ Prefix Modifier \"C\" (Tier: 1) }
+40 to Evasion Rating
{ Suffix Modifier \"D\" (Tier: 1) }
+40% to Fire Resistance
";
        let steps = vec![
            "Alt-spam until T1 Life".into(),
            "Craft Prefixes Cannot Be Changed on Crafting Bench".into(),
            "Use Omen of Sinistral Exaltation + Exalted Orb".into(),
            "Use Omen of Whittling + Chaos Orb".into(),
        ];
        let report = validate_craft_plan(&steps, Some(item_raw)).unwrap();
        assert!(!report.is_valid);
        assert!(report.blocked_count >= 3);
        assert!(report.warning_count >= 1);
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.rule == "poe1_mechanic_not_in_poe2")
        );
        assert!(report.issues.iter().any(|i| i.rule == "prefixes_full"));
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.rule == "whittling_level_check")
        );
    }
}
