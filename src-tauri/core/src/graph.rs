//! Algorithm dependency graph with confidence overlay and prerequisite checks.

use crate::analytics::{self, TopicStat};
use crate::db::Db;
use crate::error::{invalid, Result};
use crate::taxonomy;
use crate::time::now_iso;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub fn self_assessments(db: &Db) -> Result<HashMap<String, i64>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT topic_id, confidence FROM topic_self_assessment")?;
    let m = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
    Ok(m)
}

pub fn set_self_assessment(db: &Db, topic: &str, confidence: i64) -> Result<()> {
    if !taxonomy::TOPICS.iter().any(|t| t.0 == topic) {
        return invalid("unknown topic");
    }
    db.conn().execute(
        "INSERT INTO topic_self_assessment(topic_id,confidence,updated_at) VALUES(?1,?2,?3) ON CONFLICT(topic_id) DO UPDATE SET confidence=excluded.confidence, updated_at=excluded.updated_at",
        params![topic, confidence.clamp(1, 5), now_iso()],
    )?;
    Ok(())
}

fn edges(db: &Db) -> Result<Vec<(String, String, String, String, String, Option<String>)>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT from_topic,to_topic,relation,origin,status,note FROM topic_edges")?;
    let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.filter_map(|r| r.ok()).collect();
    Ok(v)
}

pub fn get(db: &Db) -> Result<Value> {
    let (topics, _) = analytics::topic_stats(db, crate::time::now())?;
    let selfa = self_assessments(db)?;
    let stat: HashMap<&str, &TopicStat> = topics.iter().map(|t| (t.key.as_str(), t)).collect();
    let nodes: Vec<Value> = taxonomy::TOPICS
        .iter()
        .map(|(id, name, group)| {
            let s = stat.get(id);
            json!({"id": id, "name": name, "group": group,
                "confidence": s.map(|s| s.score), "label": s.map(|s| s.label.clone()).unwrap_or_else(|| "no data".into()),
                "attempts": s.map(|s| s.attempts).unwrap_or(0), "independent": s.map(|s| s.independent).unwrap_or(0),
                "self_assessment": selfa.get(*id)})
        })
        .collect();
    let e: Vec<Value> = edges(db)?
        .into_iter()
        .map(|(f, t, rel, origin, status, note)| json!({"from": f, "to": t, "relation": rel, "origin": origin, "status": status, "note": note}))
        .collect();
    Ok(json!({"nodes": nodes, "edges": e}))
}

/// Approved prerequisites (transitive, up to depth 3) that look like gaps.
pub fn prerequisite_gaps(db: &Db, topic: &str, stats: &[TopicStat]) -> Result<Vec<Value>> {
    Ok(check(db, topic, stats)?["gaps"].as_array().cloned().unwrap_or_default())
}

pub fn check(db: &Db, topic: &str, stats: &[TopicStat]) -> Result<Value> {
    let all = edges(db)?;
    let selfa = self_assessments(db)?;
    let stat: HashMap<&str, &TopicStat> = stats.iter().map(|t| (t.key.as_str(), t)).collect();
    let mut frontier = vec![(topic.to_string(), 0)];
    let mut seen: HashSet<String> = HashSet::new();
    let mut gaps = vec![];
    let mut unverified = vec![];
    let mut ok = vec![];
    while let Some((t, depth)) = frontier.pop() {
        if depth >= 3 {
            continue;
        }
        for (f, to, rel, _, status, _) in &all {
            if to == &t && rel == "prerequisite" && status == "approved" && seen.insert(f.clone()) {
                frontier.push((f.clone(), depth + 1));
                let s = stat.get(f.as_str());
                let sa = selfa.get(f);
                let name = taxonomy::topic_name(f);
                let item = |reason: String| json!({"id": f, "name": name, "depth": depth + 1, "reason": reason});
                match (s, sa) {
                    (Some(s), _) if s.label == "weak" => gaps.push(item(format!("weak: {:.0}% confidence over {} attempts", s.score * 100.0, s.attempts))),
                    (_, Some(c)) if *c <= 2 => gaps.push(item(format!("you rated your confidence {c}/5"))),
                    (Some(s), _) if s.label != "insufficient data" => ok.push(item(format!("{}: {:.0}% over {} attempts", s.label, s.score * 100.0, s.attempts))),
                    (_, Some(c)) => ok.push(item(format!("self-rated {c}/5 (no problem evidence yet)"))),
                    (s, None) => unverified.push(item(format!("no assessment ({} attempts recorded)", s.map(|s| s.attempts).unwrap_or(0)))),
                }
            }
        }
    }
    Ok(json!({"topic": topic, "name": taxonomy::topic_name(topic), "gaps": gaps, "unverified": unverified, "ok": ok}))
}

pub fn check_topic(db: &Db, topic: &str) -> Result<Value> {
    let (topics, _) = analytics::topic_stats(db, crate::time::now())?;
    check(db, topic, &topics)
}

