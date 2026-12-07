//! Optional product analytics (PostHog), on by default with a one-click opt-out.
//!
//! Privacy rules enforced here, not in the UI:
//! - Collection is on until the user turns it off (a first-launch notice says
//!   so). An explicit "off" is permanent until the user turns it back on, and
//!   nothing is queued or sent while it is off.
//! - Only five allowlisted events exist, each with an allowlist of coarse
//!   properties. Anything else is rejected before it reaches the queue and again
//!   before it is sent.
//! - The distinct id is a random UUID made for this installation. It is not
//!   derived from hardware, the user name, an IP address or anything personal.
//! - State lives in its own SQLite file (`telemetry.db`), so it is never part of
//!   exports or backups of `coach.db`.
//! - Opting out deletes the unsent queue and stops collection at once.
//! - Delivery is asynchronous, batched, bounded and retried with back-off; a
//!   PostHog outage can never block or break the app.

use crate::error::{CoachError, Result};
use crate::time::iso;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A user is in a new active session after this much inactivity.
pub const SESSION_GAP_MINUTES: i64 = 30;
/// The unsent queue never grows past this many events (oldest are dropped).
pub const QUEUE_CAP: i64 = 500;
/// Unsent events older than this are dropped.
pub const QUEUE_MAX_AGE_DAYS: i64 = 30;
/// An event that failed this many delivery attempts is dropped.
pub const MAX_ATTEMPTS: i64 = 10;
/// Before the user has answered the first-launch notice, nothing is delivered
/// during this many minutes after the first start, so "Turn off" right away
/// means nothing at all leaves the computer.
pub const FIRST_LAUNCH_GRACE_MINUTES: i64 = 2;
const BATCH_SIZE: i64 = 50;

pub const EVENTS: &[&str] = &["app_first_open", "app_session_started", "training_session_completed", "contest_session_completed", "app_updated"];
pub const DURATION_BUCKETS: &[&str] = &["unknown", "<15m", "15-30m", "30-60m", "1-2h", "2-3h", "3-5h", "5h+"];
pub const CONTEST_KINDS: &[&str] = &["live", "virtual", "tst_sim", "past"];
const OSES: &[&str] = &["windows", "macos", "linux", "other"];

/// What the Privacy screen lists as collected. Kept next to the allowlist so the
/// two cannot drift apart.
pub fn categories() -> Value {
    json!([
        {"category": "Installation identifier", "detail": "A random ID created for this installation (not linked to your name, account, hardware or IP address). It identifies an installation, not a verified person."},
        {"category": "App version and operating system", "detail": "For example 1.1.0 and \"windows\". Sent with every event."},
        {"category": "First open", "detail": "app_first_open: sent once, with the time this installation was first opened."},
        {"category": "Active sessions", "detail": "app_session_started: when you start using the app in the foreground after 30 minutes or more without interaction. Tray use and idle time are not counted."},
        {"category": "Completed training sessions", "detail": "training_session_completed: the session type (e.g. \"topic\") and a duration range (e.g. \"1-2h\")."},
        {"category": "Completed contests", "detail": "contest_session_completed: the contest kind (live, virtual, TST simulation or past) and a duration range."},
        {"category": "Updates", "detail": "app_updated: the previous app version after an update."},
        {"category": "Never sent", "detail": "Problem names, IDs or URLs, handles, code, notes, task titles, AI chats, ratings, timetable, results, file paths, page views, screen recordings and error details."}
    ])
}

pub fn duration_bucket(minutes: Option<i64>) -> &'static str {
    match minutes {
        None => "unknown",
        Some(m) if m < 0 => "unknown",
        Some(m) if m < 15 => "<15m",
        Some(m) if m < 30 => "15-30m",
        Some(m) if m < 60 => "30-60m",
        Some(m) if m < 120 => "1-2h",
        Some(m) if m < 180 => "2-3h",
        Some(m) if m < 300 => "3-5h",
        Some(_) => "5h+",
    }
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        "linux" => "linux",
        _ => "other",
    }
}

fn is_version(v: &str) -> bool {
    static RE: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(r"^\d{1,4}\.\d{1,4}\.\d{1,4}(-[0-9A-Za-z.]{1,20})?$").unwrap());
    RE.is_match(v)
}

