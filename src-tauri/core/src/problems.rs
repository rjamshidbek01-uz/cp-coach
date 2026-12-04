use crate::db::{json_vec, Db};
use crate::error::{invalid, CoachError, Result};
use crate::taxonomy;
use crate::time::now_iso;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProblemRecord {
    pub platform: String,
    pub external_id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub contest_id: Option<String>,
    #[serde(default)]
    pub contest_name: Option<String>,
    #[serde(default)]
    pub contest_date: Option<String>,
    #[serde(default)]
    pub difficulty: Option<f64>,
    #[serde(default)]
    pub difficulty_label: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub time_limit_ms: Option<i64>,
    #[serde(default)]
    pub memory_limit_mb: Option<i64>,
    #[serde(default)]
    pub statement_lang: Option<String>,
    #[serde(default)]
    pub popularity: Option<i64>,
    #[serde(default)]
    pub division: Option<String>,
    /// Extra hint used only for difficulty calibration (USACO division, CSES section, oj.uz contest).
    #[serde(default)]
    pub calib_hint: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct UpsertStats {
    pub new: u32,
    pub updated: u32,
    pub duplicates: u32,
}

/// Assistance levels, ordered from least to most assistance.
pub const ASSISTANCE: &[&str] =
    &["independent", "small_hint", "multiple_hints", "editorial", "external_solution", "not_solved"];

pub fn assistance_rank(a: &str) -> usize {
    ASSISTANCE.iter().position(|x| *x == a).unwrap_or(0)
}

pub fn upsert(db: &Db, recs: &[ProblemRecord], source: &str) -> Result<UpsertStats> {
    let mut st = UpsertStats::default();
    let c = db.conn();
    let tx = c.unchecked_transaction()?;
    let now = now_iso();
    {
        let mut sel = tx.prepare_cached(
            "SELECT id,name,url,contest_name,difficulty,original_tags,topics,time_limit_ms,memory_limit_mb,popularity,contest_date,difficulty_label FROM problems WHERE platform=?1 AND external_id=?2",
        )?;
        for r in recs {
            if r.platform.is_empty() || r.external_id.is_empty() || r.name.trim().is_empty() {
                continue;
            }
            let (cal, conf) = taxonomy::calibrate(&r.platform, r.difficulty, r.calib_hint.as_deref().or(r.division.as_deref()));
            let mapped = taxonomy::map_tags(&r.tags);
            let tags_json = serde_json::to_string(&r.tags)?;
            let existing: Option<(i64, String, String, Option<String>, Option<f64>, String, String, Option<i64>, Option<i64>, Option<i64>, Option<String>, Option<String>)> = sel
                .query_row(params![r.platform, r.external_id], |row| {
                    Ok((
                        row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?,
                        row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?, row.get(10)?, row.get(11)?,
                    ))
                })
                .optional()?;
            match existing {
                None => {
                    tx.execute(
                        "INSERT INTO problems(platform,external_id,name,url,contest_id,contest_name,contest_date,difficulty,difficulty_label,calibrated_rating,calibration_confidence,original_tags,topics,time_limit_ms,memory_limit_mb,statement_lang,popularity,division,source,first_seen,updated_at)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?20)",
                        params![
                            r.platform, r.external_id, r.name.trim(), r.url, r.contest_id, r.contest_name, r.contest_date,
                            r.difficulty, r.difficulty_label, cal, conf, tags_json, serde_json::to_string(&mapped)?,
                            r.time_limit_ms, r.memory_limit_mb, r.statement_lang, r.popularity, r.division, source, now
                        ],
                    )?;
                    st.new += 1;
                }
                Some((id, name, url, cname, diff, otags, topics, tl, ml, pop, cdate, dlabel)) => {
                    let mut merged_topics: Vec<String> = json_vec(Some(topics));
                    for m in &mapped {
                        if !merged_topics.contains(m) {
                            merged_topics.push(m.clone());
                        }
                    }
                    let changed = name != r.name.trim()
                        || url != r.url
                        || (r.contest_name.is_some() && cname != r.contest_name)
                        || (r.difficulty.is_some() && diff != r.difficulty)
                        || (!r.tags.is_empty() && otags != tags_json)
                        || (r.time_limit_ms.is_some() && tl != r.time_limit_ms)
                        || (r.memory_limit_mb.is_some() && ml != r.memory_limit_mb)
                        || (r.contest_date.is_some() && cdate != r.contest_date)
                        || (r.difficulty_label.is_some() && dlabel != r.difficulty_label)
                        || (r.popularity.is_some() && pop != r.popularity && pop.map(|p| (p - r.popularity.unwrap()).abs() * 20 > p.max(1)).unwrap_or(true));
                    if changed {
                        tx.execute(
                            "UPDATE problems SET name=?2,url=?3,contest_id=COALESCE(?4,contest_id),contest_name=COALESCE(?5,contest_name),contest_date=COALESCE(?6,contest_date),
                             difficulty=COALESCE(?7,difficulty),difficulty_label=COALESCE(?8,difficulty_label),calibrated_rating=COALESCE(?9,calibrated_rating),
                             calibration_confidence=CASE WHEN ?9 IS NULL THEN calibration_confidence ELSE ?10 END,
                             original_tags=CASE WHEN ?11='[]' THEN original_tags ELSE ?11 END,topics=?12,time_limit_ms=COALESCE(?13,time_limit_ms),
                             memory_limit_mb=COALESCE(?14,memory_limit_mb),popularity=COALESCE(?15,popularity),division=COALESCE(?16,division),updated_at=?17
                             WHERE id=?1",
                            params![
                                id, r.name.trim(), r.url, r.contest_id, r.contest_name, r.contest_date, r.difficulty, r.difficulty_label,
                                cal, conf, tags_json, serde_json::to_string(&merged_topics)?, r.time_limit_ms, r.memory_limit_mb,
                                r.popularity, r.division, now
                            ],
                        )?;
                        st.updated += 1;
                    } else {
                        st.duplicates += 1;
                    }
                }
            }
        }
    }
    tx.commit()?;
    Ok(st)
}

pub fn find_id(db: &Db, platform: &str, external_id: &str) -> Result<Option<i64>> {
    Ok(db
        .conn()
        .query_row("SELECT id FROM problems WHERE platform=?1 AND external_id=?2", params![platform, external_id], |r| r.get(0))
        .optional()?)
}

const SELECT_COLS: &str = "p.id,p.platform,p.external_id,p.name,p.url,p.contest_id,p.contest_name,p.contest_date,p.difficulty,p.difficulty_label,
 p.calibrated_rating,p.calibration_confidence,p.original_tags,p.topics,p.time_limit_ms,p.memory_limit_mb,p.statement_lang,p.est_minutes,p.popularity,p.division,p.source,
 COALESCE(g.status,'unseen'),COALESCE(g.attempts,0),g.last_attempt_at,g.solved_at,g.assistance,COALESCE(g.hints_used,0),COALESCE(g.editorial_viewed,0),g.confidence,
 g.solve_minutes,g.notes,COALESCE(g.priority,0),COALESCE(g.judge_verified,0),g.verification_source";

pub fn row_to_json(r: &Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?,
        "platform": r.get::<_, String>(1)?,
        "external_id": r.get::<_, String>(2)?,
        "name": r.get::<_, String>(3)?,
        "url": r.get::<_, String>(4)?,
        "contest_id": r.get::<_, Option<String>>(5)?,
        "contest_name": r.get::<_, Option<String>>(6)?,
        "contest_date": r.get::<_, Option<String>>(7)?,
        "difficulty": r.get::<_, Option<f64>>(8)?,
        "difficulty_label": r.get::<_, Option<String>>(9)?,
        "rating": r.get::<_, Option<f64>>(10)?,
        "rating_confidence": r.get::<_, Option<f64>>(11)?,
        "tags": json_vec(r.get(12)?),
        "topics": json_vec(r.get(13)?),
        "time_limit_ms": r.get::<_, Option<i64>>(14)?,
        "memory_limit_mb": r.get::<_, Option<i64>>(15)?,
        "statement_lang": r.get::<_, Option<String>>(16)?,
        "est_minutes_override": r.get::<_, Option<i64>>(17)?,
        "popularity": r.get::<_, Option<i64>>(18)?,
        "division": r.get::<_, Option<String>>(19)?,
        "source": r.get::<_, String>(20)?,
        "status": r.get::<_, String>(21)?,
        "attempts": r.get::<_, i64>(22)?,
        "last_attempt_at": r.get::<_, Option<String>>(23)?,
        "solved_at": r.get::<_, Option<String>>(24)?,
        "assistance": r.get::<_, Option<String>>(25)?,
        "hints_used": r.get::<_, i64>(26)?,
        "editorial_viewed": r.get::<_, i64>(27)? != 0,
        "confidence": r.get::<_, Option<i64>>(28)?,
        "solve_minutes": r.get::<_, Option<i64>>(29)?,
        "notes": r.get::<_, Option<String>>(30)?,
        "priority": r.get::<_, i64>(31)?,
        "judge_verified": r.get::<_, i64>(32)? != 0,
        "verification_source": r.get::<_, Option<String>>(33)?,
    }))
}

