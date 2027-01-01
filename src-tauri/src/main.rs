#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod setup;

use arrone_core::Check;

/// Takes no arguments: the webview cannot choose which file is read.
#[tauri::command]
async fn sonarr_health() -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(|| arrone_sonarr::doctor(&arrone_sonarr::default_config()))
        .await
        .map_err(|e| e.to_string())
}

fn main() {
    // A GUI has no console; it starts without logs rather than not at all.
    let _ = arrone_platform::init_logging("app", arrone_vault::redact);
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            sonarr_health,
            setup::setup_load,
            setup::setup_check,
            setup::setup_save
        ])
        .run(tauri::generate_context!())
        .expect("failed to start ArrOne");
}
