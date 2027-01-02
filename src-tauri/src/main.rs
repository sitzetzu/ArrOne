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
fn fetch(op: Op, app: AppId) -> Result<arrone_broker_proto::Fields, String> {
    let reply = arrone_platform::ask_broker(&arrone_broker_proto::request(op, app))?;
    let fields = arrone_broker_proto::parse_response(&reply)?;
    let json = serde_json::to_string(&fields).map_err(|e| e.to_string())?;
    // Only the Servarr apps have a config to keep.
    if arrone_servarr::app(app.id()).is_some() {
        setup::vault()?.set(&cached_name(app.id()), &arrone_core::Secret::new(json))?;
    }
    Ok(fields)
}

#[cfg(not(windows))]
fn fetch(_: Op, _: AppId) -> Result<arrone_broker_proto::Fields, String> {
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

/// Installs qBittorrent, gives it the login from Setup on loopback only, starts
/// it with Windows and saves its API key. One UAC prompt.
fn install_qbittorrent(username: &str, password: &Secret, downloads: &str) -> Result<(), String> {
    let roaming = std::env::var_os("APPDATA").ok_or("no APPDATA folder")?;
    let ini = std::path::PathBuf::from(roaming).join("qBittorrent/qBittorrent.ini");
    if ini.exists() {
        return Err("qBittorrent already has settings here. Save its API key on Links.".into());
    }
    let port = arrone_qbittorrent::DEFAULT_PORT;
    let local = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listening =
        || std::net::TcpStream::connect_timeout(&local, Duration::from_millis(300)).is_ok();
    // Never send the password to whatever else answers there.
    if listening() {
        return Err(format!("another program uses port {port}"));
    }
    fetch(Op::Install, AppId::Qbittorrent)?;
    let exe = start_with_windows()?;
    arrone_qbittorrent::seed(&ini, username, password, downloads)?;
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("cannot start qBittorrent: {e}"))?;
    for _ in 0..60 {
        if listening() {
            let api_key = arrone_qbittorrent::rotate_key(port, username, password)?;
            let q = QBittorrent { port, api_key };
            return setup::vault()?.set("qbittorrent", &arrone_qbittorrent::to_saved(&q));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err("qBittorrent did not open its Web UI".into())
}

/// It is not a service, so it starts when this user signs in.
#[cfg(windows)]
fn start_with_windows() -> Result<std::path::PathBuf, String> {
    let exe = arrone_platform::program_files()?.join(r"qBittorrent\qbittorrent.exe");
    let system = std::env::var_os("SystemRoot").ok_or("no Windows folder")?;
    let reg = std::path::PathBuf::from(system).join(r"System32\reg.exe");
    let status = std::process::Command::new(reg)
        .args(["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"])
        .args(["/v", "qBittorrent", "/f", "/d"])
        .arg(format!("\"{}\"", exe.display()))
        .status()
        .map_err(|e| format!("cannot run reg.exe: {e}"))?;
    status
        .success()
        .then_some(exe)
        .ok_or_else(|| "cannot set qBittorrent to start with Windows".into())
}

#[cfg(not(windows))]
fn start_with_windows() -> Result<std::path::PathBuf, String> {
    Err("needs Windows".into())
}

/// Installs Jellyfin, gives it the login from Setup, saves an API key and makes
/// it loopback only. One UAC prompt.
fn install_jellyfin(username: &str, password: &Secret) -> Result<(), String> {
    let port = arrone_jellyfin::DEFAULT_PORT;
    let local = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    // Never send the password to whatever else answers there.
    if std::net::TcpStream::connect_timeout(&local, Duration::from_millis(300)).is_ok() {
        return Err(format!("another program uses port {port}"));
    }
    fetch(Op::Install, AppId::Jellyfin)?;
    arrone_jellyfin::set_up(port, username, password, |key| {
        setup::vault()?.set("jellyfin", key)
    })
    .map_err(|e| {
        // Until its setup is done, anyone who reaches it can claim it.
        format!("installed, but not secured: {e}. Finish setup at http://127.0.0.1:{port} now.")
    })
}

/// Installs Bazarr, saves its API key, gives it the login from Setup and makes
/// it loopback only. One UAC prompt.
fn install_bazarr(username: &str, password: &Secret) -> Result<(), String> {
    let port = arrone_bazarr::DEFAULT_PORT;
    let local = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    // Never send the password to whatever else answers there.
    if std::net::TcpStream::connect_timeout(&local, Duration::from_millis(300)).is_ok() {
        return Err(format!("another program uses port {port}"));
    }
    let open = |e| {
        // It starts on all addresses with no login.
        format!("installed, but not secured: {e}. Set a login at http://127.0.0.1:{port} now.")
    };
    let key = match fetch(Op::Install, AppId::Bazarr) {
        Ok(fields) => Secret::new(fields.api_key),
        Err(e) if std::net::TcpStream::connect(local).is_ok() => return Err(open(e)),
        Err(e) => return Err(e),
    };
    setup::vault()?.set("bazarr", &key).map_err(open)?;
    arrone_bazarr::set_up(port, &key, username, password).map_err(open)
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
        let journal = arrone_store::Store::open(&data.join("arrone.db"))?;
        let action = format!("install {}", app.id());
        journal.journal(&action, "running")?;
        if arrone_servarr::app(app.id()).is_none() {
            let done = match app {
                AppId::Bazarr => install_bazarr(&setup.username, &password),
                AppId::Jellyfin => install_jellyfin(&setup.username, &password),
                _ => install_qbittorrent(&setup.username, &password, &setup.downloads),
            };
            let state = if done.is_ok() { "committed" } else { "failed" };
            journal.journal(&action, state)?;
            monitor.refresh();
            return done;
        }
        let target = arrone_servarr::app(app.id()).ok_or("unknown app")?;
        let was_there = arrone_servarr::default_config(target).exists();
        let installed = fetch(Op::Install, app).map(drop);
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
            .and_then(|()| fetch(Op::Restart, app).map(drop))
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
