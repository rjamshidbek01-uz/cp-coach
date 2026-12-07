//! Analytics acceptance tests. They run the real command router and the real
//! PostHog SDK against a local mock ingestion server, so they check what would
//! actually go over the wire.
//!
//! | # | Criterion | Test |
//! |---|-----------|------|
//! | 1 | On by default; turning it off at first launch sends nothing | `a1_on_by_default_and_turning_off_at_first_launch_sends_nothing` |
//! | 2 | An installation keeps its ID across restarts | `a2_installation_id_is_stable_across_restarts` |
//! | 3 | An active session is counted correctly | `a3_active_session_is_counted_once` |
//! | 4 | Background tray use is not counted | `a4_tray_and_background_use_is_not_counted` |
//! | 5 | DAU, WAU and MAU can be calculated | `a5_dau_wau_mau_from_session_events` |
//! | 6 | Opting out stops future events | `a6_opting_out_stops_future_events` |
//! | 7 | Outages do not affect the app | `a7_posthog_outage_does_not_affect_the_app` |

use chrono::{DateTime, Duration, NaiveDate, Utc};
use coach_core::api::dispatch;
use coach_core::telemetry::{Config, Telemetry};
use coach_core::{Core, NullNotifier};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

struct Mock {
    url: String,
    bodies: Arc<Mutex<Vec<Value>>>,
    status: Arc<AtomicU16>,
}

impl Mock {
    fn start() -> Mock {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let status = Arc::new(AtomicU16::new(200));
        let (b, s) = (bodies.clone(), status.clone());
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let code = s.load(Ordering::SeqCst);
                let resp = if code == 200 {
                    b.lock().unwrap().push(v.clone());
                    let mut results = serde_json::Map::new();
                    for e in events_in(&v) {
                        results.insert(e["uuid"].as_str().unwrap_or_default().to_string(), json!({"result": "ok"}));
                    }
                    tiny_http::Response::from_string(json!({"results": results}).to_string())
                } else {
                    tiny_http::Response::from_string("{\"error\":\"unavailable\"}").with_status_code(code)
                };
                let _ = req.respond(resp.with_header("Content-Type: application/json".parse::<tiny_http::Header>().unwrap()));
            }
        });
        Mock { url, bodies, status }
    }

    fn events(&self) -> Vec<Value> {
        self.bodies.lock().unwrap().iter().flat_map(events_in).collect()
    }
    fn names(&self) -> Vec<String> {
        self.events().iter().map(|e| e["event"].as_str().unwrap_or("").to_string()).collect()
    }
}

/// Every object carrying an `event` name, wherever the SDK puts it in the body.
fn events_in(v: &Value) -> Vec<Value> {
    let mut out = vec![];
    match v {
        Value::Array(a) => a.iter().for_each(|x| out.extend(events_in(x))),
        Value::Object(o) => {
            if o.get("event").map(|e| e.is_string()).unwrap_or(false) && o.contains_key("distinct_id") {
                out.push(v.clone());
            } else {
                o.values().for_each(|x| out.extend(events_in(x)));
            }
        }
        _ => {}
    }
    out
}

fn cfg(host: &str) -> Config {
    Config::new(Some("phc_testprojectkey".into()), Some(host.into()), "1.1.0")
}

fn open(dir: &std::path::Path, host: &str) -> Core {
    let core = Core::open_with(dir, Arc::new(NullNotifier), cfg(host)).unwrap();
    core.telemetry.on_startup(Utc::now()).unwrap();
    core
}

