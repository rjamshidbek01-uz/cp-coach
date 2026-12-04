//! Dashboard and tray summaries. Every number comes from recorded data.

use crate::db::Db;
use crate::error::Result;
use crate::time::{date_str, iso, local_date, local_to_utc, now, parse, parse_date, week_start};
use chrono::Duration;
use rusqlite::params;
use serde_json::{json, Value};

/// Consecutive training days ending today (or yesterday if nothing yet today).
/// A day counts with >= 20 focused minutes or a recorded attempt; configured
/// rest days neither count nor break the streak.
pub fn streak(db: &Db) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let rest: Vec<i64> = crate::settings::get(db, "planning")?["rest_days"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    let today = local_date(now(), off);
    let focus: std::collections::HashMap<String, i64> = crate::focus::daily_focus_minutes(db, 120, off)?.into_iter().collect();
    let attempt_days: std::collections::HashSet<String> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT at FROM attempt_log WHERE at>=?1")?;
        let v: Vec<String> = st.query_map([iso(now() - Duration::days(121))], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
        v.into_iter().filter_map(|s| parse(&s)).map(|t| date_str(local_date(t, off))).collect()
    };
    let active = |d: chrono::NaiveDate| {
        let k = date_str(d);
        focus.get(&k).copied().unwrap_or(0) >= 20 || attempt_days.contains(&k)
    };
    let mut d = today;
    if !active(d) {
        d -= Duration::days(1);
    }
    let mut n = 0;
    for _ in 0..120 {
        if active(d) {
            n += 1;
        } else if !rest.contains(&(crate::time::dow(d) as i64)) {
            break;
        }
        d -= Duration::days(1);
    }
    Ok(json!({"days": n, "trained_today": active(today), "rule": "≥20 focused minutes or a recorded attempt; rest days are skipped"}))
}

pub fn week_progress(db: &Db) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let today = local_date(now(), off);
    let ws = week_start(today);
    let from = local_to_utc(ws, 0, off);
    let to = from + Duration::days(7);
    let focused = crate::focus::focused_seconds_between(db, from, to)? / 60;
    let rows = crate::analytics::attempts(db, from, to)?;
    let solved = rows.iter().filter(|a| a.outcome == "solved").count();
    let independent = rows.iter().filter(|a| a.outcome == "solved" && a.assistance == "independent").count();
    let attempted = rows.iter().map(|a| a.problem_id).collect::<std::collections::HashSet<_>>().len();
    let (planned, done): (i64, i64) = db.conn().query_row(
        "SELECT COUNT(*), SUM(CASE WHEN status='completed' THEN 1 ELSE 0 END) FROM training_sessions WHERE planned_start>=?1 AND planned_start<?2 AND status!='cancelled'",
        params![iso(from), iso(to)],
        |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))),
    )?;
    let mut available = 0;
    for i in 0..7 {
        available += crate::timetable::availability(db, ws + Duration::days(i))?.training_minutes as i64;
    }
    Ok(json!({"week_start": date_str(ws), "focused_minutes": focused, "available_minutes": available, "problems_attempted": attempted,
              "solved": solved, "solved_independently": independent, "sessions_planned": planned, "sessions_completed": done}))
}

pub fn tst_progress(db: &Db) -> Result<Value> {
    let p = crate::settings::get(db, "profile")?;
    let off = crate::settings::tz_offset(db);
    let today = local_date(now(), off);
    let exact = p["main_target_date"].as_str().and_then(parse_date);
    let month = p["main_target_month"].as_str().and_then(|m| parse_date(&format!("{m}-01")));
    let target = exact.or(month);
    let days = target.map(|t| (t - today).num_days());
    let sims: i64 = db.conn().query_row("SELECT COUNT(*) FROM contest_participation WHERE kind='tst_sim' AND status='finished'", [], |r| r.get(0))?;
    let olymp_solved: i64 = db.conn().query_row(
        "SELECT COUNT(*) FROM problem_progress g JOIN problems p ON p.id=g.problem_id WHERE g.status='solved' AND p.platform IN ('oj.uz','usaco')",
        [],
        |r| r.get(0),
    )?;
    Ok(json!({"label": p["main_target_label"], "target_date": target.map(date_str), "date_is_exact": exact.is_some(), "days_left": days,
              "weeks_left": days.map(|d| d / 7), "tst_simulations_done": sims, "olympiad_problems_solved": olymp_solved,
              "note": if exact.is_none() { "Exact TST date not set: counting to the start of the target month. Set it in Settings when announced." } else { "" }}))
}