pub fn get(db: &Db, id: i64) -> Result<Value> {
    let ability = ability(db);
    let c = db.conn();
    let sql = format!("SELECT {SELECT_COLS} FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id WHERE p.id=?1");
    let mut v = c
        .query_row(&sql, [id], row_to_json)
        .optional()?
        .ok_or_else(|| CoachError::NotFound(format!("problem {id}")))?;
    v["est_minutes"] = json!(v["est_minutes_override"].as_i64().or(taxonomy::estimate_minutes(v["rating"].as_f64(), ability)));
    Ok(v)
}

pub fn ability(db: &Db) -> f64 {
    crate::settings::get(db, "profile").ok().and_then(|p| p["current_cf_rating"].as_f64()).unwrap_or(1446.0)
}

#[derive(Debug, Default, Deserialize)]
pub struct SearchFilters {
    pub query: Option<String>,
    pub platforms: Option<Vec<String>>,
    pub min_rating: Option<f64>,
    pub max_rating: Option<f64>,
    pub topic: Option<String>,
    pub contest: Option<String>,
    pub max_minutes: Option<i64>,
    pub status: Option<String>,
    pub min_priority: Option<i64>,
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub fn search(db: &Db, f: &SearchFilters) -> Result<Value> {
    let mut where_ = vec!["1=1".to_string()];
    let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![];
    if let Some(q) = f.query.as_ref().filter(|q| !q.trim().is_empty()) {
        args.push(Box::new(format!("%{}%", q.trim())));
        let n = args.len();
        where_.push(format!("(p.name LIKE ?{n} OR p.external_id LIKE ?{n} OR p.contest_name LIKE ?{n})"));
    }
    if let Some(ps) = f.platforms.as_ref().filter(|p| !p.is_empty()) {
        let mut ph = vec![];
        for p in ps {
            args.push(Box::new(p.clone()));
            ph.push(format!("?{}", args.len()));
        }
        where_.push(format!("p.platform IN ({})", ph.join(",")));
    }
    if let Some(v) = f.min_rating {
        args.push(Box::new(v));
        where_.push(format!("p.calibrated_rating >= ?{}", args.len()));
    }
    if let Some(v) = f.max_rating {
        args.push(Box::new(v));
        where_.push(format!("p.calibrated_rating <= ?{}", args.len()));
    }
    if let Some(t) = f.topic.as_ref().filter(|t| !t.is_empty()) {
        args.push(Box::new(format!("%\"{t}\"%")));
        where_.push(format!("p.topics LIKE ?{}", args.len()));
    }
    if let Some(cn) = f.contest.as_ref().filter(|t| !t.is_empty()) {
        args.push(Box::new(format!("%{cn}%")));
        let n = args.len();
        where_.push(format!("(p.contest_name LIKE ?{n} OR p.contest_id LIKE ?{n})"));
    }
    if let Some(m) = f.max_minutes {
        // est = 30*exp((r-ability)/260) <= m  <=>  r <= ability + 260*ln(m/30)
        let bound = ability(db) + 260.0 * ((m as f64) / 30.0).ln();
        args.push(Box::new(bound));
        where_.push(format!("p.calibrated_rating IS NOT NULL AND p.calibrated_rating <= ?{}", args.len()));
    }
    match f.status.as_deref() {
        Some("solved") => where_.push("g.status='solved'".into()),
        Some("unsolved") => where_.push("COALESCE(g.status,'unseen')!='solved'".into()),
        Some("attempted") => where_.push("COALESCE(g.attempts,0)>0".into()),
        Some("attempted_unsolved") => where_.push("COALESCE(g.attempts,0)>0 AND COALESCE(g.status,'unseen')!='solved'".into()),
        Some("untouched") => where_.push("COALESCE(g.attempts,0)=0 AND COALESCE(g.status,'unseen')='unseen'".into()),
        _ => {}
    }
    if let Some(p) = f.min_priority {
        args.push(Box::new(p));
        where_.push(format!("COALESCE(g.priority,0) >= ?{}", args.len()));
    }
    let order = match f.sort.as_deref() {
        Some("rating_desc") => "p.calibrated_rating IS NULL, p.calibrated_rating DESC",
        Some("recent") => "p.contest_date IS NULL, p.contest_date DESC, p.id DESC",
        Some("priority") => "COALESCE(g.priority,0) DESC, p.calibrated_rating",
        Some("last_attempt") => "g.last_attempt_at IS NULL, g.last_attempt_at DESC",
        Some("name") => "p.name COLLATE NOCASE",
        _ => "p.calibrated_rating IS NULL, p.calibrated_rating ASC",
    };
    let limit = f.limit.unwrap_or(100).clamp(1, 500);
    let offset = f.offset.unwrap_or(0).max(0);
    let wsql = where_.join(" AND ");
    let ab = ability(db);
    let c = db.conn();
    let total: i64 = c.query_row(
        &format!("SELECT COUNT(*) FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id WHERE {wsql}"),
        rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())),
        |r| r.get(0),
    )?;
    let sql = format!(
        "SELECT {SELECT_COLS} FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id WHERE {wsql} ORDER BY {order} LIMIT {limit} OFFSET {offset}"
    );
    let mut st = c.prepare(&sql)?;
    let rows: Vec<Value> = st
        .query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), row_to_json)?
        .filter_map(|r| r.ok())
        .map(|mut v| {
            v["est_minutes"] = json!(v["est_minutes_override"].as_i64().or(taxonomy::estimate_minutes(v["rating"].as_f64(), ab)));
            v
        })
        .collect();
    Ok(json!({"total": total, "items": rows}))
}