fn str_in(props: &Map<String, Value>, k: &str, allowed: &[&str]) -> std::result::Result<(), String> {
    match props.get(k).and_then(|v| v.as_str()) {
        Some(v) if allowed.contains(&v) => Ok(()),
        Some(v) => Err(format!("{k} = {v:?} is not an allowed value")),
        None => Err(format!("{k} is required")),
    }
}

/// Validates an event against the allowlist: the event name, the exact set of
/// property keys, and every value. Returns the reason on rejection.
pub fn validate(event: &str, props: &Value) -> std::result::Result<(), String> {
    let p = props.as_object().ok_or("properties must be an object")?;
    let extra: &[&str] = match event {
        "app_first_open" | "app_session_started" => &[],
        "training_session_completed" => &["session_type", "duration_bucket"],
        "contest_session_completed" => &["contest_kind", "duration_bucket"],
        "app_updated" => &["previous_version"],
        _ => return Err(format!("event {event:?} is not allowlisted")),
    };
    for k in p.keys() {
        if k != "app_version" && k != "os" && !extra.contains(&k.as_str()) {
            return Err(format!("property {k:?} is not allowed on {event}"));
        }
    }
    match p.get("app_version").and_then(|v| v.as_str()) {
        Some(v) if is_version(v) => {}
        _ => return Err("app_version must be a version number".into()),
    }
    str_in(p, "os", OSES)?;
    match event {
        "training_session_completed" => {
            let types: Vec<&str> = crate::sessions::TYPES.iter().map(|t| t.0).collect();
            str_in(p, "session_type", &types)?;
            str_in(p, "duration_bucket", DURATION_BUCKETS)?;
        }
        "contest_session_completed" => {
            str_in(p, "contest_kind", CONTEST_KINDS)?;
            str_in(p, "duration_bucket", DURATION_BUCKETS)?;
        }
        "app_updated" => match p.get("previous_version").and_then(|v| v.as_str()) {
            Some(v) if is_version(v) => {}
            _ => return Err("previous_version must be a version number".into()),
        },
        _ => {}
    }
    Ok(())
}

/// Build-time configuration. The key is a PostHog *project* key (`phc_…`), which
/// is write-only and designed to ship in clients; personal (`phx_…`) and secret
/// (`phs_…`) keys are refused.
#[derive(Clone, Debug)]
pub struct Config {
    pub project_key: Option<String>,
    pub host: String,
    pub app_version: String,
}

pub const DEFAULT_HOST: &str = "https://eu.i.posthog.com";

impl Config {
    /// Reads `POSTHOG_PROJECT_KEY` / `POSTHOG_HOST` baked in at compile time, then
    /// the same names at run time (useful for development builds).
    pub fn from_env(app_version: &str) -> Config {
        let key = option_env!("POSTHOG_PROJECT_KEY").map(String::from).or_else(|| std::env::var("POSTHOG_PROJECT_KEY").ok());
        let host = option_env!("POSTHOG_HOST").map(String::from).or_else(|| std::env::var("POSTHOG_HOST").ok());
        Config::new(key, host, app_version)
    }

    pub fn new(key: Option<String>, host: Option<String>, app_version: &str) -> Config {
        let project_key = key.map(|k| k.trim().to_string()).filter(|k| {
            let ok = k.starts_with("phc_") && k.len() > 8 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !ok && !k.is_empty() {
                log::warn!("analytics: ignoring POSTHOG_PROJECT_KEY: only a project key (phc_…) may be used");
            }
            ok
        });
        let host = host
            .map(|h| h.trim().trim_end_matches('/').to_string())
            .filter(|h| h.starts_with("https://") || h.starts_with("http://127.0.0.1") || h.starts_with("http://localhost"))
            .unwrap_or_else(|| DEFAULT_HOST.to_string());
        Config { project_key, host, app_version: app_version.to_string() }
    }

    pub fn available(&self) -> bool {
        self.project_key.is_some()
    }
}

#[derive(Clone)]
pub struct Telemetry {
    inner: Arc<Inner>,
}

