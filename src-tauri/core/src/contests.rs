//! Contest calendar, participation tracking and contest decision analysis.

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::sources::ContestRecord;
use crate::time::{iso, now, now_iso, parse};
use chrono::Duration;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn relevance(platform: &str, name: &str, ctype: Option<&str>) -> f64 {
    let n = name.to_lowercase();
    let olympiad = ["ioi", "tst", "olympiad", "olimpiad", "saralash", "egoi", "apio", "boi", "ceoi", "joi", "noi", "informatika"];
    if olympiad.iter().any(|k| n.contains(k)) {
        return 1.0;
    }
    match platform {
        "usaco" => 0.9,
        "codeforces" => {
            if n.contains("kotlin") || n.contains("april fools") {
                0.15
            } else if n.contains("div. 3") || n.contains("div. 4") {
                0.4
            } else if n.contains("div. 1") && !n.contains("div. 2") {
                0.5
            } else {
                0.8
            }
        }
        "atcoder" => match ctype {
            Some("ARC") => 0.8,
            Some("AGC") => 0.65,
            Some("ABC") => 0.6,
            _ => 0.4,
        },
        "robocontest" => 0.6,
        "codechef" => if n.contains("starters") { 0.5 } else { 0.35 },
        "dmoj" => 0.5,
        _ => 0.3,
    }
}

pub fn upsert(db: &Db, recs: &[ContestRecord]) -> Result<u32> {
    let c = db.conn();
    let tx = c.unchecked_transaction()?;
    let mut new = 0;
    for r in recs {
        if r.external_id.is_empty() || r.name.is_empty() {
            continue;
        }
        let rel = relevance(&r.platform, &r.name, r.contest_type.as_deref());
        let existed: Option<i64> = tx
            .query_row("SELECT id FROM contests WHERE platform=?1 AND external_id=?2", params![r.platform, r.external_id], |x| x.get(0))
            .optional()?;
        tx.execute(
            "INSERT INTO contests(platform,external_id,name,start_time,duration_sec,registration_deadline,url,contest_type,eligibility,is_online,verified,source,relevance,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'sync',?12,?13)
             ON CONFLICT(platform,external_id) DO UPDATE SET name=excluded.name,start_time=excluded.start_time,duration_sec=COALESCE(excluded.duration_sec,duration_sec),
               registration_deadline=COALESCE(excluded.registration_deadline,registration_deadline),url=COALESCE(excluded.url,url),contest_type=COALESCE(excluded.contest_type,contest_type),
               eligibility=COALESCE(excluded.eligibility,eligibility),verified=MAX(verified,excluded.verified),relevance=excluded.relevance,updated_at=excluded.updated_at",
            params![r.platform, r.external_id, r.name, r.start_time, r.duration_sec, r.registration_deadline, r.url, r.contest_type, r.eligibility, r.is_online as i64, r.verified as i64, rel, now_iso()],
        )?;
        if existed.is_none() {
            new += 1;
        }
    }
    tx.commit()?;
    Ok(new)
}

fn contest_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?, "platform": r.get::<_, String>(1)?, "external_id": r.get::<_, String>(2)?, "name": r.get::<_, String>(3)?,
        "start_time": r.get::<_, Option<String>>(4)?, "duration_sec": r.get::<_, Option<i64>>(5)?, "registration_deadline": r.get::<_, Option<String>>(6)?,
        "url": r.get::<_, Option<String>>(7)?, "contest_type": r.get::<_, Option<String>>(8)?, "eligibility": r.get::<_, Option<String>>(9)?,
        "is_online": r.get::<_, i64>(10)? != 0, "verified": r.get::<_, i64>(11)? != 0, "source": r.get::<_, String>(12)?, "relevance": r.get::<_, Option<f64>>(13)?,
    }))
}

const COLS: &str = "id,platform,external_id,name,start_time,duration_sec,registration_deadline,url,contest_type,eligibility,is_online,verified,source,relevance";

