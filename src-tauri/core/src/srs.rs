//! Spaced repetition for observations, solved problems, mistakes and topics.
//! SM-2 style scheduling; quality is derived from recall outcome + accuracy.

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::time::{iso, now, now_iso};
use chrono::Duration;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub const OUTCOMES: &[&str] = &["independent", "partial", "needed_reminder", "forgot"];

pub fn initial_interval_days(confidence: i64) -> f64 {
    match confidence {
        i64::MIN..=2 => 1.0,
        3 => 3.0,
        _ => 6.0,
    }
}

pub fn ensure_item(db: &Db, item_type: &str, item_id: i64, confidence: i64) -> Result<i64> {
    let c = db.conn();
    if let Some(id) = c
        .query_row("SELECT id FROM review_items WHERE item_type=?1 AND item_id=?2", params![item_type, item_id], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    let days = initial_interval_days(confidence);
    let due = iso(now() + Duration::minutes((days * 1440.0) as i64));
    c.execute(
        "INSERT INTO review_items(item_type,item_id,ease,interval_days,due_at) VALUES(?1,?2,2.5,?3,?4)",
        params![item_type, item_id, days, due],
    )?;
    Ok(c.last_insert_rowid())
}

/// Map a recall to an SM-2 quality score (0..5).
pub fn quality(outcome: &str, accuracy: i64, needed_reminder: bool) -> i64 {
    let q = match outcome {
        "independent" if accuracy >= 80 => 5,
        "independent" if accuracy >= 50 => 4,
        "independent" => 3,
        "partial" => 3,
        "needed_reminder" => 2,
        _ => 1,
    };
    if needed_reminder { q.min(2) } else { q }
}

/// Returns (ease, interval_days, repetitions, lapses)
pub fn schedule(ease: f64, interval: f64, reps: i64, lapses: i64, q: i64) -> (f64, f64, i64, i64) {
    let qf = q as f64;
    let mut ease = ease + (0.1 - (5.0 - qf) * (0.08 + (5.0 - qf) * 0.02));
    if ease < 1.3 {
        ease = 1.3;
    }
    if q < 3 {
        return (ease, 1.0, 0, lapses + 1);
    }
    let reps = reps + 1;
    let interval = match reps {
        1 => 1.0,
        2 => 3.0,
        _ => (interval.max(1.0) * ease).min(365.0),
    };
    (ease, interval, reps, lapses)
}

fn item_prompt(db: &Db, item_type: &str, item_id: i64) -> Result<Value> {
    let c = db.conn();
    let v = match item_type {
        "observation" => c
            .query_row(
                "SELECT o.id, o.problem_id, COALESCE(p.name,'(problem removed)'), p.platform, p.url, o.topic FROM observations o LEFT JOIN problems p ON p.id=o.problem_id WHERE o.id=?1",
                [item_id],
                |r| Ok(json!({"title": r.get::<_, String>(2)?, "platform": r.get::<_, Option<String>>(3)?, "url": r.get::<_, Option<String>>(4)?,
                    "problem_id": r.get::<_, Option<i64>>(1)?, "topic": r.get::<_, Option<String>>(5)?,
                    "question": "Without opening your notes: what was the key observation that makes this problem solvable?"})),
            )
            .optional()?,
        "problem" => c
            .query_row("SELECT name, platform, url, topics FROM problems WHERE id=?1", [item_id], |r| {
                Ok(json!({"title": r.get::<_, String>(0)?, "platform": r.get::<_, String>(1)?, "url": r.get::<_, String>(2)?, "problem_id": item_id,
                    "question": "Recall the main idea and technique you used to solve this problem. What made it work?"}))
            })
            .optional()?,
        "mistake" => c
            .query_row("SELECT title, category, topic FROM mistakes WHERE id=?1", [item_id], |r| {
                Ok(json!({"title": r.get::<_, String>(0)?, "category": r.get::<_, String>(1)?, "topic": r.get::<_, Option<String>>(2)?,
                    "question": "What was the lesson from this mistake, and how do you avoid repeating it?"}))
            })
            .optional()?,
        // Topic items use the index into taxonomy::TOPICS as their id.
        "topic" => crate::taxonomy::TOPICS.get(item_id as usize).map(|t| {
            json!({"title": t.1, "topic": t.0, "question": "Explain the core idea of this technique, when to recognise it, and a typical pitfall."})
        }),
        _ => None,
    };
    v.ok_or_else(|| CoachError::NotFound(format!("{item_type} {item_id}")))
}

fn item_answer(db: &Db, item_type: &str, item_id: i64) -> Result<Value> {
    let c = db.conn();
    Ok(match item_type {
        "observation" => c
            .query_row(
                "SELECT key_observation, math_property, tempting_failure, central_insight, technique, edge_cases FROM observations WHERE id=?1",
                [item_id],
                |r| Ok(json!({"key_observation": r.get::<_, String>(0)?, "math_property": r.get::<_, Option<String>>(1)?,
                    "tempting_failure": r.get::<_, Option<String>>(2)?, "central_insight": r.get::<_, Option<String>>(3)?,
                    "technique": r.get::<_, Option<String>>(4)?, "edge_cases": r.get::<_, Option<String>>(5)?})),
            )
            .optional()?
            .unwrap_or(json!({})),
        "problem" => {
            let obs: Vec<Value> = {
                let mut st = c.prepare("SELECT key_observation, technique FROM observations WHERE problem_id=?1")?;
                let rows = st.query_map([item_id], |r| Ok(json!({"key_observation": r.get::<_, String>(0)?, "technique": r.get::<_, Option<String>>(1)?})))?;
                rows.filter_map(|r| r.ok()).collect()
            };
            let notes: Option<String> = c.query_row("SELECT notes FROM problem_progress WHERE problem_id=?1", [item_id], |r| r.get(0)).optional()?.flatten();
            json!({"observations": obs, "notes": notes})
        }
        "mistake" => c
            .query_row("SELECT description, failed_approach, lesson FROM mistakes WHERE id=?1", [item_id], |r| {
                Ok(json!({"description": r.get::<_, Option<String>>(0)?, "failed_approach": r.get::<_, Option<String>>(1)?, "lesson": r.get::<_, Option<String>>(2)?}))
            })
            .optional()?
            .unwrap_or(json!({})),
        _ => json!({}),
    })
}

pub fn due(db: &Db, limit: i64) -> Result<Value> {
    let items: Vec<(i64, String, i64, String, i64, f64)> = {
        let c = db.conn();
        let mut st = c.prepare(
            "SELECT id,item_type,item_id,due_at,repetitions,interval_days FROM review_items WHERE suspended=0 AND due_at<=?1 ORDER BY due_at LIMIT ?2",
        )?;
        let rows = st.query_map(params![now_iso(), limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut out = vec![];
    for (id, t, iid, due_at, reps, interval) in items {
        if let Ok(p) = item_prompt(db, &t, iid) {
            out.push(json!({"id": id, "item_type": t, "item_id": iid, "due_at": due_at, "repetitions": reps, "interval_days": interval, "prompt": p}));
        }
    }
    let upcoming: i64 = db.conn().query_row(
        "SELECT COUNT(*) FROM review_items WHERE suspended=0 AND due_at>?1 AND due_at<=?2",
        params![now_iso(), iso(now() + Duration::days(7))],
        |r| r.get(0),
    )?;
    Ok(json!({"due": out, "upcoming_7d": upcoming}))
}

pub fn reveal(db: &Db, review_id: i64) -> Result<Value> {
    let (t, iid): (String, i64) = db
        .conn()
        .query_row("SELECT item_type,item_id FROM review_items WHERE id=?1", [review_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| CoachError::NotFound("review item".into()))?;
    item_answer(db, &t, iid)
}

#[derive(Deserialize)]
pub struct ReviewInput {
    pub review_id: i64,
    pub outcome: String,
    pub accuracy: i64,
    pub seconds: Option<i64>,
    pub needed_reminder: Option<bool>,
    pub response: Option<String>,
}

pub fn submit(db: &Db, r: &ReviewInput) -> Result<Value> {
    if !OUTCOMES.contains(&r.outcome.as_str()) {
        return invalid("unknown recall outcome");
    }
    let acc = r.accuracy.clamp(0, 100);
    let c = db.conn();
    let (ease, interval, reps, lapses): (f64, f64, i64, i64) = c
        .query_row("SELECT ease,interval_days,repetitions,lapses FROM review_items WHERE id=?1", [r.review_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
        })
        .optional()?
        .ok_or_else(|| CoachError::NotFound("review item".into()))?;
    let needed = r.needed_reminder.unwrap_or(false) || r.outcome == "needed_reminder";
    let q = quality(&r.outcome, acc, needed);
    let (e2, i2, r2, l2) = schedule(ease, interval, reps, lapses, q);
    let due = iso(now() + Duration::minutes((i2 * 1440.0) as i64));
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO recall_attempts(review_item_id,at,outcome,accuracy,seconds,needed_reminder,response) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![r.review_id, now_iso(), r.outcome, acc, r.seconds, needed as i64, r.response],
    )?;
    tx.execute(
        "UPDATE review_items SET ease=?2,interval_days=?3,repetitions=?4,lapses=?5,due_at=?6,last_reviewed_at=?7 WHERE id=?1",
        params![r.review_id, e2, i2, r2, l2, due, now_iso()],
    )?;
    tx.commit()?;
    Ok(json!({"quality": q, "next_due": due, "interval_days": i2, "ease": e2}))
}

pub fn set_suspended(db: &Db, review_id: i64, suspended: bool) -> Result<()> {
    db.conn().execute("UPDATE review_items SET suspended=?2 WHERE id=?1", params![review_id, suspended as i64])?;
    Ok(())
}

/// Testing/maintenance helper: move an item's due date.
pub fn set_due(db: &Db, review_id: i64, due_at: &str) -> Result<()> {
    db.conn().execute("UPDATE review_items SET due_at=?2 WHERE id=?1", params![review_id, due_at])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sm2_progression() {
        let (e, i, r, _) = schedule(2.5, 0.0, 0, 0, 5);
        assert_eq!((i, r), (1.0, 1));
        let (e, i, r, _) = schedule(e, i, r, 0, 5);
        assert_eq!((i, r), (3.0, 2));
        let (_, i3, _, _) = schedule(e, i, r, 0, 4);
        assert!(i3 > 3.0);
        let (_, i4, r4, l4) = schedule(2.5, 20.0, 5, 0, 1);
        assert_eq!((i4, r4, l4), (1.0, 0, 1));
    }
    #[test]
    fn reminder_caps_quality() {
        assert_eq!(quality("independent", 100, true), 2);
        assert_eq!(quality("independent", 90, false), 5);
        assert_eq!(quality("forgot", 0, false), 1);
    }
}
