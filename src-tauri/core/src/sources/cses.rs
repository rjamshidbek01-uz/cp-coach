use super::html::{sel, text};
use super::{SyncCtx, SyncOutput};
use crate::error::{CoachError, Result};
use crate::http::FetchOpts;
use crate::problems::ProblemRecord;
use scraper::{Html, Node};

pub const URL: &str = "https://cses.fi/problemset/";

/// Parse the CSES problem list. Section headings (h2) precede each task list.
pub fn parse(body: &str) -> Vec<ProblemRecord> {
    let doc = Html::parse_document(body);
    let mut out = vec![];
    let mut section = String::new();
    let h2 = sel("h2");
    let a_sel = sel("a");
    // Walk the document in order, tracking the latest h2.
    for node in doc.root_element().descendants() {
        if let Node::Element(el) = node.value() {
            if el.name() == "h2" {
                if let Some(e) = scraper::ElementRef::wrap(node) {
                    if h2.matches(&e) {
                        section = text(&e);
                    }
                }
            } else if el.name() == "a" {
                if let Some(e) = scraper::ElementRef::wrap(node) {
                    if !a_sel.matches(&e) {
                        continue;
                    }
                    let href = e.value().attr("href").unwrap_or("");
                    if let Some(id) = href.strip_prefix("/problemset/task/") {
                        let id = id.trim_end_matches('/');
                        if id.chars().all(|c| c.is_ascii_digit()) && section != "General" {
                            out.push(ProblemRecord {
                                platform: "cses".into(),
                                external_id: id.to_string(),
                                name: text(&e),
                                url: format!("https://cses.fi/problemset/task/{id}"),
                                contest_name: Some(format!("CSES – {section}")),
                                tags: vec![section.clone()],
                                calib_hint: Some(section.clone()),
                                difficulty_label: Some(section.clone()),
                                statement_lang: Some("en".into()),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }
    }
    out
}

pub async fn sync(ctx: &SyncCtx<'_>) -> Result<SyncOutput> {
    let f = ctx.http.get_text(URL, &FetchOpts::default()).await?;
    let problems = parse(&f.body);
    if problems.is_empty() {
        return Err(CoachError::SourceUnavailable { source_name: "cses".into(), message: "problem list format not recognised".into() });
    }
    Ok(SyncOutput { problems, ..Default::default() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_sections() {
        let html = r#"<h2>General</h2><ul><li><a href="/problemset/task/9999">Ignore</a></li></ul>
          <h2>Dynamic Programming</h2><ul class="task-list"><li class="task"><a href="/problemset/task/1633">Dice Combinations</a></li></ul>"#;
        let p = super::parse(html);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].name, "Dice Combinations");
        assert_eq!(p[0].tags, vec!["Dynamic Programming"]);
    }
}
