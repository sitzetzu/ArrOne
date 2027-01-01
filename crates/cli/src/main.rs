use arrone_core::Level;
use std::process::ExitCode;

const USAGE: &str = "usage: arrone-cli doctor [--json] [--config <sonarr config.xml>]";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != "doctor") {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let mut json = false;
    let mut config = arrone_sonarr::default_config();
    while let Some(arg) = args.next() {
        match (arg.to_str(), arg.to_str() == Some("--config")) {
            (Some("--json"), _) => json = true,
            (_, true) => match args.next() {
                Some(path) => config = path.into(),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    // Doctor must still run when the log folder cannot be written.
    if let Err(e) = arrone_platform::init_logging("cli", arrone_vault::redact) {
        eprintln!("logging is off: {e}");
    }
    let checks = arrone_sonarr::doctor(&config);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&checks).expect("checks serialize")
        );
    } else {
        for c in &checks {
            println!(
                "{:<5} {:<14} {} {}",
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
