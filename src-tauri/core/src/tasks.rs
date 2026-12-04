//! Task management with evidence-based completion.
//! A task is not "completed" by a bare click: the outcome must be recorded,
//! and the completion is labelled by its strongest evidence
//! (judge_verified > focus_tracked > self_reported).

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::time::{now_iso, parse};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub const KINDS: &[&str] = &["solve", "review_topic", "read_concept", "usaco_module", "contest", "upsolve", "virtual_contest", "review_mistakes", "custom"];
pub const STATUSES: &[&str] = &["not_started", "in_progress", "completed", "skipped", "rescheduled"];

#[derive(Deserialize, Default)]
pub struct TaskInput {
    pub id: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub kind: Option<String>,
    pub priority: Option<i64>,
    pub deadline: Option<String>,
    pub est_minutes: Option<i64>,
    pub topic: Option<String>,
    pub links: Option<Vec<String>>,
    pub problem_id: Option<i64>,
    pub session_id: Option<i64>,
    pub planned_start: Option<String>,
}

pub fn save(db: &Db, t: &TaskInput) -> Result<Value> {
    if t.title.trim().is_empty() {
        return invalid("title is required");
    }
    let kind = t.kind.clone().unwrap_or_else(|| if t.problem_id.is_some() { "solve".into() } else { "custom".into() });
    if !KINDS.contains(&kind.as_str()) {
        return invalid("unknown task kind");
    }
    let links = serde_json::to_string(&t.links.clone().unwrap_or_default())?;
    let c = db.conn();
    let id = match t.id {
        Some(id) => {
            c.execute(
                "UPDATE tasks SET title=?2,description=?3,kind=?4,priority=?5,deadline=?6,est_minutes=?7,topic=?8,links=?9,problem_id=?10,session_id=?11,planned_start=?12,updated_at=?13 WHERE id=?1",
                params![id, t.title.trim(), t.description, kind, t.priority.unwrap_or(2).clamp(1, 4), t.deadline, t.est_minutes, t.topic, links, t.problem_id, t.session_id, t.planned_start, now_iso()],
            )?;
            id
        }
        None => {
            c.execute(
                "INSERT INTO tasks(title,description,kind,priority,deadline,est_minutes,topic,links,problem_id,session_id,planned_start,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",
                params![t.title.trim(), t.description, kind, t.priority.unwrap_or(2).clamp(1, 4), t.deadline, t.est_minutes, t.topic, links, t.problem_id, t.session_id, t.planned_start, now_iso()],
            )?;
            c.last_insert_rowid()
        }
    };
    drop(c);
    get(db, id)
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "description": r.get::<_, Option<String>>(2)?, "kind": r.get::<_, String>(3)?,
        "priority": r.get::<_, i64>(4)?, "deadline": r.get::<_, Option<String>>(5)?, "est_minutes": r.get::<_, Option<i64>>(6)?, "topic": r.get::<_, Option<String>>(7)?,
        "links": crate::db::json_vec(r.get(8)?), "problem_id": r.get::<_, Option<i64>>(9)?, "session_id": r.get::<_, Option<i64>>(10)?, "status": r.get::<_, String>(11)?,
        "evidence": r.get::<_, Option<String>>(12)?, "planned_start": r.get::<_, Option<String>>(13)?, "created_at": r.get::<_, String>(14)?, "updated_at": r.get::<_, String>(15)?,
        "completed_at": r.get::<_, Option<String>>(16)?, "actual_minutes": r.get::<_, Option<i64>>(17)?, "attempts": r.get::<_, Option<i64>>(18)?,
        "assistance": r.get::<_, Option<String>>(19)?, "confidence": r.get::<_, Option<i64>>(20)?, "learned": r.get::<_, Option<String>>(21)?,
        "reschedule_count": r.get::<_, i64>(22)?, "problem_name": r.get::<_, Option<String>>(23)?, "problem_url": r.get::<_, Option<String>>(24)?,
        "problem_platform": r.get::<_, Option<String>>(25)?, "problem_rating": r.get::<_, Option<f64>>(26)?,
    }))
}

const COLS: &str = "t.id,t.title,t.description,t.kind,t.priority,t.deadline,t.est_minutes,t.topic,t.links,t.problem_id,t.session_id,t.status,t.evidence,t.planned_start,
  t.created_at,t.updated_at,t.completed_at,t.actual_minutes,t.attempts,t.assistance,t.confidence,t.learned,t.reschedule_count,p.name,p.url,p.platform,p.calibrated_rating";

