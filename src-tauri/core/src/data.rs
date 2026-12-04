//! Export, import, backup and restore of all local data.

use crate::db::{schema_version, Db};
use crate::error::{invalid, CoachError, Result};
use crate::time::{now, now_iso};
use rusqlite::types::ValueRef;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Tables included in a full JSON export (http_cache is a disposable cache).
pub const TABLES: &[&str] = &[
    "settings", "problems", "problem_progress", "attempt_log", "submissions", "contests", "contest_participation", "contest_problems",
    "contest_events", "timetable_entries", "training_sessions", "tasks", "focus_sessions", "focus_intervals", "mistakes", "observations",
    "review_items", "recall_attempts", "topics", "topic_edges", "topic_self_assessment", "ai_threads", "ai_messages", "editorial_access",
    "weekly_reports", "weakness_history", "rating_history", "sync_state", "sync_runs", "notification_log",
];

fn cell(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(_) => Value::Null,
    }
}

pub fn dump_table(db: &Db, table: &str) -> Result<Vec<Value>> {
    if !TABLES.contains(&table) {
        return invalid("unknown table");
    }
    let c = db.conn();
    let mut st = c.prepare(&format!("SELECT * FROM {table}"))?;
    let cols: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let rows = st.query_map([], |r| {
        let mut m = Map::new();
        for (i, c) in cols.iter().enumerate() {
            m.insert(c.clone(), cell(r.get_ref(i)?));
        }
        Ok(Value::Object(m))
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

pub fn export_value(db: &Db) -> Result<Value> {
    let mut tables = Map::new();
    for t in TABLES {
        tables.insert(t.to_string(), json!(dump_table(db, t)?));
    }
    let v = schema_version(&db.conn());
    Ok(json!({"app": "cp-coach", "schema_version": v, "exported_at": now_iso(), "tables": tables}))
}

pub fn export_json(db: &Db, path: &Path) -> Result<Value> {
    let v = export_value(db)?;
    std::fs::write(path, serde_json::to_vec_pretty(&v)?)?;
    let counts: Map<String, Value> = v["tables"].as_object().unwrap().iter().map(|(k, x)| (k.clone(), json!(x.as_array().map(|a| a.len()).unwrap_or(0)))).collect();
    Ok(json!({"path": path.to_string_lossy(), "rows": counts}))
}

fn write_csv(path: &Path, rows: &[Value]) -> Result<usize> {
    let mut w = csv::Writer::from_path(path)?;
    let cols: Vec<String> = rows.first().and_then(|r| r.as_object()).map(|o| o.keys().cloned().collect()).unwrap_or_default();
    w.write_record(&cols)?;
    for r in rows {
        let rec: Vec<String> = cols
            .iter()
            .map(|c| match &r[c] {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                x => x.to_string(),
            })
            .collect();
        w.write_record(rec)?;
    }
    w.flush()?;
    Ok(rows.len())
}

fn query_rows(db: &Db, sql: &str) -> Result<Vec<Value>> {
    let c = db.conn();
    let mut st = c.prepare(sql)?;
    let cols: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let rows = st.query_map([], |r| {
        let mut m = Map::new();
        for (i, c) in cols.iter().enumerate() {
            m.insert(c.clone(), cell(r.get_ref(i)?));
        }
        Ok(Value::Object(m))
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Spreadsheet-friendly CSV files in `dir`.
pub fn export_csv(db: &Db, dir: &Path) -> Result<Value> {
    std::fs::create_dir_all(dir)?;
    let sets: &[(&str, &str)] = &[
        ("problems.csv", "SELECT p.platform,p.external_id,p.name,p.url,p.contest_name,p.difficulty_label,p.calibrated_rating,p.topics,
            COALESCE(g.status,'unseen') AS status,g.attempts,g.assistance,g.hints_used,g.editorial_viewed,g.confidence,g.solve_minutes,g.judge_verified,g.solved_at,g.notes
            FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id WHERE g.problem_id IS NOT NULL ORDER BY p.platform,p.external_id"),
        ("attempts.csv", "SELECT a.at,p.platform,p.external_id,p.name,a.outcome,a.assistance,a.minutes,a.hints_used,a.confidence,a.mistake_category,a.learned,a.source
            FROM attempt_log a JOIN problems p ON p.id=a.problem_id ORDER BY a.at"),
        ("tasks.csv", "SELECT id,title,kind,status,evidence,priority,deadline,planned_start,est_minutes,actual_minutes,assistance,confidence,learned,completed_at FROM tasks ORDER BY id"),
        ("sessions.csv", "SELECT id,session_type,title,topic,planned_start,planned_minutes,status,started_at,ended_at FROM training_sessions ORDER BY id"),
        ("focus.csv", "SELECT id,started_at,ended_at,label,interrupted_seconds FROM focus_sessions ORDER BY id"),
        ("mistakes.csv", "SELECT m.created_at,m.category,m.title,m.description,m.failed_approach,m.lesson,m.topic,p.name AS problem FROM mistakes m LEFT JOIN problems p ON p.id=m.problem_id ORDER BY m.created_at"),
        ("observations.csv", "SELECT o.created_at,p.name AS problem,o.key_observation,o.math_property,o.tempting_failure,o.central_insight,o.technique,o.edge_cases,o.learned,o.approved,o.ai_structured FROM observations o LEFT JOIN problems p ON p.id=o.problem_id ORDER BY o.created_at"),
        ("contests.csv", "SELECT c.id,c.title,c.kind,c.started_at,c.duration_min,c.rank,c.rating_change FROM contest_participation c ORDER BY c.id"),
        ("rating_history.csv", "SELECT platform,at,rating,contest_name FROM rating_history ORDER BY at"),
    ];
    let mut out = vec![];
    for (name, sql) in sets {
        let rows = query_rows(db, sql)?;
        let n = write_csv(&dir.join(name), &rows)?;
        out.push(json!({"file": name, "rows": n}));
    }
    std::fs::write(dir.join("timetable.csv"), crate::timetable::export_csv(db)?)?;
    out.push(json!({"file": "timetable.csv"}));
    Ok(json!({"dir": dir.to_string_lossy(), "files": out}))
}

pub fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

pub fn backup(db: &Db, dest: &Path) -> Result<Value> {
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    if dest.exists() {
        std::fs::remove_file(dest)?;
    }
    db.backup_to(dest)?;
    let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    Ok(json!({"path": dest.to_string_lossy(), "bytes": size, "at": now_iso()}))
}

pub fn list_backups(data_dir: &Path) -> Result<Value> {
    let dir = backups_dir(data_dir);
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "db").unwrap_or(false) {
                let m = e.metadata().ok();
                v.push(json!({"path": p.to_string_lossy(), "name": e.file_name().to_string_lossy(), "bytes": m.as_ref().map(|m| m.len()),
                    "modified": m.and_then(|m| m.modified().ok()).map(|t| crate::time::iso(chrono::DateTime::<chrono::Utc>::from(t)))}));
            }
        }
    }
    v.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    Ok(json!({"dir": dir.to_string_lossy(), "backups": v}))
}

/// Daily rolling backup (keeps the newest `keep`).
pub fn auto_backup(db: &Db, data_dir: &Path, keep: usize) -> Result<Option<Value>> {
    let dir = backups_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    let mut autos: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("auto-") && n.ends_with(".db")).unwrap_or(false))
        .collect();
    autos.sort();
    let today = format!("auto-{}.db", now().format("%Y-%m-%d"));
    if autos.iter().any(|p| p.file_name().and_then(|n| n.to_str()) == Some(today.as_str())) {
        return Ok(None);
    }
    let r = backup(db, &dir.join(&today))?;
    autos.push(dir.join(&today));
    autos.sort();
    while autos.len() > keep {
        let old = autos.remove(0);
        let _ = std::fs::remove_file(old);
    }
    Ok(Some(r))
}

/// Restore from a database backup. A safety copy of the current data is made first.
pub fn restore(db: &Db, data_dir: &Path, src: &Path) -> Result<Value> {
    if !src.exists() {
        return Err(CoachError::NotFound(format!("{}", src.display())));
    }
    let safety = backups_dir(data_dir).join(format!("before-restore-{}.db", now().format("%Y%m%d-%H%M%S")));
    backup(db, &safety)?;
    db.restore_from(src)?;
    crate::taxonomy::seed(db)?;
    crate::sync::ensure_state_rows(db)?;
    Ok(json!({"restored_from": src.to_string_lossy(), "safety_backup": safety.to_string_lossy()}))
}

/// Import a full JSON export, replacing current data (after a safety backup).
pub fn import_json_export(db: &Db, data_dir: &Path, path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path)?;
    let v: Value = serde_json::from_str(&text)?;
    if v["app"] != "cp-coach" || !v["tables"].is_object() {
        return invalid("this file is not a CP Coach JSON export");
    }
    let ver = v["schema_version"].as_i64().unwrap_or(0);
    if ver as usize > crate::db::MIGRATIONS.len() {
        return invalid("export was made by a newer version of CP Coach");
    }
    let safety = backups_dir(data_dir).join(format!("before-import-{}.db", now().format("%Y%m%d-%H%M%S")));
    backup(db, &safety)?;
    let mut counts = Map::new();
    {
        let c = db.conn();
        c.execute_batch("PRAGMA foreign_keys=OFF")?;
        let tx = c.unchecked_transaction()?;
        for t in TABLES.iter().rev() {
            tx.execute(&format!("DELETE FROM {t}"), [])?;
        }
        for t in TABLES {
            let rows = v["tables"][*t].as_array().cloned().unwrap_or_default();
            let existing: Vec<String> = {
                let mut st = tx.prepare(&format!("PRAGMA table_info({t})"))?;
                let v = st.query_map([], |r| r.get::<_, String>(1))?.filter_map(|r| r.ok()).collect();
                v
            };
            let mut n = 0;
            for r in rows {
                let Some(o) = r.as_object() else { continue };
                let cols: Vec<&String> = o.keys().filter(|k| existing.contains(k)).collect();
                if cols.is_empty() {
                    continue;
                }
                let sql = format!(
                    "INSERT OR REPLACE INTO {t}({}) VALUES({})",
                    cols.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(","),
                    (1..=cols.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",")
                );
                let vals: Vec<rusqlite::types::Value> = cols
                    .iter()
                    .map(|c| match &o[*c] {
                        Value::Null => rusqlite::types::Value::Null,
                        Value::Bool(b) => rusqlite::types::Value::Integer(*b as i64),
                        Value::Number(n) if n.is_i64() => rusqlite::types::Value::Integer(n.as_i64().unwrap()),
                        Value::Number(n) => rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0)),
                        Value::String(s) => rusqlite::types::Value::Text(s.clone()),
                        x => rusqlite::types::Value::Text(x.to_string()),
                    })
                    .collect();
                tx.execute(&sql, rusqlite::params_from_iter(vals))?;
                n += 1;
            }
            counts.insert(t.to_string(), json!(n));
        }
        tx.commit()?;
        c.execute_batch("PRAGMA foreign_keys=ON")?;
    }
    crate::taxonomy::seed(db)?;
    crate::sync::ensure_state_rows(db)?;
    Ok(json!({"imported": counts, "safety_backup": safety.to_string_lossy()}))
}

