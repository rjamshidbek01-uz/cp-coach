//! Platform source adapters. Every adapter is independent: a failure in one
//! is recorded in its own sync state and never affects the others.

pub mod atcoder;
pub mod codechef;
pub mod codeforces;
pub mod cses;
pub mod dmoj;
pub mod html;
pub mod kattis;
pub mod ojuz;
pub mod robocontest;
pub mod timus;
pub mod url_import;
pub mod usaco;
pub mod clist;

use crate::http::Http;
use crate::problems::ProblemRecord;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContestRecord {
    pub platform: String,
    pub external_id: String,
    pub name: String,
    pub start_time: Option<String>,
    pub duration_sec: Option<i64>,
    pub registration_deadline: Option<String>,
    pub url: Option<String>,
    pub contest_type: Option<String>,
    pub eligibility: Option<String>,
    pub is_online: bool,
    /// true when the data came from the platform itself
    pub verified: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SubmissionRecord {
    pub platform: String,
    pub external_id: String,
    /// platform problem id, matching problems.external_id
    pub problem_key: String,
    /// AC, WA, TLE, RE, MLE, CE, OTHER
    pub verdict: String,
    pub submitted_at: String,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SyncOutput {
    pub problems: Vec<ProblemRecord>,
    pub contests: Vec<ContestRecord>,
    pub submissions: Vec<SubmissionRecord>,
    /// (platform, rating, time, contest name)
    pub ratings: Vec<(String, i64, String, String)>,
    pub failed_requests: u32,
    pub cursor: Option<Value>,
    pub notes: Vec<String>,
}

pub struct SyncCtx<'a> {
    pub http: &'a Http,
    pub cursor: Option<Value>,
    pub profile: Value,
}

impl<'a> SyncCtx<'a> {
    pub fn handle(&self, key: &str) -> Option<String> {
        self.profile[key].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Cap {
    Yes,
    Partial,
    No,
    Manual,
}

#[derive(Debug, Clone, Serialize)]
pub struct Capabilities {
    pub catalogue: Cap,
    pub metadata: Cap,
    pub contests: Cap,
    pub statements: Cap,
    pub submissions: Cap,
    pub solved_status: Cap,
    pub incremental: Cap,
    pub url_import: Cap,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub homepage: &'static str,
    pub access_method: &'static str,
    pub syncable: bool,
    pub default_interval_hours: i64,
    pub requires: Option<&'static str>,
    pub capabilities: Capabilities,
    pub notes: &'static str,
}

use Cap::*;

pub fn registry() -> Vec<SourceInfo> {
    vec![
        SourceInfo {
            id: "codeforces", name: "Codeforces", homepage: "https://codeforces.com",
            access_method: "Official public API (api/problemset.problems, contest.list, user.status, user.rating)",
            syncable: true, default_interval_hours: 12, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Yes, contests: Yes, statements: No, submissions: Yes, solved_status: Yes, incremental: Yes, url_import: Yes },
            notes: "Submissions and rating history need your Codeforces handle in Settings. Statements are not downloaded; problems open on codeforces.com.",
        },
        SourceInfo {
            id: "atcoder", name: "AtCoder", homepage: "https://atcoder.jp",
            access_method: "AtCoder Problems public dataset (kenkoooo.com) + public contests page for upcoming contests",
            syncable: true, default_interval_hours: 24, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: Yes, statements: No, submissions: Yes, solved_status: Yes, incremental: Yes, url_import: Yes },
            notes: "Difficulty comes from AtCoder Problems' estimates (not official). No topic tags exist for AtCoder problems. Submissions need your AtCoder handle.",
        },
        SourceInfo {
            id: "cses", name: "CSES Problem Set", homepage: "https://cses.fi/problemset/",
            access_method: "Public problem set page (single request)",
            syncable: true, default_interval_hours: 168, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: No, statements: No, submissions: No, solved_status: Manual, incremental: Yes, url_import: Yes },
            notes: "Section names are used as topics. CSES has no public submission API, so mark solves manually.",
        },
        SourceInfo {
            id: "usaco", name: "USACO", homepage: "https://usaco.org",
            access_method: "Public contest results pages (one request per contest, cached; past contests never re-fetched)",
            syncable: true, default_interval_hours: 168, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: Partial, statements: No, submissions: No, solved_status: Manual, incremental: Yes, url_import: Yes },
            notes: "Division (Bronze–Platinum) is stored. USACO publishes no machine-readable schedule: upcoming USACO contests must be added manually and are labelled unverified.",
        },
        SourceInfo {
            id: "dmoj", name: "DMOJ", homepage: "https://dmoj.ca",
            access_method: "Official public API v2 (problems, contests, user)",
            syncable: true, default_interval_hours: 48, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Yes, contests: Yes, statements: No, submissions: Partial, solved_status: Yes, incremental: Yes, url_import: Yes },
            notes: "Solved problems come from your public DMOJ profile (needs DMOJ handle). Individual wrong verdicts are not imported.",
        },
        SourceInfo {
            id: "oj.uz", name: "oj.uz", homepage: "https://oj.uz",
            access_method: "Public problem list pages (paged, incremental)",
            syncable: true, default_interval_hours: 168, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: No, statements: No, submissions: No, solved_status: Manual, incremental: Yes, url_import: Yes },
            notes: "Olympiad archive (IOI, APIO, JOI, BOI, CEOI…). Difficulty is a coarse estimate from the olympiad name.",
        },
        SourceInfo {
            id: "robocontest", name: "RoboContest", homepage: "https://robocontest.uz",
            access_method: "Public task and contest list pages (embedded page JSON)",
            syncable: true, default_interval_hours: 24, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: Yes, statements: No, submissions: No, solved_status: Manual, incremental: Yes, url_import: Yes },
            notes: "Uzbek judge; hosts IOI selection mirrors. Solution links are never fetched. Solved status is manual.",
        },
        SourceInfo {
            id: "codechef", name: "CodeChef", homepage: "https://www.codechef.com",
            access_method: "Public list endpoints used by the CodeChef website (contests, practice problems)",
            syncable: true, default_interval_hours: 24, requires: None,
            capabilities: Capabilities { catalogue: Partial, metadata: Partial, contests: Yes, statements: No, submissions: No, solved_status: Manual, incremental: Partial, url_import: Yes },
            notes: "Practice catalogue is limited to rated problems within a sensible difficulty range to keep requests low.",
        },
        SourceInfo {
            id: "kattis", name: "Kattis", homepage: "https://open.kattis.com",
            access_method: "Public problem list pages (paged)",
            syncable: true, default_interval_hours: 168, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: No, statements: No, submissions: No, solved_status: Manual, incremental: Partial, url_import: Yes },
            notes: "Kattis difficulty (1–10) is stored separately from other scales.",
        },
        SourceInfo {
            id: "timus", name: "Timus Online Judge", homepage: "https://acm.timus.ru",
            access_method: "Public problem set page (single request)",
            syncable: true, default_interval_hours: 336, requires: None,
            capabilities: Capabilities { catalogue: Yes, metadata: Partial, contests: No, statements: No, submissions: No, solved_status: Manual, incremental: Yes, url_import: Yes },
            notes: "Timus difficulty numbers are stored as-is.",
        },
        SourceInfo {
            id: "clist", name: "CLIST (multi-platform contest calendar)", homepage: "https://clist.by",
            access_method: "Official API v4 — requires your own free CLIST username and API key",
            syncable: true, default_interval_hours: 12, requires: Some("CLIST username + API key (Settings → Sources)"),
            capabilities: Capabilities { catalogue: No, metadata: No, contests: Yes, statements: No, submissions: No, solved_status: No, incremental: Yes, url_import: No },
            notes: "Optional. Adds verified upcoming contests from many other judges (e.g. Toph, LeetCode, Kotlin Heroes, ICPC-style judges).",
        },
        SourceInfo {
            id: "spoj", name: "SPOJ", homepage: "https://www.spoj.com",
            access_method: "Manual import only",
            syncable: false, default_interval_hours: 0, requires: None,
            capabilities: Capabilities { catalogue: Manual, metadata: Manual, contests: No, statements: No, submissions: No, solved_status: Manual, incremental: No, url_import: Partial },
            notes: "SPOJ is protected by a browser challenge (Cloudflare). The app does not bypass it: import SPOJ problems by URL or CSV (the problem code is used as the name until you edit it).",
        },
        SourceInfo {
            id: "electicode", name: "Electicode", homepage: "https://electicode.tj",
            access_method: "Manual import only",
            syncable: false, default_interval_hours: 0, requires: None,
            capabilities: Capabilities { catalogue: Manual, metadata: Manual, contests: Manual, statements: No, submissions: No, solved_status: Manual, incremental: No, url_import: Partial },
            notes: "No public catalogue API or server-rendered list was found (the problem list is loaded client-side). Import by URL (title read from the page) or CSV; add contests manually.",
        },
        SourceInfo {
            id: "polygon", name: "Polygon / Codeforces Gym", homepage: "https://polygon.codeforces.com",
            access_method: "Manual import only",
            syncable: false, default_interval_hours: 0, requires: None,
            capabilities: Capabilities { catalogue: No, metadata: Manual, contests: No, statements: No, submissions: No, solved_status: Manual, incremental: No, url_import: Yes },
            notes: "Polygon has no public problem catalogue. Public archives built with Polygon (Codeforces Gym) can be imported by URL.",
        },
    ]
}