pub fn facets(db: &Db) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare("SELECT platform, COUNT(*) FROM problems GROUP BY platform ORDER BY COUNT(*) DESC")?;
    let platforms: Vec<Value> = st
        .query_map([], |r| Ok(json!({"platform": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?})))?
        .filter_map(|r| r.ok())
        .collect();
    let topics: Vec<Value> = taxonomy::TOPICS.iter().map(|t| json!({"id": t.0, "name": t.1, "group": t.2})).collect();
    Ok(json!({"platforms": platforms, "topics": topics, "assistance_levels": ASSISTANCE}))
}

fn ensure_progress(tx: &rusqlite::Connection, pid: i64) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO problem_progress(problem_id,updated_at) VALUES(?1,?2)",
        params![pid, now_iso()],
    )?;
    Ok(())
}

#[derive(Debug, Deserialize, Default)]
pub struct AttemptInput {
    pub problem_id: i64,
    /// solved | failed | partial | abandoned
    pub outcome: String,
    pub minutes: Option<i64>,
    pub assistance: Option<String>,
    pub hints_used: Option<i64>,
    pub editorial: Option<bool>,
    pub confidence: Option<i64>,
    pub learned: Option<String>,
    pub mistake_category: Option<String>,
    pub task_id: Option<i64>,
    pub source: Option<String>,
    pub at: Option<String>,
}