async fn call(core: &Core, cmd: &str, args: Value) -> Value {
    dispatch(core, cmd, args).await.unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

/// Uses the app the way a person does: a training session and a contest.
async fn use_the_app(core: &Core) {
    let s = call(core, "sessions.generate", json!({"session_type": "revision", "minutes": 60})).await;
    let id = s["id"].as_i64().unwrap();
    call(core, "sessions.start", json!({"id": id})).await;
    call(core, "sessions.complete", json!({"id": id})).await;
    let p = call(core, "contests.start", json!({"title": "Codeforces Round with a private name", "kind": "virtual", "duration_min": 120, "problems": []})).await;
    call(core, "contests.finish", json!({"id": p["id"], "rank": 321, "notes": "my private notes"})).await;
}

async fn flush(core: &Core) -> Value {
    call(core, "telemetry.flush", json!({})).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a1_on_by_default_and_turning_off_at_first_launch_sends_nothing() {
    // Default: a fresh installation sends without any action.
    let mock = Mock::start();
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    let st = call(&core, "telemetry.status", json!({})).await;
    assert_eq!(st["consent"], "unset");
    assert_eq!(st["enabled"], true);
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    use_the_app(&core).await;
    // Nothing leaves during the first minutes, while the notice can still be answered.
    assert_eq!(flush(&core).await["attempted"], 0);
    let r = core.telemetry.flush(Utc::now() + Duration::minutes(3)).await;
    assert!(r.error.is_none(), "{r:?}");
    let mut names = mock.names();
    names.sort();
    assert_eq!(names, vec!["app_first_open", "app_session_started", "contest_session_completed", "training_session_completed"]);

    // "Turn off" in the first-launch notice, before the first delivery: nothing
    // is ever sent, and the queued first open is deleted.
    let mock = Mock::start();
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    let st = call(&core, "telemetry.set_consent", json!({"granted": false})).await;
    assert_eq!(st["queued"], 0);
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    use_the_app(&core).await;
    flush(&core).await;
    drop(core);
    let core = open(dir.path(), &mock.url); // restart: the choice is kept
    use_the_app(&core).await;
    flush(&core).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(mock.bodies.lock().unwrap().is_empty(), "requests were made after turning analytics off");
    assert_eq!(core.telemetry.queue_len().unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a2_installation_id_is_stable_across_restarts() {
    let mock = Mock::start();
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    call(&core, "telemetry.set_consent", json!({"granted": true})).await;
    let id1 = call(&core, "telemetry.status", json!({})).await["installation_id"].as_str().unwrap().to_string();
    flush(&core).await;
    drop(core);
    // Restart, then an update to a new version.
    let core = open(dir.path(), &mock.url);
    let id2 = call(&core, "telemetry.status", json!({})).await["installation_id"].as_str().unwrap().to_string();
    drop(core);
    let core = Core::open_with(dir.path(), Arc::new(NullNotifier), Config::new(Some("phc_testprojectkey".into()), Some(mock.url.clone()), "1.2.0")).unwrap();
    core.telemetry.on_startup(Utc::now()).unwrap();
    let id3 = core.telemetry.installation_id().unwrap();
    assert_eq!(id1, id2);
    assert_eq!(id1, id3);
    assert_eq!(call(&core, "telemetry.status", json!({})).await["consent"], "granted");
    flush(&core).await;
    let evs = mock.events();
    assert!(evs.iter().all(|e| e["distinct_id"] == id1.as_str()), "all events use the installation id");
    assert_eq!(mock.names(), vec!["app_first_open", "app_updated"]);
    assert_eq!(evs[1]["properties"]["previous_version"], "1.1.0");
    // The first open is never sent twice, even after restarts and re-consent.
    call(&core, "telemetry.set_consent", json!({"granted": true})).await;
    flush(&core).await;
    assert_eq!(mock.names().iter().filter(|n| *n == "app_first_open").count(), 1);
    // Telemetry state is outside the main database, so not in exports or backups.
    let out = dir.path().join("export.json");
    call(&core, "data.export_json", json!({"path": out.to_string_lossy()})).await;
    let export = std::fs::read_to_string(&out).unwrap();
    assert!(export.len() > 100);
    assert!(!export.contains(&id1));
    assert!(!export.contains("app_first_open"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a3_active_session_is_counted_once() {
    let mock = Mock::start();
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    call(&core, "telemetry.set_consent", json!({"granted": true})).await;
    // Many interaction pings and re-renders within one sitting.
    let first = call(&core, "telemetry.activity", json!({"foreground": true})).await;
    assert_eq!(first["new_session"], true);
    for _ in 0..20 {
        assert_eq!(call(&core, "telemetry.activity", json!({"foreground": true})).await["new_session"], false);
    }
    use_the_app(&core).await;
    flush(&core).await;
    let names = mock.names();
    assert_eq!(names.iter().filter(|n| *n == "app_session_started").count(), 1);
    assert_eq!(names.iter().filter(|n| *n == "training_session_completed").count(), 1);
    assert_eq!(names.iter().filter(|n| *n == "contest_session_completed").count(), 1);
    // Only coarse, allowlisted properties go over the wire.
    let body = serde_json::to_string(&*mock.bodies.lock().unwrap()).unwrap();
    for secret in ["private name", "my private notes", "321", "Revision"] {
        assert!(!body.contains(secret), "{secret:?} leaked");
    }
    for e in mock.events() {
        let keys: HashSet<String> = e["properties"].as_object().unwrap().keys().filter(|k| !k.starts_with('$')).cloned().collect();
        let allowed: HashSet<String> = ["app_version", "os", "session_type", "duration_bucket", "contest_kind", "previous_version"].iter().map(|s| s.to_string()).collect();
        assert!(keys.is_subset(&allowed), "unexpected properties {keys:?}");
        let sdk: Vec<&String> = e["properties"].as_object().unwrap().keys().filter(|k| k.starts_with('$')).collect();
        for k in sdk {
            assert!(["$lib", "$lib_version", "$lib_version__major", "$lib_version__minor", "$lib_version__patch", "$geoip_disable"].contains(&k.as_str()), "unexpected SDK property {k}");
        }
        assert_eq!(e["properties"]["$geoip_disable"], true);
    }
    let t = mock.events().into_iter().find(|e| e["event"] == "training_session_completed").unwrap();
    assert_eq!(t["properties"]["session_type"], "revision");
    let c = mock.events().into_iter().find(|e| e["event"] == "contest_session_completed").unwrap();
    assert_eq!(c["properties"]["contest_kind"], "virtual");
    // A contest recorded afterwards ("past") counts once, with its planned length.
    let past = call(&core, "contests.start", json!({"title": "IOI 2025 day 1 at home", "kind": "past", "duration_min": 300, "started_at": "2026-11-30T05:00:00Z", "problems": []})).await;
    call(&core, "contests.finish", json!({"id": past["id"]})).await;
    flush(&core).await;
    let pasts: Vec<Value> = mock.events().into_iter().filter(|e| e["properties"]["contest_kind"] == "past").collect();
    assert_eq!(pasts.len(), 1);
    assert_eq!(pasts[0]["properties"]["duration_bucket"], "5h+");
    // Completing an already completed session or contest again is not a new event.
    let s = call(&core, "sessions.list", json!({})).await;
    call(&core, "sessions.complete", json!({"id": s[0]["id"]})).await;
    assert_eq!(core.telemetry.queue_len().unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a4_tray_and_background_use_is_not_counted() {
    let mock = Mock::start();
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    call(&core, "telemetry.set_consent", json!({"granted": true})).await;
    flush(&core).await;
    // Background start (--minimized), tray, hidden or unfocused window: the
    // shell reports foreground=false, or the UI sends nothing at all.
    for _ in 0..50 {
        assert_eq!(call(&core, "telemetry.activity", json!({"foreground": false})).await["counted"], false);
        call(&core, "telemetry.activity", json!({})).await;
    }
    flush(&core).await;
    assert_eq!(mock.names(), vec!["app_first_open"]);
}

/// Reference implementation of the dashboard definitions (docs/analytics.md):
/// an installation is active on a day if it sent `app_session_started` that day.
/// DAU/WAU/MAU = distinct installation IDs over 1, 7 and 30 days ending on `day`.
fn active(events: &[(String, String, DateTime<Utc>)], day: NaiveDate, days: i64) -> usize {
    let from = day - Duration::days(days - 1);
    events.iter().filter(|(ev, _, t)| ev == "app_session_started" && t.date_naive() >= from && t.date_naive() <= day).map(|(_, id, _)| id.clone()).collect::<HashSet<_>>().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn a5_dau_wau_mau_from_session_events() {
    // Three installations simulated through the real telemetry code, with the
    // events captured by the mock ingestion server.
    let mock = Mock::start();
    let base = DateTime::parse_from_rfc3339("2026-11-01T08:00:00Z").unwrap().with_timezone(&Utc);
    // install → days (offset from Nov 1) on which it is used, with 3 sittings per day.
    let plan: Vec<Vec<i64>> = vec![(0..30).collect(), vec![0, 7, 14, 21, 29], vec![29]];
    let mut ids = vec![];
    for days in &plan {
        let dir = tempfile::tempdir().unwrap();
        let t = Telemetry::open(&dir.path().join("telemetry.db"), cfg(&mock.url)).unwrap();
        t.on_startup(base).unwrap();
        t.set_consent(true, base).unwrap();
        for d in days {
            let day = base + Duration::days(*d);
            for (h, fg) in [(0, true), (1, false), (2, true), (6, true)] {
                for m in [0, 5, 10] {
                    t.record_activity(day + Duration::hours(h) + Duration::minutes(m), fg).unwrap();
                }
            }
        }
        while t.queue_len().unwrap() > 0 {
            // Delivered while all events are younger than the 30-day queue limit.
            let r = t.flush(base + Duration::days(29) + Duration::hours(20)).await;
            assert!(r.error.is_none(), "{r:?}");
        }
        ids.push(t.installation_id().unwrap());
    }
    let events: Vec<(String, String, DateTime<Utc>)> = mock
        .events()
        .iter()
        .map(|e| (e["event"].as_str().unwrap().into(), e["distinct_id"].as_str().unwrap().into(), DateTime::parse_from_rfc3339(e["timestamp"].as_str().unwrap()).unwrap().with_timezone(&Utc)))
        .collect();
    // Hours 0 and 2 are one sitting (the 1h tray time does not split or extend
    // it: gap from 0:10 to 2:00 is > 30 min, so it is a second session); 6h is a third.
    let per_install: HashMap<String, usize> = events.iter().filter(|e| e.0 == "app_session_started").fold(HashMap::new(), |mut m, e| {
        *m.entry(e.1.clone()).or_default() += 1;
        m
    });
    assert_eq!(per_install[&ids[0]], 30 * 3);
    assert_eq!(per_install[&ids[2]], 3);
    let nov = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
    assert_eq!(active(&events, nov(30), 1), 3); // DAU on the last day: everyone
    assert_eq!(active(&events, nov(29), 1), 1); // only the daily user
    assert_eq!(active(&events, nov(15), 1), 2); // daily + weekly user (day 14)
    assert_eq!(active(&events, nov(16), 1), 1);
    assert_eq!(active(&events, nov(20), 7), 2); // WAU
    assert_eq!(active(&events, nov(30), 7), 3);
    assert_eq!(active(&events, nov(29), 30), 2); // MAU before the third install appears
    assert_eq!(active(&events, nov(30), 30), 3);
    // Each installation's first open is counted once.
    assert_eq!(events.iter().filter(|e| e.0 == "app_first_open").count(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a6_opting_out_stops_future_events() {
    let mock = Mock::start();
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    call(&core, "telemetry.set_consent", json!({"granted": true})).await;
    flush(&core).await;
    let before = mock.events().len();
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    use_the_app(&core).await;
    assert!(core.telemetry.queue_len().unwrap() > 0);
    let st = call(&core, "telemetry.set_consent", json!({"granted": false})).await;
    assert_eq!(st["queued"], 0, "unsent events are deleted on opt-out");
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    use_the_app(&core).await;
    flush(&core).await;
    drop(core);
    let core = open(dir.path(), &mock.url);
    use_the_app(&core).await;
    flush(&core).await;
    assert_eq!(mock.events().len(), before);
    // Consent can be given again later.
    call(&core, "telemetry.set_consent", json!({"granted": true})).await;
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    flush(&core).await;
    assert_eq!(mock.names().last().unwrap(), "app_session_started");
    // Manual "delete queued events".
    use_the_app(&core).await;
    assert!(call(&core, "telemetry.clear_queue", json!({})).await["deleted"].as_i64().unwrap() > 0);
    assert_eq!(core.telemetry.queue_len().unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a7_posthog_outage_does_not_affect_the_app() {
    // 1. Nothing listening at all.
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), "http://127.0.0.1:9");
    // Directly, so no background flush races the assertions below.
    core.telemetry.set_consent(true, Utc::now()).unwrap();
    let t = std::time::Instant::now();
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    use_the_app(&core).await;
    assert!(t.elapsed() < std::time::Duration::from_secs(5), "app commands must not wait for analytics");
    let r = flush(&core).await;
    assert!(r["error"].is_string());
    assert_eq!(core.telemetry.queue_len().unwrap(), 4, "events are kept for a later retry");
    // Backed off: an immediate second flush does not retry.
    assert_eq!(flush(&core).await["attempted"], 0);
    drop(core);

    // 2. Server errors, then recovery.
    let mock = Mock::start();
    mock.status.store(503, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), &mock.url);
    // Directly, so no background flush races the assertions below.
    core.telemetry.set_consent(true, Utc::now()).unwrap();
    call(&core, "telemetry.activity", json!({"foreground": true})).await;
    let r = flush(&core).await;
    assert!(r["error"].is_string());
    use_the_app(&core).await; // still works
    assert_eq!(call(&core, "sessions.list", json!({})).await.as_array().unwrap().len(), 1);
    mock.status.store(200, Ordering::SeqCst);
    let later = Utc::now() + Duration::hours(1);
    let r = core.telemetry.flush(later).await;
    assert!(r.error.is_none(), "{r:?}");
    assert_eq!(r.delivered, 4);
    assert_eq!(core.telemetry.queue_len().unwrap(), 0);
    let mut names = mock.names();
    names.sort();
    assert_eq!(names, vec!["app_first_open", "app_session_started", "contest_session_completed", "training_session_completed"]);
}
