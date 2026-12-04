use super::html::{sel, text};
use super::{SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use scraper::Html;

pub fn parse(body: &str) -> Vec<ProblemRecord> {
    let doc = Html::parse_document(body);
    let mut out = vec![];
    for tr in doc.select(&sel("tr.content")) {
        let tds: Vec<_> = tr.select(&sel("td")).collect();
        if tds.len() < 6 {
            continue;
        }
        let Some(a) = tds[2].select(&sel("a")).next() else { continue };
        let num = text(&tds[1]);
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let source = text(&tds[3]);
        let solvers = tds[4].select(&sel("a")).next().and_then(|x| text(&x).parse::<i64>().ok());
        let diff = text(&tds[5]).parse::<f64>().ok();
        out.push(ProblemRecord {
            platform: "timus".into(),
            external_id: num.clone(),
            name: text(&a),
            url: format!("https://acm.timus.ru/problem.aspx?space=1&num={num}"),
            contest_name: if source.is_empty() { None } else { Some(source) },
            difficulty: diff,
            difficulty_label: diff.map(|d| format!("Timus {d}")),
            popularity: solvers,
            statement_lang: Some("en/ru".into()),
            ..Default::default()
        });
    }
    out
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let f = ctx.http.get_text("https://acm.timus.ru/problemset.aspx?space=1&page=all", &FetchOpts::default()).await?;
    let problems = parse(&f.body);
    if problems.is_empty() {
        return Err(CoachError::SourceUnavailable { source_name: "timus".into(), message: "problem table not recognised".into() });
    }
    Ok(SyncOutput { problems, ..Default::default() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses() {
        let html = r#"<table><TR CLASS="content"><TD><BR></TD><TD>1002</TD><TD CLASS="name"><A HREF="problem.aspx?space=1&amp;num=1002">Phone Numbers</A></TD><TD CLASS="source">CEOI 1999</TD><TD><A HREF="rating.aspx">7064</A></TD><TD>226</TD></TR></table>"#;
        let p = super::parse(html);
        assert_eq!(p[0].name, "Phone Numbers");
        assert_eq!(p[0].difficulty, Some(226.0));
        assert_eq!(p[0].popularity, Some(7064));
    }
}
