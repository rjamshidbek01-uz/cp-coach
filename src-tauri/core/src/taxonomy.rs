//! Unified topic taxonomy, platform-tag mapping, curated prerequisite graph
//! and per-platform difficulty calibration.

use crate::db::Db;
use crate::error::Result;
use rusqlite::params;

/// (id, display name, analysis group)
pub const TOPICS: &[(&str, &str, &str)] = &[
    ("implementation", "Implementation", "implementation"),
    ("brute_force", "Brute force", "implementation"),
    ("constructive", "Constructive", "greedy"),
    ("greedy", "Greedy", "greedy"),
    ("sorting", "Sorting", "greedy"),
    ("binary_search", "Binary search", "binary_search"),
    ("ternary_search", "Ternary search", "binary_search"),
    ("two_pointers", "Two pointers / sliding window", "two_pointers"),
    ("prefix_sums", "Prefix sums", "data_structures"),
    ("difference_arrays", "Difference arrays", "data_structures"),
    ("bit_manipulation", "Bit manipulation", "implementation"),
    ("sweep_line", "Sweep line", "advanced"),
    ("divide_and_conquer", "Divide and conquer", "advanced"),
    ("meet_in_middle", "Meet in the middle", "advanced"),
    ("interactive", "Interactive", "implementation"),
    ("games", "Game theory", "math"),
    ("dp_basic", "Dynamic programming (basics)", "dp"),
    ("knapsack", "Knapsack DP", "dp"),
    ("dp_bitmask", "Bitmask DP", "dp"),
    ("dp_intervals", "Interval DP", "dp"),
    ("dp_digit", "Digit DP", "dp"),
    ("dp_dag", "DP on DAGs", "dp"),
    ("tree_dp", "Tree DP", "dp"),
    ("rerooting", "Rerooting DP", "dp"),
    ("dp_optimization", "DP optimisations (D&C, Knuth)", "dp"),
    ("convex_hull_trick", "Convex hull trick / Li Chao", "dp"),
    ("expected_value", "Expected value / probability DP", "combinatorics"),
    ("graph_basics", "Graph representation & traversal", "graphs"),
    ("dfs", "DFS", "graphs"),
    ("bfs", "BFS", "graphs"),
    ("shortest_paths", "Shortest paths", "graphs"),
    ("mst", "Minimum spanning tree", "graphs"),
    ("dsu", "Disjoint set union", "data_structures"),
    ("topological_sort", "Topological sort", "graphs"),
    ("scc", "Strongly connected components", "graphs"),
    ("bridges", "Bridges & articulation points", "graphs"),
    ("two_sat", "2-SAT", "graphs"),
    ("euler_path", "Euler paths", "graphs"),
    ("flows", "Flows & matching", "advanced"),
    ("tree_basics", "Tree fundamentals", "trees"),
    ("euler_tour", "Euler tour (tree flattening)", "trees"),
    ("binary_lifting", "Binary lifting", "trees"),
    ("lca", "Lowest common ancestor", "trees"),
    ("hld", "Heavy-light decomposition", "trees"),
    ("centroid", "Centroid decomposition", "trees"),
    ("small_to_large", "Small-to-large merging", "trees"),
    ("virtual_tree", "Virtual (auxiliary) tree", "trees"),
    ("stacks_queues", "Stacks, queues, monotonic stack", "data_structures"),
    ("heaps", "Priority queues", "data_structures"),
    ("coordinate_compression", "Coordinate compression", "data_structures"),
    ("fenwick", "Fenwick tree", "segment_trees"),
    ("segment_tree", "Segment tree", "segment_trees"),
    ("lazy_propagation", "Lazy propagation", "segment_trees"),
    ("segment_tree_beats", "Advanced segment trees (merging, beats)", "segment_trees"),
    ("persistent_ds", "Persistent data structures", "segment_trees"),
    ("sparse_table", "Sparse table", "data_structures"),
    ("sqrt_decomposition", "Sqrt decomposition / Mo's", "data_structures"),
    ("treap", "Balanced BST / treap", "data_structures"),
    ("number_theory", "Number theory", "number_theory"),
    ("modular_arithmetic", "Modular arithmetic & inverses", "number_theory"),
    ("sieve", "Sieve & factorisation", "number_theory"),
    ("gcd", "GCD / extended Euclid", "number_theory"),
    ("crt", "Chinese remainder theorem", "number_theory"),
    ("combinatorics", "Combinatorics", "combinatorics"),
    ("inclusion_exclusion", "Inclusion–exclusion", "combinatorics"),
    ("matrix_expo", "Matrix exponentiation", "combinatorics"),
    ("fft", "FFT / NTT", "advanced"),
    ("string_basics", "String fundamentals", "strings"),
    ("hashing", "String hashing", "strings"),
    ("kmp_z", "Prefix function / Z-function", "strings"),
    ("trie", "Trie", "strings"),
    ("suffix_structures", "Suffix arrays / automata", "strings"),
    ("aho_corasick", "Aho–Corasick", "strings"),
    ("geometry", "Computational geometry", "geometry"),
    ("convex_hull", "Convex hull", "geometry"),
    ("math", "Math (general)", "number_theory"),
    ("graphs", "Graphs (general)", "graphs"),
    ("trees", "Trees (general)", "trees"),
    ("data_structures", "Data structures (general)", "data_structures"),
    ("strings", "Strings (general)", "strings"),
];

