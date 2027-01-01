//! Setup answers: everything asked up front, checked before anything is installed.

use arrone_core::{Result, Secret, SecretStore};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const APPS: [&str; 6] = [
    "sonarr",
    "radarr",
    "prowlarr",
    "bazarr",
    "qbittorrent",
    "jellyfin",
];

/// Vault entry for the login shared by the apps.
pub const PASSWORD: &str = "setup.password";

/// Never holds the password: this is written to disk as plain JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Answers {
    pub apps: Vec<String>,
    pub tv_root: String,
    pub movie_root: String,
    pub downloads: String,
    pub username: String,
    pub quality: String,
}

impl Answers {
    /// The root folder chosen for this app.
    pub fn root_for(&self, app: &str) -> Option<String> {
        let path = match app {
            "sonarr" => &self.tv_root,
            "radarr" => &self.movie_root,
            _ => return None,
        };
        Some(path.trim().to_string()).filter(|p| !p.is_empty())
    }
}

/// `None` until setup was saved: the defaults are not the user's choice.
pub fn saved(path: &Path) -> Result<Option<Answers>> {
    path.is_file().then(|| load(path)).transpose()
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            apps: APPS.map(String::from).to_vec(),
            tv_root: r"D:\Arr\data\media\tv".into(),
            movie_root: r"D:\Arr\data\media\movies".into(),
            downloads: r"D:\Arr\data\torrents".into(),
            username: "admin".into(),
            quality: "1080p".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub field: &'static str,
    pub message: String,
}

/// Facts about this PC that the checks need.
pub struct Machine<'a> {
    pub system_folders: &'a [String],
    pub is_network_drive: &'a dyn Fn(char) -> bool,
    /// The port an app would need, if something else already listens on it.
    pub taken_port: &'a dyn Fn(&str) -> Option<u16>,
}

struct Folder {
    /// `d:` or `\\server\share`, lower case.
    volume: String,
    /// Whole path, lower case, ending in `\`.
    full: String,
}

impl Folder {
    fn parse(text: &str, machine: &Machine) -> std::result::Result<Self, &'static str> {
        let path = text.trim().replace('/', r"\").to_lowercase();
        let (volume, rest) = if let Some(unc) = path.strip_prefix(r"\\") {
            let mut parts = unc.splitn(3, '\\');
            match (parts.next(), parts.next()) {
                (Some(server), Some(share))
                    if !server.is_empty() && !share.is_empty() && !["?", "."].contains(&server) =>
                {
                    (
                        format!(r"\\{server}\{share}"),
                        parts.next().unwrap_or("").to_string(),
                    )
                }
                _ => return Err(r"Use \\server\share\folder."),
            }
        } else {
            let mut chars = path.chars();
            match (chars.next(), chars.next(), chars.next()) {
                (Some(letter @ 'a'..='z'), Some(':'), Some('\\')) => {
                    if (machine.is_network_drive)(letter) {
                        return Err(
                            r"Services cannot see mapped drives. Use \\server\share\folder.",
                        );
                    }
                    (format!("{letter}:"), path[3..].to_string())
                }
                _ => return Err(r"Use a full path, such as D:\Arr\data."),
            }
        };
        let rest = rest.trim_end_matches('\\');
        if rest.is_empty() {
            return Err("Choose a folder, not the top of a drive or share.");
        }
        let bad = |part: &str| {
            part.is_empty()
                || part.ends_with(['.', ' '])
                || part.contains(|c: char| c.is_control() || "<>:\"|?*".contains(c))
        };
        if rest.split('\\').any(bad) {
            return Err("The path has a part Windows does not allow.");
        }
        let full = format!(r"{volume}\{rest}\");
        let is_system = machine.system_folders.iter().any(|s| {
            let s = format!(r"{}\", s.to_lowercase().trim_end_matches('\\'));
            full.starts_with(&s)
        });
        if is_system {
            return Err("Windows and program folders cannot hold media.");
        }
        Ok(Self { volume, full })
    }
}

/// `has_saved_password` lets a re-run keep the password by leaving the field empty.
pub fn check(
    answers: &Answers,
    password: &Secret,
    has_saved_password: bool,
    machine: &Machine,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut add = |field, message: &str| {
        problems.push(Problem {
            field,
            message: message.into(),
        })
    };

    if answers.apps.is_empty() || answers.apps.iter().any(|a| !APPS.contains(&a.as_str())) {
        add("apps", "Choose at least one app from the list.");
    }
    for app in &answers.apps {
        if let Some(port) = (machine.taken_port)(app) {
            add(
                "apps",
                &format!("Port {port}, which {app} needs, is used by another program."),
            );
        }
    }
    let name = &answers.username;
    if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c.is_control()) {
        add("username", "Enter a username without spaces.");
    }
    let secret = password.expose();
    if !(secret.is_empty() && has_saved_password) && secret.chars().count() < 8 {
        add("password", "Use at least 8 characters.");
    }
    if !["1080p", "4k"].contains(&answers.quality.as_str()) {
        add("quality", "Choose 1080p or 4K.");
    }

    let mut folders = Vec::new();
    for (field, text) in [
        ("tv_root", &answers.tv_root),
        ("movie_root", &answers.movie_root),
        ("downloads", &answers.downloads),
    ] {
        match Folder::parse(text, machine) {
            Ok(folder) => folders.push((field, folder)),
            Err(message) => add(field, message),
        }
    }
    for (i, (field, folder)) in folders.iter().enumerate() {
        for (_, earlier) in &folders[..i] {
            if folder.full.starts_with(&earlier.full) || earlier.full.starts_with(&folder.full) {
                add(field, "The three folders must not contain each other.");
                break;
            }
        }
        if *field == "downloads" && folders[..i].iter().any(|(_, f)| f.volume != folder.volume) {
            add(
                field,
                "Use the same drive as the media folders, so files are not copied twice.",
            );
        }
    }
    problems
}

pub fn load(file: &Path) -> Result<Answers> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Answers::default()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// Call only after `check` returned nothing.
pub fn save(
    file: &Path,
    answers: &Answers,
    password: &Secret,
    secrets: &dyn SecretStore,
) -> Result<()> {
    if !password.expose().is_empty() {
        secrets.set(PASSWORD, password)?;
    }
    let json = serde_json::to_string_pretty(answers).map_err(|e| e.to_string())?;
    let temp = file.with_extension("tmp");
    std::fs::write(&temp, json)
        .and_then(|()| std::fs::rename(&temp, file))
        .map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn fields(answers: &Answers, password: &str, saved: bool) -> Vec<&'static str> {
        let system = [r"C:\Windows".to_string(), r"C:\Program Files".to_string()];
        let machine = Machine {
            system_folders: &system,
            is_network_drive: &|letter| letter == 'z',
            taken_port: &|_| None,
        };
        check(answers, &Secret::new(password), saved, &machine)
            .into_iter()
            .map(|p| p.field)
            .collect()
    }

