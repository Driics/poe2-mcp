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
    pub sockets: Option<String>,
    pub mods: Vec<String>,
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

        ParsedItem {
            item_class: self.item_class,
            rarity: self.rarity,
            name: self.name,
            item_level: self.item_level,
            quality: self.quality,
            requirements: self.requirements,
            weapon_dps,
            defenses,
            sockets: self.sockets,
            mods: self.mods,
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
}
