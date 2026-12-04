//! Training session generator and weekly planning engine.

use crate::analytics;
use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::recommend::{self, Request};
use crate::taxonomy;
use crate::time::{date_str, iso, local_date, local_to_utc, now, now_iso, parse, parse_date};
use chrono::{Duration, NaiveDate};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub const TYPES: &[(&str, &str)] = &[
    ("topic", "Topic-focused practice"),
    ("mixed", "Mixed problem-solving"),
    ("virtual", "Virtual contest"),
    ("tst_sim", "TST simulation"),
    ("cf_prep", "Codeforces contest preparation"),
    ("upsolve", "Upsolving session"),
    ("revision", "Revision session"),
];

#[derive(Deserialize, Default, Clone)]
pub struct Spec {
    pub session_type: String,
    pub topic: Option<String>,
    pub minutes: Option<i64>,
    pub planned_start: Option<String>,
    pub problem_count: Option<usize>,
    /// TST simulation: points per problem (default 100).
    pub points_per_problem: Option<f64>,
}

fn block(kind: &str, minutes: i64, title: &str) -> Value {
    json!({"kind": kind, "minutes": minutes, "title": title})
}

fn problem_block(p: &Value, minutes: i64, order: usize) -> Value {
    json!({"kind": "problem", "minutes": minutes, "order": order, "problem_id": p["id"], "title": p["name"], "platform": p["platform"],
           "url": p["url"], "rating": p["rating"], "difficulty_label": p["difficulty_label"], "reason": p["reason"], "topics": p["topic_names"]})
}

/// Insert breaks so no work stretch exceeds ~70 minutes.
fn with_breaks(blocks: Vec<Value>) -> Vec<Value> {
    let mut out = vec![];
    let mut run = 0;
    let n = blocks.len();
    for (i, b) in blocks.into_iter().enumerate() {
        let m = b["minutes"].as_i64().unwrap_or(0);
        if run > 0 && run + m > 75 && b["kind"] == "problem" {
            out.push(block("break", 10, "Break — stand up, water, no screens"));
            run = 0;
        }
        run += m;
        out.push(b);
        let _ = (i, n);
    }
    out
}

fn ladder(db: &Db, topic: Option<String>, offsets: &[f64], purpose: &str, per_problem_cap: Option<i64>, exclude: &mut Vec<i64>) -> Result<Vec<Value>> {
    let mut out = vec![];
    for off in offsets {
        let r = recommend::recommend(db, &Request {
            topic: topic.clone(), count: 1, rating_offset: Some(*off), exclude_ids: exclude.clone(), purpose: Some(purpose.into()),
            max_minutes: per_problem_cap, ..Default::default()
        })?;
        if let Some(p) = r.into_iter().next() {
            exclude.push(p["id"].as_i64().unwrap_or(0));
            out.push(p);
        }
    }
    Ok(out)
}

fn time_box(p: &Value) -> i64 {
    (p["est_minutes"].as_i64().unwrap_or(40) as f64 * 1.3).round().clamp(20.0, 120.0) as i64
}

pub fn weakest_topic(db: &Db) -> Result<Option<(String, String)>> {
    let (weak, _) = analytics::weaknesses(db, now(), false)?;
    for w in weak {
        if let Some(t) = w.topic {
            if taxonomy::TOPICS.iter().any(|x| x.0 == t) || taxonomy::GROUPS.iter().any(|g| g.0 == t) {
                return Ok(Some((t, w.title)));
            }
        }
    }
    // Otherwise the least-covered core group.
    let (_, groups) = analytics::topic_stats(db, now())?;
    let core = ["dp", "graphs", "trees", "segment_trees", "combinatorics", "number_theory", "strings", "greedy", "data_structures"];
    let mut g: Vec<_> = groups.into_iter().filter(|g| core.contains(&g.key.as_str())).collect();
    g.sort_by(|a, b| a.attempts.cmp(&b.attempts).then(a.score.partial_cmp(&b.score).unwrap()));
    Ok(g.first().map(|g| (g.key.clone(), format!("{} has the least recorded practice ({} attempts)", g.name, g.attempts))))
}

