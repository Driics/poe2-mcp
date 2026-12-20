use crate::api::fetch_poe2_economy;
use crate::item::{ParsedItem, parse_poe2_item};
use crate::pob::decode_pob2;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Serialize)]
pub struct ClipboardPriceReport {
    pub parsed: ParsedItem,
    pub query: String,
    pub league: String,
    pub category: String,
    pub economy_matches: Value,
}

#[derive(Debug, Serialize)]
pub struct ClipboardItemReport {
    pub parsed: ParsedItem,
    pub comparison: Option<ItemComparison>,
}

#[derive(Debug, Serialize)]
pub struct ItemComparison {
    pub compared_slot: String,
    pub equipped_item: ParsedItem,
    pub total_dps_delta: Option<f64>,
    pub total_dps_pct: Option<f64>,
    pub phys_dps_delta: Option<f64>,
    pub ele_dps_delta: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defense_deltas: Option<DefenseDeltas>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_deltas: Option<ModDeltas>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ModDeltas {
    pub life_delta: i32,
    pub mana_delta: i32,
    pub spirit_delta: i32,
    pub skill_levels_delta: i32,
    pub item_rarity_delta: i32,
    pub attack_cast_speed_delta: i32,
    pub crit_bonus_delta: i32,
    pub fire_res_delta: i32,
    pub cold_res_delta: i32,
    pub lightning_res_delta: i32,
    pub chaos_res_delta: i32,
    pub total_ele_res_delta: i32,
    pub movement_speed_delta: i32,
    pub str_delta: i32,
    pub dex_delta: i32,
    pub int_delta: i32,
}

#[derive(Debug, Serialize)]
pub struct DefenseDeltas {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armour_delta: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evasion_delta: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_shield_delta: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spirit_delta: Option<i64>,
}

pub fn read_clipboard_text() -> Result<String, String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|e| format!("Failed to initialize OS clipboard: {}", e))?;
    clipboard.get_text().map_err(|e| {
        format!(
            "Failed to read OS clipboard (is it empty or non-text?): {}",
            e
        )
    })
}

