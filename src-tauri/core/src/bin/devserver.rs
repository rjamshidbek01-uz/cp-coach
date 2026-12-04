//! Development / UI-test bridge: serves the built frontend and exposes the
//! same command API as the desktop shell over HTTP on 127.0.0.1 only.
//! Not shipped in the installer.
//!
//! Usage: coach-devserver [--port 1421] [--data DIR] [--static DIR]

use coach_core::{api, Core, Notifier};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

struct LogNotifier;
impl Notifier for LogNotifier {
    fn notify(&self, title: &str, body: &str) -> bool {
        eprintln!("[notification] {title}: {body}");
        true
    }
}

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn mime(p: &str) -> &'static str {
    match p.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "json" => "application/json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn main() {
    let port = arg("--port").unwrap_or_else(|| "1421".into());
    let data = arg("--data").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("cp-coach-dev"));
    let static_dir = arg("--static").map(PathBuf::from);
    let core = Core::open(&data, Arc::new(LogNotifier)).expect("open data dir");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = tiny_http::Server::http(format!("127.0.0.1:{port}")).expect("bind");
    eprintln!("coach-devserver on http://127.0.0.1:{port} (data: {})", data.display());
    let json_h: tiny_http::Header = "Content-Type: application/json".parse().unwrap();
    for mut req in server.incoming_requests() {
        let url = req.url().to_string();
        if let Some(cmd) = url.strip_prefix("/api/") {
            let cmd = cmd.split('?').next().unwrap_or("").to_string();
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let args: Value = if body.trim().is_empty() { json!({}) } else { serde_json::from_str(&body).unwrap_or(json!({})) };
            let res = rt.block_on(api::dispatch(&core, &cmd, args));
            let (code, out) = match res {
                Ok(v) => (200, json!({"ok": true, "data": v})),
                Err(e) => (200, json!({"ok": false, "error": {"kind": e.kind(), "message": e.to_string()}})),
            };
            let _ = req.respond(tiny_http::Response::from_string(out.to_string()).with_status_code(code).with_header(json_h.clone()));
            continue;
        }
        let Some(dir) = static_dir.as_ref() else {
            let _ = req.respond(tiny_http::Response::from_string("not found").with_status_code(404));
            continue;
        };
        let rel = url.split('?').next().unwrap_or("/").trim_start_matches('/');
        let mut p = dir.join(if rel.is_empty() { "index.html" } else { rel });
        if rel.contains("..") || !p.is_file() {
            p = dir.join("index.html");
        }
        match std::fs::read(&p) {
            Ok(bytes) => {
                let h: tiny_http::Header = format!("Content-Type: {}", mime(&p.to_string_lossy())).parse().unwrap();
                let _ = req.respond(tiny_http::Response::from_data(bytes).with_header(h));
            }
            Err(_) => {
                let _ = req.respond(tiny_http::Response::from_string("not found").with_status_code(404));
            }
        }
    }
}

use std::io::Read;