pub fn generate(db: &Db, spec: &Spec) -> Result<Value> {
    let t = spec.session_type.as_str();
    let Some(type_name) = TYPES.iter().find(|x| x.0 == t).map(|x| x.1) else {
        return invalid("unknown session type");
    };
    let mut exclude: Vec<i64> = vec![];
    let mut blocks: Vec<Value> = vec![];
    let mut criteria: Vec<String> = vec![];
    let mut objective: String;
    let mut topic = spec.topic.clone();
    let mut contest_problems: Vec<Value> = vec![];
    let mut duration: i64;
    let mut notes: Vec<String> = vec![];
    match t {
        "topic" => {
            if topic.is_none() {
                if let Some((tp, why)) = weakest_topic(db)? {
                    notes.push(format!("Topic chosen automatically: {why}."));
                    topic = Some(tp);
                }
            }
            let tp = topic.clone().ok_or_else(|| CoachError::Invalid("choose a topic".into()))?;
            let tname = taxonomy::GROUPS.iter().find(|g| g.0 == tp).map(|g| g.1.to_string()).unwrap_or_else(|| taxonomy::topic_name(&tp));
            let check = crate::graph::check_topic(db, &tp)?;
            let gaps: Vec<String> = check["gaps"].as_array().cloned().unwrap_or_default().iter().filter_map(|g| g["name"].as_str().map(String::from)).collect();
            objective = format!("Build independent problem-solving in {tname} with a graded difficulty ladder.");
            blocks.push(block("warmup", 10, &format!("Re-read your observations and mistakes tagged {tname}")));
            if !gaps.is_empty() {
                blocks.push(block("review", 20, &format!("Prerequisite revision first: {}", gaps.join(", "))));
                notes.push(format!("Prerequisite gaps detected for {tname}: {}.", gaps.join(", ")));
            }
            let n = spec.problem_count.unwrap_or(3).clamp(2, 5);
            let offsets: Vec<f64> = [-50.0, 120.0, 280.0, 420.0, 520.0].iter().take(n).copied().collect();
            let ps = ladder(db, Some(tp.clone()), &offsets, "tst", None, &mut exclude)?;
            for (i, p) in ps.iter().enumerate() {
                blocks.push(problem_block(p, time_box(p), i + 1));
            }
            blocks.push(block("reflection", 10, "Record the key observation for each problem (Observation Notebook)"));
            criteria = vec![
                "Work on every problem for at least its time box before taking Hint 1".into(),
                format!("Solve at least {} of {} problems; at least one independently", (ps.len() as f64 * 0.6).ceil() as usize, ps.len()),
                "Write one observation per solved problem and one mistake entry per failed one".into(),
            ];
            contest_problems = ps;
        }
        "mixed" => {
            objective = "Practise recognising the technique from the statement alone (no topic labels).".into();
            let mut ps = vec![];
            for off in [0.0, 150.0, 300.0] {
                let mut r = recommend::recommend(db, &Request { count: 1, rating_offset: Some(off), exclude_ids: exclude.clone(), purpose: Some("tst".into()), ..Default::default() })?;
                if let Some(p) = r.pop() {
                    exclude.push(p["id"].as_i64().unwrap_or(0));
                    ps.push(p);
                }
            }
            blocks.push(block("warmup", 5, "Decide on a technique for each problem within 10 minutes before coding (write it down)"));
            for (i, p) in ps.iter().enumerate() {
                let mut b = problem_block(p, time_box(p), i + 1);
                b["hide_topics"] = json!(true);
                blocks.push(b);
            }
            blocks.push(block("reflection", 10, "Compare your technique guesses with the actual solutions"));
            criteria = vec![
                "Commit to a technique guess for each problem within 10 minutes".into(),
                "Attempt all problems; solve at least two".into(),
                "Log technique-recognition mistakes in the Mistake Notebook".into(),
            ];
            contest_problems = ps;
        }
        "cf_prep" => {
            objective = "Rehearse Codeforces Div. 2 pacing: fast, accurate solutions on B–D level problems.".into();
            let ps = ladder(db, None, &[-150.0, 0.0, 150.0, 300.0], "cf", None, &mut exclude)?;
            for (i, p) in ps.iter().enumerate() {
                blocks.push(problem_block(p, (time_box(p) as f64 * 0.8) as i64, i + 1));
            }
            criteria = vec!["Solve the first two within 40 minutes total".into(), "No more than one wrong submission per problem (test edge cases first)".into()];
            contest_problems = ps;
        }
        "upsolve" => {
            objective = "Close the gap on problems you attempted but did not solve.".into();
            let ids: Vec<i64> = {
                let c = db.conn();
                let mut st = c.prepare(
                    "SELECT g.problem_id FROM problem_progress g WHERE g.status='attempted' AND g.attempts>0 ORDER BY g.last_attempt_at DESC LIMIT 6",
                )?;
                let v = st.query_map([], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
                v
            };
            let mut ps = vec![];
            for id in ids.into_iter().take(spec.problem_count.unwrap_or(3)) {
                let mut p = crate::problems::get(db, id)?;
                p["reason"] = json!(format!("Attempted {} time(s) without solving; last attempt {}.", p["attempts"], p["last_attempt_at"].as_str().unwrap_or("?")));
                p["topic_names"] = json!(p["topics"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(taxonomy::topic_name)).collect::<Vec<_>>()).unwrap_or_default());
                ps.push(p);
            }
            if ps.is_empty() {
                notes.push("No attempted-but-unsolved problems recorded yet; using recommended upsolve candidates instead.".into());
                ps = recommend::recommend(db, &Request { count: 3, purpose: Some("upsolve".into()), ..Default::default() })?;
            }
            for (i, p) in ps.iter().enumerate() {
                blocks.push(problem_block(p, 45, i + 1));
            }
            blocks.push(block("reflection", 10, "For each problem: what was missing in your original attempt?"));
            criteria = vec!["Re-attempt each problem for 30+ minutes before Hint 1".into(), "Record why the original approach failed".into()];
            contest_problems = ps;
        }
        "revision" => {
            objective = "Strengthen long-term retention of observations, mistakes and techniques.".into();
            let due = crate::srs::due(db, 15)?;
            let n = due["due"].as_array().map(|a| a.len()).unwrap_or(0);
            blocks.push(block("recall", (n as i64 * 3).clamp(10, 45), &format!("Active recall: {n} due item(s) — answer before revealing notes")));
            let failed: Vec<i64> = {
                let c = db.conn();
                let mut st = c.prepare("SELECT DISTINCT m.problem_id FROM mistakes m JOIN problem_progress g ON g.problem_id=m.problem_id WHERE m.problem_id IS NOT NULL ORDER BY m.created_at DESC LIMIT 2")?;
                let v = st.query_map([], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
                v
            };
            for (i, id) in failed.into_iter().enumerate() {
                let mut p = crate::problems::get(db, id)?;
                p["reason"] = json!("Linked to a recorded mistake: re-solve from scratch without notes.");
                p["topic_names"] = json!([]);
                blocks.push(problem_block(&p, 40, i + 1));
                contest_problems.push(p);
            }
            criteria = vec!["Complete all due recalls honestly (rate accuracy before revealing)".into(), "Re-solve mistake-linked problems without opening notes".into()];
        }
        "virtual" | "tst_sim" => {
            let ability = crate::problems::ability(db);
            if t == "virtual" {
                let (cid, cname, platform, dur) = pick_virtual_contest(db, ability)?.ok_or_else(|| CoachError::Invalid("no suitable past contest found in the local catalogue; synchronise Codeforces/AtCoder/USACO first".into()))?;
                objective = format!("Virtual contest: {cname}. Practise full-contest decision making.");
                duration = spec.minutes.unwrap_or(dur);
                let c = db.conn();
                let mut st = c.prepare("SELECT id FROM problems WHERE platform=?1 AND contest_id=?2 ORDER BY external_id")?;
                let ids: Vec<i64> = st.query_map(params![platform, cid], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
                drop(st);
                drop(c);
                for id in ids {
                    let mut p = crate::problems::get(db, id)?;
                    p["reason"] = json!("Part of the virtual contest");
                    contest_problems.push(p);
                }
                notes.push("Open the contest on the platform in virtual mode if it offers one; use the timeline tracker here.".into());
            } else {
                duration = spec.minutes.unwrap_or(300).clamp(60, 600);
                objective = format!("TST simulation ({} h): olympiad problems, subtask scoring, full-length concentration.", duration as f64 / 60.0);
                let n = spec.problem_count.unwrap_or(3).clamp(2, 5);
                let offsets: Vec<f64> = [150.0, 450.0, 750.0, 900.0, 1000.0].iter().take(n).copied().collect();
                for off in offsets {
                    let mut r = recommend::recommend(db, &Request { count: 1, rating_offset: Some(off), exclude_ids: exclude.clone(), purpose: Some("tst".into()), platforms: Some(vec!["oj.uz".into(), "usaco".into()]), ..Default::default() })?;
                    if r.is_empty() {
                        r = recommend::recommend(db, &Request { count: 1, rating_offset: Some(off), exclude_ids: exclude.clone(), purpose: Some("tst".into()), ..Default::default() })?;
                    }
                    if let Some(p) = r.pop() {
                        exclude.push(p["id"].as_i64().unwrap_or(0));
                        contest_problems.push(p);
                    }
                }
                notes.push("Scores are estimated from the subtask points you record after the simulation.".into());
            }
            if contest_problems.is_empty() {
                return invalid("not enough problems in the local catalogue for this session; synchronise sources first");
            }
            blocks.push(block("contest", duration, "Contest — use the timeline controls (open / submit / solved / switch)"));
            for (i, p) in contest_problems.iter().enumerate() {
                let mut b = problem_block(p, 0, i + 1);
                b["label"] = json!(((b'A' + i as u8) as char).to_string());
                b["max_score"] = json!(if t == "tst_sim" { spec.points_per_problem.unwrap_or(100.0) } else { 0.0 });
                blocks.push(b);
            }
            blocks.push(block("analysis", 30, "Post-contest analysis: review the timeline, then upsolve"));
            criteria = vec![
                format!("Stay in the contest for the full {duration} minutes"),
                "Record timeline events for every problem you open".into(),
                "Complete the post-contest analysis and log mistakes".into(),
            ];
            let total = duration + 30;
            return persist(db, t, type_name, &objective, topic.as_deref(), spec, total, &blocks, &criteria, &contest_problems, &notes);
        }
        _ => unreachable!(),
    }
    blocks = with_breaks(blocks);
    duration = blocks.iter().map(|b| b["minutes"].as_i64().unwrap_or(0)).sum();
    if let Some(m) = spec.minutes {
        // Trim trailing problem blocks to fit the requested length.
        while duration > m && blocks.iter().filter(|b| b["kind"] == "problem").count() > 1 {
            if let Some(pos) = blocks.iter().rposition(|b| b["kind"] == "problem") {
                let removed = blocks.remove(pos);
                contest_problems.retain(|p| p["id"] != removed["problem_id"]);
            }
            blocks = with_breaks(blocks.into_iter().filter(|b| b["kind"] != "break").collect());
            duration = blocks.iter().map(|b| b["minutes"].as_i64().unwrap_or(0)).sum();
        }
    }
    if contest_problems.is_empty() && t != "revision" {
        notes.push("No matching problems were found in the local catalogue. Synchronise sources or widen the topic.".into());
    }
    objective = objective.trim().to_string();
    persist(db, t, type_name, &objective, topic.as_deref(), spec, duration, &blocks, &criteria, &contest_problems, &notes)
}

#[allow(clippy::too_many_arguments)]
fn persist(db: &Db, t: &str, type_name: &str, objective: &str, topic: Option<&str>, spec: &Spec, minutes: i64, blocks: &[Value], criteria: &[String], problems: &[Value], notes: &[String]) -> Result<Value> {
    let progression: Vec<Value> = problems.iter().map(|p| p["rating"].clone()).collect();
    let plan = json!({"blocks": blocks, "difficulty_progression": progression, "notes": notes, "recommended_order": problems.iter().map(|p| p["name"].clone()).collect::<Vec<_>>()});
    let title = match topic {
        Some(tp) => format!("{type_name}: {}", taxonomy::GROUPS.iter().find(|g| g.0 == tp).map(|g| g.1.to_string()).unwrap_or_else(|| taxonomy::topic_name(tp))),
        None => type_name.to_string(),
    };
    let sid = {
        let c = db.conn();
        c.execute(
            "INSERT INTO training_sessions(session_type,title,objective,topic,planned_start,planned_minutes,status,plan,completion_criteria,created_at) VALUES(?1,?2,?3,?4,?5,?6,'planned',?7,?8,?9)",
            params![t, title, objective, topic, spec.planned_start, minutes, plan.to_string(), serde_json::to_string(criteria)?, now_iso()],
        )?;
        c.last_insert_rowid()
    };
    let deadline = spec.planned_start.as_deref().and_then(parse).map(|s| iso(s + Duration::minutes(minutes)));
    if t == "virtual" || t == "tst_sim" {
        crate::tasks::save(db, &crate::tasks::TaskInput {
            title: title.clone(), kind: Some("virtual_contest".into()), session_id: Some(sid), est_minutes: Some(minutes), priority: Some(3),
            deadline: deadline.clone(), planned_start: spec.planned_start.clone(), description: Some(objective.to_string()), ..Default::default()
        })?;
    } else {
        for p in problems {
            crate::tasks::save(db, &crate::tasks::TaskInput {
                title: format!("Solve: {}", p["name"].as_str().unwrap_or("problem")),
                kind: Some(if t == "upsolve" { "upsolve".into() } else { "solve".into() }),
                problem_id: p["id"].as_i64(), session_id: Some(sid), est_minutes: p["est_minutes"].as_i64(), priority: Some(2),
                deadline: deadline.clone(), planned_start: spec.planned_start.clone(), description: p["reason"].as_str().map(String::from),
                links: p["url"].as_str().map(|u| vec![u.to_string()]), topic: topic.map(String::from), ..Default::default()
            })?;
        }
        if t == "revision" {
            crate::tasks::save(db, &crate::tasks::TaskInput {
                title: "Complete due active-recall reviews".into(), kind: Some("review_mistakes".into()), session_id: Some(sid),
                deadline, planned_start: spec.planned_start.clone(), ..Default::default()
            })?;
        }
    }
    get(db, sid)
}

fn pick_virtual_contest(db: &Db, ability: f64) -> Result<Option<(String, String, String, i64)>> {
    let c = db.conn();
    // Contests whose problems you have not touched, with an average difficulty near your level.
    let mut st = c.prepare(
        "SELECT p.platform, p.contest_id, MAX(p.contest_name), AVG(p.calibrated_rating), COUNT(*), SUM(COALESCE(g.attempts,0))
         FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id
         WHERE p.contest_id IS NOT NULL AND p.platform IN ('codeforces','atcoder','usaco') AND p.calibrated_rating IS NOT NULL
         GROUP BY p.platform, p.contest_id HAVING COUNT(*) BETWEEN 3 AND 9 AND SUM(COALESCE(g.attempts,0))=0
           AND AVG(p.calibrated_rating) BETWEEN ?1 AND ?2
         ORDER BY RANDOM() LIMIT 1",
    )?;
    let r = st
        .query_row(params![ability - 50.0, ability + 400.0], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, f64>(3)?)))
        .optional()?;
    Ok(r.map(|(platform, cid, name, _)| {
        let dur: i64 = c
            .query_row("SELECT duration_sec FROM contests WHERE platform=?1 AND external_id=?2", params![platform, cid], |r| r.get::<_, Option<i64>>(0))
            .optional()
            .ok()
            .flatten()
            .flatten()
            .map(|s| s / 60)
            .unwrap_or(match platform.as_str() {
                "usaco" => 240,
                "atcoder" => 100,
                _ => 120,
            });
        (cid.clone(), name.unwrap_or(cid), platform, dur)
    }))
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    let plan: String = r.get(8)?;
    let crit: String = r.get(9)?;
    Ok(json!({
        "id": r.get::<_, i64>(0)?, "session_type": r.get::<_, String>(1)?, "title": r.get::<_, String>(2)?, "objective": r.get::<_, String>(3)?,
        "topic": r.get::<_, Option<String>>(4)?, "planned_start": r.get::<_, Option<String>>(5)?, "planned_minutes": r.get::<_, i64>(6)?,
        "status": r.get::<_, String>(7)?, "plan": serde_json::from_str::<Value>(&plan).unwrap_or(json!({})),
        "completion_criteria": serde_json::from_str::<Value>(&crit).unwrap_or(json!([])), "created_at": r.get::<_, String>(10)?,
        "started_at": r.get::<_, Option<String>>(11)?, "ended_at": r.get::<_, Option<String>>(12)?, "replanned_from": r.get::<_, Option<i64>>(13)?,
    }))
}
const COLS: &str = "id,session_type,title,objective,topic,planned_start,planned_minutes,status,plan,completion_criteria,created_at,started_at,ended_at,replanned_from";

