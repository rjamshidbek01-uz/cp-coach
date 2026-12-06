//! Desktop shell: windows, system tray, native notifications, autostart and
//! the low-frequency background loop. All application logic lives in
//! `coach-core` and is reached through the single `invoke_core` command.

use coach_core::error::ErrorPayload;
use coach_core::{api, Core, Notifier};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, WindowEvent};
use tauri_plugin_notification::NotificationExt;

struct TauriNotifier(AppHandle);

impl Notifier for TauriNotifier {
    fn notify(&self, title: &str, body: &str) -> bool {
        match self.0.notification().builder().title(title).body(body).show() {
            Ok(()) => true,
            Err(e) => {
                log::warn!("notification failed: {e}");
                false
            }
        }
    }
}

#[tauri::command]
async fn invoke_core(app: AppHandle, core: tauri::State<'_, Core>, cmd: String, args: Option<Value>) -> Result<Value, ErrorPayload> {
    let core = core.inner().clone();
    let args = args.unwrap_or(Value::Null);
    let mut args = if args.is_null() { serde_json::json!({}) } else { args };
    if cmd == "telemetry.activity" {
        // The UI only reports that an interaction happened. Whether the app is
        // really in the foreground is decided here from the window state, so a
        // hidden, minimised, unfocused or tray-only app never counts as active.
        args = serde_json::json!({"foreground": main_in_foreground(&app)});
    }
    // Run on a worker thread: database work is synchronous.
    let res = tauri::async_runtime::spawn(async move { api::dispatch(&core, &cmd, args).await }).await;
    match res {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => {
            if !matches!(e.kind(), "invalid" | "not_found" | "needs_config") {
                log::warn!("command failed: {e}");
            }
            Err(ErrorPayload::from(&e))
        }
        Err(e) => Err(ErrorPayload { kind: "other".into(), message: format!("internal error: {e}") }),
    }
}

/// Used by the tray's compact view to jump to a page of the main window.
#[tauri::command]
fn open_main(app: AppHandle, route: String) {
    let route: String = route.chars().filter(|c| c.is_ascii_alphanumeric() || "/?=&_-".contains(*c)).collect();
    navigate_main(&app, &route);
}

