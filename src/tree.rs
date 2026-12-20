use serde::{Deserialize, Serialize};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

#[derive(Debug, Deserialize)]
struct RawTree {
    nodes: HashMap<String, RawNode>,
    #[serde(default)]
    groups: Vec<Option<RawGroup>>,
    #[serde(default)]
    constants: Option<RawConstants>,
}

#[derive(Debug, Deserialize)]
struct RawGroup {
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    nodes: Vec<u32>,
}

#[derive(Debug, Deserialize)]
struct RawConstants {
    #[serde(default, rename = "orbitRadii")]
    orbit_radii: Vec<f64>,
    #[serde(default, rename = "skillsPerOrbit")]
    skills_per_orbit: Vec<u32>,
}

#[derive(Debug, Deserialize)]
struct RawNode {
    #[serde(default)]
    skill: Option<u32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    stats: Vec<String>,
    #[serde(default)]
    orbit: Option<usize>,
    #[serde(default, rename = "orbitIndex")]
    orbit_index: Option<u32>,
    #[serde(default)]
    group: Option<usize>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default, rename = "isNotable")]
    is_notable: bool,
    #[serde(default, rename = "isKeystone")]
    is_keystone: bool,
    #[serde(default, rename = "isJewelSocket")]
    is_jewel_socket: bool,
    #[serde(default, rename = "isOnlyImage")]
    is_only_image: bool,
    #[serde(default, rename = "ascendancyName")]
    ascendancy_name: Option<String>,
    #[serde(default)]
    recipe: Vec<String>,
    #[serde(default, rename = "isSwitchable")]
    is_switchable: bool,
    #[serde(default)]
    options: Option<serde_json::Value>,
    #[serde(default)]
    connections: Vec<RawConn>,
}

#[derive(Debug, Deserialize)]
struct RawConn {
    id: u32,
    #[serde(default)]
    orbit: i32,
}

#[derive(Debug, Clone)]
struct SwitchOption {
    name: Option<String>,
    stats: Vec<String>,
    icon: Option<String>,
}

#[derive(Debug)]
struct TreeNode {
    name: Option<String>,
    stats: Vec<String>,
    icon: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    group: Option<usize>,
    group_center: Option<(f64, f64)>,
    orbit: usize,
    orbit_radius: f64,
    is_notable: bool,
    is_keystone: bool,
    is_jewel_socket: bool,
    is_only_image: bool,
    ascendancy_name: Option<String>,
    recipe: Vec<String>,
    class_variants: HashMap<String, SwitchOption>,
}

impl TreeNode {
    fn resolve_variant(
        &self,
        ascendancy_lower: Option<&str>,
        class_lower: Option<&str>,
    ) -> Option<&SwitchOption> {
        if let Some(asc) = ascendancy_lower
            && let Some(opt) = self.class_variants.get(asc)
        {
            return Some(opt);
        }
        if let Some(cls) = class_lower
            && let Some(opt) = self.class_variants.get(cls)
        {
            return Some(opt);
        }
        None
    }

    fn resolved_name(
        &self,
        ascendancy_lower: Option<&str>,
        class_lower: Option<&str>,
    ) -> Option<&str> {
        if let Some(opt) = self.resolve_variant(ascendancy_lower, class_lower)
            && let Some(ref name) = opt.name
        {
            return Some(name.as_str());
        }
        self.name.as_deref()
    }

    fn resolved_stats(
        &self,
        ascendancy_lower: Option<&str>,
        class_lower: Option<&str>,
    ) -> &[String] {
        if let Some(opt) = self.resolve_variant(ascendancy_lower, class_lower) {
            return &opt.stats;
        }
        &self.stats
    }

    fn resolved_icon(
        &self,
        ascendancy_lower: Option<&str>,
        class_lower: Option<&str>,
    ) -> Option<&str> {
        if let Some(opt) = self.resolve_variant(ascendancy_lower, class_lower)
            && let Some(ref ic) = opt.icon
        {
            return Some(ic.as_str());
        }
        self.icon.as_deref()
    }
}

#[derive(Debug)]
struct CachedTree {
    mtime: Option<SystemTime>,
    orbit_radii: Vec<f64>,
    nodes: HashMap<u32, TreeNode>,
    adj: HashMap<u32, Vec<u32>>,
    conn_orbits: HashMap<(u32, u32), i32>,
}

