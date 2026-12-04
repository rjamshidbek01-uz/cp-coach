//! AI coach backed by the Groq chat-completions API.
//!
//! The API key is read from the OS credential store or `GROQ_API_KEY` and only
//! ever placed in the Authorization header of requests to api.groq.com. It is
//! never returned to the frontend, written to the database or logged.

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::time::now_iso;
use crate::{taxonomy, Core};
use once_cell::sync::Lazy;
use regex::Regex;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::time::Duration;

pub const BASE: &str = "https://api.groq.com/openai/v1";
pub const MAX_HINT: i64 = 4;

pub const HINT_LEVELS: &[(i64, &str, &str)] = &[
    (1, "Nudge", "A gentle nudge: where to look or a small property to notice. At most two sentences. Do not name the algorithm."),
    (2, "Key observation", "The key observation or reformulation that unlocks the problem, without naming the full algorithm or describing the solution."),
    (3, "Technique", "The technique / algorithm and the high-level structure of the solution. No implementation details, no code, no pseudo-code."),
    (4, "Outline", "A detailed solution outline in prose (state, transitions or steps, and the complexity), still with no code and no pseudo-code."),
];

#[cfg(test)]
pub(crate) static TEST_KEY: Lazy<std::sync::Mutex<Option<String>>> = Lazy::new(|| std::sync::Mutex::new(None));

fn key() -> Result<String> {
    #[cfg(test)]
    if let Some(k) = TEST_KEY.lock().unwrap().clone() {
        return Ok(k);
    }
    crate::secrets::groq_key()
        .map(|(k, _)| k)
        .ok_or_else(|| CoachError::NeedsConfig("No Groq API key. Add one in Settings → AI Coach, or set the GROQ_API_KEY environment variable.".into()))
}

pub fn status(db: &Db) -> Result<Value> {
    let cfg = crate::settings::get(db, "ai")?;
    let src = crate::secrets::groq_key().map(|(_, s)| s);
    let models: Option<Value> = db.get_setting("ai_models_cache")?;
    Ok(json!({"configured": src.is_some(), "key_source": src, "model": cfg["model"], "temperature": cfg["temperature"], "max_tokens": cfg["max_tokens"],
              "cached_models": models.unwrap_or(json!([]))}))
}

pub fn set_key(k: &str) -> Result<Value> {
    let k = k.trim();
    if k.len() < 20 || k.contains(char::is_whitespace) {
        return invalid("that does not look like a Groq API key");
    }
    let stored = crate::secrets::set("groq_api_key", k)?;
    Ok(json!({"stored_in": stored, "persistent": stored == "os_credential_store"}))
}

pub fn clear_key() -> Result<Value> {
    crate::secrets::delete("groq_api_key");
    Ok(json!({"cleared": true, "environment_key_present": std::env::var("GROQ_API_KEY").map(|v| !v.is_empty()).unwrap_or(false)}))
}

fn map_status(status: u16, body: &str) -> CoachError {
    let msg = serde_json::from_str::<Value>(body).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or_default();
    match status {
        401 | 403 => CoachError::NeedsConfig("The Groq API key was rejected. Update it in Settings → AI Coach.".into()),
        404 => CoachError::Ai(format!("Model not available on Groq ({msg}). Choose another model in Settings.")),
        429 => CoachError::Ai("Groq rate limit reached. Wait a minute and try again.".into()),
        _ => CoachError::Ai(format!("Groq returned HTTP {status}{}", if msg.is_empty() { String::new() } else { format!(": {msg}") })),
    }
}

