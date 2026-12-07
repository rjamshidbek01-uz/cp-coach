//! Single command entry point used by the Tauri shell (`invoke_core`) and by
//! the development HTTP bridge. Commands are `area.action` with JSON args.

use crate::error::{invalid, CoachError, Result};
use crate::{ai, analytics, contests, dashboard, data, focus, graph, notebook, notify, problems, recommend, sessions, settings, sources, srs, sync, tasks, taxonomy, timetable, Core};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::path::PathBuf;

fn parse<T: DeserializeOwned>(args: &Value) -> Result<T> {
    serde_json::from_value(args.clone()).map_err(|e| CoachError::Invalid(format!("bad arguments: {e}")))
}
fn s(args: &Value, k: &str) -> Option<String> {
    args.get(k).and_then(|v| v.as_str()).map(String::from)
}
fn req_s(args: &Value, k: &str) -> Result<String> {
    s(args, k).ok_or_else(|| CoachError::Invalid(format!("missing '{k}'")))
}
fn i(args: &Value, k: &str) -> Option<i64> {
    args.get(k).and_then(|v| v.as_i64())
}
fn req_i(args: &Value, k: &str) -> Result<i64> {
    i(args, k).ok_or_else(|| CoachError::Invalid(format!("missing '{k}'")))
}
fn b(args: &Value, k: &str) -> Option<bool> {
    args.get(k).and_then(|v| v.as_bool())
}
fn ok() -> Result<Value> {
    Ok(json!({"ok": true}))
}
fn path_arg(args: &Value, k: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(req_s(args, k)?))
}

fn minutes_between(a: &Value, b: &Value) -> Option<i64> {
    let p = |v: &Value| v.as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok());
    Some((p(b)? - p(a)?).num_minutes())
}

/// Coarse, allowlisted analytics only: the contest kind and a duration range.
fn track_contest(core: &Core, p: &Value) {
    let minutes = minutes_between(&p["started_at"], &p["ended_at"]).filter(|m| *m > 0 && p["kind"] != "past").or_else(|| p["duration_min"].as_i64());
    core.telemetry.track_contest_completed(p["kind"].as_str().unwrap_or(""), minutes);
}

pub const SECRET_NAMES: &[&str] = &["clist_username", "clist_api_key"];