/// Evidence-based minimum assistance for a problem: hints delivered through the
/// AI hint ladder and deliberate editorial reveals are recorded by the app and
/// cannot be undone by self-reporting.
pub fn recorded_assistance(db: &Db, pid: i64) -> Result<(String, i64, bool)> {
    let c = db.conn();
    let hints: i64 = c
        .query_row("SELECT COALESCE(MAX(hint_level),0) FROM ai_threads WHERE kind='hint' AND problem_id=?1", [pid], |r| r.get(0))
        .unwrap_or(0);
    let editorial: i64 = c
        .query_row("SELECT COUNT(*) FROM editorial_access WHERE problem_id=?1 AND before_solving=1", [pid], |r| r.get(0))
        .unwrap_or(0);
    let solution: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM ai_threads WHERE kind='solution' AND problem_id=?1 AND solution_review_enabled=1 AND json_extract(context,'$.before_solving')=1",
            [pid],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let level = if solution > 0 {
        "external_solution"
    } else if editorial > 0 {
        "editorial"
    } else if hints >= 2 {
        "multiple_hints"
    } else if hints == 1 {
        "small_hint"
    } else {
        "independent"
    };
    Ok((level.to_string(), hints, editorial > 0 || solution > 0))
}

pub fn record_attempt(db: &Db, a: &AttemptInput) -> Result<Value> {
    if !["solved", "failed", "partial", "abandoned"].contains(&a.outcome.as_str()) {
        return invalid("outcome must be solved, failed, partial or abandoned");
    }
    get(db, a.problem_id)?;
    let (rec_level, rec_hints, rec_editorial) = recorded_assistance(db, a.problem_id)?;
    let mut claimed = a.assistance.clone().unwrap_or_else(|| "independent".into());
    if !ASSISTANCE.contains(&claimed.as_str()) {
        return invalid("unknown assistance level");
    }
    let hints = a.hints_used.unwrap_or(0).max(rec_hints);
    if hints >= 2 && assistance_rank(&claimed) < assistance_rank("multiple_hints") {
        claimed = "multiple_hints".into();
    } else if hints == 1 && assistance_rank(&claimed) < assistance_rank("small_hint") {
        claimed = "small_hint".into();
    }
    if a.editorial.unwrap_or(false) && assistance_rank(&claimed) < assistance_rank("editorial") {
        claimed = "editorial".into();
    }
    if assistance_rank(&rec_level) > assistance_rank(&claimed) {
        claimed = rec_level.clone();
    }
    let assistance = if a.outcome == "solved" { claimed } else { "not_solved".to_string() };
    let at = a.at.clone().unwrap_or_else(now_iso);
    let c = db.conn();
    let tx = c.unchecked_transaction()?;
    ensure_progress(&tx, a.problem_id)?;
    tx.execute(
        "INSERT INTO attempt_log(problem_id,task_id,at,minutes,outcome,assistance,hints_used,confidence,mistake_category,learned,source)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            a.problem_id, a.task_id, at, a.minutes, a.outcome, assistance, hints, a.confidence, a.mistake_category, a.learned,
            a.source.clone().unwrap_or_else(|| "manual".into())
        ],
    )?;
    let solved = a.outcome == "solved";
    tx.execute(
        "UPDATE problem_progress SET attempts=attempts+1,last_attempt_at=?2,
          status=CASE WHEN ?3 THEN 'solved' WHEN status='solved' THEN 'solved' ELSE 'attempted' END,
          solved_at=CASE WHEN ?3 AND solved_at IS NULL THEN ?2 ELSE solved_at END,
          assistance=CASE WHEN ?3 AND (solved_at IS NULL OR status!='solved') THEN ?4 ELSE COALESCE(assistance, CASE WHEN ?3 THEN ?4 ELSE NULL END) END,
          hints_used=MAX(hints_used,?5), editorial_viewed=MAX(editorial_viewed,?6),
          confidence=COALESCE(?7,confidence),
          solve_minutes=CASE WHEN ?3 THEN COALESCE(?8,solve_minutes) ELSE solve_minutes END,
          verification_source=CASE WHEN judge_verified=1 THEN verification_source ELSE 'manual' END,
          updated_at=?9 WHERE problem_id=?1",
        params![
            a.problem_id, at, solved, assistance, hints, (a.editorial.unwrap_or(false) || rec_editorial) as i64,
            a.confidence, a.minutes, now_iso()
        ],
    )?;
    tx.commit()?;
    drop(c);
    if solved {
        crate::srs::ensure_item(db, "problem", a.problem_id, a.confidence.unwrap_or(3))?;
    }
    Ok(json!({"problem": get(db, a.problem_id)?, "assistance_recorded": assistance, "evidence_level": rec_level}))
}

