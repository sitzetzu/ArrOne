//! Sonarr, Radarr and Prowlarr share one config format and API: read-only health checks.

mod backup;
mod secure;
mod wire;
pub use backup::backup;
pub use secure::secure;
pub use wire::wire;

use arrone_broker_proto::Fields;
use arrone_core::{Check, Level, Secret};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// What differs between the apps. Ids and error codes are fixed strings so they stay searchable.
#[derive(Debug)]
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    pub port: u16,
    api: &'static str,
    ids: Ids,
    codes: Codes,
    next: Next,
}

#[derive(Debug)]
struct Ids {
    config: &'static str,
    login: &'static str,
    bind: &'static str,
    api: &'static str,
    health: &'static str,
    link: &'static str,
    client: &'static str,
    root: &'static str,
}

#[derive(Debug)]
struct Codes {
    not_found: &'static str,
    unreadable: &'static str,
    down: &'static str,
    auth: &'static str,
    api: &'static str,
    no_login: &'static str,
    open_bind: &'static str,
    health: &'static str,
}

#[derive(Debug)]
struct Next {
    login: &'static str,
    down: &'static str,
    auth: &'static str,
    api: &'static str,
    health: &'static str,
}

macro_rules! app {
    ($id:literal, $code:literal, $name:literal, $port:literal, $api:literal) => {
        App {
            id: $id,
            name: $name,
            port: $port,
            api: $api,
            ids: Ids {
                config: concat!($id, ".config"),
                login: concat!($id, ".login"),
                bind: concat!($id, ".bind"),
                api: concat!($id, ".api"),
                health: concat!($id, ".health"),
                link: concat!($id, ".link"),
                client: concat!($id, ".qbittorrent"),
                root: concat!($id, ".rootfolder"),
            },
            codes: Codes {
                not_found: concat!($code, "_NOT_FOUND"),
                unreadable: concat!($code, "_CONFIG_UNREADABLE"),
                down: concat!($code, "_DOWN"),
                auth: concat!($code, "_AUTH_401"),
                api: concat!($code, "_API_ERROR"),
                no_login: concat!($code, "_NO_LOGIN"),
                open_bind: concat!($code, "_OPEN_BIND"),
                health: concat!($code, "_HEALTH"),
            },
            next: Next {
                login: concat!("Set a login in ", $name, " under Settings > General."),
                down: concat!("Start the ", $name, " service and check the port."),
                auth: concat!(
                    "Restart ",
                    $name,
                    ", then run doctor again so the key is re-read."
                ),
                api: concat!(
                    "Check the ",
                    $name,
                    " logs and that the port belongs to it."
                ),
                health: concat!("Open ", $name, " under System > Status."),
            },
        }
    };
}

pub const APPS: [App; 3] = [
    app!("sonarr", "SONARR", "Sonarr", 8989, "v3"),
    app!("radarr", "RADARR", "Radarr", 7878, "v3"),
    app!("prowlarr", "PROWLARR", "Prowlarr", 9696, "v1"),
];

pub fn app(id: &str) -> Option<&'static App> {
    APPS.iter().find(|a| a.id == id)
}

#[derive(Debug)]
pub struct Config {
    pub api_key: Secret,
    pub port: u16,
    pub bind: String,
    pub url_base: String,
    pub auth_method: String,
}

impl Config {
    pub fn parse(app: &App, xml: &str) -> Result<Self, String> {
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
            None => app.port,
        };
        Ok(Self {
            api_key: Secret::new(api_key),
            port,
            bind: get("BindAddress").unwrap_or_else(|| "*".into()),
            url_base: get("UrlBase").unwrap_or_default(),
            auth_method: get("AuthenticationMethod").unwrap_or_else(|| "None".into()),
        })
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

impl From<Config> for Fields {
    fn from(c: Config) -> Self {
        Self {
            api_key: c.api_key.expose().to_string(),
            port: c.port,
            bind: c.bind,
            url_base: c.url_base,
            auth_method: c.auth_method,
        }
    }
}

impl From<Fields> for Config {
    fn from(f: Fields) -> Self {
        Self {
            api_key: Secret::new(f.api_key),
            port: f.port,
            bind: f.bind,
            url_base: f.url_base,
            auth_method: f.auth_method,
        }
    }
}

/// Never follows redirects or uses a proxy: the key stays on this machine.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into()
}