pub fn today(db: &Db) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let d = local_date(now(), off);
    let from = local_to_utc(d, 0, off);
    let to = from + Duration::days(1);
    let sessions = crate::sessions::list(db, Some(&iso(from)), Some(&iso(to)), None)?;
    let tasks = {
        let c = db.conn();
        let mut st = c.prepare(
            "SELECT id,title,kind,status,priority,est_minutes,problem_id,session_id,deadline,planned_start FROM tasks
             WHERE status IN ('not_started','in_progress','rescheduled') AND ((planned_start>=?1 AND planned_start<?2) OR (deadline<?2)) ORDER BY priority DESC, COALESCE(planned_start,deadline) LIMIT 30",
        )?;
        let v: Vec<Value> = st
            .query_map(params![iso(from), iso(to)], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "kind": r.get::<_, String>(2)?, "status": r.get::<_, String>(3)?,
                    "priority": r.get::<_, i64>(4)?, "est_minutes": r.get::<_, Option<i64>>(5)?, "problem_id": r.get::<_, Option<i64>>(6)?,
                    "session_id": r.get::<_, Option<i64>>(7)?, "deadline": r.get::<_, Option<String>>(8)?, "planned_start": r.get::<_, Option<String>>(9)?}))
            })?
            .filter_map(|r| r.ok())
            .collect();
        v
    };
    let avail = crate::timetable::availability(db, d)?;
    Ok(json!({"date": date_str(d), "sessions": sessions, "tasks": tasks, "availability": avail, "overload": crate::sessions::overload(db, d)?}))
}

pub fn get(db: &Db) -> Result<Value> {
    let profile = crate::settings::get(db, "profile")?;
    let (weak, insufficient) = crate::analytics::weaknesses(db, now(), false)?;
    let next = crate::recommend::recommend(db, &crate::recommend::Request { count: 1, ..Default::default() })?;
    let rating_hist: Vec<Value> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT at, rating FROM rating_history WHERE platform='codeforces' ORDER BY at DESC LIMIT 12")?;
        let v = st.query_map([], |r| Ok(json!({"at": r.get::<_, String>(0)?, "rating": r.get::<_, i64>(1)?})))?.filter_map(|r| r.ok()).collect();
        v
    };
    let sync = crate::sync::status(db)?;
    let failing: Vec<Value> = sync.as_array().cloned().unwrap_or_default().into_iter()
        .filter(|s| s["state"]["enabled"].as_bool().unwrap_or(false) && ["error", "degraded"].contains(&s["state"]["status"].as_str().unwrap_or("")))
        .map(|s| json!({"id": s["info"]["id"], "name": s["info"]["name"], "status": s["state"]["status"], "error": s["state"]["last_error"]})).collect();
    let catalogue: i64 = db.conn().query_row("SELECT COUNT(*) FROM problems", [], |r| r.get(0))?;
    Ok(json!({
        "today": today(db)?,
        "week": week_progress(db)?,
        "contests": crate::contests::upcoming(db, 6)?,
        "rating": {"current": profile["current_cf_rating"], "target": profile["secondary_target_rating"], "history": rating_hist},
        "streak": streak(db)?,
        "top_weakness": weak.first(),
        "weakness_notes": insufficient,
        "next_problem": next.first(),
        "tst": tst_progress(db)?,
        "reviews_due": crate::srs::due(db, 100)?["due"].as_array().map(|a| a.len()).unwrap_or(0),
        "focus": crate::focus::status(db)?,
        "tqi": crate::analytics::tqi(db, now())?,
        "sync_problems": failing,
        "catalogue_size": catalogue,
        "missed": crate::sessions::list(db, Some(&iso(now() - Duration::days(7))), None, Some("missed"))?.as_array().map(|a| a.len()).unwrap_or(0),
    }))
}

/// Compact data for the tray window and tray tooltip.
pub fn tray(db: &Db) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let t = today(db)?;
    let next_session = t["sessions"].as_array().cloned().unwrap_or_default().into_iter().find(|s| s["status"] == "planned" || s["status"] == "active");
    let next_contest = crate::contests::upcoming(db, 1)?.as_array().and_then(|a| a.first().cloned());
    let focus = crate::focus::status(db)?;
    let open_tasks = t["tasks"].as_array().map(|a| a.len()).unwrap_or(0);
    let mut tooltip = format!("CP Coach — {open_tasks} open task(s) today");
    if let Some(c) = next_contest.as_ref().and_then(|c| c["start_time"].as_str().and_then(parse).map(|s| (c["name"].as_str().unwrap_or("contest").to_string(), s))) {
        tooltip.push_str(&format!("\nNext contest: {} {}", c.0, crate::time::to_local(c.1, off).format("%a %H:%M")));
    }
    Ok(json!({"next_session": next_session, "next_contest": next_contest, "open_tasks": open_tasks, "focus": focus,
              "streak": streak(db)?["days"], "reviews_due": crate::srs::due(db, 100)?["due"].as_array().map(|a| a.len()).unwrap_or(0), "tooltip": tooltip}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_database_dashboard_has_no_fabricated_values() {
        let db = Db::open_in_memory().unwrap();
        crate::taxonomy::seed(&db).unwrap();
        crate::sync::ensure_state_rows(&db).unwrap();
        let d = get(&db).unwrap();
        assert_eq!(d["streak"]["days"], 0);
        assert_eq!(d["week"]["solved"], 0);
        assert!(d["next_problem"].is_null());
        assert_eq!(d["catalogue_size"], 0);
        assert_eq!(d["rating"]["current"], 1446);
        assert!(d["tst"]["days_left"].as_i64().unwrap() > 0);
        let t = tray(&db).unwrap();
        assert!(t["tooltip"].as_str().unwrap().starts_with("CP Coach"));
    }
}