pub fn get(db: &Db, id: i64) -> Result<Value> {
    let mut s = db
        .conn()
        .query_row(&format!("SELECT {COLS} FROM training_sessions WHERE id=?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoachError::NotFound(format!("session {id}")))?;
    s["tasks"] = crate::tasks::list(db, &crate::tasks::ListArgs { session_id: Some(id), ..Default::default() })?;
    let part: Option<i64> = db.conn().query_row("SELECT id FROM contest_participation WHERE session_id=?1 ORDER BY id DESC LIMIT 1", [id], |r| r.get(0)).optional()?;
    s["participation_id"] = json!(part);
    Ok(s)
}

pub fn list(db: &Db, from: Option<&str>, to: Option<&str>, status: Option<&str>) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM training_sessions WHERE (?1 IS NULL OR COALESCE(planned_start, created_at)>=?1) AND (?2 IS NULL OR COALESCE(planned_start, created_at)<?2) AND (?3 IS NULL OR status=?3)
         ORDER BY COALESCE(planned_start, created_at) LIMIT 300"
    ))?;
    let v: Vec<Value> = st.query_map(params![from, to, status], row)?.filter_map(|r| r.ok()).collect();
    Ok(json!(v))
}

pub fn start(db: &Db, id: i64) -> Result<Value> {
    let s = get(db, id)?;
    if s["status"] == "completed" {
        return invalid("session already completed");
    }
    db.conn().execute("UPDATE training_sessions SET status='active', started_at=COALESCE(started_at,?2) WHERE id=?1", params![id, now_iso()])?;
    let t = s["session_type"].as_str().unwrap_or("");
    if (t == "virtual" || t == "tst_sim") && s["participation_id"].is_null() {
        let blocks = s["plan"]["blocks"].as_array().cloned().unwrap_or_default();
        let dur = blocks.iter().find(|b| b["kind"] == "contest").and_then(|b| b["minutes"].as_i64()).unwrap_or(120);
        let problems: Vec<crate::contests::ProblemSpec> = blocks
            .iter()
            .filter(|b| b["kind"] == "problem")
            .map(|b| crate::contests::ProblemSpec {
                label: b["label"].as_str().unwrap_or("?").to_string(), name: b["title"].as_str().map(String::from), problem_id: b["problem_id"].as_i64(),
                max_score: b["max_score"].as_f64().filter(|x| *x > 0.0), est_difficulty: b["rating"].as_f64(),
            })
            .collect();
        crate::contests::start(db, &crate::contests::StartArgs {
            title: s["title"].as_str().unwrap_or("Contest").to_string(), kind: if t == "tst_sim" { "tst_sim".into() } else { "virtual".into() },
            duration_min: dur, contest_id: None, session_id: Some(id), problems, started_at: None,
        })?;
    }
    get(db, id)
}

