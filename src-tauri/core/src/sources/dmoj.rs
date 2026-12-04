use super::{ContestRecord, SubmissionRecord, SyncCtx, SyncOutput};
use crate::error::Result;
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use serde_json::Value;
use std::time::Duration;

const API: &str = "https://dmoj.ca/api/v2";

fn opts() -> FetchOpts {
    FetchOpts { min_interval: Duration::from_millis(1500), timeout: Duration::from_secs(90), ..Default::default() }
}

pub fn parse_problems(v: &Value) -> Vec<ProblemRecord> {
    v["data"]["objects"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p["is_public"].as_bool().unwrap_or(true) && !p["is_organization_private"].as_bool().unwrap_or(false))
        .filter_map(|p| {
            let code = p["code"].as_str()?.to_string();
            let pts = p["points"].as_f64();
            Some(ProblemRecord {
                platform: "dmoj".into(),
                url: format!("https://dmoj.ca/problem/{code}"),
                name: p["name"].as_str()?.to_string(),
                difficulty: pts,
                difficulty_label: pts.map(|x| format!("{x}p")),
                tags: p["types"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default(),
                contest_name: p["group"].as_str().map(String::from),
                external_id: code,
                statement_lang: Some("en".into()),
                ..Default::default()
            })
        })
        .collect()
}

pub fn parse_contests(v: &Value, now: chrono::DateTime<chrono::Utc>) -> Vec<ContestRecord> {
    v["data"]["objects"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let start = crate::time::parse(c["start_time"].as_str()?)?;
            let end = c["end_time"].as_str().and_then(crate::time::parse);
            if end.map(|e| e < now - chrono::Duration::days(30)).unwrap_or(true) {
                return None;
            }
            let key = c["key"].as_str()?.to_string();
            let window = end.map(|e| (e - start).num_seconds());
            let tl = c["time_limit"].as_f64().map(|x| x as i64);
            Some(ContestRecord {
                platform: "dmoj".into(),
                url: Some(format!("https://dmoj.ca/contest/{key}")),
                name: c["name"].as_str()?.to_string(),
                start_time: Some(crate::time::iso(start)),
                duration_sec: tl.or(window),
                contest_type: Some(if tl.is_some() { "windowed".into() } else { "fixed".into() }),
                eligibility: if c["is_rated"].as_bool() == Some(true) { Some("Rated".into()) } else { None },
                external_id: key,
                registration_deadline: None,
                is_online: true,
                verified: true,
            })
        })
        .collect()
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    let mut page = 1;
    loop {
        match ctx.http.get_json(&format!("{API}/problems?page={page}"), &opts()).await {
            Ok((v, _)) => {
                out.problems.extend(parse_problems(&v));
                if v["data"]["has_more"].as_bool() != Some(true) || page >= 20 {
                    break;
                }
                page += 1;
            }
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("problems page {page}: {e}"));
                if page == 1 {
                    return Err(e);
                }
                break;
            }
        }
    }
    match ctx.http.get_json(&format!("{API}/contests"), &opts()).await {
        Ok((v, _)) => out.contests = parse_contests(&v, chrono::Utc::now()),
        Err(e) => {
            out.failed_requests += 1;
            out.notes.push(format!("contests: {e}"));
        }
    }
    if let Some(user) = ctx.handle("dmoj_handle") {
        match ctx.http.get_json(&format!("{API}/user/{user}"), &FetchOpts { use_conditional: false, ..opts() }).await {
            Ok((v, _)) => {
                // The public profile lists solved problem codes (no timestamps or wrong verdicts).
                for code in v["data"]["object"]["solved_problems"].as_array().cloned().unwrap_or_default() {
                    if let Some(code) = code.as_str() {
                        out.submissions.push(SubmissionRecord {
                            platform: "dmoj".into(),
                            external_id: format!("solved:{code}"),
                            problem_key: code.to_string(),
                            verdict: "AC".into(),
                            submitted_at: crate::time::now_iso(),
                            language: None,
                        });
                    }
                }
            }
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("user profile: {e}"));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn parses() {
        let v = json!({"data":{"objects":[{"code":"aplusb","name":"A Plus B","types":["Simple Math"],"group":"Uncategorized","points":3.0,"is_public":true,"is_organization_private":false}]}});
        let p = parse_problems(&v);
        assert_eq!(p[0].external_id, "aplusb");
        assert_eq!(p[0].difficulty, Some(3.0));
    }
}