#[derive(Deserialize)]
struct AttemptCsv {
    #[serde(alias = "problem", alias = "problem_url")]
    url: Option<String>,
    platform: Option<String>,
    #[serde(alias = "id", alias = "problem_id")]
    external_id: Option<String>,
    outcome: String,
    #[serde(alias = "date", alias = "at")]
    when: Option<String>,
    minutes: Option<i64>,
    assistance: Option<String>,
    hints: Option<i64>,
    confidence: Option<i64>,
    learned: Option<String>,
}

/// Import a history of attempts. Each row references a problem by URL or
/// platform + id; the problem must exist in the catalogue (import it first).
pub fn import_attempts_csv(db: &Db, text: &str) -> Result<Value> {
    let mut rdr = csv::ReaderBuilder::new().trim(csv::Trim::All).flexible(true).from_reader(text.as_bytes());
    let mut ok = 0;
    let mut errors = vec![];
    for (i, rec) in rdr.deserialize::<AttemptCsv>().enumerate() {
        let line = i + 2;
        let r = match rec {
            Ok(r) => r,
            Err(e) => {
                errors.push(json!({"line": line, "error": e.to_string()}));
                continue;
            }
        };
        let key = if let Some(u) = r.url.as_deref().filter(|u| !u.is_empty()) {
            crate::sources::url_import::parse_url(u).map(|(p, id, _)| (p, id))
        } else {
            r.platform.clone().zip(r.external_id.clone())
        };
        let Some((platform, ext)) = key else {
            errors.push(json!({"line": line, "error": "need a problem URL, or platform and id"}));
            continue;
        };
        let Some(pid) = crate::problems::find_id(db, &platform, &ext)? else {
            errors.push(json!({"line": line, "error": format!("{platform} {ext} is not in the catalogue; import the problem first")}));
            continue;
        };
        let at = match r.when.as_deref().filter(|s| !s.is_empty()) {
            Some(s) => match crate::time::parse(s).or_else(|| crate::time::parse_date(s).map(|d| crate::time::local_to_utc(d, 12 * 60, crate::settings::tz_offset(db)))) {
                Some(t) => Some(crate::time::iso(t)),
                None => {
                    errors.push(json!({"line": line, "error": "unreadable date"}));
                    continue;
                }
            },
            None => None,
        };
        let res = crate::problems::record_attempt(db, &crate::problems::AttemptInput {
            problem_id: pid, outcome: r.outcome.to_lowercase(), minutes: r.minutes, assistance: r.assistance.map(|a| a.to_lowercase()),
            hints_used: r.hints, confidence: r.confidence, learned: r.learned, source: Some("csv_import".into()), at, ..Default::default()
        });
        match res {
            Ok(_) => ok += 1,
            Err(e) => errors.push(json!({"line": line, "error": e.to_string()})),
        }
    }
    Ok(json!({"imported": ok, "errors": errors}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{upsert, ProblemRecord};

    #[test]
    fn data_survives_restart_backup_restore_and_json_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("coach.db");
        {
            let db = Db::open(&path).unwrap();
            upsert(&db, &[ProblemRecord { platform: "cses".into(), external_id: "1633".into(), name: "Dice Combinations".into(), url: "https://cses.fi/problemset/task/1633".into(), ..Default::default() }], "sync").unwrap();
            let pid = crate::problems::find_id(&db, "cses", "1633").unwrap().unwrap();
            crate::problems::record_attempt(&db, &crate::problems::AttemptInput { problem_id: pid, outcome: "solved".into(), minutes: Some(20), ..Default::default() }).unwrap();
            crate::settings::save(&db, "profile", &json!({"cf_handle": "tourist_fan"})).unwrap();
        }
        // "restart": reopen the same file
        let db = Db::open(&path).unwrap();
        assert_eq!(crate::settings::get(&db, "profile").unwrap()["cf_handle"], "tourist_fan");
        assert_eq!(dump_table(&db, "attempt_log").unwrap().len(), 1);
        // backup, damage, restore
        let b = dir.path().join("backups").join("b.db");
        backup(&db, &b).unwrap();
        db.conn().execute("DELETE FROM attempt_log", []).unwrap();
        restore(&db, dir.path(), &b).unwrap();
        assert_eq!(dump_table(&db, "attempt_log").unwrap().len(), 1);
        // JSON export / import roundtrip
        let j = dir.path().join("export.json");
        export_json(&db, &j).unwrap();
        db.conn().execute("DELETE FROM attempt_log", []).unwrap();
        let r = import_json_export(&db, dir.path(), &j).unwrap();
        assert_eq!(r["imported"]["attempt_log"], 1);
        assert_eq!(dump_table(&db, "attempt_log").unwrap().len(), 1);
        // CSV export
        let e = export_csv(&db, &dir.path().join("csv")).unwrap();
        assert!(dir.path().join("csv/attempts.csv").exists(), "{e}");
        // auto backup once per day
        assert!(auto_backup(&db, dir.path(), 7).unwrap().is_some());
        assert!(auto_backup(&db, dir.path(), 7).unwrap().is_none());
        // a non-coach file is refused
        let junk = dir.path().join("junk.db");
        rusqlite::Connection::open(&junk).unwrap().execute_batch("CREATE TABLE x(a)").unwrap();
        assert!(restore(&db, dir.path(), &junk).is_err());
    }

    #[test]
    fn attempts_csv_import() {
        let db = Db::open_in_memory().unwrap();
        upsert(&db, &[ProblemRecord { platform: "codeforces".into(), external_id: "1903D2".into(), name: "x".into(), url: "u".into(), ..Default::default() }], "sync").unwrap();
        let csv = "url,outcome,date,minutes,assistance\nhttps://codeforces.com/contest/1903/problem/D2,solved,2026-11-20,45,small_hint\nhttps://codeforces.com/contest/1/problem/Z,failed,,10,\n";
        let r = import_attempts_csv(&db, csv).unwrap();
        assert_eq!(r["imported"], 1, "{r}");
        assert_eq!(r["errors"].as_array().unwrap().len(), 1);
    }
}
