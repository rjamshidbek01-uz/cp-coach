//! Secrets live in the OS credential store (Windows Credential Manager on
//! Windows). They are never written to the database, logs or frontend.
//! `GROQ_API_KEY` in the environment is honoured as an alternative.

use crate::error::{CoachError, Result};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::sync::Mutex;

const SERVICE: &str = "cp-coach";

/// Process-local fallback used only when no OS credential store is available
/// (e.g. headless Linux test containers). Not persisted.
static FALLBACK: Lazy<Mutex<HashMap<String, String>>> = Lazy::new(|| Mutex::new(HashMap::new()));

pub fn get(name: &str) -> Option<String> {
    if let Ok(e) = keyring::Entry::new(SERVICE, name) {
        if let Ok(v) = e.get_password() {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    FALLBACK.lock().ok()?.get(name).cloned()
}

/// Returns "os_credential_store" or "session_memory".
pub fn set(name: &str, value: &str) -> Result<&'static str> {
    if value.trim().is_empty() {
        return Err(CoachError::Invalid("empty secret".into()));
    }
    let stored = keyring::Entry::new(SERVICE, name).and_then(|e| e.set_password(value.trim()));
    // Verify the store really persisted it (some backends silently no-op).
    if stored.is_ok() && get_os(name).as_deref() == Some(value.trim()) {
        return Ok("os_credential_store");
    }
    log::warn!("OS credential store unavailable; keeping secret '{name}' in memory for this session only");
    FALLBACK.lock().unwrap().insert(name.to_string(), value.trim().to_string());
    Ok("session_memory")
}

fn get_os(name: &str) -> Option<String> {
    keyring::Entry::new(SERVICE, name).ok()?.get_password().ok()
}

pub fn delete(name: &str) {
    if let Ok(e) = keyring::Entry::new(SERVICE, name) {
        let _ = e.delete_credential();
    }
    FALLBACK.lock().unwrap().remove(name);
}

/// (key, where it came from)
pub fn groq_key() -> Option<(String, &'static str)> {
    if let Some(k) = get("groq_api_key") {
        return Some((k, "credential_store"));
    }
    std::env::var("GROQ_API_KEY").ok().filter(|k| !k.trim().is_empty()).map(|k| (k.trim().to_string(), "environment"))
}

pub fn clist_credentials() -> Option<(String, String)> {
    Some((get("clist_username")?, get("clist_api_key")?))
}

pub fn mask(s: &str) -> String {
    if s.len() <= 8 {
        return "****".into();
    }
    format!("{}…{}", &s[..4], &s[s.len() - 4..])
}
