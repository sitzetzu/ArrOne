//! Sonarr 4: read `config.xml` and run read-only health checks.

use arrone_core::{Check, Level, Secret};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug)]
pub struct Config {
    pub api_key: Secret,
    pub port: u16,
    pub bind: String,
    pub url_base: String,
    pub auth_method: String,
}

impl Config {
    pub fn parse(xml: &str) -> Result<Self, String> {
        let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("bad XML: {e}"))?;
        let get = |name: &str| {
            doc.root_element()
                .children()
                .find(|n| n.has_tag_name(name))
                .and_then(|n| n.text())
                .map(|t| t.trim().to_string())
        };
        let api_key = get("ApiKey")
            .filter(|k| !k.is_empty())
            .ok_or("no <ApiKey>")?;
        let port = match get("Port") {
            Some(p) => p.parse().map_err(|_| "bad <Port>")?,
            None => 8989,
        };
        Ok(Self {
            api_key: Secret::new(api_key),
            port,
            bind: get("BindAddress").unwrap_or_else(|| "*".into()),
            url_base: get("UrlBase").unwrap_or_default(),
            auth_method: get("AuthenticationMethod").unwrap_or_else(|| "None".into()),
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let xml = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::parse(&xml)
    }

    /// Always a local address: the key is never sent to another machine.
    pub fn base_url(&self) -> String {
        let host = match self.bind.as_str() {
            "*" | "0.0.0.0" | "localhost" => "127.0.0.1",
            "::" | "::1" => "[::1]",
            other => other,
        };
        let base = self.url_base.trim_matches('/');
        let sep = if base.is_empty() { "" } else { "/" };
        format!("http://{host}:{}{sep}{base}", self.port)
    }
}

/// Where the Sonarr Windows service keeps its config.
pub fn default_config() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| "C:\\ProgramData".into())
        .join("Sonarr")
        .join("config.xml")
}

pub fn doctor(config_path: &Path) -> Vec<Check> {
    let job_id = std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| d.as_millis() as u64);
    let checks = run(config_path);
    for c in &checks {
        tracing::info!(job_id, id = c.id, level = ?c.level, code = c.code, "{}", c.detail);
    }
    checks
}

fn run(config_path: &Path) -> Vec<Check> {
    match Config::load(config_path) {
        Ok(config) => check(&config),
        Err(e) => vec![Check::problem(
            "sonarr.config",
            Level::Fail,
            "SONARR_CONFIG_UNREADABLE",
            format!("{}: {e}", config_path.display()),
            "Pass --config with the path to Sonarr's config.xml, or run as a user who can read it.",
        )],
    }
}

pub fn check(config: &Config) -> Vec<Check> {
    let mut out = vec![Check::ok("sonarr.config", format!("port {}", config.port))];

    if config.auth_method.eq_ignore_ascii_case("none") {
        out.push(Check::problem(
            "sonarr.login",
            Level::Warn,
            "SONARR_NO_LOGIN",
            "no login is set",
            "Set a login in Sonarr under Settings > General.",
        ));
    }
    if matches!(config.bind.as_str(), "*" | "0.0.0.0" | "::") {
        out.push(Check::problem(
            "sonarr.bind",
            Level::Warn,
            "SONARR_OPEN_BIND",
            format!("listens on all addresses ({})", config.bind),
            "If only this PC needs Sonarr, set Bind Address to 127.0.0.1 and restart it.",
        ));
    }

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let get = |path: &str| -> Result<serde_json::Value, ureq::Error> {
        agent
            .get(format!("{}{path}", config.base_url()))
            .header("X-Api-Key", config.api_key.expose())
            .call()?
            .body_mut()
            .read_json()
    };

    match get("/api/v3/system/status") {
        Ok(status) => match status["version"].as_str() {
            Some(v) => out.push(Check::ok("sonarr.api", format!("version {v}"))),
            None => out.push(api_error("reply has no version")),
        },
        Err(ureq::Error::StatusCode(401)) => {
            out.push(Check::problem(
                "sonarr.api",
                Level::Fail,
                "SONARR_AUTH_401",
                "Sonarr rejected the API key",
                "Restart Sonarr, then run doctor again so the key is re-read.",
            ));
            return out;
        }
        Err(e @ (ureq::Error::Io(_) | ureq::Error::Timeout(_) | ureq::Error::ConnectionFailed)) => {
            out.push(Check::problem(
                "sonarr.api",
                Level::Fail,
                "SONARR_DOWN",
                e.to_string(),
                "Start the Sonarr service and check the port.",
            ));
            return out;
        }
        Err(e) => {
            out.push(api_error(e.to_string()));
            return out;
        }
    }

    match get("/api/v3/health") {
        Ok(serde_json::Value::Array(items)) if items.is_empty() => {
            out.push(Check::ok("sonarr.health", "no warnings"))
        }
        Ok(serde_json::Value::Array(items)) => out.push(Check::problem(
            "sonarr.health",
            Level::Warn,
            "SONARR_HEALTH",
            items
                .iter()
                .filter_map(|i| i["message"].as_str())
                .collect::<Vec<_>>()
                .join("; "),
            "Open Sonarr under System > Status.",
        )),
        Ok(_) => out.push(api_error("health reply is not a list")),
        Err(e) => out.push(api_error(e.to_string())),
    }
    out
}

fn api_error(detail: impl Into<String>) -> Check {
    Check::problem(
        "sonarr.api",
        Level::Fail,
        "SONARR_API_ERROR",
        detail,
        "Check the Sonarr logs and that the port belongs to Sonarr.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn fake(replies: Vec<(u16, &'static str)>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        port
    }

    fn config(port: u16) -> Config {
        Config::parse(&format!(
            "<Config><Port>{port}</Port><ApiKey>sekret123</ApiKey>\
             <BindAddress>127.0.0.1</BindAddress>\
             <AuthenticationMethod>Forms</AuthenticationMethod></Config>"
        ))
        .unwrap()
    }

    fn codes(checks: &[Check]) -> Vec<&str> {
        checks.iter().filter_map(|c| c.code).collect()
    }

    #[test]
    fn healthy() {
        let port = fake(vec![(200, r#"{"version":"4.0"}"#), (200, "[]")]);
        assert!(codes(&check(&config(port))).is_empty());
    }

    #[test]
    fn failures_have_codes() {
        for (status, body, code) in [
            (401, "", "SONARR_AUTH_401"),
            (429, "", "SONARR_API_ERROR"),
            (500, "", "SONARR_API_ERROR"),
            (200, "<html>", "SONARR_API_ERROR"),
        ] {
            let port = fake(vec![(status, body)]);
            assert_eq!(codes(&check(&config(port))), [code], "status {status}");
        }
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert_eq!(codes(&check(&config(closed))), ["SONARR_DOWN"]);
    }

    #[test]
    fn fresh_install_warns_and_never_leaks_the_key() {
        let c = Config::parse("<Config><ApiKey>sekret123</ApiKey></Config>").unwrap();
        assert_eq!((c.port, c.bind.as_str()), (8989, "*"));
        assert_eq!(c.base_url(), "http://127.0.0.1:8989");
        assert!(!format!("{c:?}").contains("sekret123"));
        let out = format!("{:?}", check(&config(fake(vec![(401, "sekret123")]))));
        assert!(!out.contains("sekret123"));
    }
}
