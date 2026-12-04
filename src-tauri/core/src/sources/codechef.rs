use super::{ContestRecord, SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use serde_json::{json, Value};
use std::time::Duration;

fn opts() -> FetchOpts {
    FetchOpts { min_interval: Duration::from_millis(2500), use_conditional: false, ..Default::default() }
}

pub fn parse_contests(v: &Value) -> Vec<ContestRecord> {
    let mut out = vec![];
    for key in ["present_contests", "future_contests"] {
        for c in v[key].as_array().cloned().unwrap_or_default() {
            let Some(code) = c["contest_code"].as_str() else { continue };
            let start = c["contest_start_date_iso"].as_str().and_then(crate::time::parse);
            let dur = c["contest_duration"].as_str().and_then(|d| d.parse::<i64>().ok()).map(|m| m * 60);
            out.push(ContestRecord {
                platform: "codechef".into(),
                external_id: code.to_string(),
                name: c["contest_name"].as_str().unwrap_or(code).to_string(),
                start_time: start.map(crate::time::iso),
                duration_sec: dur,
                url: Some(format!("https://www.codechef.com/{code}")),
                contest_type: Some(if code.starts_with("START") { "Starters".into() } else { "Contest".into() }),
                registration_deadline: None,
                eligibility: None,
                is_online: true,
                verified: true,
            });
        }
    }
    out
}

pub fn parse_problems(v: &Value, min: f64, max: f64) -> (Vec<ProblemRecord>, bool) {
    let mut out = vec![];
    let mut below_min = false;
    for p in v["data"].as_array().cloned().unwrap_or_default() {
        let rating = p["difficulty_rating"].as_str().and_then(|s| s.parse::<f64>().ok()).or(p["difficulty_rating"].as_f64());
        let Some(r) = rating else { continue };
        if r < min {
            below_min = true;
            continue;
        }
        if r > max || r <= 0.0 {
            continue;
        }
        let Some(code) = p["code"].as_str() else { continue };
        out.push(ProblemRecord {
            platform: "codechef".into(),
            external_id: code.to_string(),
            name: p["name"].as_str().unwrap_or(code).to_string(),
            url: format!("https://www.codechef.com/problems/{code}"),
            contest_id: p["contest_code"].as_str().filter(|s| !s.is_empty()).map(String::from),
            difficulty: Some(r),
            difficulty_label: Some(format!("CodeChef {r}")),
            popularity: p["distinct_successful_submissions"].as_str().and_then(|s| s.parse().ok()),
            ..Default::default()
        });
    }
    (out, below_min)
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    match ctx.http.get_json("https://www.codechef.com/api/list/contests/all?sort_by=START&sorting_order=asc&offset=0&mode=all", &opts()).await {
        Ok((v, _)) => out.contests = parse_contests(&v),
        Err(e) => {
            out.failed_requests += 1;
            out.notes.push(format!("contests: {e}"));
        }
    }
    // Practice problems sorted by difficulty (descending); keep ratings 1000..3200 and
    // walk a few pages per sync, resuming from the cursor.
    let mut page = ctx.cursor.as_ref().and_then(|c| c["page"].as_i64()).unwrap_or(0);
    for _ in 0..8 {
        let url = format!("https://www.codechef.com/api/list/problems?page={page}&limit=200&sort_by=difficulty_rating&sort_order=desc");
        match ctx.http.get_json(&url, &opts()).await {
            Ok((v, _)) => {
                let (p, below) = parse_problems(&v, 1000.0, 3200.0);
                out.problems.extend(p);
                if below || v["data"].as_array().map(|a| a.is_empty()).unwrap_or(true) {
                    page = 0;
                    break;
                }
                page += 1;
            }
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("problems page {page}: {e}"));
                break;
            }
        }
    }
    if out.problems.is_empty() && out.contests.is_empty() && out.failed_requests > 0 {
        return Err(CoachError::SourceUnavailable { source_name: "codechef".into(), message: out.notes.join("; ") });
    }
    out.cursor = Some(json!({"page": page}));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_unrated() {
        let v = json!({"data":[{"code":"X","name":"x","difficulty_rating":"-1"},{"code":"Y","name":"y","difficulty_rating":"1800"},{"code":"Z","name":"z","difficulty_rating":"9999"}]});
        let (p, below) = parse_problems(&v, 1000.0, 3200.0);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].external_id, "Y");
        assert!(below);
    }
}