pub async fn dispatch(core: &Core, cmd: &str, args: Value) -> Result<Value> {
    let db = &core.db;
    let a = &args;
    match cmd {
        "app.info" => Ok(json!({"version": env!("CARGO_PKG_VERSION"), "schema_version": crate::db::schema_version(&db.conn()),
            "data_dir": core.data_dir.to_string_lossy(), "db_path": db.path().map(|p| p.to_string_lossy().to_string())})),

        "settings.all" => settings::all(db),
        "settings.get" => settings::get(db, &req_s(a, "key")?),
        "settings.save" => settings::save(db, &req_s(a, "key")?, a.get("value").unwrap_or(&json!({}))),

        "dashboard.get" => dashboard::get(db),
        "dashboard.tray" => dashboard::tray(db),
        "dashboard.today" => dashboard::today(db),

        "problems.search" => problems::search(db, &parse(a)?),
        "problems.facets" => problems::facets(db),
        "problems.get" => {
            let id = req_i(a, "id")?;
            let mut p = problems::get(db, id)?;
            p["topic_names"] = json!(p["topics"].as_array().map(|t| t.iter().filter_map(|x| x.as_str().map(taxonomy::topic_name)).collect::<Vec<_>>()).unwrap_or_default());
            p["recorded_assistance"] = json!(problems::recorded_assistance(db, id)?.0);
            Ok(p)
        }
        "problems.attempt" => problems::record_attempt(db, &parse(a)?),
        "problems.update_meta" => problems::update_meta(db, req_i(a, "id")?, a.get("meta").unwrap_or(&json!({}))),
        "problems.reveal_editorial" => problems::reveal_editorial(db, req_i(a, "id")?, b(a, "confirm").unwrap_or(false)),
        "problems.add_manual" => problems::add_manual(db, &parse(a)?),
        "problems.import_csv" => problems::import_csv(db, &req_s(a, "text")?),
        "problems.import_json" => problems::import_json(db, &req_s(a, "text")?),
        "problems.import_urls" => {
            let urls: Vec<String> = match a.get("urls") {
                Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                Some(Value::String(t)) => t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
                _ => return invalid("missing 'urls'"),
            };
            sources::url_import::import_urls(db, &core.http, &urls).await
        }
        "problems.parse_url" => Ok(match sources::url_import::parse_url(&req_s(a, "url")?) {
            Some((p, id, canon)) => json!({"platform": p, "external_id": id, "url": canon}),
            None => json!(null),
        }),
        "recommend" => {
            let mut r: recommend::Request = parse(a)?;
            if r.count == 0 {
                r.count = 5;
            }
            Ok(json!(recommend::recommend(db, &r)?))
        }

        "sources.list" => Ok(json!(sources::capability_matrix())),
        "sources.set_secret" => {
            let name = req_s(a, "name")?;
            if !SECRET_NAMES.contains(&name.as_str()) {
                return invalid("unknown secret");
            }
            match s(a, "value").filter(|v| !v.trim().is_empty()) {
                Some(v) => Ok(json!({"stored_in": crate::secrets::set(&name, &v)?})),
                None => {
                    crate::secrets::delete(&name);
                    ok()
                }
            }
        }
        "sync.status" => sync::status(db),
        "sync.configure" => sync::configure(db, &req_s(a, "source")?, b(a, "enabled"), i(a, "interval_hours")),
        "sync.run" => Ok(json!(sync::sync_source(core, &req_s(a, "source")?).await)),
        "sync.run_all" => {
            let mut out = vec![];
            let ids: Vec<String> = sync::status(db)?.as_array().cloned().unwrap_or_default().into_iter()
                .filter(|s| s["state"]["enabled"].as_bool().unwrap_or(false) && s["info"]["syncable"].as_bool().unwrap_or(false) && s["configured"].as_bool().unwrap_or(false))
                .filter_map(|s| s["info"]["id"].as_str().map(String::from)).collect();
            for id in ids {
                out.push(json!(sync::sync_source(core, &id).await));
            }
            Ok(json!(out))
        }
        "sync.run_due" => {
            let mut out = vec![];
            for id in sync::due_sources(db)? {
                out.push(json!(sync::sync_source(core, &id).await));
            }
            Ok(json!(out))
        }
        "sync.runs" => sync::recent_runs(db, i(a, "limit").unwrap_or(50)),

        "telemetry.status" => core.telemetry.status(),
        "telemetry.set_consent" => {
            let granted = b(a, "granted").ok_or_else(|| CoachError::Invalid("missing 'granted'".into()))?;
            let r = core.telemetry.set_consent(granted, crate::time::now())?;
            if granted {
                let t = core.telemetry.clone();
                tokio::spawn(async move { t.flush(crate::time::now()).await; });
            }
            Ok(r)
        }
        "telemetry.clear_queue" => {
            let n = core.telemetry.clear_queue()?;
            Ok(json!({"deleted": n}))
        }
        // Real foreground interaction reported by the UI. The desktop shell uses
        // its own command that checks the window state before calling this.
        "telemetry.activity" => core.telemetry.record_activity(crate::time::now(), b(a, "foreground").unwrap_or(false)),
        "telemetry.flush" => Ok(serde_json::to_value(core.telemetry.flush(crate::time::now()).await)?),

        "contests.list" => contests::list(db, &parse(a)?),
        "contests.upcoming" => contests::upcoming(db, i(a, "limit").unwrap_or(30)),
        "contests.add_manual" => contests::add_manual(db, &parse(a)?),
        "contests.delete_manual" => contests::delete_manual(db, req_i(a, "id")?).and_then(|_| ok()),
        "contests.start" => {
            let r = contests::start(db, &parse(a)?)?;
            // A "past" contest is recorded after it happened, so it is created
            // already finished and never goes through contests.finish.
            if r["status"] == "finished" {
                track_contest(core, &r);
            }
            Ok(r)
        }
        "contests.event" => contests::add_event(db, &parse(a)?),
        "contests.delete_event" => contests::delete_event(db, req_i(a, "id")?).and_then(|_| ok()),
        "contests.finish" => {
            let id = req_i(a, "id")?;
            let was_running = contests::get(db, id).map(|p| p["status"] == "running").unwrap_or(false);
            let r = contests::finish(db, id, i(a, "rank"), i(a, "rating_change"), s(a, "notes"))?;
            if was_running {
                track_contest(core, &r);
            }
            Ok(r)
        }
        "contests.set_result" => contests::set_problem_result(db, req_i(a, "id")?, &req_s(a, "label")?, a.get("score").and_then(|x| x.as_f64()), b(a, "solved")),
        "contests.get" => contests::get(db, req_i(a, "id")?),
        "contests.participations" => contests::list_participations(db, i(a, "limit").unwrap_or(100)),
        "contests.analyse" => contests::analyse(db, req_i(a, "id")?),

        "timetable.list" => timetable::list(db),
        "timetable.save" => timetable::save(db, &parse(a)?),
        "timetable.delete" => timetable::delete(db, req_i(a, "id")?).and_then(|_| ok()),
        "timetable.availability" => {
            let d = s(a, "date").and_then(|d| crate::time::parse_date(&d)).unwrap_or_else(|| crate::time::local_date(crate::time::now(), settings::tz_offset(db)));
            Ok(json!(timetable::availability(db, d)?))
        }
        "timetable.week" => {
            let d = s(a, "start").and_then(|d| crate::time::parse_date(&d))
                .unwrap_or_else(|| crate::time::week_start(crate::time::local_date(crate::time::now(), settings::tz_offset(db))));
            timetable::week_availability(db, d, i(a, "days").unwrap_or(7))
        }
        "timetable.import_csv" => timetable::import_csv(db, &req_s(a, "text")?, b(a, "replace").unwrap_or(false)),
        "timetable.export_csv" => {
            let text = timetable::export_csv(db)?;
            match s(a, "path") {
                Some(_) => {
                    let p = path_arg(a, "path")?;
                    std::fs::write(&p, &text)?;
                    Ok(json!({"path": p.to_string_lossy(), "text": text}))
                }
                None => Ok(json!({"text": text})),
            }
        }

        "tasks.list" => tasks::list(db, &parse(a)?),
        "tasks.save" => tasks::save(db, &parse(a)?),
        "tasks.get" => tasks::get(db, req_i(a, "id")?),
        "tasks.set_status" => tasks::set_status(db, req_i(a, "id")?, &req_s(a, "status")?, s(a, "new_deadline")),
        "tasks.complete" => tasks::complete(db, &parse(a)?),
        "tasks.delete" => tasks::delete(db, req_i(a, "id")?).and_then(|_| ok()),
        "tasks.overdue" => Ok(json!(tasks::overdue(db)?)),

        "sessions.types" => Ok(json!(sessions::TYPES.iter().map(|(id, n)| json!({"id": id, "name": n})).collect::<Vec<_>>())),
        "sessions.generate" => sessions::generate(db, &parse(a)?),
        "sessions.list" => sessions::list(db, s(a, "from").as_deref(), s(a, "to").as_deref(), s(a, "status").as_deref()),
        "sessions.get" => sessions::get(db, req_i(a, "id")?),
        "sessions.start" => sessions::start(db, req_i(a, "id")?),
        "sessions.complete" => {
            let id = req_i(a, "id")?;
            let before = sessions::get(db, id)?;
            let linked_running = before["participation_id"].as_i64().and_then(|p| contests::get(db, p).ok()).filter(|p| p["status"] == "running");
            let r = sessions::complete(db, id)?;
            if before["status"] != "completed" {
                let minutes = minutes_between(&r["started_at"], &r["ended_at"]);
                core.telemetry.track_training_completed(r["session_type"].as_str().unwrap_or(""), minutes);
                if let Some(p) = linked_running {
                    if let Ok(p) = contests::get(db, p["id"].as_i64().unwrap_or(0)) {
                        track_contest(core, &p);
                    }
                }
            }
            Ok(r)
        }
        "sessions.cancel" => sessions::cancel(db, req_i(a, "id")?),
        "sessions.delete" => sessions::delete(db, req_i(a, "id")?).and_then(|_| ok()),
        "sessions.plan_week" => sessions::plan_week(db, s(a, "start").as_deref(), i(a, "days").unwrap_or(7).clamp(1, 14)),
        "sessions.missed" => sessions::missed_suggestions(db),
        "sessions.apply" => sessions::apply_suggestion(db, req_i(a, "session_id")?, &req_s(a, "action")?, s(a, "target_date").as_deref()),
        "sessions.overload" => {
            let d = s(a, "date").and_then(|d| crate::time::parse_date(&d)).unwrap_or_else(|| crate::time::local_date(crate::time::now(), settings::tz_offset(db)));
            sessions::overload(db, d)
        }

        "focus.start" => focus::start(db, &parse(a)?),
        "focus.heartbeat" => focus::heartbeat(db),
        "focus.break" => focus::take_break(db),
        "focus.resume" => focus::resume(db),
        "focus.stop" => focus::stop(db, s(a, "notes")),
        "focus.status" => focus::status(db),
        "focus.history" => focus::history(db, i(a, "limit").unwrap_or(50)),

        "notebook.categories" => Ok(json!(notebook::MISTAKE_CATEGORIES.iter().map(|(id, n)| json!({"id": id, "name": n})).collect::<Vec<_>>())),
        "notebook.mistakes" => notebook::list_mistakes(db, s(a, "category").as_deref()),
        "notebook.save_mistake" => notebook::save_mistake(db, &parse(a)?),
        "notebook.delete_mistake" => notebook::delete_mistake(db, req_i(a, "id")?).and_then(|_| ok()),
        "notebook.observations" => notebook::list_observations(db, i(a, "problem_id")),
        "notebook.save_observation" => notebook::save_observation(db, &parse(a)?),
        "notebook.approve_observation" => notebook::approve_observation(db, req_i(a, "id")?),
        "notebook.delete_observation" => notebook::delete_observation(db, req_i(a, "id")?).and_then(|_| ok()),

        "srs.due" => srs::due(db, i(a, "limit").unwrap_or(30)),
        "srs.reveal" => srs::reveal(db, req_i(a, "id")?),
        "srs.submit" => srs::submit(db, &parse(a)?),
        "srs.suspend" => srs::set_suspended(db, req_i(a, "id")?, b(a, "suspended").unwrap_or(true)).and_then(|_| ok()),
        "srs.add_topic" => {
            let t = req_s(a, "topic")?;
            let idx = taxonomy::TOPICS.iter().position(|x| x.0 == t).ok_or_else(|| CoachError::Invalid("unknown topic".into()))?;
            Ok(json!({"id": srs::ensure_item(db, "topic", idx as i64, i(a, "confidence").unwrap_or(3))?}))
        }

        "analytics.overview" => analytics::overview(db),
        "analytics.weaknesses" => {
            let (w, notes) = analytics::weaknesses(db, crate::time::now(), b(a, "with_practice").unwrap_or(true))?;
            Ok(json!({"weaknesses": w, "insufficient": notes}))
        }
        "analytics.tqi" => analytics::tqi(db, crate::time::now()),
        "analytics.calibration" => analytics::platform_calibration(db),
        "reports.generate" => analytics::generate_weekly(db, s(a, "week_start").as_deref()),
        "reports.list" => analytics::list_reports(db),
        "reports.get" => Ok(analytics::get_report(db, &req_s(a, "week")?)?.unwrap_or(json!(null))),

        "taxonomy.topics" => Ok(json!({
            "topics": taxonomy::TOPICS.iter().map(|(id, n, g)| json!({"id": id, "name": n, "group": g})).collect::<Vec<_>>(),
            "groups": taxonomy::GROUPS.iter().map(|g| json!({"id": g.0, "name": g.1})).collect::<Vec<_>>(),
        })),
        "graph.get" => graph::get(db),
        "graph.check" => graph::check_topic(db, &req_s(a, "topic")?),
        "graph.self_assess" => graph::set_self_assessment(db, &req_s(a, "topic")?, req_i(a, "confidence")?).and_then(|_| ok()),
        "graph.add_edge" => graph::add_edge(db, &req_s(a, "from")?, &req_s(a, "to")?, &s(a, "relation").unwrap_or_else(|| "prerequisite".into()), "user", s(a, "note").as_deref()).and_then(|_| ok()),
        "graph.set_edge_status" => graph::set_edge_status(db, &req_s(a, "from")?, &req_s(a, "to")?, &req_s(a, "relation")?, &req_s(a, "status")?).and_then(|_| ok()),
        "graph.delete_edge" => graph::delete_edge(db, &req_s(a, "from")?, &req_s(a, "to")?, &req_s(a, "relation")?).and_then(|_| ok()),

        "ai.status" => ai::status(db),
        "ai.set_key" => ai::set_key(&req_s(a, "key")?),
        "ai.clear_key" => ai::clear_key(),
        "ai.models" => ai::list_models(core).await,
        "ai.levels" => Ok(json!(ai::HINT_LEVELS.iter().map(|(l, n, d)| json!({"level": l, "name": n, "description": d})).collect::<Vec<_>>())),
        "ai.hint" => ai::next_hint(core, req_i(a, "problem_id")?, s(a, "statement"), s(a, "attempt")).await,
        "ai.hint_followup" => ai::hint_followup(core, req_i(a, "problem_id")?, &req_s(a, "question")?).await,
        "ai.enable_solution" => ai::enable_solution_review(db, req_i(a, "problem_id")?, b(a, "confirm").unwrap_or(false)),
        "ai.solution" => ai::solution(core, req_i(a, "problem_id")?, s(a, "message")).await,
        "ai.tutor" => ai::tutor(core, i(a, "thread_id"), s(a, "topic"), &req_s(a, "message")?).await,
        "ai.review" => ai::review(core, req_i(a, "problem_id")?, &req_s(a, "code")?, s(a, "notes")).await,
        "ai.coach" => ai::coach(core, i(a, "problem_id"), &req_s(a, "description")?).await,
        "ai.structure_notes" => ai::structure_notes(core, i(a, "problem_id"), &req_s(a, "notes")?).await,
        "ai.suggest_edges" => ai::suggest_edges(core, &req_s(a, "topic")?).await,
        "ai.threads" => ai::threads(db, s(a, "kind").as_deref(), i(a, "problem_id")),
        "ai.thread" => ai::thread(db, req_i(a, "id")?),
        "ai.delete_thread" => ai::delete_thread(db, req_i(a, "id")?).and_then(|_| ok()),

        "notify.history" => notify::history(db, i(a, "limit").unwrap_or(100)),
        "notify.test" => Ok(json!({"delivered": core.notifier.notify("CP Coach", "Notifications are working.")})),

        "data.export_json" => data::export_json(db, &path_arg(a, "path")?),
        "data.export_csv" => data::export_csv(db, &path_arg(a, "dir")?),
        "data.backup" => {
            let p = match s(a, "path") {
                Some(p) => PathBuf::from(p),
                None => data::backups_dir(&core.data_dir).join(format!("manual-{}.db", crate::time::now().format("%Y%m%d-%H%M%S"))),
            };
            data::backup(db, &p)
        }
        "data.backups" => data::list_backups(&core.data_dir),
        "data.restore" => data::restore(db, &core.data_dir, &path_arg(a, "path")?),
        "data.import_json" => data::import_json_export(db, &core.data_dir, &path_arg(a, "path")?),
        "data.import_attempts_csv" => data::import_attempts_csv(db, &req_s(a, "text")?),

        _ => Err(CoachError::NotFound(format!("unknown command '{cmd}'"))),
    }
}

