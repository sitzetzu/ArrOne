//! A fresh install listens on every address with no login: fix both.

use crate::{agent, App, Config};
use arrone_core::Secret;
use serde_json::Value;
use std::time::Duration;

/// Sets a login and loopback only, if the app has no login yet. The app
/// applies the address after a restart.
pub fn secure(app: &App, config: &Config, user: &str, password: &Secret) -> Result<(), String> {
    let url = format!("{}/api/{}/config/host", config.base_url(), app.api);
    let key = config.api_key.expose();
    // A fresh app needs a while before it answers.
    let mut tries = 0;
    let mut host: Value = loop {
        let reply = agent()
            .get(&url)
            .header("X-Api-Key", key)
            .call()
            .and_then(|mut r| r.body_mut().read_json());
        match reply {
            Ok(host) => break host,
            Err(_) if tries < 60 => tries += 1,
            Err(e) => return Err(e.to_string()),
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    if !matches!(host["authenticationMethod"].as_str(), Some("none") | None) {
        return Err("it already has a login; nothing changed".into());
    }
    host["authenticationMethod"] = "forms".into();
    host["authenticationRequired"] = "enabled".into();
    host["username"] = user.into();
    host["password"] = password.expose().into();
    host["passwordConfirmation"] = password.expose().into();
    host["bindAddress"] = "127.0.0.1".into();
    let id = host["id"].as_u64().ok_or("the reply has no id")?;
    // The error is not quoted: it can repeat the password.
    agent()
        .put(format!("{url}/{id}"))
        .header("X-Api-Key", key)
        .send_json(&host)
        .map_err(|_| "the app refused the login settings".to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fake;

    fn config(port: u16) -> Config {
        Config {
            api_key: Secret::new("k"),
            port,
            bind: "*".into(),
            url_base: String::new(),
            auth_method: "None".into(),
        }
    }

    #[test]
    fn changes_only_an_app_without_a_login() {
        let sonarr = crate::app("sonarr").unwrap();
        let password = Secret::new("sekretpass");
        let fresh = r#"{"id":1,"authenticationMethod":"none"}"#;
        let port = fake(vec![(200, fresh), (202, "{}")]);
        secure(sonarr, &config(port), "admin", &password).unwrap();
        // One reply only: a write would fail differently.
        let port = fake(vec![(200, r#"{"id":1,"authenticationMethod":"forms"}"#)]);
        let refused = secure(sonarr, &config(port), "admin", &password).unwrap_err();
        assert!(refused.contains("nothing changed"));
    }
}