pub fn get(db: &Db, id: i64) -> Result<Value> {
    db.conn()
        .query_row(&format!("SELECT {COLS} FROM tasks t LEFT JOIN problems p ON p.id=t.problem_id WHERE t.id=?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoachError::NotFound(format!("task {id}")))
}

#[derive(Deserialize, Default)]
pub struct ListArgs {
    pub status: Option<Vec<String>>,
    pub session_id: Option<i64>,
    pub due_before: Option<String>,
    pub limit: Option<i64>,
}

pub fn list(db: &Db, a: &ListArgs) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM tasks t LEFT JOIN problems p ON p.id=t.problem_id
         WHERE (?1 IS NULL OR t.session_id=?1) AND (?2 IS NULL OR (t.deadline IS NOT NULL AND t.deadline<=?2))
         ORDER BY CASE t.status WHEN 'in_progress' THEN 0 WHEN 'not_started' THEN 1 WHEN 'rescheduled' THEN 2 ELSE 3 END, t.priority DESC, COALESCE(t.deadline,'9999') LIMIT ?3"
    ))?;
    let v: Vec<Value> = st
        .query_map(params![a.session_id, a.due_before, a.limit.unwrap_or(500)], row)?
        .filter_map(|r| r.ok())
        .filter(|t| a.status.as_ref().map(|s| s.is_empty() || s.iter().any(|x| t["status"] == x.as_str())).unwrap_or(true))
        .collect();
    Ok(json!(v))
}

pub fn set_status(db: &Db, id: i64, status: &str, new_deadline: Option<String>) -> Result<Value> {
    if !STATUSES.contains(&status) {
        return invalid("unknown status");
    }
    if status == "completed" {
        return invalid("use 'complete' with the outcome details to complete a task");
    }
    let c = db.conn();
    if status == "rescheduled" {
        c.execute(
            "UPDATE tasks SET status='rescheduled', deadline=COALESCE(?2,deadline), planned_start=NULL, reschedule_count=reschedule_count+1, updated_at=?3 WHERE id=?1",
            params![id, new_deadline, now_iso()],
        )?;
    } else {
        c.execute("UPDATE tasks SET status=?2, updated_at=?3 WHERE id=?1", params![id, status, now_iso()])?;
    }
    drop(c);
    get(db, id)
}

#[derive(Deserialize, Default)]
pub struct CompleteInput {
    pub task_id: i64,
    pub actual_minutes: Option<i64>,
    pub attempts: Option<i64>,
    /// independent | small_hint | multiple_hints | editorial | external_solution | not_solved
    pub assistance: Option<String>,
    pub confidence: Option<i64>,
    pub learned: Option<String>,
    pub solved: Option<bool>,
    pub mistake_category: Option<String>,
}

