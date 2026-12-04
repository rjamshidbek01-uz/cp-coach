//! Acceptance tests 1–10 from the specification (section 16).
//!
//! They go through `api::dispatch`, the same entry point the desktop UI uses,
//! against an on-disk data folder. Network sources are served by a local mock
//! server so the tests are deterministic and never contact real judges.

use coach_core::{api::dispatch, Core, NullNotifier};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const CSES_PAGE: &str = r#"<html><body>
<h2>General</h2><ul><li><a href="/problemset/task/9999">Not a task</a></li></ul>
<h2>Introductory Problems</h2><ul class="task-list">
  <li class="task"><a href="/problemset/task/1068">Weird Algorithm</a></li>
  <li class="task"><a href="/problemset/task/1083">Missing Number</a></li>
</ul>
<h2>Dynamic Programming</h2><ul class="task-list">
  <li class="task"><a href="/problemset/task/1633">Dice Combinations</a></li>
</ul></body></html>"#;

/// Serves the CSES list page; every other path answers 404 (an unreachable source).
fn mock_server() -> (String, Arc<AtomicUsize>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", server.server_addr().to_ip().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let h2 = hits.clone();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            h2.fetch_add(1, Ordering::SeqCst);
            let resp = if req.url().starts_with("/problemset") {
                tiny_http::Response::from_string(CSES_PAGE).with_header("Content-Type: text/html".parse::<tiny_http::Header>().unwrap())
            } else {
                tiny_http::Response::from_string("not found").with_status_code(404)
            };
            let _ = req.respond(resp);
        }
    });
    (addr, hits)
}

fn open(dir: &std::path::Path, mock: &str) -> Core {
    let core = Core::open(dir, Arc::new(NullNotifier)).unwrap();
    for host in ["cses.fi", "codeforces.com", "oj.uz"] {
        core.http.set_override(host, mock);
    }
    // Nothing listens on port 9: behaves like being offline.
    core.http.set_override("acm.timus.ru", "http://127.0.0.1:9");
    core
}