/// Mark complete and evaluate the completion criteria against recorded data.
pub fn complete(db: &Db, id: i64) -> Result<Value> {
    let s = get(db, id)?;
    let tasks = s["tasks"].as_array().cloned().unwrap_or_default();
    let done = tasks.iter().filter(|t| t["status"] == "completed").count();
    let solved = tasks.iter().filter(|t| t["status"] == "completed" && t["assistance"].as_str().map(|a| a != "not_solved").unwrap_or(false)).count();
    let independent = tasks.iter().filter(|t| t["assistance"] == "independent").count();
    let open = tasks.iter().filter(|t| ["not_started", "in_progress"].contains(&t["status"].as_str().unwrap_or(""))).count();
    let focus_secs: i64 = db.conn().query_row(
        "SELECT COALESCE(SUM((julianday(COALESCE(i.end_at, ?2)) - julianday(i.start_at)) * 86400),0) FROM focus_intervals i JOIN focus_sessions f ON f.id=i.focus_id WHERE f.session_id=?1 AND i.kind='work'",
        params![id, now_iso()],
        |r| r.get::<_, f64>(0).map(|x| x as i64),
    )?;
    let participation = s["participation_id"].as_i64();
    if let Some(pid) = participation {
        crate::contests::finish(db, pid, None, None, None)?;
    }
    db.conn().execute("UPDATE training_sessions SET status='completed', ended_at=?2 WHERE id=?1", params![id, now_iso()])?;
    let mut s = get(db, id)?;
    s["evaluation"] = json!({"tasks_completed": done, "tasks_total": tasks.len(), "tasks_open": open, "solved": solved, "independent": independent,
        "focused_minutes": focus_secs / 60,
        "note": if open > 0 { "Some tasks are still open: complete them with their outcome or mark them skipped so the record stays accurate." } else { "" }});
    Ok(s)
}