struct Inner {
    conn: Mutex<Connection>,
    cfg: Config,
    client: tokio::sync::Mutex<Option<Arc<posthog::Client>>>,
    /// Serialises deliveries so one batch is never sent twice concurrently.
    flushing: tokio::sync::Mutex<()>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FlushReport {
    pub attempted: usize,
    pub delivered: usize,
    pub dropped: usize,
    pub retrying: usize,
    pub error: Option<String>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS queue (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid TEXT NOT NULL UNIQUE,
  event TEXT NOT NULL,
  props TEXT NOT NULL,
  ts TEXT NOT NULL,
  created_at TEXT NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  next_attempt_at TEXT
);";

impl Telemetry {
    pub fn open(path: &Path, cfg: Config) -> Result<Telemetry> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::with_conn(Connection::open(path)?, cfg)
    }

    pub fn in_memory(cfg: Config) -> Result<Telemetry> {
        Self::with_conn(Connection::open_in_memory()?, cfg)
    }

    fn with_conn(conn: Connection, cfg: Config) -> Result<Telemetry> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        let t = Telemetry { inner: Arc::new(Inner { conn: Mutex::new(conn), cfg, client: tokio::sync::Mutex::new(None), flushing: tokio::sync::Mutex::new(()) }) };
        // The installation ID is created once and reused on every start and update.
        if t.get("installation_id")?.is_none() {
            t.set("installation_id", &uuid::Uuid::new_v4().to_string())?;
        }
        Ok(t)
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        match self.inner.conn.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    fn get(&self, k: &str) -> Result<Option<String>> {
        Ok(self.conn().query_row("SELECT value FROM state WHERE key=?1", [k], |r| r.get(0)).optional()?)
    }
    fn set(&self, k: &str, v: &str) -> Result<()> {
        self.conn().execute("INSERT INTO state(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![k, v])?;
        Ok(())
    }
    fn del(&self, k: &str) -> Result<()> {
        self.conn().execute("DELETE FROM state WHERE key=?1", [k])?;
        Ok(())
    }

    pub fn config(&self) -> &Config {
        &self.inner.cfg
    }
    pub fn installation_id(&self) -> Result<String> {
        self.get("installation_id")?.ok_or_else(|| CoachError::Other("installation id missing".into()))
    }
    /// `None` until the user has made a choice.
    pub fn consent(&self) -> Result<Option<bool>> {
        Ok(self.get("consent")?.map(|v| v == "granted"))
    }
    /// True when a project key is configured and the user has not turned
    /// analytics off (on by default).
    pub fn enabled(&self) -> Result<bool> {
        Ok(self.inner.cfg.available() && self.consent()? != Some(false))
    }
    pub fn queue_len(&self) -> Result<i64> {
        Ok(self.conn().query_row("SELECT COUNT(*) FROM queue", [], |r| r.get(0))?)
    }

    pub fn status(&self) -> Result<Value> {
        let consent = self.consent()?;
        Ok(json!({
            "available": self.inner.cfg.available(),
            "consent": match consent { None => "unset", Some(true) => "granted", Some(false) => "denied" },
            "default_on": true,
            "decided_at": self.get("consent_at")?,
            "enabled": self.enabled()?,
            "queued": self.queue_len()?,
            "installation_id": self.installation_id()?,
            "host": self.inner.cfg.host,
            "categories": categories(),
            "session_gap_minutes": SESSION_GAP_MINUTES,
        }))
    }

    /// Called once per process start. Records the first-seen time and the
    /// version locally (no network), and queues `app_updated` while analytics are on.
    pub fn on_startup(&self, now: DateTime<Utc>) -> Result<()> {
        if self.get("first_seen_at")?.is_none() {
            self.set("first_seen_at", &iso(now))?;
        }
        let version = self.inner.cfg.app_version.clone();
        let previous = self.get("last_version")?;
        if let Some(prev) = previous.as_deref() {
            if prev != version && is_version(prev) {
                self.enqueue_at("app_updated", json!({"previous_version": prev}), now)?;
            }
        }
        self.set("last_version", &version)?;
        // On by default: the one-time first open is queued at the first start
        // (or at the first start of a build that has a project key).
        self.queue_first_open(now)?;
        self.prune(now)?;
        Ok(())
    }

    pub fn set_consent(&self, granted: bool, now: DateTime<Utc>) -> Result<Value> {
        self.set("consent", if granted { "granted" } else { "denied" })?;
        self.set("consent_at", &iso(now))?;
        if granted {
            self.queue_first_open(now)?;
        } else {
            self.clear_queue()?;
            self.del("last_activity_at")?;
            // Drop the SDK client; it is re-created only if analytics are turned back on.
            if let Ok(mut c) = self.inner.client.try_lock() {
                *c = None;
            }
        }
        self.status()
    }

    /// `app_first_open` is sent at most once per installation, carrying the time
    /// the installation was first opened. It reuses one stored UUID, so even a
    /// re-queue after turning analytics off and on again is de-duplicated by PostHog as well.
    fn queue_first_open(&self, now: DateTime<Utc>) -> Result<()> {
        if !self.enabled()? || self.get("first_open_delivered")?.is_some() {
            return Ok(());
        }
        let already: bool = self.conn().query_row("SELECT EXISTS(SELECT 1 FROM queue WHERE event='app_first_open')", [], |r| r.get(0))?;
        if already {
            return Ok(());
        }
        let uuid = match self.get("first_open_uuid")? {
            Some(u) => u,
            None => {
                let u = uuid::Uuid::new_v4().to_string();
                self.set("first_open_uuid", &u)?;
                u
            }
        };
        let ts = self.get("first_seen_at")?.and_then(|t| DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&Utc)).unwrap_or(now);
        self.insert(&uuid, "app_first_open", json!({}), ts, now)
    }

    pub fn clear_queue(&self) -> Result<usize> {
        Ok(self.conn().execute("DELETE FROM queue", [])?)
    }

    /// Records real foreground interaction. Returns whether this started a new
    /// active session. Does nothing (and stores nothing) while analytics are off.
    /// `foreground` must be false for tray, hidden, minimised or unfocused
    /// windows; such calls never count and never extend a session.
    pub fn record_activity(&self, now: DateTime<Utc>, foreground: bool) -> Result<Value> {
        if !self.enabled()? {
            return Ok(json!({"counted": false, "new_session": false, "reason": "analytics off"}));
        }
        if !foreground {
            return Ok(json!({"counted": false, "new_session": false, "reason": "not in the foreground"}));
        }
        let last = self.get("last_activity_at")?.and_then(|t| DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&Utc));
        let new_session = match last {
            None => true,
            Some(l) => now - l >= Duration::minutes(SESSION_GAP_MINUTES) || now < l - Duration::minutes(5),
        };
        // Only move forward, so a delayed ping cannot shorten the gap.
        if last.map(|l| now > l).unwrap_or(true) {
            self.set("last_activity_at", &iso(now))?;
        }
        if new_session {
            self.enqueue_at("app_session_started", json!({}), now)?;
        }
        Ok(json!({"counted": true, "new_session": new_session}))
    }

