//! First start of a fresh qBittorrent: a login in its ini, then an API key.

use arrone_core::{Result, Secret};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{io::Write, path::Path, time::Duration};

/// Writes `qBittorrent.ini` with the Web UI on loopback only. Never over an
/// existing file. qBittorrent must not be running, or it overwrites this.
pub fn seed(ini: &Path, username: &str, password: &Secret, downloads: &str) -> Result<()> {
    // These change the meaning of an ini value.
    if username.contains(['\\', '"', ';', ',', '@', '\r', '\n']) {
        return Err(r#"qBittorrent cannot use \ " ; , or @ in the username."#.into());
    }
    let mut salt = [0; 16];
    getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
    let mut hash = [0; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(password.expose().as_bytes(), &salt, 100_000, &mut hash);
    let (salt, hash) = (STANDARD.encode(salt), STANDARD.encode(hash));
    let downloads = downloads.replace('\\', "/");
    let text = format!(
        "[LegalNotice]\r\nAccepted=true\r\n\r\n\
         [BitTorrent]\r\nSession\\DefaultSavePath=\"{downloads}\"\r\n\r\n\
         [Preferences]\r\nWebUI\\Enabled=true\r\nWebUI\\Address=127.0.0.1\r\n\
         WebUI\\Port={}\r\nWebUI\\Username={username}\r\n\
         WebUI\\Password_PBKDF2=\"@ByteArray({salt}:{hash})\"\r\n",
        crate::DEFAULT_PORT
    );
    let failed = |e: std::io::Error| format!("cannot write the qBittorrent settings: {e}");
    if let Some(folder) = ini.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::File::create_new(ini)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(failed)
}

/// Logs in and makes a new API key. It replaces any earlier one, so only call
/// this on a qBittorrent that ArrOne just set up.
pub fn rotate_key(port: u16, username: &str, password: &Secret) -> Result<Secret> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let base = format!("http://127.0.0.1:{port}");
    // The errors carry no password: ureq quotes neither the form nor headers.
    let failed = |e: ureq::Error| format!("qBittorrent did not accept the login: {e}");
    let login = agent
        .post(format!("{base}/api/v2/auth/login"))
        .header("Referer", &base)
        .send_form([("username", username), ("password", password.expose())])
        .map_err(failed)?;
    let cookie = login
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .ok_or("qBittorrent did not accept the login")?;
    let reply = agent
        .post(format!("{base}/api/v2/app/rotateAPIKey"))
        .header("Referer", &base)
        .header("Cookie", cookie)
        .send_empty()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(failed)?;
    serde_json::from_str::<serde_json::Value>(&reply)
        .ok()
        .and_then(|v| v["apiKey"].as_str().map(Secret::new))
        .ok_or_else(|| "qBittorrent sent no API key".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn seeds_once_with_a_hash_only() {
        let dir = std::env::temp_dir().join(format!("arrone-qbit-{}", std::process::id()));
        let ini = dir.join("qBittorrent.ini");
        let password = Secret::new("sekret-password");
        seed(&ini, "admin", &password, r"C:\Arr\a,b").unwrap();
        let text = std::fs::read_to_string(&ini).unwrap();
        assert!(text.contains("DefaultSavePath=\"C:/Arr/a,b\""));
        assert!(text.contains("Address=127.0.0.1") && !text.contains("sekret"));
        assert!(seed(&ini, "admin", &password, "C:/x").is_err());
        assert!(seed(&dir.join("other.ini"), "a\\b", &password, "C:/x").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn logs_in_and_takes_the_key() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for reply in [
                "204 X\r\nSet-Cookie: SID=abc; path=/\r\nContent-Length: 0\r\n\r\n",
                "200 X\r\nContent-Length: 18\r\n\r\n{\"apiKey\":\"qbt_k\"}",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {}",
                    reply.replacen("\r\n", "\r\nConnection: close\r\n", 1)
                );
            }
        });
        let key = rotate_key(port, "admin", &Secret::new("p")).unwrap();
        assert_eq!(key.expose(), "qbt_k");
    }
}