pub fn info(id: &str) -> Option<SourceInfo> {
    registry().into_iter().find(|s| s.id == id)
}

pub async fn run_adapter(id: &str, ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    match id {
        "codeforces" => codeforces::sync(ctx).await,
        "atcoder" => atcoder::sync(ctx).await,
        "cses" => cses::sync(ctx).await,
        "usaco" => usaco::sync(ctx).await,
        "dmoj" => dmoj::sync(ctx).await,
        "oj.uz" => ojuz::sync(ctx).await,
        "robocontest" => robocontest::sync(ctx).await,
        "codechef" => codechef::sync(ctx).await,
        "kattis" => kattis::sync(ctx).await,
        "timus" => timus::sync(ctx).await,
        "clist" => clist::sync(ctx).await,
        other => Err(crate::error::CoachError::Invalid(format!("source '{other}' cannot be synchronised"))),
    }
}

pub fn capability_matrix() -> Value {
    json!(registry())
}

/// Normalise verdict strings from different judges.
pub fn norm_verdict(v: &str) -> String {
    let u = v.to_uppercase();
    match u.as_str() {
        "OK" | "AC" | "ACCEPTED" => "AC",
        "WRONG_ANSWER" | "WA" => "WA",
        "TIME_LIMIT_EXCEEDED" | "TLE" | "IDLENESS_LIMIT_EXCEEDED" => "TLE",
        "RUNTIME_ERROR" | "RE" | "IR" | "RTE" => "RE",
        "MEMORY_LIMIT_EXCEEDED" | "MLE" => "MLE",
        "COMPILATION_ERROR" | "CE" => "CE",
        "PARTIAL" | "PA" => "PARTIAL",
        _ => "OTHER",
    }
    .to_string()
}
