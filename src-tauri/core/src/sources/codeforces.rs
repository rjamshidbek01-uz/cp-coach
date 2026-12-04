use super::{norm_verdict, ContestRecord, SubmissionRecord, SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const API: &str = "https://codeforces.com/api";

fn opts() -> FetchOpts {
    // Codeforces asks clients to keep at most one call every two seconds.
    FetchOpts { min_interval: Duration::from_millis(2100), ..Default::default() }
}

fn ts(sec: i64) -> String {
    crate::time::iso(Utc.timestamp_opt(sec, 0).single().unwrap_or_else(Utc::now))
}

async fn call(ctx: &SyncCtx<'_>, path: &str) -> Result<Value> {
    let (v, _) = ctx.http.get_json(&format!("{API}/{path}"), &opts()).await?;
    if v["status"] != "OK" {
        return Err(CoachError::Http(format!(
            "Codeforces API: {}",
            v["comment"].as_str().unwrap_or("request failed")
        )));
    }
    Ok(v["result"].clone())
}

pub fn problem_key(contest_id: i64, index: &str) -> String {
    format!("{contest_id}{index}")
}

pub fn problem_url(contest_id: i64, index: &str) -> String {
    if contest_id >= 100000 {
        format!("https://codeforces.com/gym/{contest_id}/problem/{index}")
    } else {
        format!("https://codeforces.com/problemset/problem/{contest_id}/{index}")
    }
}

pub fn parse_problems(result: &Value, contests: &HashMap<i64, (String, Option<i64>)>) -> Vec<ProblemRecord> {
    let mut solved: HashMap<String, i64> = HashMap::new();
    if let Some(stats) = result["problemStatistics"].as_array() {
        for s in stats {
            if let (Some(c), Some(i)) = (s["contestId"].as_i64(), s["index"].as_str()) {
                solved.insert(problem_key(c, i), s["solvedCount"].as_i64().unwrap_or(0));
            }
        }
    }
    let mut out = vec![];
    for p in result["problems"].as_array().cloned().unwrap_or_default() {
        let (Some(cid), Some(idx), Some(name)) = (p["contestId"].as_i64(), p["index"].as_str(), p["name"].as_str()) else {
            continue;
        };
        if p["type"].as_str() == Some("QUESTION") {
            continue;
        }
        let key = problem_key(cid, idx);
        let c = contests.get(&cid);
        out.push(ProblemRecord {
            platform: "codeforces".into(),
            external_id: key.clone(),
            name: name.to_string(),
            url: problem_url(cid, idx),
            contest_id: Some(cid.to_string()),
            contest_name: c.map(|c| c.0.clone()),
            contest_date: c.and_then(|c| c.1).map(ts),
            difficulty: p["rating"].as_f64(),
            difficulty_label: p["rating"].as_i64().map(|r| r.to_string()),
            tags: p["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default(),
            popularity: solved.get(&key).copied(),
            statement_lang: Some("en".into()),
            ..Default::default()
        });
    }
    out
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    // Contest list first (needed for contest names/dates on problems).
    let mut contest_map: HashMap<i64, (String, Option<i64>)> = HashMap::new();
    match call(ctx, "contest.list?gym=false").await {
        Ok(list) => {
            let now = Utc::now().timestamp();
            for c in list.as_array().cloned().unwrap_or_default() {
                let id = c["id"].as_i64().unwrap_or(0);
                let name = c["name"].as_str().unwrap_or("").to_string();
                let start = c["startTimeSeconds"].as_i64();
                contest_map.insert(id, (name.clone(), start));
                // Keep upcoming contests and the last ~60 days of finished ones.
                let keep = c["phase"] != "FINISHED" || start.map(|s| now - s < 60 * 86400).unwrap_or(false);
                if keep {
                    out.contests.push(ContestRecord {
                        platform: "codeforces".into(),
                        external_id: id.to_string(),
                        name,
                        start_time: start.map(ts),
                        duration_sec: c["durationSeconds"].as_i64(),
                        url: Some(format!("https://codeforces.com/contests/{id}")),
                        contest_type: c["type"].as_str().map(String::from),
                        registration_deadline: None,
                        eligibility: None,
                        is_online: true,
                        verified: true,
                    });
                }
            }
        }
        Err(e) => {
            out.failed_requests += 1;
            out.notes.push(format!("contest list failed: {e}"));
        }
    }

    match call(ctx, "problemset.problems").await {
        Ok(result) => out.problems = parse_problems(&result, &contest_map),
        Err(e) => {
            out.failed_requests += 1;
            if out.contests.is_empty() {
                return Err(e);
            }
            out.notes.push(format!("problemset failed: {e}"));
        }
    }

    if let Some(handle) = ctx.handle("cf_handle") {
        // Incremental submissions: fetch newest first until we reach the last seen id.
        let last_seen = ctx.cursor.as_ref().and_then(|c| c["last_submission_id"].as_i64()).unwrap_or(0);
        let mut from = 1;
        let mut newest = last_seen;
        let mut sub_failed = false;
        'pages: loop {
            let page = match call(ctx, &format!("user.status?handle={handle}&from={from}&count=1000")).await {
                Ok(p) => p,
                Err(e) => {
                    out.failed_requests += 1;
                    out.notes.push(format!("submissions failed: {e}"));
                    sub_failed = true;
                    break;
                }
            };
            let arr = page.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                break;
            }
            for s in &arr {
                let id = s["id"].as_i64().unwrap_or(0);
                if id <= last_seen {
                    break 'pages;
                }
                newest = newest.max(id);
                let (Some(cid), Some(idx)) = (s["problem"]["contestId"].as_i64(), s["problem"]["index"].as_str()) else {
                    continue;
                };
                out.submissions.push(SubmissionRecord {
                    platform: "codeforces".into(),
                    external_id: id.to_string(),
                    problem_key: problem_key(cid, idx),
                    verdict: norm_verdict(s["verdict"].as_str().unwrap_or("OTHER")),
                    submitted_at: ts(s["creationTimeSeconds"].as_i64().unwrap_or(0)),
                    language: s["programmingLanguage"].as_str().map(String::from),
                });
            }
            if arr.len() < 1000 || from > 20000 {
                break;
            }
            from += 1000;
        }
        out.cursor = Some(json!({"last_submission_id": if sub_failed { last_seen } else { newest }}));
        match call(ctx, &format!("user.rating?handle={handle}")).await {
            Ok(r) => {
                for c in r.as_array().cloned().unwrap_or_default() {
                    out.ratings.push((
                        "codeforces".into(),
                        c["newRating"].as_i64().unwrap_or(0),
                        ts(c["ratingUpdateTimeSeconds"].as_i64().unwrap_or(0)),
                        c["contestName"].as_str().unwrap_or("").to_string(),
                    ));
                }
            }
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("rating history failed: {e}"));
            }
        }
    } else {
        out.notes.push("No Codeforces handle set: submissions and rating not synchronised.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_problemset() {
        let v = json!({"problems":[{"contestId":1,"index":"A","name":"Theatre Square","type":"PROGRAMMING","rating":1000,"tags":["math"]}],
            "problemStatistics":[{"contestId":1,"index":"A","solvedCount":200000}]});
        let mut m = HashMap::new();
        m.insert(1, ("Codeforces Beta Round 1".to_string(), Some(1266580800)));
        let p = parse_problems(&v, &m);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].external_id, "1A");
        assert_eq!(p[0].url, "https://codeforces.com/problemset/problem/1/A");
        assert_eq!(p[0].popularity, Some(200000));
        assert_eq!(p[0].contest_name.as_deref(), Some("Codeforces Beta Round 1"));
    }
}
