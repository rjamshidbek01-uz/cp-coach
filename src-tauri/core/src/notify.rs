//! Smart notifications: computed from the database on each background tick,
//! deduplicated by stable keys, rate-limited, quiet-hours aware and
//! suppressed during focus mode (except urgent contest reminders).

use crate::db::Db;
use crate::error::Result;
use crate::time::{date_str, fmt_hm, iso, local_date, parse, parse_hm, to_local};
use crate::Notifier;
use chrono::{DateTime, Duration, Timelike, Utc};
use rusqlite::params;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Candidate {
    pub key: String,
    pub title: String,
    pub body: String,
    /// Urgent notifications bypass focus-mode suppression (not quiet hours).
    pub urgent: bool,
}

fn already_sent(db: &Db, key: &str) -> bool {
    db.conn().query_row("SELECT 1 FROM notification_log WHERE key=?1", [key], |_| Ok(())).is_ok()
}

fn in_quiet(minute: i32, start: i32, end: i32) -> bool {
    if start == end {
        false
    } else if start < end {
        minute >= start && minute < end
    } else {
        minute >= start || minute < end
    }
}

fn local_minute(t: DateTime<Utc>, off: i32) -> i32 {
    let l = to_local(t, off);
    (l.hour() * 60 + l.minute()) as i32
}

fn fmt_local(t: DateTime<Utc>, off: i32) -> String {
    to_local(t, off).format("%a %d %b %H:%M").to_string()
}

fn human_dur(d: Duration) -> String {
    let m = d.num_minutes().max(0);
    if m >= 120 {
        format!("{} h", (m as f64 / 60.0).round())
    } else {
        format!("{m} min")
    }
}

/// Everything that would be worth notifying about at time `t`.
pub fn candidates(db: &Db, t: DateTime<Utc>) -> Result<Vec<Candidate>> {
    let cfg = crate::settings::get(db, "notifications")?;
    let off = crate::settings::tz_offset(db);
    let on = |k: &str| cfg[k].as_bool().unwrap_or(true);
    let mut out = vec![];
    let today = local_date(t, off);
    let lm = local_minute(t, off);

    if on("session_start") {
        let lead = cfg["session_lead_min"].as_i64().unwrap_or(5);
        let c = db.conn();
        let mut st = c.prepare("SELECT id,title,planned_start,planned_minutes FROM training_sessions WHERE status='planned' AND planned_start>=?1 AND planned_start<=?2")?;
        let rows: Vec<(i64, String, String, i64)> = st
            .query_map(params![iso(t - Duration::minutes(10)), iso(t + Duration::minutes(lead))], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .filter_map(|r| r.ok())
            .collect();
        for (id, title, ps, m) in rows {
            let when = parse(&ps).unwrap_or(t);
            out.push(Candidate {
                key: format!("session:{id}:{ps}"),
                title: if when > t { format!("Training starts in {}", human_dur(when - t)) } else { "Training session starting now".into() },
                body: format!("{title} ({m} min)."),
                urgent: false,
            });
        }
    }

    if on("contests") || on("registration_reminders") {
        let leads: Vec<i64> = cfg["contest_lead_hours"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_else(|| vec![24, 1]);
        let c = db.conn();
        let mut st = c.prepare(
            "SELECT id,name,start_time,registration_deadline,verified,COALESCE(relevance,0),platform FROM contests WHERE start_time>?1 AND start_time<?2 AND COALESCE(relevance,0)>=0.5",
        )?;
        let rows: Vec<(i64, String, String, Option<String>, bool, f64, String)> = st
            .query_map(params![iso(t), iso(t + Duration::days(3))], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)? != 0, r.get(5)?, r.get(6)?)))?
            .filter_map(|r| r.ok())
            .collect();
        for (id, name, s, reg, verified, _rel, platform) in rows {
            let Some(start) = parse(&s) else { continue };
            let until = start - t;
            let tag = if verified { "" } else { " (unverified date — check the official page)" };
            if on("contests") {
                // Fire the reminder for the smallest lead window we are inside.
                let mut ls = leads.clone();
                ls.sort();
                // A reminder held back (quiet hours, focus) stays valid until the next lead time.
                if let Some(i) = ls.iter().position(|h| until <= Duration::hours(*h)) {
                    let h = ls[i];
                    {
                        out.push(Candidate {
                            key: format!("contest:{id}:{h}"),
                            title: format!("{name} starts in {}", human_dur(until)),
                            body: format!("{} · {} (UTC+5){tag}", platform, fmt_local(start, off)),
                            urgent: h <= 1,
                        });
                    }
                }
            }
            if on("registration_reminders") {
                if let Some(rd) = reg.as_deref().and_then(parse) {
                    if rd > t && rd - t <= Duration::hours(24) {
                        out.push(Candidate {
                            key: format!("registration:{id}"),
                            title: format!("Registration closes in {}", human_dur(rd - t)),
                            body: format!("{name}: register before {}{tag}", fmt_local(rd, off)),
                            urgent: false,
                        });
                    }
                }
            }
        }
    }

    if on("unfinished_tasks") {
        let at = cfg["unfinished_reminder_hour"].as_str().and_then(parse_hm).unwrap_or(20 * 60);
        if lm >= at && lm < at + 180 {
            let start = crate::time::local_to_utc(today, 0, off);
            let end = start + Duration::days(1);
            let n: i64 = db.conn().query_row(
                "SELECT COUNT(*) FROM tasks WHERE status IN ('not_started','in_progress','rescheduled') AND ((deadline>=?1 AND deadline<?2) OR (planned_start>=?1 AND planned_start<?2))",
                params![iso(start), iso(end)],
                |r| r.get(0),
            )?;
            if n > 0 {
                out.push(Candidate {
                    key: format!("unfinished:{}", date_str(today)),
                    title: format!("{n} task(s) planned for today are still open"),
                    body: "Record the outcome of what you did, or mark tasks skipped so tomorrow's plan stays realistic.".into(),
                    urgent: false,
                });
            }
        }
    }

    if on("overload_warning") && lm < 12 * 60 {
        let o = crate::sessions::overload(db, today)?;
        if o["overloaded"].as_bool().unwrap_or(false) {
            out.push(Candidate {
                key: format!("overload:{}", date_str(today)),
                title: "Today is overloaded".into(),
                body: format!("{} min planned vs {} min available. Open the plan to trim or move something.", o["total"], o["available"]),
                urgent: false,
            });
        }
    }

    if on("missed_sessions") {
        let ids = crate::sessions::mark_missed(db)?;
        let pending: Vec<(i64, String)> = {
            let c = db.conn();
            let mut st = c.prepare("SELECT id,title FROM training_sessions WHERE status='missed' AND planned_start>=?1")?;
            let v = st.query_map([iso(t - Duration::days(2))], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
            v
        };
        let _ = ids;
        for (id, title) in pending {
            out.push(Candidate {
                key: format!("missed:{id}"),
                title: "A training session was missed".into(),
                body: format!("{title}. Open Training Plan for replanning suggestions (nothing is moved automatically)."),
                urgent: false,
            });
        }
    }

    if on("review_due") && lm >= 16 * 60 {
        let due = crate::srs::due(db, 100)?;
        let n = due["due"].as_array().map(|a| a.len()).unwrap_or(0);
        if n >= 3 {
            out.push(Candidate {
                key: format!("review:{}", date_str(today)),
                title: format!("{n} recall reviews are due"),
                body: "Observations, mistakes and techniques are waiting for active recall.".into(),
                urgent: false,
            });
        }
    }
    Ok(out)
}

