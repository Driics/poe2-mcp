use base64::Engine;
use flate2::read::ZlibDecoder;
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_DECOMPRESSED_XML_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Serialize, Clone)]
pub struct PobBuildSummary {
    pub source: String,
    pub class_name: String,
    pub ascendancy: String,
    pub level: String,
    pub stats: BTreeMap<String, String>,
    pub skills: Vec<PobSkillGroup>,
    pub equipped_items: Vec<PobEquippedItem>,
    pub passive_nodes_count: usize,
    pub passive_nodes: Vec<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct PobSkillGroup {
    pub slot: String,
    pub enabled: bool,
    pub gems: Vec<PobGem>,
}

#[derive(Debug, Serialize, Clone)]
pub struct PobGem {
    pub name: String,
    pub level: String,
    pub enabled: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct PobEquippedItem {
    pub slot: String,
    pub lines: Vec<String>,
}

const WANTED_STATS: &[&str] = &[
    "Life",
    "Mana",
    "EnergyShield",
    "Evasion",
    "Armour",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "Str",
    "Dex",
    "Int",
    "Spirit",
    "TotalDPS",
    "CombinedDPS",
    "Speed",
    "CritChance",
    "CritMultiplier",
    "HitChance",
    "EffectiveMovementSpeedMod",
    "TotalEHP",
];

pub fn decode_pob2(
    input: Option<&str>,
    builds_dir_env: Option<&str>,
) -> Result<PobBuildSummary, String> {
    let (source, xml) = match input.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if s.starts_with("http://") || s.starts_with("https://") => {
            let raw_url = normalize_pobbin_url(s);
            let body = crate::api::http_get_text_cached(&raw_url, None, 120)?;
            let xml = decode_pob_code(body.trim())?;
            (raw_url, xml)
        }
        Some(s) if Path::new(s).exists() => {
            let xml = fs::read_to_string(s)
                .map_err(|e| format!("Failed to read XML file '{}': {}", s, e))?;
            (s.to_string(), xml)
        }
        Some(s) => {
            let xml = decode_pob_code(s)?;
            ("pob_code".to_string(), xml)
        }
        None => {
            let latest = find_latest_pob_xml(builds_dir_env)?;
            let xml = fs::read_to_string(&latest)
                .map_err(|e| format!("Failed to read '{}': {}", latest.display(), e))?;
            (latest.display().to_string(), xml)
        }
    };

    parse_pob_xml(&source, &xml)
}

fn normalize_pobbin_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    if trimmed.contains("pobb.in/") && !trimmed.ends_with("/raw") && !trimmed.ends_with("/pob") {
        format!("{}/raw", trimmed)
    } else {
        trimmed.to_string()
    }
}

pub fn decode_pob_code(code: &str) -> Result<String, String> {
    let cleaned: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let compressed = base64::engine::general_purpose::URL_SAFE
        .decode(&cleaned)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&cleaned))
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(&cleaned))
        .map_err(|e| format!("Base64 decode failed: {}", e))?;

    let decoder = ZlibDecoder::new(&compressed[..]);
    let mut xml = String::new();
    decoder
        .take(MAX_DECOMPRESSED_XML_BYTES + 1)
        .read_to_string(&mut xml)
        .map_err(|e| format!("Zlib decompress failed: {}", e))?;
    if xml.len() as u64 > MAX_DECOMPRESSED_XML_BYTES {
        return Err(format!(
            "Decompressed PoB2 XML exceeds limit of {} bytes",
            MAX_DECOMPRESSED_XML_BYTES
        ));
    }
    Ok(xml)
}

#[cfg(windows)]
fn windows_documents_dir() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    use std::sync::OnceLock;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static DOCS_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DOCS_DIR
        .get_or_init(|| {
            let out = std::process::Command::new("reg")
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
                    "/v",
                    "Personal",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            parse_windows_reg_personal(&stdout, std::env::var("USERPROFILE").ok().as_deref())
        })
        .clone()
}

#[cfg(any(windows, test))]
fn parse_windows_reg_personal(stdout: &str, userprofile: Option<&str>) -> Option<PathBuf> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("Personal") {
            continue;
        }
        for reg_type in ["REG_EXPAND_SZ", "REG_SZ"] {
            if let Some(idx) = trimmed.find(reg_type) {
                let raw = trimmed[idx + reg_type.len()..].trim();
                if raw.is_empty() {
                    continue;
                }
                let expanded = if let Some(up) = userprofile {
                    raw.replace("%USERPROFILE%", up)
                        .replace("%userprofile%", up)
                } else {
                    raw.to_string()
                };
                return Some(PathBuf::from(expanded));
            }
        }
    }
    None
}

