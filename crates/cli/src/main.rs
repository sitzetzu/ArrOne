#[cfg(windows)]
use arrone_core::SecretStore;
use arrone_core::{Check, Level, QBittorrent, Secret};
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str =
    "usage: arrone-cli restart sonarr|radarr|prowlarr\n       arrone-cli backup <folder> | restore <folder> <out>   (passphrase in ARRONE_PASSPHRASE)\n       arrone-cli wire [--apply] [--elevate] [--json]\n       arrone-cli doctor [--json] [--elevate] [--app sonarr|radarr|prowlarr [--config <config.xml>]]";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let wiring = match args.next().as_deref().and_then(|a| a.to_str()) {
        Some("restart") => return restart(args),
        Some("backup") => return backup(args, false),
        Some("restore") => return backup(args, true),
        Some("doctor") => false,
        Some("wire") => true,
        _ => return usage(),
    };
    let mut apply = false;
    let mut json = false;
    let mut only = None;
    let mut config = None;
    let mut elevate = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--apply") => apply = true,
            Some("--elevate") => elevate = true,
            Some("--app") => {
                only = args
                    .next()
                    .and_then(|a| a.to_str().and_then(arrone_servarr::app));
                if only.is_none() {
                    return usage();
                }
            }
            Some("--config") => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    // A config file belongs to one app.
    if config.is_some() && (only.is_none() || elevate) {
        return usage();
    }
    if (apply && !wiring) || (wiring && (only.is_some() || config.is_some())) {
        return usage();
    }

    // Doctor must still run when the log folder cannot be written.
    if let Err(e) = arrone_platform::init_logging("cli", arrone_vault::redact) {
        eprintln!("logging is off: {e}");
    }
    let checks: Vec<_> = if wiring {
        wire(apply, elevate)
    } else {
        // Only when qBittorrent was set up, and not for a single app.
        let extra = qbittorrent().filter(|_| only.is_none());
        arrone_servarr::APPS
            .iter()
            .filter(|a| only.is_none_or(|o| o.id == a.id))
            .flat_map(|a| {
                if elevate {
                    elevated(a)
                } else {
                    arrone_servarr::doctor(a, config.as_deref())
                }
            })
            .chain(extra.map(|q| arrone_qbittorrent::check(&q)))
            .collect()
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&checks).expect("checks serialize")
        );
    } else {
        for c in &checks {
            println!(
                "{:<5} {:<16} {} {}",
                format!("{:?}", c.level).to_uppercase(),
                c.id,
                c.code.unwrap_or(""),
                c.detail
            );
            if let Some(next) = c.next {
                println!("      next: {next}");
            }
        }
    }
    if checks.iter().any(|c| c.level == Level::Fail) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Links Prowlarr to each app that is installed.
fn wire(apply: bool, elevate: bool) -> Vec<Check> {
    let setup = arrone_platform::data_dir()
        .and_then(|dir| arrone_provision::saved(&dir.join("setup.json")))
        .unwrap_or_else(|e| {
            eprintln!("root folders skipped: {e}");
            None
        });
    arrone_servarr::wire(
        apply,
        qbittorrent().as_ref(),
        |app| setup.as_ref()?.root_for(app.id),
        |app| arrone_servarr::default_config(app).exists(),
        |app| {
            if elevate {
                read_config(app.id)
            } else {
                arrone_servarr::load(app)
            }
        },
        |action, state| {
            let db = arrone_platform::data_dir()?.join("arrone.db");
            arrone_store::Store::open(&db)?.journal(action, state)
        },
    )
}