/// Generate last week's report on Monday if it does not exist yet.
pub fn ensure_weekly_report(db: &Db, t: DateTime<Utc>) -> Result<Option<String>> {
    let off = crate::settings::tz_offset(db);
    let today = local_date(t, off);
    let this_week = crate::time::week_start(today);
    let prev = this_week - Duration::days(7);
    let exists = crate::analytics::get_report(db, &date_str(prev))?.is_some();
    let any_data: i64 = db.conn().query_row(
        "SELECT (SELECT COUNT(*) FROM attempt_log) + (SELECT COUNT(*) FROM focus_sessions) + (SELECT COUNT(*) FROM tasks)",
        [],
        |r| r.get(0),
    )?;
    if exists || any_data == 0 || local_minute(t, off) < 6 * 60 {
        return Ok(None);
    }
    crate::analytics::generate_weekly(db, Some(&date_str(prev)))?;
    Ok(Some(date_str(prev)))
}

/// Run one notification pass. Returns what was sent and what was held back.
pub fn tick(db: &Db, notifier: &dyn Notifier, t: DateTime<Utc>) -> Result<Value> {
    let cfg = crate::settings::get(db, "notifications")?;
    let off = crate::settings::tz_offset(db);
    let mut cands = candidates(db, t)?;
    if let Some(week) = ensure_weekly_report(db, t)? {
        if cfg["weekly_report"].as_bool().unwrap_or(true) {
            cands.push(Candidate { key: format!("weekly:{week}"), title: "Weekly report ready".into(), body: format!("Your training report for the week of {week} has been generated."), urgent: false });
        }
    }
    let mut sent = vec![];
    let mut held = vec![];
    if !cfg["enabled"].as_bool().unwrap_or(true) {
        return Ok(json!({"sent": sent, "held": cands.iter().map(|c| json!({"key": c.key, "reason": "notifications disabled"})).collect::<Vec<_>>()}));
    }
    let qs = cfg["quiet_start"].as_str().and_then(parse_hm).unwrap_or(22 * 60 + 30);
    let qe = cfg["quiet_end"].as_str().and_then(parse_hm).unwrap_or(7 * 60);
    let quiet = in_quiet(local_minute(t, off), qs, qe);
    let focus = crate::focus::suppressing_notifications(db);
    let max = cfg["max_per_hour"].as_i64().unwrap_or(4);
    let mut recent: i64 = db.conn().query_row(
        "SELECT COUNT(*) FROM notification_log WHERE delivered=1 AND sent_at>=?1",
        [iso(t - Duration::hours(1))],
        |r| r.get(0),
    )?;
    // Urgent first, then in candidate order.
    cands.sort_by_key(|c| !c.urgent);
    for c in cands {
        if already_sent(db, &c.key) {
            continue;
        }
        let reason = if quiet {
            Some(format!("quiet hours ({}–{})", fmt_hm(qs), fmt_hm(qe)))
        } else if focus && !c.urgent {
            Some("focus mode".to_string())
        } else if recent >= max {
            Some(format!("rate limit ({max}/hour)"))
        } else {
            None
        };
        if let Some(r) = reason {
            held.push(json!({"key": c.key, "title": c.title, "reason": r}));
            continue;
        }
        let ok = notifier.notify(&c.title, &c.body);
        db.conn().execute(
            "INSERT OR IGNORE INTO notification_log(key,sent_at,title,body,delivered) VALUES(?1,?2,?3,?4,?5)",
            params![c.key, iso(t), c.title, c.body, ok as i64],
        )?;
        if ok {
            recent += 1;
        }
        sent.push(json!({"key": c.key, "title": c.title, "body": c.body, "delivered": ok}));
    }
    Ok(json!({"sent": sent, "held": held}))
}