pub fn cancel(db: &Db, id: i64) -> Result<Value> {
    db.conn().execute("UPDATE training_sessions SET status='cancelled' WHERE id=?1", [id])?;
    db.conn().execute("UPDATE tasks SET status='skipped', updated_at=?2 WHERE session_id=?1 AND status IN ('not_started','rescheduled')", params![id, now_iso()])?;
    get(db, id)
}

pub fn delete(db: &Db, id: i64) -> Result<()> {
    let c = db.conn();
    c.execute("DELETE FROM tasks WHERE session_id=?1 AND status IN ('not_started','rescheduled')", [id])?;
    c.execute("DELETE FROM training_sessions WHERE id=?1 AND status IN ('planned','cancelled','missed')", [id])?;
    Ok(())
}

// ---------------- planning ----------------

fn tst_weeks_left(db: &Db) -> Option<i64> {
    let p = crate::settings::get(db, "profile").ok()?;
    let target = p["main_target_date"].as_str().and_then(parse_date).or_else(|| {
        p["main_target_month"].as_str().and_then(|m| parse_date(&format!("{m}-01")))
    })?;
    let today = local_date(now(), crate::settings::tz_offset(db));
    Some((target - today).num_days() / 7)
}

pub fn planned_minutes_on(db: &Db, d: NaiveDate) -> Result<i64> {
    let off = crate::settings::tz_offset(db);
    let from = local_to_utc(d, 0, off);
    let to = from + Duration::days(1);
    Ok(db.conn().query_row(
        "SELECT COALESCE(SUM(planned_minutes),0) FROM training_sessions WHERE planned_start>=?1 AND planned_start<?2 AND status IN ('planned','active','completed')",
        params![iso(from), iso(to)],
        |r| r.get(0),
    )?)
}

