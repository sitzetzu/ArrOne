//! Links Prowlarr to the apps it feeds. Creates only what is missing and never
//! changes an existing entry, so running it again does nothing.

use crate::{agent, unreadable, App, Config};
use arrone_core::{Check, Level};
use serde_json::{json, Value};

/// What Prowlarr can feed here.
const TARGETS: [&str; 2] = ["sonarr", "radarr"];

/// Without `apply` nothing is written; the result says what would change.
fn link(prowlarr: &Config, target: &'static App, config: &Config, apply: bool) -> Check {
    let id = target.ids.link;
    match run(prowlarr, target, config, apply) {
        Ok(Outcome::Exists(url)) => Check::ok(id, format!("already linked to {url}")),
        Ok(Outcome::Created) => Check::ok(id, "linked"),
        Ok(Outcome::Missing) => Check::problem(
            id,
            Level::Warn,
            "PROWLARR_NOT_LINKED",
            format!("would link Prowlarr to {}", config.base_url()),
            "Apply the links (command line: wire --apply).",
        ),
        Err(e) => Check::problem(
            id,
            Level::Fail,
            "PROWLARR_LINK_FAILED",
            e,
            "Check that both apps are healthy with doctor, then run wire again.",
        ),
    }
}

/// Links every installed target. `record` notes each write before and after it;
/// if the note cannot be written first, nothing is changed.
pub fn wire(
    apply: bool,
    installed: impl Fn(&App) -> bool,
    read: impl Fn(&App) -> Result<Config, String>,
    mut record: impl FnMut(&str, &str) -> Result<(), String>,
) -> Vec<Check> {
    let prowlarr = crate::app("prowlarr").expect("a known app");
    let prowlarr = match read(prowlarr) {
        Ok(config) => config,
        Err(e) => return vec![unreadable(prowlarr, e)],
    };
    TARGETS
        .iter()
        .filter_map(|id| crate::app(id))
        .filter(|target| installed(target))
        .map(|target| {
            let config = match read(target) {
                Ok(config) => config,
                Err(e) => return unreadable(target, e),
            };
            let found = link(&prowlarr, target, &config, false);
            if !apply || found.code != Some("PROWLARR_NOT_LINKED") {
                return found;
            }
            let action = format!("link prowlarr {}", target.id);
            if let Err(e) = record(&action, "running") {
                return Check::problem(
                    target.ids.link,
                    Level::Fail,
                    "PROWLARR_LINK_FAILED",
                    format!("nothing changed, the journal cannot be written: {e}"),
                    "Check that %LOCALAPPDATA%\\ArrOne can be written, then run wire again.",
                );
            }
            let done = link(&prowlarr, target, &config, true);
            // "skipped": someone else linked it in the meantime, so it is not ours.
            let state = match (done.level, done.detail.as_str()) {
                (Level::Ok, "linked") => "committed",
                (Level::Ok, _) => "skipped",
                _ => "failed",
            };
            if let Err(e) = record(&action, state) {
                tracing::error!(code = "JOURNAL", "{action} {state}: {e}");
            }
            done
        })
        .collect()
}

enum Outcome {
    Exists(String),
    Created,
    Missing,
}

fn run(prowlarr: &Config, target: &App, config: &Config, apply: bool) -> Result<Outcome, String> {
    let base = format!("{}/api/v1/applications", prowlarr.base_url());
    if let Some(url) = existing(prowlarr, &base, target)? {
        return Ok(Outcome::Exists(url));
    }
    if !apply {
        return Ok(Outcome::Missing);
    }
    let body = body(
        get(prowlarr, &format!("{base}/schema"))?,
        prowlarr,
        target,
        config,
    )?;
    post(prowlarr, &format!("{base}/test"), &body)?;
    post(prowlarr, &base, &body)?;
    existing(prowlarr, &base, target)?.ok_or("Prowlarr did not keep the new entry")?;
    Ok(Outcome::Created)
}

fn field<'a>(entry: &'a Value, name: &str) -> Option<&'a str> {
    entry["fields"]
        .as_array()?
        .iter()
        .find(|f| f["name"] == name)?["value"]
        .as_str()
}

/// The address of the entry Prowlarr already has for this kind of app.
fn existing(prowlarr: &Config, base: &str, target: &App) -> Result<Option<String>, String> {
    let list = get(prowlarr, base)?;
    let list = list
        .as_array()
        .ok_or("the application list is not a list")?;
    Ok(list
        .iter()
        .find(|a| a["implementation"] == target.name)
        .map(|a| field(a, "baseUrl").unwrap_or("an unknown address").into()))
}