#[derive(Debug, Serialize)]
pub struct ResolvedTreeReport {
    pub tree_json_path: String,
    pub allocated_count: usize,
    pub allocated_notables: Vec<ResolvedNode>,
    pub allocated_keystones: Vec<ResolvedNode>,
    pub allocated_jewel_sockets: usize,
    pub nearest_jewel_sockets: Vec<PathSuggestion>,
    pub search_matches: Vec<PathSuggestion>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anoint_candidates: Vec<ResolvedNode>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ResolvedNode {
    pub id: u32,
    pub name: String,
    pub stats: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anoint_recipe: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PathSuggestion {
    pub target_id: u32,
    pub target_name: String,
    pub kind: String,
    pub stats: Vec<String>,
    pub points_needed: usize,
    pub value_per_point: f64,
    pub path_names: Vec<String>,
}

fn tree_cache() -> &'static Mutex<HashMap<PathBuf, Arc<CachedTree>>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<CachedTree>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load_tree_cached(path: &Path) -> Result<Arc<CachedTree>, String> {
    let mtime = fs::metadata(path).ok().and_then(|m| m.modified().ok());

    if let Ok(guard) = tree_cache().lock()
        && let Some(cached) = guard.get(path)
        && cached.mtime == mtime
    {
        return Ok(Arc::clone(cached));
    }

    let raw_str = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
    let raw: RawTree =
        serde_json::from_str(&raw_str).map_err(|e| format!("Failed to parse tree.json: {}", e))?;

    let orbit_radii = raw
        .constants
        .as_ref()
        .map(|c| c.orbit_radii.clone())
        .unwrap_or_default();
    let skills_per_orbit = raw
        .constants
        .as_ref()
        .map(|c| c.skills_per_orbit.clone())
        .unwrap_or_default();

    let mut group_pos_by_node: HashMap<u32, (f64, f64)> = HashMap::new();
    for g in raw.groups.into_iter().flatten() {
        for nid in g.nodes {
            group_pos_by_node.insert(nid, (g.x, g.y));
        }
    }

    let mut nodes: HashMap<u32, TreeNode> = HashMap::with_capacity(raw.nodes.len());
    let mut adj: HashMap<u32, Vec<u32>> = HashMap::with_capacity(raw.nodes.len());
    let mut conn_orbits: HashMap<(u32, u32), i32> = HashMap::new();

    for (k, node) in raw.nodes {
        let Some(id) = node.skill.or_else(|| k.parse::<u32>().ok()) else {
            continue;
        };
        for c in &node.connections {
            adj.entry(id).or_default().push(c.id);
            adj.entry(c.id).or_default().push(id);
            if c.orbit != 0 {
                conn_orbits.insert((id, c.id), c.orbit);
            }
        }
        let orb = node.orbit.unwrap_or(0);
        let orb_r = orbit_radii.get(orb).copied().unwrap_or(0.0);
        let group_center = group_pos_by_node.get(&id).copied();
        let (x, y) = if let Some((gx, gy)) = group_center {
            let oidx = node.orbit_index.unwrap_or(0);
            let spo = skills_per_orbit.get(orb).copied().unwrap_or(1).max(1);
            let angle = 2.0 * std::f64::consts::PI * (oidx as f64) / (spo as f64);
            (
                Some(gx + orb_r * angle.sin()),
                Some(gy - orb_r * angle.cos()),
            )
        } else {
            (None, None)
        };
        let mut class_variants = HashMap::new();
        if node.is_switchable
            && let Some(serde_json::Value::Object(map)) = node.options
        {
            for (cls_key, val) in map {
                if let Some(obj) = val.as_object() {
                    let opt_name = obj.get("name").and_then(|v| v.as_str()).map(str::to_string);
                    let opt_icon = obj.get("icon").and_then(|v| v.as_str()).map(str::to_string);
                    let opt_stats = obj
                        .get("stats")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    class_variants.insert(
                        cls_key.to_lowercase(),
                        SwitchOption {
                            name: opt_name,
                            stats: opt_stats,
                            icon: opt_icon,
                        },
                    );
                }
            }
        }
        nodes.insert(
            id,
            TreeNode {
                name: node.name,
                stats: node.stats,
                icon: node.icon,
                x,
                y,
                group: node.group,
                group_center,
                orbit: orb,
                orbit_radius: orb_r,
                is_notable: node.is_notable,
                is_keystone: node.is_keystone,
                is_jewel_socket: node.is_jewel_socket,
                is_only_image: node.is_only_image,
                ascendancy_name: node.ascendancy_name,
                recipe: node.recipe,
                class_variants,
            },
        );
    }

    let parsed = Arc::new(CachedTree {
        mtime,
        orbit_radii,
        nodes,
        adj,
        conn_orbits,
    });

    if let Ok(mut guard) = tree_cache().lock() {
        guard.insert(path.to_path_buf(), Arc::clone(&parsed));
    }

    Ok(parsed)
}

pub(crate) fn resolve_node_names(
    node_ids: &[u32],
    class_name: Option<&str>,
    ascendancy: Option<&str>,
    explicit_tree_path: Option<&str>,
) -> HashMap<u32, String> {
    let Ok(tree_path) = find_tree_json(explicit_tree_path) else {
        return HashMap::new();
    };
    let Ok(tree) = load_tree_cached(&tree_path) else {
        return HashMap::new();
    };
    let cls_low = class_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let asc_low = ascendancy
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let mut out = HashMap::new();
    for &id in node_ids {
        if let Some(n) = tree.nodes.get(&id)
            && let Some(name) = n.resolved_name(asc_low.as_deref(), cls_low.as_deref())
        {
            out.insert(id, name.to_string());
        }
    }
    out
}

pub fn resolve_passive_tree(
    node_ids: &[u32],
    search_query: Option<&str>,
    max_hops: usize,
    explicit_tree_path: Option<&str>,
    class_name: Option<&str>,
    ascendancy: Option<&str>,
) -> Result<ResolvedTreeReport, String> {
    let tree_path = find_tree_json(explicit_tree_path)?;
    let tree = load_tree_cached(&tree_path)?;
    let cls_low = class_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let asc_low = ascendancy
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let allocated_set: HashSet<u32> = node_ids.iter().copied().collect();
    let mut allocated_ascendancies: HashSet<&str> = HashSet::new();
    let mut allocated_notables = Vec::new();
    let mut allocated_keystones = Vec::new();
    let mut allocated_jewel_sockets = 0usize;

    for &id in node_ids {
        if let Some(n) = tree.nodes.get(&id) {
            if let Some(ref asc) = n.ascendancy_name {
                allocated_ascendancies.insert(asc.as_str());
            }
            let rn = ResolvedNode {
                id,
                name: n
                    .resolved_name(asc_low.as_deref(), cls_low.as_deref())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("#{}", id)),
                stats: n
                    .resolved_stats(asc_low.as_deref(), cls_low.as_deref())
                    .to_vec(),
                anoint_recipe: Vec::new(),
            };
            if n.is_keystone {
                allocated_keystones.push(rn);
            } else if n.is_notable {
                allocated_notables.push(rn);
            } else if n.is_jewel_socket {
                allocated_jewel_sockets += 1;
            }
        }
    }