pub async fn list_models(core: &Core) -> Result<Value> {
    let k = key()?;
    let url = core.http.resolve(&format!("{BASE}/models"));
    let resp = core.http.client().get(url).bearer_auth(k).timeout(Duration::from_secs(20)).send().await.map_err(|e| CoachError::Http(e.without_url().to_string()))?;
    let st = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    if st != 200 {
        return Err(map_status(st, &body));
    }
    let v: Value = serde_json::from_str(&body)?;
    let mut ids: Vec<Value> = v["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|m| m["active"].as_bool().unwrap_or(true))
        .filter(|m| {
            let id = m["id"].as_str().unwrap_or("").to_lowercase();
            !(id.contains("whisper") || id.contains("tts") || id.contains("guard") || id.contains("orpheus") || id.contains("playai"))
        })
        .map(|m| json!({"id": m["id"], "owned_by": m["owned_by"], "context_window": m["context_window"]}))
        .collect();
    ids.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    core.db.set_setting("ai_models_cache", &json!(ids))?;
    Ok(json!(ids))
}

pub struct ChatOpts {
    pub json: bool,
    pub max_tokens: Option<i64>,
    pub temperature: Option<f64>,
}

pub async fn chat(core: &Core, messages: &[Value], o: ChatOpts) -> Result<(String, String)> {
    let k = key()?;
    let cfg = crate::settings::get(&core.db, "ai")?;
    let model = cfg["model"].as_str().unwrap_or("llama-3.3-70b-versatile").to_string();
    let mut body = json!({
        "model": model, "messages": messages,
        "temperature": o.temperature.or(cfg["temperature"].as_f64()).unwrap_or(0.3),
        "max_tokens": o.max_tokens.or(cfg["max_tokens"].as_i64()).unwrap_or(900),
    });
    if o.json {
        body["response_format"] = json!({"type": "json_object"});
    }
    let url = core.http.resolve(&format!("{BASE}/chat/completions"));
    let mut attempt = 0;
    loop {
        attempt += 1;
        let res = core.http.client().post(&url).bearer_auth(&k).json(&body).timeout(Duration::from_secs(90)).send().await;
        match res {
            Ok(resp) => {
                let st = resp.status().as_u16();
                let text = resp.text().await.unwrap_or_default();
                if st == 200 {
                    let v: Value = serde_json::from_str(&text).map_err(|_| CoachError::Ai("unexpected response from Groq".into()))?;
                    let content = v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string();
                    if content.trim().is_empty() {
                        return Err(CoachError::Ai("Groq returned an empty answer".into()));
                    }
                    return Ok((content, v["model"].as_str().unwrap_or(&model).to_string()));
                }
                if (st >= 500 || st == 429) && attempt < 3 {
                    tokio::time::sleep(Duration::from_millis(1500 * attempt)).await;
                    continue;
                }
                log::warn!("groq request failed with HTTP {st}");
                return Err(map_status(st, &text));
            }
            Err(e) => {
                if attempt < 3 && (e.is_timeout() || e.is_connect()) {
                    tokio::time::sleep(Duration::from_millis(1500 * attempt)).await;
                    continue;
                }
                return Err(CoachError::Http(format!("could not reach Groq: {}", e.without_url())));
            }
        }
    }
}

static FENCE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)```.*?(```|$)").unwrap());
static CODE_LINE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?m)^\s*(#include|using namespace|int main|signed main|for\s*\(.*;.*;|while\s*\(.*\)\s*\{|if\s*\(.*\)\s*\{|def \w+\(|return .*;\s*$|\w+\s*\[\w*\]\s*=.*;\s*$|vector<|cin\s*>>|cout\s*<<|\}\s*$).*$").unwrap()
});

/// Remove code from a hint. Returns the cleaned text and whether anything was removed.
pub fn strip_code(s: &str) -> (String, bool) {
    let mut removed = false;
    let t = FENCE.replace_all(s, |_: &regex::Captures| {
        removed = true;
        "[code removed — hints never include code]".to_string()
    });
    let mut out = vec![];
    let mut dropped_run = false;
    for line in t.lines() {
        if CODE_LINE.is_match(line) {
            removed = true;
            if !dropped_run {
                out.push("[code removed — hints never include code]".to_string());
            }
            dropped_run = true;
        } else {
            dropped_run = false;
            out.push(line.to_string());
        }
    }
    (out.join("\n").trim().to_string(), removed)
}

fn profile_brief(db: &Db) -> String {
    let p = crate::settings::get(db, "profile").unwrap_or(json!({}));
    let rating = crate::problems::ability(db);
    format!(
        "Student profile: {} Codeforces rating about {:.0}. {} Main goal: {} Secondary goal: {} Primary language: {}. Explanations in {}. {}",
        p["current_level"].as_str().unwrap_or(""),
        rating,
        p["curriculum"].as_str().unwrap_or(""),
        p["main_objective"].as_str().unwrap_or(""),
        p["secondary_objective"].as_str().unwrap_or(""),
        p["primary_language"].as_str().unwrap_or("C++"),
        p["explanation_language"].as_str().unwrap_or("English"),
        p["priority_statement"].as_str().unwrap_or("")
    )
}

fn code_style(db: &Db) -> String {
    crate::settings::get(db, "profile").ok().and_then(|p| p["code_style"].as_str().map(String::from)).unwrap_or_default()
}

fn problem_brief(db: &Db, pid: i64, include_tags: bool) -> Result<String> {
    let p = crate::problems::get(db, pid)?;
    let mut s = format!("Problem: \"{}\" on {} ({}).", p["name"].as_str().unwrap_or("?"), p["platform"].as_str().unwrap_or("?"), p["url"].as_str().unwrap_or(""));
    if let Some(c) = p["contest_name"].as_str() {
        s.push_str(&format!(" Contest: {c}."));
    }
    if let Some(r) = p["difficulty_label"].as_str() {
        s.push_str(&format!(" Difficulty: {r}."));
    }
    if include_tags {
        let tags: Vec<String> = p["topics"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(taxonomy::topic_name)).collect()).unwrap_or_default();
        if !tags.is_empty() {
            s.push_str(&format!(" Tags: {}.", tags.join(", ")));
        }
    }
    Ok(s)
}

// ---------------- threads ----------------

fn thread_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({"id": r.get::<_, i64>(0)?, "kind": r.get::<_, String>(1)?, "problem_id": r.get::<_, Option<i64>>(2)?, "hint_level": r.get::<_, i64>(3)?,
        "solution_review_enabled": r.get::<_, i64>(4)? != 0, "title": r.get::<_, Option<String>>(5)?,
        "context": r.get::<_, Option<String>>(6)?.and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(json!({})),
        "created_at": r.get::<_, String>(7)?, "updated_at": r.get::<_, String>(8)?}))
}
const TCOLS: &str = "id,kind,problem_id,hint_level,solution_review_enabled,title,context,created_at,updated_at";