/// Generate sessions for days in [start, start+days) that have no sessions yet.
pub fn plan_week(db: &Db, start: Option<&str>, days: i64) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let today = local_date(now(), off);
    let start = start.and_then(parse_date).unwrap_or(today).max(today);
    let weeks_left = tst_weeks_left(db);
    let sims_wanted = match weeks_left {
        Some(w) if w <= 6 => 2,
        Some(w) if w <= 14 => 1,
        _ => 1,
    };
    let upcoming = crate::contests::upcoming(db, 30)?;
    let mut created = vec![];
    let mut skipped = vec![];
    let mut sims = 0;
    let mut revision_done = false;
    let mut topic_rotation: Vec<String> = vec![];
    {
        let (weak, _) = analytics::weaknesses(db, now(), false)?;
        for w in weak {
            if let Some(t) = w.topic {
                if !topic_rotation.contains(&t) && (taxonomy::TOPICS.iter().any(|x| x.0 == t) || taxonomy::GROUPS.iter().any(|g| g.0 == t)) {
                    topic_rotation.push(t);
                }
            }
        }
        for g in ["dp", "trees", "graphs", "segment_trees", "combinatorics", "strings"] {
            if !topic_rotation.iter().any(|t| t == g) {
                topic_rotation.push(g.to_string());
            }
        }
    }
    let mut rot = 0usize;
    // Find the day with the longest slot for the TST simulation.
    let mut avails = vec![];
    for i in 0..days {
        let d = start + Duration::days(i);
        avails.push((d, crate::timetable::availability(db, d)?));
    }
    let mut sim_days: Vec<NaiveDate> = {
        let mut v: Vec<(NaiveDate, i32)> = avails.iter().filter(|(_, a)| !a.rest_day).map(|(d, a)| (*d, a.slots.iter().map(|s| s.end - s.start).max().unwrap_or(if a.has_timetable { 0 } else { a.training_minutes }))).filter(|x| x.1 >= 240).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.into_iter().take(sims_wanted).map(|x| x.0).collect()
    };
    sim_days.sort();
    for (d, a) in avails {
        let existing = planned_minutes_on(db, d)?;
        if existing > 0 {
            skipped.push(json!({"date": date_str(d), "reason": "already has sessions"}));
            continue;
        }
        if a.rest_day || a.training_minutes < 45 {
            skipped.push(json!({"date": date_str(d), "reason": if a.rest_day { "rest day" } else { "not enough free time" }}));
            continue;
        }
        let mut budget = a.training_minutes as i64;
        let mut slots: Vec<(i32, i32)> = if a.has_timetable {
            let mut s: Vec<_> = a.slots.iter().map(|s| (s.start, s.end, s.preferred)).collect();
            s.sort_by_key(|x| (!x.2, x.0));
            s.into_iter().map(|x| (x.0, x.1)).collect()
        } else {
            vec![(17 * 60, 17 * 60 + a.training_minutes)]
        };
        // Only future slots for today.
        if d == today {
            let nowm = (crate::time::to_local(now(), off).time().signed_duration_since(chrono::NaiveTime::MIN).num_minutes() + 15) as i32;
            slots = slots.into_iter().filter_map(|(s, e)| if e - s.max(nowm) >= 45 { Some((s.max(nowm), e)) } else { None }).collect();
        }
        let contest_today = upcoming.as_array().cloned().unwrap_or_default().into_iter().find(|c| {
            c["relevance"].as_f64().unwrap_or(0.0) >= 0.75 && c["platform"] == "codeforces"
                && c["start_time"].as_str().and_then(parse).map(|t| local_date(t, off) == d + Duration::days(1) || local_date(t, off) == d).unwrap_or(false)
        });
        let mut day_types: Vec<(String, Option<String>, i64)> = vec![];
        if sim_days.contains(&d) && sims < sims_wanted {
            day_types.push(("tst_sim".into(), None, 300));
            sims += 1;
        } else if contest_today.is_some() {
            day_types.push(("cf_prep".into(), None, 100));
        }
        if !revision_done && crate::srs::due(db, 50)?["due"].as_array().map(|a| a.len()).unwrap_or(0) >= 5 {
            day_types.push(("revision".into(), None, 40));
            revision_done = true;
        }
        while day_types.iter().map(|x| x.2).sum::<i64>() + 90 <= budget && day_types.len() < 3 {
            if rot % 3 == 2 {
                day_types.push(("mixed".into(), None, 120));
            } else {
                let t = topic_rotation.get(rot / 3 % topic_rotation.len().max(1)).cloned();
                day_types.push(("topic".into(), t, 120));
            }
            rot += 1;
        }
        for (ty, topic, want) in day_types {
            let minutes = want.min(budget);
            if minutes < 40 {
                break;
            }
            let slot = slots.iter_mut().find(|(s, e)| (*e - *s) as i64 >= minutes.min(90));
            let Some(slot) = slot else { break };
            let len = minutes.min((slot.1 - slot.0) as i64);
            let start_utc = local_to_utc(d, slot.0, off);
            let spec = Spec { session_type: ty.clone(), topic: topic.clone(), minutes: Some(len), planned_start: Some(iso(start_utc)), ..Default::default() };
            match generate(db, &spec) {
                Ok(s) => {
                    slot.0 += len as i32 + 15;
                    budget -= len;
                    created.push(json!({"id": s["id"], "date": date_str(d), "type": ty, "title": s["title"], "minutes": s["planned_minutes"]}));
                }
                Err(e) => skipped.push(json!({"date": date_str(d), "type": ty, "reason": e.to_string()})),
            }
        }
    }
    Ok(json!({"created": created, "skipped": skipped, "tst_weeks_left": weeks_left, "tst_simulations_per_week": sims_wanted}))
}

