use crate::error::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard};

thread_local! {
    static HOLDS_DB: Cell<bool> = const { Cell::new(false) };
}

/// Connection guard. In debug builds, re-locking on the same thread panics
/// immediately instead of deadlocking.
pub struct ConnGuard<'a> {
    inner: MutexGuard<'a, Connection>,
}
impl std::ops::Deref for ConnGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.inner
    }
}
impl std::ops::DerefMut for ConnGuard<'_> {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.inner
    }
}
impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        HOLDS_DB.with(|h| h.set(false));
    }
}

/// Ordered schema migrations. Never edit an existing entry once released:
/// append a new one instead, so user databases upgrade in place.
pub const MIGRATIONS: &[&str] = &[
    // v1: initial schema
    r#"
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE problems (
  id INTEGER PRIMARY KEY,
  platform TEXT NOT NULL,
  external_id TEXT NOT NULL,
  name TEXT NOT NULL,
  url TEXT NOT NULL,
  contest_id TEXT,
  contest_name TEXT,
  contest_date TEXT,
  difficulty REAL,
  difficulty_label TEXT,
  calibrated_rating REAL,
  calibration_confidence REAL,
  original_tags TEXT NOT NULL DEFAULT '[]',
  topics TEXT NOT NULL DEFAULT '[]',
  time_limit_ms INTEGER,
  memory_limit_mb INTEGER,
  statement_lang TEXT,
  est_minutes INTEGER,
  popularity INTEGER,
  division TEXT,
  source TEXT NOT NULL DEFAULT 'sync',
  first_seen TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(platform, external_id)
);
CREATE INDEX idx_problems_platform ON problems(platform);
CREATE INDEX idx_problems_rating ON problems(calibrated_rating);

CREATE TABLE problem_progress (
  problem_id INTEGER PRIMARY KEY REFERENCES problems(id) ON DELETE CASCADE,
  status TEXT NOT NULL DEFAULT 'unseen',
  attempts INTEGER NOT NULL DEFAULT 0,
  last_attempt_at TEXT,
  solved_at TEXT,
  assistance TEXT,
  hints_used INTEGER NOT NULL DEFAULT 0,
  editorial_viewed INTEGER NOT NULL DEFAULT 0,
  confidence INTEGER,
  solve_minutes INTEGER,
  notes TEXT,
  priority INTEGER NOT NULL DEFAULT 0,
  judge_verified INTEGER NOT NULL DEFAULT 0,
  verification_source TEXT,
  updated_at TEXT NOT NULL
);

CREATE TABLE attempt_log (
  id INTEGER PRIMARY KEY,
  problem_id INTEGER NOT NULL REFERENCES problems(id) ON DELETE CASCADE,
  task_id INTEGER,
  at TEXT NOT NULL,
  minutes INTEGER,
  outcome TEXT NOT NULL,
  assistance TEXT NOT NULL,
  hints_used INTEGER NOT NULL DEFAULT 0,
  confidence INTEGER,
  mistake_category TEXT,
  learned TEXT,
  source TEXT NOT NULL DEFAULT 'manual'
);
CREATE INDEX idx_attempt_at ON attempt_log(at);

CREATE TABLE submissions (
  id INTEGER PRIMARY KEY,
  platform TEXT NOT NULL,
  external_id TEXT NOT NULL,
  problem_id INTEGER REFERENCES problems(id) ON DELETE SET NULL,
  problem_key TEXT NOT NULL,
  verdict TEXT NOT NULL,
  submitted_at TEXT NOT NULL,
  language TEXT,
  UNIQUE(platform, external_id)
);
CREATE INDEX idx_sub_problem ON submissions(problem_id);

CREATE TABLE contests (
  id INTEGER PRIMARY KEY,
  platform TEXT NOT NULL,
  external_id TEXT NOT NULL,
  name TEXT NOT NULL,
  start_time TEXT,
  duration_sec INTEGER,
  registration_deadline TEXT,
  url TEXT,
  contest_type TEXT,
  eligibility TEXT,
  is_online INTEGER NOT NULL DEFAULT 1,
  verified INTEGER NOT NULL DEFAULT 1,
  source TEXT NOT NULL DEFAULT 'sync',
  relevance REAL,
  updated_at TEXT NOT NULL,
  UNIQUE(platform, external_id)
);
CREATE INDEX idx_contests_start ON contests(start_time);

CREATE TABLE contest_participation (
  id INTEGER PRIMARY KEY,
  contest_id INTEGER REFERENCES contests(id) ON DELETE SET NULL,
  session_id INTEGER,
  title TEXT NOT NULL,
  kind TEXT NOT NULL,
  started_at TEXT,
  ended_at TEXT,
  duration_min INTEGER NOT NULL,
  rank INTEGER,
  rating_change INTEGER,
  notes TEXT,
  status TEXT NOT NULL DEFAULT 'planned'
);

CREATE TABLE contest_problems (
  id INTEGER PRIMARY KEY,
  participation_id INTEGER NOT NULL REFERENCES contest_participation(id) ON DELETE CASCADE,
  label TEXT NOT NULL,
  problem_id INTEGER REFERENCES problems(id) ON DELETE SET NULL,
  name TEXT NOT NULL,
  max_score REAL,
  score REAL,
  solved INTEGER NOT NULL DEFAULT 0,
  est_difficulty REAL
);

CREATE TABLE contest_events (
  id INTEGER PRIMARY KEY,
  participation_id INTEGER NOT NULL REFERENCES contest_participation(id) ON DELETE CASCADE,
  problem_label TEXT,
  event_type TEXT NOT NULL,
  at TEXT NOT NULL,
  recorded_live INTEGER NOT NULL DEFAULT 1,
  verdict TEXT,
  score REAL,
  note TEXT
);

CREATE TABLE timetable_entries (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  kind TEXT NOT NULL,
  day_of_week INTEGER,
  date TEXT,
  start_min INTEGER NOT NULL,
  end_min INTEGER NOT NULL,
  recurrence TEXT NOT NULL DEFAULT 'weekly',
  valid_from TEXT,
  valid_to TEXT,
  notes TEXT
);

CREATE TABLE training_sessions (
  id INTEGER PRIMARY KEY,
  session_type TEXT NOT NULL,
  title TEXT NOT NULL,
  objective TEXT NOT NULL,
  topic TEXT,
  planned_start TEXT,
  planned_minutes INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'planned',
  plan TEXT NOT NULL,
  completion_criteria TEXT NOT NULL,
  created_at TEXT NOT NULL,
  started_at TEXT,
  ended_at TEXT,
  replanned_from INTEGER
);

CREATE TABLE tasks (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  description TEXT,
  kind TEXT NOT NULL DEFAULT 'custom',
  priority INTEGER NOT NULL DEFAULT 2,
  deadline TEXT,
  est_minutes INTEGER,
  topic TEXT,
  links TEXT NOT NULL DEFAULT '[]',
  problem_id INTEGER REFERENCES problems(id) ON DELETE SET NULL,
  session_id INTEGER REFERENCES training_sessions(id) ON DELETE SET NULL,
  status TEXT NOT NULL DEFAULT 'not_started',
  evidence TEXT,
  planned_start TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  completed_at TEXT,
  actual_minutes INTEGER,
  attempts INTEGER,
  assistance TEXT,
  confidence INTEGER,
  learned TEXT,
  reschedule_count INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_tasks_status ON tasks(status);

CREATE TABLE focus_sessions (
  id INTEGER PRIMARY KEY,
  task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
  problem_id INTEGER REFERENCES problems(id) ON DELETE SET NULL,
  session_id INTEGER REFERENCES training_sessions(id) ON DELETE SET NULL,
  label TEXT NOT NULL,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  work_minutes INTEGER NOT NULL DEFAULT 50,
  break_minutes INTEGER NOT NULL DEFAULT 10,
  suppress_notifications INTEGER NOT NULL DEFAULT 1,
  last_heartbeat TEXT,
  interrupted_seconds INTEGER NOT NULL DEFAULT 0,
  notes TEXT
);
CREATE TABLE focus_intervals (
  id INTEGER PRIMARY KEY,
  focus_id INTEGER NOT NULL REFERENCES focus_sessions(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  start_at TEXT NOT NULL,
  end_at TEXT
);

CREATE TABLE mistakes (
  id INTEGER PRIMARY KEY,
  problem_id INTEGER REFERENCES problems(id) ON DELETE SET NULL,
  category TEXT NOT NULL,
  title TEXT NOT NULL,
  description TEXT,
  failed_approach TEXT,
  lesson TEXT,
  topic TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE observations (
  id INTEGER PRIMARY KEY,
  problem_id INTEGER REFERENCES problems(id) ON DELETE SET NULL,
  key_observation TEXT NOT NULL,
  math_property TEXT,
  tempting_failure TEXT,
  central_insight TEXT,
  technique TEXT,
  edge_cases TEXT,
  learned TEXT,
  topic TEXT,
  approved INTEGER NOT NULL DEFAULT 1,
  ai_structured INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE review_items (
  id INTEGER PRIMARY KEY,
  item_type TEXT NOT NULL,
  item_id INTEGER NOT NULL,
  ease REAL NOT NULL DEFAULT 2.5,
  interval_days REAL NOT NULL DEFAULT 0,
  repetitions INTEGER NOT NULL DEFAULT 0,
  lapses INTEGER NOT NULL DEFAULT 0,
  due_at TEXT NOT NULL,
  last_reviewed_at TEXT,
  suspended INTEGER NOT NULL DEFAULT 0,
  UNIQUE(item_type, item_id)
);
CREATE TABLE recall_attempts (
  id INTEGER PRIMARY KEY,
  review_item_id INTEGER NOT NULL REFERENCES review_items(id) ON DELETE CASCADE,
  at TEXT NOT NULL,
  outcome TEXT NOT NULL,
  accuracy INTEGER NOT NULL,
  seconds INTEGER,
  needed_reminder INTEGER NOT NULL DEFAULT 0,
  response TEXT
);

CREATE TABLE topics (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  category TEXT NOT NULL,
  description TEXT
);
CREATE TABLE topic_edges (
  from_topic TEXT NOT NULL,
  to_topic TEXT NOT NULL,
  relation TEXT NOT NULL,
  origin TEXT NOT NULL,
  status TEXT NOT NULL,
  note TEXT,
  PRIMARY KEY(from_topic, to_topic, relation)
);
CREATE TABLE topic_self_assessment (
  topic_id TEXT PRIMARY KEY,
  confidence INTEGER NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE ai_threads (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,
  problem_id INTEGER REFERENCES problems(id) ON DELETE CASCADE,
  hint_level INTEGER NOT NULL DEFAULT 0,
  solution_review_enabled INTEGER NOT NULL DEFAULT 0,
  title TEXT,
  context TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE ai_messages (
  id INTEGER PRIMARY KEY,
  thread_id INTEGER NOT NULL REFERENCES ai_threads(id) ON DELETE CASCADE,
  role TEXT NOT NULL,
  content TEXT NOT NULL,
  hint_level INTEGER,
  model TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE editorial_access (
  id INTEGER PRIMARY KEY,
  problem_id INTEGER NOT NULL REFERENCES problems(id) ON DELETE CASCADE,
  at TEXT NOT NULL,
  before_solving INTEGER NOT NULL
);

CREATE TABLE weekly_reports (
  week_start TEXT PRIMARY KEY,
  generated_at TEXT NOT NULL,
  data TEXT NOT NULL
);
CREATE TABLE weakness_history (
  id INTEGER PRIMARY KEY,
  week_start TEXT NOT NULL,
  weakness_key TEXT NOT NULL,
  severity REAL NOT NULL,
  sample_size INTEGER NOT NULL,
  UNIQUE(week_start, weakness_key)
);

CREATE TABLE rating_history (
  id INTEGER PRIMARY KEY,
  platform TEXT NOT NULL,
  at TEXT NOT NULL,
  rating INTEGER NOT NULL,
  contest_name TEXT,
  UNIQUE(platform, at)
);

CREATE TABLE sync_state (
  source TEXT PRIMARY KEY,
  enabled INTEGER NOT NULL DEFAULT 1,
  interval_hours INTEGER NOT NULL DEFAULT 24,
  status TEXT NOT NULL DEFAULT 'never',
  last_attempt_at TEXT,
  last_success_at TEXT,
  last_error TEXT,
  cursor TEXT,
  consecutive_failures INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE sync_runs (
  id INTEGER PRIMARY KEY,
  source TEXT NOT NULL,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  ok INTEGER NOT NULL DEFAULT 0,
  new_problems INTEGER NOT NULL DEFAULT 0,
  updated_problems INTEGER NOT NULL DEFAULT 0,
  duplicates INTEGER NOT NULL DEFAULT 0,
  new_contests INTEGER NOT NULL DEFAULT 0,
  submissions INTEGER NOT NULL DEFAULT 0,
  failed_requests INTEGER NOT NULL DEFAULT 0,
  error TEXT
);

CREATE TABLE http_cache (
  url TEXT PRIMARY KEY,
  etag TEXT,
  last_modified TEXT,
  fetched_at TEXT NOT NULL,
  body TEXT NOT NULL
);

CREATE TABLE notification_log (
  key TEXT PRIMARY KEY,
  sent_at TEXT NOT NULL,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  delivered INTEGER NOT NULL DEFAULT 1
);
"#,
];

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    path: Option<PathBuf>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let existed = path.exists();
        let conn = Connection::open(path)?;
        configure(&conn)?;
        if existed {
            let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            if (v as usize) < MIGRATIONS.len() && v > 0 {
                let bak = path.with_extension(format!("pre-v{}.bak", MIGRATIONS.len()));
                let mut dst = Connection::open(&bak)?;
                let backup = rusqlite::backup::Backup::new(&conn, &mut dst)?;
                backup.run_to_completion(256, std::time::Duration::from_millis(5), None)?;
                log::info!("pre-migration backup written to {}", bak.display());
            }
        }
        migrate(&conn)?;
        Ok(Db { conn: Arc::new(Mutex::new(conn)), path: Some(path.to_path_buf()) })
    }

    pub fn open_in_memory() -> Result<Db> {
        let conn = Connection::open_in_memory()?;
        configure(&conn)?;
        migrate(&conn)?;
        Ok(Db { conn: Arc::new(Mutex::new(conn)), path: None })
    }

    pub fn conn(&self) -> ConnGuard<'_> {
        if cfg!(debug_assertions) && HOLDS_DB.with(|h| h.get()) {
            panic!("database lock re-entered on the same thread (would deadlock)");
        }
        let inner = match self.conn.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        HOLDS_DB.with(|h| h.set(true));
        ConnGuard { inner }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<Value>> {
        let c = self.conn();
        let v: Option<String> =
            c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional()?;
        Ok(match v {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<()> {
        let c = self.conn();
        c.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value.to_string()],
        )?;
        Ok(())
    }

    /// Hot backup of the live database into `dest`.
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        let c = self.conn();
        let mut dst = Connection::open(dest)?;
        let b = rusqlite::backup::Backup::new(&c, &mut dst)?;
        b.run_to_completion(256, std::time::Duration::from_millis(2), None)?;
        Ok(())
    }

    /// Replace live data with the contents of `src` (a backup made by `backup_to`).
    pub fn restore_from(&self, src: &Path) -> Result<()> {
        let source = Connection::open(src)?;
        let v: i64 = source.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v <= 0 {
            return Err(crate::error::CoachError::Invalid("not a CP Coach database backup".into()));
        }
        if v as usize > MIGRATIONS.len() {
            return Err(crate::error::CoachError::Invalid(
                "backup was made by a newer version of CP Coach; update the app first".into(),
            ));
        }
        let mut c = self.conn();
        {
            let b = rusqlite::backup::Backup::new(&source, &mut c)?;
            b.run_to_completion(256, std::time::Duration::from_millis(2), None)?;
        }
        configure(&c)?;
        migrate(&c)?;
        Ok(())
    }
}

fn configure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;",
    )?;
    Ok(())
}

pub fn migrate(conn: &Connection) -> Result<()> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let target = (i + 1) as i64;
        if target <= v {
            continue;
        }
        conn.execute_batch(&format!("BEGIN; {sql}\nPRAGMA user_version={target}; COMMIT;"))?;
        log::info!("database migrated to v{target}");
    }
    Ok(())
}

pub fn schema_version(conn: &Connection) -> i64 {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0)
}

/// Helper to read a JSON array column.
pub fn json_vec(s: Option<String>) -> Vec<String> {
    s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrations_apply_and_persist_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("coach.db");
        {
            let db = Db::open(&p).unwrap();
            db.set_setting("k", &serde_json::json!({"a":1})).unwrap();
        }
        let db = Db::open(&p).unwrap();
        assert_eq!(db.get_setting("k").unwrap().unwrap()["a"], 1);
        assert_eq!(schema_version(&db.conn()), MIGRATIONS.len() as i64);
    }

    #[test]
    fn backup_and_restore_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("a.db")).unwrap();
        db.set_setting("x", &serde_json::json!(42)).unwrap();
        let bak = dir.path().join("b.bak");
        db.backup_to(&bak).unwrap();
        db.set_setting("x", &serde_json::json!(7)).unwrap();
        db.restore_from(&bak).unwrap();
        assert_eq!(db.get_setting("x").unwrap().unwrap(), 42);
    }
}