pub fn thread(db: &Db, id: i64) -> Result<Value> {
    let mut t = db
        .conn()
        .query_row(&format!("SELECT {TCOLS} FROM ai_threads WHERE id=?1"), [id], thread_row)
        .optional()?
        .ok_or_else(|| CoachError::NotFound("conversation".into()))?;
    let c = db.conn();
    let mut st = c.prepare("SELECT id,role,content,hint_level,model,created_at FROM ai_messages WHERE thread_id=?1 ORDER BY id")?;
    let msgs: Vec<Value> = st
        .query_map([id], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "role": r.get::<_, String>(1)?, "content": r.get::<_, String>(2)?, "hint_level": r.get::<_, Option<i64>>(3)?, "model": r.get::<_, Option<String>>(4)?, "created_at": r.get::<_, String>(5)?})))?
        .filter_map(|r| r.ok())
        .collect();
    t["messages"] = json!(msgs);
    if let Some(pid) = t["problem_id"].as_i64() {
        drop(st);
        drop(c);
        t["problem"] = crate::problems::get(db, pid).unwrap_or(json!(null));
    }
    Ok(t)
}

pub fn threads(db: &Db, kind: Option<&str>, problem_id: Option<i64>) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare(&format!(
        "SELECT {TCOLS} FROM ai_threads WHERE (?1 IS NULL OR kind=?1) AND (?2 IS NULL OR problem_id=?2) ORDER BY updated_at DESC LIMIT 200"
    ))?;
    let v: Vec<Value> = st.query_map(params![kind, problem_id], thread_row)?.filter_map(|r| r.ok()).collect();
    Ok(json!(v))
}

pub fn delete_thread(db: &Db, id: i64) -> Result<()> {
    // Hint and solution threads are evidence for assistance classification and are kept.
    let kind: Option<String> = db.conn().query_row("SELECT kind FROM ai_threads WHERE id=?1", [id], |r| r.get(0)).optional()?;
    if matches!(kind.as_deref(), Some("hint") | Some("solution")) {
        return invalid("hint and solution conversations are kept as assistance evidence and cannot be deleted");
    }
    db.conn().execute("DELETE FROM ai_threads WHERE id=?1", [id])?;
    Ok(())
}

fn new_thread(db: &Db, kind: &str, problem_id: Option<i64>, title: &str, ctx: &Value) -> Result<i64> {
    let c = db.conn();
    c.execute(
        "INSERT INTO ai_threads(kind,problem_id,title,context,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)",
        params![kind, problem_id, title, ctx.to_string(), now_iso()],
    )?;
    Ok(c.last_insert_rowid())
}

fn add_msg(db: &Db, tid: i64, role: &str, content: &str, level: Option<i64>, model: Option<&str>) -> Result<()> {
    let c = db.conn();
    c.execute(
        "INSERT INTO ai_messages(thread_id,role,content,hint_level,model,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![tid, role, content, level, model, now_iso()],
    )?;
    c.execute("UPDATE ai_threads SET updated_at=?2 WHERE id=?1", params![tid, now_iso()])?;
    Ok(())
}

fn history(db: &Db, tid: i64) -> Result<Vec<Value>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT role,content FROM ai_messages WHERE thread_id=?1 ORDER BY id")?;
    let v = st.query_map([tid], |r| Ok(json!({"role": r.get::<_, String>(0)?, "content": r.get::<_, String>(1)?})))?.filter_map(|r| r.ok()).collect();
    Ok(v)
}

fn hint_thread(db: &Db, pid: i64) -> Result<Option<i64>> {
    Ok(db.conn().query_row("SELECT id FROM ai_threads WHERE kind='hint' AND problem_id=?1 ORDER BY id LIMIT 1", [pid], |r| r.get(0)).optional()?)
}

fn set_context(db: &Db, tid: i64, patch: &Value) -> Result<()> {
    let cur: Option<String> = db.conn().query_row("SELECT context FROM ai_threads WHERE id=?1", [tid], |r| r.get(0))?;
    let mut v: Value = cur.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    if let (Some(o), Some(p)) = (v.as_object_mut(), patch.as_object()) {
        for (k, x) in p {
            if !x.is_null() {
                o.insert(k.clone(), x.clone());
            }
        }
    }
    db.conn().execute("UPDATE ai_threads SET context=?2 WHERE id=?1", params![tid, v.to_string()])?;
    Ok(())
}

