//! Links the apps to each other. Creates only what is missing and never
//! changes an existing entry, so running it again does nothing.

use crate::{agent, unreadable, App, Config};
use arrone_core::{Check, Level, QBittorrent};
use serde_json::{json, Value};

/// What Prowlarr can feed here, and what needs a download client.
const TARGETS: [&str; 2] = ["sonarr", "radarr"];

type Record<'a> = dyn FnMut(&str, &str) -> Result<(), String> + 'a;

/// One entry that should exist in an app's list.
struct Entry<'a> {
    /// The app that holds the list.
    owner: &'a Config,
    list: String,
    implementation: &'a str,
    name: &'a str,
    fields: Vec<(&'static str, Value)>,
    id: &'static str,
    action: String,
    would: String,
}

/// Without `apply` nothing is written. `record` notes each write before and
/// after it; if the note cannot be written first, nothing is changed.
pub fn wire(
    apply: bool,
    client: Option<&QBittorrent>,
    root: impl Fn(&App) -> Option<String>,
    installed: impl Fn(&App) -> bool,
    read: impl Fn(&App) -> Result<Config, String>,
    mut record: impl FnMut(&str, &str) -> Result<(), String>,
) -> Vec<Check> {
    let mut out = Vec::new();
    let prowlarr = crate::app("prowlarr").expect("a known app");
    let prowlarr = installed(prowlarr)
        .then(|| read(prowlarr).map_err(|e| out.push(unreadable(prowlarr, e))))
        .and_then(Result::ok);
    for target in TARGETS.iter().filter_map(|id| crate::app(id)) {
        if !installed(target) {
            continue;
        }
        let config = match read(target) {
            Ok(config) => config,
            Err(e) => {
                out.push(unreadable(target, e));
                continue;
            }
        };
        if let Some(q) = client {
            out.push(link(
                download_client(target, &config, q),
                apply,
                &mut record,
            ));
        }
        if let Some(path) = root(target) {
            out.push(root_folder(target, &config, &path, apply, &mut record));
        }
        if let Some(p) = &prowlarr {
            out.push(link(application(p, target, &config), apply, &mut record));
        }
    }
    out
}

fn application<'a>(prowlarr: &'a Config, target: &'static App, config: &Config) -> Entry<'a> {
    Entry {
        owner: prowlarr,
        list: format!("{}/api/v1/applications", prowlarr.base_url()),
        implementation: target.name,
        name: target.name,
        fields: vec![
            ("prowlarrUrl", json!(prowlarr.base_url())),
            ("baseUrl", json!(config.base_url())),
            ("apiKey", json!(config.api_key.expose())),
        ],
        id: target.ids.link,
        action: format!("link prowlarr {}", target.id),
        would: format!("would link Prowlarr to {}", config.base_url()),
    }
}

fn download_client<'a>(target: &'static App, config: &'a Config, q: &QBittorrent) -> Entry<'a> {
    Entry {
        owner: config,
        list: format!("{}/api/v3/downloadclient", config.base_url()),
        implementation: "QBittorrent",
        name: "qBittorrent",
        fields: vec![
            ("host", json!("127.0.0.1")),
            ("port", json!(q.port)),
            ("apiKey", json!(q.api_key.expose())),
        ],
        id: target.ids.client,
        action: format!("client {} qbittorrent", target.id),
        would: format!("would add qBittorrent (port {}) to {}", q.port, target.name),
    }
}

enum Outcome {
    /// What is already there, for the user.
    Exists(String),
    Created,
    Missing,
}

struct Plan<'a> {
    id: &'static str,
    action: &'a str,
    would: &'a str,
}

fn link(entry: Entry, apply: bool, record: &mut Record) -> Check {
    let plan = Plan {
        id: entry.id,
        action: &entry.action,
        would: &entry.would,
    };
    step(plan, apply, record, |apply| reconcile(&entry, apply))
}