pub fn add_edge(db: &Db, from: &str, to: &str, relation: &str, origin: &str, note: Option<&str>) -> Result<()> {
    for t in [from, to] {
        if !taxonomy::TOPICS.iter().any(|x| x.0 == t) {
            return invalid(format!("unknown topic '{t}'"));
        }
    }
    if from == to {
        return invalid("a topic cannot depend on itself");
    }
    if !["prerequisite", "related", "application"].contains(&relation) {
        return invalid("relation must be prerequisite, related or application");
    }
    // Reject cycles among approved prerequisites.
    if relation == "prerequisite" && reaches(db, to, from)? {
        return invalid("this edge would create a prerequisite cycle");
    }
    let status = if origin == "ai_suggested" { "suggested" } else { "approved" };
    db.conn().execute(
        "INSERT INTO topic_edges(from_topic,to_topic,relation,origin,status,note) VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(from_topic,to_topic,relation) DO UPDATE SET note=COALESCE(excluded.note,note)",
        params![from, to, relation, origin, status, note],
    )?;
    Ok(())
}

fn reaches(db: &Db, a: &str, b: &str) -> Result<bool> {
    let all = edges(db)?;
    let mut stack = vec![a.to_string()];
    let mut seen = HashSet::new();
    while let Some(x) = stack.pop() {
        if x == b {
            return Ok(true);
        }
        for (f, t, rel, _, st, _) in &all {
            if f == &x && rel == "prerequisite" && st == "approved" && seen.insert(t.clone()) {
                stack.push(t.clone());
            }
        }
    }
    Ok(false)
}

pub fn set_edge_status(db: &Db, from: &str, to: &str, relation: &str, status: &str) -> Result<()> {
    if !["approved", "rejected", "suggested"].contains(&status) {
        return invalid("bad status");
    }
    if status == "approved" && relation == "prerequisite" && reaches(db, to, from)? {
        return invalid("approving this edge would create a prerequisite cycle");
    }
    db.conn().execute(
        "UPDATE topic_edges SET status=?4 WHERE from_topic=?1 AND to_topic=?2 AND relation=?3",
        params![from, to, relation, status],
    )?;
    Ok(())
}

pub fn delete_edge(db: &Db, from: &str, to: &str, relation: &str) -> Result<()> {
    let n = db.conn().execute(
        "DELETE FROM topic_edges WHERE from_topic=?1 AND to_topic=?2 AND relation=?3 AND origin!='curated'",
        params![from, to, relation],
    )?;
    if n == 0 {
        return invalid("curated edges cannot be deleted (reject them instead)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{find_id, record_attempt, upsert, AttemptInput, ProblemRecord};

    #[test]
    fn shows_prerequisites_and_identifies_missing_one() {
        let db = Db::open_in_memory().unwrap();
        taxonomy::seed(&db).unwrap();
        // Weak evidence on segment trees: 5 failed attempts
        let recs: Vec<ProblemRecord> = (0..5).map(|i| ProblemRecord { platform: "codeforces".into(), external_id: format!("st{i}"), name: format!("ST{i}"), url: "u".into(),
            difficulty: Some(1700.0), tags: vec!["data structures".into()], ..Default::default() }).collect();
        upsert(&db, &recs, "sync").unwrap();
        for r in &recs {
            let id = find_id(&db, "codeforces", &r.external_id).unwrap().unwrap();
            crate::problems::update_meta(&db, id, &json!({"topics": ["segment_tree"]})).unwrap();
            record_attempt(&db, &AttemptInput { problem_id: id, outcome: "failed".into(), ..Default::default() }).unwrap();
        }
        let r = check_topic(&db, "lazy_propagation").unwrap();
        let gaps: Vec<&str> = r["gaps"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect();
        assert!(gaps.contains(&"segment_tree"), "{r}");
        // prerequisites are listed (unverified ones too)
        assert!(r["unverified"].as_array().unwrap().iter().any(|g| g["id"] == "prefix_sums"));
        // the graph exposes the curated edge
        let g = get(&db).unwrap();
        assert!(g["edges"].as_array().unwrap().iter().any(|e| e["from"] == "segment_tree" && e["to"] == "lazy_propagation"));
        // self-assessment can mark a gap too
        set_self_assessment(&db, "binary_lifting", 2).unwrap();
        let r = check_topic(&db, "lca").unwrap();
        assert!(r["gaps"].as_array().unwrap().iter().any(|g| g["id"] == "binary_lifting"));
    }

    #[test]
    fn ai_edges_are_suggestions_and_cycles_rejected() {
        let db = Db::open_in_memory().unwrap();
        taxonomy::seed(&db).unwrap();
        add_edge(&db, "hashing", "suffix_structures", "related", "ai_suggested", None).unwrap();
        let g = get(&db).unwrap();
        let e = g["edges"].as_array().unwrap().iter().find(|e| e["from"] == "hashing" && e["to"] == "suffix_structures" && e["relation"] == "related").unwrap().clone();
        assert_eq!(e["status"], "suggested");
        assert!(add_edge(&db, "lazy_propagation", "segment_tree", "prerequisite", "user", None).is_err());
    }
}