fn hint_system(db: &Db, pid: i64, level: i64, ctx: &Value) -> Result<String> {
    let ladder: String = HINT_LEVELS.iter().map(|(l, n, d)| format!("Hint {l} ({n}): {d}")).collect::<Vec<_>>().join("\n");
    let (_, name, desc) = HINT_LEVELS[(level - 1) as usize];
    let mut s = format!(
        "You are a strict competitive-programming coach using a progressive hint ladder.\n{}\n{}\n\nThe ladder:\n{ladder}\n\n\
         You are now at Hint {level} ({name}): {desc}\n\
         RULES: Give only what this level allows and nothing beyond it. Never write code, pseudo-code or a full solution. \
         Do not repeat earlier hints; build on them. Be concise. If you are not sure which exact problem this is and no statement was provided, \
         say so and ask the student to paste the statement instead of guessing. Never invent constraints.",
        profile_brief(db),
        problem_brief(db, pid, false)?
    );
    if let Some(st) = ctx["statement"].as_str().filter(|s| !s.trim().is_empty()) {
        s.push_str(&format!("\n\nStatement provided by the student:\n{}", st.chars().take(6000).collect::<String>()));
    }
    if let Some(a) = ctx["attempt"].as_str().filter(|s| !s.trim().is_empty()) {
        s.push_str(&format!("\n\nThe student's own progress so far:\n{}", a.chars().take(3000).collect::<String>()));
    }
    Ok(s)
}

/// Request the next hint (exactly one level higher). Hints are persisted and
/// raise the recorded assistance level for this problem.
pub async fn next_hint(core: &Core, pid: i64, statement: Option<String>, attempt: Option<String>) -> Result<Value> {
    let db = &core.db;
    let p = crate::problems::get(db, pid)?;
    key()?;
    let tid = match hint_thread(db, pid)? {
        Some(t) => t,
        None => new_thread(db, "hint", Some(pid), &format!("Hints: {}", p["name"].as_str().unwrap_or("problem")), &json!({}))?,
    };
    set_context(db, tid, &json!({"statement": statement, "attempt": attempt}))?;
    let t = thread(db, tid)?;
    let level = t["hint_level"].as_i64().unwrap_or(0);
    if level >= MAX_HINT {
        return Err(CoachError::Invalid("All four hints have been given. A full solution is only available in solution-review mode, which must be enabled separately.".into()));
    }
    let next = level + 1;
    let mut msgs = vec![json!({"role": "system", "content": hint_system(db, pid, next, &t["context"])?})];
    msgs.extend(history(db, tid)?);
    msgs.push(json!({"role": "user", "content": format!("Give me Hint {next} only.")}));
    let (raw, model) = chat(core, &msgs, ChatOpts { json: false, max_tokens: Some(if next < 4 { 300 } else { 700 }), temperature: Some(0.2) }).await?;
    let (clean, removed) = strip_code(&raw);
    add_msg(db, tid, "user", &format!("Give me Hint {next} only."), Some(next), None)?;
    add_msg(db, tid, "assistant", &clean, Some(next), Some(&model))?;
    db.conn().execute("UPDATE ai_threads SET hint_level=?2 WHERE id=?1", params![tid, next])?;
    {
        let c = db.conn();
        c.execute(
            "INSERT INTO problem_progress(problem_id,status,updated_at) VALUES(?1,'attempted',?2) ON CONFLICT(problem_id) DO UPDATE SET hints_used=MAX(hints_used,?3), status=CASE WHEN status='unseen' THEN 'attempted' ELSE status END",
            params![pid, now_iso(), next],
        )?;
        c.execute("UPDATE problem_progress SET hints_used=MAX(hints_used,?2) WHERE problem_id=?1", params![pid, next])?;
    }
    Ok(json!({"thread_id": tid, "level": next, "level_name": HINT_LEVELS[(next - 1) as usize].1, "hint": clean, "code_removed": removed,
              "remaining": MAX_HINT - next, "assistance_now": crate::problems::recorded_assistance(db, pid)?.0}))
}

/// A clarifying question inside the hint thread. Stays at the current level.
pub async fn hint_followup(core: &Core, pid: i64, question: &str) -> Result<Value> {
    let db = &core.db;
    let tid = hint_thread(db, pid)?.ok_or_else(|| CoachError::Invalid("request Hint 1 first".into()))?;
    let t = thread(db, tid)?;
    let level = t["hint_level"].as_i64().unwrap_or(0).max(1);
    let mut msgs = vec![json!({"role": "system", "content": hint_system(db, pid, level, &t["context"])? + "\nThe student is asking a clarifying question. Answer it without going beyond the current hint level. If answering would require revealing more, say that the next hint would cover it."})];
    msgs.extend(history(db, tid)?);
    msgs.push(json!({"role": "user", "content": question}));
    let (raw, model) = chat(core, &msgs, ChatOpts { json: false, max_tokens: Some(350), temperature: Some(0.2) }).await?;
    let (clean, removed) = strip_code(&raw);
    add_msg(db, tid, "user", question, Some(level), None)?;
    add_msg(db, tid, "assistant", &clean, Some(level), Some(&model))?;
    Ok(json!({"thread_id": tid, "level": level, "answer": clean, "code_removed": removed}))
}