/// Adds the folder chosen in setup, only to an app that has no root folder.
fn root_folder(
    target: &App,
    config: &Config,
    path: &str,
    apply: bool,
    record: &mut Record,
) -> Check {
    let url = format!("{}/api/v3/rootfolder", config.base_url());
    let first = || -> Result<Option<String>, String> {
        let list = get(config, &url)?;
        let list = list.as_array().ok_or("the reply is not a list")?;
        Ok(list.first().map(|f| {
            f["path"]
                .as_str()
                .unwrap_or("an unknown folder")
                .to_string()
        }))
    };
    let plan = Plan {
        id: target.ids.root,
        action: &format!("root {}", target.id),
        would: &format!("would add the root folder {path} to {}", target.name),
    };
    step(plan, apply, record, |apply| {
        if let Some(at) = first()? {
            return Ok(Outcome::Exists(format!("already has the root folder {at}")));
        }
        if !apply {
            return Ok(Outcome::Missing);
        }
        if !std::path::Path::new(path).is_absolute() {
            return Err(format!("{path} is not a full path"));
        }
        // The app refuses a folder that does not exist.
        std::fs::create_dir_all(path).map_err(|e| format!("cannot create {path}: {e}"))?;
        post(config, &url, &json!({ "path": path }))?;
        first()?.ok_or("the app did not keep the root folder")?;
        Ok(Outcome::Created)
    })
}

/// Previews, and if asked and needed, writes with a note before and after.
fn step(
    plan: Plan,
    apply: bool,
    record: &mut Record,
    run: impl Fn(bool) -> Result<Outcome, String>,
) -> Check {
    let failed = |e: String| {
        Check::problem(
            plan.id,
            Level::Fail,
            "LINK_FAILED",
            e,
            "Check that both apps are healthy with doctor, then try again.",
        )
    };
    let mut result = run(false);
    if apply && matches!(result, Ok(Outcome::Missing)) {
        if let Err(e) = record(plan.action, "running") {
            return failed(format!(
                "nothing changed, the journal cannot be written: {e}"
            ));
        }
        result = run(true);
        // "skipped": someone else added it in the meantime, so it is not ours.
        let state = match result {
            Ok(Outcome::Created) => "committed",
            Ok(_) => "skipped",
            Err(_) => "failed",
        };
        if let Err(e) = record(plan.action, state) {
            tracing::error!(code = "JOURNAL", "{} {state}: {e}", plan.action);
        }
    }
    match result {
        Ok(Outcome::Exists(detail)) => Check::ok(plan.id, detail),
        Ok(Outcome::Created) => Check::ok(plan.id, "linked"),
        Ok(Outcome::Missing) => Check::problem(
            plan.id,
            Level::Warn,
            "NOT_LINKED",
            plan.would,
            "Apply the links (command line: wire --apply).",
        ),
        Err(e) => failed(e),
    }
}

fn reconcile(entry: &Entry, apply: bool) -> Result<Outcome, String> {
    if let Some(at) = existing(entry)? {
        return Ok(Outcome::Exists(format!("already linked to {at}")));
    }
    if !apply {
        return Ok(Outcome::Missing);
    }
    let body = body(get(entry.owner, &format!("{}/schema", entry.list))?, entry)?;
    post(entry.owner, &format!("{}/test", entry.list), &body)?;
    post(entry.owner, &entry.list, &body)?;
    existing(entry)?.ok_or("the app did not keep the new entry")?;
    Ok(Outcome::Created)
}

fn field<'a>(entry: &'a Value, name: &str) -> Option<&'a Value> {
    Some(
        &entry["fields"]
            .as_array()?
            .iter()
            .find(|f| f["name"] == name)?["value"],
    )
}

/// The address of the entry of this kind that the list already has.
fn existing(entry: &Entry) -> Result<Option<String>, String> {
    let list = get(entry.owner, &entry.list)?;
    let list = list.as_array().ok_or("the reply is not a list")?;
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    Ok(list
        .iter()
        .find(|a| a["implementation"] == entry.implementation)
        .map(|a| {
            text(field(a, "baseUrl"))
                .or_else(|| {
                    let (host, port) = (text(field(a, "host"))?, text(field(a, "port"))?);
                    Some(format!("{host}:{port}"))
                })
                .unwrap_or_else(|| "an unknown address".into())
        }))
}

/// The app's own template with the name and our fields filled in.
fn body(schema: Value, entry: &Entry) -> Result<Value, String> {
    let mut body = schema
        .as_array()
        .and_then(|s| {
            s.iter()
                .find(|a| a["implementation"] == entry.implementation)
        })
        .ok_or("the app has no template for this")?
        .clone();
    body["name"] = json!(entry.name);
    // Download clients have this switch; applications do not.
    if body.get("enable").is_some() {
        body["enable"] = json!(true);
    }
    let fields = body["fields"].as_array_mut().ok_or("bad template")?;
    for (name, value) in &entry.fields {
        fields
            .iter_mut()
            .find(|f| f["name"] == *name)
            .ok_or_else(|| format!("this version has no {name} setting; update the app"))?
            ["value"] = value.clone();
    }
    Ok(body)
}

