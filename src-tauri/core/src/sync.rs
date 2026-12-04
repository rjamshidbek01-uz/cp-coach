//! Background synchronisation manager.

use crate::db::Db;
use crate::error::{CoachError, Result};
use crate::sources::{self, SubmissionRecord, SyncCtx};
use crate::time::{now, now_iso, parse};
use crate::Core;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Default)]
pub struct SyncResult {
    pub source: String,
    pub ok: bool,
    pub status: String,
    pub new_problems: u32,
    pub updated_problems: u32,
    pub duplicates: u32,
    pub new_contests: u32,
    pub submissions: u32,
    pub failed_requests: u32,
    pub error: Option<String>,
    pub notes: Vec<String>,
    pub duration_ms: u128,
}

pub fn ensure_state_rows(db: &Db) -> Result<()> {
    let c = db.conn();
    for s in sources::registry() {
        c.execute(
            "INSERT OR IGNORE INTO sync_state(source,enabled,interval_hours,status) VALUES(?1,?2,?3,?4)",
            params![s.id, s.syncable && s.requires.is_none(), s.default_interval_hours.max(1), if s.syncable { "never" } else { "manual_only" }],
        )?;
    }
    Ok(())
}

pub fn status(db: &Db) -> Result<Value> {
    ensure_state_rows(db)?;
    let c = db.conn();
    let mut out = vec![];
    for s in sources::registry() {
        let st = c
            .query_row(
                "SELECT enabled,interval_hours,status,last_attempt_at,last_success_at,last_error,consecutive_failures FROM sync_state WHERE source=?1",
                [s.id],
                |r| {
                    Ok(json!({"enabled": r.get::<_, i64>(0)? != 0, "interval_hours": r.get::<_, i64>(1)?, "status": r.get::<_, String>(2)?,
                        "last_attempt_at": r.get::<_, Option<String>>(3)?, "last_success_at": r.get::<_, Option<String>>(4)?,
                        "last_error": r.get::<_, Option<String>>(5)?, "consecutive_failures": r.get::<_, i64>(6)?}))
                },
            )
            .optional()?
            .unwrap_or(json!({}));
        let last_run = c
            .query_row(
                "SELECT started_at,finished_at,ok,new_problems,updated_problems,duplicates,new_contests,submissions,failed_requests,error FROM sync_runs WHERE source=?1 ORDER BY id DESC LIMIT 1",
                [s.id],
                |r| {
                    Ok(json!({"started_at": r.get::<_, String>(0)?, "finished_at": r.get::<_, Option<String>>(1)?, "ok": r.get::<_, i64>(2)? != 0,
                        "new_problems": r.get::<_, i64>(3)?, "updated_problems": r.get::<_, i64>(4)?, "duplicates": r.get::<_, i64>(5)?,
                        "new_contests": r.get::<_, i64>(6)?, "submissions": r.get::<_, i64>(7)?, "failed_requests": r.get::<_, i64>(8)?,
                        "error": r.get::<_, Option<String>>(9)?}))
                },
            )
            .optional()?;
        let problems: i64 = c.query_row("SELECT COUNT(*) FROM problems WHERE platform=?1", [s.id], |r| r.get(0))?;
        let contests: i64 = c.query_row("SELECT COUNT(*) FROM contests WHERE platform=?1 OR platform LIKE ?2", params![s.id, format!("{}:%", s.id)], |r| r.get(0))?;
        let configured = match s.id {
            "clist" => crate::secrets::clist_credentials().is_some(),
            _ => true,
        };
        out.push(json!({"info": s, "state": st, "last_run": last_run, "problem_count": problems, "contest_count": contests, "configured": configured}));
    }
    Ok(json!(out))
}

pub fn configure(db: &Db, source: &str, enabled: Option<bool>, interval_hours: Option<i64>) -> Result<Value> {
    ensure_state_rows(db)?;
    let info = sources::info(source).ok_or_else(|| CoachError::NotFound(format!("source {source}")))?;
    if enabled == Some(true) && !info.syncable {
        return crate::error::invalid(format!("{} supports manual import only", info.name));
    }
    let c = db.conn();
    if let Some(e) = enabled {
        c.execute("UPDATE sync_state SET enabled=?2 WHERE source=?1", params![source, e as i64])?;
    }
    if let Some(h) = interval_hours {
        c.execute("UPDATE sync_state SET interval_hours=?2 WHERE source=?1", params![source, h.clamp(1, 24 * 30)])?;
    }
    drop(c);
    status(db)
}