/// Mark overdue planned sessions as missed. Returns their ids.
pub fn mark_missed(db: &Db) -> Result<Vec<i64>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT id, planned_start, planned_minutes FROM training_sessions WHERE status='planned' AND planned_start IS NOT NULL")?;
    let rows: Vec<(i64, String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|r| r.ok()).collect();
    drop(st);
    let mut out = vec![];
    for (id, ps, m) in rows {
        if let Some(t) = parse(&ps) {
            if t + Duration::minutes(m) + Duration::minutes(30) < now() {
                c.execute("UPDATE training_sessions SET status='missed' WHERE id=?1", [id])?;
                out.push(id);
            }
        }
    }
    Ok(out)
}

fn type_priority(t: &str) -> i32 {
    match t {
        "tst_sim" => 5,
        "topic" => 4,
        "virtual" => 3,
        "upsolve" => 3,
        "cf_prep" => 1,
        "mixed" => 2,
        "revision" => 2,
        _ => 1,
    }
}

/// Suggestions for missed sessions. Does not move anything by itself.
pub fn missed_suggestions(db: &Db) -> Result<Value> {
    mark_missed(db)?;
    let off = crate::settings::tz_offset(db);
    let today = local_date(now(), off);
    let missed = list(db, Some(&iso(now() - Duration::days(10))), None, Some("missed"))?;
    let mut capacity: Vec<(NaiveDate, i64)> = vec![];
    for i in 1..=6 {
        let d = today + Duration::days(i);
        let a = crate::timetable::availability(db, d)?;
        let left = a.training_minutes as i64 - planned_minutes_on(db, d)?;
        capacity.push((d, left));
    }
    let mut out = vec![];
    let mut items: Vec<Value> = missed.as_array().cloned().unwrap_or_default();
    items.sort_by_key(|s| -type_priority(s["session_type"].as_str().unwrap_or("")));
    for s in items {
        let t = s["session_type"].as_str().unwrap_or("");
        let m = s["planned_minutes"].as_i64().unwrap_or(90);
        let open_tasks = s["tasks"].as_array().map(|a| a.iter().filter(|t| t["status"] != "completed").count()).unwrap_or(0);
        if t == "cf_prep" {
            out.push(json!({"session_id": s["id"], "title": s["title"], "action": "drop", "reason": "Contest-preparation sessions lose their purpose once the contest date has passed."}));
            continue;
        }
        if type_priority(t) >= 3 {
            // Pick the day with the most spare capacity, not simply tomorrow.
            capacity.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            if let Some(slot) = capacity.iter_mut().find(|c| c.1 >= m.min(120)) {
                let reason = format!("High-value {} session; {} has {} spare minutes, so this does not overload any day.", t.replace('_', " "), date_str(slot.0), slot.1);
                out.push(json!({"session_id": s["id"], "title": s["title"], "action": "reschedule", "target_date": date_str(slot.0), "reason": reason}));
                slot.1 -= m;
                continue;
            }
        }
        out.push(json!({"session_id": s["id"], "title": s["title"], "action": "return_to_pool",
            "reason": format!("Lower priority or no spare capacity this week: its {open_tasks} open problem(s) go back to the recommendation pool instead of piling onto tomorrow.")}));
    }
    Ok(json!({"suggestions": out}))
}

pub fn apply_suggestion(db: &Db, session_id: i64, action: &str, target_date: Option<&str>) -> Result<Value> {
    let s = get(db, session_id)?;
    match action {
        "reschedule" => {
            let d = target_date.and_then(parse_date).ok_or_else(|| CoachError::Invalid("target_date required".into()))?;
            let a = crate::timetable::availability(db, d)?;
            let off = crate::settings::tz_offset(db);
            let start_min = a.slots.iter().map(|s| s.start).next().unwrap_or(17 * 60);
            let start = iso(local_to_utc(d, start_min, off));
            let c = db.conn();
            c.execute(
                "INSERT INTO training_sessions(session_type,title,objective,topic,planned_start,planned_minutes,status,plan,completion_criteria,created_at,replanned_from)
                 SELECT session_type,title,objective,topic,?2,planned_minutes,'planned',plan,completion_criteria,?3,id FROM training_sessions WHERE id=?1",
                params![session_id, start, now_iso()],
            )?;
            let nid = c.last_insert_rowid();
            c.execute(
                "UPDATE tasks SET session_id=?2, status='rescheduled', planned_start=?3, reschedule_count=reschedule_count+1, updated_at=?4 WHERE session_id=?1 AND status NOT IN ('completed','skipped')",
                params![session_id, nid, start, now_iso()],
            )?;
            c.execute("UPDATE training_sessions SET status='replanned' WHERE id=?1", [session_id])?;
            drop(c);
            get(db, nid)
        }
        "return_to_pool" | "drop" => {
            let c = db.conn();
            c.execute(
                "UPDATE tasks SET status=CASE WHEN ?2='drop' THEN 'skipped' ELSE 'not_started' END, session_id=NULL, planned_start=NULL, updated_at=?3 WHERE session_id=?1 AND status NOT IN ('completed','skipped')",
                params![session_id, action, now_iso()],
            )?;
            c.execute("UPDATE training_sessions SET status='cancelled' WHERE id=?1", [session_id])?;
            let _ = s;
            drop(c);
            get(db, session_id)
        }
        _ => invalid("unknown action"),
    }
}