/// Analysis groups used in reports (key, label).
pub const GROUPS: &[(&str, &str)] = &[
    ("dp", "Dynamic programming"),
    ("graphs", "Graph algorithms"),
    ("trees", "Trees"),
    ("data_structures", "Data structures"),
    ("segment_trees", "Segment trees"),
    ("number_theory", "Number theory"),
    ("combinatorics", "Combinatorics"),
    ("greedy", "Greedy"),
    ("binary_search", "Binary search"),
    ("two_pointers", "Two pointers"),
    ("geometry", "Geometry"),
    ("strings", "Strings"),
    ("advanced", "Advanced algorithms"),
    ("implementation", "Implementation"),
];

pub fn group_of(topic: &str) -> Option<&'static str> {
    TOPICS.iter().find(|t| t.0 == topic).map(|t| t.2)
}

pub fn topic_name(topic: &str) -> String {
    TOPICS.iter().find(|t| t.0 == topic).map(|t| t.1.to_string()).unwrap_or_else(|| topic.to_string())
}

/// Curated prerequisite edges (from -> to means `from` is a prerequisite of `to`).
pub const PREREQS: &[(&str, &str)] = &[
    ("graph_basics", "dfs"),
    ("graph_basics", "bfs"),
    ("bfs", "shortest_paths"),
    ("heaps", "shortest_paths"),
    ("dfs", "topological_sort"),
    ("dfs", "scc"),
    ("dfs", "bridges"),
    ("scc", "two_sat"),
    ("dfs", "euler_path"),
    ("dsu", "mst"),
    ("sorting", "mst"),
    ("shortest_paths", "flows"),
    ("bfs", "flows"),
    ("dfs", "tree_basics"),
    ("tree_basics", "euler_tour"),
    ("dfs", "euler_tour"),
    ("tree_basics", "binary_lifting"),
    ("binary_lifting", "lca"),
    ("euler_tour", "lca"),
    ("sparse_table", "lca"),
    ("lca", "hld"),
    ("segment_tree", "hld"),
    ("euler_tour", "hld"),
    ("tree_basics", "centroid"),
    ("divide_and_conquer", "centroid"),
    ("tree_basics", "small_to_large"),
    ("lca", "virtual_tree"),
    ("euler_tour", "virtual_tree"),
    ("prefix_sums", "difference_arrays"),
    ("prefix_sums", "fenwick"),
    ("prefix_sums", "segment_tree"),
    ("divide_and_conquer", "segment_tree"),
    ("segment_tree", "lazy_propagation"),
    ("lazy_propagation", "segment_tree_beats"),
    ("segment_tree", "persistent_ds"),
    ("segment_tree", "sqrt_decomposition"),
    ("sorting", "coordinate_compression"),
    ("coordinate_compression", "sweep_line"),
    ("segment_tree", "sweep_line"),
    ("sorting", "binary_search"),
    ("binary_search", "ternary_search"),
    ("sorting", "two_pointers"),
    ("sorting", "greedy"),
    ("brute_force", "dp_basic"),
    ("dp_basic", "knapsack"),
    ("dp_basic", "dp_bitmask"),
    ("bit_manipulation", "dp_bitmask"),
    ("dp_basic", "dp_intervals"),
    ("dp_basic", "dp_digit"),
    ("dp_basic", "dp_dag"),
    ("topological_sort", "dp_dag"),
    ("dp_basic", "tree_dp"),
    ("tree_basics", "tree_dp"),
    ("tree_dp", "rerooting"),
    ("dp_basic", "dp_optimization"),
    ("divide_and_conquer", "dp_optimization"),
    ("dp_basic", "convex_hull_trick"),
    ("convex_hull", "convex_hull_trick"),
    ("dp_basic", "expected_value"),
    ("combinatorics", "expected_value"),
    ("gcd", "modular_arithmetic"),
    ("modular_arithmetic", "combinatorics"),
    ("combinatorics", "inclusion_exclusion"),
    ("bit_manipulation", "inclusion_exclusion"),
    ("modular_arithmetic", "crt"),
    ("gcd", "crt"),
    ("number_theory", "sieve"),
    ("modular_arithmetic", "matrix_expo"),
    ("dp_basic", "matrix_expo"),
    ("modular_arithmetic", "fft"),
    ("divide_and_conquer", "fft"),
    ("string_basics", "hashing"),
    ("modular_arithmetic", "hashing"),
    ("string_basics", "kmp_z"),
    ("string_basics", "trie"),
    ("trie", "aho_corasick"),
    ("kmp_z", "aho_corasick"),
    ("sorting", "suffix_structures"),
    ("hashing", "suffix_structures"),
    ("geometry", "convex_hull"),
    ("sorting", "convex_hull"),
    ("brute_force", "meet_in_middle"),
    ("sorting", "meet_in_middle"),
    ("stacks_queues", "two_pointers"),
    ("binary_search", "treap"),
    ("segment_tree", "treap"),
];

