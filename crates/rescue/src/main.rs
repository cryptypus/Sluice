//! Gives the internet back: removes every Sluice filter from Windows, without
//! needing the service, the database or the app.

use sluice_platform::wfp;
use std::process::{Command, ExitCode};
use std::time::Duration;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => rescue(false),
        ["--stop-service"] => rescue(true),
        ["--check"] => check(),
        _ => {
            println!("Removes every Sluice filter from Windows.\n");
            println!("sluice-rescue                 remove the filters");
            println!("sluice-rescue --stop-service  stop the service first, so it cannot add them again");
            println!("sluice-rescue --check         only show how many filters there are");
            ExitCode::from(2)
        }
    }
}

fn check() -> ExitCode {
    match wfp::installed_filters() {
        Ok(filters) => {
            println!("{} Sluice filters are active.", filters.len());
            if filters.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(e) => failed(&e),
    }
}

fn rescue(stop_service: bool) -> ExitCode {
    if stop_service {
        stop_the_service();
    }
    match wfp::remove_everything() {
        Ok(n) => {
            println!("Removed {n} Sluice filters. Programs can connect again.");
            ExitCode::SUCCESS
        }
        Err(e) => failed(&e),
    }
}

/// The filters are removed whether or not this works, and a service whose
/// filters were removed does not add them again on its own.
fn stop_the_service() {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let sc = |command: &str| {
        let out = Command::new(format!(r"{system}\System32\sc.exe")).args([command, "Sluice"]).output();
        out.map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned())).unwrap_or_default()
    };
    if !sc("stop").0 {
        return;
    }
    // State 1 is "stopped" in every language.
    let stopped = |text: &str| text.lines().any(|l| l.contains("STATE") && l.contains(": 1"));
    for _ in 0..50 {
        if stopped(&sc("query").1) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn failed(e: &sluice_platform::Error) -> ExitCode {
    eprintln!("{e}");
    if e.is_access_denied() {
        eprintln!("Run this program as administrator.");
    } else {
        eprintln!("Restarting Windows also removes the filters.");
    }
    ExitCode::from(3)
}
