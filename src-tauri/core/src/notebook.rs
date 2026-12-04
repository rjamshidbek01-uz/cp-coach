//! Mistake notebook and observation notebook (personal problem journal).

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::time::now_iso;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub const MISTAKE_CATEGORIES: &[(&str, &str)] = &[
    ("theory", "Weak theoretical understanding"),
    ("technique_recognition", "Failed to recognise the technique"),
    ("observation", "Could not find the key observation"),
    ("proof", "Incorrect proof / wrong greedy argument"),
    ("dp_transition", "DP state or transition mistake"),
    ("implementation", "Implementation error / bug"),
    ("complexity", "Complexity analysis mistake"),
    ("time_management", "Poor contest time management"),
    ("edge_case", "Missed edge case"),
    ("other", "Other"),
];

#[derive(Deserialize)]
pub struct MistakeInput {
    pub id: Option<i64>,
    pub problem_id: Option<i64>,
    pub category: String,
    pub title: String,
    pub description: Option<String>,
    pub failed_approach: Option<String>,
    pub lesson: Option<String>,
    pub topic: Option<String>,
    pub schedule_review: Option<bool>,
}

pub fn save_mistake(db: &Db, m: &MistakeInput) -> Result<Value> {
    if !MISTAKE_CATEGORIES.iter().any(|c| c.0 == m.category) {
        return invalid("unknown mistake category");
    }
    if m.title.trim().is_empty() {
        return invalid("title is required");
    }
    let id = {
        let c = db.conn();
        match m.id {
            Some(id) => {
                c.execute(
                    "UPDATE mistakes SET problem_id=?2,category=?3,title=?4,description=?5,failed_approach=?6,lesson=?7,topic=?8 WHERE id=?1",
                    params![id, m.problem_id, m.category, m.title.trim(), m.description, m.failed_approach, m.lesson, m.topic],
                )?;
                id
            }
            None => {
                c.execute(
                    "INSERT INTO mistakes(problem_id,category,title,description,failed_approach,lesson,topic,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![m.problem_id, m.category, m.title.trim(), m.description, m.failed_approach, m.lesson, m.topic, now_iso()],
                )?;
                c.last_insert_rowid()
            }
        }
    };
    if m.schedule_review.unwrap_or(true) && m.lesson.as_ref().map(|l| !l.trim().is_empty()).unwrap_or(false) {
        crate::srs::ensure_item(db, "mistake", id, 2)?;
    }
    Ok(json!({"id": id}))
}

pub fn list_mistakes(db: &Db, category: Option<&str>) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(
        "SELECT m.id,m.problem_id,m.category,m.title,m.description,m.failed_approach,m.lesson,m.topic,m.created_at,p.name,p.url,p.platform
         FROM mistakes m LEFT JOIN problems p ON p.id=m.problem_id WHERE (?1 IS NULL OR m.category=?1) ORDER BY m.created_at DESC",
    )?;
    let v: Vec<Value> = st
        .query_map([category], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "problem_id": r.get::<_, Option<i64>>(1)?, "category": r.get::<_, String>(2)?, "title": r.get::<_, String>(3)?,
              "description": r.get::<_, Option<String>>(4)?, "failed_approach": r.get::<_, Option<String>>(5)?, "lesson": r.get::<_, Option<String>>(6)?,
              "topic": r.get::<_, Option<String>>(7)?, "created_at": r.get::<_, String>(8)?, "problem_name": r.get::<_, Option<String>>(9)?,
              "problem_url": r.get::<_, Option<String>>(10)?, "platform": r.get::<_, Option<String>>(11)?}))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(json!(v))
}

pub fn delete_mistake(db: &Db, id: i64) -> Result<()> {
    let c = db.conn();
    c.execute("DELETE FROM mistakes WHERE id=?1", [id])?;
    c.execute("DELETE FROM review_items WHERE item_type='mistake' AND item_id=?1", [id])?;
    Ok(())
}

#[derive(Deserialize)]
pub struct ObservationInput {
    pub id: Option<i64>,
    pub problem_id: Option<i64>,
    pub key_observation: String,
    pub math_property: Option<String>,
    pub tempting_failure: Option<String>,
    pub central_insight: Option<String>,
    pub technique: Option<String>,
    pub edge_cases: Option<String>,
    pub learned: Option<String>,
    pub topic: Option<String>,
    /// AI-structured notes start unapproved until the user approves them.
    pub ai_structured: Option<bool>,
    pub approved: Option<bool>,
    pub confidence: Option<i64>,
}

pub fn save_observation(db: &Db, o: &ObservationInput) -> Result<Value> {
    if o.key_observation.trim().is_empty() {
        return invalid("the key observation is required");
    }
    let ai = o.ai_structured.unwrap_or(false);
    let approved = o.approved.unwrap_or(!ai);
    let id = {
        let c = db.conn();
        match o.id {
            Some(id) => {
                c.execute(
                    "UPDATE observations SET problem_id=?2,key_observation=?3,math_property=?4,tempting_failure=?5,central_insight=?6,technique=?7,edge_cases=?8,learned=?9,topic=?10,approved=?11,updated_at=?12 WHERE id=?1",
                    params![id, o.problem_id, o.key_observation.trim(), o.math_property, o.tempting_failure, o.central_insight, o.technique, o.edge_cases, o.learned, o.topic, approved as i64, now_iso()],
                )?;
                id
            }
            None => {
                c.execute(
                    "INSERT INTO observations(problem_id,key_observation,math_property,tempting_failure,central_insight,technique,edge_cases,learned,topic,approved,ai_structured,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",
                    params![o.problem_id, o.key_observation.trim(), o.math_property, o.tempting_failure, o.central_insight, o.technique, o.edge_cases, o.learned, o.topic, approved as i64, ai as i64, now_iso()],
                )?;
                c.last_insert_rowid()
            }
        }
    };
    if approved {
        crate::srs::ensure_item(db, "observation", id, o.confidence.unwrap_or(3))?;
    }
    Ok(json!({"id": id, "approved": approved}))
}