/// Related (non-prerequisite) links.
pub const RELATED: &[(&str, &str)] = &[
    ("fenwick", "segment_tree"),
    ("sparse_table", "segment_tree"),
    ("dsu", "small_to_large"),
    ("hashing", "kmp_z"),
    ("binary_search", "two_pointers"),
    ("greedy", "constructive"),
    ("bfs", "dfs"),
    ("centroid", "hld"),
];

pub fn seed(db: &Db) -> Result<()> {
    let c = db.conn();
    let tx = c.unchecked_transaction()?;
    for (id, name, group) in TOPICS {
        tx.execute(
            "INSERT INTO topics(id,name,category) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=excluded.name, category=excluded.category",
            params![id, name, group],
        )?;
    }
    for (a, b) in PREREQS {
        tx.execute(
            "INSERT OR IGNORE INTO topic_edges(from_topic,to_topic,relation,origin,status) VALUES(?1,?2,'prerequisite','curated','approved')",
            params![a, b],
        )?;
    }
    for (a, b) in RELATED {
        tx.execute(
            "INSERT OR IGNORE INTO topic_edges(from_topic,to_topic,relation,origin,status) VALUES(?1,?2,'related','curated','approved')",
            params![a, b],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Map a platform tag to unified topics.
pub fn map_tag(tag: &str) -> Vec<&'static str> {
    let t = tag.trim().to_lowercase();
    let v: &[&str] = match t.as_str() {
        "implementation" | "ad hoc" | "simulation" | "expression parsing" | "schedules" | "oson" => &["implementation"],
        "brute force" | "brute-force" | "recursion" | "complete search" => &["brute_force"],
        "constructive algorithms" | "constructive" | "construction problems" => &["constructive"],
        "greedy" | "greedy algorithms" => &["greedy"],
        "sortings" | "sorting" | "sorting and searching" => &["sorting"],
        "binary search" => &["binary_search"],
        "ternary search" => &["ternary_search"],
        "two pointers" | "sliding window problems" | "sliding window" => &["two_pointers"],
        "prefix sums" => &["prefix_sums"],
        "bitmasks" | "bitwise operations" | "bit manipulation" => &["bit_manipulation"],
        "divide and conquer" => &["divide_and_conquer"],
        "meet-in-the-middle" => &["meet_in_middle"],
        "interactive" | "interactive problems" => &["interactive"],
        "games" | "game theory" => &["games"],
        "dp" | "dynamic programming" => &["dp_basic"],
        "probabilities" | "probability" => &["expected_value"],
        "graphs" | "graph theory" | "graph algorithms" | "advanced graph problems" => &["graphs"],
        "dfs and similar" => &["dfs"],
        "shortest paths" => &["shortest_paths"],
        "dsu" | "disjoint set" => &["dsu"],
        "flows" | "graph matchings" | "network flow" => &["flows"],
        "2-sat" => &["two_sat"],
        "trees" | "tree" | "tree algorithms" => &["trees"],
        "data structures" | "range queries" => &["data_structures"],
        "segment tree" => &["segment_tree"],
        "math" | "simple math" | "advanced math" | "mathematics" | "intermediate math" => &["math"],
        "number theory" => &["number_theory"],
        "chinese remainder theorem" => &["crt"],
        "combinatorics" | "counting problems" => &["combinatorics"],
        "matrices" => &["matrix_expo"],
        "fft" => &["fft"],
        "strings" | "string algorithms" | "string" => &["strings"],
        "hashing" => &["hashing"],
        "string suffix structures" => &["suffix_structures"],
        "geometry" => &["geometry"],
        "introductory problems" => &["implementation"],
        "advanced techniques" => &["divide_and_conquer"],
        "uncategorized" | "*special" | "general" => &[],
        _ => &[],
    };
    v.to_vec()
}

pub fn map_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in tags {
        for m in map_tag(t) {
            if !out.iter().any(|x| x == m) {
                out.push(m.to_string());
            }
        }
    }
    out
}

/// Base (non-personal) mapping from a platform-native difficulty to an approximate
/// Codeforces-equivalent rating, plus a confidence in [0,1]. These are deliberately
/// rough and are shown with their confidence in the UI.
pub fn calibrate(platform: &str, difficulty: Option<f64>, hint: Option<&str>) -> (Option<f64>, f64) {
    match platform {
        "codeforces" => (difficulty, if difficulty.is_some() { 1.0 } else { 0.0 }),
        "atcoder" => match difficulty {
            Some(d) => {
                let d = if d < 400.0 { 400.0 / (1.0 - d / 400.0).exp() } else { d };
                (Some((0.85 * d + 450.0).clamp(800.0, 3600.0)), 0.6)
            }
            None => (None, 0.0),
        },
        "codechef" => match difficulty {
            Some(d) if d > 0.0 => (Some((d - 250.0).clamp(800.0, 3600.0)), 0.5),
            _ => (None, 0.0),
        },
        "dmoj" => match difficulty {
            Some(p) => (Some((800.0 + 60.0 * p).clamp(800.0, 3200.0)), 0.35),
            None => (None, 0.0),
        },
        "kattis" => match difficulty {
            Some(d) => (Some((800.0 + 230.0 * (d - 1.0)).clamp(800.0, 3200.0)), 0.35),
            None => (None, 0.0),
        },
        "timus" => match difficulty {
            Some(d) => (Some((800.0 + 1.1 * d).clamp(800.0, 3200.0)), 0.25),
            None => (None, 0.0),
        },
        "robocontest" => match difficulty {
            Some(c) => (Some((800.0 + 180.0 * (c - 1.0)).clamp(800.0, 2800.0)), 0.25),
            None => (None, 0.0),
        },
        "usaco" => {
            let base = match hint.unwrap_or("").to_lowercase().as_str() {
                "bronze" => 1000.0,
                "silver" => 1450.0,
                "gold" => 1900.0,
                "platinum" => 2350.0,
                _ => return (None, 0.0),
            };
            let idx = difficulty.unwrap_or(2.0);
            (Some(base + (idx - 2.0) * 120.0), 0.4)
        }
        "cses" => {
            let base = match hint.unwrap_or("") {
                "Introductory Problems" => 1000.0,
                "Sorting and Searching" => 1400.0,
                "Dynamic Programming" => 1550.0,
                "Graph Algorithms" => 1650.0,
                "Range Queries" => 1750.0,
                "Tree Algorithms" => 1800.0,
                "Mathematics" => 1850.0,
                "String Algorithms" => 1950.0,
                "Geometry" => 1950.0,
                "Advanced Techniques" => 2200.0,
                "Sliding Window Problems" => 1650.0,
                "Interactive Problems" => 1750.0,
                "Bitwise Operations" => 1750.0,
                "Construction Problems" => 1800.0,
                "Advanced Graph Problems" => 2200.0,
                "Counting Problems" => 2100.0,
                "Additional Problems I" | "Additional Problems II" => 2100.0,
                _ => return (None, 0.0),
            };
            (Some(base), 0.3)
        }
        "oj.uz" => {
            let h = hint.unwrap_or("").to_uppercase();
            let r = if h.starts_with("IOI") {
                2650.0
            } else if h.starts_with("APIO") || h.starts_with("JOI") {
                2450.0
            } else if h.starts_with("CEOI") || h.starts_with("BOI") {
                2350.0
            } else if h.starts_with("EJOI") || h.starts_with("NOI") {
                2100.0
            } else {
                2250.0
            };
            (Some(r), 0.2)
        }
        _ => (difficulty, if difficulty.is_some() { 0.2 } else { 0.0 }),
    }
}

/// Typical solving time estimate in minutes relative to the learner's ability.
pub fn estimate_minutes(rating: Option<f64>, ability: f64) -> Option<i64> {
    let r = rating?;
    let m = 30.0 * ((r - ability) / 260.0).exp();
    Some(m.clamp(8.0, 240.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tag_mapping() {
        let t = map_tags(&["dp".into(), "trees".into(), "dfs and similar".into(), "dp".into()]);
        assert_eq!(t, vec!["dp_basic", "trees", "dfs"]);
    }
    #[test]
    fn prereq_edges_reference_known_topics() {
        for (a, b) in PREREQS.iter().chain(RELATED.iter()) {
            assert!(TOPICS.iter().any(|t| t.0 == *a), "unknown {a}");
            assert!(TOPICS.iter().any(|t| t.0 == *b), "unknown {b}");
        }
    }
    #[test]
    fn calibration_is_platform_specific() {
        let (cf, c1) = calibrate("codeforces", Some(1500.0), None);
        let (ac, c2) = calibrate("atcoder", Some(1500.0), None);
        assert_eq!(cf, Some(1500.0));
        assert!(ac.unwrap() < 1500.0 + 300.0 && ac.unwrap() != 1500.0);
        assert!(c1 > c2);
        let (us, _) = calibrate("usaco", Some(3.0), Some("Platinum"));
        assert!(us.unwrap() > 2300.0);
    }
    #[test]
    fn harder_problems_take_longer() {
        assert!(estimate_minutes(Some(1900.0), 1450.0) > estimate_minutes(Some(1400.0), 1450.0));
    }
}