pub fn update_meta(db: &Db, id: i64, v: &Value) -> Result<Value> {
    get(db, id)?;
    let c = db.conn();
    ensure_progress(&c, id)?;
    if let Some(n) = v.get("notes") {
        c.execute("UPDATE problem_progress SET notes=?2, updated_at=?3 WHERE problem_id=?1", params![id, n.as_str(), now_iso()])?;
    }
    if let Some(p) = v.get("priority").and_then(|x| x.as_i64()) {
        c.execute("UPDATE problem_progress SET priority=?2 WHERE problem_id=?1", params![id, p.clamp(0, 3)])?;
    }
    if let Some(cf) = v.get("confidence").and_then(|x| x.as_i64()) {
        c.execute("UPDATE problem_progress SET confidence=?2 WHERE problem_id=?1", params![id, cf.clamp(1, 5)])?;
    }
    if let Some(ts) = v.get("topics").and_then(|x| x.as_array()) {
        let topics: Vec<String> = ts.iter().filter_map(|t| t.as_str().map(String::from)).collect();
        c.execute("UPDATE problems SET topics=?2 WHERE id=?1", params![id, serde_json::to_string(&topics)?])?;
    }
    if let Some(n) = v.get("name").and_then(|x| x.as_str()).map(str::trim).filter(|n| !n.is_empty()) {
        // Names collected from a platform are authoritative; only imported/manual entries can be renamed.
        c.execute("UPDATE problems SET name=?2 WHERE id=?1 AND source!='sync'", params![id, n])?;
    }
    if let Some(m) = v.get("est_minutes") {
        c.execute("UPDATE problems SET est_minutes=?2 WHERE id=?1", params![id, m.as_i64()])?;
    }
    drop(c);
    get(db, id)
}