pub(crate) fn find_latest_pob_xml(builds_dir_env: Option<&str>) -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Some(dir) = builds_dir_env {
        candidates.push(PathBuf::from(dir));
    }
    #[cfg(windows)]
    if let Some(docs) = windows_documents_dir() {
        candidates.push(docs.join("Path of Building (PoE2)").join("Builds"));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(&profile);
        candidates.push(
            p.join("Documents")
                .join("Path of Building (PoE2)")
                .join("Builds"),
        );
        candidates.push(
            p.join("OneDrive")
                .join("Documents")
                .join("Path of Building (PoE2)")
                .join("Builds"),
        );
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(&home);
        candidates.push(
            h.join("Documents")
                .join("Path of Building (PoE2)")
                .join("Builds"),
        );
        candidates.push(
            h.join(".local")
                .join("share")
                .join("Path of Building (PoE2)")
                .join("Builds"),
        );
    }

    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for dir in candidates {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("xml")
                    && let Ok(meta) = entry.metadata()
                    && let Ok(mtime) = meta.modified()
                    && newest.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true)
                {
                    newest = Some((mtime, path));
                }
            }
        }
    }

    newest.map(|(_, p)| p).ok_or_else(|| {
        "No local PoB2 .xml build found. Pass a pobb.in URL, PoB2 export code, or set POB2_BUILDS_DIR."
            .to_string()
    })
}

