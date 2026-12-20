use crate::log::session_stats;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct CampaignBonusesReport {
    pub act_filter: String,
    pub total_listed: usize,
    pub zones_matched_in_log: usize,
    pub bonuses: Vec<CampaignBonusEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CampaignBonusEntry {
    pub act: &'static str,
    pub zone_en: &'static str,
    pub zone_ru: &'static str,
    pub target: &'static str,
    pub reward: &'static str,
    pub visited_in_recent_log: bool,
}

struct BonusDef {
    act_num: u8,
    act_label: &'static str,
    zone_en: &'static str,
    zone_ru: &'static str,
    target: &'static str,
    reward: &'static str,
}

const PERMANENT_BONUSES: &[BonusDef] = &[
    BonusDef {
        act_num: 1,
        act_label: "Act 1",
        zone_en: "Clearfell",
        zone_ru: "Чистополье",
        target: "Beira of the Rotten Pack",
        reward: "+10% Cold Resistance (permanent)",
    },
    BonusDef {
        act_num: 1,
        act_label: "Act 1",
        zone_en: "Hunting Grounds",
        zone_ru: "Охотничьи угодья",
        target: "Crowbell",
        reward: "+2 Weapon Set Passive Skill Points",
    },
    BonusDef {
        act_num: 1,
        act_label: "Act 1",
        zone_en: "Freythorn",
        zone_ru: "Фрейторн",
        target: "The King in the Mists",
        reward: "+30 Maximum Spirit (permanent)",
    },
    BonusDef {
        act_num: 1,
        act_label: "Act 1",
        zone_en: "Ogham Farmlands",
        zone_ru: "Угодья Огама",
        target: "Una's Lute (Quest)",
        reward: "+2 Weapon Set Passive Skill Points",
    },
    BonusDef {
        act_num: 1,
        act_label: "Act 1",
        zone_en: "Ogham Manor",
        zone_ru: "Поместье Огама",
        target: "Candlemass, the Living Rite",
        reward: "+20 Maximum Life (permanent)",
    },
    BonusDef {
        act_num: 2,
        act_label: "Act 2",
        zone_en: "Keth",
        zone_ru: "Кет",
        target: "Kabala, Constrictor Queen",
        reward: "+2 Weapon Set Passive Skill Points",
    },
    BonusDef {
        act_num: 2,
        act_label: "Act 2",
        zone_en: "Valley of the Titans",
        zone_ru: "Долина титанов",
        target: "Ancient Medallion (Altar choice)",
        reward: "+30% Charm Charges Gained OR +15% Mana Recovery from Flasks",
    },
    BonusDef {
        act_num: 2,
        act_label: "Act 2",
        zone_en: "Deshar",
        zone_ru: "Дешар",
        target: "Final Letter (Shambrin Quest)",
        reward: "+2 Weapon Set Passive Skill Points",
    },
    BonusDef {
        act_num: 2,
        act_label: "Act 2",
        zone_en: "The Spires of Deshar",
        zone_ru: "Шпили Дешара",
        target: "Sisters of Garukhan Shrine",
        reward: "+10% Lightning Resistance (permanent)",
    },
    BonusDef {
        act_num: 3,
        act_label: "Act 3",
        zone_en: "Jungle Ruins",
        zone_ru: "Руины в джунглях",
        target: "Mighty Silverfist",
        reward: "+2 Weapon Set Passive Skill Points",
    },
    BonusDef {
        act_num: 3,
        act_label: "Act 3",
        zone_en: "The Azak Bog",
        zone_ru: "Топь Азак",
        target: "Ignagduk, the Bog Witch",
        reward: "+30 Maximum Spirit (permanent)",
    },
    BonusDef {
        act_num: 3,
        act_label: "Act 3",
        zone_en: "The Venom Crypts",
        zone_ru: "Ядовитые склепы",
        target: "Servi's Venom Draught (permanent choice)",
        reward: "25% Stun Threshold OR 30% Elemental Ailment Threshold OR 25% Mana Regen",
    },
    BonusDef {
        act_num: 3,
        act_label: "Act 3",
        zone_en: "Jiquani's Machinarium",
        zone_ru: "Машинариум Джикуани",
        target: "Blackjaw, the Remnant",
        reward: "+10% Fire Resistance (permanent)",
    },
    BonusDef {
        act_num: 3,
        act_label: "Act 3",
        zone_en: "Aggorat",
        zone_ru: "Аггорат",
        target: "Sacrificial Heart (Altar)",
        reward: "+2 Weapon Set Passive Skill Points",
    },
];

pub fn check_campaign_bonuses(act: Option<u8>, log_path: Option<&str>) -> CampaignBonusesReport {
    let (visited_zones, log_note) = match session_stats(log_path, 4096) {
        Ok(stats) => (
            stats
                .unique_zones_visited
                .into_iter()
                .map(|z| z.to_lowercase())
                .collect::<Vec<_>>(),
            None,
        ),
        Err(e) => (
            Vec::new(),
            Some(format!(
                "Client.txt not checked ({}); returning full permanent bonus checklist.",
                e
            )),
        ),
    };

    build_campaign_report(act, &visited_zones, log_note)
}

pub(crate) fn build_campaign_report(
    act: Option<u8>,
    visited_lower: &[String],
    log_note: Option<String>,
) -> CampaignBonusesReport {
    let mut bonuses = Vec::new();
    let mut matched = 0usize;

    for def in PERMANENT_BONUSES {
        if let Some(a) = act
            && def.act_num != a
        {
            continue;
        }
        let en_low = def.zone_en.to_lowercase();
        let ru_low = def.zone_ru.to_lowercase();
        let visited = visited_lower
            .iter()
            .any(|z| z.contains(&en_low) || z.contains(&ru_low));
        if visited {
            matched += 1;
        }
        bonuses.push(CampaignBonusEntry {
            act: def.act_label,
            zone_en: def.zone_en,
            zone_ru: def.zone_ru,
            target: def.target,
            reward: def.reward,
            visited_in_recent_log: visited,
        });
    }

    CampaignBonusesReport {
        act_filter: act
            .map(|a| format!("Act {}", a))
            .unwrap_or_else(|| "All Acts (1-3)".into()),
        total_listed: bonuses.len(),
        zones_matched_in_log: matched,
        bonuses,
        log_note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_report_filters_by_act_and_matches_en_ru_zones() {
        let visited = vec!["freythorn".to_string(), "чистополье".to_string()];
        let report = build_campaign_report(Some(1), &visited, None);
        assert_eq!(report.total_listed, 5);
        assert_eq!(report.zones_matched_in_log, 2);
        assert!(
            report
                .bonuses
                .iter()
                .find(|b| b.zone_en == "Freythorn")
                .unwrap()
                .visited_in_recent_log
        );
        assert!(
            report
                .bonuses
                .iter()
                .find(|b| b.zone_en == "Clearfell")
                .unwrap()
                .visited_in_recent_log
        );
    }
}
