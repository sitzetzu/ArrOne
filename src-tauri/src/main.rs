#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod setup;

use arrone_broker_proto::AppId;
use arrone_core::{Check, SecretStore};
use arrone_monitor::{Monitor, Snapshot};
use std::{sync::Arc, time::Duration};

/// The webview can ask for a fresh poll but cannot choose which file is read.
#[tauri::command]
async fn health(
    refresh: bool,
    monitor: tauri::State<'_, Arc<Monitor>>,
) -> Result<Snapshot, String> {
    let monitor = Arc::clone(&monitor);
    if refresh {
        let polled = Arc::clone(&monitor);
        tauri::async_runtime::spawn_blocking(move || polled.refresh())
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(monitor.snapshot())
}

/// The vault name of a config that was read with administrator rights.
fn cached_name(app: &str) -> String {
    format!("config.{app}")
}

fn cached(app: &str) -> Option<arrone_servarr::Config> {
    let secret = setup::vault().ok()?.secret(&cached_name(app)).ok()??;
    let fields: arrone_broker_proto::Fields = serde_json::from_str(secret.expose()).ok()?;
    Some(fields.into())
}

/// Uses the saved config only when the file itself cannot be read.
fn checks(app: &arrone_servarr::App) -> Vec<Check> {
    let found = arrone_servarr::inspect(app, None);
    let unreadable = found.iter().any(|c| {
        c.code
            .is_some_and(|code| code.ends_with("_CONFIG_UNREADABLE"))
    });
    match unreadable.then(|| cached(app.id)).flatten() {
        Some(config) => arrone_servarr::check(app, &config),
        None => found,
    }
}

#[cfg(windows)]
fn fetch(app: AppId) -> Result<(), String> {
    let reply = arrone_platform::ask_broker(&arrone_broker_proto::request(app))?;
    let fields = arrone_broker_proto::parse_response(&reply)?;
    let json = serde_json::to_string(&fields).map_err(|e| e.to_string())?;
    setup::vault()?.set(&cached_name(app.id()), &arrone_core::Secret::new(json))
}

#[cfg(not(windows))]
fn fetch(_: AppId) -> Result<(), String> {
    Err("needs Windows".into())
}

/// Shows a UAC prompt, so only a click may call this; the monitor never does.
#[tauri::command]
async fn read_elevated(app: AppId, monitor: tauri::State<'_, Arc<Monitor>>) -> Result<(), String> {
    let monitor = Arc::clone(&monitor);
    tauri::async_runtime::spawn_blocking(move || {
        fetch(app)?;
        monitor.refresh();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn main() {
    // A GUI has no console; it starts without logs rather than not at all.
    let _ = arrone_platform::init_logging("app", arrone_vault::redact);
    let monitor = Monitor::new(|| arrone_servarr::APPS.iter().flat_map(checks).collect());
    // shortcut: one interval while the window is open; slow it down when the tray arrives.
    monitor.start(Duration::from_secs(30));
    tauri::Builder::default()
        .manage(monitor)
        .invoke_handler(tauri::generate_handler![
            health,
            read_elevated,
            setup::setup_load,
            setup::setup_check,
            setup::setup_save
        ])
        .run(tauri::generate_context!())
        .expect("failed to start ArrOne");
}