/// Sources that are enabled and due, with exponential backoff after failures.
pub fn due_sources(db: &Db) -> Result<Vec<String>> {
    ensure_state_rows(db)?;
    let c = db.conn();
    let mut st = c.prepare("SELECT source,interval_hours,last_attempt_at,consecutive_failures,status FROM sync_state WHERE enabled=1")?;
    let rows: Vec<(String, i64, Option<String>, i64, String)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.filter_map(|r| r.ok()).collect();
    let mut out = vec![];
    for (src, interval, last, fails, status) in rows {
        if !sources::info(&src).map(|i| i.syncable).unwrap_or(false) || status == "running" {
            continue;
        }
        let wait_h = if fails > 0 { (interval as f64 * 0.25 * 2f64.powi(fails.min(5) as i32)).min(interval as f64 * 4.0) } else { interval as f64 };
        let due = match last.as_deref().and_then(parse) {
            None => true,
            Some(t) => (now() - t).num_minutes() as f64 >= wait_h * 60.0,
        };
        if due {
            out.push(src);
        }
    }
    Ok(out)
}

pub async fn sync_source(core: &Core, source: &str) -> SyncResult {
    let started = std::time::Instant::now();
    let mut res = SyncResult { source: source.to_string(), ..Default::default() };
    let Some(info) = sources::info(source) else {
        res.error = Some("unknown source".into());
        res.status = "error".into();
        return res;
    };
    if !info.syncable {
        res.error = Some(format!("{} supports manual import only", info.name));
        res.status = "manual_only".into();
        return res;
    }
    let lock = core.source_lock(source);
    let Ok(_guard) = lock.try_lock() else {
        res.error = Some("a synchronisation for this source is already running".into());
        res.status = "running".into();
        return res;
    };
    let _ = ensure_state_rows(&core.db);
    let run_id = {
        let c = core.db.conn();
        let _ = c.execute("UPDATE sync_state SET status='running', last_attempt_at=?2 WHERE source=?1", params![source, now_iso()]);
        let _ = c.execute("INSERT INTO sync_runs(source,started_at) VALUES(?1,?2)", params![source, now_iso()]);
        c.last_insert_rowid()
    };
    let cursor: Option<Value> = core
        .db
        .conn()
        .query_row("SELECT cursor FROM sync_state WHERE source=?1", [source], |r| r.get::<_, Option<String>>(0))
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok());
    let profile = crate::settings::get(&core.db, "profile").unwrap_or(json!({}));
    let ctx = SyncCtx { http: &core.http, cursor, profile };
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(20 * 60), sources::run_adapter(source, &ctx)).await;
    let outcome = match outcome {
        Ok(r) => r,
        Err(_) => Err(CoachError::Http("synchronisation timed out".into())),
    };
    match outcome {
        Ok(out) => {
            res.failed_requests = out.failed_requests;
            res.notes = out.notes.clone();
            let applied = apply_output(&core.db, source, &out);
            match applied {
                Ok((st, nc, ns)) => {
                    res.new_problems = st.new;
                    res.updated_problems = st.updated;
                    res.duplicates = st.duplicates;
                    res.new_contests = nc;
                    res.submissions = ns;
                    res.ok = true;
                    res.status = if out.failed_requests > 0 { "degraded".into() } else { "ok".into() };
                    let c = core.db.conn();
                    let _ = c.execute(
                        "UPDATE sync_state SET status=?2,last_success_at=?3,last_error=?4,cursor=COALESCE(?5,cursor),consecutive_failures=0 WHERE source=?1",
                        params![
                            source, res.status, now_iso(),
                            if out.failed_requests > 0 { Some(out.notes.join("; ")) } else { None },
                            out.cursor.as_ref().map(|c| c.to_string())
                        ],
                    );
                }
                Err(e) => {
                    res.error = Some(format!("failed to store results: {e}"));
                    res.status = "error".into();
                }
            }
        }
        Err(e) => {
            res.status = match &e {
                CoachError::NeedsConfig(_) => "needs_config",
                CoachError::SourceUnavailable { .. } => "unavailable",
                _ => "error",
            }
            .into();
            res.failed_requests += 1;
            res.error = Some(e.to_string());
        }
    }
    if !res.ok {
        let c = core.db.conn();
        let _ = c.execute(
            "UPDATE sync_state SET status=?2,last_error=?3,consecutive_failures=consecutive_failures+1 WHERE source=?1",
            params![source, res.status, res.error],
        );
    }
    res.duration_ms = started.elapsed().as_millis();
    let c = core.db.conn();
    let _ = c.execute(
        "UPDATE sync_runs SET finished_at=?2,ok=?3,new_problems=?4,updated_problems=?5,duplicates=?6,new_contests=?7,submissions=?8,failed_requests=?9,error=?10 WHERE id=?1",
        params![run_id, now_iso(), res.ok as i64, res.new_problems, res.updated_problems, res.duplicates, res.new_contests, res.submissions, res.failed_requests, res.error],
    );
    log::info!("sync {source}: ok={} new={} updated={} dup={} failed={}", res.ok, res.new_problems, res.updated_problems, res.duplicates, res.failed_requests);
    res
}