pub fn complete(db: &Db, c: &CompleteInput) -> Result<Value> {
    let t = get(db, c.task_id)?;
    let kind = t["kind"].as_str().unwrap_or("custom").to_string();
    let problem_id = t["problem_id"].as_i64();
    let mut evidence = "self_reported".to_string();
    let mut assistance = c.assistance.clone();

    if c.confidence.is_none() {
        return invalid("record your confidence (1-5) to complete the task");
    }
    match kind.as_str() {
        "solve" | "upsolve" => {
            let pid = problem_id.ok_or_else(|| CoachError::Invalid("this task has no linked problem".into()))?;
            let solved = c.solved.ok_or_else(|| CoachError::Invalid("say whether you solved the problem".into()))?;
            if c.actual_minutes.is_none() {
                return invalid("record how long you spent");
            }
            let att = crate::problems::record_attempt(
                db,
                &crate::problems::AttemptInput {
                    problem_id: pid,
                    outcome: if solved { "solved".into() } else { "failed".into() },
                    minutes: c.actual_minutes,
                    assistance: c.assistance.clone(),
                    confidence: c.confidence,
                    learned: c.learned.clone(),
                    mistake_category: c.mistake_category.clone(),
                    task_id: Some(c.task_id),
                    source: Some("task".into()),
                    ..Default::default()
                },
            )?;
            assistance = att["assistance_recorded"].as_str().map(String::from);
            // Judge verification: an accepted submission after the task was created.
            let created = t["created_at"].as_str().unwrap_or("");
            let ac: Option<String> = db
                .conn()
                .query_row(
                    "SELECT MIN(submitted_at) FROM submissions WHERE problem_id=?1 AND verdict='AC' AND submitted_at>=?2",
                    params![pid, created],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let already_verified = att["problem"]["judge_verified"] == true;
            if solved && (ac.is_some() || already_verified) {
                evidence = "judge_verified".into();
            }
        }
        "review_topic" | "read_concept" | "usaco_module" | "review_mistakes" => {
            if c.learned.as_ref().map(|l| l.trim().len() < 15).unwrap_or(true) {
                return invalid("write a short summary of what you learned (at least a sentence) to complete this task");
            }
        }
        "contest" | "virtual_contest" => {
            let n: i64 = db.conn().query_row(
                "SELECT COUNT(*) FROM contest_participation WHERE status='finished' AND (session_id=?1 OR started_at>=?2)",
                params![t["session_id"].as_i64(), t["created_at"].as_str()],
                |r| r.get(0),
            )?;
            if n == 0 {
                return invalid("no finished contest participation was recorded since this task was created; record the contest first");
            }
            evidence = "contest_recorded".into();
        }
        _ => {}
    }
    if evidence == "self_reported" {
        let focus: i64 = db.conn().query_row(
            "SELECT COALESCE(SUM((julianday(COALESCE(i.end_at, ?2)) - julianday(i.start_at)) * 86400),0) FROM focus_intervals i JOIN focus_sessions f ON f.id=i.focus_id WHERE f.task_id=?1 AND i.kind='work'",
            params![c.task_id, now_iso()],
            |r| r.get::<_, f64>(0).map(|x| x as i64),
        )?;
        if focus >= 10 * 60 {
            evidence = "focus_tracked".into();
        }
    }
    db.conn().execute(
        "UPDATE tasks SET status='completed', evidence=?2, completed_at=?3, actual_minutes=?4, attempts=?5, assistance=?6, confidence=?7, learned=?8, updated_at=?3 WHERE id=?1",
        params![c.task_id, evidence, now_iso(), c.actual_minutes, c.attempts, assistance, c.confidence, c.learned],
    )?;
    get(db, c.task_id)
}

pub fn delete(db: &Db, id: i64) -> Result<()> {
    db.conn().execute("DELETE FROM tasks WHERE id=?1", [id])?;
    Ok(())
}

pub fn overdue(db: &Db) -> Result<Vec<Value>> {
    let now = now_iso();
    let all = list(db, &ListArgs { status: Some(vec!["not_started".into(), "in_progress".into(), "rescheduled".into()]), ..Default::default() })?;
    Ok(all
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t["deadline"].as_str().and_then(parse).map(|d| crate::time::iso(d) < now).unwrap_or(false))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{find_id, upsert, ProblemRecord};
    #[test]
    fn completion_requires_details_and_records_evidence() {
        let db = Db::open_in_memory().unwrap();
        upsert(&db, &[ProblemRecord { platform: "cses".into(), external_id: "1633".into(), name: "Dice Combinations".into(), url: "u".into(), ..Default::default() }], "sync").unwrap();
        let pid = find_id(&db, "cses", "1633").unwrap().unwrap();
        let t = save(&db, &TaskInput { title: "Solve Dice Combinations".into(), problem_id: Some(pid), ..Default::default() }).unwrap();
        let id = t["id"].as_i64().unwrap();
        assert!(set_status(&db, id, "completed", None).is_err());
        assert!(complete(&db, &CompleteInput { task_id: id, ..Default::default() }).is_err());
        let done = complete(&db, &CompleteInput { task_id: id, actual_minutes: Some(25), confidence: Some(4), solved: Some(true), assistance: Some("independent".into()), ..Default::default() }).unwrap();
        assert_eq!(done["status"], "completed");
        assert_eq!(done["evidence"], "self_reported");
        assert_eq!(crate::problems::get(&db, pid).unwrap()["status"], "solved");
        let r = save(&db, &TaskInput { title: "Read about Li Chao".into(), kind: Some("read_concept".into()), ..Default::default() }).unwrap();
        assert!(complete(&db, &CompleteInput { task_id: r["id"].as_i64().unwrap(), confidence: Some(3), learned: Some("ok".into()), ..Default::default() }).is_err());
    }
}
