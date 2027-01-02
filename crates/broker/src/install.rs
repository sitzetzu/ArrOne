//! Installs an app: the Servarr apps from their latest GitHub release,
//! qBittorrent, Jellyfin and Bazarr from pinned releases. The caller only names the app: address,
//! file and arguments are all decided here.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};

/// The installer in a release: its name, address and SHA-256.
#[derive(Debug, PartialEq)]
struct Asset {
    name: String,
    url: String,
    sha256: String,
}

fn asset(app: &str, release: &Value) -> Result<Asset, String> {
    let ours = format!("https://github.com/{app}/{app}/releases/download/");
    release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|a| {
            let name = a["name"].as_str()?;
            let url = a["browser_download_url"].as_str()?;
            let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?;
            let plain = name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
            (plain
                && name.starts_with(&format!("{app}."))
                && name.ends_with("x64-installer.exe")
                && url.starts_with(&ours))
            .then(|| Asset {
                name: name.into(),
                url: url.into(),
                sha256: sha256.to_lowercase(),
            })
        })
        .ok_or_else(|| format!("the latest {app} release has no installer with a checksum"))
}

/// Copies to `file` and fails unless the content has the expected SHA-256.
fn save_checked(mut from: impl Read, file: &Path, sha256: &str) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let mut out = std::fs::File::create(file).map_err(text)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let n = from.read(&mut buf).map_err(text)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(text)?;
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != sha256 {
        drop(out);
        let _ = std::fs::remove_file(file);
        return Err("the download does not match its checksum".into());
    }
    Ok(())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .user_agent("ArrOne")
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .into()
}

/// `staging` must be writable by administrators only.
fn fetch_and_run(
    app: &str,
    asset: &Asset,
    staging: &Path,
    run: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let text = |e: ureq::Error| format!("cannot download {app}: {e}");
    std::fs::create_dir_all(staging).map_err(|e| e.to_string())?;
    let file = staging.join(&asset.name);
    let mut reply = agent().get(&asset.url).call().map_err(text)?;
    save_checked(reply.body_mut().as_reader(), &file, &asset.sha256)?;
    let done = run(&file);
    let _ = std::fs::remove_file(&file);
    done
}

pub fn install(
    app: &str,
    staging: &Path,
    run: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let text = |e: ureq::Error| format!("cannot download {app}: {e}");
    let release: Value = agent()
        .get(format!(
            "https://api.github.com/repos/{app}/{app}/releases/latest"
        ))
        .call()
        .map_err(text)?
        .body_mut()
        .read_json()
        .map_err(text)?;
    fetch_and_run(app, &asset(app, &release)?, staging, run)
}

/// qBittorrent publishes no machine readable checksum, so the version and the
/// SHA-256 from qbittorrent.org/download are pinned.
/// shortcut: a new release needs a new ArrOne, until there is a signed catalog.
pub fn install_qbittorrent(
    staging: &Path,
    run: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let asset = Asset {
        name: "qbittorrent_5.3.2_x64_setup.exe".into(),
        url: "https://sourceforge.net/projects/qbittorrent/files/qbittorrent-win32/\
              qbittorrent-5.3.2/qbittorrent_5.3.2_x64_setup.exe/download"
            .into(),
        sha256: "be11da32eeaedba833c0c05a01f763f0528c41afd020addfdf0f5c9b8d2f0984".into(),
    };
    fetch_and_run("qBittorrent", &asset, staging, run)
}

/// Pinned for the same reason. Jellyfin publishes no checksum at all: this one
/// is of the file repo.jellyfin.org served on 2027-01-02.
pub fn install_jellyfin(
    staging: &Path,
    run: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let asset = Asset {
        name: "jellyfin_12.4_windows-x64.exe".into(),
        url: "https://repo.jellyfin.org/files/server/windows/stable/v12.4/amd64/\
              jellyfin_12.4_windows-x64.exe"
            .into(),
        sha256: "52085ad1156450146ffdbda16c783683218bfcf9a6fa70b8232c7b6a36b4a9c6".into(),
    };
    fetch_and_run("Jellyfin", &asset, staging, run)
}

/// The zip and checksum that winget's `Morpheus.Bazarr` 1.17 uses. It holds the
/// installer; Bazarr updates itself afterwards.
pub fn install_bazarr(
    staging: &Path,
    run: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let asset = Asset {
        name: "bazarr.zip".into(),
        url: "https://github.com/bazarr/bazarr.github.io/releases/download/v1.17/bazarr.zip".into(),
        sha256: "8c2737c492ddfcf9c28ecb8895e3145f9b42f13916ae1bc539151d9faea06373".into(),
    };
    fetch_and_run("Bazarr", &asset, staging, run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_only_our_installer_with_a_checksum() {
        let good = json!({"name": "Sonarr.main.4.win-x64-installer.exe", "digest": "sha256:AB",
            "browser_download_url": "https://github.com/Sonarr/Sonarr/releases/download/v4/s.exe"});
        let release = |change: (&str, &str)| {
            let mut a = good.clone();
            a[change.0] = change.1.into();
            json!({ "assets": [a] })
        };
        let found = asset("Sonarr", &json!({ "assets": [good] })).unwrap();
        assert_eq!(found.sha256, "ab");
        for bad in [
            ("digest", ""),
            ("browser_download_url", "https://example.com/s.exe"),
            ("name", "..\\Sonarr.x64-installer.exe"),
            ("name", "Sonarr.main.4.win-x64.zip"),
        ] {
            assert!(asset("Sonarr", &release(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_wrong_checksum_leaves_no_file() {
        let file = std::env::temp_dir().join(format!("arrone-sum-{}", std::process::id()));
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(save_checked(&b"abd"[..], &file, abc).is_err());
        assert!(!file.exists());
        save_checked(&b"abc"[..], &file, abc).unwrap();
        std::fs::remove_file(file).unwrap();
    }
}