/// Editorial protection: revealing an editorial/solution link is a deliberate,
/// logged action that affects how a later solve is classified.
pub fn reveal_editorial(db: &Db, id: i64, confirm: bool) -> Result<Value> {
    if !confirm {
        return invalid("editorial access requires explicit confirmation");
    }
    let p = get(db, id)?;
    let before = p["status"] != "solved";
    db.conn().execute(
        "INSERT INTO editorial_access(problem_id,at,before_solving) VALUES(?1,?2,?3)",
        params![id, now_iso(), before as i64],
    )?;
    if before {
        let c = db.conn();
        ensure_progress(&c, id)?;
        c.execute("UPDATE problem_progress SET editorial_viewed=1 WHERE problem_id=?1", [id])?;
    }
    Ok(json!({"url": editorial_url(&p), "counted_as_assistance": before}))
}

pub fn editorial_url(p: &Value) -> Option<String> {
    let platform = p["platform"].as_str()?;
    let ext = p["external_id"].as_str()?;
    let contest = p["contest_id"].as_str();
    match platform {
        "codeforces" => contest.map(|c| format!("https://codeforces.com/contest/{c}")),
        "atcoder" => contest.map(|c| format!("https://atcoder.jp/contests/{c}/editorial")),
        "usaco" => Some(format!("https://usaco.org/index.php?page=viewproblem2&cpid={ext}")),
        "dmoj" => Some(format!("https://dmoj.ca/problem/{ext}/editorial")),
        "robocontest" => Some(format!("https://robocontest.uz/tasks/{ext}/solution")),
        _ => None,
    }
}

