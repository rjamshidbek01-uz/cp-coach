//! Focus mode. Focused time is the sum of explicit *work* intervals only.
//! It is independent of how long the app or window is open: an interval is
//! closed at the last heartbeat if the app stopped reporting (closed, crashed
//! or the computer slept), and breaks are excluded.

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::time::{iso, now, now_iso, parse};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

/// Heartbeat gap after which an open work interval is considered interrupted.
pub const HEARTBEAT_GAP_SECS: i64 = 5 * 60;

#[derive(Deserialize, Default)]
pub struct StartArgs {
    pub task_id: Option<i64>,
    pub problem_id: Option<i64>,
    pub session_id: Option<i64>,
    pub label: Option<String>,
    pub work_minutes: Option<i64>,
    pub break_minutes: Option<i64>,
    pub suppress_notifications: Option<bool>,
}

fn active_id(db: &Db) -> Result<Option<i64>> {
    Ok(db.conn().query_row("SELECT id FROM focus_sessions WHERE ended_at IS NULL ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).optional()?)
}

pub fn start(db: &Db, a: &StartArgs) -> Result<Value> {
    start_at(db, a, now())
}

pub fn start_at(db: &Db, a: &StartArgs, t: DateTime<Utc>) -> Result<Value> {
    if active_id(db)?.is_some() {
        return invalid("a focus session is already active; stop it first");
    }
    let defaults = crate::settings::get(db, "focus")?;
    let label = match (&a.label, a.problem_id, a.task_id) {
        (Some(l), _, _) if !l.trim().is_empty() => l.trim().to_string(),
        (_, Some(pid), _) => db.conn().query_row("SELECT name FROM problems WHERE id=?1", [pid], |r| r.get(0)).optional()?.unwrap_or_else(|| "Focus".into()),
        (_, _, Some(tid)) => db.conn().query_row("SELECT title FROM tasks WHERE id=?1", [tid], |r| r.get(0)).optional()?.unwrap_or_else(|| "Focus".into()),
        _ => "Focus session".into(),
    };
    let c = db.conn();
    c.execute(
        "INSERT INTO focus_sessions(task_id,problem_id,session_id,label,started_at,work_minutes,break_minutes,suppress_notifications,last_heartbeat) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?5)",
        params![
            a.task_id, a.problem_id, a.session_id, label, iso(t),
            a.work_minutes.unwrap_or(defaults["work_minutes"].as_i64().unwrap_or(50)).clamp(5, 240),
            a.break_minutes.unwrap_or(defaults["break_minutes"].as_i64().unwrap_or(10)).clamp(1, 60),
            a.suppress_notifications.unwrap_or(defaults["suppress_notifications"].as_bool().unwrap_or(true)) as i64
        ],
    )?;
    let id = c.last_insert_rowid();
    c.execute("INSERT INTO focus_intervals(focus_id,kind,start_at) VALUES(?1,'work',?2)", params![id, iso(t)])?;
    if let Some(tid) = a.task_id {
        c.execute("UPDATE tasks SET status='in_progress', updated_at=?2 WHERE id=?1 AND status='not_started'", params![tid, now_iso()])?;
    }
    drop(c);
    status_at(db, t)
}

fn close_open(db: &Db, fid: i64, at: DateTime<Utc>) -> Result<()> {
    db.conn().execute("UPDATE focus_intervals SET end_at=?2 WHERE focus_id=?1 AND end_at IS NULL", params![fid, iso(at)])?;
    Ok(())
}

/// Close an open interval at the last heartbeat if reporting stopped.
fn reconcile(db: &Db, fid: i64, t: DateTime<Utc>) -> Result<()> {
    let hb: Option<String> = db.conn().query_row("SELECT last_heartbeat FROM focus_sessions WHERE id=?1", [fid], |r| r.get(0))?;
    if let Some(h) = hb.as_deref().and_then(parse) {
        let gap = (t - h).num_seconds();
        if gap > HEARTBEAT_GAP_SECS {
            let open: Option<String> = db.conn().query_row("SELECT kind FROM focus_intervals WHERE focus_id=?1 AND end_at IS NULL", [fid], |r| r.get(0)).optional()?;
            if let Some(kind) = open {
                close_open(db, fid, h)?;
                let c = db.conn();
                c.execute("UPDATE focus_sessions SET interrupted_seconds=interrupted_seconds+?2 WHERE id=?1", params![fid, gap])?;
                // Resume in a paused state: a new break interval starts now; the user must press resume.
                let _ = kind;
                c.execute("INSERT INTO focus_intervals(focus_id,kind,start_at) VALUES(?1,'break',?2)", params![fid, iso(t)])?;
            }
        }
    }
    Ok(())
}

pub fn heartbeat(db: &Db) -> Result<Value> {
    heartbeat_at(db, now())
}

pub fn heartbeat_at(db: &Db, t: DateTime<Utc>) -> Result<Value> {
    if let Some(fid) = active_id(db)? {
        reconcile(db, fid, t)?;
        db.conn().execute("UPDATE focus_sessions SET last_heartbeat=?2 WHERE id=?1", params![fid, iso(t)])?;
    }
    status_at(db, t)
}

pub fn take_break(db: &Db) -> Result<Value> {
    switch(db, "break", now())
}
pub fn resume(db: &Db) -> Result<Value> {
    switch(db, "work", now())
}

pub fn switch(db: &Db, kind: &str, t: DateTime<Utc>) -> Result<Value> {
    let fid = active_id(db)?.ok_or_else(|| CoachError::Invalid("no active focus session".into()))?;
    reconcile(db, fid, t)?;
    let open: Option<String> = db.conn().query_row("SELECT kind FROM focus_intervals WHERE focus_id=?1 AND end_at IS NULL", [fid], |r| r.get(0)).optional()?;
    if open.as_deref() != Some(kind) {
        close_open(db, fid, t)?;
        let c = db.conn();
        c.execute("INSERT INTO focus_intervals(focus_id,kind,start_at) VALUES(?1,?2,?3)", params![fid, kind, iso(t)])?;
        c.execute("UPDATE focus_sessions SET last_heartbeat=?2 WHERE id=?1", params![fid, iso(t)])?;
    }
    status_at(db, t)
}

pub fn stop(db: &Db, notes: Option<String>) -> Result<Value> {
    stop_at(db, notes, now())
}

pub fn stop_at(db: &Db, notes: Option<String>, t: DateTime<Utc>) -> Result<Value> {
    let fid = active_id(db)?.ok_or_else(|| CoachError::Invalid("no active focus session".into()))?;
    reconcile(db, fid, t)?;
    close_open(db, fid, t)?;
    db.conn().execute("UPDATE focus_sessions SET ended_at=?2, notes=COALESCE(?3,notes) WHERE id=?1", params![fid, iso(t), notes])?;
    summary(db, fid, t)
}

pub fn summary(db: &Db, fid: i64, t: DateTime<Utc>) -> Result<Value> {
    let c = db.conn();
    let (label, started, ended, wm, bm, sup, interrupted, task_id, problem_id, session_id): (String, String, Option<String>, i64, i64, i64, i64, Option<i64>, Option<i64>, Option<i64>) = c.query_row(
        "SELECT label,started_at,ended_at,work_minutes,break_minutes,suppress_notifications,interrupted_seconds,task_id,problem_id,session_id FROM focus_sessions WHERE id=?1",
        [fid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)),
    )?;
    let mut st = c.prepare("SELECT kind,start_at,end_at FROM focus_intervals WHERE focus_id=?1 ORDER BY id")?;
    let intervals: Vec<(String, String, Option<String>)> = st.query_map([fid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
    let mut focused = 0i64;
    let mut breaks = 0i64;
    let mut current: Option<(String, i64)> = None;
    for (k, s, e) in &intervals {
        let s = parse(s).unwrap_or(t);
        let e2 = e.as_deref().and_then(parse).unwrap_or(t);
        let secs = (e2 - s).num_seconds().max(0);
        if k == "work" { focused += secs } else { breaks += secs }
        if e.is_none() {
            current = Some((k.clone(), secs));
        }
    }
    let start_t = parse(&started).unwrap_or(t);
    let end_t = ended.as_deref().and_then(parse).unwrap_or(t);
    let wall = (end_t - start_t).num_seconds().max(0);
    let next_break_in = current.as_ref().filter(|c| c.0 == "work").map(|c| wm * 60 - c.1);
    Ok(json!({
        "id": fid, "label": label, "started_at": started, "ended_at": ended, "active": ended.is_none(),
        "state": current.as_ref().map(|c| c.0.clone()).unwrap_or_else(|| "stopped".into()),
        "current_interval_seconds": current.as_ref().map(|c| c.1),
        "focused_seconds": focused, "break_seconds": breaks, "wall_seconds": wall, "interrupted_seconds": interrupted,
        "work_minutes": wm, "break_minutes": bm, "suppress_notifications": sup != 0,
        "next_break_in_seconds": next_break_in, "break_due": next_break_in.map(|n| n <= 0).unwrap_or(false),
        "task_id": task_id, "problem_id": problem_id, "session_id": session_id,
    }))
}

pub fn status(db: &Db) -> Result<Value> {
    status_at(db, now())
}

pub fn status_at(db: &Db, t: DateTime<Utc>) -> Result<Value> {
    match active_id(db)? {
        Some(fid) => summary(db, fid, t),
        None => Ok(json!({"active": false})),
    }
}

pub fn suppressing_notifications(db: &Db) -> bool {
    status(db).map(|s| s["active"] == true && s["suppress_notifications"] == true && s["state"] == "work").unwrap_or(false)
}

/// Focused seconds within [from, to), counting only work intervals.
pub fn focused_seconds_between(db: &Db, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<i64> {
    let c = db.conn();
    let mut st = c.prepare("SELECT start_at, end_at FROM focus_intervals WHERE kind='work' AND start_at < ?2 AND COALESCE(end_at, ?3) > ?1")?;
    let rows: Vec<(String, Option<String>)> = st.query_map(params![iso(from), iso(to), now_iso()], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
    let mut total = 0;
    for (s, e) in rows {
        let s = parse(&s).unwrap_or(from).max(from);
        let e = e.as_deref().and_then(parse).unwrap_or_else(now).min(to);
        total += (e - s).num_seconds().max(0);
    }
    Ok(total)
}

pub fn history(db: &Db, limit: i64) -> Result<Value> {
    let ids: Vec<i64> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT id FROM focus_sessions ORDER BY id DESC LIMIT ?1")?;
        let r = st.query_map([limit], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
        r
    };
    let t = now();
    let v: Vec<Value> = ids.into_iter().filter_map(|id| summary(db, id, t).ok()).collect();
    Ok(json!(v))
}

pub fn daily_focus_minutes(db: &Db, days: i64, offset_min: i32) -> Result<Vec<(String, i64)>> {
    let today = crate::time::local_date(now(), offset_min);
    let mut out = vec![];
    for i in (0..days).rev() {
        let d = today - Duration::days(i);
        let from = crate::time::local_to_utc(d, 0, offset_min);
        let to = from + Duration::days(1);
        out.push((crate::time::date_str(d), focused_seconds_between(db, from, to)? / 60));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_time_excludes_breaks_and_downtime() {
        let db = Db::open_in_memory().unwrap();
        let t0 = parse("2026-12-04T10:00:00Z").unwrap();
        start_at(&db, &StartArgs { label: Some("Tree DP".into()), ..Default::default() }, t0).unwrap();
        // The background loop sends a heartbeat every minute while the app runs.
        let beat = |from: i64, to: i64| for m in from..=to { heartbeat_at(&db, t0 + Duration::minutes(m)).unwrap(); };
        beat(1, 24);
        // 25 min of work, then a 10 minute break
        switch(&db, "break", t0 + Duration::minutes(25)).unwrap();
        beat(26, 34);
        switch(&db, "work", t0 + Duration::minutes(35)).unwrap();
        beat(36, 38);
        // App closed / computer asleep for 2 hours: no heartbeats.
        let s = stop_at(&db, None, t0 + Duration::minutes(160)).unwrap();
        // work = 25 + (38-35) = 28 minutes; the 2h gap is not focus time
        assert_eq!(s["focused_seconds"], 28 * 60);
        assert_eq!(s["break_seconds"], 10 * 60);
        assert_eq!(s["wall_seconds"], 160 * 60);
        assert!(s["interrupted_seconds"].as_i64().unwrap() > 100 * 60);
        // only one active session at a time
        start_at(&db, &StartArgs::default(), t0 + Duration::minutes(200)).unwrap();
        assert!(start_at(&db, &StartArgs::default(), t0 + Duration::minutes(201)).is_err());
    }
}