    // Multi-source BFS from all allocated nodes (skipping foreign ascendancy trees)
    let mut dist: HashMap<u32, usize> = HashMap::new();
    let mut parent: HashMap<u32, u32> = HashMap::new();
    let mut q: VecDeque<u32> = VecDeque::new();

    for &id in &allocated_set {
        dist.insert(id, 0);
        q.push_back(id);
    }

    let limit = max_hops.clamp(1, 20);
    while let Some(u) = q.pop_front() {
        let d = dist[&u];
        if d >= limit {
            continue;
        }
        if let Some(neighbors) = tree.adj.get(&u) {
            for &v in neighbors {
                if let Some(node_v) = tree.nodes.get(&v) {
                    if node_v.is_only_image {
                        continue;
                    }
                    if let Some(ref asc) = node_v.ascendancy_name
                        && !allocated_ascendancies.contains(asc.as_str())
                    {
                        continue;
                    }
                }
                if let Entry::Vacant(e) = dist.entry(v) {
                    e.insert(d + 1);
                    parent.insert(v, u);
                    q.push_back(v);
                }
            }
        }
    }

    let build_path = |target: u32| -> Vec<String> {
        let mut chain = Vec::new();
        let mut cur = target;
        while let Some(&p) = parent.get(&cur) {
            let label = tree
                .nodes
                .get(&cur)
                .and_then(|n| n.resolved_name(asc_low.as_deref(), cls_low.as_deref()))
                .map(str::to_string)
                .unwrap_or_else(|| format!("#{}", cur));
            chain.push(label);
            if allocated_set.contains(&p) {
                break;
            }
            cur = p;
        }
        chain.reverse();
        chain
    };

    // Nearest unallocated jewel sockets
    let mut nearest_jewels: Vec<PathSuggestion> = dist
        .iter()
        .filter(|(id, d)| **d > 0 && !allocated_set.contains(id))
        .filter_map(|(&id, &d)| {
            let n = tree.nodes.get(&id)?;
            if !n.is_jewel_socket {
                return None;
            }
            Some(PathSuggestion {
                target_id: id,
                target_name: n.name.clone().unwrap_or_else(|| "Jewel Socket".into()),
                kind: "JewelSocket".into(),
                stats: n.stats.clone(),
                points_needed: d,
                value_per_point: ((1.0 / (d as f64)) * 100.0).round() / 100.0,
                path_names: build_path(id),
            })
        })
        .collect();
    nearest_jewels.sort_by_key(|s| (s.points_needed, s.target_id));
    nearest_jewels.truncate(5);