pub fn history(db: &Db, limit: i64) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare("SELECT key,sent_at,title,body,delivered FROM notification_log ORDER BY sent_at DESC LIMIT ?1")?;
    let v: Vec<Value> = st
        .query_map([limit], |r| Ok(json!({"key": r.get::<_, String>(0)?, "sent_at": r.get::<_, String>(1)?, "title": r.get::<_, String>(2)?, "body": r.get::<_, String>(3)?, "delivered": r.get::<_, i64>(4)? != 0})))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(json!(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    struct Rec(Mutex<Vec<String>>);
    impl Notifier for Rec {
        fn notify(&self, title: &str, _body: &str) -> bool {
            self.0.lock().unwrap().push(title.to_string());
            true
        }
    }
    fn at_local(h: u32, m: u32) -> DateTime<Utc> {
        let d = local_date(crate::time::now(), 300) + Duration::days(1);
        crate::time::local_to_utc(d, (h * 60 + m) as i32, 300)
    }
    #[test]
    fn dedupe_quiet_hours_focus_and_rate_limit() {
        let db = Db::open_in_memory().unwrap();
        let t = at_local(15, 0);
        let rec = Rec(Mutex::new(vec![]));
        crate::contests::upsert(&db, &[crate::sources::ContestRecord {
            platform: "codeforces".into(), external_id: "9999".into(), name: "Codeforces Round (Div. 2)".into(),
            start_time: Some(iso(t + Duration::minutes(50))), duration_sec: Some(7200), ..Default::default()
        }]).unwrap();
        let r = tick(&db, &rec, t).unwrap();
        assert_eq!(r["sent"].as_array().unwrap().len(), 1, "{r}");
        // same tick again: deduplicated
        let r = tick(&db, &rec, t + Duration::minutes(1)).unwrap();
        assert!(r["sent"].as_array().unwrap().is_empty());
        assert_eq!(rec.0.lock().unwrap().len(), 1);
        // quiet hours hold back the 24h reminder of another contest
        let night = at_local(23, 30);
        crate::contests::upsert(&db, &[crate::sources::ContestRecord {
            platform: "codeforces".into(), external_id: "10000".into(), name: "Codeforces Round (Div. 1 + Div. 2)".into(),
            start_time: Some(iso(night + Duration::hours(20))), ..Default::default()
        }]).unwrap();
        let r = tick(&db, &rec, night).unwrap();
        assert!(r["sent"].as_array().unwrap().is_empty());
        assert!(r["held"][0]["reason"].as_str().unwrap().starts_with("quiet"));
        // next morning it is delivered once
        let r = tick(&db, &rec, night + Duration::hours(8)).unwrap();
        assert_eq!(r["sent"].as_array().unwrap().len(), 1, "{r}");
        // focus mode holds non-urgent notifications
        crate::focus::start_at(&db, &Default::default(), night + Duration::hours(9)).unwrap();
        let s = crate::sessions::generate(&db, &crate::sessions::Spec { session_type: "revision".into(), planned_start: Some(iso(night + Duration::hours(9) + Duration::minutes(3))), ..Default::default() }).unwrap();
        let _ = s;
        let r = tick(&db, &rec, night + Duration::hours(9)).unwrap();
        assert!(r["held"].as_array().unwrap().iter().any(|h| h["reason"] == "focus mode"), "{r}");
    }
    #[test]
    fn quiet_window_wraps_midnight() {
        assert!(in_quiet(23 * 60, 22 * 60 + 30, 7 * 60));
        assert!(in_quiet(60, 22 * 60 + 30, 7 * 60));
        assert!(!in_quiet(12 * 60, 22 * 60 + 30, 7 * 60));
    }
}
