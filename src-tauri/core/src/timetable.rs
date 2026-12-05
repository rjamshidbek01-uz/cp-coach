//! Weekly timetable and available-training-time calculation.

use crate::db::Db;
use crate::error::{invalid, CoachError, Result};
use crate::time::{dow, fmt_hm, parse_date, parse_hm};
use chrono::{Duration, NaiveDate};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const BUSY_KINDS: &[&str] = &["school", "lesson", "activity", "commitment", "sleep", "rest"];
pub const FREE_KINDS: &[&str] = &["free", "preferred_training"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: Option<i64>,
    pub title: String,
    pub kind: String,
    /// 0 = Monday ... 6 = Sunday (weekly entries)
    pub day_of_week: Option<i32>,
    /// YYYY-MM-DD (one-off entries)
    pub date: Option<String>,
    pub start: String,
    pub end: String,
    #[serde(default = "weekly")]
    pub recurrence: String,
    pub valid_from: Option<String>,
    pub valid_to: Option<String>,
    pub notes: Option<String>,
}

fn weekly() -> String {
    "weekly".into()
}

fn validate(e: &Entry) -> Result<(i32, i32)> {
    if e.title.trim().is_empty() {
        return invalid("title is required");
    }
    if !BUSY_KINDS.contains(&e.kind.as_str()) && !FREE_KINDS.contains(&e.kind.as_str()) {
        return invalid(format!("unknown kind '{}'", e.kind));
    }
    let s = parse_hm(&e.start).ok_or_else(|| CoachError::Invalid("start must be HH:MM".into()))?;
    let en = parse_hm(&e.end).ok_or_else(|| CoachError::Invalid("end must be HH:MM".into()))?;
    if s == en {
        return invalid("start and end cannot be equal");
    }
    if en < s && e.kind != "sleep" && e.kind != "rest" {
        return invalid("only sleep/rest entries may cross midnight");
    }
    match e.recurrence.as_str() {
        "weekly" => {
            if !(0..=6).contains(&e.day_of_week.unwrap_or(-1)) {
                return invalid("weekly entries need day_of_week 0-6 (Mon-Sun)");
            }
        }
        "once" => {
            if e.date.as_deref().and_then(parse_date).is_none() {
                return invalid("one-off entries need a date (YYYY-MM-DD)");
            }
        }
        "daily" => {}
        _ => return invalid("recurrence must be weekly, daily or once"),
    }
    Ok((s, en))
}

pub fn save(db: &Db, e: &Entry) -> Result<Value> {
    let (s, en) = validate(e)?;
    let c = db.conn();
    match e.id {
        Some(id) => {
            c.execute(
                "UPDATE timetable_entries SET title=?2,kind=?3,day_of_week=?4,date=?5,start_min=?6,end_min=?7,recurrence=?8,valid_from=?9,valid_to=?10,notes=?11 WHERE id=?1",
                params![id, e.title.trim(), e.kind, e.day_of_week, e.date, s, en, e.recurrence, e.valid_from, e.valid_to, e.notes],
            )?;
            Ok(json!({"id": id}))
        }
        None => {
            c.execute(
                "INSERT INTO timetable_entries(title,kind,day_of_week,date,start_min,end_min,recurrence,valid_from,valid_to,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![e.title.trim(), e.kind, e.day_of_week, e.date, s, en, e.recurrence, e.valid_from, e.valid_to, e.notes],
            )?;
            Ok(json!({"id": c.last_insert_rowid()}))
        }
    }
}

pub fn delete(db: &Db, id: i64) -> Result<()> {
    db.conn().execute("DELETE FROM timetable_entries WHERE id=?1", [id])?;
    Ok(())
}

#[derive(Debug, Clone)]
struct Row {
    id: i64,
    title: String,
    kind: String,
    dow: Option<i32>,
    date: Option<String>,
    s: i32,
    e: i32,
    rec: String,
    from: Option<String>,
    to: Option<String>,
}