/// Solution-review mode: must be explicitly confirmed. Enabling it before the
/// problem is solved records the solve (if any) as using an external solution.
pub fn enable_solution_review(db: &Db, pid: i64, confirm: bool) -> Result<Value> {
    if !confirm {
        return invalid("solution-review mode requires explicit confirmation");
    }
    let p = crate::problems::get(db, pid)?;
    let before = p["status"] != "solved";
    let existing: Option<i64> = db.conn().query_row("SELECT id FROM ai_threads WHERE kind='solution' AND problem_id=?1", [pid], |r| r.get(0)).optional()?;
    let tid = match existing {
        Some(t) => t,
        None => new_thread(db, "solution", Some(pid), &format!("Solution review: {}", p["name"].as_str().unwrap_or("problem")), &json!({"before_solving": before}))?,
    };
    db.conn().execute("UPDATE ai_threads SET solution_review_enabled=1 WHERE id=?1", [tid])?;
    Ok(json!({"thread_id": tid, "counted_as_external_solution": before}))
}

fn solution_allowed(db: &Db, pid: i64) -> Result<Option<i64>> {
    Ok(db
        .conn()
        .query_row("SELECT id FROM ai_threads WHERE kind='solution' AND problem_id=?1 AND solution_review_enabled=1", [pid], |r| r.get(0))
        .optional()?)
}

pub async fn solution(core: &Core, pid: i64, message: Option<String>) -> Result<Value> {
    let db = &core.db;
    let tid = solution_allowed(db, pid)?.ok_or_else(|| CoachError::Invalid("solution-review mode is not enabled for this problem".into()))?;
    let sys = format!(
        "You are a competitive-programming coach in solution-review mode (the student explicitly asked for the full solution).\n{}\n{}\n\
         Explain the full solution: key observation, why it is correct (proof sketch), algorithm, complexity, and pitfalls. \
         Then give a complete C++ implementation. Code style: {}\nIf you are not certain which problem this is, say so and ask for the statement instead of guessing.",
        profile_brief(db), problem_brief(db, pid, true)?, code_style(db)
    );
    let mut msgs = vec![json!({"role": "system", "content": sys})];
    msgs.extend(history(db, tid)?);
    let q = message.unwrap_or_else(|| "Explain the full solution.".into());
    msgs.push(json!({"role": "user", "content": q}));
    let (ans, model) = chat(core, &msgs, ChatOpts { json: false, max_tokens: Some(1800), temperature: None }).await?;
    add_msg(db, tid, "user", &q, None, None)?;
    add_msg(db, tid, "assistant", &ans, None, Some(&model))?;
    Ok(json!({"thread_id": tid, "answer": ans}))
}

/// Concept tutor. Optional thread id to continue a conversation.
pub async fn tutor(core: &Core, thread_id: Option<i64>, topic: Option<String>, message: &str) -> Result<Value> {
    let db = &core.db;
    if message.trim().is_empty() {
        return invalid("ask a question");
    }
    let tid = match thread_id {
        Some(t) => t,
        None => {
            let title = topic.as_deref().map(taxonomy::topic_name).unwrap_or_else(|| message.chars().take(60).collect());
            new_thread(db, "tutor", None, &title, &json!({"topic": topic}))?
        }
    };
    let sys = format!(
        "You are a concept tutor for an experienced competitive programmer.\n{}\n\
         Explain techniques rigorously but concisely: intuition, the formal idea, when to recognise it in a statement, complexity, common pitfalls, \
         and 2–3 classic problem types where it appears (describe them; do not claim specific problem IDs unless you are sure). \
         Only include code if the student asks for it; when you do, use this style: {}",
        profile_brief(db), code_style(db)
    );
    let mut msgs = vec![json!({"role": "system", "content": sys})];
    msgs.extend(history(db, tid)?);
    msgs.push(json!({"role": "user", "content": message}));
    let (ans, model) = chat(core, &msgs, ChatOpts { json: false, max_tokens: None, temperature: None }).await?;
    add_msg(db, tid, "user", message, None, None)?;
    add_msg(db, tid, "assistant", &ans, None, Some(&model))?;
    Ok(json!({"thread_id": tid, "answer": ans}))
}

/// Post-solve review of the student's own solution.
pub async fn review(core: &Core, pid: i64, code: &str, notes: Option<String>) -> Result<Value> {
    let db = &core.db;
    let p = crate::problems::get(db, pid)?;
    if p["status"] != "solved" && solution_allowed(db, pid)?.is_none() {
        return invalid("post-solve review is available once the problem is marked solved (or solution-review mode is enabled)");
    }
    if code.trim().is_empty() {
        return invalid("paste your solution");
    }
    let sys = format!(
        "You review a competitive programmer's accepted or nearly-finished solution.\n{}\n{}\n\
         Give: (1) correctness concerns and edge cases, (2) time/memory complexity, (3) cleaner or faster alternatives and when they matter, \
         (4) the reusable lesson to record as an observation. Be specific to the code shown. If you suggest code, follow: {}",
        profile_brief(db), problem_brief(db, pid, true)?, code_style(db)
    );
    let user = format!("{}\n\nMy solution:\n```cpp\n{}\n```", notes.unwrap_or_default(), code.chars().take(20000).collect::<String>());
    let tid = new_thread(db, "review", Some(pid), &format!("Review: {}", p["name"].as_str().unwrap_or("problem")), &json!({}))?;
    let (ans, model) = chat(core, &[json!({"role": "system", "content": sys}), json!({"role": "user", "content": user})], ChatOpts { json: false, max_tokens: Some(1400), temperature: None }).await?;
    add_msg(db, tid, "user", &user, None, None)?;
    add_msg(db, tid, "assistant", &ans, None, Some(&model))?;
    Ok(json!({"thread_id": tid, "answer": ans}))
}

