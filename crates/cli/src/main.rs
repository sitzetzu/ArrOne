use arrone_core::Level;
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str =
    "usage: arrone-cli doctor [--json] [--app sonarr|radarr|prowlarr [--config <config.xml>]]";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != "doctor") {
        return usage();
    }
    let mut json = false;
    let mut only = None;
    let mut config = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--app") => {
                only = args
                    .next()
                    .and_then(|a| a.to_str().and_then(arrone_servarr::app));
                if only.is_none() {
                    return usage();
                }
            }
            Some("--config") => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    // A config file belongs to one app.
    if config.is_some() && only.is_none() {
        return usage();
    }

    // Doctor must still run when the log folder cannot be written.
    if let Err(e) = arrone_platform::init_logging("cli", arrone_vault::redact) {
        eprintln!("logging is off: {e}");
    }
    let checks: Vec<_> = arrone_servarr::APPS
        .iter()
        .filter(|a| only.is_none_or(|o| o.id == a.id))
        .flat_map(|a| arrone_servarr::doctor(a, config.as_deref()))
        .collect();
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&checks).expect("checks serialize")
        );
    } else {
        for c in &checks {
            println!(
                "{:<5} {:<16} {} {}",
                format!("{:?}", c.level).to_uppercase(),
                c.id,
                c.code.unwrap_or(""),
                c.detail
            );
            if let Some(next) = c.next {
                println!("      next: {next}");
            }
        }
    }
    if checks.iter().any(|c| c.level == Level::Fail) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
