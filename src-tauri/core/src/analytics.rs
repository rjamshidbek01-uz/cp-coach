//! Analytics: topic confidence, ability estimate, weakness detection,
//! Training Quality Index and weekly reports. Everything here is computed
//! from recorded data; sections report their sample sizes and say so when
//! the data are insufficient.

use crate::db::{json_vec, Db};
use crate::error::Result;
use crate::taxonomy::{self, GROUPS};
use crate::time::{iso, local_to_utc, now, parse, parse_date, week_start};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn assistance_value(a: &str) -> f64 {
    match a {
        "independent" => 1.0,
        "small_hint" => 0.6,
        "multiple_hints" => 0.35,
        "editorial" => 0.15,
        "external_solution" => 0.1,
        _ => 0.0,
    }
}

/// Minimum attempts before any label other than "insufficient data".
pub const MIN_SAMPLE: usize = 4;
/// Minimum attempts before a topic may be called "strong".
pub const STRONG_SAMPLE: usize = 8;

#[derive(Debug, Clone, Serialize)]
pub struct AttemptRow {
    pub problem_id: i64,
    pub name: String,
    pub platform: String,
    pub at: DateTime<Utc>,
    pub minutes: Option<i64>,
    pub outcome: String,
    pub assistance: String,
    pub hints: i64,
    pub mistake: Option<String>,
    pub rating: Option<f64>,
    pub topics: Vec<String>,
    pub judge_only: bool,
    pub has_notes: bool,
}

/// Upper bound rounded up to the next whole second (timestamps are stored at second precision).
fn ceil_iso(t: DateTime<Utc>) -> String {
    use chrono::Timelike;
    if t.nanosecond() == 0 { iso(t) } else { iso(t.with_nanosecond(0).unwrap() + Duration::seconds(1)) }
}