    // Search notables/keystones matching query (or all nearest notables if no query)
    let q_low = search_query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut search_matches: Vec<PathSuggestion> = dist
        .iter()
        .filter(|(id, d)| **d > 0 && !allocated_set.contains(id))
        .filter_map(|(&id, &d)| {
            let n = tree.nodes.get(&id)?;
            if !n.is_notable && !n.is_keystone {
                return None;
            }
            let name = n
                .resolved_name(asc_low.as_deref(), cls_low.as_deref())
                .unwrap_or_default()
                .to_string();
            let stats = n.resolved_stats(asc_low.as_deref(), cls_low.as_deref());
            if let Some(ref needle) = q_low {
                let name_hit = name.to_lowercase().contains(needle);
                let stat_hit = stats.iter().any(|st| st.to_lowercase().contains(needle));
                if !name_hit && !stat_hit {
                    return None;
                }
            }
            let stat_weight = (stats.len().max(1) as f64) + if n.is_keystone { 2.0 } else { 1.0 };
            let vpp = ((stat_weight / (d as f64)) * 100.0).round() / 100.0;
            Some(PathSuggestion {
                target_id: id,
                target_name: name,
                kind: if n.is_keystone {
                    "Keystone".into()
                } else {
                    "Notable".into()
                },
                stats: stats.to_vec(),
                points_needed: d,
                value_per_point: vpp,
                path_names: build_path(id),
            })
        })
        .collect();
    search_matches.sort_by_key(|s| (s.points_needed, s.target_id));
    search_matches.truncate(15);

    // Global Amulet Instill / Anoint candidates (all unallocated non-ascendancy Notables across the whole tree)
    let tree_has_recipes = tree.nodes.values().any(|n| !n.recipe.is_empty());
    let mut anoint_candidates: Vec<(usize, ResolvedNode)> = if let Some(ref needle) = q_low {
        tree.nodes
            .iter()
            .filter(|(id, n)| {
                n.is_notable
                    && !n.is_keystone
                    && !n.is_only_image
                    && n.ascendancy_name.is_none()
                    && !allocated_set.contains(id)
                    && (!tree_has_recipes || !n.recipe.is_empty())
            })
            .filter_map(|(&id, n)| {
                let name = n
                    .resolved_name(asc_low.as_deref(), cls_low.as_deref())
                    .unwrap_or_default()
                    .to_string();
                let stats = n.resolved_stats(asc_low.as_deref(), cls_low.as_deref());
                let mut score = 0usize;
                if name.to_lowercase().contains(needle) {
                    score += 2;
                }
                for st in stats {
                    if st.to_lowercase().contains(needle) {
                        score += 2;
                    }
                }
                if score == 0 {
                    return None;
                }
                // Bonus for distant notables that are expensive to path to manually
                if !dist.contains_key(&id) || dist.get(&id).copied().unwrap_or(99) > 6 {
                    score += 1;
                }
                Some((
                    score,
                    ResolvedNode {
                        id,
                        name,
                        stats: stats.to_vec(),
                        anoint_recipe: n.recipe.clone(),
                    },
                ))
            })
            .collect()
    } else {
        Vec::new()
    };
    anoint_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    let anoint_candidates: Vec<ResolvedNode> = anoint_candidates
        .into_iter()
        .take(10)
        .map(|(_, node)| node)
        .collect();

    Ok(ResolvedTreeReport {
        tree_json_path: tree_path.display().to_string(),
        allocated_count: node_ids.len(),
        allocated_notables,
        allocated_keystones,
        allocated_jewel_sockets,
        nearest_jewel_sockets: nearest_jewels,
        search_matches,
        anoint_candidates,
    })
}

#[derive(Debug, Serialize, Clone)]
pub struct PassiveTreeMapData {
    pub build_title: String,
    pub class_name: String,
    pub ascendancy: String,
    pub level: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    pub allocated_count: usize,
    pub focus_bounds: [i32; 4],    // [min_x, min_y, max_x, max_y]
    pub medallions: Vec<[i32; 3]>, // [cx, cy, radius] for PoE2 cluster rings
    pub nodes: Vec<MapNode>,
    pub edges: Vec<[i32; 5]>, // [u, v, arc_cx, arc_cy, arc_r] (r=0 => straight)
    pub routes: Vec<MapRoute>,
}

#[derive(Debug, Serialize, Clone)]
pub struct MapNode {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<String>,
    pub kind: &'static str, // "small" | "notable" | "keystone" | "jewel"
    pub theme: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub alloc: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recipe: Vec<String>,
}

