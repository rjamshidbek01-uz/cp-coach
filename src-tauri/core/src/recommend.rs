//! Problem recommendation with explanations grounded in recorded data.

use crate::analytics::{self, TopicStat};
use crate::db::{json_vec, Db};
use crate::error::Result;
use crate::taxonomy;
use crate::time::{iso, now};
use chrono::Duration;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Deserialize, Default, Clone)]
pub struct Request {
    /// Topic id or analysis-group id.
    pub topic: Option<String>,
    #[serde(default)]
    pub count: usize,
    /// Target offset from your level (default +200).
    pub rating_offset: Option<f64>,
    pub platforms: Option<Vec<String>>,
    pub max_minutes: Option<i64>,
    #[serde(default)]
    pub exclude_ids: Vec<i64>,
    /// "tst" (default), "cf", "upsolve", "general"
    pub purpose: Option<String>,
    /// Restrict to a USACO division or contest name substring.
    pub contest_like: Option<String>,
}

fn platform_weight(purpose: &str, platform: &str, rating: Option<f64>, ability: f64) -> f64 {
    match purpose {
        "cf" => if platform == "codeforces" { 1.0 } else if platform == "atcoder" { 0.7 } else { 0.5 },
        _ => match platform {
            "oj.uz" => 1.0,
            "usaco" => 0.95,
            "atcoder" | "codeforces" => 0.85,
            "cses" => 0.8,
            "robocontest" => if rating.map(|r| r >= ability - 100.0).unwrap_or(false) { 0.8 } else { 0.55 },
            "dmoj" => 0.75,
            _ => 0.6,
        },
    }
}

fn topics_matching(topic: &str) -> Vec<String> {
    if taxonomy::GROUPS.iter().any(|g| g.0 == topic) {
        let mut v: Vec<String> = taxonomy::TOPICS.iter().filter(|t| t.2 == topic).map(|t| t.0.to_string()).collect();
        v.push(topic.to_string());
        v
    } else {
        vec![topic.to_string()]
    }
}