/// The config from the default location.
pub fn load(app: &App) -> Result<Config, String> {
    let path = default_config(app);
    std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|xml| Config::parse(app, &xml))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The check for a config that could not be read.
pub fn unreadable(app: &App, detail: String) -> Check {
    Check::problem(
        app.ids.config,
        Level::Fail,
        app.codes.unreadable,
        detail,
        "Read it with administrator rights, or pass --app and --config.",
    )
}

/// Where the app's Windows service keeps its config.
pub fn default_config(app: &App) -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| "C:\\ProgramData".into())
        .join(app.name)
        .join("config.xml")
}

/// `path` is the config file the user named; without it the default location is used.
pub fn doctor(app: &App, path: Option<&Path>) -> Vec<Check> {
    let job_id = std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| d.as_millis() as u64);
    let checks = inspect(app, path);
    for c in &checks {
        tracing::info!(job_id, id = c.id, level = ?c.level, code = c.code, "{}", c.detail);
    }
    checks
}

/// `doctor` without the log lines, for callers that poll.
pub fn inspect(app: &App, named: Option<&Path>) -> Vec<Check> {
    let path = named.map_or_else(|| default_config(app), Path::to_path_buf);
    let problem = |level, code, detail: String, next| {
        vec![Check::problem(app.ids.config, level, code, detail, next)]
    };
    let unreadable = |e: String| vec![unreadable(app, format!("{}: {e}", path.display()))];
    match std::fs::read_to_string(&path) {
        Ok(xml) => Config::parse(app, &xml).map_or_else(unreadable, |c| check(app, &c)),
        // Not every PC has every app, so a missing default file is not a failure.
        Err(e) if named.is_none() && e.kind() == std::io::ErrorKind::NotFound => problem(
            Level::Warn,
            app.codes.not_found,
            format!("no {}", path.display()),
            "Nothing to do if this app is not installed. Otherwise pass --app and --config.",
        ),
        Err(e) => unreadable(e.to_string()),
    }
}

