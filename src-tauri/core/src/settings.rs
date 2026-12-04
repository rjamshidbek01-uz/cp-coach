use crate::db::Db;
use crate::error::Result;
use serde_json::{json, Value};

pub const KEYS: &[&str] = &["profile", "notifications", "ai", "tqi", "focus", "app", "planning"];

pub fn defaults(key: &str) -> Value {
    match key {
        "profile" => json!({
            "display_name": "",
            "country": "Uzbekistan",
            "timezone_offset_min": 300,
            "timezone_label": "Uzbekistan (UTC+5)",
            "cf_handle": "",
            "atcoder_handle": "",
            "dmoj_handle": "",
            "current_cf_rating": 1446,
            "main_objective": "Prepare for Uzbekistan IOI selection, particularly TST 2 in February 2027.",
            "main_target_label": "Uzbekistan IOI TST 2",
            "main_target_month": "2027-02",
            "main_target_date": null,
            "secondary_objective": "Reach Codeforces Expert (1600).",
            "secondary_target_rating": 1600,
            "current_level": "Experienced competitive programmer, not a beginner.",
            "curriculum": "Approximately halfway through USACO Platinum.",
            "daily_hours_min": 4.0,
            "daily_hours_max": 5.0,
            "primary_language": "C++",
            "secondary_language": "Python",
            "explanation_language": "English",
            "code_style": "C++ with #include <bits/stdc++.h>, using namespace std;, and #define int long long. Do not add comments to generated code unless requested.",
            "priority_statement": "Prioritise long-term problem-solving improvement and TST preparation over Codeforces rating. Do not optimise for the number of solved problems."
        }),
        "notifications" => json!({
            "enabled": true,
            "quiet_start": "22:30",
            "quiet_end": "07:00",
            "session_start": true,
            "session_lead_min": 5,
            "unfinished_tasks": true,
            "unfinished_reminder_hour": "20:00",
            "contests": true,
            "contest_lead_hours": [24, 1],
            "registration_reminders": true,
            "overload_warning": true,
            "missed_sessions": true,
            "review_due": true,
            "weekly_report": true,
            "max_per_hour": 4
        }),
        "ai" => json!({
            "model": "llama-3.3-70b-versatile",
            "temperature": 0.3,
            "max_tokens": 900
        }),
        "tqi" => json!({
            "weights": {
                "independent": 40, "retention": 20, "progression": 15,
                "coverage": 10, "contest": 10, "reflection": 5
            },
            "window_days": 28
        }),
        "focus" => json!({
            "work_minutes": 50,
            "break_minutes": 10,
            "suppress_notifications": true
        }),
        "app" => json!({
            "minimize_to_tray": true,
            "autostart": false,
            "start_minimized": false,
            "background_sync": true
        }),
        "planning" => json!({
            "min_block_minutes": 30,
            "max_daily_minutes": 300,
            "rest_days": [],
            "buffer_minutes": 10,
            "target_band_low": 100,
            "target_band_high": 350
        }),
        _ => json!({}),
    }
}

fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                match b.get_mut(k) {
                    Some(bv) if bv.is_object() && v.is_object() => merge(bv, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, o) => *b = o.clone(),
    }
}

pub fn get(db: &Db, key: &str) -> Result<Value> {
    let mut v = defaults(key);
    if let Some(stored) = db.get_setting(key)? {
        merge(&mut v, &stored);
    }
    Ok(v)
}

pub fn save(db: &Db, key: &str, value: &Value) -> Result<Value> {
    if !KEYS.contains(&key) {
        return crate::error::invalid(format!("unknown settings key '{key}'"));
    }
    let mut merged = get(db, key)?;
    merge(&mut merged, value);
    validate(key, &merged)?;
    db.set_setting(key, &merged)?;
    Ok(merged)
}

fn validate(key: &str, v: &Value) -> Result<()> {
    match key {
        "profile" => {
            let off = v["timezone_offset_min"].as_i64().unwrap_or(300);
            if !(-720..=840).contains(&off) {
                return crate::error::invalid("timezone offset out of range");
            }
            let r = v["current_cf_rating"].as_f64().unwrap_or(0.0);
            if !(0.0..=4000.0).contains(&r) {
                return crate::error::invalid("rating out of range");
            }
        }
        "notifications" => {
            for k in ["quiet_start", "quiet_end"] {
                if crate::time::parse_hm(v[k].as_str().unwrap_or("")).is_none() {
                    return crate::error::invalid(format!("{k} must be HH:MM"));
                }
            }
        }
        "tqi" => {
            let w = &v["weights"];
            let total: f64 = ["independent", "retention", "progression", "coverage", "contest", "reflection"]
                .iter()
                .map(|k| w[*k].as_f64().unwrap_or(0.0))
                .sum();
            if total <= 0.0 {
                return crate::error::invalid("TQI weights must sum to a positive value");
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn tz_offset(db: &Db) -> i32 {
    get(db, "profile").ok().and_then(|p| p["timezone_offset_min"].as_i64()).unwrap_or(300) as i32
}

pub fn all(db: &Db) -> Result<Value> {
    let mut m = serde_json::Map::new();
    for k in KEYS {
        m.insert(k.to_string(), get(db, k)?);
    }
    Ok(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_contain_initial_profile() {
        let db = Db::open_in_memory().unwrap();
        let p = get(&db, "profile").unwrap();
        assert_eq!(p["current_cf_rating"], 1446);
        assert_eq!(p["country"], "Uzbekistan");
        assert_eq!(p["secondary_target_rating"], 1600);
    }
    #[test]
    fn save_merges_and_validates() {
        let db = Db::open_in_memory().unwrap();
        let p = save(&db, "profile", &json!({"current_cf_rating": 1500})).unwrap();
        assert_eq!(p["current_cf_rating"], 1500);
        assert_eq!(p["country"], "Uzbekistan");
        assert!(save(&db, "profile", &json!({"current_cf_rating": 99999})).is_err());
        assert!(save(&db, "notifications", &json!({"quiet_start": "nope"})).is_err());
        assert!(save(&db, "bogus", &json!({})).is_err());
    }
}
