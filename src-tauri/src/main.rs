#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod setup;

use arrone_broker_proto::{AppId, Op};
use arrone_core::{Check, Level, QBittorrent, Secret, SecretStore};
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
fn fetch(op: Op, app: AppId) -> Result<(), String> {
    let reply = arrone_platform::ask_broker(&arrone_broker_proto::request(op, app))?;
    let fields = arrone_broker_proto::parse_response(&reply)?;
    let json = serde_json::to_string(&fields).map_err(|e| e.to_string())?;
    setup::vault()?.set(&cached_name(app.id()), &arrone_core::Secret::new(json))
}

#[cfg(not(windows))]
fn fetch(_: Op, _: AppId) -> Result<(), String> {
    Err("needs Windows".into())
}

/// Uses the saved config when the file cannot be read.
fn config(app: &arrone_servarr::App) -> Result<arrone_servarr::Config, String> {
    arrone_servarr::load(app).or_else(|e| cached(app.id).ok_or(e))
}

fn qbittorrent() -> Option<QBittorrent> {
    let saved = setup::vault().ok()?.secret("qbittorrent").ok()??;
    arrone_qbittorrent::from_saved(&saved).ok()
}

/// Tries the key first and saves it only if qBittorrent accepts it.
/// An empty key means "keep the saved one".
#[tauri::command]
async fn qbittorrent_save(key: String, port: u16) -> Result<Check, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let api_key = match key.trim() {
            "" => qbittorrent().ok_or("enter the API key")?.api_key,
            key => Secret::new(key),
        };
        let q = QBittorrent { port, api_key };
        let check = arrone_qbittorrent::check(&q);
        if check.level == Level::Ok {
            setup::vault()?.set("qbittorrent", &arrone_qbittorrent::to_saved(&q))?;
        }
        Ok(check)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn backup(passphrase: String) -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = arrone_platform::data_dir()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let apps = arrone_servarr::APPS
            .iter()
            .filter(|a| arrone_servarr::default_config(a).exists())
            .map(|a| {
                let zip = config(a).and_then(|c| arrone_servarr::backup(a, &c));
                (a.id, zip)
            });
        arrone_backup::create(
            &data.join("backups").join(now.as_secs().to_string()),
            &Secret::new(passphrase),
            &setup::vault()?,
            &data.join("setup.json"),
            apps,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The decrypted app zips go into `restored` inside the backup folder.
#[tauri::command]
async fn restore(folder: std::path::PathBuf, passphrase: String) -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        arrone_backup::restore(
            &folder,
            &folder.join("restored"),
            &Secret::new(passphrase),
            &setup::vault()?,
            &arrone_platform::data_dir()?.join("setup.json"),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Without `apply` this is a preview and nothing is written.
#[tauri::command]
async fn wire(apply: bool) -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let setup = arrone_provision::saved(&arrone_platform::data_dir()?.join("setup.json"))?;
        Ok(arrone_servarr::wire(
            apply,
            qbittorrent().as_ref(),
            |app| setup.as_ref()?.root_for(app.id),
            |app| arrone_servarr::default_config(app).exists(),
            config,
            |action, state| {
                let db = arrone_platform::data_dir()?.join("arrone.db");
                arrone_store::Store::open(&db)?.journal(action, state)
            },
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Installs an app that is not there yet, then gives it the login from Setup and
/// makes it loopback only. Two UAC prompts: install, then restart.
#[tauri::command]
async fn install(app: AppId, monitor: tauri::State<'_, Arc<Monitor>>) -> Result<(), String> {
    let monitor = Arc::clone(&monitor);
    tauri::async_runtime::spawn_blocking(move || {
        let data = arrone_platform::data_dir()?;
        // Everything the second half needs, before anything is installed.
        let setup = arrone_provision::saved(&data.join("setup.json"))?.ok_or("save Setup first")?;
        let password = setup::vault()?
            .secret(arrone_provision::PASSWORD)?
            .ok_or("save Setup first")?;
        let target = arrone_servarr::app(app.id()).ok_or("unknown app")?;
        let journal = arrone_store::Store::open(&data.join("arrone.db"))?;
        let action = format!("install {}", app.id());
        journal.journal(&action, "running")?;
        let was_there = arrone_servarr::default_config(target).exists();
        let installed = fetch(Op::Install, app);
        let state = if installed.is_ok() {
            "committed"
        } else {
            "failed"
        };
        journal.journal(&action, state)?;
        installed.map_err(|e| {
            // A half finished install listens with no login.
            if !was_there && arrone_servarr::default_config(target).exists() {
                let name = target.name;
                format!("installed, but not secured: {e}. Set a login in {name} now.")
            } else {
                e
            }
        })?;
        config(target)
            .and_then(|c| arrone_servarr::secure(target, &c, &setup.username, &password))
            .and_then(|()| fetch(Op::Restart, app))
            .map_err(|e| {
                format!(
                    "installed, but not secured: {e}. Set a login in {} now.",
                    target.name
                )
            })?;
        monitor.refresh();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows a UAC prompt, so only a click may call this; the monitor never does.
#[tauri::command]
async fn read_elevated(app: AppId, monitor: tauri::State<'_, Arc<Monitor>>) -> Result<(), String> {
    ask(Op::Read, app, Arc::clone(&monitor)).await
}

/// Also behind a UAC prompt, which is the confirmation.
#[tauri::command]
async fn restart(app: AppId, monitor: tauri::State<'_, Arc<Monitor>>) -> Result<(), String> {
    ask(Op::Restart, app, Arc::clone(&monitor)).await
}

async fn ask(op: Op, app: AppId, monitor: Arc<Monitor>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        fetch(op, app)?;
        monitor.refresh();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn main() {
    // A GUI has no console; it starts without logs rather than not at all.
    let _ = arrone_platform::init_logging("app", arrone_vault::redact);
    let monitor = Monitor::new(|| {
        arrone_servarr::APPS
            .iter()
            .flat_map(checks)
            .chain(qbittorrent().map(|q| arrone_qbittorrent::check(&q)))
            .collect()
    });
    // shortcut: one interval while the window is open; slow it down when the tray arrives.
    monitor.start(Duration::from_secs(30));
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(monitor)
        .invoke_handler(tauri::generate_handler![
            health,
            read_elevated,
            restart,
            install,
            wire,
            qbittorrent_save,
            backup,
            restore,
            setup::setup_load,
            setup::setup_check,
            setup::pick_folder,
            setup::setup_save
        ])
        .run(tauri::generate_context!())
        .expect("failed to start ArrOne");
}
