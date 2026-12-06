//! CP Coach core: database, source adapters, engines and the command API.
//! Has no dependency on Tauri so it can be unit-tested and served to a
//! browser test harness by `coach-devserver`.

pub mod ai;
pub mod analytics;
pub mod api;
pub mod dashboard;
pub mod contests;
pub mod data;
pub mod focus;
pub mod graph;
pub mod notebook;
pub mod notify;
pub mod recommend;
pub mod sessions;
pub mod tasks;
pub mod timetable;
pub mod db;
pub mod error;
pub mod http;
pub mod problems;
pub mod secrets;
pub mod settings;
pub mod sources;
pub mod srs;
pub mod sync;
pub mod taxonomy;
pub mod telemetry;
pub mod time;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use error::{CoachError, Result};

/// Delivers a native notification. Implemented by the desktop shell.
pub trait Notifier: Send + Sync {
    fn notify(&self, title: &str, body: &str) -> bool;
}

pub struct NullNotifier;
impl Notifier for NullNotifier {
    fn notify(&self, title: &str, body: &str) -> bool {
        log::info!("notification (no notifier attached): {title}: {body}");
        true
    }
}

#[derive(Clone)]
pub struct Core {
    pub db: db::Db,
    pub http: http::Http,
    pub notifier: Arc<dyn Notifier>,
    pub data_dir: PathBuf,
    /// Opt-in analytics; its state lives in `telemetry.db`, outside exports and backups.
    pub telemetry: telemetry::Telemetry,
    locks: Arc<std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

impl Core {
    pub fn open(data_dir: &Path, notifier: Arc<dyn Notifier>) -> Result<Core> {
        Self::open_with(data_dir, notifier, telemetry::Config::from_env(env!("CARGO_PKG_VERSION")))
    }

    pub fn open_with(data_dir: &Path, notifier: Arc<dyn Notifier>, telemetry_cfg: telemetry::Config) -> Result<Core> {
        std::fs::create_dir_all(data_dir)?;
        let db = db::Db::open(&data_dir.join("coach.db"))?;
        // Analytics must never stop the app from starting: if its file cannot be
        // opened, run with analytics unavailable.
        let tel = match telemetry::Telemetry::open(&data_dir.join("telemetry.db"), telemetry_cfg.clone()) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("analytics disabled: cannot open telemetry.db: {e}");
                telemetry::Telemetry::in_memory(telemetry::Config::new(None, None, &telemetry_cfg.app_version))?
            }
        };
        Self::with_db(db, data_dir, notifier, tel)
    }

    /// In-memory core for tests. Analytics have no project key, so nothing can be sent.
    pub fn in_memory() -> Result<Core> {
        let dir = std::env::temp_dir().join("cp-coach-test");
        let tel = telemetry::Telemetry::in_memory(telemetry::Config::new(None, None, env!("CARGO_PKG_VERSION")))?;
        Self::with_db(db::Db::open_in_memory()?, &dir, Arc::new(NullNotifier), tel)
    }

    fn with_db(db: db::Db, data_dir: &Path, notifier: Arc<dyn Notifier>, telemetry: telemetry::Telemetry) -> Result<Core> {
        taxonomy::seed(&db)?;
        sync::ensure_state_rows(&db)?;
        let http = http::Http::new(db.clone())?;
        Ok(Core { db, http, notifier, data_dir: data_dir.to_path_buf(), telemetry, locks: Arc::new(std::sync::Mutex::new(HashMap::new())) })
    }

    pub fn source_lock(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut m = self.locks.lock().unwrap();
        m.entry(id.to_string()).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone()
    }
}