    /// Queues an allowlisted event when (and only when) analytics are on.
    /// Returns `Ok(false)` if analytics are off.
    pub fn enqueue_at(&self, event: &str, extra: Value, now: DateTime<Utc>) -> Result<bool> {
        if !self.enabled()? {
            return Ok(false);
        }
        self.insert(&uuid::Uuid::new_v4().to_string(), event, extra, now, now)?;
        Ok(true)
    }

    pub fn track_training_completed(&self, session_type: &str, minutes: Option<i64>) {
        let r = self.enqueue_at("training_session_completed", json!({"session_type": session_type, "duration_bucket": duration_bucket(minutes)}), Utc::now());
        if let Err(e) = r {
            log::debug!("analytics: training event not queued: {e}");
        }
    }

    pub fn track_contest_completed(&self, kind: &str, minutes: Option<i64>) {
        let r = self.enqueue_at("contest_session_completed", json!({"contest_kind": kind, "duration_bucket": duration_bucket(minutes)}), Utc::now());
        if let Err(e) = r {
            log::debug!("analytics: contest event not queued: {e}");
        }
    }

    fn common_props(&self, extra: Value) -> Value {
        let mut p = extra.as_object().cloned().unwrap_or_default();
        p.insert("app_version".into(), json!(self.inner.cfg.app_version));
        p.insert("os".into(), json!(os_name()));
        Value::Object(p)
    }

    fn insert(&self, uuid: &str, event: &str, extra: Value, ts: DateTime<Utc>, now: DateTime<Utc>) -> Result<()> {
        let props = self.common_props(extra);
        validate(event, &props).map_err(CoachError::Invalid)?;
        let c = self.conn();
        c.execute(
            "INSERT OR IGNORE INTO queue(uuid,event,props,ts,created_at) VALUES(?1,?2,?3,?4,?5)",
            params![uuid, event, props.to_string(), iso(ts), iso(now)],
        )?;
        // Bounded queue: keep the newest QUEUE_CAP events.
        c.execute("DELETE FROM queue WHERE id NOT IN (SELECT id FROM queue ORDER BY id DESC LIMIT ?1)", [QUEUE_CAP])?;
        Ok(())
    }