pub fn attempts(db: &Db, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<AttemptRow>> {
    let to_s = ceil_iso(to);
    let c = db.conn();
    let mut out = vec![];
    let mut st = c.prepare(
        "SELECT a.problem_id,p.name,p.platform,a.at,a.minutes,a.outcome,a.assistance,a.hints_used,a.mistake_category,p.calibrated_rating,p.topics,
           (a.learned IS NOT NULL AND length(a.learned)>0) OR EXISTS(SELECT 1 FROM observations o WHERE o.problem_id=a.problem_id) OR EXISTS(SELECT 1 FROM mistakes m WHERE m.problem_id=a.problem_id)
         FROM attempt_log a JOIN problems p ON p.id=a.problem_id WHERE a.at>=?1 AND a.at<?2 ORDER BY a.at",
    )?;
    let rows = st.query_map(params![iso(from), to_s], |r| {
        Ok(AttemptRow {
            problem_id: r.get(0)?, name: r.get(1)?, platform: r.get(2)?, at: parse(&r.get::<_, String>(3)?).unwrap_or_else(now),
            minutes: r.get(4)?, outcome: r.get(5)?, assistance: r.get(6)?, hints: r.get(7)?, mistake: r.get(8)?, rating: r.get(9)?,
            topics: json_vec(r.get(10)?), judge_only: false, has_notes: r.get::<_, i64>(11)? != 0,
        })
    })?;
    out.extend(rows.filter_map(|r| r.ok()));
    // Judge-verified solves with no self-recorded attempt: assistance unknown.
    let mut st = c.prepare(
        "SELECT g.problem_id,p.name,p.platform,g.solved_at,p.calibrated_rating,p.topics FROM problem_progress g JOIN problems p ON p.id=g.problem_id
         WHERE g.judge_verified=1 AND g.solved_at>=?1 AND g.solved_at<?2 AND NOT EXISTS(SELECT 1 FROM attempt_log a WHERE a.problem_id=g.problem_id)",
    )?;
    let rows = st.query_map(params![iso(from), to_s], |r| {
        Ok(AttemptRow {
            problem_id: r.get(0)?, name: r.get(1)?, platform: r.get(2)?, at: parse(&r.get::<_, String>(3)?).unwrap_or_else(now),
            minutes: None, outcome: "solved".into(), assistance: "unknown".into(), hints: 0, mistake: None, rating: r.get(4)?,
            topics: json_vec(r.get(5)?), judge_only: true, has_notes: false,
        })
    })?;
    out.extend(rows.filter_map(|r| r.ok()));
    out.sort_by_key(|a| a.at);
    Ok(out)
}

fn value_weight(a: &AttemptRow, ability: f64, end: DateTime<Utc>) -> (f64, f64) {
    let v = if a.judge_only { 0.6 } else if a.outcome == "solved" { assistance_value(&a.assistance) } else { 0.0 };
    let diff_w = match a.rating {
        Some(r) => (1.0 + (r - ability) / 400.0).clamp(0.4, 1.6),
        None => 0.8,
    };
    let age_days = (end - a.at).num_days().max(0) as f64;
    let recency = 0.5f64.powf(age_days / 60.0);
    let w = diff_w * recency * if a.judge_only { 0.5 } else { 1.0 };
    (v, w)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TopicStat {
    pub key: String,
    pub name: String,
    pub attempts: usize,
    pub solved: usize,
    pub independent: usize,
    pub hinted: usize,
    pub editorial: usize,
    pub unknown_assistance: usize,
    pub failed: usize,
    pub score: f64,
    pub ci_low: f64,
    pub ci_high: f64,
    pub label: String,
    pub avg_rating: Option<f64>,
    pub last_at: Option<String>,
}

pub fn label(score: f64, n: usize) -> &'static str {
    if n < MIN_SAMPLE {
        "insufficient data"
    } else if score < 0.4 {
        "weak"
    } else if score < 0.62 {
        "developing"
    } else if score < 0.8 || n < STRONG_SAMPLE {
        "solid"
    } else {
        "strong"
    }
}

fn finish(stat: &mut TopicStat, sum_vw: f64, sum_w: f64, ratings: &[f64]) {
    // Beta(1,1) prior on the weighted success rate.
    stat.score = (sum_vw + 1.0) / (sum_w + 2.0);
    let n_eff = sum_w + 2.0;
    let half = 1.64 * (stat.score * (1.0 - stat.score) / n_eff).sqrt();
    stat.ci_low = (stat.score - half).max(0.0);
    stat.ci_high = (stat.score + half).min(1.0);
    stat.label = label(stat.score, stat.attempts).to_string();
    stat.avg_rating = if ratings.is_empty() { None } else { Some(ratings.iter().sum::<f64>() / ratings.len() as f64) };
}

/// Topic and group statistics using all attempts up to `end`.
pub fn topic_stats(db: &Db, end: DateTime<Utc>) -> Result<(Vec<TopicStat>, Vec<TopicStat>)> {
    let ability = crate::problems::ability(db);
    let rows = attempts(db, end - Duration::days(365 * 3), end)?;
    let mut acc: HashMap<String, (TopicStat, f64, f64, Vec<f64>)> = HashMap::new();
    let mut gacc: HashMap<String, (TopicStat, f64, f64, Vec<f64>)> = HashMap::new();
    for a in &rows {
        let (v, w) = value_weight(a, ability, end);
        let mut groups: HashSet<&str> = HashSet::new();
        for t in &a.topics {
            if let Some(g) = taxonomy::group_of(t) {
                groups.insert(g);
            }
            let e = acc.entry(t.clone()).or_insert_with(|| (TopicStat { key: t.clone(), name: taxonomy::topic_name(t), ..Default::default() }, 0.0, 0.0, vec![]));
            bump(e, a, v, w);
        }
        for g in groups {
            let name = GROUPS.iter().find(|x| x.0 == g).map(|x| x.1).unwrap_or(g);
            let e = gacc.entry(g.to_string()).or_insert_with(|| (TopicStat { key: g.to_string(), name: name.to_string(), ..Default::default() }, 0.0, 0.0, vec![]));
            bump(e, a, v, w);
        }
    }
    let collect = |m: HashMap<String, (TopicStat, f64, f64, Vec<f64>)>| -> Vec<TopicStat> {
        let mut v: Vec<TopicStat> = m
            .into_values()
            .map(|(mut s, vw, w, r)| {
                finish(&mut s, vw, w, &r);
                s
            })
            .collect();
        v.sort_by(|a, b| b.attempts.cmp(&a.attempts));
        v
    };
    let mut groups = collect(gacc);
    // Include groups with no data so the UI can show coverage gaps.
    for (g, name) in GROUPS {
        if !groups.iter().any(|x| x.key == *g) {
            let mut s = TopicStat { key: g.to_string(), name: name.to_string(), ..Default::default() };
            finish(&mut s, 0.0, 0.0, &[]);
            groups.push(s);
        }
    }
    Ok((collect(acc), groups))
}

fn bump(e: &mut (TopicStat, f64, f64, Vec<f64>), a: &AttemptRow, v: f64, w: f64) {
    let s = &mut e.0;
    s.attempts += 1;
    if a.outcome == "solved" {
        s.solved += 1;
        match a.assistance.as_str() {
            "independent" => s.independent += 1,
            "small_hint" | "multiple_hints" => s.hinted += 1,
            "editorial" | "external_solution" => s.editorial += 1,
            "unknown" => s.unknown_assistance += 1,
            _ => {}
        }
    } else {
        s.failed += 1;
    }
    let at = iso(a.at);
    if s.last_at.as_deref().map(|l| l < at.as_str()).unwrap_or(true) {
        s.last_at = Some(at);
    }
    e.1 += v * w;
    e.2 += w;
    if let Some(r) = a.rating {
        e.3.push(r);
    }
}

/// Maximum-likelihood estimate of the rating at which you solve ~50% independently,
/// shrunk towards the profile rating. Returns (estimate, sample size).
pub fn ability_estimate(db: &Db, end: DateTime<Utc>) -> Result<(f64, usize)> {
    let prior = crate::problems::ability(db);
    let rows: Vec<AttemptRow> = attempts(db, end - Duration::days(90), end)?.into_iter().filter(|a| a.rating.is_some() && !a.judge_only).collect();
    if rows.len() < 6 {
        return Ok((prior, rows.len()));
    }
    let mut best = (prior, f64::MIN);
    let mut theta = 800.0;
    while theta <= 3500.0 {
        let mut ll = -((theta - prior) / 300.0).powi(2) / 2.0;
        for a in &rows {
            let y = if a.outcome == "solved" { assistance_value(&a.assistance) } else { 0.0 };
            let p = 1.0 / (1.0 + ((a.rating.unwrap() - theta) / 200.0).exp());
            let p = p.clamp(1e-4, 1.0 - 1e-4);
            ll += y * p.ln() + (1.0 - y) * (1.0 - p).ln();
        }
        if ll > best.1 {
            best = (theta, ll);
        }
        theta += 10.0;
    }
    Ok((best.0, rows.len()))
}

// ---------------- Training Quality Index ----------------

pub const TQI_COMPONENTS: &[(&str, &str)] = &[
    ("independent", "Independent solving"),
    ("retention", "Retention & recall"),
    ("progression", "Difficulty progression"),
    ("coverage", "Topic coverage"),
    ("contest", "Contest execution"),
    ("reflection", "Reflection & mistake analysis"),
];

pub fn tqi(db: &Db, end: DateTime<Utc>) -> Result<Value> {
    let cfg = crate::settings::get(db, "tqi")?;
    let window = cfg["window_days"].as_i64().unwrap_or(28).clamp(7, 120);
    let start = end - Duration::days(window);
    let ability = crate::problems::ability(db);
    let rows: Vec<AttemptRow> = attempts(db, start, end)?.into_iter().filter(|a| !a.judge_only).collect();
    let mut comps: BTreeMap<&str, Value> = BTreeMap::new();

    // Independent solving: difficulty-weighted assistance credit. Easy problems
    // (well below your level) carry little weight, so volume of easy solves barely moves it.
    {
        let (mut num, mut den) = (0.0, 0.0);
        for a in &rows {
            let r = a.rating.unwrap_or(ability);
            let d = if r < ability - 200.0 { 0.25 } else { (0.6 + (r - ability) / 500.0).clamp(0.6, 1.4) };
            let d = if a.outcome != "solved" && r > ability + 400.0 { d * 0.5 } else { d };
            let v = if a.outcome == "solved" { assistance_value(&a.assistance) } else { 0.0 };
            num += v * d;
            den += d;
        }
        let n = rows.len();
        comps.insert("independent", comp(if n >= MIN_SAMPLE && den > 0.0 { Some(100.0 * num / den) } else { None }, n,
            "Σ(assistance credit × difficulty weight) / Σ(difficulty weight). Credit: independent 1, small hint 0.6, multiple hints 0.35, editorial 0.15, external 0.1, unsolved 0. Weight 0.25 for problems >200 below your level, up to 1.4 for harder ones."));
    }
    // Retention
    {
        let c = db.conn();
        let (n, avg): (i64, Option<f64>) = c.query_row(
            "SELECT COUNT(*), AVG(CASE outcome WHEN 'independent' THEN accuracy WHEN 'partial' THEN accuracy*0.6 WHEN 'needed_reminder' THEN accuracy*0.3 ELSE 0 END) FROM recall_attempts WHERE at>=?1 AND at<?2",
            params![iso(start), ceil_iso(end)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        comps.insert("retention", comp(if n >= 3 { avg } else { None }, n as usize,
            "Average recall score: accuracy × (1 independent, 0.6 partial, 0.3 needed reminder, 0 forgot)."));
    }
    // Progression
    {
        let rated: Vec<f64> = rows.iter().filter_map(|a| a.rating).collect();
        let v = if rated.len() >= MIN_SAMPLE {
            let avg = rated.iter().sum::<f64>() / rated.len() as f64;
            Some((50.0 + (avg - ability) / 6.0).clamp(0.0, 100.0))
        } else {
            None
        };
        comps.insert("progression", comp(v, rated.len(),
            "50 + (average rating of attempted problems − your level) / 6, clamped to 0–100: working ~300 above your level scores 100, at your level 50."));
    }
    // Coverage
    {
        let groups: HashSet<&str> = rows.iter().flat_map(|a| a.topics.iter().filter_map(|t| taxonomy::group_of(t))).filter(|g| *g != "implementation").collect();
        let total = GROUPS.iter().filter(|g| g.0 != "implementation").count();
        comps.insert("coverage", comp(if rows.len() >= MIN_SAMPLE { Some(100.0 * groups.len() as f64 / total as f64) } else { None }, rows.len(),
            "Share of the 13 topic groups (excluding implementation) practised in the window."));
    }
    // Contest execution
    {
        let ids: Vec<i64> = {
            let c = db.conn();
            let mut st = c.prepare("SELECT id FROM contest_participation WHERE started_at>=?1 AND started_at<?2 AND status='finished'")?;
            let r = st.query_map(params![iso(start), ceil_iso(end)], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
            r
        };
        let scores: Vec<f64> = ids.iter().filter_map(|id| crate::contests::analyse(db, *id).ok()).filter_map(|a| a["execution_score"].as_f64()).collect();
        // One contest is too noisy to say anything about execution.
        let v = if scores.len() < 2 { None } else { Some(scores.iter().sum::<f64>() / scores.len() as f64) };
        comps.insert("contest", comp(v, scores.len(), "Average execution score of analysed contests (order quality, productive time, start choice, switching)."));
    }
    // Reflection
    {
        let n = rows.len();
        let documented = rows.iter().filter(|a| a.has_notes).count();
        comps.insert("reflection", comp(if n >= MIN_SAMPLE { Some(100.0 * documented as f64 / n as f64) } else { None }, n,
            "Share of attempts with a recorded lesson, observation or mistake entry."));
    }
    let weights = &cfg["weights"];
    let (mut num, mut den, mut total_w) = (0.0, 0.0, 0.0);
    let mut excluded = vec![];
    for (k, _) in TQI_COMPONENTS {
        let w = weights[*k].as_f64().unwrap_or(0.0);
        total_w += w;
        match comps[k]["value"].as_f64() {
            Some(v) => {
                num += w * v;
                den += w;
            }
            None => excluded.push(*k),
        }
    }
    // A headline number built from a small slice of the weights would be misleading.
    let coverage = if total_w > 0.0 { den / total_w } else { 0.0 };
    let index = if den > 0.0 && coverage >= 0.5 { Some((num / den * 10.0).round() / 10.0) } else { None };
    let consistency = consistency(db, start, end)?;
    Ok(json!({
        "index": index, "weight_coverage": coverage, "window_days": window, "components": comps, "weights": weights, "excluded_for_insufficient_data": excluded,
        "formula": "TQI = Σ(weight_k × component_k) / Σ(weight_k), summed over components that have enough data. Components without data are excluded rather than counted as zero; the index is shown only when the included components carry at least half of the total weight.",
        "consistency": consistency,
    }))
}

fn comp(v: Option<f64>, n: usize, how: &str) -> Value {
    json!({"value": v.map(|x| (x * 10.0).round() / 10.0), "sample_size": n, "sufficient": v.is_some(), "how": how})
}

/// Training consistency that does not punish rest: being active on 70% of
/// non-rest days already scores 100; days are capped so overtraining is not rewarded.
pub fn consistency(db: &Db, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let planning = crate::settings::get(db, "planning")?;
    let rest: Vec<i64> = planning["rest_days"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    let sd = crate::time::local_date(start, off);
    let ed = crate::time::local_date(end - Duration::seconds(1), off);
    let mut active = 0;
    let mut eligible = 0;
    let mut d = sd;
    while d <= ed {
        let from = local_to_utc(d, 0, off);
        let to = from + Duration::days(1);
        if !rest.contains(&(crate::time::dow(d) as i64)) {
            eligible += 1;
        }
        let focus = crate::focus::focused_seconds_between(db, from, to)? / 60;
        let n: i64 = db.conn().query_row("SELECT COUNT(*) FROM attempt_log WHERE at>=?1 AND at<?2", params![iso(from), ceil_iso(to)], |r| r.get(0))?;
        if focus >= 20 || n > 0 {
            active += 1;
        }
        d += Duration::days(1);
    }
    let target = (eligible as f64 * 0.7).max(1.0);
    Ok(json!({"active_days": active, "eligible_days": eligible, "score": ((active as f64 / target).min(1.0) * 100.0).round(),
              "how": "active days / (70% of non-rest days), capped at 100. Rest days are never penalised."}))
}

// ---------------- weaknesses ----------------

#[derive(Debug, Clone, Serialize)]
pub struct Weakness {
    pub key: String,
    pub title: String,
    pub category: String,
    pub severity: f64,
    pub sample_size: usize,
    pub evidence: Vec<String>,
    pub why_it_matters: String,
    pub strategy: String,
    pub topic: Option<String>,
    pub practice: Vec<Value>,
    pub trend: Option<Value>,
}

pub fn weaknesses(db: &Db, end: DateTime<Utc>, with_practice: bool) -> Result<(Vec<Weakness>, Vec<String>)> {
    let (topics, groups) = topic_stats(db, end)?;
    let recent = attempts(db, end - Duration::days(56), end)?;
    let ability = crate::problems::ability(db);
    let mut out: Vec<Weakness> = vec![];
    let mut insufficient: Vec<String> = vec![];
    let mistakes: Vec<(String, Option<String>)> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT category, topic FROM mistakes WHERE created_at>=?1")?;
        let r = st.query_map([iso(end - Duration::days(56))], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
        r
    };
    let mut mcount: HashMap<String, usize> = HashMap::new();
    for (c, _) in &mistakes {
        *mcount.entry(c.clone()).or_default() += 1;
    }
    for a in &recent {
        if let Some(m) = &a.mistake {
            *mcount.entry(m.clone()).or_default() += 1;
        }
    }

    // Hint dependence per group
    for g in &groups {
        if g.solved >= 5 {
            let assisted = g.hinted + g.editorial;
            let share = assisted as f64 / g.solved as f64;
            if share >= 0.5 {
                out.push(Weakness {
                    key: format!("hint_dependence:{}", g.key),
                    title: format!("{}: you solve problems after hints but rarely independently", g.name),
                    category: "observation".into(),
                    severity: share,
                    sample_size: g.solved,
                    evidence: vec![format!("{assisted} of {} solved {} problems used hints or an editorial ({:.0}%).", g.solved, g.name, share * 100.0),
                                   format!("Independent solves: {}.", g.independent)],
                    why_it_matters: "In TST rounds there are no hints; the bottleneck is finding the observation yourself.".into(),
                    strategy: "Delay hints: work at least 40–60 minutes and write down two candidate observations before asking for Hint 1. Prefer problems slightly easier than now so independent solves are achievable.".into(),
                    topic: Some(g.key.clone()),
                    practice: vec![],
                    trend: None,
                });
            }
        } else if g.attempts > 0 {
            insufficient.push(format!("{}: only {} attempts — not enough to judge hint dependence.", g.name, g.attempts));
        }
    }
    // Weak / strong groups
    for g in &groups {
        if g.attempts >= 5 && g.score < 0.4 {
            out.push(Weakness {
                key: format!("weak_group:{}", g.key),
                title: format!("Low success in {}", g.name),
                category: "theory".into(),
                severity: 1.0 - g.score,
                sample_size: g.attempts,
                evidence: vec![format!("Confidence {:.0}% (range {:.0}–{:.0}%) over {} attempts; {} independent, {} assisted, {} failed.",
                    g.score * 100.0, g.ci_low * 100.0, g.ci_high * 100.0, g.attempts, g.independent, g.hinted + g.editorial, g.failed)],
                why_it_matters: "Olympiad sets usually span several areas; one weak area caps your total score.".into(),
                strategy: "Revise the theory first (check prerequisites in the Knowledge Graph), then a topic-focused block at a difficulty slightly below your level, moving up only after two independent solves.".into(),
                topic: Some(g.key.clone()),
                practice: vec![],
                trend: None,
            });
        }
    }
    // Mistake categories
    let cat_rules: &[(&str, usize, &str, &str, &str)] = &[
        ("observation", 3, "Difficulty finding key observations", "Most olympiad problems hinge on one observation; techniques alone are not enough.", "After each attempt, write the observation you were missing in the Observation Notebook and review it with active recall. Practise with small cases by hand before coding."),
        ("technique_recognition", 3, "Not recognising when a known technique applies", "Knowing a technique is useless if you do not see it in a new statement.", "Do 'recognition drills': read 5–8 statements, decide the technique in 5 minutes without solving, then check. Use mixed sessions instead of topic-labelled ones."),
        ("dp_transition", 2, "DP state/transition mistakes", "Wrong states make DP solutions fail late, costing a lot of contest time.", "Before coding, write the state, its meaning, transitions and base cases on paper; verify on a tiny example."),
        ("implementation", 3, "Implementation errors", "Bugs turn solved ideas into lost points under time pressure.", "Write a stress-test template (brute force + random generator) and use it for every rejected submission; keep a personal bug checklist."),
        ("complexity", 2, "Complexity analysis mistakes", "TLE on olympiad subtasks loses full points.", "Estimate operations before coding (n, q limits × per-operation cost) and write the bound next to the code."),
        ("proof", 2, "Incorrect proofs / unjustified greedy", "Unproven greedy ideas fail on hidden tests.", "Try to find a counterexample with a brute force before trusting a greedy; practise exchange arguments."),
        ("theory", 2, "Gaps in theoretical understanding", "Missing theory blocks whole problem families.", "Use the Concept Tutor and the prerequisite graph to revise the underlying theory before more problems."),
        ("time_management", 2, "Contest time management", "TST is a long contest where allocation decides the score.", "Use the contest timeline tracker and set checkpoints; read all problems first."),
        ("edge_case", 3, "Missed edge cases", "Edge cases cost full test groups in olympiad scoring.", "Before submitting, list n=1, equal values, max limits, overflow and empty cases."),
    ];
    for (cat, min, title, why, strat) in cat_rules {
        let n = mcount.get(*cat).copied().unwrap_or(0);
        if n >= *min {
            out.push(Weakness {
                key: format!("mistake:{cat}"),
                title: title.to_string(),
                category: cat.to_string(),
                severity: (n as f64 / 8.0).min(1.0),
                sample_size: n,
                evidence: vec![format!("{n} recorded mistakes of this type in the last 8 weeks (notebook + attempt records).")],
                why_it_matters: why.to_string(),
                strategy: strat.to_string(),
                topic: mistakes.iter().filter(|m| m.0 == *cat).filter_map(|m| m.1.clone()).next(),
                practice: vec![],
                trend: None,
            });
        } else if n > 0 {
            insufficient.push(format!("Only {n} '{cat}' mistake(s) recorded — not treated as a pattern yet."));
        }
    }
    // Overreach: too much time beyond current level
    let hard: Vec<&AttemptRow> = recent.iter().filter(|a| a.rating.map(|r| r > ability + 450.0).unwrap_or(false) && !a.judge_only).collect();
    if hard.len() >= 4 {
        let success = hard.iter().filter(|a| a.outcome == "solved" && assistance_value(&a.assistance) >= 0.6).count();
        let mins: Vec<i64> = hard.iter().filter_map(|a| a.minutes).collect();
        let avg = if mins.is_empty() { 0.0 } else { mins.iter().sum::<i64>() as f64 / mins.len() as f64 };
        if (success as f64) / (hard.len() as f64) < 0.25 && avg >= 75.0 {
            out.push(Weakness {
                key: "overreach".into(),
                title: "Spending too long on problems far beyond your current level".into(),
                category: "time_management".into(),
                severity: 0.6,
                sample_size: hard.len(),
                evidence: vec![format!("{} attempts rated >{:.0}; {} solved independently or with one hint; average {avg:.0} min each.", hard.len(), ability + 450.0, success)],
                why_it_matters: "Very hard problems give little learning per hour when you cannot reach the key idea; the time is better spent slightly above your level.".into(),
                strategy: "Keep most practice in the band +100…+350 above your level; cap very hard problems at 60–90 minutes, then take Hint 1 and log the observation.".into(),
                topic: None,
                practice: vec![],
                trend: None,
            });
        }
    }
    // Prerequisite gaps for weak topics
    for t in topics.iter().filter(|t| t.attempts >= MIN_SAMPLE && t.score < 0.45) {
        let gaps = crate::graph::prerequisite_gaps(db, &t.key, &topics)?;
        if !gaps.is_empty() {
            let names: Vec<String> = gaps.iter().map(|g| g["name"].as_str().unwrap_or("").to_string()).collect();
            out.push(Weakness {
                key: format!("prereq_gap:{}", t.key),
                title: format!("{} may be limited by prerequisites: {}", t.name, names.join(", ")),
                category: "theory".into(),
                severity: 0.7,
                sample_size: t.attempts,
                evidence: vec![format!("{}: {:.0}% confidence over {} attempts.", t.name, t.score * 100.0, t.attempts)]
                    .into_iter()
                    .chain(gaps.iter().map(|g| format!("Prerequisite {}: {}", g["name"].as_str().unwrap_or(""), g["reason"].as_str().unwrap_or(""))))
                    .collect(),
                why_it_matters: "Struggling with an advanced technique is often a gap in what it builds on, not a lack of hard problems.".into(),
                strategy: "Revise the prerequisites first (a short revision session), then return to this topic at moderate difficulty.".into(),
                topic: Some(t.key.clone()),
                practice: vec![],
                trend: None,
            });
        }
    }
    // Recall weakness
    {
        let (n, forgot): (i64, i64) = db.conn().query_row(
            "SELECT COUNT(*), SUM(CASE WHEN outcome IN ('forgot','needed_reminder') THEN 1 ELSE 0 END) FROM recall_attempts WHERE at>=?1",
            [iso(end - Duration::days(56))],
            |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))),
        )?;
        if n >= 6 && forgot as f64 / n as f64 > 0.5 {
            out.push(Weakness {
                key: "recall".into(),
                title: "Old observations are not being retained".into(),
                category: "observation".into(),
                severity: forgot as f64 / n as f64,
                sample_size: n as usize,
                evidence: vec![format!("{forgot} of {n} recall attempts in 8 weeks were forgotten or needed a reminder.")],
                why_it_matters: "Pattern recognition comes from remembering why past solutions worked.".into(),
                strategy: "Write observations as a single generalisable sentence ('X is monotone, so…'), not problem-specific details; keep daily recall short (5–10 items).".into(),
                topic: None,
                practice: vec![],
                trend: None,
            });
        } else if n > 0 && n < 6 {
            insufficient.push(format!("Only {n} recall attempts — retention is not assessed yet."));
        }
    }
    // Trends from history
    {
        let c = db.conn();
        for w in out.iter_mut() {
            let mut st = c.prepare("SELECT week_start, severity, sample_size FROM weakness_history WHERE weakness_key=?1 ORDER BY week_start DESC LIMIT 6")?;
            let hist: Vec<Value> = st
                .query_map([&w.key], |r| Ok(json!({"week": r.get::<_, String>(0)?, "severity": r.get::<_, f64>(1)?, "sample_size": r.get::<_, i64>(2)?})))?
                .filter_map(|r| r.ok())
                .collect();
            if !hist.is_empty() {
                let prev = hist[0]["severity"].as_f64().unwrap_or(w.severity);
                let dir = if w.severity < prev - 0.05 { "improving" } else if w.severity > prev + 0.05 { "worsening" } else { "stable" };
                w.trend = Some(json!({"direction": dir, "history": hist}));
            }
        }
    }
    out.sort_by(|a, b| b.severity.partial_cmp(&a.severity).unwrap());
    if with_practice {
        for w in out.iter_mut().take(6) {
            let topic = w.topic.clone().filter(|t| taxonomy::TOPICS.iter().any(|x| x.0 == t) || GROUPS.iter().any(|g| g.0 == t));
            let target = if w.key.starts_with("hint_dependence") || w.key.starts_with("weak_group") { Some(-100.0) } else { None };
            if let Ok(r) = crate::recommend::recommend(db, &crate::recommend::Request { topic, count: 3, rating_offset: target, ..Default::default() }) {
                w.practice = r;
            }
        }
    }
    Ok((out, insufficient))
}

// ---------------- weekly report ----------------

fn week_bounds(db: &Db, ws: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    let off = crate::settings::tz_offset(db);
    let s = local_to_utc(ws, 0, off);
    (s, s + Duration::days(7))
}

struct WeekNums {
    attempted: usize,
    solved: usize,
    independent: usize,
    hinted: usize,
    editorial: usize,
    unknown: usize,
    focus_min: i64,
}

fn week_nums(db: &Db, s: DateTime<Utc>, e: DateTime<Utc>) -> Result<WeekNums> {
    let rows = attempts(db, s, e)?;
    let distinct: HashSet<i64> = rows.iter().map(|a| a.problem_id).collect();
    let solved: Vec<&AttemptRow> = rows.iter().filter(|a| a.outcome == "solved").collect();
    Ok(WeekNums {
        attempted: distinct.len(),
        solved: solved.len(),
        independent: solved.iter().filter(|a| a.assistance == "independent").count(),
        hinted: solved.iter().filter(|a| a.assistance == "small_hint" || a.assistance == "multiple_hints").count(),
        editorial: solved.iter().filter(|a| a.assistance == "editorial" || a.assistance == "external_solution").count(),
        unknown: solved.iter().filter(|a| a.assistance == "unknown").count(),
        focus_min: crate::focus::focused_seconds_between(db, s, e)? / 60,
    })
}

pub fn generate_weekly(db: &Db, week_start_s: Option<&str>) -> Result<Value> {
    let off = crate::settings::tz_offset(db);
    let ws = week_start_s.and_then(parse_date).map(week_start).unwrap_or_else(|| week_start(crate::time::local_date(now(), off)));
    let (s, e) = week_bounds(db, ws);
    let e_eff = e.min(now());
    let rows = attempts(db, s, e)?;
    let nums = week_nums(db, s, e)?;
    let mut sufficiency: Vec<String> = vec![];

    // Productivity
    let sessions: (i64, i64, i64) = db.conn().query_row(
        "SELECT COUNT(*), SUM(CASE WHEN status='completed' THEN 1 ELSE 0 END), SUM(CASE WHEN status='missed' THEN 1 ELSE 0 END) FROM training_sessions WHERE planned_start>=?1 AND planned_start<?2",
        params![iso(s), iso(e)],
        |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0), r.get::<_, Option<i64>>(2)?.unwrap_or(0))),
    )?;
    let mut by_platform: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_band: BTreeMap<String, usize> = BTreeMap::new();
    for a in &rows {
        *by_platform.entry(a.platform.clone()).or_default() += 1;
        let band = a.rating.map(|r| format!("{}", ((r / 200.0).floor() * 200.0) as i64)).unwrap_or_else(|| "unrated".into());
        *by_band.entry(band).or_default() += 1;
    }
    let productivity = json!({
        "problems_attempted": nums.attempted, "solved": nums.solved, "solved_independently": nums.independent,
        "solved_after_hints": nums.hinted, "solved_after_editorial": nums.editorial, "solved_judge_only_assistance_unknown": nums.unknown,
        "focused_minutes": nums.focus_min, "sessions_planned": sessions.0, "sessions_completed": sessions.1, "sessions_missed": sessions.2,
        "by_platform": by_platform, "by_difficulty": by_band,
    });
    if nums.attempted < MIN_SAMPLE {
        sufficiency.push(format!("Only {} problems were attempted this week: topic-level conclusions for this week are not reliable.", nums.attempted));
    }

    // Topics (cumulative up to week end) and this week's movers
    let (topics, groups) = topic_stats(db, e_eff)?;
    let (_, groups_before) = topic_stats(db, s - Duration::days(21))?;
    let rated_groups: Vec<&TopicStat> = groups.iter().filter(|g| g.attempts >= MIN_SAMPLE).collect();
    let mut strongest: Vec<&TopicStat> = rated_groups.clone();
    strongest.sort_by(|a, b| b.ci_low.partial_cmp(&a.ci_low).unwrap());
    let mut weakest: Vec<&TopicStat> = rated_groups.clone();
    weakest.sort_by(|a, b| a.ci_high.partial_cmp(&b.ci_high).unwrap());
    let mut improvement: Option<Value> = None;
    for g in &groups {
        if let Some(b) = groups_before.iter().find(|x| x.key == g.key) {
            if g.attempts >= MIN_SAMPLE && b.attempts >= MIN_SAMPLE && g.attempts > b.attempts {
                let delta = g.score - b.score;
                if delta > 0.05 && improvement.as_ref().map(|i| delta > i["delta"].as_f64().unwrap_or(0.0)).unwrap_or(true) {
                    improvement = Some(json!({"group": g.name, "delta": delta, "from": b.score, "to": g.score, "new_attempts": g.attempts - b.attempts}));
                }
            }
        }
    }
    if rated_groups.is_empty() {
        sufficiency.push("No topic group has at least 4 attempts yet, so strongest/weakest topics are not named.".into());
    }

    // Mistakes this week
    let mut mistake_counts: BTreeMap<String, i64> = BTreeMap::new();
    {
        let c = db.conn();
        let mut st = c.prepare("SELECT category, COUNT(*) FROM mistakes WHERE created_at>=?1 AND created_at<?2 GROUP BY category")?;
        for r in st.query_map(params![iso(s), iso(e)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.filter_map(|r| r.ok()) {
            *mistake_counts.entry(r.0).or_default() += r.1;
        }
    }
    for a in &rows {
        if let Some(m) = &a.mistake {
            *mistake_counts.entry(m.clone()).or_default() += 1;
        }
    }
    let most_common_mistake = mistake_counts.iter().max_by_key(|x| x.1).map(|(k, v)| json!({"category": k, "count": v}));

    // Unusually long problems
    let ability = crate::problems::ability(db);
    let long: Vec<Value> = rows
        .iter()
        .filter_map(|a| {
            let m = a.minutes?;
            let est = taxonomy::estimate_minutes(a.rating, ability).unwrap_or(45);
            if m as f64 > 2.0 * est as f64 && m >= 45 {
                Some(json!({"problem_id": a.problem_id, "name": a.name, "minutes": m, "expected": est, "outcome": a.outcome}))
            } else {
                None
            }
        })
        .collect();

    // Consistency
    let consist = consistency(db, s, e_eff.max(s + Duration::hours(1)))?;

    // Recall this week
    let recalls: Vec<Value> = {
        let c = db.conn();
        let mut st = c.prepare(
            "SELECT r.outcome, r.accuracy, r.seconds, i.item_type, i.item_id, COALESCE(p.name, m.title, 'item') FROM recall_attempts r JOIN review_items i ON i.id=r.review_item_id
             LEFT JOIN observations o ON i.item_type='observation' AND o.id=i.item_id LEFT JOIN problems p ON p.id = CASE WHEN i.item_type='observation' THEN o.problem_id WHEN i.item_type='problem' THEN i.item_id END
             LEFT JOIN mistakes m ON i.item_type='mistake' AND m.id=i.item_id WHERE r.at>=?1 AND r.at<?2 ORDER BY r.at",
        )?;
        let v = st
            .query_map(params![iso(s), iso(e)], |r| {
                Ok(json!({"outcome": r.get::<_, String>(0)?, "accuracy": r.get::<_, i64>(1)?, "seconds": r.get::<_, Option<i64>>(2)?, "type": r.get::<_, String>(3)?, "title": r.get::<_, String>(5)?}))
            })?
            .filter_map(|r| r.ok())
            .collect();
        v
    };
    let recalled: Vec<&Value> = recalls.iter().filter(|r| r["outcome"] == "independent").collect();
    let forgotten: Vec<&Value> = recalls.iter().filter(|r| r["outcome"] == "forgot" || r["outcome"] == "needed_reminder").collect();

    // Contest decisions this week vs before
    let contest_scores = |from: DateTime<Utc>, to: DateTime<Utc>| -> Result<Vec<(String, f64)>> {
        let ids: Vec<(i64, String)> = {
            let c = db.conn();
            let mut st = c.prepare("SELECT id, title FROM contest_participation WHERE status='finished' AND started_at>=?1 AND started_at<?2")?;
            let r = st.query_map(params![iso(from), iso(to)], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
            r
        };
        Ok(ids.into_iter().filter_map(|(id, t)| crate::contests::analyse(db, id).ok().and_then(|a| a["execution_score"].as_f64().map(|x| (t, x)))).collect())
    };
    let this_c = contest_scores(s, e)?;
    let prev_c = contest_scores(s - Duration::days(42), s)?;
    let avg = |v: &[(String, f64)]| if v.is_empty() { None } else { Some(v.iter().map(|x| x.1).sum::<f64>() / v.len() as f64) };
    let contest_section = json!({
        "this_week": this_c.iter().map(|(t, x)| json!({"title": t, "execution_score": x})).collect::<Vec<_>>(),
        "previous_6_weeks_avg": avg(&prev_c), "this_week_avg": avg(&this_c),
        "improved": match (avg(&this_c), avg(&prev_c)) { (Some(a), Some(b)) => Some(a > b + 3.0), _ => None },
        "note": if this_c.is_empty() { "No analysed contests this week." } else if prev_c.is_empty() { "No earlier contests to compare with." } else { "" },
    });

    // Weaknesses + prerequisites limiting progress
    let (weak, insuff) = weaknesses(db, e_eff, true)?;
    sufficiency.extend(insuff);
    let prereq_limits: Vec<&Weakness> = weak.iter().filter(|w| w.key.starts_with("prereq_gap")).collect();

    // History (8 weeks)
    let mut history = vec![];
    for i in (0..8).rev() {
        let w = ws - Duration::days(7 * i);
        let (hs, he) = week_bounds(db, w);
        let n = week_nums(db, hs, he)?;
        let rate = if n.solved > 0 { Some(n.independent as f64 / n.solved as f64) } else { None };
        let assisted_share = if n.solved > 0 { Some((n.hinted + n.editorial) as f64 / n.solved as f64) } else { None };
        history.push(json!({"week": crate::time::date_str(w), "solved": n.solved, "independent": n.independent, "hinted": n.hinted, "editorial": n.editorial,
            "attempted": n.attempted, "focus_minutes": n.focus_min, "independent_rate": rate, "assisted_share": assisted_share}));
    }
    let rates: Vec<f64> = history.iter().filter(|h| h["solved"].as_i64().unwrap_or(0) >= 3).filter_map(|h| h["independent_rate"].as_f64()).collect();
    let independence_trend = if rates.len() >= 3 {
        let half = rates.len() / 2;
        let a = rates[..half].iter().sum::<f64>() / half as f64;
        let b = rates[half..].iter().sum::<f64>() / (rates.len() - half) as f64;
        json!({"earlier": a, "recent": b, "direction": if b > a + 0.05 { "improving" } else if b < a - 0.05 { "declining" } else { "stable" },
               "relying_less_on_hints": b > a + 0.05})
    } else {
        json!({"direction": "insufficient data", "note": "Needs at least 3 weeks with 3+ solves to judge a trend."})
    };

    let tqi_v = tqi(db, e_eff)?;

    // Recommendations grounded in the data above
    let mut recs: Vec<Value> = vec![];
    for w in weak.iter().take(3) {
        recs.push(json!({"priority": w.title, "action": w.strategy, "based_on": w.evidence}));
    }
    if forgotten.len() >= 2 {
        recs.push(json!({"priority": "Re-learn forgotten observations", "action": "Review the forgotten items again this week before new problems in the same topics.",
            "based_on": [format!("{} recalls were forgotten or needed a reminder this week.", forgotten.len())]}));
    }
    if sessions.0 > 0 && sessions.2 as f64 / sessions.0 as f64 > 0.4 {
        recs.push(json!({"priority": "Plan fewer, more realistic sessions", "action": "Too many sessions were missed; reduce planned load or adjust your timetable so the plan matches real availability.",
            "based_on": [format!("{} of {} planned sessions were missed.", sessions.2, sessions.0)]}));
    }
    if recs.is_empty() {
        recs.push(json!({"priority": "Collect more data", "action": "Record attempts with assistance level, mistakes and observations so the coach can find patterns.",
            "based_on": ["Not enough recorded data this week to support specific recommendations."]}));
    }

    let summary = format!(
        "{} problems attempted, {} solved ({} independently, {} after hints, {} after editorial{}). {} focused minutes; {} of {} planned sessions completed.",
        nums.attempted, nums.solved, nums.independent, nums.hinted, nums.editorial,
        if nums.unknown > 0 { format!(", {} judge-verified with unrecorded assistance", nums.unknown) } else { String::new() },
        nums.focus_min, sessions.1, sessions.0
    );
    let report = json!({
        "week_start": crate::time::date_str(ws), "week_end": crate::time::date_str(ws + Duration::days(6)), "generated_at": crate::time::now_iso(),
        "partial_week": e > now(),
        "summary": summary, "productivity": productivity,
        "topic_groups": groups, "topics": topics.iter().take(40).collect::<Vec<_>>(),
        "strongest": strongest.iter().take(3).map(|g| json!({"name": g.name, "score": g.score, "n": g.attempts, "label": g.label})).collect::<Vec<_>>(),
        "weakest": weakest.iter().take(3).map(|g| json!({"name": g.name, "score": g.score, "n": g.attempts, "label": g.label})).collect::<Vec<_>>(),
        "biggest_improvement": improvement, "most_common_mistake": most_common_mistake, "mistake_counts": mistake_counts,
        "unusually_long": long, "consistency": consist,
        "recall": {"attempts": recalls.len(), "recalled": recalled, "forgotten": forgotten},
        "contest_decisions": contest_section,
        "prerequisite_limits": prereq_limits, "weaknesses": weak,
        "independence_trend": independence_trend, "history": history, "tqi": tqi_v,
        "recommendations": recs, "data_sufficiency": sufficiency,
    });
    {
        let c = db.conn();
        c.execute(
            "INSERT INTO weekly_reports(week_start,generated_at,data) VALUES(?1,?2,?3) ON CONFLICT(week_start) DO UPDATE SET generated_at=excluded.generated_at, data=excluded.data",
            params![crate::time::date_str(ws), crate::time::now_iso(), report.to_string()],
        )?;
        for w in &weak {
            c.execute(
                "INSERT INTO weakness_history(week_start,weakness_key,severity,sample_size) VALUES(?1,?2,?3,?4) ON CONFLICT(week_start,weakness_key) DO UPDATE SET severity=excluded.severity, sample_size=excluded.sample_size",
                params![crate::time::date_str(ws), w.key, w.severity, w.sample_size as i64],
            )?;
        }
    }
    Ok(report)
}

pub fn list_reports(db: &Db) -> Result<Value> {
    let c = db.conn();
    let mut st = c.prepare("SELECT week_start, generated_at FROM weekly_reports ORDER BY week_start DESC")?;
    let v: Vec<Value> = st.query_map([], |r| Ok(json!({"week_start": r.get::<_, String>(0)?, "generated_at": r.get::<_, String>(1)?})))?.filter_map(|r| r.ok()).collect();
    Ok(json!(v))
}

pub fn get_report(db: &Db, week: &str) -> Result<Option<Value>> {
    let s: Option<String> = db.conn().query_row("SELECT data FROM weekly_reports WHERE week_start=?1", [week], |r| r.get(0)).ok();
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn overview(db: &Db) -> Result<Value> {
    let end = now();
    let (topics, groups) = topic_stats(db, end)?;
    let (ability, n) = ability_estimate(db, end)?;
    let off = crate::settings::tz_offset(db);
    let daily = crate::focus::daily_focus_minutes(db, 28, off)?;
    let rating_hist: Vec<Value> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT at, rating, contest_name FROM rating_history WHERE platform='codeforces' ORDER BY at")?;
        let v = st.query_map([], |r| Ok(json!({"at": r.get::<_, String>(0)?, "rating": r.get::<_, i64>(1)?, "contest": r.get::<_, Option<String>>(2)?})))?.filter_map(|r| r.ok()).collect();
        v
    };
    let calibration = platform_calibration(db)?;
    Ok(json!({
        "topics": topics, "groups": groups, "ability_estimate": {"value": ability, "sample_size": n, "profile_rating": crate::problems::ability(db),
            "note": if n < 6 { "Fewer than 6 rated attempts in 90 days: using your profile rating." } else { "Rating at which you would solve ~50% of problems independently (last 90 days)." }},
        "daily_focus": daily.iter().map(|(d, m)| json!({"date": d, "minutes": m})).collect::<Vec<_>>(),
        "rating_history": rating_hist, "tqi": tqi(db, end)?, "calibration": calibration,
    }))
}

/// Per-platform difficulty calibration: base mapping confidence and, where you
/// have enough attempts, how your results compare with the mapped difficulty.
pub fn platform_calibration(db: &Db) -> Result<Value> {
    let ability = crate::problems::ability(db);
    let rows = attempts(db, now() - Duration::days(365), now())?;
    let mut by: BTreeMap<String, Vec<&AttemptRow>> = BTreeMap::new();
    for a in rows.iter().filter(|a| a.rating.is_some() && !a.judge_only) {
        by.entry(a.platform.clone()).or_default().push(a);
    }
    let platforms: Vec<(String, Option<f64>)> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT platform, AVG(calibration_confidence) FROM problems GROUP BY platform")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|r| r.ok()).collect();
        v
    };
    let out: Vec<Value> = platforms
        .into_iter()
        .map(|(p, conf)| {
            let list = by.get(&p).cloned().unwrap_or_default();
            let n = list.len();
            let personal = if n >= 8 {
                // Mean residual: observed independent-success minus expected at mapped difficulty.
                let resid: f64 = list
                    .iter()
                    .map(|a| {
                        let expected = 1.0 / (1.0 + ((a.rating.unwrap() - ability) / 200.0).exp());
                        let y = if a.outcome == "solved" { assistance_value(&a.assistance) } else { 0.0 };
                        y - expected
                    })
                    .sum::<f64>()
                    / n as f64;
                Some(json!({"mean_residual": resid, "suggested_offset": (-resid * 400.0).round(),
                    "interpretation": if resid > 0.1 { "problems feel easier than their mapped rating" } else if resid < -0.1 { "problems feel harder than their mapped rating" } else { "mapping matches your results" }}))
            } else {
                None
            };
            json!({"platform": p, "mapping_confidence": conf, "your_attempts": n, "personal": personal})
        })
        .collect();
    Ok(json!(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{find_id, record_attempt, upsert, AttemptInput, ProblemRecord};

    fn seed(db: &Db, n: usize, tags: &[&str], rating: f64) -> Vec<i64> {
        let recs: Vec<ProblemRecord> = (0..n)
            .map(|i| ProblemRecord {
                platform: "codeforces".into(), external_id: format!("{}{}{i}", tags[0].replace(' ', ""), rating), name: format!("P{i}"), url: "u".into(),
                difficulty: Some(rating), tags: tags.iter().map(|t| t.to_string()).collect(), ..Default::default()
            })
            .collect();
        upsert(db, &recs, "sync").unwrap();
        recs.iter().map(|r| find_id(db, &r.platform, &r.external_id).unwrap().unwrap()).collect()
    }

    #[test]
    fn insufficient_sample_is_reported_not_concluded() {
        let db = Db::open_in_memory().unwrap();
        let ids = seed(&db, 2, &["dp"], 1600.0);
        for id in ids {
            record_attempt(&db, &AttemptInput { problem_id: id, outcome: "solved".into(), assistance: Some("independent".into()), minutes: Some(30), ..Default::default() }).unwrap();
        }
        let (topics, _) = topic_stats(&db, now()).unwrap();
        let dp = topics.iter().find(|t| t.key == "dp_basic").unwrap();
        assert_eq!(dp.label, "insufficient data");
        let r = generate_weekly(&db, None).unwrap();
        assert!(r["data_sufficiency"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().contains("not reliable")));
        assert_eq!(r["productivity"]["solved_independently"], 2);
        assert!(r["strongest"].as_array().unwrap().is_empty());
    }

    #[test]
    fn hint_dependence_detected_with_evidence() {
        let db = Db::open_in_memory().unwrap();
        let ids = seed(&db, 6, &["dp"], 1700.0);
        for (i, id) in ids.iter().enumerate() {
            let a = if i < 4 { "multiple_hints" } else { "independent" };
            record_attempt(&db, &AttemptInput { problem_id: *id, outcome: "solved".into(), assistance: Some(a.into()), minutes: Some(50), ..Default::default() }).unwrap();
        }
        let (w, _) = weaknesses(&db, now(), false).unwrap();
        let hd = w.iter().find(|w| w.key == "hint_dependence:dp").expect("hint dependence");
        assert!(hd.evidence[0].contains("4 of 6"));
        let r = generate_weekly(&db, None).unwrap();
        assert_eq!(r["productivity"]["solved_after_hints"], 4);
        assert_eq!(r["productivity"]["solved_independently"], 2);
    }

    #[test]
    fn easy_volume_does_not_inflate_tqi() {
        let db = Db::open_in_memory().unwrap();
        let easy = seed(&db, 30, &["implementation"], 900.0);
        for id in &easy {
            record_attempt(&db, &AttemptInput { problem_id: *id, outcome: "solved".into(), assistance: Some("independent".into()), ..Default::default() }).unwrap();
        }
        let t_easy = tqi(&db, now()).unwrap();
        let db2 = Db::open_in_memory().unwrap();
        let hard = seed(&db2, 5, &["dp", "trees"], 1750.0);
        for id in &hard {
            record_attempt(&db2, &AttemptInput { problem_id: *id, outcome: "solved".into(), assistance: Some("independent".into()), ..Default::default() }).unwrap();
        }
        let t_hard = tqi(&db2, now()).unwrap();
        assert!(t_hard["components"]["progression"]["value"].as_f64().unwrap() > t_easy["components"]["progression"]["value"].as_f64().unwrap());
        assert!(t_hard["index"].as_f64().unwrap() > t_easy["index"].as_f64().unwrap());
        // missing components are excluded, not zero
        assert!(t_easy["excluded_for_insufficient_data"].as_array().unwrap().iter().any(|x| x == "retention"));
    }
}
