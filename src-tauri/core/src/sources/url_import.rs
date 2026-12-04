//! Import problems from URLs. The platform and ID are derived from the URL;
//! metadata is resolved from the platform's public data (API, catalogue page
//! or the problem page title). Nothing is fabricated: if no title can be read,
//! the problem ID is used and the record is flagged.

use super::html::{inertia_json, page_title};
use crate::db::Db;
use crate::error::{CoachError, Result};
use crate::http::{FetchOpts, Http};
use crate::problems::{self, ProblemRecord};
use regex::Regex;
use serde_json::{json, Value};
use std::time::Duration;

/// (platform, external_id, canonical url)
pub fn parse_url(raw: &str) -> Option<(String, String, String)> {
    let url = raw.trim();
    if !url.starts_with("http") {
        return None;
    }
    let pats: &[(&str, &str)] = &[
        ("codeforces", r"codeforces\.com/(?:contest|gym)/(\d+)/problem/([A-Za-z0-9]+)"),
        ("codeforces", r"codeforces\.com/problemset/problem/(\d+)/([A-Za-z0-9]+)"),
        ("atcoder", r"atcoder\.jp/contests/([A-Za-z0-9_\-]+)/tasks/([A-Za-z0-9_\-]+)"),
        ("cses", r"cses\.fi/problemset/(?:task|view)/(\d+)"),
        ("usaco", r"usaco\.org/index\.php\?page=viewproblem2&(?:amp;)?cpid=(\d+)"),
        ("dmoj", r"dmoj\.ca/problem/([A-Za-z0-9_\-]+)"),
        ("spoj", r"spoj\.com/problems/([A-Za-z0-9_]+)"),
        ("oj.uz", r"oj\.uz/problem/view/([A-Za-z0-9_\-]+)"),
        ("kattis", r"kattis\.com/(?:contests/[^/]+/)?problems/([A-Za-z0-9_\-.]+)"),
        ("timus", r"acm\.timus\.ru/problem\.aspx\?space=1&(?:amp;)?num=(\d+)"),
        ("codechef", r"codechef\.com/(?:[A-Z0-9]+/)?problems/([A-Za-z0-9_]+)"),
        ("robocontest", r"robocontest\.uz/tasks/([A-Za-z0-9]+)"),
        ("electicode", r"electicode\.(?:tj|uz|com)/(?:[a-z]{2}/)?problems?/([A-Za-z0-9_\-]+)"),
    ];
    for (platform, p) in pats {
        let re = Regex::new(p).ok()?;
        if let Some(c) = re.captures(url) {
            let (id, canonical) = match *platform {
                "codeforces" => {
                    let (cid, idx) = (c[1].to_string(), c[2].to_uppercase());
                    let n: i64 = cid.parse().ok()?;
                    (format!("{cid}{idx}"), super::codeforces::problem_url(n, &idx))
                }
                "atcoder" => (c[2].to_string(), format!("https://atcoder.jp/contests/{}/tasks/{}", &c[1], &c[2])),
                "cses" => (c[1].to_string(), format!("https://cses.fi/problemset/task/{}", &c[1])),
                "usaco" => (c[1].to_string(), format!("https://usaco.org/index.php?page=viewproblem2&cpid={}", &c[1])),
                "dmoj" => (c[1].to_string(), format!("https://dmoj.ca/problem/{}", &c[1])),
                "spoj" => (c[1].to_uppercase(), format!("https://www.spoj.com/problems/{}/", c[1].to_uppercase())),
                "oj.uz" => (c[1].to_string(), format!("https://oj.uz/problem/view/{}", &c[1])),
                "kattis" => (c[1].to_string(), format!("https://open.kattis.com/problems/{}", &c[1])),
                "timus" => (c[1].to_string(), format!("https://acm.timus.ru/problem.aspx?space=1&num={}", &c[1])),
                "codechef" => (c[1].to_uppercase(), format!("https://www.codechef.com/problems/{}", c[1].to_uppercase())),
                "robocontest" => (c[1].to_string(), format!("https://robocontest.uz/tasks/{}", &c[1])),
                _ => (c[1].to_string(), url.to_string()),
            };
            return Some((platform.to_string(), id, canonical));
        }
    }
    Some(("other".into(), url.to_string(), url.to_string()))
}