pub fn add_manual(db: &Db, r: &ProblemRecord) -> Result<Value> {
    if r.name.trim().is_empty() || r.url.trim().is_empty() {
        return invalid("name and URL are required");
    }
    let mut rec = r.clone();
    if rec.platform.is_empty() {
        rec.platform = "other".into();
    }
    if rec.external_id.is_empty() {
        rec.external_id = rec.url.clone();
    }
    upsert(db, &[rec.clone()], "manual")?;
    let id = find_id(db, &rec.platform, &rec.external_id)?.ok_or_else(|| CoachError::Other("insert failed".into()))?;
    get(db, id)
}

/// Import problems from CSV (header: platform,external_id,name,url[,difficulty,tags,contest_name]).
pub fn import_csv(db: &Db, text: &str) -> Result<Value> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).trim(csv::Trim::All).from_reader(text.as_bytes());
    let headers = rdr.headers()?.clone();
    let idx = |name: &str| headers.iter().position(|h| h.eq_ignore_ascii_case(name));
    let (ip, ie, inm, iu) = (idx("platform"), idx("external_id").or(idx("id")), idx("name"), idx("url"));
    let (id_, it, ic) = (idx("difficulty"), idx("tags"), idx("contest_name").or(idx("contest")));
    if inm.is_none() || iu.is_none() {
        return invalid("CSV must have at least 'name' and 'url' columns");
    }
    let mut recs = vec![];
    let mut errors = vec![];
    for (line, row) in rdr.records().enumerate() {
        let row = match row {
            Ok(r) => r,
            Err(e) => {
                errors.push(format!("row {}: {e}", line + 2));
                continue;
            }
        };
        let get = |i: Option<usize>| i.and_then(|i| row.get(i)).map(|s| s.to_string()).filter(|s| !s.is_empty());
        let url = get(iu).unwrap_or_default();
        let parsed = crate::sources::url_import::parse_url(&url);
        let platform = get(ip).or(parsed.as_ref().map(|p| p.0.clone())).unwrap_or_else(|| "other".into());
        let ext = get(ie).or(parsed.as_ref().map(|p| p.1.clone())).unwrap_or_else(|| url.clone());
        recs.push(ProblemRecord {
            platform,
            external_id: ext,
            name: get(inm).unwrap_or_default(),
            url,
            difficulty: get(id_).and_then(|d| d.parse().ok()),
            tags: get(it).map(|t| t.split(|c| c == ';' || c == '|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default(),
            contest_name: get(ic),
            ..Default::default()
        });
    }
    let st = upsert(db, &recs, "csv")?;
    Ok(json!({"stats": st, "errors": errors}))
}

pub fn import_json(db: &Db, text: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(text)?;
    let arr = v.get("problems").cloned().unwrap_or(v);
    let recs: Vec<ProblemRecord> = serde_json::from_value(arr)
        .map_err(|e| CoachError::Invalid(format!("expected an array of problems: {e}")))?;
    let st = upsert(db, &recs, "json")?;
    Ok(json!({"stats": st}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str, name: &str) -> ProblemRecord {
        ProblemRecord {
            platform: "codeforces".into(),
            external_id: id.into(),
            name: name.into(),
            url: format!("https://codeforces.com/problemset/problem/{id}"),
            difficulty: Some(1500.0),
            tags: vec!["dp".into()],
            ..Default::default()
        }
    }

    #[test]
    fn upsert_dedupes() {
        let db = Db::open_in_memory().unwrap();
        let s = upsert(&db, &[rec("1A", "Theatre Square"), rec("1B", "Spreadsheets")], "sync").unwrap();
        assert_eq!((s.new, s.updated, s.duplicates), (2, 0, 0));
        let s = upsert(&db, &[rec("1A", "Theatre Square"), rec("1B", "Spreadsheets")], "sync").unwrap();
        assert_eq!((s.new, s.updated, s.duplicates), (0, 0, 2));
        let mut changed = rec("1A", "Theatre Square");
        changed.difficulty = Some(1000.0);
        let s = upsert(&db, &[changed], "sync").unwrap();
        assert_eq!((s.new, s.updated), (0, 1));
        let n: i64 = db.conn().query_row("SELECT COUNT(*) FROM problems", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn assisted_solve_is_never_independent() {
        let db = Db::open_in_memory().unwrap();
        upsert(&db, &[rec("1A", "Theatre Square")], "sync").unwrap();
        let id = find_id(&db, "codeforces", "1A").unwrap().unwrap();
        // simulate one AI hint delivered before solving
        db.conn()
            .execute(
                "INSERT INTO ai_threads(kind,problem_id,hint_level,created_at,updated_at) VALUES('hint',?1,1,'x','x')",
                [id],
            )
            .unwrap();
        let r = record_attempt(
            &db,
            &AttemptInput { problem_id: id, outcome: "solved".into(), assistance: Some("independent".into()), ..Default::default() },
        )
        .unwrap();
        assert_eq!(r["assistance_recorded"], "small_hint");
        // editorial reveal escalates further
        let mut r2 = rec("1B", "Spreadsheets");
        r2.contest_id = Some("1".into());
        upsert(&db, &[r2], "sync").unwrap();
        let id2 = find_id(&db, "codeforces", "1B").unwrap().unwrap();
        assert!(reveal_editorial(&db, id2, false).is_err());
        reveal_editorial(&db, id2, true).unwrap();
        let r = record_attempt(&db, &AttemptInput { problem_id: id2, outcome: "solved".into(), ..Default::default() }).unwrap();
        assert_eq!(r["assistance_recorded"], "editorial");
    }

    #[test]
    fn search_filters() {
        let db = Db::open_in_memory().unwrap();
        let mut a = rec("2A", "Easy");
        a.difficulty = Some(1000.0);
        let mut b = rec("2B", "Hard");
        b.difficulty = Some(2200.0);
        b.tags = vec!["graphs".into()];
        upsert(&db, &[a, b], "sync").unwrap();
        let r = search(&db, &SearchFilters { min_rating: Some(1500.0), ..Default::default() }).unwrap();
        assert_eq!(r["total"], 1);
        let r = search(&db, &SearchFilters { topic: Some("graphs".into()), ..Default::default() }).unwrap();
        assert_eq!(r["items"][0]["name"], "Hard");
    }

    #[test]
    fn csv_import() {
        let db = Db::open_in_memory().unwrap();
        let csv = "name,url,difficulty,tags\nTheatre Square,https://codeforces.com/problemset/problem/1/A,1000,math;implementation\n";
        let r = import_csv(&db, csv).unwrap();
        assert_eq!(r["stats"]["new"], 1);
        assert!(find_id(&db, "codeforces", "1A").unwrap().is_some());
    }
}