#[derive(Deserialize, Default)]
pub struct ListArgs {
    pub from: Option<String>,
    pub to: Option<String>,
    pub min_relevance: Option<f64>,
    pub platforms: Option<Vec<String>>,
    pub limit: Option<i64>,
}

pub fn list(db: &Db, a: &ListArgs) -> Result<Value> {
    let from = a.from.clone().unwrap_or_else(|| iso(now() - Duration::hours(6)));
    let to = a.to.clone().unwrap_or_else(|| iso(now() + Duration::days(60)));
    let c = db.conn();
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM contests WHERE start_time IS NOT NULL AND start_time>=?1 AND start_time<=?2 AND COALESCE(relevance,0)>=?3 ORDER BY start_time LIMIT ?4"
    ))?;
    let rows: Vec<Value> = st
        .query_map(params![from, to, a.min_relevance.unwrap_or(0.0), a.limit.unwrap_or(300)], contest_row)?
        .filter_map(|r| r.ok())
        .filter(|v| a.platforms.as_ref().map(|ps| ps.is_empty() || ps.iter().any(|p| v["platform"].as_str().map(|x| x.starts_with(p.as_str())).unwrap_or(false))).unwrap_or(true))
        .collect();
    Ok(json!(rows))
}

pub fn upcoming(db: &Db, limit: i64) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM contests WHERE start_time>=?1 ORDER BY start_time LIMIT 200"
    ))?;
    let mut rows: Vec<Value> = st.query_map([iso(now() - Duration::hours(3))], contest_row)?.filter_map(|r| r.ok()).collect();
    // Show in time order but drop low-relevance contests when there are many.
    rows.retain(|r| r["relevance"].as_f64().unwrap_or(0.0) >= 0.35);
    rows.truncate(limit as usize);
    Ok(json!(rows))
}

#[derive(Deserialize)]
pub struct ManualContest {
    pub name: String,
    pub platform: Option<String>,
    pub start_time: String,
    pub duration_min: Option<i64>,
    pub url: Option<String>,
    pub registration_deadline: Option<String>,
    pub eligibility: Option<String>,
    pub is_online: Option<bool>,
    pub contest_type: Option<String>,
}

/// Manually entered contests are always stored as unverified.
pub fn add_manual(db: &Db, m: &ManualContest) -> Result<Value> {
    if m.name.trim().is_empty() {
        return invalid("contest name is required");
    }
    let start = parse(&m.start_time).ok_or_else(|| CoachError::Invalid("start time must be ISO-8601".into()))?;
    let platform = m.platform.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| "manual".into());
    let ext = format!("manual-{}", now().timestamp_millis());
    let rel = relevance(&platform, &m.name, m.contest_type.as_deref());
    let c = db.conn();
    c.execute(
        "INSERT INTO contests(platform,external_id,name,start_time,duration_sec,registration_deadline,url,contest_type,eligibility,is_online,verified,source,relevance,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,'manual',?11,?12)",
        params![platform, ext, m.name.trim(), iso(start), m.duration_min.map(|d| d * 60), m.registration_deadline, m.url, m.contest_type, m.eligibility, m.is_online.unwrap_or(true) as i64, rel, now_iso()],
    )?;
    let id = c.last_insert_rowid();
    Ok(c.query_row(&format!("SELECT {COLS} FROM contests WHERE id=?1"), [id], contest_row)?)
}

pub fn delete_manual(db: &Db, id: i64) -> Result<()> {
    let n = db.conn().execute("DELETE FROM contests WHERE id=?1 AND source='manual'", [id])?;
    if n == 0 {
        return invalid("only manually added contests can be deleted");
    }
    Ok(())
}

// ---------------- participation & timeline ----------------