pub(crate) fn parse_pob_xml(source: &str, xml: &str) -> Result<PobBuildSummary, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut class_name = String::new();
    let mut ascendancy = String::new();
    let mut level = String::new();
    let mut stats = BTreeMap::new();

    let mut active_skill_set: Option<String> = None;
    let mut skill_sets: Vec<(String, Vec<PobSkillGroup>)> = Vec::new();
    let mut current_skill_set: Option<(String, Vec<PobSkillGroup>)> = None;
    let mut root_skills: Vec<PobSkillGroup> = Vec::new();
    let mut current_skill: Option<PobSkillGroup> = None;

    let mut items_by_id: HashMap<String, String> = HashMap::new();
    let mut current_item_id: Option<String> = None;
    let mut current_item_text = String::new();

    let mut active_item_set: Option<String> = None;
    let mut item_sets: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let mut current_item_set: Option<(String, Vec<(String, String)>)> = None;
    let mut root_slots: Vec<(String, String)> = Vec::new();

    let mut active_spec: Option<usize> = None;
    let mut specs: Vec<Vec<String>> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                handle_open_tag(
                    e,
                    false,
                    &mut class_name,
                    &mut ascendancy,
                    &mut level,
                    &mut stats,
                    &mut active_skill_set,
                    &mut skill_sets,
                    &mut current_skill_set,
                    &mut current_skill,
                    &mut current_item_id,
                    &mut current_item_text,
                    &mut active_item_set,
                    &mut item_sets,
                    &mut current_item_set,
                    &mut root_slots,
                    &mut active_spec,
                    &mut specs,
                );
            }
            Ok(Event::Empty(ref e)) => {
                handle_open_tag(
                    e,
                    true,
                    &mut class_name,
                    &mut ascendancy,
                    &mut level,
                    &mut stats,
                    &mut active_skill_set,
                    &mut skill_sets,
                    &mut current_skill_set,
                    &mut current_skill,
                    &mut current_item_id,
                    &mut current_item_text,
                    &mut active_item_set,
                    &mut item_sets,
                    &mut current_item_set,
                    &mut root_slots,
                    &mut active_spec,
                    &mut specs,
                );
            }
            Ok(Event::Text(e)) => {
                if current_item_id.is_some()
                    && let Ok(t) = e.unescape()
                {
                    current_item_text.push_str(&t);
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag.as_str() {
                    "Skill" => {
                        if let Some(sk) = current_skill.take()
                            && !sk.gems.is_empty()
                        {
                            if let Some((_, ref mut list)) = current_skill_set {
                                list.push(sk);
                            } else {
                                root_skills.push(sk);
                            }
                        }
                    }
                    "SkillSet" => {
                        if let Some(set) = current_skill_set.take() {
                            skill_sets.push(set);
                        }
                    }
                    "Item" => {
                        if let Some(id) = current_item_id.take() {
                            items_by_id.insert(id, current_item_text.trim().to_string());
                            current_item_text.clear();
                        }
                    }
                    "ItemSet" => {
                        if let Some(set) = current_item_set.take() {
                            item_sets.push(set);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML parse error: {}", e)),
            _ => {}
        }
        buf.clear();
    }

    let skills = if !skill_sets.is_empty() {
        let chosen_idx = active_skill_set
            .as_deref()
            .and_then(|aid| skill_sets.iter().position(|(id, _)| id == aid))
            .unwrap_or(0);
        skill_sets.swap_remove(chosen_idx).1
    } else {
        root_skills
    };

    let slot_pairs = if !item_sets.is_empty() {
        let chosen_idx = active_item_set
            .as_deref()
            .and_then(|aid| item_sets.iter().position(|(id, _)| id == aid))
            .unwrap_or(0);
        item_sets.swap_remove(chosen_idx).1
    } else {
        root_slots
    };

    let passive_nodes = if !specs.is_empty() {
        let idx = active_spec
            .and_then(|n| n.checked_sub(1))
            .filter(|&i| i < specs.len())
            .unwrap_or(0);
        specs.swap_remove(idx)
    } else {
        Vec::new()
    };

    let mut equipped_items = Vec::new();
    for (slot, iid) in slot_pairs {
        if let Some(raw_item) = items_by_id.get(&iid) {
            let lines: Vec<String> = raw_item
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("Unique ID:"))
                .map(str::to_string)
                .collect();
            equipped_items.push(PobEquippedItem { slot, lines });
        }
    }

    Ok(PobBuildSummary {
        source: source.to_string(),
        class_name,
        ascendancy,
        level,
        stats,
        skills,
        equipped_items,
        passive_nodes_count: passive_nodes.len(),
        passive_nodes,
    })
}

#[allow(clippy::too_many_arguments)]
fn handle_open_tag(
    e: &quick_xml::events::BytesStart<'_>,
    is_empty: bool,
    class_name: &mut String,
    ascendancy: &mut String,
    level: &mut String,
    stats: &mut BTreeMap<String, String>,
    active_skill_set: &mut Option<String>,
    skill_sets: &mut Vec<(String, Vec<PobSkillGroup>)>,
    current_skill_set: &mut Option<(String, Vec<PobSkillGroup>)>,
    current_skill: &mut Option<PobSkillGroup>,
    current_item_id: &mut Option<String>,
    current_item_text: &mut String,
    active_item_set: &mut Option<String>,
    item_sets: &mut Vec<(String, Vec<(String, String)>)>,
    current_item_set: &mut Option<(String, Vec<(String, String)>)>,
    root_slots: &mut Vec<(String, String)>,
    active_spec: &mut Option<usize>,
    specs: &mut Vec<Vec<String>>,
) {
    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
    let attrs = collect_attrs(e);

    match tag.as_str() {
        "Build" => {
            if let Some(v) = attrs.get("className") {
                *class_name = v.clone();
            }
            if let Some(v) = attrs.get("ascendClassName") {
                *ascendancy = v.clone();
            }
            if let Some(v) = attrs.get("level") {
                *level = v.clone();
            }
        }
        "PlayerStat" => {
            if let (Some(st), Some(val)) = (attrs.get("stat"), attrs.get("value"))
                && WANTED_STATS.contains(&st.as_str())
            {
                stats.insert(st.clone(), val.clone());
            }
        }
        "Skills" => {
            if let Some(v) = attrs.get("activeSkillSet") {
                *active_skill_set = Some(v.clone());
            }
        }
        "SkillSet" => {
            let id = attrs.get("id").cloned().unwrap_or_default();
            if is_empty {
                skill_sets.push((id, Vec::new()));
            } else {
                *current_skill_set = Some((id, Vec::new()));
            }
        }
        "Skill" => {
            if !is_empty {
                *current_skill = Some(PobSkillGroup {
                    slot: attrs.get("slot").cloned().unwrap_or_default(),
                    enabled: attrs.get("enabled").map(|s| s != "false").unwrap_or(true),
                    gems: Vec::new(),
                });
            }
        }
        "Gem" => {
            if let Some(sk) = current_skill.as_mut() {
                let name = attrs
                    .get("nameSpec")
                    .filter(|s| !s.is_empty())
                    .or_else(|| attrs.get("skillId"))
                    .cloned()
                    .unwrap_or_else(|| "?".to_string());
                sk.gems.push(PobGem {
                    name,
                    level: attrs.get("level").cloned().unwrap_or_else(|| "?".into()),
                    enabled: attrs.get("enabled").map(|s| s != "false").unwrap_or(true),
                });
            }
        }
        "Items" => {
            if let Some(v) = attrs.get("activeItemSet") {
                *active_item_set = Some(v.clone());
            }
        }
        "Item" => {
            if !is_empty && let Some(id) = attrs.get("id") {
                *current_item_id = Some(id.clone());
                current_item_text.clear();
            }
        }
        "ItemSet" => {
            let id = attrs.get("id").cloned().unwrap_or_default();
            if is_empty {
                item_sets.push((id, Vec::new()));
            } else {
                *current_item_set = Some((id, Vec::new()));
            }
        }
        "Slot" => {
            if let (Some(name), Some(iid)) = (attrs.get("name"), attrs.get("itemId"))
                && iid != "0"
            {
                if let Some((_, list)) = current_item_set.as_mut() {
                    list.push((name.clone(), iid.clone()));
                } else {
                    root_slots.push((name.clone(), iid.clone()));
                }
            }
        }
        "Tree" => {
            if let Some(v) = attrs
                .get("activeSpec")
                .and_then(|s| s.parse::<usize>().ok())
            {
                *active_spec = Some(v);
            }
        }
        "Spec" => {
            let nodes: Vec<String> = attrs
                .get("nodes")
                .map(|s| {
                    s.split(',')
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            specs.push(nodes);
        }
        _ => {}
    }
}

fn collect_attrs(e: &quick_xml::events::BytesStart<'_>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
        if let Ok(val) = attr.unescape_value() {
            map.insert(key, val.to_string());
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    #[test]
    fn decode_pob_code_roundtrip() {
        let xml = r#"<PathOfBuilding><Build level="80" className="Ranger" ascendClassName="Deadeye"/></PathOfBuilding>"#;
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(xml.as_bytes()).unwrap();
        let compressed = enc.finish().unwrap();
        let encoded = base64::engine::general_purpose::URL_SAFE.encode(compressed);

        let decoded = decode_pob_code(&encoded).unwrap();
        assert_eq!(decoded, xml);
    }

    #[test]
    fn parse_pob_xml_respects_active_sets_and_empty_tags() {
        let xml = r#"
        <PathOfBuilding>
            <Build level="92" className="Monk" ascendClassName="Invoker">
                <PlayerStat stat="Life" value="2400"/>
                <PlayerStat stat="TotalDPS" value="150000"/>
            </Build>
            <Tree activeSpec="2">
                <Spec nodes="10,20"/>
                <Spec nodes="100,200,300"/>
            </Tree>
            <Skills activeSkillSet="2">
                <SkillSet id="1">
                    <Skill slot="Weapon 1" enabled="true">
                        <Gem nameSpec="Old Skill" level="5" enabled="true"/>
                    </Skill>
                </SkillSet>
                <SkillSet id="2">
                    <Skill slot="Weapon 1" enabled="true"/>
                    <Skill slot="Body Armour" enabled="true">
                        <Gem nameSpec="Tempest Flurry" level="20" enabled="true"/>
                        <Gem nameSpec="Martial Tempo" level="20" enabled="true"/>
                    </Skill>
                </SkillSet>
            </Skills>
            <Items activeItemSet="2">
                <Item id="99"/>
                <Item id="1">
Rarity: RARE
Old Bow
Shortbow
Item Level: 10
                </Item>
                <Item id="2">
Rarity: RARE
Storm Pillar
Gothic Quarterstaff
Item Level: 82
Physical Damage: 120-240
Attacks per Second: 1.50
                </Item>
                <ItemSet id="1">
                    <Slot name="Weapon 1" itemId="1"/>
                </ItemSet>
                <ItemSet id="2">
                    <Slot name="Weapon 1" itemId="2"/>
                </ItemSet>
            </Items>
        </PathOfBuilding>
        "#;

        let summary = parse_pob_xml("test", xml).unwrap();
        assert_eq!(summary.class_name, "Monk");
        assert_eq!(summary.ascendancy, "Invoker");
        assert_eq!(summary.level, "92");
        assert_eq!(summary.passive_nodes, vec!["100", "200", "300"]);
        assert_eq!(summary.skills.len(), 1);
        assert_eq!(summary.skills[0].gems[0].name, "Tempest Flurry");
        assert_eq!(summary.equipped_items.len(), 1);
        assert!(
            summary.equipped_items[0]
                .lines
                .iter()
                .any(|l| l == "Storm Pillar")
        );
    }

    #[test]
    fn parses_redirected_windows_documents_registry_output() {
        let redirected = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders\r\n    Personal    REG_EXPAND_SZ    E:\\Documents\r\n";
        assert_eq!(
            parse_windows_reg_personal(redirected, Some(r"C:\Users\nikit")),
            Some(PathBuf::from(r"E:\Documents"))
        );

        let expanded = "    Personal    REG_EXPAND_SZ    %USERPROFILE%\\Documents\n";
        assert_eq!(
            parse_windows_reg_personal(expanded, Some(r"C:\Users\nikit")),
            Some(PathBuf::from(r"C:\Users\nikit\Documents"))
        );
    }
}
