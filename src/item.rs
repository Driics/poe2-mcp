use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ParsedItem {
    pub item_class: Option<String>,
    pub rarity: Option<String>,
    pub name: Vec<String>,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub requirements: Vec<String>,
    pub weapon_dps: Option<WeaponDps>,
    pub defenses: Option<ItemDefenses>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_summary: Option<ItemModSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advanced_mods: Option<AdvancedModInfo>,
    pub sockets: Option<String>,
    pub mods: Vec<String>,
}

#[derive(Debug, Serialize, Clone, Default)]
pub struct AdvancedModInfo {
    pub prefixes: usize,
    pub suffixes: usize,
    pub open_prefixes: usize,
    pub open_suffixes: usize,
    pub fractured_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_roll_perfection_pct: Option<f64>,
    pub modifiers: Vec<DetailedMod>,
}

#[derive(Debug, Serialize, Clone)]
pub struct DetailedMod {
    pub kind: String, // "prefix" | "suffix" | "implicit" | "rune"
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<u32>,
    pub is_fractured: bool,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roll_perfection_pct: Option<f64>,
}

#[derive(Debug, Serialize, Default, Clone, PartialEq, Eq)]
pub struct ItemModSummary {
    pub life: i32,
    pub mana: i32,
    pub spirit: i32,
    pub skill_levels: i32,
    pub item_rarity: i32,
    pub attack_cast_speed: i32,
    pub crit_chance_inc: i32,
    pub crit_bonus: i32,
    pub fire_res: i32,
    pub cold_res: i32,
    pub lightning_res: i32,
    pub chaos_res: i32,
    pub total_ele_res: i32,
    pub movement_speed: i32,
    pub strength: i32,
    pub dexterity: i32,
    pub intelligence: i32,
}

impl ItemModSummary {
    pub fn is_empty(&self) -> bool {
        self.life == 0
            && self.mana == 0
            && self.spirit == 0
            && self.skill_levels == 0
            && self.item_rarity == 0
            && self.attack_cast_speed == 0
            && self.crit_chance_inc == 0
            && self.crit_bonus == 0
            && self.fire_res == 0
            && self.cold_res == 0
            && self.lightning_res == 0
            && self.chaos_res == 0
            && self.movement_speed == 0
            && self.strength == 0
            && self.dexterity == 0
            && self.intelligence == 0
    }
}

#[derive(Debug, Serialize, Default, Clone, PartialEq, Eq)]
pub struct ItemDefenses {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armour: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evasion: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_shield: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_chance: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spirit: Option<u32>,
}

impl ItemDefenses {
    fn is_empty(&self) -> bool {
        self.armour.is_none()
            && self.evasion.is_none()
            && self.energy_shield.is_none()
            && self.block_chance.is_none()
            && self.spirit.is_none()
    }
}

#[derive(Debug, Serialize)]
pub struct WeaponDps {
    pub aps: f64,
    pub crit_chance: Option<f64>,
    pub phys_dps: f64,
    pub ele_dps: f64,
    pub chaos_dps: f64,
    pub total_dps: f64,
}

#[derive(Default)]
struct ParseAccum {
    item_class: Option<String>,
    rarity: Option<String>,
    name: Vec<String>,
    item_level: Option<u32>,
    quality: Option<u32>,
    requirements: Vec<String>,
    sockets: Option<String>,
    mods: Vec<String>,
    phys_avg: f64,
    ele_avg: f64,
    chaos_avg: f64,
    aps: Option<f64>,
    crit_chance: Option<f64>,
    defenses: ItemDefenses,
}

