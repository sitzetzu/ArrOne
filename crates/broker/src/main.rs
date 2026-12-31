//! Elevated, short-lived: answers one request from ArrOne and exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

use arrone_broker_proto::{Fields, Response};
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

fn answer(base: &Path, request: &[u8]) -> Response {
    let id = arrone_broker_proto::parse_request(request)?.id();
    let app = arrone_servarr::app(id).ok_or("unknown app")?;
    let config = arrone_servarr::Config::parse(app, &read_real(base, app.name)?)?;
    Ok(Fields::from(config))
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    let pipe = std::env::args().nth(1).ok_or("started without a pipe")?;
    let base = arrone_platform::program_data()?;
    arrone_platform::serve_one(&pipe, |request| {
        serde_json::to_vec(&answer(&base, request)).expect("reply serializes")
    })
}

#[cfg(not(windows))]
fn main() {
    eprintln!("arrone-broker needs Windows");
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use arrone_broker_proto::{request, AppId};

    #[test]
    fn reads_the_real_file_and_refuses_links() {
        let base = std::env::temp_dir().join(format!("arrone-broker-{}", std::process::id()));
        std::fs::create_dir_all(base.join("Sonarr")).unwrap();
        let xml = "<Config><ApiKey>k</ApiKey></Config>";
        std::fs::write(base.join("Sonarr/config.xml"), xml).unwrap();
        let ok = answer(&base, &request(AppId::Sonarr)).ok().unwrap();
        assert_eq!((ok.api_key.as_str(), ok.port), ("k", 8989));
        std::os::unix::fs::symlink(base.join("Sonarr"), base.join("Radarr")).unwrap();
        assert!(answer(&base, &request(AppId::Radarr)).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }
}
