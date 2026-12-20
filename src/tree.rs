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
}

#[derive(Debug, Deserialize)]
struct RawNode {
    #[serde(default)]
    skill: Option<u32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    stats: Vec<String>,
    #[serde(default, rename = "isNotable")]
    is_notable: bool,
    #[serde(default, rename = "isKeystone")]
    is_keystone: bool,
    #[serde(default, rename = "isJewelSocket")]
    is_jewel_socket: bool,
    #[serde(default, rename = "ascendancyName")]
    ascendancy_name: Option<String>,
    #[serde(default)]
    connections: Vec<RawConn>,
}

#[derive(Debug, Deserialize)]
struct RawConn {
    id: u32,
}

#[derive(Debug)]
struct TreeNode {
    name: Option<String>,
    stats: Vec<String>,
    is_notable: bool,
    is_keystone: bool,
    is_jewel_socket: bool,
    ascendancy_name: Option<String>,
}

#[derive(Debug)]
struct CachedTree {
    mtime: Option<SystemTime>,
    nodes: HashMap<u32, TreeNode>,
    adj: HashMap<u32, Vec<u32>>,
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

    let mut nodes: HashMap<u32, TreeNode> = HashMap::with_capacity(raw.nodes.len());
    let mut adj: HashMap<u32, Vec<u32>> = HashMap::with_capacity(raw.nodes.len());

    for (k, node) in raw.nodes {
        let Some(id) = node.skill.or_else(|| k.parse::<u32>().ok()) else {
            continue;
        };
        for c in &node.connections {
            adj.entry(id).or_default().push(c.id);
            adj.entry(c.id).or_default().push(id);
        }
        nodes.insert(
            id,
            TreeNode {
                name: node.name,
                stats: node.stats,
                is_notable: node.is_notable,
                is_keystone: node.is_keystone,
                is_jewel_socket: node.is_jewel_socket,
                ascendancy_name: node.ascendancy_name,
            },
        );
    }

    let parsed = Arc::new(CachedTree { mtime, nodes, adj });

    if let Ok(mut guard) = tree_cache().lock() {
        guard.insert(path.to_path_buf(), Arc::clone(&parsed));
    }

    Ok(parsed)
}

pub(crate) fn resolve_node_names(
    node_ids: &[u32],
    explicit_tree_path: Option<&str>,
) -> HashMap<u32, String> {
    let Ok(tree_path) = find_tree_json(explicit_tree_path) else {
        return HashMap::new();
    };
    let Ok(tree) = load_tree_cached(&tree_path) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for &id in node_ids {
        if let Some(n) = tree.nodes.get(&id)
            && let Some(ref name) = n.name
        {
            out.insert(id, name.clone());
        }
    }
    out
}

pub fn resolve_passive_tree(
    node_ids: &[u32],
    search_query: Option<&str>,
    max_hops: usize,
    explicit_tree_path: Option<&str>,
) -> Result<ResolvedTreeReport, String> {
    let tree_path = find_tree_json(explicit_tree_path)?;
    let tree = load_tree_cached(&tree_path)?;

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
                name: n.name.clone().unwrap_or_else(|| format!("#{}", id)),
                stats: n.stats.clone(),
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
                if let Some(node_v) = tree.nodes.get(&v)
                    && let Some(ref asc) = node_v.ascendancy_name
                    && !allocated_ascendancies.contains(asc.as_str())
                {
                    continue;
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
                .and_then(|n| n.name.clone())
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
            let name = n.name.clone().unwrap_or_default();
            if let Some(ref needle) = q_low {
                let name_hit = name.to_lowercase().contains(needle);
                let stat_hit = n.stats.iter().any(|st| st.to_lowercase().contains(needle));
                if !name_hit && !stat_hit {
                    return None;
                }
            }
            let stat_weight = (n.stats.len().max(1) as f64) + if n.is_keystone { 2.0 } else { 1.0 };
            let vpp = ((stat_weight / (d as f64)) * 100.0).round() / 100.0;
            Some(PathSuggestion {
                target_id: id,
                target_name: name,
                kind: if n.is_keystone {
                    "Keystone".into()
                } else {
                    "Notable".into()
                },
                stats: n.stats.clone(),
                points_needed: d,
                value_per_point: vpp,
                path_names: build_path(id),
            })
        })
        .collect();
    search_matches.sort_by_key(|s| (s.points_needed, s.target_id));
    search_matches.truncate(15);

    // Global Amulet Instill / Anoint candidates (all unallocated non-ascendancy Notables across the whole tree)
    let mut anoint_candidates: Vec<(usize, ResolvedNode)> = if let Some(ref needle) = q_low {
        tree.nodes
            .iter()
            .filter(|(id, n)| {
                n.is_notable
                    && !n.is_keystone
                    && n.ascendancy_name.is_none()
                    && !allocated_set.contains(id)
            })
            .filter_map(|(&id, n)| {
                let name = n.name.clone().unwrap_or_default();
                let mut score = 0usize;
                if name.to_lowercase().contains(needle) {
                    score += 2;
                }
                for st in &n.stats {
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
                        stats: n.stats.clone(),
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

        let report =
            resolve_passive_tree(&[1], Some("Lightning"), 5, Some(path.to_str().unwrap())).unwrap();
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
}
