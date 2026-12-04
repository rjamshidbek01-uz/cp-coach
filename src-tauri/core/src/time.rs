use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};

pub fn now() -> DateTime<Utc> {
    Utc::now()
}

pub fn now_iso() -> String {
    iso(Utc::now())
}

pub fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn parse(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.with_timezone(&Utc));
    }
    if let Ok(t) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Some(Utc.from_utc_datetime(&t));
    }
    if let Ok(t) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return Some(Utc.from_utc_datetime(&t));
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0)?));
    }
    None
}

pub fn offset(minutes: i32) -> FixedOffset {
    FixedOffset::east_opt(minutes * 60).unwrap_or_else(|| FixedOffset::east_opt(5 * 3600).unwrap())
}

pub fn to_local(t: DateTime<Utc>, offset_min: i32) -> DateTime<FixedOffset> {
    t.with_timezone(&offset(offset_min))
}

pub fn local_date(t: DateTime<Utc>, offset_min: i32) -> NaiveDate {
    to_local(t, offset_min).date_naive()
}

/// Convert a local date + minute-of-day to UTC.
pub fn local_to_utc(date: NaiveDate, minute_of_day: i32, offset_min: i32) -> DateTime<Utc> {
    let naive = date.and_hms_opt(0, 0, 0).unwrap() + Duration::minutes(minute_of_day as i64);
    offset(offset_min).from_local_datetime(&naive).single().unwrap().with_timezone(&Utc)
}

/// Monday of the local week containing `d`.
pub fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// 0 = Monday ... 6 = Sunday
pub fn dow(d: NaiveDate) -> i32 {
    d.weekday().num_days_from_monday() as i32
}

pub fn minutes_between(a: DateTime<Utc>, b: DateTime<Utc>) -> i64 {
    (b - a).num_minutes()
}

pub fn date_str(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// Parse "HH:MM" into minute-of-day.
pub fn parse_hm(s: &str) -> Option<i32> {
    let mut it = s.trim().split(':');
    let h: i32 = it.next()?.trim().parse().ok()?;
    let m: i32 = it.next().unwrap_or("0").trim().parse().ok()?;
    if !(0..=24).contains(&h) || !(0..60).contains(&m) || (h == 24 && m != 0) {
        return None;
    }
    Some(h * 60 + m)
}

pub fn fmt_hm(m: i32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_conversion_uzbekistan() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let t = local_to_utc(d, 19 * 60, 300);
        assert_eq!(iso(t), "2026-12-04T14:00:00Z");
        assert_eq!(local_date(t, 300), d);
    }
    #[test]
    fn hm_parse() {
        assert_eq!(parse_hm("07:30"), Some(450));
        assert_eq!(parse_hm("24:00"), Some(1440));
        assert_eq!(parse_hm("25:00"), None);
        assert_eq!(fmt_hm(450), "07:30");
    }
    #[test]
    fn week_start_monday() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(); // Sunday
        assert_eq!(week_start(d), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
    }
}