pub fn read_and_parse_clipboard(
    compare_pob: Option<&str>,
    compare_slot: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<ClipboardItemReport, String> {
    let raw = read_clipboard_text()?;
    if raw.trim().is_empty() {
        return Err("Clipboard is empty. Hover an item in PoE 2 and press Ctrl+C first.".into());
    }
    let parsed = parse_poe2_item(&raw);

    let comparison = if compare_pob.is_some() || compare_slot.is_some() {
        let build = decode_pob2(compare_pob, builds_dir_env)?;
        let target_slot = compare_slot
            .map(str::to_string)
            .or_else(|| guess_slot_from_item(&parsed))
            .unwrap_or_else(|| "Weapon 1".to_string());

        let eq = build
            .equipped_items
            .iter()
            .find(|it| it.slot.eq_ignore_ascii_case(&target_slot));

        eq.map(|equipped| {
            let eq_raw = equipped.lines.join("\n");
            let eq_parsed = parse_poe2_item(&eq_raw);

            let (total_dps_delta, total_dps_pct, phys_dps_delta, ele_dps_delta) =
                match (&parsed.weapon_dps, &eq_parsed.weapon_dps) {
                    (Some(new_w), Some(old_w)) => {
                        let d_tot = round1(new_w.total_dps - old_w.total_dps);
                        let pct = if old_w.total_dps > 0.0 {
                            Some(round1((d_tot / old_w.total_dps) * 100.0))
                        } else {
                            None
                        };
                        (
                            Some(d_tot),
                            pct,
                            Some(round1(new_w.phys_dps - old_w.phys_dps)),
                            Some(round1(new_w.ele_dps - old_w.ele_dps)),
                        )
                    }
                    _ => (None, None, None, None),
                };

            let defense_deltas =
                compute_defense_deltas(parsed.defenses.as_ref(), eq_parsed.defenses.as_ref());
            let mod_deltas =
                compute_mod_deltas(parsed.mod_summary.as_ref(), eq_parsed.mod_summary.as_ref());
            let warnings =
                compute_upgrade_warnings(&equipped.slot, mod_deltas.as_ref(), &build.stats);

            ItemComparison {
                compared_slot: equipped.slot.clone(),
                equipped_item: eq_parsed,
                total_dps_delta,
                total_dps_pct,
                phys_dps_delta,
                ele_dps_delta,
                defense_deltas,
                mod_deltas,
                warnings,
            }
        })
    } else {
        None
    };

    Ok(ClipboardItemReport { parsed, comparison })
}

pub fn price_check_clipboard(
    league: &str,
    explicit_category: Option<&str>,
) -> Result<ClipboardPriceReport, String> {
    let raw = read_clipboard_text()?;
    if raw.trim().is_empty() {
        return Err(
            "Clipboard is empty. Hover an item/currency in PoE 2 and press Ctrl+C first.".into(),
        );
    }
    let parsed = parse_poe2_item(&raw);
    let raw_query = parsed.name.first().cloned().unwrap_or_default();
    if raw_query.is_empty() {
        return Err("Could not detect item name from clipboard text.".into());
    }
    let query = translate_ru_economy_name(&raw_query);

    let category = explicit_category
        .map(str::to_string)
        .unwrap_or_else(|| guess_economy_category(&parsed));

    let economy_matches = fetch_poe2_economy(league, &category, Some(&query))?;

    Ok(ClipboardPriceReport {
        parsed,
        query,
        league: league.to_string(),
        category,
        economy_matches,
    })
}

fn guess_economy_category(item: &ParsedItem) -> String {
    let cls = item.item_class.as_deref().unwrap_or("").to_lowercase();
    let name = item.name.join(" ").to_lowercase();
    let hay = format!("{} {}", cls, name);

    if hay.contains("rune") || hay.contains("руна") || hay.contains("soul core") {
        "Runes".into()
    } else if hay.contains("essence") || hay.contains("сущност") || hay.contains("эссенц")
    {
        "Essences".into()
    } else if hay.contains("fragment") || hay.contains("фрагмент") || hay.contains("tablet")
    {
        "Fragments".into()
    } else if hay.contains("omen") || hay.contains("знамен") {
        "Ritual".into()
    } else {
        "Currency".into()
    }
}

pub(crate) fn guess_slot_from_item(item: &ParsedItem) -> Option<String> {
    let cls = item.item_class.as_deref().unwrap_or("").to_lowercase();
    let joined_name = item.name.join(" ").to_lowercase();
    let hay = format!("{} {}", cls, joined_name);

    if hay.contains("quiver")
        || hay.contains("колчан")
        || hay.contains("shield")
        || hay.contains("щит")
        || hay.contains("focus")
        || hay.contains("фокус")
        || hay.contains("buckler")
        || hay.contains("баклер")
    {
        Some("Weapon 2".into())
    } else if item.weapon_dps.is_some()
        || hay.contains("bow")
        || hay.contains("лук")
        || hay.contains("crossbow")
        || hay.contains("арбалет")
        || hay.contains("quarterstaff")
        || hay.contains("staff")
        || hay.contains("посох")
        || hay.contains("wand")
        || hay.contains("жезл")
        || hay.contains("sceptre")
        || hay.contains("скипетр")
        || hay.contains("mace")
        || hay.contains("булав")
        || hay.contains("sword")
        || hay.contains("меч")
        || hay.contains("axe")
        || hay.contains("топор")
        || hay.contains("dagger")
        || hay.contains("кинжал")
        || hay.contains("claw")
        || hay.contains("когт")
        || hay.contains("spear")
        || hay.contains("копь")
        || hay.contains("flail")
        || hay.contains("цеп")
    {
        Some("Weapon 1".into())
    } else if hay.contains("boot")
        || hay.contains("сапог")
        || hay.contains("ботинк")
        || hay.contains("сабатон")
    {
        Some("Boots".into())
    } else if hay.contains("glove") || hay.contains("перчатк") || hay.contains("манжет")
    {
        Some("Gloves".into())
    } else if hay.contains("helmet") || hay.contains("шлем") || hay.contains("капюшон") {
        Some("Helmet".into())
    } else if hay.contains("body") || hay.contains("доспех") || hay.contains("кожанк") {
        Some("Body Armour".into())
    } else if hay.contains("amulet") || hay.contains("амулет") {
        Some("Amulet".into())
    } else if hay.contains("ring") || hay.contains("кольц") || hay.contains("перстен") {
        Some("Ring 1".into())
    } else if hay.contains("belt") || hay.contains("пояс") || hay.contains("ремен") {
        Some("Belt".into())
    } else {
        None
    }
}

fn compute_defense_deltas(
    new_def: Option<&crate::item::ItemDefenses>,
    old_def: Option<&crate::item::ItemDefenses>,
) -> Option<DefenseDeltas> {
    if new_def.is_none() && old_def.is_none() {
        return None;
    }
    let delta = |a: Option<u32>, b: Option<u32>| -> Option<i64> {
        if a.is_none() && b.is_none() {
            None
        } else {
            Some(a.unwrap_or(0) as i64 - b.unwrap_or(0) as i64)
        }
    };
    let d = DefenseDeltas {
        armour_delta: delta(
            new_def.and_then(|d| d.armour),
            old_def.and_then(|d| d.armour),
        ),
        evasion_delta: delta(
            new_def.and_then(|d| d.evasion),
            old_def.and_then(|d| d.evasion),
        ),
        energy_shield_delta: delta(
            new_def.and_then(|d| d.energy_shield),
            old_def.and_then(|d| d.energy_shield),
        ),
        spirit_delta: delta(
            new_def.and_then(|d| d.spirit),
            old_def.and_then(|d| d.spirit),
        ),
    };
    if d.armour_delta.is_none()
        && d.evasion_delta.is_none()
        && d.energy_shield_delta.is_none()
        && d.spirit_delta.is_none()
    {
        None
    } else {
        Some(d)
    }
}

pub(crate) fn translate_ru_economy_name(name: &str) -> String {
    let low = name.trim().to_lowercase();
    const MAP: &[(&str, &str)] = &[
        ("сфера возвышения", "Exalted Orb"),
        ("божественная сфера", "Divine Orb"),
        ("сфера хаоса", "Chaos Orb"),
        ("сфера алхимии", "Orb of Alchemy"),
        ("сфера ваал", "Vaal Orb"),
        ("царская сфера", "Regal Orb"),
        ("сфера регала", "Regal Orb"),
        ("сфера удачи", "Orb of Chance"),
        ("сфера аннулирования", "Orb of Annulment"),
        ("сфера перемен", "Orb of Augmentation"),
        ("сфера превращения", "Orb of Transmutation"),
        ("зеркало каландры", "Mirror of Kalandra"),
        ("сфера искусника", "Artificer's Orb"),
        ("малая сфера златокузнеца", "Lesser Jeweller's Orb"),
        ("большая сфера златокузнеца", "Greater Jeweller's Orb"),
        ("совершенная сфера златокузнеца", "Perfect Jeweller's Orb"),
        ("призма камнереза", "Gemcutter's Prism"),
        ("точильный камень", "Blacksmith's Whetstone"),
        ("деталь доспеха", "Armourer's Scrap"),
        ("стеклянная масса", "Glassblower's Bauble"),
        ("железная руна", "Iron Rune"),
        ("руна бури", "Storm Rune"),
        ("ледниковая руна", "Glacial Rune"),
        ("пустынная руна", "Desert Rune"),
        ("руна тела", "Body Rune"),
        ("руна разума", "Mind Rune"),
        ("руна перерождения", "Rebirth Rune"),
        ("руна вдохновения", "Inspiration Rune"),
        ("руна камня", "Stone Rune"),
        ("руна зрения", "Vision Rune"),
    ];
    for &(ru, en) in MAP {
        if low == ru || low.contains(ru) {
            return en.to_string();
        }
    }
    name.trim().to_string()
}

pub(crate) fn compute_mod_deltas(
    new_m: Option<&crate::item::ItemModSummary>,
    old_m: Option<&crate::item::ItemModSummary>,
) -> Option<ModDeltas> {
    if new_m.is_none() && old_m.is_none() {
        return None;
    }
    let z = crate::item::ItemModSummary::default();
    let n = new_m.unwrap_or(&z);
    let o = old_m.unwrap_or(&z);
    Some(ModDeltas {
        life_delta: n.life - o.life,
        mana_delta: n.mana - o.mana,
        spirit_delta: n.spirit - o.spirit,
        skill_levels_delta: n.skill_levels - o.skill_levels,
        item_rarity_delta: n.item_rarity - o.item_rarity,
        attack_cast_speed_delta: n.attack_cast_speed - o.attack_cast_speed,
        crit_bonus_delta: n.crit_bonus - o.crit_bonus,
        fire_res_delta: n.fire_res - o.fire_res,
        cold_res_delta: n.cold_res - o.cold_res,
        lightning_res_delta: n.lightning_res - o.lightning_res,
        chaos_res_delta: n.chaos_res - o.chaos_res,
        total_ele_res_delta: n.total_ele_res - o.total_ele_res,
        movement_speed_delta: n.movement_speed - o.movement_speed,
        str_delta: n.strength - o.strength,
        dex_delta: n.dexterity - o.dexterity,
        int_delta: n.intelligence - o.intelligence,
    })
}

pub(crate) fn compute_upgrade_warnings(
    slot: &str,
    deltas: Option<&ModDeltas>,
    build_stats: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let Some(d) = deltas else {
        return warnings;
    };

    for (stat_key, label, delta) in [
        ("FireResist", "Fire", d.fire_res_delta),
        ("ColdResist", "Cold", d.cold_res_delta),
        ("LightningResist", "Lightning", d.lightning_res_delta),
    ] {
        if delta < 0
            && let Some(cur) = build_stats
                .get(stat_key)
                .and_then(|v| v.parse::<f64>().ok())
        {
            let projected = cur + delta as f64;
            if cur >= 75.0 && projected < 75.0 {
                warnings.push(format!(
                    "{} Resistance would drop below 75% cap ({:.0}% -> {:.0}%).",
                    label, cur, projected
                ));
            }
        }
    }

    if slot.eq_ignore_ascii_case("Boots") && d.movement_speed_delta < 0 {
        warnings.push(format!(
            "Boots swap loses {}% Movement Speed.",
            -d.movement_speed_delta
        ));
    }

    for (attr, delta) in [
        ("Strength", d.str_delta),
        ("Dexterity", d.dex_delta),
        ("Intelligence", d.int_delta),
    ] {
        if delta <= -15 {
            warnings.push(format!(
                "Loses {} {} — check gear/gem attribute requirements.",
                -delta, attr
            ));
        }
    }

    warnings
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guess_slot_covers_weapons_and_offhands() {
        let quiver = parse_poe2_item("Item Class: Quivers\nRarity: Rare\nBroadhead Quiver");
        assert_eq!(guess_slot_from_item(&quiver).as_deref(), Some("Weapon 2"));

        let focus = parse_poe2_item("Item Class: Foci\nRarity: Rare\nCrystal Focus");
        assert_eq!(guess_slot_from_item(&focus).as_deref(), Some("Weapon 2"));

        let xbow = parse_poe2_item("Item Class: Crossbows\nRarity: Rare\nDyad Crossbow");
        assert_eq!(guess_slot_from_item(&xbow).as_deref(), Some("Weapon 1"));

        let boots_ru = parse_poe2_item("Класс предмета: Сапоги\nРедкость: Редкий\nСапоги");
        assert_eq!(guess_slot_from_item(&boots_ru).as_deref(), Some("Boots"));
    }

    #[test]
    fn translate_ru_economy_maps_known_currencies_and_runes() {
        assert_eq!(translate_ru_economy_name("Сфера возвышения"), "Exalted Orb");
        assert_eq!(
            translate_ru_economy_name("Божественная сфера"),
            "Divine Orb"
        );
        assert_eq!(translate_ru_economy_name("Руна бури"), "Storm Rune");
        assert_eq!(translate_ru_economy_name("Divine Orb"), "Divine Orb");
    }

    #[test]
    fn defense_deltas_compute_signed_differences() {
        let new_def = crate::item::ItemDefenses {
            armour: Some(500),
            evasion: Some(200),
            energy_shield: None,
            block_chance: None,
            spirit: Some(50),
        };
        let old_def = crate::item::ItemDefenses {
            armour: Some(400),
            evasion: Some(250),
            energy_shield: None,
            block_chance: None,
            spirit: Some(30),
        };
        let d = compute_defense_deltas(Some(&new_def), Some(&old_def)).unwrap();
        assert_eq!(d.armour_delta, Some(100));
        assert_eq!(d.evasion_delta, Some(-50));
        assert_eq!(d.energy_shield_delta, None);
        assert_eq!(d.spirit_delta, Some(20));
    }

    #[test]
    fn upgrade_warnings_flag_broken_res_cap_and_lost_movespeed() {
        let mut stats = std::collections::BTreeMap::new();
        stats.insert("FireResist".into(), "76".into());
        let deltas = ModDeltas {
            life_delta: 20,
            mana_delta: 0,
            spirit_delta: 0,
            skill_levels_delta: 0,
            item_rarity_delta: 0,
            attack_cast_speed_delta: 0,
            crit_bonus_delta: 0,
            fire_res_delta: -20,
            cold_res_delta: 0,
            lightning_res_delta: 0,
            chaos_res_delta: 0,
            total_ele_res_delta: -20,
            movement_speed_delta: -10,
            str_delta: -20,
            dex_delta: 0,
            int_delta: 0,
        };
        let warnings = compute_upgrade_warnings("Boots", Some(&deltas), &stats);
        assert!(warnings.iter().any(|w| w.contains("Fire Resistance")));
        assert!(warnings.iter().any(|w| w.contains("Movement Speed")));
        assert!(warnings.iter().any(|w| w.contains("Strength")));
    }
}