/// Commands that only read data; the dev bridge exposes these without a token.
pub fn is_read_only(cmd: &str) -> bool {
    let ro = [".get", ".list", ".status", ".all", ".search", ".facets", ".upcoming", ".types", ".history", ".due", ".overview", ".categories", ".topics", ".info", ".tray", ".today", ".week", ".availability", ".levels"];
    ro.iter().any(|s| cmd.ends_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn dispatch_roundtrip_and_errors() {
        let core = Core::in_memory().unwrap();
        let v = dispatch(&core, "settings.get", json!({"key": "profile"})).await.unwrap();
        assert_eq!(v["current_cf_rating"], 1446);
        let e = dispatch(&core, "nope.nope", json!({})).await.unwrap_err();
        assert_eq!(e.kind(), "not_found");
        let e = dispatch(&core, "tasks.save", json!({"title": 5})).await.unwrap_err();
        assert_eq!(e.kind(), "invalid");
        let t = dispatch(&core, "tasks.save", json!({"title": "Read about CHT", "kind": "read_concept"})).await.unwrap();
        assert_eq!(t["status"], "not_started");
        let d = dispatch(&core, "dashboard.get", json!({})).await.unwrap();
        assert!(d["today"].is_object());
        let s = dispatch(&core, "sources.list", json!({})).await.unwrap();
        assert!(s.as_array().unwrap().len() >= 12);
        // AI without key → needs_config, never a fabricated answer
        std::env::remove_var("GROQ_API_KEY");
        let r = dispatch(&core, "ai.tutor", json!({"message": "explain CHT"})).await;
        if crate::secrets::groq_key().is_none() && ai::TEST_KEY.lock().unwrap().is_none() {
            assert_eq!(r.unwrap_err().kind(), "needs_config");
        }
    }
}
