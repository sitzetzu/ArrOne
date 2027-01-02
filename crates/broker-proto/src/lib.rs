//! The only things an unelevated process can ask the elevated broker.
//! One JSON line each way.

use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 6;

/// A closed list: the caller can never name a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppId {
    Sonarr,
    Radarr,
    Prowlarr,
    /// Can only be installed: it is no service and has no config to read.
    Qbittorrent,
    /// Install only too: ArrOne sets it up over its own API.
    Jellyfin,
    /// Install only; the reply carries its API key.
    Bazarr,
}

impl AppId {
    pub fn parse(id: &str) -> Option<Self> {
        serde_json::from_value(id.into()).ok()
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Sonarr => "sonarr",
            Self::Radarr => "radarr",
            Self::Prowlarr => "prowlarr",
            Self::Qbittorrent => "qbittorrent",
            Self::Jellyfin => "jellyfin",
            Self::Bazarr => "bazarr",
        }
    }
}

/// `Restart` restarts the app's Windows service and `Install` installs an app
/// that is not there yet; both then read like `Read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Read,
    Restart,
    Install,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub op: Op,
    pub app: AppId,
}

/// The fields ArrOne needs, never the file itself. No `Debug`: it holds the key.
#[derive(Serialize, Deserialize)]
pub struct Fields {
    pub api_key: String,
    pub port: u16,
    pub bind: String,
    pub url_base: String,
    pub auth_method: String,
}

pub type Response = Result<Fields, String>;

pub fn request(op: Op, app: AppId) -> Vec<u8> {
    let request = Request {
        version: VERSION,
        op,
        app,
    };
    serde_json::to_vec(&request).expect("request serializes")
}

pub fn parse_request(line: &[u8]) -> Result<(Op, AppId), String> {
    let request: Request = serde_json::from_slice(line).map_err(|_| "bad request")?;
    if request.version != VERSION {
        return Err("the broker is a different version than ArrOne".into());
    }
    Ok((request.op, request.app))
}

pub fn parse_response(line: &[u8]) -> Response {
    // The parse error is dropped: it could quote the key.
    serde_json::from_slice::<Response>(line).map_err(|_| "bad reply from the broker")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_apps_and_this_version() {
        assert_eq!(
            parse_request(&request(Op::Restart, AppId::Radarr)),
            Ok((Op::Restart, AppId::Radarr))
        );
        assert_eq!(AppId::parse("sonarr"), Some(AppId::Sonarr));
        for bad in [
            r#"{"version":5,"op":"read","app":"sonarr"}"#,
            r#"{"version":6,"op":"read","app":"..\\x"}"#,
            r#"{"version":6,"op":"read","app":"sonarr","path":"c"}"#,
            r#"{"version":6,"op":"delete","app":"sonarr"}"#,
        ] {
            assert!(parse_request(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