fn opts() -> FetchOpts {
    FetchOpts { min_interval: Duration::from_millis(2000), max_retries: 2, cache_ttl: Some(Duration::from_secs(6 * 3600)), ..Default::default() }
}

fn clean_title(platform: &str, t: &str) -> String {
    let mut s = t.trim().to_string();
    for suffix in [" - Codeforces", " - AtCoder", " - CSES", " - DMOJ: Modern Online Judge", " – Electicode", " - Electicode", " - Kattis, Kattis", " | CodeChef", " - oj.uz"] {
        if let Some(x) = s.strip_suffix(suffix) {
            s = x.to_string();
        }
    }
    if platform == "dmoj" || platform == "kattis" {
        if let Some((a, _)) = s.split_once(" - ") {
            if platform == "kattis" {
                s = a.to_string();
            }
        }
    }
    if platform == "timus" {
        // "1002. Phone Numbers @ Timus Online Judge"
        s = s.split(" @ ").next().unwrap_or(&s).to_string();
        if let Some((_, b)) = s.split_once(". ") {
            s = b.to_string();
        }
    }
    if platform == "atcoder" {
        // "A - Happy Birthday!"
        s = s.replacen(" - ", " ", 1);
    }
    s.trim().to_string()
}

/// Resolve metadata for one URL. Returns the record and whether the title was verified from the source.
pub async fn resolve(http: &Http, url: &str) -> Result<(ProblemRecord, bool)> {
    let (platform, id, canonical) = parse_url(url).ok_or_else(|| CoachError::Invalid(format!("not a URL: {url}")))?;
    let mut rec = ProblemRecord { platform: platform.clone(), external_id: id.clone(), url: canonical.clone(), name: id.clone(), ..Default::default() };
    match platform.as_str() {
        "codeforces" => {
            let re = Regex::new(r"^(\d+)([A-Z0-9]+)$").unwrap();
            if let Some(c) = re.captures(&id) {
                let cid = &c[1];
                let idx = &c[2];
                let api = format!("https://codeforces.com/api/contest.standings?contestId={cid}&from=1&count=1");
                if let Ok((v, _)) = http.get_json(&api, &FetchOpts { min_interval: Duration::from_millis(2100), ..opts() }).await {
                    if v["status"] == "OK" {
                        rec.contest_id = Some(cid.to_string());
                        rec.contest_name = v["result"]["contest"]["name"].as_str().map(String::from);
                        if let Some(p) = v["result"]["problems"].as_array().and_then(|a| a.iter().find(|p| p["index"].as_str() == Some(idx))) {
                            rec.name = p["name"].as_str().unwrap_or(&id).to_string();
                            rec.difficulty = p["rating"].as_f64();
                            rec.tags = p["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default();
                            return Ok((rec, true));
                        }
                    }
                }
            }
        }
        "dmoj" => {
            if let Ok((v, _)) = http.get_json(&format!("https://dmoj.ca/api/v2/problem/{id}"), &opts()).await {
                let o = &v["data"]["object"];
                if let Some(n) = o["name"].as_str() {
                    rec.name = n.to_string();
                    rec.difficulty = o["points"].as_f64();
                    rec.tags = o["types"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default();
                    rec.time_limit_ms = o["time_limit"].as_f64().map(|t| (t * 1000.0) as i64);
                    rec.memory_limit_mb = o["memory_limit"].as_i64().map(|m| m / 1024);
                    return Ok((rec, true));
                }
            }
        }
        "cses" => {
            if let Ok(f) = http.get_text(super::cses::URL, &opts()).await {
                if let Some(p) = super::cses::parse(&f.body).into_iter().find(|p| p.external_id == id) {
                    return Ok((p, true));
                }
            }
        }
        "robocontest" => {
            if let Ok(f) = http.get_text(&canonical, &opts()).await {
                if let Some(v) = inertia_json(&f.body) {
                    let t = &v["props"]["task"];
                    if let Some(n) = t["title"].as_str() {
                        rec.name = n.to_string();
                        rec.difficulty = t["complexity"].as_f64();
                        return Ok((rec, true));
                    }
                }
                if let Some(t) = page_title(&f.body) {
                    rec.name = clean_title(&platform, &t);
                    return Ok((rec, true));
                }
            }
        }
        "spoj" => {
            // SPOJ serves a browser challenge to automated clients; do not attempt to bypass it.
            return Ok((rec, false));
        }
        "other" => {}
        _ => {}
    }
    // Generic: read the page title (statement pages are public; only the title is kept).
    match http.get_text(&canonical, &opts()).await {
        Ok(f) => {
            if let Some(t) = page_title(&f.body) {
                let t = clean_title(&platform, &t);
                if !t.is_empty() && !t.eq_ignore_ascii_case("just a moment...") {
                    rec.name = t;
                    if platform == "usaco" {
                        // USACO titles look like "USACO" — the problem name is in <h2>.
                        let re = Regex::new(r"(?is)<h2>\s*Problem\s*\d+\.\s*([^<]+)</h2>").unwrap();
                        if let Some(c) = re.captures(&f.body) {
                            rec.name = super::html::decode_entities(c[1].trim());
                        }
                        let re2 = Regex::new(r"(?is)<h2>\s*(USACO[^<]+)</h2>").unwrap();
                        if let Some(c) = re2.captures(&f.body) {
                            let head = c[1].trim().to_string();
                            rec.contest_name = Some(head.clone());
                            let lower = head.to_lowercase();
                            rec.division = ["Platinum", "Gold", "Silver", "Bronze"].iter().find(|d| lower.contains(&d.to_lowercase())).map(|d| d.to_string());
                            rec.calib_hint = rec.division.clone();
                        }
                    }
                    return Ok((rec, true));
                }
            }
            Ok((rec, false))
        }
        // The page definitely does not exist: do not create a record for it.
        Err(e) if e.to_string().contains("HTTP 404") => Err(CoachError::NotFound(format!("{url} does not exist on {platform}"))),
        // Offline, blocked or temporarily failing: keep the record, clearly marked as unverified.
        Err(e) => {
            log::info!("title lookup failed for {url}: {e}");
            Ok((rec, false))
        }
    }
}

pub async fn import_urls(db: &Db, http: &Http, urls: &[String]) -> Result<Value> {
    let mut results = vec![];
    for u in urls.iter().map(|u| u.trim()).filter(|u| !u.is_empty()) {
        let Some((platform, id, _)) = parse_url(u) else {
            results.push(json!({"url": u, "ok": false, "error": "not a valid URL"}));
            continue;
        };
        if let Some(pid) = problems::find_id(db, &platform, &id)? {
            results.push(json!({"url": u, "ok": true, "status": "already_exists", "problem": problems::get(db, pid)?}));
            continue;
        }
        match resolve(http, u).await {
            Ok((rec, verified)) => {
                problems::upsert(db, &[rec.clone()], "url")?;
                let pid = problems::find_id(db, &rec.platform, &rec.external_id)?.unwrap_or(0);
                results.push(json!({
                    "url": u, "ok": true, "status": "created", "title_verified": verified,
                    "note": if verified { Value::Null } else { json!("Title could not be read from the source; the problem ID is used as the name. You can rename it.") },
                    "problem": problems::get(db, pid)?
                }));
            }
            Err(e) => results.push(json!({"url": u, "ok": false, "error": e.to_string()})),
        }
    }
    Ok(json!({"results": results}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_known_urls() {
        assert_eq!(parse_url("https://codeforces.com/problemset/problem/1/A").unwrap().1, "1A");
        assert_eq!(parse_url("https://codeforces.com/contest/2000/problem/f2").unwrap().1, "2000F2");
        assert_eq!(parse_url("https://atcoder.jp/contests/abc300/tasks/abc300_d").unwrap().1, "abc300_d");
        assert_eq!(parse_url("https://usaco.org/index.php?page=viewproblem2&cpid=1500").unwrap(), ("usaco".into(), "1500".into(), "https://usaco.org/index.php?page=viewproblem2&cpid=1500".into()));
        assert_eq!(parse_url("https://www.spoj.com/problems/prime1/").unwrap().1, "PRIME1");
        assert_eq!(parse_url("https://oj.uz/problem/view/IOI11_race").unwrap().0, "oj.uz");
        assert_eq!(parse_url("https://example.com/p/1").unwrap().0, "other");
        assert!(parse_url("not a url").is_none());
    }
    #[test]
    fn title_cleanup() {
        assert_eq!(clean_title("timus", "1002. Phone Numbers @ Timus Online Judge"), "Phone Numbers");
        assert_eq!(clean_title("atcoder", "D - AABCC"), "D AABCC");
    }
}
