use super::{ContestRecord, SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use chrono::Datelike;
use regex::Regex;
use serde_json::{json, Value};
use std::time::Duration;

const MONTHS: &[(&str, &str, u32)] = &[("dec", "December", 12), ("jan", "January", 1), ("feb", "February", 2), ("mar", "March", 3), ("open", "US Open", 4)];

/// Parse a USACO results/problems page. Returns (contest title, problems).
pub fn parse_page(body: &str, page: &str) -> (Option<String>, Vec<ProblemRecord>) {
    let h2 = Regex::new(r"(?is)<h2>(.*?)</h2>").unwrap();
    let prob = Regex::new(r"(?is)<b>([^<]{1,120})</b>\s*<br\s*/?>\s*<a href='index\.php\?page=viewproblem2&(?:amp;)?cpid=(\d+)'").unwrap();
    let tag = Regex::new(r"<[^>]+>").unwrap();
    let mut title = None;
    let mut out = vec![];
    // Split by h2 headings; each heading names a division.
    let heads: Vec<_> = h2.captures_iter(body).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end(), tag.replace_all(&c[1], "").trim().to_string())).collect();
    let date = page_date(page);
    for (i, (_, end, head)) in heads.iter().enumerate() {
        let seg_end = heads.get(i + 1).map(|h| h.0).unwrap_or(body.len());
        let seg = &body[*end..seg_end];
        let lower = head.to_lowercase();
        let division = ["platinum", "gold", "silver", "bronze"].iter().find(|d| lower.contains(*d)).map(|d| {
            let mut s = d.to_string();
            s[..1].make_ascii_uppercase();
            s
        });
        if title.is_none() && (lower.contains("contest") || lower.contains("open")) {
            title = Some(head.split(',').next().unwrap_or(head).replace("-- Final Results", "").trim().to_string());
        }
        let Some(div) = division else { continue };
        let contest_name = head.split(',').next().unwrap_or(head).trim().to_string();
        for (k, c) in prob.captures_iter(seg).enumerate() {
            let name = super::html::decode_entities(c[1].trim());
            let cpid = c[2].to_string();
            out.push(ProblemRecord {
                platform: "usaco".into(),
                external_id: cpid.clone(),
                name,
                url: format!("https://usaco.org/index.php?page=viewproblem2&cpid={cpid}"),
                contest_id: Some(page.to_string()),
                contest_name: Some(format!("{contest_name} – {div}")),
                contest_date: date.clone(),
                difficulty: Some((k + 1) as f64),
                difficulty_label: Some(format!("{div} #{}", k + 1)),
                division: Some(div.clone()),
                calib_hint: Some(div.clone()),
                tags: vec![],
                statement_lang: Some("en".into()),
                ..Default::default()
            });
        }
    }
    (title, out)
}

fn page_date(page: &str) -> Option<String> {
    let re = Regex::new(r"^([a-z]+)(\d{2})").unwrap();
    let c = re.captures(page)?;
    let m = MONTHS.iter().find(|m| m.0 == &c[1])?;
    let yy: i32 = c[2].parse().ok()?;
    Some(format!("{}-{:02}-01T00:00:00Z", 2000 + yy, m.2))
}

/// All contest page ids from the 2011-12 season up to the current season.
pub fn candidate_pages(now_year: i32, now_month: u32) -> Vec<String> {
    let mut v = vec![];
    for season_start in 2011..=now_year {
        for (abbr, _, month) in MONTHS {
            let year = if *month == 12 { season_start } else { season_start + 1 };
            if year > now_year || (year == now_year && *month > now_month) {
                continue;
            }
            v.push(format!("{abbr}{:02}", year % 100));
        }
    }
    v
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    let now = chrono::Utc::now();
    let cursor = ctx.cursor.clone().unwrap_or(json!({}));
    let mut done: Vec<String> = cursor["done"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let mut missing: Vec<String> = cursor["missing"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let opts = FetchOpts { min_interval: Duration::from_millis(2000), max_retries: 2, ..Default::default() };
    let pages = candidate_pages(now.year(), now.month());
    let recent: Vec<String> = pages.iter().rev().take(4).cloned().collect();
    let mut fetched = 0;
    for p in &pages {
        let is_recent = recent.contains(p);
        if (done.contains(p) || missing.contains(p)) && !is_recent {
            continue;
        }
        if fetched >= 30 {
            out.notes.push("request budget reached; remaining contests continue next sync".into());
            break;
        }
        let mut found = false;
        for suffix in ["results", "problems"] {
            fetched += 1;
            let url = format!("https://usaco.org/index.php?page={p}{suffix}");
            match ctx.http.get_text(&url, &opts).await {
                Ok(f) => {
                    let (title, probs) = parse_page(&f.body, p);
                    if !probs.is_empty() {
                        found = true;
                        let name = title.unwrap_or_else(|| format!("USACO {p}"));
                        out.contests.push(ContestRecord {
                            platform: "usaco".into(),
                            external_id: p.clone(),
                            name,
                            start_time: page_date(p),
                            duration_sec: None,
                            url: Some(format!("https://usaco.org/index.php?page={p}results")),
                            contest_type: Some("USACO".into()),
                            eligibility: Some("Open to all; online, multi-day window".into()),
                            registration_deadline: None,
                            is_online: true,
                            verified: true,
                        });
                        out.problems.extend(probs);
                        break;
                    }
                }
                Err(e) => {
                    out.failed_requests += 1;
                    out.notes.push(format!("{p}: {e}"));
                }
            }
        }
        if found {
            if !done.contains(p) {
                done.push(p.clone());
            }
        } else if !is_recent && out.failed_requests == 0 {
            missing.push(p.clone());
        }
    }
    if out.problems.is_empty() && out.failed_requests > 0 && done.is_empty() {
        return Err(CoachError::SourceUnavailable { source_name: "usaco".into(), message: out.notes.join("; ") });
    }
    out.cursor = Some(json!({"done": done, "missing": missing}));
    Ok(out)
}

pub fn cursor_value(done: &[&str]) -> Value {
    json!({"done": done})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_results_page() {
        let html = "<h2> 2025 February Contest -- Final Results </h2><p>x</p>
        <h2><img src='x'/> USACO 2025 February Contest, Platinum</h2>
        <div><b>Min Max Subarrays</b><br/>
      <a href='index.php?page=viewproblem2&cpid=1500'>View problem</a></div>
        <div><b>Transforming Pairs</b><br/>
      <a href='index.php?page=viewproblem2&cpid=1501'>View problem</a></div>
        <h2>USACO 2025 February Contest, Gold</h2><b>Bessie&#039;s Function</b><br/> <a href='index.php?page=viewproblem2&cpid=1497'>View problem</a>";
        let (t, p) = parse_page(html, "feb25");
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].division.as_deref(), Some("Platinum"));
        assert_eq!(p[1].difficulty, Some(2.0));
        assert_eq!(p[2].name, "Bessie's Function");
        assert!(t.unwrap().contains("February"));
        assert_eq!(p[0].contest_date.as_deref(), Some("2025-02-01T00:00:00Z"));
    }
    #[test]
    fn candidates() {
        let c = candidate_pages(2013, 1);
        assert_eq!(c, vec!["dec11", "jan12", "feb12", "mar12", "open12", "dec12", "jan13"]);
    }
}