pub const COACH_CATEGORIES: &[&str] = &["theory", "technique_recognition", "observation", "proof", "dp_transition", "implementation", "time_management", "edge_case"];

/// Training coach: classify why an attempt failed and propose targeted work.
pub async fn coach(core: &Core, pid: Option<i64>, description: &str) -> Result<Value> {
    let db = &core.db;
    if description.trim().len() < 15 {
        return invalid("describe what you tried and where you got stuck (a few sentences)");
    }
    let cats: String = crate::notebook::MISTAKE_CATEGORIES.iter().filter(|c| COACH_CATEGORIES.contains(&c.0)).map(|c| format!("- {}: {}", c.0, c.1)).collect::<Vec<_>>().join("\n");
    let pb = match pid {
        Some(p) => problem_brief(db, p, true)?,
        None => String::new(),
    };
    let sys = format!(
        "You are a training coach diagnosing why a competitive programmer failed or struggled.\n{}\n{pb}\n\
         Distinguish carefully between these failure types:\n{cats}\n\
         Base the diagnosis only on what the student wrote. Do not reveal the solution of the problem. \
         Answer as JSON: {{\"category\": <one id above>, \"secondary\": [<ids>], \"confidence\": \"low|medium|high\", \
         \"evidence\": [<short quotes or paraphrases from the student's text>], \"explanation\": <2-4 sentences>, \
         \"next_actions\": [<concrete actions>], \"drill\": <one targeted practice suggestion>, \"lesson\": <one-sentence lesson to record>}}",
        profile_brief(db)
    );
    let (raw, model) = chat(core, &[json!({"role": "system", "content": sys}), json!({"role": "user", "content": description})], ChatOpts { json: true, max_tokens: Some(700), temperature: Some(0.2) }).await?;
    let mut v: Value = serde_json::from_str(&raw).map_err(|_| CoachError::Ai("the model did not return valid JSON; try again".into()))?;
    let cat = v["category"].as_str().unwrap_or("").to_string();
    if !COACH_CATEGORIES.contains(&cat.as_str()) {
        v["category"] = json!("other");
        v["category_note"] = json!(format!("model returned an unknown category '{cat}'"));
    }
    if let Some(sec) = v["secondary"].as_array() {
        v["secondary"] = json!(sec.iter().filter(|s| s.as_str().map(|x| COACH_CATEGORIES.contains(&x)).unwrap_or(false)).cloned().collect::<Vec<_>>());
    }
    for k in ["explanation", "drill", "lesson"] {
        if let Some(s) = v[k].as_str() {
            v[k] = json!(strip_code(s).0);
        }
    }
    let tid = new_thread(db, "coach", pid, "Failure diagnosis", &json!({}))?;
    add_msg(db, tid, "user", description, None, None)?;
    add_msg(db, tid, "assistant", &v.to_string(), None, Some(&model))?;
    v["thread_id"] = json!(tid);
    v["category_name"] = json!(crate::notebook::MISTAKE_CATEGORIES.iter().find(|c| c.0 == v["category"].as_str().unwrap_or("")).map(|c| c.1).unwrap_or("Other"));
    Ok(v)
}

fn words(s: &str) -> std::collections::HashSet<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4).map(String::from).collect()
}

/// Turn rough notes into a structured observation. Saved unapproved; content
/// not grounded in the notes is flagged so the user can check it.
pub async fn structure_notes(core: &Core, pid: Option<i64>, notes: &str) -> Result<Value> {
    let db = &core.db;
    if notes.trim().len() < 10 {
        return invalid("write some notes first");
    }
    let sys = "You restructure a student's own rough notes about a competitive programming problem into fields. \
        Use ONLY information present in the notes; do not add ideas, proofs or techniques that are not there. Leave a field empty (\"\") if the notes do not cover it. \
        Return JSON: {\"key_observation\": str, \"math_property\": str, \"tempting_failure\": str, \"central_insight\": str, \"technique\": str, \"edge_cases\": str, \"learned\": str, \
        \"added_content\": [<anything you had to add that is not in the notes>]}";
    let (raw, _model) = chat(core, &[json!({"role": "system", "content": sys}), json!({"role": "user", "content": notes})], ChatOpts { json: true, max_tokens: Some(700), temperature: Some(0.1) }).await?;
    let v: Value = serde_json::from_str(&raw).map_err(|_| CoachError::Ai("the model did not return valid JSON; try again".into()))?;
    let src = words(notes);
    let mut flags = vec![];
    let fields = ["key_observation", "math_property", "tempting_failure", "central_insight", "technique", "edge_cases", "learned"];
    for f in fields {
        if let Some(s) = v[f].as_str().filter(|s| !s.trim().is_empty()) {
            let w = words(s);
            if !w.is_empty() {
                let novel = w.iter().filter(|x| !src.contains(*x)).count() as f64 / w.len() as f64;
                if novel > 0.5 {
                    flags.push(json!({"field": f, "reason": format!("{:.0}% of the words are not in your notes", novel * 100.0)}));
                }
            }
        }
    }
    let added = v["added_content"].as_array().cloned().unwrap_or_default();
    let get = |k: &str| v[k].as_str().map(String::from).filter(|s| !s.trim().is_empty());
    let key_obs = get("key_observation").unwrap_or_else(|| notes.chars().take(300).collect());
    let saved = crate::notebook::save_observation(db, &crate::notebook::ObservationInput {
        id: None, problem_id: pid, key_observation: key_obs, math_property: get("math_property"), tempting_failure: get("tempting_failure"),
        central_insight: get("central_insight"), technique: get("technique"), edge_cases: get("edge_cases"), learned: get("learned"),
        topic: None, ai_structured: Some(true), approved: Some(false), confidence: None,
    })?;
    Ok(json!({"observation_id": saved["id"], "structured": v, "possibly_invented": flags, "model_reported_additions": added, "approved": false,
              "note": "Saved as an unapproved draft. It is not scheduled for review until you check and approve it."}))
}