fn main_in_foreground(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .map(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
        .unwrap_or(false)
}

/// Delivers queued analytics events (only exist after opt-in) on their own
/// task, so a slow or unreachable PostHog never delays sync, reminders or the UI.
fn spawn_analytics(core: Core) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            let r = core.telemetry.flush(coach_core::time::now()).await;
            if r.attempted > 0 {
                log::info!("analytics: {} delivered, {} retrying, {} dropped", r.delivered, r.retrying, r.dropped);
            }
            tokio::time::sleep(Duration::from_secs(120)).await;
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(c) = app.get_webview_window("compact") {
        let _ = c.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn navigate_main(app: &AppHandle, route: &str) {
    show_main(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval(&format!("window.location.hash = '#/{route}'"));
    }
}

fn toggle_compact(app: &AppHandle, anchor: Option<PhysicalPosition<f64>>) {
    let Some(w) = app.get_webview_window("compact") else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    // Place the compact view next to the tray (bottom-right on a standard Windows taskbar).
    if let Ok(Some(m)) = w.current_monitor().or_else(|_| w.primary_monitor()) {
        let area = m.work_area();
        let size = w.outer_size().unwrap_or(tauri::PhysicalSize::new(380, 560));
        let right = area.position.x + area.size.width as i32;
        let bottom = area.position.y + area.size.height as i32;
        let mut x = right - size.width as i32 - 12;
        let mut y = bottom - size.height as i32 - 12;
        if let Some(p) = anchor {
            // Taskbar at the top or left: open below / beside the icon instead.
            if (p.y as i32) < area.position.y + 50 {
                y = area.position.y + 12;
            }
            if (p.x as i32) < area.position.x + 50 {
                x = area.position.x + 12;
            }
        }
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    let _ = w.eval("window.dispatchEvent(new Event('coach:refresh'))");
    let _ = w.show();
    let _ = w.set_focus();
}

fn setting_bool(core: &Core, key: &str, field: &str, default: bool) -> bool {
    coach_core::settings::get(&core.db, key).ok().and_then(|v| v[field].as_bool()).unwrap_or(default)
}

fn update_tray(app: &AppHandle, core: &Core) {
    if let (Some(tray), Ok(t)) = (app.tray_by_id("main"), coach_core::dashboard::tray(&core.db)) {
        let _ = tray.set_tooltip(t["tooltip"].as_str());
    }
}

/// Background work. Wakes once a minute; everything it does is cheap unless due.
fn spawn_background(app: AppHandle, core: Core) {
    tauri::async_runtime::spawn(async move {
        let mut tick: u64 = 0;
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            let c = core.clone();
            let work = tauri::async_runtime::spawn_blocking(move || {
                let _ = coach_core::focus::heartbeat(&c.db);
                if let Err(e) = coach_core::notify::tick(&c.db, c.notifier.as_ref(), coach_core::time::now()) {
                    log::warn!("notification tick failed: {e}");
                }
                c
            })
            .await;
            let c = work.unwrap_or_else(|_| core.clone());
            if tick % 60 == 0 {
                match coach_core::data::auto_backup(&c.db, &c.data_dir, 10) {
                    Ok(Some(_)) => log::info!("daily backup written"),
                    Ok(None) => {}
                    Err(e) => log::warn!("daily backup failed: {e}"),
                }
            }
            if tick % 10 == 0 && setting_bool(&c, "app", "background_sync", true) {
                if let Ok(due) = coach_core::sync::due_sources(&c.db) {
                    for id in due {
                        let r = coach_core::sync::sync_source(&c, &id).await;
                        log::info!("background sync {id}: {} (+{} problems, +{} contests)", r.status, r.new_problems, r.new_contests);
                    }
                }
            }
            update_tray(&app, &c);
            tick = tick.wrapping_add(1);
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .level_for("reqwest", log::LevelFilter::Warn)
                .level_for("hyper_util", log::LevelFilter::Warn)
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![invoke_core, open_main])
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            let version = app.package_info().version.to_string();
            let core = Core::open_with(&data_dir, Arc::new(TauriNotifier(handle.clone())), coach_core::telemetry::Config::from_env(&version))?;
            // Local bookkeeping only (first-seen time, version); queues
            // `app_updated` only if the user has opted in to analytics.
            if let Err(e) = core.telemetry.on_startup(coach_core::time::now()) {
                log::warn!("analytics state unavailable: {e}");
            }
            log::info!("CP Coach {} started; data in {}", env!("CARGO_PKG_VERSION"), data_dir.display());
            app.manage(core.clone());

            let open = MenuItem::with_id(app, "open", "Open CP Coach", true, None::<&str>)?;
            let today = MenuItem::with_id(app, "today", "Today's plan", true, None::<&str>)?;
            let focus = MenuItem::with_id(app, "focus", "Focus mode", true, None::<&str>)?;
            let sync = MenuItem::with_id(app, "sync", "Sync due sources now", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit CP Coach", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&open, &today, &focus, &sep, &sync, &sep2, &quit])?;
            let core_for_menu = core.clone();
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().ok_or("missing icon")?)
                .tooltip("CP Coach")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "today" => navigate_main(app, "plan"),
                    "focus" => navigate_main(app, "focus"),
                    "sync" => {
                        let c = core_for_menu.clone();
                        tauri::async_runtime::spawn(async move {
                            for id in coach_core::sync::due_sources(&c.db).unwrap_or_default() {
                                coach_core::sync::sync_source(&c, &id).await;
                            }
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, position, .. } => {
                        toggle_compact(tray.app_handle(), Some(position));
                    }
                    TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => show_main(tray.app_handle()),
                    _ => {}
                })
                .build(app)?;

            let minimized_arg = std::env::args().any(|a| a == "--minimized");
            if !minimized_arg && !setting_bool(&core, "app", "start_minimized", false) {
                show_main(&handle);
            }
            update_tray(&handle, &core);
            spawn_analytics(core.clone());
            spawn_background(handle, core);
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                let core = window.app_handle().state::<Core>();
                if setting_bool(&core, "app", "minimize_to_tray", true) {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    window.app_handle().exit(0);
                }
            }
            ("compact", WindowEvent::Focused(false)) => {
                let _ = window.hide();
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building CP Coach")
        .run(|_app, event| {
            // Keep running in the tray when all windows are hidden.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
