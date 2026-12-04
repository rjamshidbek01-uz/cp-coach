use super::html::{sel, text};
use super::{SyncCtx, SyncOutput};
use crate::error::Result;
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use scraper::Html;
use serde_json::json;
use std::time::Duration;

pub fn parse(body: &str) -> (Vec<ProblemRecord>, Option<i64>) {
    let doc = Html::parse_document(body);
    let mut out = vec![];
    for tr in doc.select(&sel("table tbody tr")) {
        let tds: Vec<_> = tr.select(&sel("td")).collect();
        if tds.len() < 3 {
            continue;
        }
        let Some(a) = tds[2].select(&sel("a")).next() else { continue };
        let href = a.value().attr("href").unwrap_or("");
        let Some(alias) = href.strip_prefix("/problem/view/") else { continue };
        let labels: Vec<String> = tds[2].select(&sel(".label")).map(|l| text(&l)).collect();
        let solved = tds.get(3).and_then(|t| text(t).parse::<i64>().ok());
        let contest = alias.split('_').next().unwrap_or("").to_string();
        out.push(ProblemRecord {
            platform: "oj.uz".into(),
            external_id: alias.to_string(),
            name: text(&a),
            url: format!("https://oj.uz/problem/view/{alias}"),
            contest_id: Some(contest.clone()),
            contest_name: Some(contest.clone()),
            calib_hint: Some(contest),
            difficulty_label: Some("olympiad (estimated)".into()),
            tags: labels,
            popularity: solved,
            ..Default::default()
        });
    }
    let last = doc
        .select(&sel("ul.pagination a"))
        .filter_map(|a| a.value().attr("href").and_then(|h| h.split("page=").nth(1)).and_then(|n| n.parse::<i64>().ok()))
        .max();
    (out, last)
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    let opts = FetchOpts { min_interval: Duration::from_millis(2000), ..Default::default() };
    let first = ctx.http.get_text("https://oj.uz/problems?page=1", &opts).await?;
    let (p1, last) = parse(&first.body);
    out.problems.extend(p1);
    let last = last.unwrap_or(1).min(200);
    // Pages are alphabetical; re-scan in rotating batches so new problems are found over time.
    let start = ctx.cursor.as_ref().and_then(|c| c["next_page"].as_i64()).unwrap_or(2).max(2);
    let budget = 25;
    let mut page = start;
    let mut fetched = 0;
    while fetched < budget {
        if page > last {
            page = 2;
            if start == 2 {
                break;
            }
        }
        if fetched > 0 && page == start {
            break;
        }
        match ctx.http.get_text(&format!("https://oj.uz/problems?page={page}"), &opts).await {
            Ok(f) => out.problems.extend(parse(&f.body).0),
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("page {page}: {e}"));
                break;
            }
        }
        fetched += 1;
        page += 1;
    }
    out.cursor = Some(json!({"next_page": page, "last_page": last}));
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_rows() {
        let html = r#"<table><tbody><tr><td>APIO13_robots</td><td>0/100</td><td><a href="/problem/view/APIO13_robots">Robots</a><span class="label label-info">Batch</span></td><td>1500</td></tr></tbody></table>
        <ul class="pagination"><li><a href="/problems?page=2">2</a></li><li><a href="/problems?page=65">65</a></li></ul>"#;
        let (p, last) = super::parse(html);
        assert_eq!(p[0].name, "Robots");
        assert_eq!(p[0].contest_name.as_deref(), Some("APIO13"));
        assert_eq!(p[0].popularity, Some(1500));
        assert_eq!(last, Some(65));
    }
}