fn classify_node_theme(name: &str, icon: Option<&str>, stats: &[String]) -> &'static str {
    let mut hay = String::with_capacity(128);
    hay.push_str(name);
    hay.push(' ');
    if let Some(ic) = icon {
        hay.push_str(ic);
        hay.push(' ');
    }
    for s in stats {
        hay.push_str(s);
        hay.push(' ');
    }
    let low = hay.to_lowercase();
    if low.contains("lightning") || low.contains("shock") || low.contains("electr") {
        "lightning"
    } else if low.contains("cold") || low.contains("freeze") || low.contains("chill") {
        "cold"
    } else if low.contains("fire") || low.contains("ignite") || low.contains("burn") {
        "fire"
    } else if low.contains("chaos") || low.contains("poison") || low.contains("wither") {
        "chaos"
    } else if low.contains("maximum life")
        || low.contains("life regen")
        || low.contains("life flask")
    {
        "life"
    } else if low.contains("energy shield") {
        "es"
    } else if low.contains("evasion")
        || low.contains("deflect")
        || low.contains("blind")
        || low.contains("stealth")
    {
        "evasion"
    } else if low.contains("armour") || low.contains("block") || low.contains("stun") {
        "armour"
    } else if low.contains("critical") || low.contains("crit") {
        "crit"
    } else if low.contains("bow")
        || low.contains("quiver")
        || low.contains("projectile")
        || low.contains("crossbow")
    {
        "bow"
    } else if low.contains("mana") || low.contains("spirit") {
        "mana"
    } else if low.contains("attribute")
        || low.contains("dexterity")
        || low.contains("strength")
        || low.contains("intelligence")
    {
        "attr"
    } else {
        "default"
    }
}

fn compute_edge_arc(
    u: u32,
    v: u32,
    nu: &TreeNode,
    nv: &TreeNode,
    tree: &CachedTree,
) -> (i32, i32, i32) {
    let (Some(x1), Some(y1), Some(x2), Some(y2)) = (nu.x, nu.y, nv.x, nv.y) else {
        return (0, 0, 0);
    };

    // 1. Explicit curved connection orbit in tree.json
    let explicit_orb = tree
        .conn_orbits
        .get(&(u, v))
        .copied()
        .or_else(|| tree.conn_orbits.get(&(v, u)).map(|o| -o))
        .unwrap_or(0);

    if explicit_orb != 0 {
        let abs_orb = explicit_orb.unsigned_abs() as usize;
        let r = tree.orbit_radii.get(abs_orb).copied().unwrap_or(0.0);
        let dx = x2 - x1;
        let dy = y2 - y1;
        let dist = dx.hypot(dy);
        if r > 0.0 && dist > 1.0 && dist < 2.0 * r {
            let mx = (x1 + x2) * 0.5;
            let my = (y1 + y2) * 0.5;
            let h = (r * r - (dist * 0.5) * (dist * 0.5)).max(0.0).sqrt();
            let perp_x = -dy / dist;
            let perp_y = dx / dist;
            let sign = if explicit_orb > 0 { 1.0 } else { -1.0 };
            let cx = mx + sign * perp_x * h;
            let cy = my + sign * perp_y * h;
            return (cx.round() as i32, cy.round() as i32, r.round() as i32);
        }
    }

    // 2. Same group & same orbit => smooth circular orbit arc
    if nu.group.is_some()
        && nu.group == nv.group
        && nu.orbit > 0
        && nu.orbit == nv.orbit
        && nu.orbit_radius > 0.0
        && let Some((gx, gy)) = nu.group_center
    {
        return (
            gx.round() as i32,
            gy.round() as i32,
            nu.orbit_radius.round() as i32,
        );
    }

    (0, 0, 0)
}

