use super::html::{sel, text};
use super::{norm_verdict, ContestRecord, SubmissionRecord, SyncCtx, SyncOutput};
use crate::error::Result;
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use chrono::{DateTime, TimeZone, Utc};
use scraper::Html;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const RES: &str = "https://kenkoooo.com/atcoder/resources";

fn opts() -> FetchOpts {
    // AtCoder Problems asks for at least one second between API calls.
    FetchOpts { min_interval: Duration::from_millis(1200), timeout: Duration::from_secs(90), ..Default::default() }
}

fn ts(sec: i64) -> String {
    crate::time::iso(Utc.timestamp_opt(sec, 0).single().unwrap_or_else(Utc::now))
}

pub fn parse_upcoming(body: &str) -> Vec<ContestRecord> {
    let doc = Html::parse_document(body);
    let mut out = vec![];
    let Some(table) = doc.select(&sel("#contest-table-upcoming")).next() else {
        return out;
    };
    for tr in table.select(&sel("tbody tr")) {
        let tds: Vec<_> = tr.select(&sel("td")).collect();
        if tds.len() < 3 {
            continue;
        }
        let time_s = tds[0].select(&sel("time")).next().map(|t| text(&t)).unwrap_or_default();
        let start = DateTime::parse_from_str(&time_s, "%Y-%m-%d %H:%M:%S%z").ok().map(|t| crate::time::iso(t.with_timezone(&Utc)));
        let Some(a) = tds[1].select(&sel("a")).next() else { continue };
        let href = a.value().attr("href").unwrap_or("");
        let id = href.trim_start_matches("/contests/").to_string();
        let dur = text(&tds[2]);
        let duration_sec = dur.split_once(':').and_then(|(h, m)| Some(h.trim().parse::<i64>().ok()? * 3600 + m.trim().parse::<i64>().ok()? * 60));
        let rated = tds.get(3).map(|t| text(t)).unwrap_or_default();
        out.push(ContestRecord {
            platform: "atcoder".into(),
            external_id: id.clone(),
            name: text(&a),
            start_time: start,
            duration_sec,
            url: Some(format!("https://atcoder.jp/contests/{id}")),
            contest_type: Some(if id.starts_with("abc") { "ABC" } else if id.starts_with("arc") { "ARC" } else if id.starts_with("agc") { "AGC" } else { "Other" }.into()),
            eligibility: if rated.is_empty() { None } else { Some(format!("Rated range: {rated}")) },
            registration_deadline: None,
            is_online: true,
            verified: true,
        });
    }
    out
}

