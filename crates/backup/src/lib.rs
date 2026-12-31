//! A backup folder that opens with a passphrase on any PC: the apps' own
//! backup zips and ArrOne's passwords and setup, each encrypted with age.

use arrone_core::{Check, Level, Result, Secret, SecretStore};
use serde_json::{json, Value};
use std::{io::Write, path::Path};

pub const MIN_PASSPHRASE: usize = 12;

/// App id, then the ids of its two checks.
const APPS: [(&str, &str, &str); 3] = [
    ("sonarr", "sonarr.backup", "sonarr.restore"),
    ("radarr", "radarr.backup", "radarr.restore"),
    ("prowlarr", "prowlarr.backup", "prowlarr.restore"),
];
/// Vault entries worth moving. Cached app keys are read again on the new PC.
const SECRETS: [&str; 2] = ["setup.password", "qbittorrent"];
/// Written last: a folder without it is not a finished backup.
const MANIFEST: &str = "manifest.json";

/// One app's own backup zip: its file name and content.
pub type Zip = Result<(String, Vec<u8>)>;

fn seal(passphrase: &Secret, plain: &[u8]) -> Result<Vec<u8>> {
    let key = age::secrecy::SecretString::from(passphrase.expose().to_string());
    age::encrypt(&age::scrypt::Recipient::new(key), plain).map_err(|e| e.to_string())
}

fn open(passphrase: &Secret, sealed: &[u8]) -> Result<Vec<u8>> {
    let key = age::secrecy::SecretString::from(passphrase.expose().to_string());
    age::decrypt(&age::scrypt::Identity::new(key), sealed)
        .map_err(|_| "wrong passphrase or damaged file".into())
}

/// Never replaces a file.
fn write_new(path: &Path, content: &[u8]) -> Result<()> {
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(content))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn failed(id: &'static str, code: &'static str, detail: String) -> Check {
    Check::problem(id, Level::Fail, code, detail, "Fix this and try again.")
}