pub fn recommend(db: &Db, r: &Request) -> Result<Vec<Value>> {
    let end = now();
    let (ability, _) = analytics::ability_estimate(db, end)?;
    let (tstats, gstats) = analytics::topic_stats(db, end)?;
    let stat: HashMap<&str, &TopicStat> = tstats.iter().map(|t| (t.key.as_str(), t)).collect();
    let gstat: HashMap<&str, &TopicStat> = gstats.iter().map(|t| (t.key.as_str(), t)).collect();
    let purpose = r.purpose.clone().unwrap_or_else(|| "tst".into());
    let offset = r.rating_offset.unwrap_or(if purpose == "upsolve" { 150.0 } else { 200.0 });
    let target = ability + offset;
    let (lo, hi) = (target - 250.0, target + 300.0);
    let count = r.count.clamp(1, 50);

    let mut sql = String::from(
        "SELECT p.id,p.platform,p.name,p.url,p.calibrated_rating,p.calibration_confidence,p.topics,p.popularity,p.difficulty_label,p.contest_name,p.contest_id,
                COALESCE(g.status,'unseen'),g.last_attempt_at,COALESCE(g.attempts,0)
         FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id
         WHERE COALESCE(g.status,'unseen')!='solved' AND p.calibrated_rating BETWEEN ?1 AND ?2",
    );
    let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(lo), Box::new(hi)];
    if let Some(t) = &r.topic {
        let ors: Vec<String> = topics_matching(t)
            .into_iter()
            .map(|x| {
                args.push(Box::new(format!("%\"{x}\"%")));
                format!("p.topics LIKE ?{}", args.len())
            })
            .collect();
        sql.push_str(&format!(" AND ({})", ors.join(" OR ")));
    }
    if let Some(ps) = r.platforms.as_ref().filter(|p| !p.is_empty()) {
        let ph: Vec<String> = ps
            .iter()
            .map(|p| {
                args.push(Box::new(p.clone()));
                format!("?{}", args.len())
            })
            .collect();
        sql.push_str(&format!(" AND p.platform IN ({})", ph.join(",")));
    }
    if let Some(c) = &r.contest_like {
        args.push(Box::new(format!("%{c}%")));
        sql.push_str(&format!(" AND (p.contest_name LIKE ?{0} OR p.division LIKE ?{0})", args.len()));
    }
    if purpose == "upsolve" {
        sql.push_str(" AND COALESCE(g.attempts,0)>0");
    }
    sql.push_str(" ORDER BY RANDOM() LIMIT 4000");
    let cands: Vec<(i64, String, String, String, Option<f64>, Option<f64>, Vec<String>, Option<i64>, Option<String>, Option<String>, Option<String>, String, Option<String>, i64)> = {
        let c = db.conn();
        let mut st = c.prepare(&sql)?;
        let v = st
            .query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?, json_vec(x.get(6)?), x.get(7)?, x.get(8)?, x.get(9)?, x.get(10)?, x.get(11)?, x.get(12)?, x.get(13)?))
            })?
            .filter_map(|x| x.ok())
            .collect();
        v
    };
    // Planned-but-unfinished tasks should not be recommended again.
    let planned: HashSet<i64> = {
        let c = db.conn();
        let mut st = c.prepare("SELECT problem_id FROM tasks WHERE problem_id IS NOT NULL AND status IN ('not_started','in_progress','rescheduled')")?;
        let v = st.query_map([], |x| x.get(0))?.filter_map(|x| x.ok()).collect();
        v
    };
    let recent_cut = iso(end - Duration::days(7));
    let gap_cache: HashMap<String, Vec<Value>> = {
        let mut m = HashMap::new();
        for t in tstats.iter().filter(|t| t.score < 0.5 && t.attempts >= analytics::MIN_SAMPLE) {
            m.insert(t.key.clone(), crate::graph::prerequisite_gaps(db, &t.key, &tstats)?);
        }
        m
    };

    let mut scored: Vec<(f64, Value)> = vec![];
    for (id, platform, name, url, rating, conf, topics, pop, dlabel, cname, cid, status, last, attempts) in cands {
        if r.exclude_ids.contains(&id) || planned.contains(&id) {
            continue;
        }
        let Some(rt) = rating else { continue };
        let est = taxonomy::estimate_minutes(Some(rt), ability).unwrap_or(45);
        if let Some(m) = r.max_minutes {
            if est > m {
                continue;
            }
        }
        let conf = conf.unwrap_or(0.3);
        let fit = (-((rt - target) / 170.0).powi(2) / 2.0).exp() * (0.5 + 0.5 * conf);
        // Need: weakest relevant topic (unexplored topics get a moderate need).
        let mut need = 0.35;
        let mut need_topic: Option<(String, String)> = None;
        let mut gap_note: Option<String> = None;
        for t in &topics {
            let (n, why) = match stat.get(t.as_str()) {
                Some(s) if s.attempts >= analytics::MIN_SAMPLE => (1.0 - s.score, format!("your {} confidence is {} ({:.0}% over {} attempts; {} independent)", s.name, s.label, s.score * 100.0, s.attempts, s.independent)),
                Some(s) => (0.5, format!("you have only {} recorded attempts on {}", s.attempts, s.name)),
                None => {
                    let g = taxonomy::group_of(t).and_then(|g| gstat.get(g));
                    match g {
                        Some(g) if g.attempts >= analytics::MIN_SAMPLE => (0.8 * (1.0 - g.score), format!("your {} results are {} ({:.0}%)", g.name, g.label, g.score * 100.0)),
                        _ => (0.5, format!("{} is barely covered in your history", taxonomy::topic_name(t))),
                    }
                }
            };
            let mut n = n;
            if let Some(g) = gap_cache.get(t) {
                if !g.is_empty() {
                    n *= 0.5;
                    gap_note = Some(format!("note: prerequisite gaps for {} ({}) — consider revising them first", taxonomy::topic_name(t),
                        g.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")));
                }
            }
            if n > need {
                need = n;
                need_topic = Some((t.clone(), why));
            }
        }
        let objective = platform_weight(&purpose, &platform, rating, ability);
        let quality = pop.map(|p| ((p as f64 + 1.0).log10() / 4.0).min(1.0)).unwrap_or(0.3);
        let novelty = match (attempts, last.as_deref()) {
            (0, _) => 1.0,
            (_, Some(l)) if l >= recent_cut.as_str() => 0.2,
            _ => if purpose == "upsolve" { 1.0 } else { 0.6 },
        };
        let score = 0.33 * fit + 0.30 * need + 0.17 * objective + 0.08 * quality + 0.12 * novelty;

        let mut reasons: Vec<String> = vec![];
        if let Some((_, why)) = &need_topic {
            reasons.push(format!("Recommended because {why}"));
        } else {
            reasons.push("Recommended to broaden coverage".into());
        }
        let band = if rt >= lo + 150.0 && rt <= hi - 100.0 { "inside" } else if rt < target { "at the easier edge of" } else { "at the harder edge of" };
        reasons.push(format!(
            "{} ≈ {:.0} on the Codeforces scale ({:.0}% mapping confidence), {band} your target band {:.0}–{:.0}",
            dlabel.clone().unwrap_or_else(|| format!("{platform} difficulty")), rt, conf * 100.0, target - 100.0, target + 150.0
        ));
        reasons.push(format!("~{est} min estimated"));
        if purpose == "tst" && ["oj.uz", "usaco"].contains(&platform.as_str()) {
            reasons.push("olympiad-style problem, directly relevant to TST".into());
        }
        if status == "attempted" {
            reasons.push(format!("you attempted it before ({attempts}×) without solving — good upsolve"));
        }
        if let Some(g) = &gap_note {
            reasons.push(g.clone());
        }
        let tested: Vec<String> = topics.iter().map(|t| taxonomy::topic_name(t)).collect();
        scored.push((
            score,
            json!({"id": id, "platform": platform, "name": name, "url": url, "rating": rt, "rating_confidence": conf, "difficulty_label": dlabel,
                   "contest_name": cname, "contest_id": cid, "topics": topics, "topic_names": tested, "est_minutes": est, "status": status,
                   "reason": reasons.join("; ") + ".", "score": (score * 1000.0).round() / 1000.0,
                   "score_breakdown": {"difficulty_fit": fit, "need": need, "objective": objective, "quality": quality, "novelty": novelty}}),
        ));
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    // Diversity: limit repeats of the same contest and primary topic.
    let mut out = vec![];
    let mut per_contest: HashMap<String, usize> = HashMap::new();
    let mut per_topic: HashMap<String, usize> = HashMap::new();
    for (_, v) in scored {
        let ck = v["contest_id"].as_str().unwrap_or("").to_string();
        let tk = v["topics"].get(0).and_then(|x| x.as_str()).unwrap_or("").to_string();
        if !ck.is_empty() && per_contest.get(&ck).copied().unwrap_or(0) >= 1 {
            continue;
        }
        if r.topic.is_none() && !tk.is_empty() && per_topic.get(&tk).copied().unwrap_or(0) >= 2 {
            continue;
        }
        *per_contest.entry(ck).or_default() += 1;
        *per_topic.entry(tk).or_default() += 1;
        out.push(v);
        if out.len() >= count {
            break;
        }
    }
    Ok(out)
}

/// Explain the recommendation context (used by UI headers).
pub fn context(db: &Db) -> Result<Value> {
    let (ability, n) = analytics::ability_estimate(db, now())?;
    let unsolved_in_band: i64 = db.conn().query_row(
        "SELECT COUNT(*) FROM problems p LEFT JOIN problem_progress g ON g.problem_id=p.id WHERE COALESCE(g.status,'unseen')!='solved' AND p.calibrated_rating BETWEEN ?1 AND ?2",
        params![ability + 100.0, ability + 350.0],
        |r| r.get(0),
    )?;
    Ok(json!({"ability": ability, "ability_sample": n, "target_band": [ability + 100.0, ability + 350.0], "unsolved_in_band": unsolved_in_band}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems::{upsert, ProblemRecord};
    #[test]
    fn recommends_in_band_with_reason() {
        let db = Db::open_in_memory().unwrap();
        crate::taxonomy::seed(&db).unwrap();
        let mk = |id: &str, r: f64, tags: Vec<&str>| ProblemRecord { platform: "codeforces".into(), external_id: id.into(), name: id.into(), url: "u".into(),
            difficulty: Some(r), tags: tags.into_iter().map(String::from).collect(), contest_id: Some(id.into()), ..Default::default() };
        upsert(&db, &[mk("easy", 900.0, vec!["greedy"]), mk("fit", 1650.0, vec!["trees", "dp"]), mk("far", 3000.0, vec!["fft"])], "sync").unwrap();
        let r = recommend(&db, &Request { count: 5, ..Default::default() }).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["name"], "fit");
        assert!(r[0]["reason"].as_str().unwrap().starts_with("Recommended because"));
    }
}