    fn prune(&self, now: DateTime<Utc>) -> Result<usize> {
        let cutoff = iso(now - Duration::days(QUEUE_MAX_AGE_DAYS));
        Ok(self.conn().execute("DELETE FROM queue WHERE created_at < ?1 OR attempts >= ?2", params![cutoff, MAX_ATTEMPTS])?)
    }

    async fn client(&self) -> Option<Arc<posthog::Client>> {
        let key = self.inner.cfg.project_key.clone()?;
        let mut guard = self.inner.client.lock().await;
        if guard.is_none() {
            let allowed: Vec<&'static str> = EVENTS.to_vec();
            let opts = posthog::ClientOptionsBuilder::default()
                .api_key(key)
                .host(self.inner.cfg.host.clone())
                .disable_geoip(true)
                .is_server(false)
                .request_timeout_seconds(15)
                .max_capture_attempts(2)
                .feature_flags_request_max_retries(0)
                // Belt and braces: whatever happens upstream, only allowlisted
                // event names ever leave the process.
                .before_send(move |mut e: posthog::Event| {
                    if !allowed.contains(&e.event_name()) {
                        return None;
                    }
                    // Drop SDK-added context we did not approve ($os, $os_version, …).
                    let extra: Vec<String> = e.properties().keys().filter(|k| !sdk_property_allowed(k) && !k.starts_with(|c: char| c.is_ascii_lowercase())).cloned().collect();
                    for k in extra {
                        e.remove_prop(&k);
                    }
                    Some(e)
                })
                .build();
            match opts {
                Ok(o) => *guard = Some(Arc::new(posthog::client(o).await)),
                Err(e) => {
                    log::warn!("analytics: client options rejected: {e}");
                    return None;
                }
            }
        }
        guard.clone()
    }

    /// Sends due queued events in one batch. Never panics and never returns an
    /// error: failures are recorded on the rows and retried later with back-off.
    pub async fn flush(&self, now: DateTime<Utc>) -> FlushReport {
        let mut rep = FlushReport::default();
        if !self.enabled().unwrap_or(false) || self.in_first_launch_grace(now) {
            return rep;
        }
        let _one_at_a_time = self.inner.flushing.lock().await;
        let r = self.flush_inner(now, &mut rep).await;
        if let Err(e) = r {
            rep.error = Some(e.to_string());
        }
        rep
    }