#[derive(Deserialize)]
pub struct ProblemSpec {
    pub label: String,
    pub name: Option<String>,
    pub problem_id: Option<i64>,
    pub max_score: Option<f64>,
    pub est_difficulty: Option<f64>,
}

#[derive(Deserialize)]
pub struct StartArgs {
    pub title: String,
    pub kind: String,
    pub duration_min: i64,
    pub contest_id: Option<i64>,
    pub session_id: Option<i64>,
    pub problems: Vec<ProblemSpec>,
    /// For retrospective logging of a past contest.
    pub started_at: Option<String>,
}

pub fn start(db: &Db, a: &StartArgs) -> Result<Value> {
    if !["live", "virtual", "tst_sim", "past"].contains(&a.kind.as_str()) {
        return invalid("kind must be live, virtual, tst_sim or past");
    }
    if a.duration_min <= 0 || a.duration_min > 24 * 60 {
        return invalid("duration must be between 1 minute and 24 hours");
    }
    let c = db.conn();
    let tx = c.unchecked_transaction()?;
    let started = a.started_at.clone().unwrap_or_else(now_iso);
    let status = if a.kind == "past" { "finished" } else { "running" };
    tx.execute(
        "INSERT INTO contest_participation(contest_id,session_id,title,kind,started_at,duration_min,status) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![a.contest_id, a.session_id, a.title, a.kind, started, a.duration_min, status],
    )?;
    let pid = tx.last_insert_rowid();
    for p in &a.problems {
        let (name, diff): (String, Option<f64>) = match p.problem_id {
            Some(id) => tx
                .query_row("SELECT name, calibrated_rating FROM problems WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?
                .unwrap_or((p.name.clone().unwrap_or_default(), None)),
            None => (p.name.clone().unwrap_or_else(|| format!("Problem {}", p.label)), None),
        };
        tx.execute(
            "INSERT INTO contest_problems(participation_id,label,problem_id,name,max_score,est_difficulty) VALUES(?1,?2,?3,?4,?5,?6)",
            params![pid, p.label, p.problem_id, name, p.max_score, p.est_difficulty.or(diff)],
        )?;
    }
    if a.kind == "past" {
        let end = parse(&started).map(|s| iso(s + Duration::minutes(a.duration_min)));
        tx.execute("UPDATE contest_participation SET ended_at=?2 WHERE id=?1", params![pid, end])?;
    }
    tx.commit()?;
    drop(c);
    get(db, pid)
}

pub const EVENT_TYPES: &[&str] = &["open", "start_solving", "switch_away", "return", "submit", "solved", "abandon", "note"];

#[derive(Deserialize)]
pub struct EventArgs {
    pub participation_id: i64,
    pub problem_label: Option<String>,
    pub event_type: String,
    /// If given, the event is treated as a retrospective estimate.
    pub at: Option<String>,
    pub minute_offset: Option<i64>,
    pub verdict: Option<String>,
    pub score: Option<f64>,
    pub note: Option<String>,
}

pub fn add_event(db: &Db, e: &EventArgs) -> Result<Value> {
    if !EVENT_TYPES.contains(&e.event_type.as_str()) {
        return invalid("unknown event type");
    }
    let c = db.conn();
    let (started, kind): (Option<String>, String) = c
        .query_row("SELECT started_at, kind FROM contest_participation WHERE id=?1", [e.participation_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| CoachError::NotFound("participation".into()))?;
    let (at, live) = match (&e.at, e.minute_offset) {
        (Some(t), _) => (parse(t).map(iso).ok_or_else(|| CoachError::Invalid("bad time".into()))?, false),
        (None, Some(m)) => {
            let s = started.as_deref().and_then(parse).ok_or_else(|| CoachError::Invalid("participation has no start".into()))?;
            (iso(s + Duration::minutes(m)), false)
        }
        (None, None) => (now_iso(), kind != "past"),
    };
    c.execute(
        "INSERT INTO contest_events(participation_id,problem_label,event_type,at,recorded_live,verdict,score,note) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![e.participation_id, e.problem_label, e.event_type, at, live as i64, e.verdict, e.score, e.note],
    )?;
    if e.event_type == "solved" {
        if let Some(l) = &e.problem_label {
            c.execute(
                "UPDATE contest_problems SET solved=1, score=COALESCE(?3, max_score, score) WHERE participation_id=?1 AND label=?2",
                params![e.participation_id, l, e.score],
            )?;
        }
    } else if e.event_type == "submit" {
        if let (Some(l), Some(s)) = (&e.problem_label, e.score) {
            c.execute(
                "UPDATE contest_problems SET score=MAX(COALESCE(score,0),?3) WHERE participation_id=?1 AND label=?2",
                params![e.participation_id, l, s],
            )?;
        }
    }
    Ok(json!({"ok": true, "at": at, "recorded_live": live}))
}

pub fn delete_event(db: &Db, id: i64) -> Result<()> {
    db.conn().execute("DELETE FROM contest_events WHERE id=?1", [id])?;
    Ok(())
}

pub fn finish(db: &Db, pid: i64, rank: Option<i64>, rating_change: Option<i64>, notes: Option<String>) -> Result<Value> {
    db.conn().execute(
        "UPDATE contest_participation SET status='finished', ended_at=COALESCE(ended_at,?2), rank=COALESCE(?3,rank), rating_change=COALESCE(?4,rating_change), notes=COALESCE(?5,notes) WHERE id=?1",
        params![pid, now_iso(), rank, rating_change, notes],
    )?;
    get(db, pid)
}

pub fn set_problem_result(db: &Db, pid: i64, label: &str, score: Option<f64>, solved: Option<bool>) -> Result<Value> {
    db.conn().execute(
        "UPDATE contest_problems SET score=COALESCE(?3,score), solved=COALESCE(?4,solved) WHERE participation_id=?1 AND label=?2",
        params![pid, label, score, solved.map(|b| b as i64)],
    )?;
    get(db, pid)
}

pub fn get(db: &Db, pid: i64) -> Result<Value> {
    let c = db.conn();
    let p = c
        .query_row(
            "SELECT id,contest_id,session_id,title,kind,started_at,ended_at,duration_min,rank,rating_change,notes,status FROM contest_participation WHERE id=?1",
            [pid],
            |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "contest_id": r.get::<_, Option<i64>>(1)?, "session_id": r.get::<_, Option<i64>>(2)?, "title": r.get::<_, String>(3)?,
                "kind": r.get::<_, String>(4)?, "started_at": r.get::<_, Option<String>>(5)?, "ended_at": r.get::<_, Option<String>>(6)?, "duration_min": r.get::<_, i64>(7)?,
                "rank": r.get::<_, Option<i64>>(8)?, "rating_change": r.get::<_, Option<i64>>(9)?, "notes": r.get::<_, Option<String>>(10)?, "status": r.get::<_, String>(11)?}))
            },
        )
        .optional()?
        .ok_or_else(|| CoachError::NotFound("participation".into()))?;
    let mut st = c.prepare("SELECT label,problem_id,name,max_score,score,solved,est_difficulty FROM contest_problems WHERE participation_id=?1 ORDER BY label")?;
    let problems: Vec<Value> = st
        .query_map([pid], |r| {
            Ok(json!({"label": r.get::<_, String>(0)?, "problem_id": r.get::<_, Option<i64>>(1)?, "name": r.get::<_, String>(2)?, "max_score": r.get::<_, Option<f64>>(3)?,
              "score": r.get::<_, Option<f64>>(4)?, "solved": r.get::<_, i64>(5)? != 0, "est_difficulty": r.get::<_, Option<f64>>(6)?}))
        })?
        .filter_map(|r| r.ok())
        .collect();
    let mut st = c.prepare("SELECT id,problem_label,event_type,at,recorded_live,verdict,score,note FROM contest_events WHERE participation_id=?1 ORDER BY at, id")?;
    let events: Vec<Value> = st
        .query_map([pid], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "problem_label": r.get::<_, Option<String>>(1)?, "event_type": r.get::<_, String>(2)?, "at": r.get::<_, String>(3)?,
              "recorded_live": r.get::<_, i64>(4)? != 0, "verdict": r.get::<_, Option<String>>(5)?, "score": r.get::<_, Option<f64>>(6)?, "note": r.get::<_, Option<String>>(7)?}))
        })?
        .filter_map(|r| r.ok())
        .collect();
    let mut p = p;
    p["problems"] = json!(problems);
    p["events"] = json!(events);
    Ok(p)
}

