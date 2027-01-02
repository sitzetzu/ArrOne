//! qBittorrent 5.2+ on this PC, reached with its API key.

mod setup;

use arrone_core::{Check, Level, QBittorrent, Result, Secret};
pub use setup::{rotate_key, seed};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 8080;

/// The form kept in the vault.
pub fn to_saved(q: &QBittorrent) -> Secret {
    Secret::new(serde_json::json!({"port": q.port, "key": q.api_key.expose()}).to_string())
}

pub fn from_saved(saved: &Secret) -> Result<QBittorrent> {
    let bad = "the saved qBittorrent settings cannot be read";
    let v: serde_json::Value = serde_json::from_str(saved.expose()).map_err(|_| bad)?;
    Ok(QBittorrent {
        port: v["port"]
            .as_u64()
            .and_then(|p| p.try_into().ok())
            .ok_or(bad)?,
        api_key: Secret::new(v["key"].as_str().ok_or(bad)?),
    })
}

/// Only ever 127.0.0.1: the key stays on this machine.
pub fn check(q: &QBittorrent) -> Check {
    const ID: &str = "qbittorrent.api";
    let fail = |code, detail, next| Check::problem(ID, Level::Fail, code, detail, next);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let reply = agent
        .get(format!("http://127.0.0.1:{}/api/v2/app/version", q.port))
        .header("Authorization", format!("Bearer {}", q.api_key.expose()))
        .call()
        .and_then(|mut r| r.body_mut().read_to_string());
    match reply {
        Ok(v) if v.starts_with('v') => Check::ok(ID, format!("version {}", &v[1..])),
        Ok(_) => fail(
            "QBITTORRENT_API_ERROR",
            "the reply is not from qBittorrent".to_string(),
            "Check that the port belongs to qBittorrent.",
        ),
        Err(ureq::Error::StatusCode(401 | 403)) => fail(
            "QBITTORRENT_AUTH_401",
            "qBittorrent rejected the API key".to_string(),
            "Copy the key from qBittorrent under Options > WebUI and save it again.",
        ),
        Err(e) => fail(
            "QBITTORRENT_DOWN",
            e.to_string(),
            "Start qBittorrent, turn on its Web UI and check the port.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn fake(status: u16, body: &'static str) -> QBittorrent {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        });
        QBittorrent {
            port,
            api_key: Secret::new("sekret"),
        }
    }

    #[test]
    fn codes_and_saved_form() {
        assert_eq!(check(&fake(200, "v5.3.2")).detail, "version 5.3.2");
        assert_eq!(check(&fake(403, "")).code, Some("QBITTORRENT_AUTH_401"));
        assert_eq!(
            check(&fake(200, "<html>")).code,
            Some("QBITTORRENT_API_ERROR")
        );
        let q = from_saved(&to_saved(&fake(200, ""))).unwrap();
        assert_eq!(q.api_key.expose(), "sekret");
        assert!(from_saved(&Secret::new("x")).is_err());
    }
}