    #[test]
    fn defaults_need_only_a_password() {
        let a = Answers::default();
        assert_eq!(fields(&a, "", false), ["password"]);
        assert!(fields(&a, "long enough", false).is_empty());
        assert!(fields(&a, "", true).is_empty());
    }

    #[test]
    fn folder_rules() {
        for bad in [
            "",
            "tv",
            r"D:\",
            r"Z:\tv",
            r"C:\Windows\tv",
            r"c:/program files/x",
            r"D:\Arr\..\tv",
            r"D:\a?b",
            r"\\server",
            r"\\?\C:\tv",
            r"D:\Arr\data\torrents\tv",
            r"d:\arr\DATA\media\movies",
        ] {
            let a = Answers {
                tv_root: bad.into(),
                ..Answers::default()
            };
            assert!(!fields(&a, "long enough", false).is_empty(), "{bad}");
        }
        let other_drive = Answers {
            downloads: r"E:\torrents".into(),
            ..Answers::default()
        };
        assert_eq!(fields(&other_drive, "long enough", false), ["downloads"]);
        let share = Answers {
            tv_root: r"\\nas\media\tv".into(),
            movie_root: r"\\nas\media\movies".into(),
            downloads: r"\\nas\media\torrents".into(),
            ..Answers::default()
        };
        assert!(fields(&share, "long enough", false).is_empty());
    }

    #[test]
    fn saved_file_never_holds_the_password() {
        struct Fake(RefCell<String>);
        impl SecretStore for Fake {
            fn set(&self, _: &str, secret: &Secret) -> Result<()> {
                *self.0.borrow_mut() = secret.expose().into();
                Ok(())
            }
            fn secret(&self, _: &str) -> Result<Option<Secret>> {
                Ok(None)
            }
            fn remove(&self, _: &str) -> Result<()> {
                Ok(())
            }
        }
        let file = std::env::temp_dir().join(format!("arrone-setup-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        assert_eq!(load(&file).unwrap().username, "admin");
        let store = Fake(RefCell::default());
        let answers = Answers {
            username: "marv".into(),
            ..Answers::default()
        };
        save(&file, &answers, &Secret::new("hunter2hunter2"), &store).unwrap();
        save(&file, &answers, &Secret::new(""), &store).unwrap();
        assert_eq!(*store.0.borrow(), "hunter2hunter2");
        assert!(!std::fs::read_to_string(&file).unwrap().contains("hunter2"));
        assert_eq!(load(&file).unwrap().username, "marv");
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn reports_a_port_in_use() {
        let machine = Machine {
            system_folders: &[],
            is_network_drive: &|_| false,
            taken_port: &|app| (app == "sonarr").then_some(8989),
        };
        let found = check(
            &Answers::default(),
            &Secret::new("long enough"),
            false,
            &machine,
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].message.contains("8989"));
    }
}
