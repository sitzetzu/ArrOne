//! Domain types. No I/O.

use serde::Serialize;

/// A secret that never prints itself.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The only way to read the value. Use it at the point of sending.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

/// One doctor result. `code` is stable and searchable.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub level: Level,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<&'static str>,
}

impl Check {
    pub fn ok(id: &'static str, detail: impl Into<String>) -> Self {
        Self {
            id,
            level: Level::Ok,
            code: None,
            detail: detail.into(),
            next: None,
        }
    }

    pub fn problem(
        id: &'static str,
        level: Level,
        code: &'static str,
        detail: impl Into<String>,
        next: &'static str,
    ) -> Self {
        Self {
            id,
            level,
            code: Some(code),
            detail: detail.into(),
            next: Some(next),
        }
    }
}