fn apply_output(db: &Db, source: &str, out: &sources::SyncOutput) -> Result<(crate::problems::UpsertStats, u32, u32)> {
    let st = crate::problems::upsert(db, &out.problems, "sync")?;
    let nc = crate::contests::upsert(db, &out.contests)?;
    let ns = apply_submissions(db, &out.submissions)?;
    if !out.ratings.is_empty() {
        let c = db.conn();
        for (platform, rating, at, name) in &out.ratings {
            c.execute(
                "INSERT OR IGNORE INTO rating_history(platform,at,rating,contest_name) VALUES(?1,?2,?3,?4)",
                params![platform, at, rating, name],
            )?;
        }
        drop(c);
        if source == "codeforces" {
            if let Some((_, r, _, _)) = out.ratings.iter().max_by(|a, b| a.2.cmp(&b.2)) {
                let profile = crate::settings::get(db, "profile")?;
                if profile["auto_update_rating"].as_bool().unwrap_or(true) {
                    crate::settings::save(db, "profile", &json!({"current_cf_rating": r, "rating_synced_at": now_iso()}))?;
                }
            }
        }
    }
    Ok((st, nc, ns))
}

pub fn apply_submissions(db: &Db, subs: &[SubmissionRecord]) -> Result<u32> {
    let c = db.conn();
    let tx = c.unchecked_transaction()?;
    let mut inserted = 0u32;
    for s in subs {
        let pid: Option<i64> = tx
            .query_row("SELECT id FROM problems WHERE platform=?1 AND external_id=?2", params![s.platform, s.problem_key], |r| r.get(0))
            .optional()?;
        inserted += tx.execute(
            "INSERT OR IGNORE INTO submissions(platform,external_id,problem_id,problem_key,verdict,submitted_at,language) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![s.platform, s.external_id, pid, s.problem_key, s.verdict, s.submitted_at, s.language],
        )? as u32;
    }
    // Link submissions that arrived before their problem was in the catalogue.
    tx.execute(
        "UPDATE submissions SET problem_id=(SELECT id FROM problems p WHERE p.platform=submissions.platform AND p.external_id=submissions.problem_key) WHERE problem_id IS NULL",
        [],
    )?;
    let affected: HashSet<i64> = {
        let mut st = tx.prepare("SELECT DISTINCT problem_id FROM submissions WHERE problem_id IS NOT NULL")?;
        let rows = st.query_map([], |r| r.get::<_, i64>(0))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    for pid in affected {
        let (n, first_ac, last, platform): (i64, Option<String>, Option<String>, String) = tx.query_row(
            "SELECT COUNT(*), MIN(CASE WHEN verdict='AC' THEN submitted_at END), MAX(submitted_at), MAX(platform) FROM submissions WHERE problem_id=?1",
            [pid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        tx.execute("INSERT OR IGNORE INTO problem_progress(problem_id,updated_at) VALUES(?1,?2)", params![pid, now_iso()])?;
        tx.execute(
            "UPDATE problem_progress SET attempts=MAX(attempts,?2), last_attempt_at=CASE WHEN last_attempt_at IS NULL OR last_attempt_at<?3 THEN ?3 ELSE last_attempt_at END,
              status=CASE WHEN ?4 IS NOT NULL THEN 'solved' WHEN status='unseen' THEN 'attempted' ELSE status END,
              solved_at=CASE WHEN ?4 IS NOT NULL AND (solved_at IS NULL OR solved_at>?4) THEN ?4 ELSE solved_at END,
              judge_verified=CASE WHEN ?4 IS NOT NULL THEN 1 ELSE judge_verified END,
              verification_source=CASE WHEN ?4 IS NOT NULL THEN ?5 ELSE verification_source END,
              updated_at=?6 WHERE problem_id=?1",
            params![pid, n, last, first_ac, format!("judge:{platform}"), now_iso()],
        )?;
    }
    tx.commit()?;
    Ok(inserted)
}

pub fn recent_runs(db: &Db, limit: i64) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(
        "SELECT id,source,started_at,finished_at,ok,new_problems,updated_problems,duplicates,new_contests,submissions,failed_requests,error FROM sync_runs ORDER BY id DESC LIMIT ?1",
    )?;
    let rows: Vec<Value> = st
        .query_map([limit], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "source": r.get::<_, String>(1)?, "started_at": r.get::<_, String>(2)?, "finished_at": r.get::<_, Option<String>>(3)?,
              "ok": r.get::<_, i64>(4)? != 0, "new_problems": r.get::<_, i64>(5)?, "updated_problems": r.get::<_, i64>(6)?, "duplicates": r.get::<_, i64>(7)?,
              "new_contests": r.get::<_, i64>(8)?, "submissions": r.get::<_, i64>(9)?, "failed_requests": r.get::<_, i64>(10)?, "error": r.get::<_, Option<String>>(11)?}))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(json!(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{upsert, ProblemRecord};
    #[test]
    fn judge_submissions_mark_verified_solves() {
        let db = Db::open_in_memory().unwrap();
        upsert(&db, &[ProblemRecord { platform: "codeforces".into(), external_id: "1A".into(), name: "Theatre Square".into(), url: "u".into(), ..Default::default() }], "sync").unwrap();
        let s = |id: &str, v: &str, t: &str| SubmissionRecord { platform: "codeforces".into(), external_id: id.into(), problem_key: "1A".into(), verdict: v.into(), submitted_at: t.into(), language: None };
        let n = apply_submissions(&db, &[s("1", "WA", "2026-01-01T00:00:00Z"), s("2", "AC", "2026-01-01T00:10:00Z")]).unwrap();
        assert_eq!(n, 2);
        assert_eq!(apply_submissions(&db, &[s("2", "AC", "2026-01-01T00:10:00Z")]).unwrap(), 0);
        let p = crate::problems::get(&db, 1).unwrap();
        assert_eq!(p["status"], "solved");
        assert_eq!(p["attempts"], 2);
        assert_eq!(p["judge_verified"], true);
        assert_eq!(p["verification_source"], "judge:codeforces");
        // assistance is unknown for judge-only solves (never assumed independent)
        assert!(p["assistance"].is_null());
    }
    #[test]
    fn due_respects_interval_and_backoff() {
        let db = Db::open_in_memory().unwrap();
        ensure_state_rows(&db).unwrap();
        assert!(due_sources(&db).unwrap().contains(&"codeforces".to_string()));
        db.conn().execute("UPDATE sync_state SET last_attempt_at=?1 WHERE source='codeforces'", [now_iso()]).unwrap();
        assert!(!due_sources(&db).unwrap().contains(&"codeforces".to_string()));
        assert!(!due_sources(&db).unwrap().contains(&"spoj".to_string()));
    }
}