#[derive(Debug, Serialize, Clone)]
pub struct MapRoute {
    pub target_id: u32,
    pub target_name: String,
    pub kind: String,
    pub stats: Vec<String>,
    pub points_needed: usize,
    pub value_per_point: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anoint_recipe: Vec<String>,
    pub path_ids: Vec<u32>,
    pub path_names: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn build_passive_tree_map(
    node_ids: &[u32],
    build_title: &str,
    class_name: &str,
    ascendancy: &str,
    level: &str,
    search_query: Option<&str>,
    max_hops: usize,
    max_routes: usize,
    explicit_tree_path: Option<&str>,
) -> Result<PassiveTreeMapData, String> {
    let tree_path = find_tree_json(explicit_tree_path)?;
    let tree = load_tree_cached(&tree_path)?;

    let cls_low = {
        let s = class_name.trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_lowercase())
        }
    };
    let asc_low = {
        let s = ascendancy.trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_lowercase())
        }
    };

    let allocated_set: HashSet<u32> = node_ids.iter().copied().collect();
    let mut allocated_ascendancies: HashSet<&str> = HashSet::new();
    for &id in &allocated_set {
        if let Some(n) = tree.nodes.get(&id)
            && let Some(ref asc) = n.ascendancy_name
        {
            allocated_ascendancies.insert(asc.as_str());
        }
    }

    // Multi-source BFS from all allocated nodes
    let mut dist: HashMap<u32, usize> = HashMap::new();
    let mut parent: HashMap<u32, u32> = HashMap::new();
    let mut q: VecDeque<u32> = VecDeque::new();
    for &id in &allocated_set {
        dist.insert(id, 0);
        q.push_back(id);
    }

    let limit = max_hops.clamp(1, 20);
    while let Some(u) = q.pop_front() {
        let d = dist[&u];
        if d >= limit {
            continue;
        }
        if let Some(neighbors) = tree.adj.get(&u) {
            for &v in neighbors {
                if let Some(node_v) = tree.nodes.get(&v) {
                    if node_v.is_only_image {
                        continue;
                    }
                    if let Some(ref asc) = node_v.ascendancy_name
                        && !allocated_ascendancies.contains(asc.as_str())
                    {
                        continue;
                    }
                }
                if let Entry::Vacant(e) = dist.entry(v) {
                    e.insert(d + 1);
                    parent.insert(v, u);
                    q.push_back(v);
                }
            }
        }
    }

    let build_path_ids = |target: u32| -> Vec<u32> {
        let mut chain = Vec::new();
        let mut cur = target;
        while let Some(&p) = parent.get(&cur) {
            chain.push(cur);
            if allocated_set.contains(&p) {
                chain.push(p);
                break;
            }
            cur = p;
        }
        chain.reverse();
        chain
    };

    let q_low = search_query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut routes: Vec<MapRoute> = dist
        .iter()
        .filter(|(id, d)| **d > 0 && !allocated_set.contains(id))
        .filter_map(|(&id, &d)| {
            let n = tree.nodes.get(&id)?;
            if (!n.is_notable && !n.is_keystone && !n.is_jewel_socket)
                || n.ascendancy_name.is_some()
            {
                return None;
            }
            // Skip jewel sockets unless specifically searched
            if n.is_jewel_socket
                && q_low
                    .as_deref()
                    .map(|q| !q.contains("jewel"))
                    .unwrap_or(true)
            {
                return None;
            }
            let name = n
                .resolved_name(asc_low.as_deref(), cls_low.as_deref())
                .unwrap_or_default()
                .to_string();
            let stats = n.resolved_stats(asc_low.as_deref(), cls_low.as_deref());
            if let Some(ref needle) = q_low {
                let name_hit = name.to_lowercase().contains(needle);
                let stat_hit = stats.iter().any(|st| st.to_lowercase().contains(needle));
                if !name_hit && !stat_hit {
                    return None;
                }
            }
            let stat_weight = (stats.len().max(1) as f64) + if n.is_keystone { 2.0 } else { 1.0 };
            let vpp = ((stat_weight / (d as f64)) * 100.0).round() / 100.0;
            let path_ids = build_path_ids(id);
            let path_names: Vec<String> = path_ids
                .iter()
                .skip(1)
                .map(|&pid| {
                    tree.nodes
                        .get(&pid)
                        .and_then(|pn| pn.resolved_name(asc_low.as_deref(), cls_low.as_deref()))
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("#{}", pid))
                })
                .collect();
            Some(MapRoute {
                target_id: id,
                target_name: name,
                kind: if n.is_keystone {
                    "Keystone".into()
                } else if n.is_jewel_socket {
                    "JewelSocket".into()
                } else {
                    "Notable".into()
                },
                stats: stats.to_vec(),
                points_needed: d,
                value_per_point: vpp,
                anoint_recipe: n.recipe.clone(),
                path_ids,
                path_names,
            })
        })
        .collect();

    routes.sort_by(|a, b| {
        a.points_needed
            .cmp(&b.points_needed)
            .then_with(|| b.value_per_point.total_cmp(&a.value_per_point))
            .then_with(|| a.target_id.cmp(&b.target_id))
    });
    routes.truncate(max_routes.clamp(1, 10));

    // Focus bounding box around main-tree (non-ascendancy) allocated nodes + route nodes
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut must_include: HashSet<u32> = HashSet::new();
    for &id in &allocated_set {
        if let Some(n) = tree.nodes.get(&id)
            && n.ascendancy_name.is_none()
            && let (Some(x), Some(y)) = (n.x, n.y)
        {
            must_include.insert(id);
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    for r in &routes {
        for &pid in &r.path_ids {
            if let Some(n) = tree.nodes.get(&pid)
                && n.ascendancy_name.is_none()
                && let (Some(x), Some(y)) = (n.x, n.y)
            {
                must_include.insert(pid);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    if !min_x.is_finite() {
        min_x = -2000.0;
        min_y = -2000.0;
        max_x = 2000.0;
        max_y = 2000.0;
    }

    let pad_x = 2400.0;
    let pad_y = 1800.0;
    let bx0 = min_x - pad_x;
    let by0 = min_y - pad_y;
    let bx1 = max_x + pad_x;
    let by1 = max_y + pad_y;

    let mut included_ids: HashSet<u32> = HashSet::new();
    let mut map_nodes: Vec<MapNode> = Vec::new();
    let mut group_medallions: HashMap<usize, (f64, f64, f64, usize)> = HashMap::new();
    for (&id, n) in &tree.nodes {
        if n.is_only_image || n.ascendancy_name.is_some() {
            continue;
        }
        let (Some(x), Some(y)) = (n.x, n.y) else {
            continue;
        };
        if must_include.contains(&id) || (x >= bx0 && x <= bx1 && y >= by0 && y <= by1) {
            included_ids.insert(id);
            if let (Some(gid), Some((gx, gy))) = (n.group, n.group_center)
                && n.orbit_radius > 0.0
                && n.orbit_radius <= 520.0
            {
                let entry = group_medallions
                    .entry(gid)
                    .or_insert((gx, gy, n.orbit_radius, 0));
                entry.2 = entry.2.max(n.orbit_radius);
                entry.3 += 1;
            }
            let kind = if n.is_keystone {
                "keystone"
            } else if n.is_notable {
                "notable"
            } else if n.is_jewel_socket {
                "jewel"
            } else {
                "small"
            };
            let resolved_name = n
                .resolved_name(asc_low.as_deref(), cls_low.as_deref())
                .unwrap_or("");
            let resolved_stats = n.resolved_stats(asc_low.as_deref(), cls_low.as_deref());
            let resolved_icon = n.resolved_icon(asc_low.as_deref(), cls_low.as_deref());
            let theme = classify_node_theme(resolved_name, resolved_icon, resolved_stats);
            let compact_icon = resolved_icon.map(|ic| {
                let no_ext = ic.strip_suffix(".dds").unwrap_or(ic);
                no_ext
                    .strip_prefix("Art/2DArt/SkillIcons/")
                    .unwrap_or(no_ext)
                    .to_string()
            });
            map_nodes.push(MapNode {
                id,
                x: x.round() as i32,
                y: y.round() as i32,
                name: resolved_name.to_string(),
                stats: resolved_stats.to_vec(),
                kind,
                theme,
                icon: compact_icon,
                alloc: allocated_set.contains(&id),
                recipe: n.recipe.clone(),
            });
        }
    }
    map_nodes.sort_by_key(|n| n.id);

    let mut medallions: Vec<[i32; 3]> = group_medallions
        .into_values()
        .filter(|(_, _, _, cnt)| *cnt >= 2)
        .map(|(gx, gy, r, _)| {
            [
                gx.round() as i32,
                gy.round() as i32,
                (r + 55.0).round() as i32,
            ]
        })
        .collect();
    medallions.sort();

    let mut edge_set: HashSet<(u32, u32)> = HashSet::new();
    for &u in &included_ids {
        if let Some(neighbors) = tree.adj.get(&u) {
            for &v in neighbors {
                if u < v && included_ids.contains(&v) {
                    edge_set.insert((u, v));
                }
            }
        }
    }
    let mut edges: Vec<[i32; 5]> = edge_set
        .into_iter()
        .filter_map(|(u, v)| {
            let nu = tree.nodes.get(&u)?;
            let nv = tree.nodes.get(&v)?;
            let (cx, cy, r) = compute_edge_arc(u, v, nu, nv, &tree);
            Some([u as i32, v as i32, cx, cy, r])
        })
        .collect();
    edges.sort();

    Ok(PassiveTreeMapData {
        build_title: build_title.to_string(),
        class_name: class_name.to_string(),
        ascendancy: ascendancy.to_string(),
        level: level.to_string(),
        search: q_low,
        allocated_count: node_ids.len(),
        focus_bounds: [
            (min_x - 500.0).round() as i32,
            (min_y - 500.0).round() as i32,
            (max_x + 500.0).round() as i32,
            (max_y + 500.0).round() as i32,
        ],
        medallions,
        nodes: map_nodes,
        edges,
        routes,
    })
}

pub(crate) fn version_sort_key(ver: &str) -> Vec<(u8, u64, String)> {
    ver.split(['_', '.', '-'])
        .map(|part| match part.parse::<u64>() {
            Ok(n) => (0, n, String::new()),
            Err(_) => (1, 0, part.to_lowercase()),
        })
        .collect()
}

pub(crate) fn find_tree_json(explicit: Option<&str>) -> Result<PathBuf, String> {
    if let Some(p) = explicit.filter(|s| !s.trim().is_empty()) {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Ok(pb);
        }
        return Err(format!("tree.json not found at '{}'", p));
    }
    if let Ok(env_p) = std::env::var("POB2_TREE_JSON") {
        let pb = PathBuf::from(&env_p);
        if pb.exists() {
            return Ok(pb);
        }
    }

    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Path of Building Community (PoE2)")
                .join("TreeData"),
        );
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(
            PathBuf::from(local)
                .join("Programs")
                .join("Path of Building Community (PoE2)")
                .join("TreeData"),
        );
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        roots.push(
            h.join(".local")
                .join("share")
                .join("Path of Building Community (PoE2)")
                .join("TreeData"),
        );
        roots.push(
            h.join("Library")
                .join("Application Support")
                .join("Path of Building Community (PoE2)")
                .join("TreeData"),
        );
    }

    let mut versions: Vec<(String, PathBuf)> = Vec::new();
    for root in roots {
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("tree.json");
                if candidate.exists() {
                    let ver = entry.file_name().to_string_lossy().to_string();
                    versions.push((ver, candidate));
                }
            }
        }
    }

    versions.sort_by_key(|(ver, _)| version_sort_key(ver));
    versions.pop().map(|(_, p)| p).ok_or_else(|| {
        "Could not find PoB2 tree.json. Install Path of Building (PoE2) or set POB2_TREE_JSON."
            .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_sort_key_orders_numerically() {
        let mut vers = vec!["0_2", "0_10", "0_3_1", "0_3_0"];
        vers.sort_by_key(|v| version_sort_key(v));
        assert_eq!(vers, vec!["0_2", "0_3_0", "0_3_1", "0_10"]);
    }

    #[test]
    fn resolve_passive_tree_bfs_skips_foreign_ascendancy() {
        let tree_json = r#"{
            "nodes": {
                "1": { "skill": 1, "name": "Start", "connections": [{"id": 2}, {"id": 5}] },
                "2": { "skill": 2, "name": "Small Dex", "connections": [{"id": 3}, {"id": 4}] },
                "3": { "skill": 3, "name": "Lightning Rod", "isNotable": true, "stats": ["+20% Lightning Damage"], "connections": [] },
                "4": { "skill": 4, "name": "Jewel Socket", "isJewelSocket": true, "connections": [] },
                "5": { "skill": 5, "name": "Foreign Ascendancy Node", "isNotable": true, "ascendancyName": "Blood Mage", "stats": ["+50% Lightning Damage"], "connections": [] }
            }
        }"#;

        let path = std::env::temp_dir().join("poe2_mcp_test_tree.json");
        fs::write(&path, tree_json).unwrap();

        let report = resolve_passive_tree(
            &[1],
            Some("Lightning"),
            5,
            Some(path.to_str().unwrap()),
            None,
            None,
        )
        .unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(report.nearest_jewel_sockets.len(), 1);
        assert_eq!(report.nearest_jewel_sockets[0].target_id, 4);
        assert_eq!(report.nearest_jewel_sockets[0].points_needed, 2);

        assert_eq!(report.search_matches.len(), 1);
        assert_eq!(report.search_matches[0].target_name, "Lightning Rod");
        assert!(report.search_matches[0].value_per_point > 0.0);
        assert_eq!(report.anoint_candidates.len(), 1);
        assert_eq!(report.anoint_candidates[0].name, "Lightning Rod");
    }

    #[test]
    fn resolve_passive_tree_applies_class_switchable_variants() {
        let tree_json = r#"{
            "nodes": {
                "1": { "skill": 1, "name": "Start", "connections": [{"id": 2}] },
                "2": {
                    "skill": 2,
                    "name": "Essence of the Mountain",
                    "isNotable": true,
                    "isSwitchable": true,
                    "recipe": ["Paranoia", "Greed", "Isolation"],
                    "stats": ["Gain 5% of Damage as Extra Cold Damage"],
                    "options": {
                        "Shadow": {
                            "id": 53204,
                            "name": "Paralysed in Fear",
                            "stats": ["20% increased Blind Duration", "Enemies are Intimidated for 4 seconds when you Immobilise them"]
                        },
                        "Abyssal Lich": {
                            "id": 99999,
                            "name": "Abyssal Variant",
                            "stats": ["25% increased Chaos Damage"]
                        }
                    },
                    "connections": []
                }
            }
        }"#;

        let path = std::env::temp_dir().join("poe2_mcp_test_switchable_tree.json");
        fs::write(&path, tree_json).unwrap();

        let shadow_report = resolve_passive_tree(
            &[1],
            Some("Blind"),
            3,
            Some(path.to_str().unwrap()),
            Some("Shadow"),
            Some("Infiltrator"),
        )
        .unwrap();
        let lich_report = resolve_passive_tree(
            &[1],
            Some("Chaos"),
            3,
            Some(path.to_str().unwrap()),
            Some("Witch"),
            Some("Abyssal Lich"),
        )
        .unwrap();
        let monk_report = resolve_passive_tree(
            &[1],
            Some("Cold"),
            3,
            Some(path.to_str().unwrap()),
            Some("Monk"),
            None,
        )
        .unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(shadow_report.search_matches.len(), 1);
        assert_eq!(
            shadow_report.search_matches[0].target_name,
            "Paralysed in Fear"
        );
        assert!(
            shadow_report.search_matches[0]
                .stats
                .iter()
                .any(|s| s.contains("Intimidated"))
        );
        assert_eq!(
            shadow_report.anoint_candidates[0].anoint_recipe,
            vec!["Paranoia", "Greed", "Isolation"]
        );

        assert_eq!(lich_report.search_matches.len(), 1);
        assert_eq!(lich_report.search_matches[0].target_name, "Abyssal Variant");

        assert_eq!(monk_report.search_matches.len(), 1);
        assert_eq!(
            monk_report.search_matches[0].target_name,
            "Essence of the Mountain"
        );
    }
}