fn get(owner: &Config, url: &str) -> Result<Value, String> {
    agent()
        .get(url)
        .header("X-Api-Key", owner.api_key.expose())
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json()
        .map_err(|e| e.to_string())
}

/// Reports only the app's messages: a failed reply can echo a key that was sent.
fn post(owner: &Config, url: &str, body: &Value) -> Result<(), String> {
    let mut reply = agent()
        .post(url)
        .config()
        .http_status_as_error(false)
        .build()
        .header("X-Api-Key", owner.api_key.expose())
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
        let target = config(8989, "sekret123");
        link(
            application(&prowlarr, sonarr, &target),
            apply,
            &mut |_, _| Ok(()),
        )
    }

    #[test]
    fn adds_the_download_client_with_the_key() {
        let empty = r#"[]"#;
        let schema = r#"[{"implementation":"QBittorrent","enable":false,"fields":[
            {"name":"host"},{"name":"port"},{"name":"apiKey"}]}]"#;
        let added = r#"[{"implementation":"QBittorrent","fields":[
            {"name":"host","value":"127.0.0.1"},{"name":"port","value":8080}]}]"#;
        let port = fake(vec![
            (200, empty),
            (200, empty),
            (200, schema),
            (200, "{}"),
            (201, "{}"),
            (200, added),
            (200, added),
        ]);
        let q = QBittorrent {
            port: 8080,
            api_key: Secret::new("qbt_x"),
        };
        let sonarr = app("sonarr").unwrap();
        let owner = config(port, "k");
        let mut note = |_: &str, _: &str| Ok(());
        let created = link(download_client(sonarr, &owner, &q), true, &mut note);
        assert_eq!(
            (created.id, created.detail.as_str()),
            ("sonarr.qbittorrent", "linked")
        );
        let again = link(download_client(sonarr, &owner, &q), true, &mut note);
        assert_eq!(again.detail, "already linked to 127.0.0.1:8080");
    }

    #[test]
    fn creates_only_what_is_missing() {
        assert_eq!(run(vec![(200, "[]")], false).code, Some("NOT_LINKED"));
        let exists = run(vec![(200, LINKED)], true);
        assert_eq!(exists.detail, "already linked to http://x:1");
        let created = run(
            vec![
                (200, "[]"),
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
        let failed = run(
            vec![(200, "[]"), (200, "[]"), (200, SCHEMA), (400, reply)],
            true,
        );
        assert_eq!(failed.code, Some("LINK_FAILED"));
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
        let only_sonarr = |a: &App| a.id != "radarr";
        let mut notes = Vec::new();
        let done = wire(
            true,
            None,
            |_| None,
            only_sonarr,
            read,
            |action, state| {
                notes.push(format!("{action}: {state}"));
                Ok(())
            },
        );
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
        let refused = wire(
            true,
            None,
            |_| None,
            only_sonarr,
            read,
            |_, _| Err("disk full".into()),
        );
        assert!(refused[0].detail.starts_with("nothing changed"));
    }

    #[test]
    fn adds_a_root_folder_only_when_the_app_has_none() {
        let dir = std::env::temp_dir().join(format!("arrone-root-{}", std::process::id()));
        let path = dir.to_str().unwrap();
        let has = r#"[{"path":"D:\\tv"}]"#;
        let port = fake(vec![
            (200, "[]"),
            (200, "[]"),
            (201, "{}"),
            (200, has),
            (200, has),
        ]);
        let sonarr = app("sonarr").unwrap();
        let owner = config(port, "k");
        let mut note = |_: &str, _: &str| Ok(());
        let added = root_folder(sonarr, &owner, path, true, &mut note);
        assert_eq!(
            (added.id, added.detail.as_str()),
            ("sonarr.rootfolder", "linked")
        );
        assert!(dir.is_dir());
        let again = root_folder(sonarr, &owner, path, true, &mut note);
        assert_eq!(again.detail, r"already has the root folder D:\tv");
        std::fs::remove_dir(dir).unwrap();
    }
}
