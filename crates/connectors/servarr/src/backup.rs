//! Asks an app for its own backup, which is a consistent copy of its database
//! and settings taken while it runs.

use crate::{agent, App, Config};
use serde_json::{json, Value};
use std::time::Duration;

/// The file name and content of a new manual backup.
pub fn backup(app: &App, config: &Config) -> Result<(String, Vec<u8>), String> {
    let api = format!("{}/api/{}", config.base_url(), app.api);
    let key = config.api_key.expose();
    let get = |url: &str| -> Result<Value, String> {
        agent()
            .get(url)
            .header("X-Api-Key", key)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .read_json()
            .map_err(|e| e.to_string())
    };
    let command: Value = agent()
        .post(format!("{api}/command"))
        .header("X-Api-Key", key)
        .send_json(json!({ "name": "Backup" }))
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json()
        .map_err(|e| e.to_string())?;
    let id = command["id"].as_u64().ok_or("the app did not start it")?;
    let mut tries = 0;
    loop {
        match get(&format!("{api}/command/{id}"))?["status"].as_str() {
            Some("completed") => break,
            Some("queued" | "started") if tries < 600 => tries += 1,
            _ => return Err("the app did not finish the backup".into()),
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let list = get(&format!("{api}/system/backup"))?;
    let newest = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "manual")
        // ISO 8601 times sort as text.
        .max_by_key(|b| b["time"].as_str().unwrap_or(""))
        .ok_or("the app lists no backup")?;
    let (name, path) = newest["name"]
        .as_str()
        .zip(newest["path"].as_str())
        .filter(|(_, path)| path.starts_with("/backup/"))
        .ok_or("the app's backup list is not as expected")?;
    let content = agent()
        .get(format!("{}{path}", config.base_url()))
        .config()
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .header("X-Api-Key", key)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        // shortcut: held in memory; stream to disk if a database passes 1 GB.
        .limit(1 << 30)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    if !content.starts_with(b"PK") {
        return Err("the download is not a zip file".into());
    }
    Ok((name.to_string(), content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fake;
    use arrone_core::Secret;

    #[test]
    fn downloads_the_newest_manual_backup() {
        let list = r#"[
            {"type":"manual","time":"2026-01-01","name":"old.zip","path":"/backup/manual/old.zip"},
            {"type":"scheduled","time":"2027-01-02","name":"s.zip","path":"/backup/s.zip"},
            {"type":"manual","time":"2027-01-01","name":"new.zip","path":"/backup/manual/new.zip"}]"#;
        let port = fake(vec![
            (201, r#"{"id":7}"#),
            (200, r#"{"status":"completed"}"#),
            (200, list),
            (200, "PKzip"),
        ]);
        let config = Config {
            api_key: Secret::new("k"),
            port,
            bind: "127.0.0.1".into(),
            url_base: String::new(),
            auth_method: "Forms".into(),
        };
        let got = backup(crate::app("sonarr").unwrap(), &config).unwrap();
        assert_eq!(got, ("new.zip".to_string(), b"PKzip".to_vec()));
    }
}
