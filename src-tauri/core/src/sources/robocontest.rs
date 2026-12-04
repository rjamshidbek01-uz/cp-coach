use super::html::inertia_json;
use super::{ContestRecord, SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use serde_json::{json, Value};
use std::time::Duration;

pub fn parse_tasks(page: &Value) -> (Vec<ProblemRecord>, i64) {
    let props = &page["props"];
    let last = props["pagination"]["last_page"].as_i64().unwrap_or(1);
    let tasks = props["tasks"].as_array().cloned().unwrap_or_default();
    let out = tasks
        .into_iter()
        .filter_map(|t| {
            let number = t["number"].as_str()?.to_string();
            let complexity = t["complexity"].as_f64();
            Some(ProblemRecord {
                platform: "robocontest".into(),
                url: format!("https://robocontest.uz/tasks/{number}"),
                name: t["title"].as_str()?.to_string(),
                difficulty: complexity,
                difficulty_label: Some(format!(
                    "{} (complexity {})",
                    t["difficulty"].as_str().unwrap_or("?"),
                    complexity.map(|c| c.to_string()).unwrap_or_else(|| "?".into())
                )),
                tags: t["categories"].as_array().map(|a| a.iter().filter_map(|c| c["name"].as_str().map(String::from)).collect()).unwrap_or_default(),
                popularity: t["stats"]["solved_users"].as_i64(),
                statement_lang: Some("uz".into()),
                external_id: number,
                ..Default::default()
            })
        })
        .collect();
    (out, last)
}

pub fn parse_contests(page: &Value) -> Vec<ContestRecord> {
    let props = &page["props"];
    let mut out = vec![];
    for key in ["nextItems", "currentItems", "oldItems"] {
        for c in props[key].as_array().cloned().unwrap_or_default() {
            let (Some(id), Some(name)) = (c["id"].as_i64(), c["name"].as_str()) else { continue };
            let start = c["startTime"].as_str().and_then(crate::time::parse);
            let end = c["endTime"].as_str().and_then(crate::time::parse);
            let lname = name.to_lowercase();
            let kind = if lname.contains("ioi") || lname.contains("saralash") || lname.contains("olimpiada") { "Olympiad / selection" } else { "Contest" };
            out.push(ContestRecord {
                platform: "robocontest".into(),
                external_id: id.to_string(),
                name: name.to_string(),
                start_time: start.map(crate::time::iso),
                duration_sec: match (start, end) {
                    (Some(s), Some(e)) => Some((e - s).num_seconds()),
                    _ => None,
                },
                url: c["url"].as_str().map(String::from),
                contest_type: Some(kind.into()),
                eligibility: if lname.contains("mirror") { Some("Mirror (unofficial participation)".into()) } else { None },
                registration_deadline: None,
                is_online: true,
                verified: true,
            });
        }
    }
    out
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    let opts = FetchOpts { min_interval: Duration::from_millis(2500), use_conditional: false, ..Default::default() };
    match ctx.http.get_text("https://robocontest.uz/contests", &opts).await {
        Ok(f) => match inertia_json(&f.body) {
            Some(v) => out.contests = parse_contests(&v),
            None => out.notes.push("contest page format not recognised".into()),
        },
        Err(e) => {
            out.failed_requests += 1;
            out.notes.push(format!("contests: {e}"));
        }
    }
    let start = ctx.cursor.as_ref().and_then(|c| c["next_page"].as_i64()).unwrap_or(1).max(1);
    let mut page = start;
    let mut last = i64::MAX;
    for _ in 0..15 {
        if page > last {
            page = 1;
            break;
        }
        match ctx.http.get_text(&format!("https://robocontest.uz/tasks?page={page}"), &opts).await {
            Ok(f) => match inertia_json(&f.body) {
                Some(v) => {
                    let (p, l) = parse_tasks(&v);
                    last = l;
                    if p.is_empty() {
                        page = 1;
                        break;
                    }
                    out.problems.extend(p);
                    page += 1;
                }
                None => {
                    out.failed_requests += 1;
                    out.notes.push(format!("tasks page {page}: format not recognised"));
                    break;
                }
            },
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("tasks page {page}: {e}"));
                break;
            }
        }
    }
    if page > last {
        page = 1;
    }
    if out.problems.is_empty() && out.contests.is_empty() && out.failed_requests > 0 {
        return Err(CoachError::SourceUnavailable { source_name: "robocontest".into(), message: out.notes.join("; ") });
    }
    out.cursor = Some(json!({"next_page": page}));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_inertia() {
        let html = r#"<script data-page="robo-app" type="application/json">{"component":"Tasks/Index","props":{"tasks":[{"id":1,"number":"R078I","title":"A+B","complexity":1,"difficulty":"easy","stats":{"solved_users":62320},"categories":[{"id":1,"name":"Oson"}]}],"pagination":{"current_page":1,"last_page":62}}}</script>"#;
        let v = inertia_json(html).unwrap();
        let (p, last) = parse_tasks(&v);
        assert_eq!(last, 62);
        assert_eq!(p[0].external_id, "R078I");
        assert_eq!(p[0].url, "https://robocontest.uz/tasks/R078I");
        let c = parse_contests(&serde_json::json!({"props":{"nextItems":[{"id":4202,"name":"IOI saralash","startTime":"2026-12-06T19:00:00+05:00","endTime":"2026-12-06T21:00:00+05:00","url":"https://robocontest.uz/contests/4202"}]}}));
        assert_eq!(c[0].start_time.as_deref(), Some("2026-12-06T14:00:00Z"));
        assert_eq!(c[0].duration_sec, Some(7200));
    }
}