/// Prowlarr's own template with the name and three fields filled in.
fn body(schema: Value, prowlarr: &Config, target: &App, config: &Config) -> Result<Value, String> {
    let mut body = schema
        .as_array()
        .and_then(|s| s.iter().find(|a| a["implementation"] == target.name))
        .ok_or("Prowlarr has no template for this app")?
        .clone();
    body["name"] = json!(target.name);
    let fields = body["fields"].as_array_mut().ok_or("bad template")?;
    for (name, value) in [
        ("prowlarrUrl", prowlarr.base_url()),
        ("baseUrl", config.base_url()),
        ("apiKey", config.api_key.expose().to_string()),
    ] {
        fields
            .iter_mut()
            .find(|f| f["name"] == name)
            .ok_or("bad template")?["value"] = json!(value);
    }
    Ok(body)
}

fn get(prowlarr: &Config, url: &str) -> Result<Value, String> {
    agent()
        .get(url)
        .header("X-Api-Key", prowlarr.api_key.expose())
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json()
        .map_err(|e| e.to_string())
}

/// Reports only Prowlarr's messages: a failed reply can echo the key that was sent.
fn post(prowlarr: &Config, url: &str, body: &Value) -> Result<(), String> {
    let mut reply = agent()
        .post(url)
        .config()
        .http_status_as_error(false)
        .build()
        .header("X-Api-Key", prowlarr.api_key.expose())
        .send_json(body)
        .map_err(|e| e.to_string())?;
    if reply.status().is_success() {
        return Ok(());
    }
    let errors: Value = reply.body_mut().read_json().unwrap_or_default();
    let messages: Vec<_> = errors
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["errorMessage"].as_str())
        .collect();
    Err(format!("HTTP {} {}", reply.status(), messages.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app, tests::fake};
    use arrone_core::Secret;

    fn config(port: u16, key: &str) -> Config {
        Config {
            api_key: Secret::new(key),
            port,
            bind: "127.0.0.1".into(),
            url_base: String::new(),
            auth_method: "Forms".into(),
        }
    }

    const SCHEMA: &str = r#"[{"implementation":"Sonarr","syncLevel":"fullSync","fields":[
        {"name":"prowlarrUrl"},{"name":"baseUrl"},{"name":"apiKey"}]}]"#;
    const LINKED: &str =
        r#"[{"implementation":"Sonarr","fields":[{"name":"baseUrl","value":"http://x:1"}]}]"#;

    /// The fake server stops after the listed replies, so an extra request fails.
    fn run(replies: Vec<(u16, &'static str)>, apply: bool) -> Check {
        let prowlarr = config(fake(replies), "p");
        let sonarr = app("sonarr").unwrap();
        link(&prowlarr, sonarr, &config(8989, "sekret123"), apply)
    }

    #[test]
    fn creates_only_what_is_missing() {
        assert_eq!(
            run(vec![(200, "[]")], false).code,
            Some("PROWLARR_NOT_LINKED")
        );
        let exists = run(vec![(200, LINKED)], true);
        assert_eq!(exists.detail, "already linked to http://x:1");
        let created = run(
            vec![
                (200, "[]"),
                (200, SCHEMA),
                (200, "{}"),
                (201, "{}"),
                (200, LINKED),
            ],
            true,
        );
        assert_eq!(
            (created.level, created.detail.as_str()),
            (Level::Ok, "linked")
        );
    }

    #[test]
    fn a_failed_test_writes_nothing_and_hides_the_key() {
        let reply = r#"[{"errorMessage":"Unable to connect","attemptedValue":"sekret123"}]"#;
        let failed = run(vec![(200, "[]"), (200, SCHEMA), (400, reply)], true);
        assert_eq!(failed.code, Some("PROWLARR_LINK_FAILED"));
        assert!(failed.detail.contains("Unable to connect"));
        assert!(!format!("{failed:?}").contains("sekret123"));
    }

    #[test]
    fn journals_each_write_and_writes_nothing_without_a_journal() {
        let replies = vec![
            (200, "[]"),
            (200, "[]"),
            (200, SCHEMA),
            (200, "{}"),
            (201, "{}"),
            (200, LINKED),
        ];
        let port = fake(replies);
        let read = move |a: &App| Ok(config(if a.id == "prowlarr" { port } else { 8989 }, "k"));
        let only_sonarr = |a: &App| a.id == "sonarr";
        let mut notes = Vec::new();
        let done = wire(true, only_sonarr, read, |action, state| {
            notes.push(format!("{action}: {state}"));
            Ok(())
        });
        assert_eq!(done[0].detail, "linked");
        assert_eq!(
            notes,
            [
                "link prowlarr sonarr: running",
                "link prowlarr sonarr: committed"
            ]
        );

        // One reply only: any write after the failed note would fail differently.
        let port = fake(vec![(200, "[]")]);
        let read = move |a: &App| Ok(config(if a.id == "prowlarr" { port } else { 8989 }, "k"));
        let refused = wire(true, only_sonarr, read, |_, _| Err("disk full".into()));
        assert!(refused[0].detail.starts_with("nothing changed"));
    }
}
