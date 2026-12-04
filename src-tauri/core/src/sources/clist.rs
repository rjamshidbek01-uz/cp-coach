//! Optional CLIST integration for contests on many other judges.
//! Requires the user's own CLIST username + API key, stored in the OS credential store.

use super::{ContestRecord, SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use serde_json::Value;
use std::time::Duration;

/// Platforms already covered by dedicated adapters (skip to avoid duplicates).
const COVERED: &[&str] = &["codeforces.com", "atcoder.jp", "codechef.com", "dmoj.ca", "usaco.org", "robocontest.uz"];

pub fn parse(v: &Value) -> Vec<ContestRecord> {
    v["objects"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let host = c["host"].as_str().or(c["resource"].as_str()).unwrap_or("").to_string();
            if COVERED.iter().any(|h| host.contains(h)) {
                return None;
            }
            let start = c["start"].as_str().and_then(|s| crate::time::parse(&format!("{s}Z")).or_else(|| crate::time::parse(s)))?;
            Some(ContestRecord {
                platform: format!("clist:{host}"),
                external_id: c["id"].as_i64()?.to_string(),
                name: c["event"].as_str()?.to_string(),
                start_time: Some(crate::time::iso(start)),
                duration_sec: c["duration"].as_i64(),
                url: c["href"].as_str().map(String::from),
                contest_type: Some(host),
                registration_deadline: None,
                eligibility: None,
                is_online: true,
                verified: true,
            })
        })
        .collect()
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let Some((user, key)) = crate::secrets::clist_credentials() else {
        return Err(CoachError::NeedsConfig("CLIST username and API key are not set".into()));
    };
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S");
    let url = format!(
        "https://clist.by/api/v4/contest/?upcoming=true&start__gte={now}&order_by=start&limit=200&format=json&username={user}&api_key={key}"
    );
    let (v, _) = ctx
        .http
        .get_json(&url, &FetchOpts { min_interval: Duration::from_secs(5), use_conditional: false, ..Default::default() })
        .await
        .map_err(|e| CoachError::Http(e.to_string().replace(&key, "***")))?;
    Ok(SyncOutput { contests: parse(&v), ..Default::default() })
}
