//! Elevated, short-lived: answers one request from ArrOne and exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod install;

use arrone_broker_proto::{AppId, Fields, Op, Response};
use std::{io::Read, path::Path};

/// Reads `<base>/<app>/config.xml` only if no part of it is a link or junction:
/// users can create folders in ProgramData, and this process can read anything.
fn read_real(base: &Path, app: &str) -> Result<String, String> {
    let text = |e: std::io::Error| e.to_string();
    let path = base.join(app).join("config.xml");
    let expected = base
        .canonicalize()
        .map_err(text)?
        .join(app)
        .join("config.xml");
    let real = path.canonicalize().map_err(text)?;
    if !real.as_os_str().eq_ignore_ascii_case(expected.as_os_str()) {
        return Err("config.xml is reached through a link".into());
    }
    let mut xml = String::new();
    std::fs::File::open(real)
        .map_err(text)?
        .take(64 * 1024)
        .read_to_string(&mut xml)
        .map_err(text)?;
    Ok(xml)
}

/// `act` gets the app's name from our own list of apps.
fn answer(
    base: &Path,
    programs: &Path,
    request: &[u8],
    act: impl FnOnce(Op, &'static str) -> Result<(), String>,
) -> Response {
    let (op, id) = arrone_broker_proto::parse_request(request)?;
    // These have no config to read: ArrOne sets them up without administrator
    // rights. The paths show that one is already there.
    let other = match id {
        AppId::Qbittorrent => Some((
            "qBittorrent",
            vec![programs.join("qBittorrent/qbittorrent.exe")],
        )),
        AppId::Jellyfin => Some((
            "Jellyfin",
            vec![
                programs.join("Jellyfin/Server/jellyfin.exe"),
                base.join("Jellyfin"),
            ],
        )),
        _ => None,
    };
    if let Some((name, marks)) = other {
        if op != Op::Install {
            return Err(format!("{name} can only be installed"));
        }
        if marks.iter().any(|m| m.exists()) {
            return Err(format!("{name} is already installed"));
        }
        act(op, name)?;
        return Ok(Fields {
            api_key: String::new(),
            port: 0,
            bind: String::new(),
            url_base: String::new(),
            auth_method: String::new(),
        });
    }
    let app = arrone_servarr::app(id.id()).ok_or("unknown app")?;
    // Never over an existing install, not even a half removed one.
    if op == Op::Install && base.join(app.name).exists() {
        return Err(format!("{} is already installed", app.name));
    }
    if op != Op::Read {
        act(op, app.name)?;
    }
    // A new install writes its API key some seconds after the service starts.
    let mut tries = if op == Op::Install { 60 } else { 1 };
    loop {
        let read =
            read_real(base, app.name).and_then(|xml| arrone_servarr::Config::parse(app, &xml));
        tries -= 1;
        match read {
            Ok(config) => return Ok(Fields::from(config)),
            Err(e) if tries == 0 => return Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_secs(2)),
        }
    }
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    let pipe = std::env::args().nth(1).ok_or("started without a pipe")?;
    let base = arrone_platform::program_data()?;
    let programs = arrone_platform::program_files()?;
    arrone_platform::serve_one(&pipe, |request| {
        let reply = answer(&base, &programs, request, |op, name| {
            if name == "qBittorrent" || name == "Jellyfin" {
                return install_app(name);
            }
            if op == Op::Install {
                install_app(name)?;
                // Sonarr's installer leaves config.xml read-only to its service.
                arrone_platform::grant_local_service(&base.join(name))?;
            }
            arrone_platform::restart_service(name)
        });
        serde_json::to_vec(&reply).expect("reply serializes")
    })
}

#[cfg(windows)]
fn install_app(name: &str) -> Result<(), String> {
    let staging = arrone_platform::program_files()?.join(r"ArrOne\staging");
    let run = |installer: &Path| {
        // qBittorrent and Jellyfin ship NSIS installers, the others Inno Setup.
        let args: &[&str] = match name {
            "qBittorrent" | "Jellyfin" => &["/S"],
            _ => &[
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/TASKS=windowsService",
            ],
        };
        let status = std::process::Command::new(installer)
            .args(args)
            .status()
            .map_err(|e| format!("cannot start the installer: {e}"))?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("the {name} installer failed ({status})"))
    };
    match name {
        "qBittorrent" => install::install_qbittorrent(&staging, run),
        "Jellyfin" => install::install_jellyfin(&staging, run),
        _ => install::install(name, &staging, run),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("arrone-broker needs Windows");
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use arrone_broker_proto::request;

    #[test]
    fn reads_the_real_file_and_refuses_links() {
        let base = std::env::temp_dir().join(format!("arrone-broker-{}", std::process::id()));
        std::fs::create_dir_all(base.join("Sonarr")).unwrap();
        let xml = "<Config><ApiKey>k</ApiKey></Config>";
        std::fs::write(base.join("Sonarr/config.xml"), xml).unwrap();
        let mut restarted = Vec::new();
        let read = request(Op::Read, AppId::Sonarr);
        let ok = answer(&base, &base, &read, |_, _| panic!("a read changes nothing"));
        let ok = ok.ok().unwrap();
        assert_eq!((ok.api_key.as_str(), ok.port), ("k", 8989));
        std::os::unix::fs::symlink(base.join("Sonarr"), base.join("Radarr")).unwrap();
        let restart = request(Op::Restart, AppId::Sonarr);
        let done = answer(&base, &base, &restart, |op, name| {
            restarted.push((op, name));
            Ok(())
        });
        assert!(done.is_ok());
        assert_eq!(restarted, [(Op::Restart, "Sonarr")]);
        let install = request(Op::Install, AppId::Sonarr);
        let refused = answer(&base, &base, &install, |_, _| panic!("already there"));
        assert!(refused.is_err());
        assert!(
            answer(&base, &base, &request(Op::Read, AppId::Radarr), |_, _| Ok(
                ()
            ))
            .is_err()
        );
        let prowlarr = base.join("Prowlarr");
        let mut writer = None;
        let install = request(Op::Install, AppId::Prowlarr);
        let waited = answer(&base, &base, &install, |_, _| {
            std::fs::create_dir(&prowlarr).unwrap();
            std::fs::write(prowlarr.join("config.xml"), "<Config/>").unwrap();
            let file = prowlarr.join("config.xml");
            writer = Some(std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                std::fs::write(file, xml).unwrap();
            }));
            Ok(())
        });
        assert!(waited.is_ok(), "a key written late is still read");
        writer.unwrap().join().unwrap();
        let qbit = request(Op::Install, AppId::Qbittorrent);
        let mut ran = "";
        let done = answer(&base, &base, &qbit, |_, name| {
            ran = name;
            Ok(())
        });
        assert!(done.is_ok() && ran == "qBittorrent");
        std::fs::create_dir(base.join("qBittorrent")).unwrap();
        std::fs::write(base.join("qBittorrent/qbittorrent.exe"), "").unwrap();
        assert!(answer(&base, &base, &qbit, |_, _| panic!("already there")).is_err());
        let read = request(Op::Read, AppId::Qbittorrent);
        assert!(answer(&base, &base, &read, |_, _| panic!("nothing to read")).is_err());
        let jellyfin = request(Op::Install, AppId::Jellyfin);
        assert!(answer(&base, &base, &jellyfin, |_, _| Ok(())).is_ok());
        std::fs::create_dir(base.join("Jellyfin")).unwrap();
        assert!(answer(&base, &base, &jellyfin, |_, _| panic!("already there")).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }
}
