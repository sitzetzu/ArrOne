//! First setup of a fresh Jellyfin on this PC, over its own API.

use arrone_core::{Result, Secret};
use serde_json::{json, Value};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 8096;

const CLIENT: &str =
    r#"MediaBrowser Client="ArrOne", Device="PC", DeviceId="arrone", Version="0.1""#;

/// Finishes the startup wizard with this admin, hands `save` a new API key,
/// then makes Jellyfin loopback only and restarts it. Only ever 127.0.0.1.
pub fn set_up(
    port: u16,
    username: &str,
    password: &Secret,
    save: impl FnOnce(&Secret) -> Result<()>,
) -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let url = |path: &str| format!("http://127.0.0.1:{port}{path}");
    // The errors carry no password: ureq quotes neither bodies nor headers.
    let failed = |e: ureq::Error| format!("Jellyfin setup failed: {e}");
    let get = |path: &str, auth: &str| -> Result<Value> {
        agent
            .get(url(path))
            .header("Authorization", auth)
            .call()
            .and_then(|mut r| r.body_mut().read_json())
            .map_err(failed)
    };
    let post = |path: &str, auth: &str, body: Value| {
        agent
            .post(url(path))
            .header("Authorization", auth)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(failed)
    };

    // It answers some routes before it is ready. This one also refuses once the
    // wizard is done, so an adopted Jellyfin is never changed.
    let mut tries = 90;
    while let Err(e) = get("/Startup/User", CLIENT) {
        tries -= 1;
        if tries == 0 {
            return Err(e);
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    post(
        "/Startup/Configuration",
        CLIENT,
        json!({"UICulture": "en-US", "MetadataCountryCode": "US",
            "PreferredMetadataLanguage": "en"}),
    )?;
    post(
        "/Startup/User",
        CLIENT,
        json!({"Name": username, "Password": password.expose()}),
    )?;
    post("/Startup/Complete", CLIENT, json!({}))?;

    let login: Value = post(
        "/Users/AuthenticateByName",
        CLIENT,
        json!({"Username": username, "Pw": password.expose()}),
    )?
    .body_mut()
    .read_json()
    .map_err(failed)?;
    let token = login["AccessToken"]
        .as_str()
        .ok_or("Jellyfin did not accept the login")?;
    let admin = format!(r#"MediaBrowser Token="{token}""#);
    post("/Auth/Keys?app=ArrOne", &admin, json!({}))?;
    let key = get("/Auth/Keys", &admin)?["Items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|k| k["AppName"] == "ArrOne")
        .and_then(|k| k["AccessToken"].as_str().map(Secret::new))
        .ok_or("Jellyfin made no API key")?;
    save(&key)?;

    let mut network = get("/System/Configuration/network", &admin)?;
    network["LocalNetworkAddresses"] = json!(["127.0.0.1"]);
    network["EnableRemoteAccess"] = json!(false);
    network["EnableIPv6"] = json!(false);
    post("/System/Configuration/network", &admin, network)?;
    post("/System/Restart", &admin, json!({}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// Answers each request in turn and returns what was asked.
    fn fake(replies: Vec<&'static str>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::thread::spawn(move || {
            replies
                .into_iter()
                .map(|body| {
                    let (stream, _) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream);
                    let (mut first, mut line, mut length) = (String::new(), String::new(), 0);
                    reader.read_line(&mut first).unwrap();
                    while reader.read_line(&mut line).unwrap() > 2 {
                        if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                            length = v.trim().parse().unwrap();
                        }
                        line.clear();
                    }
                    let mut sent = vec![0; length];
                    reader.read_exact(&mut sent).unwrap();
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 200 X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                    format!("{}{}", first.trim(), String::from_utf8(sent).unwrap())
                })
                .collect()
        });
        (port, seen)
    }

    #[test]
    fn sets_up_saves_the_key_and_closes_the_network() {
        let keys = r#"{"Items":[{"AppName":"ArrOne","AccessToken":"k1"}]}"#;
        let (port, seen) = fake(vec![
            "{}",
            "",
            "",
            "",
            r#"{"AccessToken":"t"}"#,
            "",
            keys,
            r#"{"InternalHttpPort":8096,"EnableRemoteAccess":true}"#,
            "",
            "",
        ]);
        let mut saved = String::new();
        set_up(port, "admin", &Secret::new("sekret-password"), |k| {
            saved = k.expose().into();
            Ok(())
        })
        .unwrap();
        assert_eq!(saved, "k1");
        let seen = seen.join().unwrap();
        assert!(seen[8].contains(r#""LocalNetworkAddresses":["127.0.0.1"]"#));
        assert!(seen[8].contains(r#""EnableRemoteAccess":false"#));
        assert!(seen[8].contains(r#""InternalHttpPort":8096"#));
        assert!(seen[9].starts_with("POST /System/Restart"));
    }
}
