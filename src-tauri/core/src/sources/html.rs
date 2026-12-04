//! Small HTML helpers shared by page-based adapters.

use scraper::{ElementRef, Html, Selector};

pub fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

pub fn text(e: &ElementRef) -> String {
    let t: String = e.text().collect::<Vec<_>>().join(" ");
    collapse(&t)
}

pub fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn decode_entities(s: &str) -> String {
    let frag = Html::parse_fragment(&format!("<p>{s}</p>"));
    let p = sel("p");
    frag.select(&p).next().map(|e| e.text().collect::<String>()).unwrap_or_else(|| s.to_string())
}

pub fn page_title(body: &str) -> Option<String> {
    let doc = Html::parse_document(body);
    for q in ["meta[property='og:title']", "meta[name='twitter:title']"] {
        if let Some(m) = doc.select(&sel(q)).next() {
            if let Some(c) = m.value().attr("content") {
                let c = collapse(c);
                if !c.is_empty() {
                    return Some(c);
                }
            }
        }
    }
    doc.select(&sel("title")).next().map(|t| text(&t)).filter(|t| !t.is_empty())
}

/// Extract the JSON payload embedded by Inertia.js apps (`<script data-page=... type="application/json">`).
pub fn inertia_json(body: &str) -> Option<serde_json::Value> {
    let doc = Html::parse_document(body);
    if let Some(s) = doc.select(&sel("script[data-page]")).next() {
        let raw: String = s.text().collect();
        if let Ok(v) = serde_json::from_str(&raw) {
            return Some(v);
        }
    }
    if let Some(d) = doc.select(&sel("[data-page]")).next() {
        if let Some(raw) = d.value().attr("data-page") {
            return serde_json::from_str(raw).ok();
        }
    }
    None
}