pub fn overload(db: &Db, d: NaiveDate) -> Result<Value> {
    let a = crate::timetable::availability(db, d)?;
    let planned = planned_minutes_on(db, d)?;
    let task_minutes: i64 = {
        let off = crate::settings::tz_offset(db);
        let end = iso(local_to_utc(d, 1440, off));
        let start = iso(local_to_utc(d, 0, off));
        db.conn().query_row(
            "SELECT COALESCE(SUM(COALESCE(est_minutes,30)),0) FROM tasks WHERE session_id IS NULL AND status IN ('not_started','in_progress','rescheduled') AND deadline>=?1 AND deadline<?2",
            params![start, end],
            |r| r.get(0),
        )?
    };
    let total = planned + task_minutes;
    Ok(json!({"date": date_str(d), "available": a.training_minutes, "planned_sessions": planned, "loose_tasks": task_minutes, "total": total,
              "overloaded": total > a.training_minutes as i64 + 15, "excess": (total - a.training_minutes as i64).max(0)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{upsert, ProblemRecord};
    fn seed(db: &Db) {
        crate::taxonomy::seed(db).unwrap();
        let mut v = vec![];
        for i in 0..40 {
            let r = 1300.0 + (i as f64) * 30.0;
            v.push(ProblemRecord { platform: "codeforces".into(), external_id: format!("{}A{i}", 100 + i), name: format!("Tree {i}"), url: "u".into(), difficulty: Some(r),
                tags: vec!["trees".into(), "dp".into()], contest_id: Some(format!("{}", 100 + i)), ..Default::default() });
            v.push(ProblemRecord { platform: "oj.uz".into(), external_id: format!("IOI{i}_x"), name: format!("Olymp {i}"), url: "u".into(), calib_hint: Some(format!("IOI{i}")), contest_id: Some(format!("IOI{i}")), ..Default::default() });
        }
        upsert(db, &v, "sync").unwrap();
    }
    #[test]
    fn topic_session_has_structure_and_tasks() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        let s = generate(&db, &Spec { session_type: "topic".into(), topic: Some("trees".into()), ..Default::default() }).unwrap();
        let blocks = s["plan"]["blocks"].as_array().unwrap();
        assert!(blocks.iter().any(|b| b["kind"] == "warmup"));
        let probs: Vec<f64> = blocks.iter().filter(|b| b["kind"] == "problem").filter_map(|b| b["rating"].as_f64()).collect();
        assert!(probs.len() >= 2);
        assert!(probs.windows(2).all(|w| w[0] <= w[1] + 60.0), "difficulty should progress: {probs:?}");
        assert!(!s["completion_criteria"].as_array().unwrap().is_empty());
        assert_eq!(s["tasks"].as_array().unwrap().len(), probs.len());
        assert!(blocks.iter().filter(|b| b["kind"] == "problem").all(|b| b["reason"].as_str().map(|r| r.len() > 20).unwrap_or(false)));
    }
    #[test]
    fn tst_sim_creates_timed_participation() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        let s = generate(&db, &Spec { session_type: "tst_sim".into(), minutes: Some(240), ..Default::default() }).unwrap();
        let id = s["id"].as_i64().unwrap();
        let st = start(&db, id).unwrap();
        let pid = st["participation_id"].as_i64().unwrap();
        let p = crate::contests::get(&db, pid).unwrap();
        assert_eq!(p["duration_min"], 240);
        assert_eq!(p["kind"], "tst_sim");
        assert!(p["problems"].as_array().unwrap().iter().all(|x| x["max_score"] == 100.0));
    }
    #[test]
    fn missed_sessions_are_not_dumped_on_tomorrow() {
        let db = Db::open_in_memory().unwrap();
        seed(&db);
        let past = iso(now() - Duration::days(1));
        let s1 = generate(&db, &Spec { session_type: "topic".into(), topic: Some("trees".into()), planned_start: Some(past.clone()), ..Default::default() }).unwrap();
        let s2 = generate(&db, &Spec { session_type: "cf_prep".into(), planned_start: Some(past), ..Default::default() }).unwrap();
        let sug = missed_suggestions(&db).unwrap();
        let list = sug["suggestions"].as_array().unwrap();
        let a1 = list.iter().find(|x| x["session_id"] == s1["id"]).unwrap();
        let a2 = list.iter().find(|x| x["session_id"] == s2["id"]).unwrap();
        assert_eq!(a1["action"], "reschedule");
        assert_eq!(a2["action"], "drop");
        // nothing moved until applied
        assert_eq!(get(&db, s1["id"].as_i64().unwrap()).unwrap()["status"], "missed");
        let n = apply_suggestion(&db, s1["id"].as_i64().unwrap(), "reschedule", a1["target_date"].as_str()).unwrap();
        assert_eq!(n["replanned_from"], s1["id"]);
        assert!(n["tasks"].as_array().unwrap().iter().all(|t| t["status"] == "rescheduled"));
    }
}