/// Ask for prerequisite suggestions; stored as AI-suggested edges awaiting approval.
pub async fn suggest_edges(core: &Core, topic: &str) -> Result<Value> {
    let db = &core.db;
    if !taxonomy::TOPICS.iter().any(|t| t.0 == topic) {
        return invalid("unknown topic");
    }
    let ids: String = taxonomy::TOPICS.iter().map(|t| format!("{} ({})", t.0, t.1)).collect::<Vec<_>>().join(", ");
    let sys = format!(
        "You know the competitive programming curriculum. Allowed topic ids: {ids}.\n\
         For the target topic, list direct prerequisites (topics one should know first) and closely related topics, using ONLY ids from the list. \
         Return JSON: {{\"prerequisites\": [{{\"id\": str, \"why\": str}}], \"related\": [{{\"id\": str, \"why\": str}}]}}"
    );
    let (raw, _) = chat(core, &[json!({"role": "system", "content": sys}), json!({"role": "user", "content": format!("Target topic: {topic}")})], ChatOpts { json: true, max_tokens: Some(600), temperature: Some(0.2) }).await?;
    let v: Value = serde_json::from_str(&raw).map_err(|_| CoachError::Ai("the model did not return valid JSON; try again".into()))?;
    let mut added = vec![];
    let mut rejected = vec![];
    for (field, rel) in [("prerequisites", "prerequisite"), ("related", "related")] {
        for e in v[field].as_array().cloned().unwrap_or_default() {
            let id = e["id"].as_str().unwrap_or("");
            let why = e["why"].as_str();
            let exists: bool = db
                .conn()
                .query_row("SELECT 1 FROM topic_edges WHERE from_topic=?1 AND to_topic=?2 AND relation=?3", params![id, topic, rel], |_| Ok(()))
                .is_ok();
            if exists {
                continue;
            }
            match crate::graph::add_edge(db, id, topic, rel, "ai_suggested", why) {
                Ok(()) => added.push(json!({"from": id, "to": topic, "relation": rel, "why": why})),
                Err(err) => rejected.push(json!({"id": id, "reason": err.to_string()})),
            }
        }
    }
    Ok(json!({"suggested": added, "rejected": rejected, "note": "AI suggestions are shown as unapproved edges until you approve them."}))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Minimal fake of the Groq chat API. Captures request bodies.
    pub fn mock(replies: Vec<String>) -> (String, Arc<Mutex<Vec<Value>>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", server.server_addr().to_ip().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            let mut i = 0;
            for mut req in server.incoming_requests() {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let auth = req.headers().iter().find(|h| h.field.equiv("Authorization")).map(|h| h.value.to_string()).unwrap_or_default();
                if auth != "Bearer test-key-0123456789abcdef" {
                    let _ = req.respond(tiny_http::Response::from_string("{\"error\":{\"message\":\"Invalid API Key\"}}").with_status_code(401));
                    continue;
                }
                s2.lock().unwrap().push(serde_json::from_str::<Value>(&body).unwrap_or(json!({})));
                let content = replies.get(i).cloned().unwrap_or_else(|| "ok".into());
                i += 1;
                let resp = json!({"model": "mock-model", "choices": [{"message": {"role": "assistant", "content": content}}]});
                let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header("Content-Type: application/json".parse::<tiny_http::Header>().unwrap()));
            }
        });
        (addr, seen)
    }

    pub fn core_with_mock(replies: Vec<String>) -> (Core, Arc<Mutex<Vec<Value>>>) {
        let core = Core::in_memory().unwrap();
        let (addr, seen) = mock(replies);
        core.http.set_override("api.groq.com", &format!("{addr}"));
        *TEST_KEY.lock().unwrap() = Some("test-key-0123456789abcdef".into());
        (core, seen)
    }


    #[test]
    fn strips_code_from_hints() {
        let (s, r) = strip_code("Think about prefix sums.\n```cpp\nint main(){}\n```\nAlso consider sorting.");
        assert!(r);
        assert!(!s.contains("int main"));
        assert!(s.contains("prefix sums") && s.contains("sorting"));
        let (s, r) = strip_code("Notice the answer is monotone.\nfor (int i = 0; i < n; i++) {\n  ans += a[i];\n}\nSo binary search works.");
        assert!(r && !s.contains("for (int"), "{s}");
        let (_, r) = strip_code("Consider the parity of the sum; it never changes.");
        assert!(!r);
    }

    #[test]
    fn hint_ladder_is_progressive_persistent_and_counts_as_assistance() {
        let (core, seen) = core_with_mock(vec![
            "Look at what happens to the parity.".into(),
            "Key idea: sort and use two pointers.\n```cpp\nsort(a,a+n);\n```".into(),
            "c".into(), "d".into(),
        ]);
        crate::problems::upsert(&core.db, &[crate::problems::ProblemRecord { platform: "codeforces".into(), external_id: "1A".into(), name: "Theatre Square".into(), url: "u".into(), ..Default::default() }], "sync").unwrap();
        let pid = crate::problems::find_id(&core.db, "codeforces", "1A").unwrap().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let h1 = rt.block_on(next_hint(&core, pid, Some("statement text".into()), None)).unwrap();
        assert_eq!(h1["level"], 1);
        assert_eq!(h1["assistance_now"], "small_hint");
        let h2 = rt.block_on(next_hint(&core, pid, None, None)).unwrap();
        assert_eq!(h2["level"], 2);
        assert_eq!(h2["code_removed"], true);
        assert!(!h2["hint"].as_str().unwrap().contains("sort(a"));
        // the second request carried the first hint as history and asked for level 2 only
        let req2 = seen.lock().unwrap()[1].clone();
        let sys = req2["messages"][0]["content"].as_str().unwrap();
        assert!(sys.contains("You are now at Hint 2") && sys.contains("statement text"));
        assert!(req2["messages"].as_array().unwrap().iter().any(|m| m["content"] == "Look at what happens to the parity."));
        rt.block_on(next_hint(&core, pid, None, None)).unwrap();
        rt.block_on(next_hint(&core, pid, None, None)).unwrap();
        assert!(rt.block_on(next_hint(&core, pid, None, None)).is_err(), "no fifth hint");
        // solution requires explicit enable
        assert!(rt.block_on(solution(&core, pid, None)).is_err());
        // a solve after hints is never independent
        let r = crate::problems::record_attempt(&core.db, &crate::problems::AttemptInput { problem_id: pid, outcome: "solved".into(), assistance: Some("independent".into()), ..Default::default() }).unwrap();
        assert_eq!(r["assistance_recorded"], "multiple_hints");
        // threads survive and cannot be deleted
        let tid = h1["thread_id"].as_i64().unwrap();
        assert!(delete_thread(&core.db, tid).is_err());
        assert_eq!(thread(&core.db, tid).unwrap()["hint_level"], 4);
    }

    #[test]
    fn solution_mode_marks_external_solution_and_bad_key_needs_config() {
        let (core, _) = core_with_mock(vec!["full solution".into()]);
        crate::problems::upsert(&core.db, &[crate::problems::ProblemRecord { platform: "cses".into(), external_id: "1633".into(), name: "Dice".into(), url: "u".into(), ..Default::default() }], "sync").unwrap();
        let pid = crate::problems::find_id(&core.db, "cses", "1633").unwrap().unwrap();
        assert!(enable_solution_review(&core.db, pid, false).is_err());
        let e = enable_solution_review(&core.db, pid, true).unwrap();
        assert_eq!(e["counted_as_external_solution"], true);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(solution(&core, pid, None)).unwrap();
        let r = crate::problems::record_attempt(&core.db, &crate::problems::AttemptInput { problem_id: pid, outcome: "solved".into(), ..Default::default() }).unwrap();
        assert_eq!(r["assistance_recorded"], "external_solution");
    }

    #[test]
    fn coach_validates_categories() {
        let (core, _) = core_with_mock(vec![json!({"category": "dp_transition", "secondary": ["implementation", "made_up"], "confidence": "medium", "evidence": ["I defined dp[i] as"], "explanation": "x", "next_actions": ["a"], "drill": "b", "lesson": "c"}).to_string()]);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let v = rt.block_on(coach(&core, None, "I defined dp[i] as the best answer for prefix i but the transition double counted pairs.")).unwrap();
        assert_eq!(v["category"], "dp_transition");
        assert_eq!(v["secondary"], json!(["implementation"]));
    }

    #[test]
    fn structured_notes_are_unapproved_and_flag_inventions() {
        let (core, _) = core_with_mock(vec![json!({"key_observation": "the answer only depends on parity of the count", "technique": "Sprague Grundy theorem with nimbers and mex computation", "added_content": []}).to_string()]);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let v = rt.block_on(structure_notes(&core, None, "answer only depends on parity of count of odd piles")).unwrap();
        assert_eq!(v["approved"], false);
        assert!(v["possibly_invented"].as_array().unwrap().iter().any(|f| f["field"] == "technique"));
        let due = crate::srs::due(&core.db, 10).unwrap();
        assert!(due["due"].as_array().unwrap().is_empty());
    }
}