/// `apps` holds `(id, zip)`. One app failing does not stop the others.
pub fn create(
    dir: &Path,
    passphrase: &Secret,
    store: &dyn SecretStore,
    setup: &Path,
    apps: impl IntoIterator<Item = (&'static str, Zip)>,
) -> Result<Vec<Check>> {
    if passphrase.expose().chars().count() < MIN_PASSPHRASE {
        return Err(format!("use at least {MIN_PASSPHRASE} characters"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create the folder: {e}"))?;
    if dir.join(MANIFEST).exists() {
        return Err("that folder already holds a backup".into());
    }
    let mut secrets = serde_json::Map::new();
    for name in SECRETS {
        if let Some(secret) = store.secret(name)? {
            secrets.insert(name.into(), secret.expose().into());
        }
    }
    let setup = match setup.is_file() {
        true => Value::String(String::from_utf8_lossy(&read(setup)?).into_owned()),
        false => Value::Null,
    };
    let own = json!({ "secrets": secrets, "setup": setup }).to_string();
    write_new(&dir.join("arrone.age"), &seal(passphrase, own.as_bytes())?)?;

    let mut out = vec![Check::ok(
        "arrone.backup",
        format!("saved to {}", dir.display()),
    )];
    let mut saved = serde_json::Map::new();
    for (app, zip) in apps {
        let Some(&(_, id, _)) = APPS.iter().find(|a| a.0 == app) else {
            continue;
        };
        let written = zip.and_then(|(name, content)| {
            write_new(
                &dir.join(format!("{app}.age")),
                &seal(passphrase, &content)?,
            )?;
            Ok(name)
        });
        out.push(match written {
            Ok(name) => {
                saved.insert(app.into(), name.as_str().into());
                Check::ok(id, name)
            }
            Err(e) => failed(id, "BACKUP_FAILED", e),
        });
    }
    let manifest = json!({ "format": 1, "apps": saved }).to_string();
    write_new(&dir.join(MANIFEST), manifest.as_bytes())?;
    Ok(out)
}

/// Puts back ArrOne's passwords and setup where there are none, and decrypts
/// the app zips into `out` for each app's own Restore button.
pub fn restore(
    dir: &Path,
    out: &Path,
    passphrase: &Secret,
    store: &dyn SecretStore,
    setup: &Path,
) -> Result<Vec<Check>> {
    let manifest: Value = serde_json::from_slice(&read(&dir.join(MANIFEST))?)
        .map_err(|_| "the manifest cannot be read")?;
    if manifest["format"] != 1 {
        return Err("this backup is from a newer ArrOne".into());
    }
    // First, so that a wrong passphrase writes nothing.
    let own: Value = serde_json::from_slice(&open(passphrase, &read(&dir.join("arrone.age"))?)?)
        .map_err(|_| "arrone.age cannot be read")?;

    let mut added = 0;
    for name in SECRETS {
        if let Some(value) = own["secrets"][name].as_str() {
            if store.secret(name)?.is_none() {
                store.set(name, &Secret::new(value))?;
                added += 1;
            }
        }
    }
    let mut detail = format!("{added} saved passwords added");
    if let Some(text) = own["setup"].as_str() {
        if setup.exists() {
            detail.push_str("; setup kept as it is");
        } else {
            write_new(setup, text.as_bytes())?;
            detail.push_str("; setup added");
        }
    }
    let mut checks = vec![Check::ok("arrone.restore", detail)];

    std::fs::create_dir_all(out).map_err(|e| format!("cannot create the folder: {e}"))?;
    for (app, _, id) in APPS {
        let Some(name) = manifest["apps"][app].as_str() else {
            continue;
        };
        let written = (|| {
            // The manifest is not encrypted: take only a plain file name from it.
            if !name.ends_with(".zip") || name.contains(['/', '\\', ':']) {
                return Err("the manifest has a bad file name".to_string());
            }
            let zip = open(passphrase, &read(&dir.join(format!("{app}.age")))?)?;
            write_new(&out.join(name), &zip)?;
            Ok(format!(
                "upload {} in the app under System > Backup > Restore",
                out.join(name).display()
            ))
        })();
        checks.push(match written {
            Ok(detail) => Check::ok(id, detail),
            Err(e) => failed(id, "RESTORE_FAILED", e),
        });
    }
    Ok(checks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};

    #[derive(Default)]
    struct Memory(RefCell<HashMap<String, String>>);

    impl SecretStore for Memory {
        fn set(&self, name: &str, secret: &Secret) -> Result<()> {
            self.0
                .borrow_mut()
                .insert(name.into(), secret.expose().into());
            Ok(())
        }
        fn secret(&self, name: &str) -> Result<Option<Secret>> {
            Ok(self.0.borrow().get(name).map(Secret::new))
        }
        fn remove(&self, name: &str) -> Result<()> {
            self.0.borrow_mut().remove(name);
            Ok(())
        }
    }

    #[test]
    fn restores_elsewhere_without_overwriting() {
        let root = std::env::temp_dir().join(format!("arrone-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (dir, out, setup) = (root.join("b"), root.join("out"), root.join("setup.json"));
        std::fs::write(&setup, "{}").unwrap();
        let old = Memory::default();
        old.set("qbittorrent", &Secret::new("sekretkey")).unwrap();
        let pass = Secret::new("correct horse battery");
        let apps = [
            ("sonarr", Ok(("s.zip".to_string(), b"sekretzip".to_vec()))),
            ("radarr", Err("down".to_string())),
        ];
        assert!(create(&dir, &Secret::new("short"), &old, &setup, []).is_err());
        let made = create(&dir, &pass, &old, &setup, apps).unwrap();
        assert_eq!(made[2].code, Some("BACKUP_FAILED"));
        assert!(create(&dir, &pass, &old, &setup, []).is_err());
        for file in ["arrone.age", "sonarr.age", "manifest.json"] {
            let raw = std::fs::read(dir.join(file)).unwrap();
            assert!(!String::from_utf8_lossy(&raw).contains("sekret"), "{file}");
        }

        std::fs::remove_file(&setup).unwrap();
        let new = Memory::default();
        let wrong = Secret::new("wrong passphrase!");
        assert!(restore(&dir, &out, &wrong, &new, &setup).is_err());
        assert!(!setup.exists() && !out.exists() && new.0.borrow().is_empty());

        let done = restore(&dir, &out, &pass, &new, &setup).unwrap();
        assert_eq!(done.len(), 2);
        assert_eq!(std::fs::read(out.join("s.zip")).unwrap(), b"sekretzip");
        assert_eq!(new.0.borrow()["qbittorrent"], "sekretkey");
        new.set("qbittorrent", &Secret::new("newer")).unwrap();
        restore(&dir, &root.join("again"), &pass, &new, &setup).unwrap();
        assert_eq!(new.0.borrow()["qbittorrent"], "newer");
        std::fs::remove_dir_all(root).unwrap();
    }
}
