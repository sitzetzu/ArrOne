#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod setup;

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

fn main() {
    // A GUI has no console; it starts without logs rather than not at all.
    let _ = arrone_platform::init_logging("app", arrone_vault::redact);
    let monitor = Monitor::new(|| {
        arrone_servarr::APPS
            .iter()
            .flat_map(|app| arrone_servarr::inspect(app, None))
            .collect()
    });
    // shortcut: one interval while the window is open; slow it down when the tray arrives.
    monitor.start(Duration::from_secs(30));
    tauri::Builder::default()
        .manage(monitor)
        .invoke_handler(tauri::generate_handler![
            health,
            setup::setup_load,
            setup::setup_check,
            setup::setup_save
        ])
        .run(tauri::generate_context!())
        .expect("failed to start ArrOne");
}