pub fn build_problems(problems: &Value, models: &Value, contests: &Value) -> Vec<ProblemRecord> {
    let mut cmap: HashMap<String, (String, i64)> = HashMap::new();
    for c in contests.as_array().cloned().unwrap_or_default() {
        if let Some(id) = c["id"].as_str() {
            cmap.insert(id.to_string(), (c["title"].as_str().unwrap_or(id).to_string(), c["start_epoch_second"].as_i64().unwrap_or(0)));
        }
    }
    let mut out = vec![];
    for p in problems.as_array().cloned().unwrap_or_default() {
        let (Some(id), Some(cid)) = (p["id"].as_str(), p["contest_id"].as_str()) else { continue };
        let name = p["name"].as_str().or(p["title"].as_str()).unwrap_or(id);
        let m = &models[id];
        let diff = if m["is_experimental"].as_bool() == Some(true) { None } else { m["difficulty"].as_f64() };
        let c = cmap.get(cid);
        out.push(ProblemRecord {
            platform: "atcoder".into(),
            external_id: id.to_string(),
            name: format!("{} {}", p["problem_index"].as_str().unwrap_or(""), name).trim().to_string(),
            url: format!("https://atcoder.jp/contests/{cid}/tasks/{id}"),
            contest_id: Some(cid.to_string()),
            contest_name: c.map(|c| c.0.clone()),
            contest_date: c.and_then(|c| if c.1 > 0 { Some(ts(c.1)) } else { None }),
            difficulty: diff,
            difficulty_label: diff.map(|d| format!("AtCoder Problems est. {}", d.round())),
            statement_lang: Some("en/ja".into()),
            ..Default::default()
        });
    }
    out
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    let o = opts();
    let problems = ctx.http.get_json(&format!("{RES}/problems.json"), &o).await;
    let models = ctx.http.get_json(&format!("{RES}/problem-models.json"), &o).await;
    let contests = ctx.http.get_json(&format!("{RES}/contests.json"), &o).await;
    match (&problems, &models, &contests) {
        (Ok((p, pf)), Ok((m, mf)), Ok((c, cf))) => {
            if !(pf.not_modified && mf.not_modified && cf.not_modified) {
                out.problems = build_problems(p, m, c);
            } else {
                out.notes.push("catalogue unchanged since last sync (HTTP 304)".into());
            }
        }
        _ => {
            for r in [&problems, &models, &contests] {
                if let Err(e) = r {
                    out.failed_requests += 1;
                    out.notes.push(format!("dataset request failed: {e}"));
                }
            }
            if let Ok((p, _)) = &problems {
                out.problems = build_problems(p, &json!({}), contests.as_ref().map(|c| &c.0).unwrap_or(&json!([])));
            }
        }
    }
    match ctx.http.get_text("https://atcoder.jp/contests/?lang=en", &FetchOpts { min_interval: Duration::from_secs(2), use_conditional: false, ..Default::default() }).await {
        Ok(f) => out.contests = parse_upcoming(&f.body),
        Err(e) => {
            out.failed_requests += 1;
            out.notes.push(format!("upcoming contests failed: {e}"));
        }
    }
    if out.problems.is_empty() && out.contests.is_empty() && out.failed_requests > 0 {
        return Err(crate::error::CoachError::SourceUnavailable { source_name: "atcoder".into(), message: out.notes.join("; ") });
    }
    if let Some(user) = ctx.handle("atcoder_handle") {
        let mut from = ctx.cursor.as_ref().and_then(|c| c["from_second"].as_i64()).unwrap_or(0);
        for _ in 0..40 {
            let url = format!("https://kenkoooo.com/atcoder/atcoder-api/v3/user/submissions?user={user}&from_second={from}");
            match ctx.http.get_json(&url, &FetchOpts { use_conditional: false, ..o.clone() }).await {
                Ok((v, _)) => {
                    let arr = v.as_array().cloned().unwrap_or_default();
                    let mut max_t = from;
                    for s in &arr {
                        let t = s["epoch_second"].as_i64().unwrap_or(0);
                        max_t = max_t.max(t);
                        out.submissions.push(SubmissionRecord {
                            platform: "atcoder".into(),
                            external_id: s["id"].as_i64().unwrap_or(0).to_string(),
                            problem_key: s["problem_id"].as_str().unwrap_or("").to_string(),
                            verdict: norm_verdict(s["result"].as_str().unwrap_or("")),
                            submitted_at: ts(t),
                            language: s["language"].as_str().map(String::from),
                        });
                    }
                    if arr.len() < 500 {
                        from = max_t;
                        break;
                    }
                    from = max_t + 1;
                }
                Err(e) => {
                    out.failed_requests += 1;
                    out.notes.push(format!("submissions failed: {e}"));
                    break;
                }
            }
        }
        out.cursor = Some(json!({"from_second": from}));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_upcoming_table() {
        let html = r#"<div id="contest-table-upcoming"><table><tbody><tr>
          <td><a><time class='fixtime fixtime-full'>2026-12-05 21:00:00+0900</time></a></td>
          <td><a href="/contests/abc487">AtCoder Beginner Contest 487</a></td><td>01:40</td><td> - 1999</td></tr></tbody></table></div>"#;
        let c = parse_upcoming(html);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].start_time.as_deref(), Some("2026-12-05T12:00:00Z"));
        assert_eq!(c[0].duration_sec, Some(6000));
        assert_eq!(c[0].contest_type.as_deref(), Some("ABC"));
    }
    #[test]
    fn builds_problems_with_models() {
        let p = json!([{"id":"abc100_a","contest_id":"abc100","problem_index":"A","name":"Happy Birthday!"}]);
        let m = json!({"abc100_a": {"difficulty": -200.0, "is_experimental": false}});
        let c = json!([{"id":"abc100","title":"AtCoder Beginner Contest 100","start_epoch_second":1529841600}]);
        let r = build_problems(&p, &m, &c);
        assert_eq!(r[0].name, "A Happy Birthday!");
        assert_eq!(r[0].difficulty, Some(-200.0));
    }
}