fn rows(db: &Db) -> Result<Vec<Row>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT id,title,kind,day_of_week,date,start_min,end_min,recurrence,valid_from,valid_to FROM timetable_entries")?;
    let v = st
        .query_map([], |r| {
            Ok(Row {
                id: r.get(0)?, title: r.get(1)?, kind: r.get(2)?, dow: r.get(3)?, date: r.get(4)?, s: r.get(5)?, e: r.get(6)?,
                rec: r.get(7)?, from: r.get(8)?, to: r.get(9)?,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(v)
}

pub fn list(db: &Db) -> Result<Value> {
    let v: Vec<Value> = rows(db)?
        .into_iter()
        .map(|r| {
            json!({"id": r.id, "title": r.title, "kind": r.kind, "day_of_week": r.dow, "date": r.date, "start": fmt_hm(r.s), "end": fmt_hm(r.e),
                   "recurrence": r.rec, "valid_from": r.from, "valid_to": r.to})
        })
        .collect();
    Ok(json!(v))
}

fn applies(r: &Row, d: NaiveDate) -> bool {
    if let Some(f) = r.from.as_deref().and_then(parse_date) {
        if d < f {
            return false;
        }
    }
    if let Some(t) = r.to.as_deref().and_then(parse_date) {
        if d > t {
            return false;
        }
    }
    match r.rec.as_str() {
        "weekly" => r.dow == Some(dow(d)),
        "daily" => true,
        "once" => r.date.as_deref().and_then(parse_date) == Some(d),
        _ => false,
    }
}

/// Intervals [start,end) in minutes within the given day, with their kind and title.
fn day_blocks(all: &[Row], d: NaiveDate) -> Vec<(i32, i32, String, String)> {
    let mut out = vec![];
    for r in all {
        if applies(r, d) {
            if r.e > r.s {
                out.push((r.s, r.e, r.kind.clone(), r.title.clone()));
            } else {
                out.push((r.s, 1440, r.kind.clone(), r.title.clone()));
            }
        }
        // Wrap-around from the previous day (e.g. sleep 23:00-07:00).
        if r.e < r.s && applies(r, d - Duration::days(1)) {
            out.push((0, r.e, r.kind.clone(), r.title.clone()));
        }
    }
    out.sort();
    out
}

fn subtract(free: Vec<(i32, i32)>, busy: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut cur = free;
    for &(bs, be) in busy {
        let mut next = vec![];
        for (fs, fe) in cur {
            if be <= fs || bs >= fe {
                next.push((fs, fe));
            } else {
                if bs > fs {
                    next.push((fs, bs));
                }
                if be < fe {
                    next.push((be, fe));
                }
            }
        }
        cur = next;
    }
    cur
}

#[derive(Debug, Clone, Serialize)]
pub struct Slot {
    pub start: i32,
    pub end: i32,
    pub preferred: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayAvailability {
    pub date: String,
    pub weekday: i32,
    pub has_timetable: bool,
    pub rest_day: bool,
    pub slots: Vec<Slot>,
    pub free_minutes: i32,
    pub training_minutes: i32,
    pub busy: Vec<Value>,
    pub note: Option<String>,
}

pub fn availability(db: &Db, d: NaiveDate) -> Result<DayAvailability> {
    let all = rows(db)?;
    let planning = crate::settings::get(db, "planning")?;
    let profile = crate::settings::get(db, "profile")?;
    let min_block = planning["min_block_minutes"].as_i64().unwrap_or(30) as i32;
    let max_daily = planning["max_daily_minutes"].as_i64().unwrap_or(300) as i32;
    let buffer = planning["buffer_minutes"].as_i64().unwrap_or(10) as i32;
    let rest_days: Vec<i64> = planning["rest_days"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    let rest_day = rest_days.contains(&(dow(d) as i64));
    let blocks = day_blocks(&all, d);
    let has_timetable = !all.is_empty();
    let busy: Vec<(i32, i32)> = blocks
        .iter()
        .filter(|b| BUSY_KINDS.contains(&b.2.as_str()))
        .map(|b| if b.2 == "sleep" { (b.0, b.1) } else { ((b.0 - buffer).max(0), (b.1 + buffer).min(1440)) })
        .collect();
    let preferred: Vec<(i32, i32)> = blocks.iter().filter(|b| b.2 == "preferred_training").map(|b| (b.0, b.1)).collect();
    let busy_json: Vec<Value> = blocks.iter().map(|b| json!({"start": fmt_hm(b.0), "end": fmt_hm(b.1), "kind": b.2, "title": b.3})).collect();
    if !has_timetable {
        let hours = profile["daily_hours_max"].as_f64().unwrap_or(4.0);
        let mins = ((hours * 60.0) as i32).min(max_daily);
        return Ok(DayAvailability {
            date: crate::time::date_str(d), weekday: dow(d), has_timetable, rest_day,
            slots: vec![], free_minutes: mins, training_minutes: if rest_day { 0 } else { mins }, busy: busy_json,
            note: Some("No timetable entered yet: using the daily estimate from your profile. Add your school timetable for accurate planning.".into()),
        });
    }
    let free = subtract(vec![(0, 1440)], &busy);
    let mut slots: Vec<Slot> = vec![];
    for (s, e) in free {
        if e - s < min_block {
            continue;
        }
        // Split into preferred / non-preferred segments.
        let pref_parts: Vec<(i32, i32)> = preferred.iter().filter_map(|&(ps, pe)| {
            let (a, b) = (s.max(ps), e.min(pe));
            if b > a { Some((a, b)) } else { None }
        }).collect();
        let non_pref = subtract(vec![(s, e)], &pref_parts);
        for (a, b) in pref_parts {
            slots.push(Slot { start: a, end: b, preferred: true });
        }
        for (a, b) in non_pref {
            if b - a >= min_block {
                slots.push(Slot { start: a, end: b, preferred: false });
            }
        }
    }
    slots.sort_by_key(|s| s.start);
    let free_minutes: i32 = slots.iter().map(|s| s.end - s.start).sum();
    Ok(DayAvailability {
        date: crate::time::date_str(d), weekday: dow(d), has_timetable, rest_day,
        training_minutes: if rest_day { 0 } else { free_minutes.min(max_daily) },
        slots, free_minutes, busy: busy_json,
        note: if rest_day { Some("Configured rest day: no training is planned.".into()) } else { None },
    })
}

pub fn week_availability(db: &Db, start: NaiveDate, days: i64) -> Result<Value> {
    let mut out = vec![];
    for i in 0..days {
        out.push(serde_json::to_value(availability(db, start + Duration::days(i))?)?);
    }
    Ok(json!(out))
}

fn parse_day(s: &str) -> Option<i32> {
    let t = s.trim().to_lowercase();
    let names = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    if let Some(i) = names.iter().position(|n| t.starts_with(n)) {
        return Some(i as i32);
    }
    // Uzbek / Russian short names
    let uz = ["dush", "sesh", "chor", "pay", "jum", "shan", "yak"];
    if let Some(i) = uz.iter().position(|n| t.starts_with(n)) {
        return Some(i as i32);
    }
    let ru = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
    if let Some(i) = ru.iter().position(|n| t.starts_with(n)) {
        return Some(i as i32);
    }
    t.parse::<i32>().ok().map(|n| if (1..=7).contains(&n) { n - 1 } else { n }).filter(|n| (0..=6).contains(n))
}

/// CSV columns: title,kind,day,start,end[,date,notes]. `day` accepts Mon..Sun, 1-7, Uzbek/Russian short names, or "daily".
pub fn import_csv(db: &Db, text: &str, replace: bool) -> Result<Value> {
    let mut rdr = csv::ReaderBuilder::new().flexible(true).trim(csv::Trim::All).from_reader(text.as_bytes());
    let headers: Vec<String> = rdr.headers()?.iter().map(|h| h.to_lowercase()).collect();
    let col = |n: &str| headers.iter().position(|h| h == n);
    let (ct, ck, cd, cs, ce, cdate, cn) = (col("title"), col("kind"), col("day"), col("start"), col("end"), col("date"), col("notes"));
    if ct.is_none() || cs.is_none() || ce.is_none() {
        return invalid("CSV needs columns: title, kind, day, start, end (optional: date, notes)");
    }
    let mut entries = vec![];
    let mut errors = vec![];
    for (i, rec) in rdr.records().enumerate() {
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                errors.push(format!("row {}: {e}", i + 2));
                continue;
            }
        };
        let g = |c: Option<usize>| c.and_then(|c| rec.get(c)).map(|s| s.to_string()).unwrap_or_default();
        let date = g(cdate);
        let e = Entry {
            id: None,
            title: g(ct),
            kind: { let k = g(ck).to_lowercase(); if k.is_empty() { "school".into() } else { k } },
            day_of_week: parse_day(&g(cd)),
            date: if date.is_empty() { None } else { Some(date.clone()) },
            start: g(cs),
            end: g(ce),
            recurrence: if !date.is_empty() {
                "once".into()
            } else if ["daily", "every day", "everyday", "har kuni", "ежедневно"].contains(&g(cd).trim().to_lowercase().as_str()) {
                "daily".into()
            } else {
                "weekly".into()
            },
            valid_from: None,
            valid_to: None,
            notes: { let n = g(cn); if n.is_empty() { None } else { Some(n) } },
        };
        match validate(&e) {
            Ok(_) => entries.push(e),
            Err(err) => errors.push(format!("row {}: {err}", i + 2)),
        }
    }
    if replace && !entries.is_empty() {
        db.conn().execute("DELETE FROM timetable_entries", [])?;
    }
    let n = entries.len();
    for e in &entries {
        save(db, e)?;
    }
    Ok(json!({"imported": n, "errors": errors}))
}

pub fn export_csv(db: &Db) -> Result<String> {
    let mut w = csv::Writer::from_writer(vec![]);
    w.write_record(["title", "kind", "day", "start", "end", "date", "notes"])?;
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let c = db.conn();
    let mut st = c.prepare("SELECT title,kind,day_of_week,start_min,end_min,date,notes FROM timetable_entries ORDER BY day_of_week,start_min")?;
    let mut q = st.query([])?;
    while let Some(r) = q.next()? {
        let d: Option<i32> = r.get(2)?;
        w.write_record([
            r.get::<_, String>(0)?, r.get::<_, String>(1)?, d.map(|x| days[x as usize].to_string()).unwrap_or_default(),
            fmt_hm(r.get(3)?), fmt_hm(r.get(4)?), r.get::<_, Option<String>>(5)?.unwrap_or_default(), r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        ])?;
    }
    drop(q);
    Ok(String::from_utf8(w.into_inner().map_err(|e| CoachError::Other(e.to_string()))?).unwrap_or_default())
}

pub fn has_entries(db: &Db) -> bool {
    db.conn().query_row("SELECT 1 FROM timetable_entries LIMIT 1", [], |_| Ok(())).optional().ok().flatten().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(title: &str, kind: &str, d: i32, s: &str, en: &str) -> Entry {
        Entry { id: None, title: title.into(), kind: kind.into(), day_of_week: Some(d), date: None, start: s.into(), end: en.into(), recurrence: "weekly".into(), valid_from: None, valid_to: None, notes: None }
    }
    #[test]
    fn computes_free_time_around_school_and_sleep() {
        let db = Db::open_in_memory().unwrap();
        crate::settings::save(&db, "planning", &json!({"buffer_minutes": 0, "max_daily_minutes": 600})).unwrap();
        // Monday 2026-12-07
        save(&db, &e("School", "school", 0, "08:00", "14:00")).unwrap();
        for d in 0..7 {
            save(&db, &e("Sleep", "sleep", d, "23:00", "07:00")).unwrap();
        }
        save(&db, &e("Evening training", "preferred_training", 0, "17:00", "20:00")).unwrap();
        let a = availability(&db, NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()).unwrap();
        // free: 07:00-08:00 (60) + 14:00-23:00 (540) = 600
        assert_eq!(a.free_minutes, 600);
        assert!(a.slots.iter().any(|s| s.preferred && s.start == 17 * 60 && s.end == 20 * 60));
        assert_eq!(a.training_minutes, 600);
    }
    #[test]
    fn rejects_bad_entries_and_imports_csv() {
        let db = Db::open_in_memory().unwrap();
        assert!(save(&db, &e("x", "school", 0, "10:00", "09:00")).is_err());
        let csv = "title,kind,day,start,end\nMath,lesson,Mon,08:00,08:45\nPhysics,lesson,Dushanba,09:00,09:45\nBad,lesson,Mon,99:00,10:00\n";
        let r = import_csv(&db, csv, false).unwrap();
        assert_eq!(r["imported"], 2);
        assert_eq!(r["errors"].as_array().unwrap().len(), 1);
        // "daily" rows apply to every day of the week
        let r = import_csv(&db, "title,kind,day,start,end\nSleep,sleep,daily,23:00,07:00\n", false).unwrap();
        assert_eq!(r["imported"], 1, "{r}");
        let rows = list(&db).unwrap();
        assert!(rows.as_array().unwrap().iter().any(|x| x["title"] == "Sleep" && x["recurrence"] == "daily"));
    }
    #[test]
    fn no_timetable_uses_profile_estimate() {
        let db = Db::open_in_memory().unwrap();
        let a = availability(&db, NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()).unwrap();
        assert_eq!(a.training_minutes, 300);
        assert!(a.note.is_some());
    }
}