impl ParseAccum {
    fn try_parse_stat_line(&mut self, line: &str) -> bool {
        if let Some(v) = strip_prefix_any(line, &["Item Level:", "Уровень предмета:"])
        {
            self.item_level = parse_first_u32(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Quality:", "Качество:"]) {
            self.quality = parse_first_u32(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Sockets:", "Гнёзда:", "Гнезда:"])
        {
            self.sockets = Some(v.to_string());
            true
        } else if let Some(v) = strip_prefix_any(line, &["Physical Damage:", "Физический урон:"])
        {
            self.phys_avg += sum_ranges_avg(v);
            true
        } else if let Some(v) = strip_prefix_any(
            line,
            &[
                "Elemental Damage:",
                "Урон от стихий:",
                "Lightning Damage:",
                "Урон от молнии:",
                "Fire Damage:",
                "Урон от огня:",
                "Cold Damage:",
                "Урон от холода:",
            ],
        ) {
            self.ele_avg += sum_ranges_avg(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Chaos Damage:", "Урон хаосом:"])
        {
            self.chaos_avg += sum_ranges_avg(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Attacks per Second:", "Атак в секунду:"])
        {
            self.aps = parse_first_f64(v);
            true
        } else if let Some(v) = strip_prefix_any(
            line,
            &[
                "Critical Hit Chance:",
                "Critical Strike Chance:",
                "Шанс крит. попадания:",
                "Шанс критического удара:",
            ],
        ) {
            self.crit_chance = parse_first_f64(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Armour:", "Броня:"]) {
            self.defenses.armour = parse_first_u32(v);
            true
        } else if let Some(v) =
            strip_prefix_any(line, &["Evasion Rating:", "Evasion:", "Уклонение:"])
        {
            self.defenses.evasion = parse_first_u32(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Energy Shield:", "Энергетический щит:"])
        {
            self.defenses.energy_shield = parse_first_u32(v);
            true
        } else if let Some(v) =
            strip_prefix_any(line, &["Block Chance:", "Chance to Block:", "Шанс блока:"])
        {
            self.defenses.block_chance = parse_first_u32(v);
            true
        } else if let Some(v) = strip_prefix_any(line, &["Spirit:", "Дух:"]) {
            self.defenses.spirit = parse_first_u32(v);
            true
        } else {
            false
        }
    }

    fn into_parsed(self) -> ParsedItem {
        let weapon_dps = self.aps.map(|speed| {
            let p = round1(self.phys_avg * speed);
            let e = round1(self.ele_avg * speed);
            let c = round1(self.chaos_avg * speed);
            WeaponDps {
                aps: speed,
                crit_chance: self.crit_chance,
                phys_dps: p,
                ele_dps: e,
                chaos_dps: c,
                total_dps: round1((self.phys_avg + self.ele_avg + self.chaos_avg) * speed),
            }
        });

        let defenses = if self.defenses.is_empty() {
            None
        } else {
            Some(self.defenses)
        };

        let summary = summarize_mods(&self.mods);
        let mod_summary = if summary.is_empty() {
            None
        } else {
            Some(summary)
        };

        let advanced_mods = parse_advanced_mods(&self.mods, self.rarity.as_deref());
        let clean_mods: Vec<String> = if advanced_mods.is_some() {
            self.mods
                .into_iter()
                .filter(|l| !is_advanced_mod_header(l))
                .collect()
        } else {
            self.mods
        };

        ParsedItem {
            item_class: self.item_class,
            rarity: self.rarity,
            name: self.name,
            item_level: self.item_level,
            quality: self.quality,
            requirements: self.requirements,
            weapon_dps,
            defenses,
            mod_summary,
            advanced_mods,
            sockets: self.sockets,
            mods: clean_mods,
        }
    }
}

pub fn parse_poe2_item(raw: &str) -> ParsedItem {
    if raw.contains("--------") {
        parse_tooltip_format(raw)
    } else {
        parse_pob_item_format(raw)
    }
}

fn parse_tooltip_format(raw: &str) -> ParsedItem {
    let sections: Vec<Vec<&str>> = raw
        .split("--------")
        .map(|sec| {
            sec.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect()
        })
        .filter(|sec: &Vec<&str>| !sec.is_empty())
        .collect();

    let mut acc = ParseAccum::default();

    for (idx, sec) in sections.iter().enumerate() {
        if idx == 0 {
            for &line in sec {
                if let Some(v) = strip_prefix_any(line, &["Item Class:", "Класс предмета:"])
                {
                    acc.item_class = Some(v.to_string());
                } else if let Some(v) = strip_prefix_any(line, &["Rarity:", "Редкость:"]) {
                    acc.rarity = Some(v.to_string());
                } else {
                    acc.name.push(line.to_string());
                }
            }
            continue;
        }

        let is_req_sec = sec
            .iter()
            .any(|l| l.starts_with("Requirements:") || l.starts_with("Требуется:"));
        if is_req_sec {
            for &line in sec {
                acc.requirements.push(line.to_string());
            }
            continue;
        }

        let mut sec_is_stats = false;
        for &line in sec {
            if acc.try_parse_stat_line(line) {
                sec_is_stats = true;
            }
        }

        if !sec_is_stats {
            for &line in sec {
                acc.mods.push(line.to_string());
            }
        }
    }

    acc.into_parsed()
}

/// Parses PoB2 XML item text format (no `--------` section dividers).
fn parse_pob_item_format(raw: &str) -> ParsedItem {
    let mut acc = ParseAccum::default();
    let mut in_header = true;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(v) = strip_prefix_any(line, &["Item Class:", "Класс предмета:"]) {
            acc.item_class = Some(v.to_string());
            continue;
        }
        if let Some(v) = strip_prefix_any(line, &["Rarity:", "Редкость:"]) {
            acc.rarity = Some(v.to_string());
            continue;
        }
        if let Some(v) = strip_prefix_any(line, &["LevelReq:", "Requirements:", "Требуется:"])
        {
            in_header = false;
            acc.requirements.push(format!("LevelReq: {}", v));
            continue;
        }
        if acc.try_parse_stat_line(line) {
            in_header = false;
            continue;
        }
        if is_pob_metadata_line(line) {
            in_header = false;
            continue;
        }

        if in_header && acc.name.len() < 2 && !line.starts_with('{') && !looks_like_mod(line) {
            acc.name.push(line.to_string());
        } else {
            in_header = false;
            acc.mods.push(line.to_string());
        }
    }

    acc.into_parsed()
}

fn is_pob_metadata_line(line: &str) -> bool {
    const META_PREFIXES: &[&str] = &[
        "Unique ID:",
        "Implicits:",
        "Radius:",
        "Limited to:",
        "Crafted:",
        "Prefix:",
        "Suffix:",
        "Variant:",
        "Selected Variant:",
        "Armour:",
        "ArmourBasePercentile:",
        "Evasion:",
        "EvasionBasePercentile:",
        "Energy Shield:",
        "EnergyShieldBasePercentile:",
        "Block Chance:",
        "Reload Time:",
        "Weapon Range:",
        "Spirit:",
        "Charm Slots:",
        "Rune:",
    ];
    META_PREFIXES.iter().any(|p| line.starts_with(p))
}

fn looks_like_mod(line: &str) -> bool {
    line.starts_with('+')
        || line.starts_with('-')
        || line.chars().next().is_some_and(|c| c.is_ascii_digit())
}

fn strip_prefix_any<'a>(line: &'a str, prefixes: &[&str]) -> Option<&'a str> {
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

fn parse_first_f64(s: &str) -> Option<f64> {
    let num: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && *c != '.')
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    num.parse().ok()
}

fn sum_ranges_avg(s: &str) -> f64 {
    let mut total = 0.0;
    for part in s.split(',') {
        let nums: Vec<f64> = part
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .filter(|t| !t.is_empty())
            .filter_map(|t| t.parse::<f64>().ok())
            .collect();
        if nums.len() >= 2 {
            total += (nums[0] + nums[1]) / 2.0;
        }
    }
    total
}

fn summarize_mods(mods: &[String]) -> ItemModSummary {
    let mut s = ItemModSummary::default();
    for raw_mod in mods {
        // Strip leading PoB tags like `{crafted}`, `{rune}`, `{tags:...}`
        let mut line = raw_mod.trim();
        while line.starts_with('{') {
            if let Some(end) = line.find('}') {
                line = line[end + 1..].trim();
            } else {
                break;
            }
        }
        let low = line.to_lowercase();
        let Some(val) = parse_first_i32(line) else {
            continue;
        };

        if (low.contains("to maximum life") || low.contains("к максимуму здоровья"))
            && !low.contains("minion")
            && !low.contains("приспешник")
        {
            s.life += val;
        } else if (low.contains("to maximum mana") || low.contains("к максимуму маны"))
            && !low.contains("minion")
        {
            s.mana += val;
        } else if (low.contains("to spirit") || low.contains("к духу"))
            && !low.contains("increased spirit")
        {
            s.spirit += val;
        } else if (low.contains("to level of all") && low.contains("skill"))
            || (low.contains("к уровню всех") && low.contains("умени"))
        {
            s.skill_levels += val;
        } else if low.contains("increased rarity of items found")
            || low.contains("повышение редкости найденных предметов")
        {
            s.item_rarity += val;
        } else if low.contains("increased attack speed")
            || low.contains("increased cast speed")
            || low.contains("к скорости атаки")
            || low.contains("повышение скорости атаки")
            || low.contains("к скорости сотворения чар")
            || low.contains("повышение скорости сотворения чар")
        {
            s.attack_cast_speed += val;
        } else if (low.contains("increased critical hit chance")
            || low.contains("increased critical strike chance")
            || low.contains("к шансу крит")
            || low.contains("повышение шанса крит"))
            && !low.contains("monster")
        {
            s.crit_chance_inc += val;
        } else if low.contains("to critical damage bonus")
            || low.contains("to critical strike multiplier")
            || low.contains("к множителю крит")
            || low.contains("бонусу критического урона")
            || low.contains("бонуса критического урона")
        {
            s.crit_bonus += val;
        } else if low.contains("to all elemental resistances")
            || low.contains("к сопротивлению всем стихиям")
        {
            s.fire_res += val;
            s.cold_res += val;
            s.lightning_res += val;
        } else if low.contains("to fire and cold resistances")
            || low.contains("к сопротивлению огню и холоду")
        {
            s.fire_res += val;
            s.cold_res += val;
        } else if low.contains("to fire and lightning resistances")
            || low.contains("к сопротивлению огню и молнии")
        {
            s.fire_res += val;
            s.lightning_res += val;
        } else if low.contains("to cold and lightning resistances")
            || low.contains("к сопротивлению холоду и молнии")
        {
            s.cold_res += val;
            s.lightning_res += val;
        } else if low.contains("to fire resistance") || low.contains("к сопротивлению огню")
        {
            s.fire_res += val;
        } else if low.contains("to cold resistance") || low.contains("к сопротивлению холоду")
        {
            s.cold_res += val;
        } else if low.contains("to lightning resistance") || low.contains("к сопротивлению молнии")
        {
            s.lightning_res += val;
        } else if low.contains("to chaos resistance") || low.contains("к сопротивлению хаосу")
        {
            s.chaos_res += val;
        } else if low.contains("increased movement speed")
            || low.contains("к скорости передвижения")
            || low.contains("повышение скорости передвижения")
        {
            s.movement_speed += val;
        } else if low.contains("to all attributes") || low.contains("ко всем характеристикам")
        {
            s.strength += val;
            s.dexterity += val;
            s.intelligence += val;
        } else if low.contains("to strength and dexterity") || low.contains("к силе и ловкости")
        {
            s.strength += val;
            s.dexterity += val;
        } else if low.contains("to strength and intelligence")
            || low.contains("к силе и интеллекту")
        {
            s.strength += val;
            s.intelligence += val;
        } else if low.contains("to dexterity and intelligence")
            || low.contains("к ловкости и интеллекту")
        {
            s.dexterity += val;
            s.intelligence += val;
        } else if low.contains("to strength") || low.contains("к силе") {
            s.strength += val;
        } else if low.contains("to dexterity") || low.contains("к ловкости") {
            s.dexterity += val;
        } else if low.contains("to intelligence") || low.contains("к интеллекту") {
            s.intelligence += val;
        }
    }
    s.total_ele_res = s.fire_res + s.cold_res + s.lightning_res;
    s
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

fn is_advanced_mod_header(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("{ Prefix Modifier")
        || t.starts_with("{ Suffix Modifier")
        || t.starts_with("{ Implicit Modifier")
        || t.starts_with("{ Unique Modifier")
        || t.starts_with("{ Rune Modifier")
        || t.starts_with("{ Enchant Modifier")
        || t.starts_with("{ Префикс")
        || t.starts_with("{ Суффикс")
        || t.starts_with("{ Собственное свойство")
        || t.starts_with("{ Уникальное свойство")
        || t.starts_with("{ Свойство руны")
        || t.starts_with("{ Свойство зачарования")
}

fn parse_advanced_mods(mods: &[String], rarity: Option<&str>) -> Option<AdvancedModInfo> {
    if !mods.iter().any(|l| is_advanced_mod_header(l)) {
        return None;
    }

    let mut modifiers: Vec<DetailedMod> = Vec::new();
    let mut prefixes = 0usize;
    let mut suffixes = 0usize;
    let mut fractured_count = 0usize;
    let mut current: Option<DetailedMod> = None;

    for raw in mods {
        let line = raw.trim();
        if is_advanced_mod_header(line) {
            if let Some(prev) = current.take() {
                modifiers.push(prev);
            }
            let kind = if line.contains("Prefix") || line.contains("Префикс") {
                prefixes += 1;
                "prefix"
            } else if line.contains("Suffix") || line.contains("Суффикс") {
                suffixes += 1;
                "suffix"
            } else if line.contains("Unique") || line.contains("Уникальное") {
                "unique"
            } else if line.contains("Rune") || line.contains("руны") {
                "rune"
            } else if line.contains("Enchant") || line.contains("зачарования") {
                "enchant"
            } else {
                "implicit"
            };
            let is_fractured = line.to_lowercase().contains("fractured")
                || line.to_lowercase().contains("расколот");
            if is_fractured {
                fractured_count += 1;
            }
            let name = extract_quoted_name(line).unwrap_or_default();
            let tier = extract_tier(line);
            current = Some(DetailedMod {
                kind: kind.to_string(),
                name,
                tier,
                is_fractured,
                text: String::new(),
                roll_perfection_pct: None,
            });
        } else if let Some(ref mut cur) = current {
            if (line.to_lowercase().contains("(fractured)")
                || line.to_lowercase().contains("(расколот)"))
                && !cur.is_fractured
            {
                cur.is_fractured = true;
                fractured_count += 1;
            }
            if !cur.text.is_empty() {
                cur.text.push_str(" / ");
            }
            cur.text.push_str(line);
            if let Some(perf) = compute_line_roll_perfection(line) {
                cur.roll_perfection_pct = Some(match cur.roll_perfection_pct {
                    Some(prev) => round1((prev + perf) / 2.0),
                    None => perf,
                });
            }
        }
    }
    if let Some(last) = current.take() {
        modifiers.push(last);
    }

    let rar = rarity.unwrap_or("").to_lowercase();
    let max_per_side: usize = if rar.contains("magic") || rar.contains("волшебн") {
        1
    } else if rar.contains("rare") || rar.contains("редк") {
        3
    } else {
        0
    };

    let perfs: Vec<f64> = modifiers
        .iter()
        .filter_map(|m| m.roll_perfection_pct)
        .collect();
    let avg_roll_perfection_pct = if perfs.is_empty() {
        None
    } else {
        Some(round1(perfs.iter().sum::<f64>() / (perfs.len() as f64)))
    };

    Some(AdvancedModInfo {
        prefixes,
        suffixes,
        open_prefixes: max_per_side.saturating_sub(prefixes),
        open_suffixes: max_per_side.saturating_sub(suffixes),
        fractured_count,
        avg_roll_perfection_pct,
        modifiers,
    })
}

fn extract_quoted_name(line: &str) -> Option<String> {
    let start = line.find('"')? + 1;
    let end = line[start..].find('"')?;
    Some(line[start..start + end].to_string())
}

fn extract_tier(line: &str) -> Option<u32> {
    for marker in ["Tier:", "Уровень:"] {
        if let Some(idx) = line.find(marker) {
            return parse_first_u32(&line[idx + marker.len()..]);
        }
    }
    None
}

/// Computes roll perfection (0.0..=100.0) for PoE 2 Ctrl+Alt+C ranges like `+78(70-79) to maximum Life`.
fn compute_line_roll_perfection(line: &str) -> Option<f64> {
    let bytes = line.as_bytes();
    let mut scores = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'('
            && let Some(close_rel) = line[i + 1..].find(')')
        {
            let inside = &line[i + 1..i + 1 + close_rel];
            if let Some(dash) = inside.find('-') {
                let lo = inside[..dash].trim().parse::<f64>().ok();
                let hi = inside[dash + 1..].trim().parse::<f64>().ok();
                if let (Some(min_v), Some(max_v)) = (lo, hi)
                    && max_v > min_v
                {
                    // Extract numeric value immediately preceding '('
                    let prefix = line[..i].trim_end();
                    let num_str: String = prefix
                        .chars()
                        .rev()
                        .take_while(|c| c.is_ascii_digit() || *c == '.')
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    if let Ok(val) = num_str.parse::<f64>() {
                        let pct = ((val - min_v) / (max_v - min_v) * 100.0).clamp(0.0, 100.0);
                        scores.push(pct);
                    }
                }
            }
            i += close_rel + 2;
            continue;
        }
        i += 1;
    }

    if scores.is_empty() {
        None
    } else {
        Some(round1(scores.iter().sum::<f64>() / (scores.len() as f64)))
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_english_tooltip_weapon() {
        let raw = "\
Item Class: Bows
Rarity: Rare
Storm Song
Dualstring Bow
--------
Quality: +20% (augmented)
Physical Damage: 80-120 (augmented)
Elemental Damage: 20-40 (fire), 10-50 (lightning)
Chaos Damage: 10-30
Critical Hit Chance: 6.50%
Attacks per Second: 1.50 (augmented)
--------
Requirements:
Level: 65
Dex: 150
--------
Sockets: S S
--------
Item Level: 79
--------
+2 to Level of all Projectile Skills
";
        let item = parse_poe2_item(raw);
        assert_eq!(item.item_class.as_deref(), Some("Bows"));
        assert_eq!(item.rarity.as_deref(), Some("Rare"));
        assert_eq!(item.name, vec!["Storm Song", "Dualstring Bow"]);
        assert_eq!(item.item_level, Some(79));
        assert_eq!(item.quality, Some(20));
        assert_eq!(item.sockets.as_deref(), Some("S S"));
        let dps = item.weapon_dps.expect("weapon dps");
        assert_eq!(dps.aps, 1.5);
        assert_eq!(dps.crit_chance, Some(6.5));
        assert_eq!(dps.phys_dps, 150.0);
        assert_eq!(dps.ele_dps, 90.0);
        assert_eq!(dps.chaos_dps, 30.0);
        assert_eq!(dps.total_dps, 270.0);
        assert!(item.mods.iter().any(|m| m.contains("Projectile Skills")));
    }

    #[test]
    fn parse_russian_tooltip_weapon() {
        let raw = "\
Класс предмета: Луки
Редкость: Редкий
Песнь Бури
Парный лук
--------
Физический урон: 50-100
Урон от молнии: 10-30
Атак в секунду: 1.20
--------
Уровень предмета: 42
--------
+15% к скорости атаки
";
        let item = parse_poe2_item(raw);
        assert_eq!(item.item_class.as_deref(), Some("Луки"));
        assert_eq!(item.item_level, Some(42));
        let dps = item.weapon_dps.expect("weapon dps");
        assert_eq!(dps.phys_dps, 90.0);
        assert_eq!(dps.ele_dps, 24.0);
        assert_eq!(dps.total_dps, 114.0);
    }

    #[test]
    fn parse_pob_xml_item_without_dividers() {
        let raw = "\
Rarity: RARE
Storm Pillar
Gothic Quarterstaff
Unique ID: abc123
Item Level: 82
Quality: 20
Sockets: S S
Physical Damage: 100-200
Critical Strike Chance: 10.00%
Attacks per Second: 1.50
Implicits: 0
+25 to Dexterity
{crafted}Adds 10 to 20 Lightning Damage
";
        let item = parse_poe2_item(raw);
        assert_eq!(item.rarity.as_deref(), Some("RARE"));
        assert_eq!(item.name, vec!["Storm Pillar", "Gothic Quarterstaff"]);
        assert_eq!(item.item_level, Some(82));
        assert_eq!(item.quality, Some(20));
        let dps = item.weapon_dps.expect("weapon dps from PoB item");
        assert_eq!(dps.phys_dps, 225.0);
        assert_eq!(dps.crit_chance, Some(10.0));
        assert_eq!(item.mods.len(), 2);
    }

    #[test]
    fn parse_defenses_and_spirit_en_and_ru() {
        let raw_en = "\
Item Class: Body Armours
Rarity: Rare
Spirit Shell
Expert Waxed Jacket
--------
Evasion Rating: 420 (augmented)
Energy Shield: 185 (augmented)
Spirit: 45
--------
Item Level: 80
--------
+80 to maximum Life
";
        let item = parse_poe2_item(raw_en);
        let def = item.defenses.expect("defenses parsed");
        assert_eq!(def.evasion, Some(420));
        assert_eq!(def.energy_shield, Some(185));
        assert_eq!(def.spirit, Some(45));
        assert_eq!(def.armour, None);

        let raw_ru = "\
Класс предмета: Щиты
Редкость: Редкий
Стена Бури
--------
Броня: 310
Шанс блока: 28%
--------
+30% к сопротивлению огню
";
        let ru_item = parse_poe2_item(raw_ru);
        let ru_def = ru_item.defenses.expect("ru defenses parsed");
        assert_eq!(ru_def.armour, Some(310));
        assert_eq!(ru_def.block_chance, Some(28));
    }

    #[test]
    fn parse_ctrl_alt_c_advanced_mods_and_roll_perfection() {
        let raw = "\
Item Class: Boots
Rarity: Rare
Storm Stride
Expert Lizardscale Boots
--------
Evasion Rating: 240
--------
Item Level: 81
--------
{ Prefix Modifier \"Vigorous\" (Tier: 1) — Life }
+79(70-79) to maximum Life
{ Prefix Modifier \"Cheetah's\" (Tier: 1) — Speed }
30(30-35)% increased Movement Speed
{ Suffix Modifier \"of the Furnace\" (Tier: 2) — Elemental, Fire, Resistance }
+40(36-40)% to Fire Resistance (fractured)
";
        let item = parse_poe2_item(raw);
        let adv = item.advanced_mods.expect("advanced mods parsed");
        assert_eq!(adv.prefixes, 2);
        assert_eq!(adv.suffixes, 1);
        assert_eq!(adv.open_prefixes, 1);
        assert_eq!(adv.open_suffixes, 2);
        assert_eq!(adv.fractured_count, 1);
        assert_eq!(adv.modifiers[0].tier, Some(1));
        assert_eq!(adv.modifiers[0].roll_perfection_pct, Some(100.0));
        assert_eq!(adv.modifiers[1].roll_perfection_pct, Some(0.0));
        assert_eq!(adv.avg_roll_perfection_pct, Some(66.7));
        // Header lines must not pollute clean mods
        assert_eq!(item.mods.len(), 3);
    }

    #[test]
    fn parse_ru_unique_ctrl_alt_c_header() {
        let raw = "\
Класс предмета: Нательная броня
Редкость: Уникальный
Призрачный покров
Шёлковое облачение
--------
Уровень предмета: 40
--------
{ Уникальное свойство — Здоровье }
+55(40-60) к максимуму здоровья
{ Уникальное свойство — Сопротивление }
+20(15-25)% к сопротивлению всем стихиям
";
        let item = parse_poe2_item(raw);
        let adv = item.advanced_mods.expect("ru unique advanced mods parsed");
        assert_eq!(adv.modifiers.len(), 2);
        assert_eq!(adv.modifiers[0].kind, "unique");
        assert_eq!(adv.modifiers[0].roll_perfection_pct, Some(75.0));
        assert_eq!(adv.modifiers[1].roll_perfection_pct, Some(50.0));
        assert_eq!(adv.avg_roll_perfection_pct, Some(62.5));
        assert_eq!(item.mods.len(), 2);
    }

    #[test]
    fn summarize_mods_parses_ru_speed_crit_and_movespeed() {
        let raw = "\
Класс предмета: Сапоги
Редкость: Редкий
Быстрый шаг
Кожаные сапоги
--------
Уровень предмета: 50
--------
25% повышение скорости передвижения
12% повышение скорости атаки
16% повышение шанса критического удара атаками
+22% к бонусу критического урона
";
        let item = parse_poe2_item(raw);
        let m = item.mod_summary.expect("ru mod summary parsed");
        assert_eq!(m.movement_speed, 25);
        assert_eq!(m.attack_cast_speed, 12);
        assert_eq!(m.crit_chance_inc, 16);
        assert_eq!(m.crit_bonus, 22);
    }
}