/// From `ARRONE_QBITTORRENT_KEY` (and `_PORT`), else what the app saved.
fn qbittorrent() -> Option<QBittorrent> {
    if let Ok(key) = std::env::var("ARRONE_QBITTORRENT_KEY") {
        let port = std::env::var("ARRONE_QBITTORRENT_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(arrone_qbittorrent::DEFAULT_PORT);
        return Some(QBittorrent {
            port,
            api_key: Secret::new(key),
        });
    }
    saved_qbittorrent()
}

#[cfg(windows)]
fn saved_qbittorrent() -> Option<QBittorrent> {
    let db = arrone_platform::data_dir().ok()?.join("arrone.db");
    // Reading must not create the database.
    let store = db
        .is_file()
        .then(|| arrone_store::Store::open(&db).ok())??;
    let vault = arrone_vault::Vault::new(store, arrone_platform::Dpapi);
    arrone_qbittorrent::from_saved(&vault.secret("qbittorrent").ok()??).ok()
}

#[cfg(not(windows))]
fn saved_qbittorrent() -> Option<QBittorrent> {
    None
}

/// Reads the config through the broker; Windows asks for administrator rights.
fn elevated(app: &arrone_servarr::App) -> Vec<Check> {
    match read_config(app.id) {
        Ok(config) => arrone_servarr::check(app, &config),
        Err(e) => vec![arrone_servarr::unreadable(app, e)],
    }
}

#[cfg(windows)]
fn read_config(id: &str) -> Result<arrone_servarr::Config, String> {
    let app = arrone_broker_proto::AppId::parse(id).ok_or("unknown app")?;
    let reply = arrone_platform::ask_broker(&arrone_broker_proto::request(
        arrone_broker_proto::Op::Read,
        app,
    ))?;
    Ok(arrone_broker_proto::parse_response(&reply)?.into())
}

#[cfg(not(windows))]
fn read_config(_: &str) -> Result<arrone_servarr::Config, String> {
    Err("needs Windows".into())
}

fn backup(mut args: impl Iterator<Item = std::ffi::OsString>, restoring: bool) -> ExitCode {
    let dir = args.next().map(PathBuf::from);
    let out = restoring.then(|| args.next().map(PathBuf::from));
    let (Some(dir), None) = (dir, args.next()) else {
        return usage();
    };
    if matches!(out, Some(None)) {
        return usage();
    }
    match run_backup(&dir, out.flatten()) {
        Ok(checks) => {
            for c in &checks {
                let level = if c.level == Level::Fail {
                    "FAIL"
                } else {
                    "OK  "
                };
                println!("{level}  {:<16} {}", c.id, c.detail);
            }
            ExitCode::from(u8::from(checks.iter().any(|c| c.level == Level::Fail)))
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run_restart(app: arrone_broker_proto::AppId) -> Result<(), String> {
    let request = arrone_broker_proto::request(arrone_broker_proto::Op::Restart, app);
    arrone_broker_proto::parse_response(&arrone_platform::ask_broker(&request)?)?;
    Ok(())
}

#[cfg(not(windows))]
fn run_restart(_: arrone_broker_proto::AppId) -> Result<(), String> {
    Err("needs Windows".into())
}

fn restart(mut args: impl Iterator<Item = std::ffi::OsString>) -> ExitCode {
    let app = args
        .next()
        .and_then(|a| a.to_str().and_then(arrone_broker_proto::AppId::parse));
    let (Some(app), None) = (app, args.next()) else {
        return usage();
    };
    match run_restart(app) {
        Ok(()) => {
            println!("restarted {}", app.id());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// `out` means restore.
#[cfg(windows)]
fn run_backup(dir: &std::path::Path, out: Option<PathBuf>) -> Result<Vec<Check>, String> {
    let passphrase =
        Secret::new(std::env::var("ARRONE_PASSPHRASE").map_err(|_| "set ARRONE_PASSPHRASE")?);
    let data = arrone_platform::data_dir()?;
    let store = arrone_store::Store::open(&data.join("arrone.db"))?;
    let vault = arrone_vault::Vault::new(store, arrone_platform::Dpapi);
    let setup = data.join("setup.json");
    if let Some(out) = out {
        return arrone_backup::restore(dir, &out, &passphrase, &vault, &setup);
    }
    let apps = arrone_servarr::APPS
        .iter()
        .filter(|a| arrone_servarr::default_config(a).exists())
        .map(|a| {
            let zip = arrone_servarr::load(a).and_then(|c| arrone_servarr::backup(a, &c));
            (a.id, zip)
        });
    arrone_backup::create(dir, &passphrase, &vault, &setup, apps)
}

#[cfg(not(windows))]
fn run_backup(_: &std::path::Path, _: Option<PathBuf>) -> Result<Vec<Check>, String> {
    Err("needs Windows".into())
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
