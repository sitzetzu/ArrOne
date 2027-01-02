//! First setup of a fresh Bazarr on this PC, over its own API.

use arrone_core::{Result, Secret};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 6767;

/// Sets a forms login and loopback only, then restarts Bazarr. Only ever
/// 127.0.0.1: the key and password stay on this machine.
pub fn set_up(port: u16, key: &Secret, username: &str, password: &Secret) -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let url = |path: &str| format!("http://127.0.0.1:{port}{path}");
    // The errors carry no secret: ureq quotes neither forms nor headers.
    let failed = |e: ureq::Error| format!("Bazarr setup failed: {e}");

    // A first start takes a minute or more.
    let mut tries = 90;
    while let Err(e) = agent
        .get(url("/api/system/status"))
        .header("X-API-KEY", key.expose())
        .call()
    {
        tries -= 1;
        if tries == 0 {
            return Err(failed(e));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    agent
        .post(url("/api/system/settings"))
        .header("X-API-KEY", key.expose())
        .send_form([
            ("settings-auth-type", "form"),
            ("settings-auth-username", username),
            ("settings-auth-password", password.expose()),
            ("settings-general-ip", "127.0.0.1"),
        ])
        .map_err(failed)?;
    // It closes the connection as it restarts, so the reply says nothing.
    let _ = agent
        .post(url("/api/system?action=restart"))
        .header("X-API-KEY", key.expose())
        .send_empty();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn sets_the_login_and_loopback() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::thread::spawn(move || {
            (0..3)
                .map(|_| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut got = Vec::new();
                    // The form can arrive after the headers.
                    loop {
                        let mut buf = [0; 4096];
                        let n = stream.read(&mut buf).unwrap();
                        got.extend_from_slice(&buf[..n]);
                        let text = String::from_utf8_lossy(&got);
                        let posted = text.starts_with("POST /api/system/settings");
                        if n == 0
                            || (text.contains("\r\n\r\n")
                                && (!posted || text.contains("settings-general-ip")))
                        {
                            break;
                        }
                    }
                    write!(
                        stream,
                        "HTTP/1.1 200 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    String::from_utf8(got).unwrap()
                })
                .collect::<Vec<_>>()
        });
        set_up(port, &Secret::new("k"), "admin", &Secret::new("p w")).unwrap();
        let seen = seen.join().unwrap();
        assert!(seen[1].contains("settings-general-ip=127.0.0.1"));
        assert!(seen[1].contains("settings-auth-type=form"));
        assert!(seen[2].starts_with("POST /api/system?action=restart"));
    }
}