pub fn list_participations(db: &Db, limit: i64) -> Result<Value> {
    let ids: Vec<i64> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT id FROM contest_participation ORDER BY COALESCE(started_at,'') DESC, id DESC LIMIT ?1")?;
        let rows = st.query_map([limit], |r| r.get(0))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut out = vec![];
    for id in ids {
        let mut p = get(db, id)?;
        let solved = p["problems"].as_array().map(|a| a.iter().filter(|x| x["solved"] == true).count()).unwrap_or(0);
        p["solved_count"] = json!(solved);
        p.as_object_mut().unwrap().remove("events");
        out.push(p);
    }
    Ok(json!(out))
}

/// Post-contest decision analysis from recorded events.
pub fn analyse(db: &Db, pid: i64) -> Result<Value> {
    let p = get(db, pid)?;
    analyse_value(&p)
}

pub fn analyse_value(p: &Value) -> Result<Value> {
    let start = p["started_at"].as_str().and_then(parse).ok_or_else(|| CoachError::Invalid("contest has no start time".into()))?;
    let duration = p["duration_min"].as_i64().unwrap_or(0).max(1) as f64;
    let end_t = start + Duration::minutes(duration as i64);
    let events = p["events"].as_array().cloned().unwrap_or_default();
    let problems = p["problems"].as_array().cloned().unwrap_or_default();
    if events.is_empty() {
        return Ok(json!({"enough_data": false, "message": "No timeline events were recorded for this contest, so decisions cannot be analysed. Use the quick controls during the contest (or add estimated events afterwards)."}));
    }
    let live = events.iter().filter(|e| e["recorded_live"] == true).count();
    let retro = events.len() - live;
    let minute = |e: &Value| -> f64 { e["at"].as_str().and_then(parse).map(|t| (t - start).num_seconds() as f64 / 60.0).unwrap_or(0.0).clamp(0.0, duration) };

    // Difficulty ordering: explicit estimate, else label order.
    let mut diff: HashMap<String, f64> = HashMap::new();
    let mut labels: Vec<String> = problems.iter().filter_map(|x| x["label"].as_str().map(String::from)).collect();
    labels.sort();
    for (i, pr) in problems.iter().enumerate() {
        let l = pr["label"].as_str().unwrap_or("").to_string();
        let rank = labels.iter().position(|x| *x == l).unwrap_or(i) as f64;
        diff.insert(l, pr["est_difficulty"].as_f64().unwrap_or(1000.0 + rank * 300.0));
    }
    let solved_set: HashMap<String, bool> = problems.iter().map(|x| (x["label"].as_str().unwrap_or("").to_string(), x["solved"] == true)).collect();

    #[derive(Default, Clone)]
    struct Stat {
        time: f64,
        first_open: Option<f64>,
        solved_at: Option<f64>,
        first_submit: Option<f64>,
        wrong: i64,
        abandons: i64,
        visits: i64,
    }
    let mut stats: HashMap<String, Stat> = HashMap::new();
    let mut current: Option<(String, f64)> = None;
    let mut switches = 0;
    let mut order: Vec<String> = vec![];
    let close = |cur: &mut Option<(String, f64)>, at: f64, stats: &mut HashMap<String, Stat>| {
        if let Some((l, s)) = cur.take() {
            stats.entry(l).or_default().time += (at - s).max(0.0);
        }
    };
    for e in &events {
        let Some(label) = e["problem_label"].as_str().map(String::from) else { continue };
        let t = minute(e);
        let ty = e["event_type"].as_str().unwrap_or("");
        let st = stats.entry(label.clone()).or_default();
        match ty {
            "open" | "start_solving" | "return" => {
                if st.first_open.is_none() {
                    st.first_open = Some(t);
                    order.push(label.clone());
                }
                st.visits += 1;
                if current.as_ref().map(|c| c.0 != label).unwrap_or(false) {
                    switches += 1;
                }
                if current.as_ref().map(|c| c.0 != label).unwrap_or(true) {
                    close(&mut current, t, &mut stats);
                    current = Some((label.clone(), t));
                }
            }
            "submit" => {
                if st.first_submit.is_none() {
                    st.first_submit = Some(t);
                }
                if e["verdict"].as_str().map(|v| v != "AC" && !v.is_empty()).unwrap_or(false) {
                    st.wrong += 1;
                }
                if current.is_none() {
                    current = Some((label.clone(), t));
                }
            }
            "solved" => {
                if st.solved_at.is_none() {
                    st.solved_at = Some(t);
                }
                if st.first_open.is_none() {
                    st.first_open = Some(t);
                    order.push(label.clone());
                }
                if current.as_ref().map(|c| c.0 == label).unwrap_or(false) {
                    close(&mut current, t, &mut stats);
                }
            }
            "switch_away" | "abandon" => {
                if ty == "abandon" {
                    st.abandons += 1;
                }
                if current.as_ref().map(|c| c.0 == label).unwrap_or(false) {
                    close(&mut current, t, &mut stats);
                }
            }
            _ => {}
        }
    }
    let end_min = (p["ended_at"].as_str().and_then(parse).unwrap_or(end_t) - start).num_seconds() as f64 / 60.0;
    close(&mut current, end_min.clamp(0.0, duration), &mut stats);

    let mut findings: Vec<Value> = vec![];
    let easiest = labels.iter().min_by(|a, b| diff[*a].partial_cmp(&diff[*b]).unwrap()).cloned();
    let first = order.first().cloned();

    // 1. Starting problem
    if let (Some(f), Some(e)) = (&first, &easiest) {
        let fs = &stats[f];
        let good = f == e || fs.solved_at.map(|s| s - fs.first_open.unwrap_or(0.0) < duration * 0.2).unwrap_or(false);
        findings.push(json!({"key": "start_choice", "ok": good,
            "title": if good { "Good starting choice".to_string() } else { format!("Started with {f} instead of the easiest problem {e}") },
            "detail": format!("You first opened {f} (est. difficulty {:.0}); the easiest available was {e} (est. {:.0}).", diff[f], diff[e])}));
    }
    // 2. Too long on one problem
    for (l, s) in &stats {
        let share = s.time / duration;
        if s.solved_at.is_none() && share > 0.35 {
            findings.push(json!({"key": "sunk_time", "ok": false, "problem": l,
                "title": format!("Spent {:.0} min ({:.0}% of the contest) on {l} without solving it", s.time, share * 100.0),
                "detail": "Set a checkpoint (e.g. every 25–30 min with no progress) to reassess and look at other problems."}));
        }
    }
    // 3. Switching frequency
    let hours = duration / 60.0;
    let per_hour = switches as f64 / hours.max(0.5);
    findings.push(json!({"key": "switching", "ok": per_hour <= 4.0,
        "title": if per_hour > 4.0 { format!("Switched problems often ({switches} switches, {per_hour:.1}/hour)") } else { format!("Switching looked controlled ({switches} switches)") },
        "detail": if per_hour > 4.0 { "Frequent switching usually means no plan for each problem; commit to a sub-goal before moving." } else { "" }}));
    // 4. Ignored easier problems
    let mut ignored = vec![];
    for l in &labels {
        let s = stats.get(l).cloned().unwrap_or_default();
        let harder_worked = stats.iter().any(|(o, os)| diff[o] > diff[l] && os.time > 15.0);
        let opened_late = s.first_open.map(|t| t > duration * 0.5).unwrap_or(true);
        if harder_worked && opened_late && !solved_set.get(l).copied().unwrap_or(false) {
            ignored.push(l.clone());
        }
    }
    if !ignored.is_empty() {
        findings.push(json!({"key": "ignored_easier", "ok": false, "problems": ignored,
            "title": format!("Easier problem(s) {} were left unopened or opened late", ignored.join(", ")),
            "detail": "Read every problem in the first ~10% of a contest so easier points are not missed."}));
    }
    // 5. Implementation time loss
    let mut debug_time = 0.0;
    let mut wrong_total = 0;
    for s in stats.values() {
        wrong_total += s.wrong;
        if let (Some(fs), Some(sa)) = (s.first_submit, s.solved_at) {
            if s.wrong > 0 {
                debug_time += (sa - fs).max(0.0);
            }
        }
    }
    findings.push(json!({"key": "implementation_loss", "ok": wrong_total == 0,
        "title": format!("~{debug_time:.0} min between first wrong submission and AC ({wrong_total} rejected submissions)"),
        "detail": if wrong_total > 0 { "Test edge cases (n=1, max values, overflow with #define int long long) before submitting." } else { "No rejected submissions recorded." }}));
    // 6. Recommended order vs actual
    let mut recommended = labels.clone();
    recommended.sort_by(|a, b| {
        let va = problems.iter().find(|x| x["label"] == a.as_str()).and_then(|x| x["max_score"].as_f64()).unwrap_or(100.0) / diff[a];
        let vb = problems.iter().find(|x| x["label"] == b.as_str()).and_then(|x| x["max_score"].as_f64()).unwrap_or(100.0) / diff[b];
        vb.partial_cmp(&va).unwrap()
    });
    let mut inversions = 0;
    let mut pairs = 0;
    for i in 0..order.len() {
        for j in i + 1..order.len() {
            pairs += 1;
            let (pi, pj) = (recommended.iter().position(|x| *x == order[i]), recommended.iter().position(|x| *x == order[j]));
            if let (Some(pi), Some(pj)) = (pi, pj) {
                if pi > pj {
                    inversions += 1;
                }
            }
        }
    }
    let order_quality = if pairs == 0 { 1.0 } else { 1.0 - inversions as f64 / pairs as f64 };
    let productive: f64 = stats.iter().filter(|(l, _)| solved_set.get(*l).copied().unwrap_or(false)).map(|(_, s)| s.time).sum();
    let tracked: f64 = stats.values().map(|s| s.time).sum();
    let score: f64 = problems.iter().map(|x| x["score"].as_f64().unwrap_or(if x["solved"] == true { x["max_score"].as_f64().unwrap_or(0.0) } else { 0.0 })).sum();
    let max_score: f64 = problems.iter().filter_map(|x| x["max_score"].as_f64()).sum();

    let per_problem: Vec<Value> = labels
        .iter()
        .map(|l| {
            let s = stats.get(l).cloned().unwrap_or_default();
            json!({"label": l, "minutes": (s.time * 10.0).round() / 10.0, "first_open_min": s.first_open, "solved_at_min": s.solved_at,
                   "wrong_submissions": s.wrong, "visits": s.visits, "abandons": s.abandons, "est_difficulty": diff[l], "solved": solved_set.get(l).copied().unwrap_or(false)})
        })
        .collect();
    let execution_score = {
        let start_ok = findings.iter().find(|f| f["key"] == "start_choice").map(|f| f["ok"] == true).unwrap_or(true);
        let mut s = 0.4 * order_quality + 0.3 * if tracked > 0.0 { productive / tracked } else { 0.0 } + if start_ok { 0.15 } else { 0.0 } + if per_hour <= 4.0 { 0.15 } else { 0.05 };
        s -= 0.05 * ignored.len() as f64;
        (s.clamp(0.0, 1.0) * 100.0).round()
    };
    Ok(json!({
        "enough_data": true,
        "data_quality": {"live_events": live, "estimated_events": retro,
            "note": if retro > live { "Most events were entered afterwards as estimates; treat timings as approximate." } else { "Based mainly on events recorded live during the contest." }},
        "actual_order": order, "recommended_order": recommended, "order_quality": (order_quality * 100.0).round(),
        "switches": switches, "productive_minutes": productive.round(), "tracked_minutes": tracked.round(),
        "score": if max_score > 0.0 { json!(score) } else { Value::Null }, "max_score": if max_score > 0.0 { json!(max_score) } else { Value::Null },
        "execution_score": execution_score,
        "per_problem": per_problem, "findings": findings
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_contests_are_unverified() {
        let db = Db::open_in_memory().unwrap();
        let c = add_manual(&db, &ManualContest { name: "Uzbekistan TST 2".into(), platform: None, start_time: "2027-02-10T05:00:00Z".into(), duration_min: Some(300), url: None, registration_deadline: None, eligibility: None, is_online: Some(false), contest_type: None }).unwrap();
        assert_eq!(c["verified"], false);
        assert_eq!(c["relevance"], 1.0);
    }

    #[test]
    fn timeline_events_drive_analysis() {
        let db = Db::open_in_memory().unwrap();
        let p = start(&db, &StartArgs {
            title: "TST simulation".into(), kind: "past".into(), duration_min: 300, contest_id: None, session_id: None,
            started_at: Some("2026-12-01T05:00:00Z".into()),
            problems: vec![
                ProblemSpec { label: "A".into(), name: Some("Easy".into()), problem_id: None, max_score: Some(100.0), est_difficulty: Some(1400.0) },
                ProblemSpec { label: "B".into(), name: Some("Mid".into()), problem_id: None, max_score: Some(100.0), est_difficulty: Some(1900.0) },
                ProblemSpec { label: "C".into(), name: Some("Hard".into()), problem_id: None, max_score: Some(100.0), est_difficulty: Some(2600.0) },
            ],
        }).unwrap();
        let id = p["id"].as_i64().unwrap();
        let ev = |label: &str, t: &str, m: i64, v: Option<&str>| add_event(&db, &EventArgs { participation_id: id, problem_label: Some(label.into()), event_type: t.into(), at: None, minute_offset: Some(m), verdict: v.map(String::from), score: None, note: None }).unwrap();
        ev("C", "open", 0, None);
        ev("C", "abandon", 150, None);
        ev("B", "open", 150, None);
        ev("B", "submit", 200, Some("WA"));
        ev("B", "submit", 230, Some("AC"));
        ev("B", "solved", 230, None);
        let a = analyse(&db, id).unwrap();
        assert_eq!(a["enough_data"], true);
        assert_eq!(a["actual_order"], json!(["C", "B"]));
        let keys: Vec<String> = a["findings"].as_array().unwrap().iter().filter(|f| f["ok"] == false).map(|f| f["key"].as_str().unwrap().to_string()).collect();
        assert!(keys.contains(&"start_choice".to_string()));
        assert!(keys.contains(&"sunk_time".to_string()));
        assert!(keys.contains(&"ignored_easier".to_string()));
        assert!(keys.contains(&"implementation_loss".to_string()));
        assert_eq!(a["data_quality"]["estimated_events"], 6);
        // events persisted
        assert_eq!(get(&db, id).unwrap()["events"].as_array().unwrap().len(), 6);
    }
}