async fn call(core: &Core, cmd: &str, args: Value) -> Value {
    dispatch(core, cmd, args).await.unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn count(core: &Core, sql: &str) -> i64 {
    core.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn t01_url_import_creates_a_problem_record() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    let r = call(&core, "problems.import_urls", json!({"urls": "https://cses.fi/problemset/task/1633\nhttps://acm.timus.ru/problem.aspx?space=1&num=1001\nnot a url\nhttps://oj.uz/problem/view/NO_SUCH_TASK"})).await;
    let res = r["results"].as_array().unwrap();
    assert_eq!(res[0]["status"], "created");
    assert_eq!(res[0]["title_verified"], true);
    assert_eq!(res[0]["problem"]["name"], "Dice Combinations");
    // An unreachable source (offline) still yields a record, honestly labelled as unverified.
    assert_eq!(res[1]["status"], "created");
    assert_eq!(res[1]["title_verified"], false);
    assert_eq!(res[1]["problem"]["name"], "1001");
    assert_eq!(res[2]["ok"], false);
    // A page that does not exist is not turned into a record.
    assert_eq!(res[3]["ok"], false);
    assert_eq!(count(&core, "SELECT COUNT(*) FROM problems WHERE platform='oj.uz'"), 0);
    // Importing the same URL again does not duplicate it.
    let again = call(&core, "problems.import_urls", json!({"urls": ["https://cses.fi/problemset/task/1633"]})).await;
    assert_eq!(again["results"][0]["status"], "already_exists");
    assert_eq!(count(&core, "SELECT COUNT(*) FROM problems WHERE platform='cses' AND external_id='1633'"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn t02_sync_imports_without_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    // A problem imported by URL first must be merged, not duplicated, by the sync.
    call(&core, "problems.import_urls", json!({"urls": ["https://cses.fi/problemset/task/1068"]})).await;
    let first = call(&core, "sync.run", json!({"source": "cses"})).await;
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(count(&core, "SELECT COUNT(*) FROM problems WHERE platform='cses'"), 3);
    let second = call(&core, "sync.run", json!({"source": "cses"})).await;
    assert_eq!(second["ok"], true);
    assert_eq!(second["new_problems"], 0);
    assert_eq!(count(&core, "SELECT COUNT(*) FROM problems WHERE platform='cses'"), 3);
    assert_eq!(count(&core, "SELECT COUNT(*) FROM (SELECT platform,external_id FROM problems GROUP BY 1,2 HAVING COUNT(*)>1)"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn t03_a_failing_source_does_not_break_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    for s in call(&core, "sources.list", json!({})).await.as_array().unwrap() {
        let id = s["id"].as_str().unwrap();
        if s["syncable"] == true {
            call(&core, "sync.configure", json!({"source": id, "enabled": id == "cses" || id == "codeforces"})).await;
        }
    }
    let runs = call(&core, "sync.run_all", json!({})).await;
    let by = |id: &str| runs.as_array().unwrap().iter().find(|r| r["source"] == id).cloned().unwrap();
    assert_eq!(by("codeforces")["ok"], false);
    assert_eq!(by("cses")["ok"], true);
    assert_eq!(count(&core, "SELECT COUNT(*) FROM problems WHERE platform='cses'"), 3);
    let status = call(&core, "sync.status", json!({})).await;
    let cf = status.as_array().unwrap().iter().find(|s| s["info"]["id"] == "codeforces").unwrap();
    assert_eq!(cf["state"]["status"], "error");
    assert!(cf["state"]["last_error"].as_str().is_some());
    // The rest of the app keeps working.
    call(&core, "dashboard.get", json!({})).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn t04_observation_is_scheduled_and_reviewed() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    let o = call(&core, "notebook.save_observation", json!({"key_observation": "Answer only depends on the parity of the number of inversions", "technique": "invariants", "confidence": 2})).await;
    let oid = o["id"].as_i64().unwrap();
    let rid: i64 = core.db.conn().query_row("SELECT id FROM review_items WHERE item_type='observation' AND item_id=?1", [oid], |r| r.get(0)).unwrap();
    // Make it due now and review it.
    core.db.conn().execute("UPDATE review_items SET due_at='2000-01-01T00:00:00Z' WHERE id=?1", [rid]).unwrap();
    let due = call(&core, "srs.due", json!({})).await;
    assert!(due["due"].as_array().unwrap().iter().any(|d| d["id"] == rid));
    let ans = call(&core, "srs.reveal", json!({"id": rid})).await;
    assert!(ans["key_observation"].as_str().unwrap().contains("parity"));
    let r = call(&core, "srs.submit", json!({"review_id": rid, "outcome": "partial", "accuracy": 60, "seconds": 40})).await;
    assert!(r["next_due"].as_str().unwrap() > "2026-01-01");
    assert_eq!(count(&core, "SELECT COUNT(*) FROM recall_attempts"), 1);
    let due = call(&core, "srs.due", json!({})).await;
    assert!(!due["due"].as_array().unwrap().iter().any(|d| d["id"] == rid));
}

#[tokio::test(flavor = "multi_thread")]
async fn t05_timeline_events_are_used_in_analysis() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    let p = call(&core, "contests.start", json!({"title": "Mock TST", "kind": "past", "duration_min": 300, "started_at": "2026-11-30T05:00:00Z",
        "problems": [{"label": "A", "est_difficulty": 1400, "max_score": 100}, {"label": "B", "est_difficulty": 1900, "max_score": 100}, {"label": "C", "est_difficulty": 2600, "max_score": 100}]})).await;
    let id = p["id"].as_i64().unwrap();
    for (label, ev, m, v) in [("C", "open", 0, None), ("C", "abandon", 150, None), ("B", "open", 150, None), ("B", "submit", 200, Some("WA")), ("B", "submit", 230, Some("AC")), ("B", "solved", 230, None)] {
        call(&core, "contests.event", json!({"participation_id": id, "problem_label": label, "event_type": ev, "minute_offset": m, "verdict": v})).await;
    }
    call(&core, "contests.finish", json!({"id": id})).await;
    let a = call(&core, "contests.analyse", json!({"id": id})).await;
    assert_eq!(a["actual_order"], json!(["C", "B"]));
    let failed: Vec<&str> = a["findings"].as_array().unwrap().iter().filter(|f| f["ok"] == false).filter_map(|f| f["key"].as_str()).collect();
    assert!(failed.contains(&"start_choice") && failed.contains(&"sunk_time"), "{failed:?}");
    // Past contests are reconstructed, so every event is marked as estimated.
    assert_eq!(a["data_quality"]["estimated_events"], 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn t06_graph_finds_a_missing_prerequisite() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    call(&core, "graph.self_assess", json!({"topic": "binary_lifting", "confidence": 1})).await;
    let r = call(&core, "graph.check", json!({"topic": "lca"})).await;
    let gap = r["gaps"].as_array().unwrap().iter().find(|g| g["id"] == "binary_lifting").expect("binary lifting should be reported as a gap");
    assert!(gap["reason"].as_str().unwrap().contains("1/5"));
}

#[tokio::test(flavor = "multi_thread")]
async fn t07_focus_time_is_independent_of_uptime() {
    use chrono::{Duration, TimeZone, Utc};
    let core = Core::in_memory().unwrap();
    let t0 = Utc.with_ymd_and_hms(2026, 12, 4, 10, 0, 0).unwrap();
    coach_core::focus::start_at(&core.db, &serde_json::from_value(json!({"label": "Tree DP"})).unwrap(), t0).unwrap();
    for m in 1..=20 {
        coach_core::focus::heartbeat_at(&core.db, t0 + Duration::minutes(m)).unwrap();
    }
    // App left open but the computer slept for three hours: no heartbeats, no focus time.
    let s = coach_core::focus::stop_at(&core.db, None, t0 + Duration::minutes(200)).unwrap();
    assert!(s["focused_seconds"].as_i64().unwrap() <= 21 * 60, "{s}");
    assert_eq!(s["wall_seconds"], 200 * 60);
    assert!(s["interrupted_seconds"].as_i64().unwrap() >= 170 * 60);
}

#[tokio::test(flavor = "multi_thread")]
async fn t08_assisted_solve_is_not_independent() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    call(&core, "sync.run", json!({"source": "cses"})).await;
    let pid: i64 = count(&core, "SELECT id FROM problems WHERE external_id='1633'");
    // Editorial revealed, then the user claims an independent solve.
    assert!(dispatch(&core, "problems.reveal_editorial", json!({"id": pid})).await.is_err(), "reveal needs explicit confirmation");
    call(&core, "problems.reveal_editorial", json!({"id": pid, "confirm": true})).await;
    let r = call(&core, "problems.attempt", json!({"problem_id": pid, "outcome": "solved", "assistance": "independent", "minutes": 40})).await;
    assert_eq!(r["assistance_recorded"], "editorial");
    let rep = call(&core, "reports.generate", json!({})).await;
    assert_eq!(rep["productivity"]["solved_independently"], 0);
    assert_eq!(rep["productivity"]["solved_after_editorial"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn t09_reports_use_real_data_and_flag_small_samples() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let core = open(dir.path(), &mock);
    // Empty database: nothing is invented.
    let empty = call(&core, "reports.generate", json!({})).await;
    assert_eq!(empty["productivity"]["problems_attempted"], 0);
    assert!(empty["strongest"].as_array().unwrap().is_empty());
    assert!(empty["biggest_improvement"].is_null());
    assert!(!empty["data_sufficiency"].as_array().unwrap().is_empty());
    let w = call(&core, "analytics.weaknesses", json!({})).await;
    assert!(w["weaknesses"].as_array().unwrap().is_empty());
    // Two real attempts are reported, but flagged as too few to conclude from.
    call(&core, "sync.run", json!({"source": "cses"})).await;
    for ext in ["1068", "1083"] {
        let pid = count(&core, &format!("SELECT id FROM problems WHERE external_id='{ext}'"));
        call(&core, "problems.attempt", json!({"problem_id": pid, "outcome": "solved", "assistance": "independent", "minutes": 15})).await;
    }
    let rep = call(&core, "reports.generate", json!({})).await;
    assert_eq!(rep["productivity"]["problems_attempted"], 2);
    assert_eq!(rep["productivity"]["solved_independently"], 2);
    assert!(rep["data_sufficiency"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().contains("not reliable")), "{}", rep["data_sufficiency"]);
    assert!(rep["strongest"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn t10_data_survives_restart_and_update() {
    let dir = tempfile::tempdir().unwrap();
    let (mock, _) = mock_server();
    let schema;
    {
        let core = open(dir.path(), &mock);
        call(&core, "sync.run", json!({"source": "cses"})).await;
        let pid = count(&core, "SELECT id FROM problems WHERE external_id='1633'");
        call(&core, "problems.attempt", json!({"problem_id": pid, "outcome": "failed", "minutes": 50})).await;
        call(&core, "notebook.save_mistake", json!({"category": "dp_transition", "title": "Counted ordered sums as unordered", "lesson": "Write the state meaning before transitions"})).await;
        call(&core, "settings.save", json!({"key": "profile", "value": {"cf_handle": "test_handle"}})).await;
        schema = call(&core, "app.info", json!({})).await["schema_version"].clone();
    }
    // "Restart" and "update": reopening runs migrations again on the existing file.
    let core = open(dir.path(), &mock);
    assert_eq!(call(&core, "app.info", json!({})).await["schema_version"], schema);
    assert_eq!(count(&core, "SELECT COUNT(*) FROM problems WHERE platform='cses'"), 3);
    assert_eq!(count(&core, "SELECT COUNT(*) FROM attempt_log"), 1);
    assert_eq!(call(&core, "notebook.mistakes", json!({})).await.as_array().unwrap().len(), 1);
    assert_eq!(call(&core, "settings.get", json!({"key": "profile"})).await["cf_handle"], "test_handle");
    assert_eq!(count(&core, "SELECT COUNT(*) FROM review_items WHERE item_type='mistake'"), 1);
}