pub fn check(app: &App, config: &Config) -> Vec<Check> {
    let mut out = vec![Check::ok(app.ids.config, format!("port {}", config.port))];

    if config.auth_method.eq_ignore_ascii_case("none") {
        out.push(Check::problem(
            app.ids.login,
            Level::Warn,
            app.codes.no_login,
            "no login is set",
            app.next.login,
        ));
    }
    if matches!(config.bind.as_str(), "*" | "0.0.0.0" | "::") {
        out.push(Check::problem(
            app.ids.bind,
            Level::Warn,
            app.codes.open_bind,
            format!("listens on all addresses ({})", config.bind),
            "If only this PC needs it, set Bind Address to 127.0.0.1 and restart the app.",
        ));
    }

    let agent = agent();
    let get = |path: &str| -> Result<serde_json::Value, ureq::Error> {
        agent
            .get(format!("{}{path}", config.base_url()))
            .header("X-Api-Key", config.api_key.expose())
            .call()?
            .body_mut()
            .read_json()
    };

    let failed = |detail: String| {
        Check::problem(
            app.ids.api,
            Level::Fail,
            app.codes.api,
            detail,
            app.next.api,
        )
    };
    match get(&format!("/api/{}/system/status", app.api)) {
        // The name check catches a port that another app has taken.
        Ok(status) => match (status["appName"].as_str(), status["version"].as_str()) {
            (Some(name), Some(v)) if name == app.name => {
                out.push(Check::ok(app.ids.api, format!("version {v}")))
            }
            _ => {
                out.push(failed(format!("the reply is not from {}", app.name)));
                return out;
            }
        },
        Err(ureq::Error::StatusCode(401)) => {
            out.push(Check::problem(
                app.ids.api,
                Level::Fail,
                app.codes.auth,
                format!("{} rejected the API key", app.name),
                app.next.auth,
            ));
            return out;
        }
        Err(e @ (ureq::Error::Io(_) | ureq::Error::Timeout(_) | ureq::Error::ConnectionFailed)) => {
            out.push(Check::problem(
                app.ids.api,
                Level::Fail,
                app.codes.down,
                e.to_string(),
                app.next.down,
            ));
            return out;
        }
        Err(e) => {
            out.push(failed(e.to_string()));
            return out;
        }
    }

    match get(&format!("/api/{}/health", app.api)) {
        Ok(serde_json::Value::Array(items)) if items.is_empty() => {
            out.push(Check::ok(app.ids.health, "no warnings"))
        }
        Ok(serde_json::Value::Array(items)) => out.push(Check::problem(
            app.ids.health,
            Level::Warn,
            app.codes.health,
            items
                .iter()
                .filter_map(|i| i["message"].as_str())
                .collect::<Vec<_>>()
                .join("; "),
            app.next.health,
        )),
        Ok(_) => out.push(failed("health reply is not a list".into())),
        Err(e) => out.push(failed(e.to_string())),
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    pub(crate) fn fake(replies: Vec<(u16, &'static str)>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                read_request(&mut stream);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        port
    }

    fn read_request(stream: &mut std::net::TcpStream) {
        let mut reader = BufReader::new(stream);
        let mut length = 0;
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 2 {
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse().unwrap();
            }
            line.clear();
        }
        reader.read_exact(&mut vec![0; length]).unwrap();
    }

    fn sonarr() -> &'static App {
        app("sonarr").unwrap()
    }

    fn config(port: u16) -> Config {
        Config::parse(
            sonarr(),
            &format!(
                "<Config><Port>{port}</Port><ApiKey>sekret123</ApiKey>\
             <BindAddress>127.0.0.1</BindAddress>\
             <AuthenticationMethod>Forms</AuthenticationMethod></Config>"
            ),
        )
        .unwrap()
    }

    fn codes(checks: &[Check]) -> Vec<&str> {
        checks.iter().filter_map(|c| c.code).collect()
    }

    #[test]
    fn healthy() {
        let port = fake(vec![
            (200, r#"{"appName":"Sonarr","version":"4.0"}"#),
            (200, "[]"),
        ]);
        assert!(codes(&check(sonarr(), &config(port))).is_empty());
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
            assert_eq!(
                codes(&check(sonarr(), &config(port))),
                [code],
                "status {status}"
            );
        }
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert_eq!(codes(&check(sonarr(), &config(closed))), ["SONARR_DOWN"]);
    }

    #[test]
    fn fresh_install_warns_and_never_leaks_the_key() {
        let c = Config::parse(sonarr(), "<Config><ApiKey>sekret123</ApiKey></Config>").unwrap();
        assert_eq!((c.port, c.bind.as_str()), (8989, "*"));
        assert_eq!(c.base_url(), "http://127.0.0.1:8989");
        assert!(!format!("{c:?}").contains("sekret123"));
        let out = format!(
            "{:?}",
            check(sonarr(), &config(fake(vec![(401, "sekret123")])))
        );
        assert!(!out.contains("sekret123"));
    }

    #[test]
    fn each_app_has_its_own_port_api_and_codes() {
        let prowlarr = app("prowlarr").unwrap();
        let c = Config::parse(prowlarr, "<Config><ApiKey>k</ApiKey></Config>").unwrap();
        assert_eq!(c.port, 9696);
        let radarr = app("radarr").unwrap();
        let port = fake(vec![(200, r#"{"appName":"Sonarr","version":"4.0"}"#)]);
        let c = config(port);
        assert!(codes(&check(radarr, &c)).contains(&"RADARR_API_ERROR"));
    }

    #[test]
    fn missing_default_config_is_not_a_failure() {
        let missing = Path::new("no-such-config.xml");
        assert_eq!(inspect(sonarr(), Some(missing))[0].level, Level::Fail);
        assert_eq!(
            inspect(sonarr(), Some(missing))[0].code,
            Some("SONARR_CONFIG_UNREADABLE")
        );
        if !default_config(sonarr()).exists() {
            assert_eq!(inspect(sonarr(), None)[0].code, Some("SONARR_NOT_FOUND"));
        }
    }
}
