//! Shared HTTP client: per-host rate limiting, retry with exponential backoff,
//! conditional-request caching (ETag / Last-Modified) stored in SQLite.

use crate::db::Db;
use crate::error::{CoachError, Result};
use reqwest::{header, StatusCode};
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const USER_AGENT: &str = "CPCoach/1.0 (personal competitive programming training app; low-frequency metadata sync)";

#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    db: Db,
    last_request: Arc<Mutex<HashMap<String, Instant>>>,
    /// Optional base override used by tests (maps host -> replacement base url).
    overrides: Arc<std::sync::RwLock<HashMap<String, String>>>,
}

#[derive(Debug, Clone)]
pub struct FetchOpts {
    /// Minimum spacing between requests to the same host.
    pub min_interval: Duration,
    pub max_retries: u32,
    /// Serve from cache without any request if younger than this.
    pub cache_ttl: Option<Duration>,
    pub use_conditional: bool,
    pub timeout: Duration,
}

impl Default for FetchOpts {
    fn default() -> Self {
        FetchOpts {
            min_interval: Duration::from_millis(1500),
            max_retries: 3,
            cache_ttl: None,
            use_conditional: true,
            timeout: Duration::from_secs(45),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Fetched {
    pub body: String,
    pub from_cache: bool,
    pub not_modified: bool,
    pub attempts: u32,
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("").to_lowercase()
}

impl Http {
    pub fn new(db: Db) -> Result<Http> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .gzip(true)
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| CoachError::Http(e.to_string()))?;
        Ok(Http {
            client,
            db,
            last_request: Arc::new(Mutex::new(HashMap::new())),
            overrides: Arc::new(std::sync::RwLock::new(HashMap::new())),
        })
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    /// Redirect requests for `host` to `base` (testing only).
    pub fn set_override(&self, host: &str, base: &str) {
        self.overrides.write().unwrap().insert(host.to_string(), base.trim_end_matches('/').to_string());
    }

    /// The URL a request for `url` actually goes to (honours test overrides).
    pub fn resolve(&self, url: &str) -> String {
        self.rewrite(url)
    }

    fn rewrite(&self, url: &str) -> String {
        let h = host_of(url);
        if let Some(base) = self.overrides.read().unwrap().get(&h) {
            let rest = url.split("://").nth(1).unwrap_or(url);
            let path = &rest[rest.find('/').unwrap_or(rest.len())..];
            return format!("{base}{path}");
        }
        url.to_string()
    }

    async fn throttle(&self, host: &str, min_interval: Duration) {
        loop {
            let wait = {
                let mut map = self.last_request.lock().await;
                let now = Instant::now();
                match map.get(host) {
                    Some(t) if now.duration_since(*t) < min_interval => Some(min_interval - now.duration_since(*t)),
                    _ => {
                        map.insert(host.to_string(), now);
                        None
                    }
                }
            };
            match wait {
                Some(w) => tokio::time::sleep(w).await,
                None => return,
            }
        }
    }

    fn cache_get(&self, url: &str) -> Option<(Option<String>, Option<String>, String, String)> {
        let c = self.db.conn();
        c.query_row(
            "SELECT etag,last_modified,fetched_at,body FROM http_cache WHERE url=?1",
            [url],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .ok()
        .flatten()
    }

    fn cache_put(&self, url: &str, etag: Option<&str>, lm: Option<&str>, body: &str) {
        let c = self.db.conn();
        let _ = c.execute(
            "INSERT INTO http_cache(url,etag,last_modified,fetched_at,body) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(url) DO UPDATE SET etag=excluded.etag,last_modified=excluded.last_modified,fetched_at=excluded.fetched_at,body=excluded.body",
            params![url, etag, lm, crate::time::now_iso(), body],
        );
    }

    fn cache_touch(&self, url: &str) {
        let c = self.db.conn();
        let _ = c.execute("UPDATE http_cache SET fetched_at=?2 WHERE url=?1", params![url, crate::time::now_iso()]);
    }

    /// GET text with caching, throttling and retries.
    pub async fn get_text(&self, url: &str, opts: &FetchOpts) -> Result<Fetched> {
        let cached = self.cache_get(url);
        if let (Some(ttl), Some((_, _, fetched_at, body))) = (opts.cache_ttl, cached.as_ref()) {
            if let Some(t) = crate::time::parse(fetched_at) {
                if (crate::time::now() - t).to_std().unwrap_or(Duration::MAX) < ttl {
                    return Ok(Fetched { body: body.clone(), from_cache: true, not_modified: true, attempts: 0 });
                }
            }
        }
        let real = self.rewrite(url);
        let host = host_of(&real);
        let mut attempt = 0u32;
        let mut backoff = Duration::from_millis(1000);
        loop {
            attempt += 1;
            self.throttle(&host, opts.min_interval).await;
            let mut req = self.client.get(&real).timeout(opts.timeout);
            if opts.use_conditional {
                if let Some((etag, lm, _, _)) = cached.as_ref() {
                    if let Some(e) = etag {
                        req = req.header(header::IF_NONE_MATCH, e);
                    }
                    if let Some(l) = lm {
                        req = req.header(header::IF_MODIFIED_SINCE, l);
                    }
                }
            }
            let res = req.send().await;
            let retryable_err: String;
            match res {
                Ok(resp) => {
                    let status = resp.status();
                    if status == StatusCode::NOT_MODIFIED {
                        if let Some((_, _, _, body)) = cached {
                            self.cache_touch(url);
                            return Ok(Fetched { body, from_cache: true, not_modified: true, attempts: attempt });
                        }
                    }
                    if status.is_success() {
                        let etag = resp.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).map(String::from);
                        let lm = resp.headers().get(header::LAST_MODIFIED).and_then(|v| v.to_str().ok()).map(String::from);
                        let body = resp.text().await.map_err(|e| CoachError::Http(e.to_string()))?;
                        if opts.use_conditional || opts.cache_ttl.is_some() {
                            self.cache_put(url, etag.as_deref(), lm.as_deref(), &body);
                        }
                        return Ok(Fetched { body, from_cache: false, not_modified: false, attempts: attempt });
                    }
                    let retry_after = resp
                        .headers()
                        .get(header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok());
                    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                        retryable_err = format!("HTTP {status}");
                        if let Some(s) = retry_after {
                            backoff = backoff.max(Duration::from_secs(s.min(120)));
                        }
                    } else {
                        return Err(CoachError::Http(format!("HTTP {status} for {url}")));
                    }
                }
                Err(e) => {
                    retryable_err = e.to_string();
                }
            }
            if attempt > opts.max_retries {
                return Err(CoachError::Http(format!("{retryable_err} (after {attempt} attempts) for {url}")));
            }
            log::warn!("retrying {url} after error: {retryable_err} (attempt {attempt})");
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(60));
        }
    }

    pub async fn get_json(&self, url: &str, opts: &FetchOpts) -> Result<(serde_json::Value, Fetched)> {
        let f = self.get_text(url, opts).await?;
        let v: serde_json::Value = serde_json::from_str(&f.body)
            .map_err(|e| CoachError::Http(format!("invalid JSON from {url}: {e}")))?;
        Ok((v, f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_parse() {
        assert_eq!(host_of("https://codeforces.com/api/x?y=1"), "codeforces.com");
        assert_eq!(host_of("http://127.0.0.1:9999/a"), "127.0.0.1:9999");
    }
}
