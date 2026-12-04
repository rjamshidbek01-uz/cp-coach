use super::html::{sel, text};
use super::{SyncCtx, SyncOutput};
use crate::error::Result;
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use scraper::Html;
use serde_json::json;
use std::time::Duration;

pub fn parse(body: &str) -> Vec<ProblemRecord> {
    let doc = Html::parse_document(body);
    let mut out = vec![];
    for tr in doc.select(&sel("table.table2 tbody tr")) {
        let tds: Vec<_> = tr.select(&sel("td")).collect();
        let Some(a) = tds.first().and_then(|t| t.select(&sel("a")).next()) else { continue };
        let href = a.value().attr("href").unwrap_or("");
        let Some(id) = href.strip_prefix("/problems/") else { continue };
        if id.contains('/') {
            continue;
        }
        let diff = tr.select(&sel(".difficulty_number")).next().map(|d| text(&d));
        let dnum = diff.as_deref().and_then(|d| d.split('-').next()).and_then(|d| d.trim().parse::<f64>().ok());
        let solvers = tds.get(4).and_then(|t| text(t).replace(',', "").parse::<i64>().ok());
        out.push(ProblemRecord {
            platform: "kattis".into(),
            external_id: id.to_string(),
            name: text(&a),
            url: format!("https://open.kattis.com/problems/{id}"),
            difficulty: dnum,
            difficulty_label: diff.map(|d| format!("Kattis {d}")),
            popularity: solvers,
            ..Default::default()
        });
    }
    out
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let mut out = SyncOutput::default();
    let opts = FetchOpts { min_interval: Duration::from_millis(3000), use_conditional: false, ..Default::default() };
    let mut page = ctx.cursor.as_ref().and_then(|c| c["next_page"].as_i64()).unwrap_or(0);
    for _ in 0..12 {
        let url = if page == 0 { "https://open.kattis.com/problems".to_string() } else { format!("https://open.kattis.com/problems?page={page}") };
        match ctx.http.get_text(&url, &opts).await {
            Ok(f) => {
                let p = parse(&f.body);
                if p.is_empty() {
                    page = 0;
                    break;
                }
                out.problems.extend(p);
                page += 1;
            }
            Err(e) => {
                out.failed_requests += 1;
                out.notes.push(format!("page {page}: {e}"));
                if out.problems.is_empty() {
                    return Err(e);
                }
                break;
            }
        }
    }
    out.cursor = Some(json!({"next_page": page}));
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_row() {
        let html = r#"<table class="table2"><tbody><tr><td><a href="/problems/snoproblem">'S No Problem</a></td><td>0.02</td><td>664</td><td>723</td><td>310</td><td>43%</td>
        <td><span class="difficulty_number">6.2</span> Hard</td></tr></tbody></table>"#;
        let p = super::parse(html);
        assert_eq!(p[0].external_id, "snoproblem");
        assert_eq!(p[0].difficulty, Some(6.2));
        assert_eq!(p[0].popularity, Some(310));
    }
}