    fn in_first_launch_grace(&self, now: DateTime<Utc>) -> bool {
        if self.consent().ok().flatten().is_some() {
            return false;
        }
        let first = self.get("first_seen_at").ok().flatten().and_then(|t| DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&Utc));
        first.map(|f| now < f + Duration::minutes(FIRST_LAUNCH_GRACE_MINUTES)).unwrap_or(false)
    }

    async fn flush_inner(&self, now: DateTime<Utc>, rep: &mut FlushReport) -> Result<()> {
        self.prune(now)?;
        let distinct = self.installation_id()?;
        let rows: Vec<(i64, String, String, String, String, i64)> = {
            let c = self.conn();
            let mut st = c.prepare("SELECT id,uuid,event,props,ts,attempts FROM queue WHERE next_attempt_at IS NULL OR next_attempt_at <= ?1 ORDER BY id LIMIT ?2")?;
            let v = st.query_map(params![iso(now), BATCH_SIZE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<rusqlite::Result<_>>()?;
            v
        };
        if rows.is_empty() {
            return Ok(());
        }
        let mut events = Vec::new();
        let mut sent: Vec<(i64, uuid::Uuid, String, i64)> = Vec::new();
        for (id, u, ev, props, ts, attempts) in rows {
            let parsed: Value = serde_json::from_str(&props).unwrap_or(Value::Null);
            let uid = uuid::Uuid::parse_str(&u).ok();
            let tsp = DateTime::parse_from_rfc3339(&ts).ok();
            let (Some(uid), Some(tsp), Ok(())) = (uid, tsp, validate(&ev, &parsed)) else {
                self.conn().execute("DELETE FROM queue WHERE id=?1", [id])?;
                rep.dropped += 1;
                continue;
            };
            let mut e = posthog::Event::new(ev.clone(), distinct.clone());
            for (k, v) in parsed.as_object().unwrap() {
                let _ = e.insert_prop(k.clone(), v.clone());
            }
            let _ = e.set_timestamp(tsp);
            e.set_uuid(uid);
            events.push(e);
            sent.push((id, uid, ev, attempts));
        }
        if events.is_empty() {
            return Ok(());
        }
        rep.attempted = events.len();
        let Some(client) = self.client().await else {
            return Ok(());
        };
        let result = client.capture_batch_immediate(events, false).await;
        // The user may have opted out while the request was in flight; the queue
        // is already empty then and the updates below are no-ops.
        let c = self.conn();
        match result {
            Ok(summary) => {
                let results = summary.event_results();
                for (id, uid, ev, attempts) in sent {
                    let status = results.get(&uid).map(|r| &r.result);
                    match status {
                        Some(posthog::EventStatus::Retry) => {
                            rep.retrying += 1;
                            backoff(&c, id, attempts, now)?;
                        }
                        Some(posthog::EventStatus::Drop) => {
                            rep.dropped += 1;
                            c.execute("DELETE FROM queue WHERE id=?1", [id])?;
                        }
                        _ => {
                            rep.delivered += 1;
                            c.execute("DELETE FROM queue WHERE id=?1", [id])?;
                            if ev == "app_first_open" {
                                c.execute("INSERT OR REPLACE INTO state(key,value) VALUES('first_open_delivered',?1)", [iso(now)])?;
                            }
                        }
                    }
                }
            }
            Err(e) => {
                log::info!("analytics: delivery failed, will retry later: {e}");
                rep.error = Some(e.to_string());
                for (id, _, _, attempts) in sent {
                    rep.retrying += 1;
                    backoff(&c, id, attempts, now)?;
                }
            }
        }
        Ok(())
    }
}

/// SDK bookkeeping properties that may accompany our own: the library name and
/// version, and the instruction not to derive a location from the IP address.
pub const SDK_PROPERTIES: &[&str] = &["$lib", "$lib_version", "$lib_version__major", "$lib_version__minor", "$lib_version__patch", "$geoip_disable"];

fn sdk_property_allowed(k: &str) -> bool {
    SDK_PROPERTIES.contains(&k)
}

fn backoff(c: &Connection, id: i64, attempts: i64, now: DateTime<Utc>) -> Result<()> {
    let n = attempts + 1;
    let minutes = (1i64 << n.min(9)).min(360); // 2, 4, 8 … minutes, at most 6 h
    c.execute("UPDATE queue SET attempts=?2, next_attempt_at=?3 WHERE id=?1", params![id, n, iso(now + Duration::minutes(minutes))])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::new(Some("phc_testkey123".into()), None, "1.1.0")
    }
    fn t0() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z").unwrap().with_timezone(&Utc)
    }
    fn events(t: &Telemetry) -> Vec<String> {
        let c = t.conn();
        let mut st = c.prepare("SELECT event FROM queue ORDER BY id").unwrap();
        let v = st.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<Vec<String>>>().unwrap();
        v
    }

    #[test]
    fn only_project_keys_are_accepted() {
        assert!(Config::new(Some("phc_abcdef123".into()), None, "1.0.0").available());
        assert!(!Config::new(Some("phx_personalkey".into()), None, "1.0.0").available());
        assert!(!Config::new(Some("phs_secretkey12".into()), None, "1.0.0").available());
        assert!(!Config::new(None, None, "1.0.0").available());
        assert_eq!(Config::new(None, Some("ftp://x".into()), "1").host, DEFAULT_HOST);
        assert_eq!(Config::new(None, Some("https://eu.i.posthog.com/".into()), "1").host, "https://eu.i.posthog.com");
    }

    #[test]
    fn on_by_default_and_nothing_once_turned_off() {
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.on_startup(t0()).unwrap();
        let st = t.status().unwrap();
        assert_eq!(st["consent"], "unset");
        assert_eq!(st["enabled"], true);
        assert_eq!(events(&t), vec!["app_first_open"]);
        assert_eq!(t.record_activity(t0(), true).unwrap()["counted"], true);
        // Turned off: nothing is queued, and not even local activity state is written.
        t.set_consent(false, t0()).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
        assert_eq!(t.record_activity(t0() + Duration::hours(1), true).unwrap()["counted"], false);
        assert!(!t.enqueue_at("app_session_started", json!({}), t0()).unwrap());
        t.track_training_completed("topic", Some(60));
        t.track_contest_completed("virtual", Some(120));
        t.on_startup(t0() + Duration::days(1)).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
        assert!(t.get("last_activity_at").unwrap().is_none());
    }

    #[test]
    fn without_a_project_key_consent_does_not_enable_collection() {
        let t = Telemetry::in_memory(Config::new(None, None, "1.1.0")).unwrap();
        t.set_consent(true, t0()).unwrap();
        assert_eq!(t.status().unwrap()["enabled"], false);
        assert_eq!(t.queue_len().unwrap(), 0);
    }

    #[test]
    fn validation_rejects_anything_outside_the_allowlist() {
        let ok = json!({"app_version": "1.1.0", "os": "windows", "session_type": "topic", "duration_bucket": "1-2h"});
        assert!(validate("training_session_completed", &ok).is_ok());
        assert!(validate("page_view", &json!({"app_version": "1.1.0", "os": "windows"})).is_err());
        assert!(validate("$pageview", &json!({"app_version": "1.1.0", "os": "windows"})).is_err());
        assert!(validate("$exception", &json!({"app_version": "1.1.0", "os": "windows"})).is_err());
        let mut extra = ok.clone();
        extra["problem_id"] = json!(42);
        assert!(validate("training_session_completed", &extra).is_err());
        let mut handle = ok.clone();
        handle["handle"] = json!("tourist");
        assert!(validate("training_session_completed", &handle).is_err());
        let mut title = ok.clone();
        title["session_type"] = json!("Graphs with my friend");
        assert!(validate("training_session_completed", &title).is_err());
        let mut exact = ok.clone();
        exact["duration_bucket"] = json!("73 minutes");
        assert!(validate("training_session_completed", &exact).is_err());
        assert!(validate("app_updated", &json!({"app_version": "1.1.0", "os": "windows", "previous_version": "C:\\Users\\me"})).is_err());
        assert!(validate("app_updated", &json!({"app_version": "1.1.0", "os": "windows", "previous_version": "1.0.0"})).is_ok());
        assert!(validate("contest_session_completed", &json!({"app_version": "1.1.0", "os": "windows", "contest_kind": "live", "duration_bucket": "2-3h"})).is_ok());
        assert!(validate("app_session_started", &json!({"app_version": "1.1.0", "os": "windows", "url": "https://codeforces.com"})).is_err());
        // Enqueueing an invalid event fails instead of storing it.
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.set_consent(true, t0()).unwrap();
        assert!(t.enqueue_at("training_session_completed", json!({"session_type": "secret", "duration_bucket": "1-2h"}), t0()).is_err());
        assert!(t.enqueue_at("custom_event", json!({}), t0()).is_err());
    }

    #[test]
    fn duration_buckets_are_coarse() {
        assert_eq!(duration_bucket(None), "unknown");
        assert_eq!(duration_bucket(Some(5)), "<15m");
        assert_eq!(duration_bucket(Some(45)), "30-60m");
        assert_eq!(duration_bucket(Some(73)), "1-2h");
        assert_eq!(duration_bucket(Some(299)), "3-5h");
        assert_eq!(duration_bucket(Some(600)), "5h+");
    }

    #[test]
    fn first_open_is_queued_once() {
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.on_startup(t0()).unwrap();
        t.set_consent(true, t0() + Duration::days(2)).unwrap();
        t.set_consent(true, t0() + Duration::days(3)).unwrap();
        t.on_startup(t0() + Duration::days(4)).unwrap();
        assert_eq!(events(&t), vec!["app_first_open"]);
        // It carries the time the installation was first opened.
        let ts: String = t.conn().query_row("SELECT ts FROM queue", [], |r| r.get(0)).unwrap();
        assert_eq!(ts, "2026-12-01T10:00:00Z");
        // Opt-out deletes it; opting in again re-queues it with the same UUID.
        let u1: String = t.conn().query_row("SELECT uuid FROM queue", [], |r| r.get(0)).unwrap();
        t.set_consent(false, t0()).unwrap();
        t.set_consent(true, t0()).unwrap();
        let u2: String = t.conn().query_row("SELECT uuid FROM queue", [], |r| r.get(0)).unwrap();
        assert_eq!(u1, u2);
        // Once delivered it is never queued again.
        t.set("first_open_delivered", "x").unwrap();
        t.clear_queue().unwrap();
        t.set_consent(true, t0()).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
    }

    #[test]
    fn active_sessions_use_a_30_minute_gap() {
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.set_consent(true, t0()).unwrap();
        t.clear_queue().unwrap();
        let at = |m: i64| t0() + Duration::minutes(m);
        assert_eq!(t.record_activity(at(0), true).unwrap()["new_session"], true);
        // Continuous use with pings every few minutes is one session.
        for m in [1, 5, 20, 45, 70] {
            assert_eq!(t.record_activity(at(m), true).unwrap()["new_session"], false, "minute {m}");
        }
        // 29 minutes idle: same session. 30 minutes idle: new session.
        assert_eq!(t.record_activity(at(99), true).unwrap()["new_session"], false);
        assert_eq!(t.record_activity(at(129), true).unwrap()["new_session"], true);
        assert_eq!(events(&t), vec!["app_session_started", "app_session_started"]);
    }

    #[test]
    fn background_and_tray_time_is_never_counted() {
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.set_consent(true, t0()).unwrap();
        t.clear_queue().unwrap();
        // Hours in the tray with the background loop running: nothing.
        for m in (0..600).step_by(10) {
            assert_eq!(t.record_activity(t0() + Duration::minutes(m), false).unwrap()["counted"], false);
        }
        assert_eq!(t.queue_len().unwrap(), 0);
        // Background pings do not keep a session alive either.
        t.record_activity(t0() + Duration::minutes(600), true).unwrap();
        assert_eq!(t.record_activity(t0() + Duration::minutes(625), true).unwrap()["new_session"], false);
        // 25 min after the last real interaction the app sits in the tray; a
        // background ping at +50 must not extend the session, so +60 is new.
        t.record_activity(t0() + Duration::minutes(650), false).unwrap();
        assert_eq!(t.record_activity(t0() + Duration::minutes(660), true).unwrap()["new_session"], true);
        assert_eq!(t.queue_len().unwrap(), 2);
    }

    #[test]
    fn opting_out_clears_the_queue_and_stops_events() {
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.set_consent(true, t0()).unwrap();
        t.record_activity(t0(), true).unwrap();
        t.track_training_completed("mixed", Some(90));
        assert_eq!(t.queue_len().unwrap(), 3);
        t.set_consent(false, t0()).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
        t.record_activity(t0() + Duration::hours(2), true).unwrap();
        t.track_training_completed("mixed", Some(90));
        t.on_startup(t0()).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
        assert_eq!(t.status().unwrap()["consent"], "denied");
    }

    #[test]
    fn the_queue_is_bounded() {
        let t = Telemetry::in_memory(cfg()).unwrap();
        t.set_consent(true, t0()).unwrap();
        for _ in 0..(QUEUE_CAP + 50) {
            t.track_training_completed("topic", Some(30));
        }
        assert_eq!(t.queue_len().unwrap(), QUEUE_CAP);
        // Old events expire.
        t.prune(Utc::now() + Duration::days(QUEUE_MAX_AGE_DAYS + 1)).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
    }

    #[test]
    fn version_change_queues_app_updated_only_when_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("telemetry.db");
        let t = Telemetry::open(&p, Config::new(Some("phc_testkey123".into()), None, "1.0.0")).unwrap();
        t.on_startup(t0()).unwrap();
        let id = t.installation_id().unwrap();
        t.set("first_open_delivered", "x").unwrap();
        t.set_consent(false, t0()).unwrap();
        drop(t);
        // Update while turned off: recorded locally, nothing queued.
        let t = Telemetry::open(&p, Config::new(Some("phc_testkey123".into()), None, "1.0.1")).unwrap();
        t.on_startup(t0()).unwrap();
        assert_eq!(t.queue_len().unwrap(), 0);
        t.set_consent(true, t0()).unwrap();
        t.clear_queue().unwrap();
        drop(t);
        let t = Telemetry::open(&p, Config::new(Some("phc_testkey123".into()), None, "1.1.0")).unwrap();
        t.on_startup(t0()).unwrap();
        assert_eq!(events(&t), vec!["app_updated"]);
        let props: String = t.conn().query_row("SELECT props FROM queue", [], |r| r.get(0)).unwrap();
        assert!(props.contains("\"previous_version\":\"1.0.1\""));
        // Same install ID across restarts and updates.
        assert_eq!(t.installation_id().unwrap(), id);
        assert!(uuid::Uuid::parse_str(&id).is_ok());
    }
}
