//! Wizard commands. Every check happens here, not in the webview.

use arrone_core::{Secret, SecretStore};
use arrone_provision::{Answers, Machine, Problem, PASSWORD};
use serde::Serialize;
use std::path::PathBuf;
use tauri_plugin_dialog::DialogExt;

#[derive(Serialize)]
pub struct Saved {
    answers: Answers,
    has_password: bool,
}

#[cfg(windows)]
pub(crate) fn vault() -> Result<impl SecretStore, String> {
    let db = arrone_platform::data_dir()?.join("arrone.db");
    let store = arrone_store::Store::open(&db)?;
    Ok(arrone_vault::Vault::new(store, arrone_platform::Dpapi))
}

#[cfg(not(windows))]
pub(crate) fn vault() -> Result<arrone_vault::Vault<arrone_store::Store, NoCipher>, String> {
    Err("saving passwords needs Windows".into())
}

#[cfg(not(windows))]
pub(crate) struct NoCipher;

#[cfg(not(windows))]
impl arrone_core::Cipher for NoCipher {
    fn seal(&self, _: &[u8]) -> Result<Vec<u8>, String> {
        Err("needs Windows".into())
    }
    fn open(&self, _: &[u8]) -> Result<Vec<u8>, String> {
        Err("needs Windows".into())
    }
}

fn file() -> Result<PathBuf, String> {
    Ok(arrone_platform::data_dir()?.join("setup.json"))
}

fn has_password() -> Result<bool, String> {
    Ok(vault()?.secret(PASSWORD)?.is_some())
}

/// Only for apps not installed yet: an installed one holds its own port.
fn taken_port(id: &str) -> Option<u16> {
    let app = arrone_servarr::app(id)?;
    if arrone_servarr::default_config(app).exists() {
        return None;
    }
    let busy = ["0.0.0.0", "127.0.0.1"]
        .iter()
        .any(|ip| std::net::TcpListener::bind((*ip, app.port)).is_err());
    busy.then_some(app.port)
}

/// The Windows folder dialog; `None` when the user cancels.
#[tauri::command]
pub async fn pick_folder(window: tauri::Window) -> Option<String> {
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .blocking_pick_folder()?;
    Some(picked.into_path().ok()?.to_string_lossy().into_owned())
}

fn problems(answers: &Answers, password: &Secret) -> Result<Vec<Problem>, String> {
    let system_folders = arrone_platform::system_folders();
    let machine = Machine {
        system_folders: &system_folders,
        is_network_drive: &arrone_platform::is_network_drive,
        taken_port: &taken_port,
    };
    Ok(arrone_provision::check(
        answers,
        password,
        has_password()?,
        &machine,
    ))
}

#[tauri::command]
pub async fn setup_load() -> Result<Saved, String> {
    Ok(Saved {
        answers: arrone_provision::load(&file()?)?,
        has_password: has_password()?,
    })
}

#[tauri::command]
pub async fn setup_check(answers: Answers, password: String) -> Result<Vec<Problem>, String> {
    problems(&answers, &Secret::new(password))
}

/// Checks again: the webview is not trusted to have called `setup_check`.
#[tauri::command]
pub async fn setup_save(answers: Answers, password: String) -> Result<Vec<Problem>, String> {
    let password = Secret::new(password);
    let found = problems(&answers, &password)?;
    if found.is_empty() {
        arrone_provision::save(&file()?, &answers, &password, &vault()?)?;
    }
    Ok(found)
}