pub fn approve_observation(db: &Db, id: i64) -> Result<Value> {
    let n = db.conn().execute("UPDATE observations SET approved=1, updated_at=?2 WHERE id=?1", params![id, now_iso()])?;
    if n == 0 {
        return Err(CoachError::NotFound("observation".into()));
    }
    crate::srs::ensure_item(db, "observation", id, 3)?;
    Ok(json!({"id": id, "approved": true}))
}

pub fn list_observations(db: &Db, problem_id: Option<i64>) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(
        "SELECT o.id,o.problem_id,o.key_observation,o.math_property,o.tempting_failure,o.central_insight,o.technique,o.edge_cases,o.learned,o.topic,o.approved,o.ai_structured,o.created_at,
                p.name,p.url,p.platform, r.due_at, r.repetitions
         FROM observations o LEFT JOIN problems p ON p.id=o.problem_id LEFT JOIN review_items r ON r.item_type='observation' AND r.item_id=o.id
         WHERE (?1 IS NULL OR o.problem_id=?1) ORDER BY o.created_at DESC",
    )?;
    let v: Vec<Value> = st
        .query_map([problem_id], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "problem_id": r.get::<_, Option<i64>>(1)?, "key_observation": r.get::<_, String>(2)?,
              "math_property": r.get::<_, Option<String>>(3)?, "tempting_failure": r.get::<_, Option<String>>(4)?, "central_insight": r.get::<_, Option<String>>(5)?,
              "technique": r.get::<_, Option<String>>(6)?, "edge_cases": r.get::<_, Option<String>>(7)?, "learned": r.get::<_, Option<String>>(8)?,
              "topic": r.get::<_, Option<String>>(9)?, "approved": r.get::<_, i64>(10)? != 0, "ai_structured": r.get::<_, i64>(11)? != 0,
              "created_at": r.get::<_, String>(12)?, "problem_name": r.get::<_, Option<String>>(13)?, "problem_url": r.get::<_, Option<String>>(14)?,
              "platform": r.get::<_, Option<String>>(15)?, "next_review": r.get::<_, Option<String>>(16)?, "reviews": r.get::<_, Option<i64>>(17)?}))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(json!(v))
}

pub fn delete_observation(db: &Db, id: i64) -> Result<()> {
    let c = db.conn();
    c.execute("DELETE FROM observations WHERE id=?1", [id])?;
    c.execute("DELETE FROM review_items WHERE item_type='observation' AND item_id=?1", [id])?;
    Ok(())
}

pub fn observation_count_for(db: &Db, problem_id: i64) -> i64 {
    db.conn().query_row("SELECT COUNT(*) FROM observations WHERE problem_id=?1", [problem_id], |r| r.get(0)).optional().ok().flatten().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observation_is_scheduled_and_reviewable() {
        let db = Db::open_in_memory().unwrap();
        let r = save_observation(&db, &ObservationInput {
            id: None, problem_id: None, key_observation: "Answer is monotone in k, so binary search on k".into(), math_property: None,
            tempting_failure: Some("greedy by largest element".into()), central_insight: None, technique: Some("binary search on answer".into()),
            edge_cases: None, learned: None, topic: Some("binary_search".into()), ai_structured: None, approved: None, confidence: Some(3),
        }).unwrap();
        let id = r["id"].as_i64().unwrap();
        // Not yet due
        assert_eq!(crate::srs::due(&db, 10).unwrap()["due"].as_array().unwrap().len(), 0);
        // Simulate time passing: move due date into the past
        let rid: i64 = db.conn().query_row("SELECT id FROM review_items WHERE item_type='observation' AND item_id=?1", [id], |r| r.get(0)).unwrap();
        crate::srs::set_due(&db, rid, "2000-01-01T00:00:00Z").unwrap();
        let due = crate::srs::due(&db, 10).unwrap();
        assert_eq!(due["due"].as_array().unwrap().len(), 1);
        // The prompt must not reveal the observation
        assert!(!due.to_string().contains("monotone"));
        let ans = crate::srs::reveal(&db, rid).unwrap();
        assert!(ans["key_observation"].as_str().unwrap().contains("monotone"));
        let res = crate::srs::submit(&db, &crate::srs::ReviewInput { review_id: rid, outcome: "independent".into(), accuracy: 90, seconds: Some(40), needed_reminder: Some(false), response: None }).unwrap();
        assert_eq!(res["quality"], 5);
        assert_eq!(crate::srs::due(&db, 10).unwrap()["due"].as_array().unwrap().len(), 0);
    }
    #[test]
    fn ai_structured_needs_approval() {
        let db = Db::open_in_memory().unwrap();
        let r = save_observation(&db, &ObservationInput {
            id: None, problem_id: None, key_observation: "x".into(), math_property: None, tempting_failure: None, central_insight: None,
            technique: None, edge_cases: None, learned: None, topic: None, ai_structured: Some(true), approved: None, confidence: None,
        }).unwrap();
        assert_eq!(r["approved"], false);
        let n: i64 = db.conn().query_row("SELECT COUNT(*) FROM review_items", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        approve_observation(&db, r["id"].as_i64().unwrap()).unwrap();
        let n: i64 = db.conn().query_row("SELECT COUNT(*) FROM review_items", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }
}
