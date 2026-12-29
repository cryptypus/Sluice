//! Runs one command with a time limit and always runs `sluice-rescue`
//! afterwards. It starts the command itself, so it is always there first.
//!
//! sluice-watchdog <seconds> <program> [arguments]
//!
//! Exit code: that of the command, or 124 if the time ran out, or 125 if the
//! rescue failed.

use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(limit), Some(program)) = (args.first().and_then(|s| s.parse::<u64>().ok()), args.get(1)) else {
        eprintln!("sluice-watchdog <seconds> <program> [arguments]");
        return ExitCode::from(2);
    };
    let rescue = std::env::current_exe().expect("own path").with_file_name("sluice-rescue.exe");
    if !rescue.exists() {
        eprintln!("watchdog: {} is missing, so nothing was started", rescue.display());
        return ExitCode::from(125);
    }

    let end = Instant::now() + Duration::from_secs(limit.min(60));
    let mut code = 126;
    match Command::new(program).args(&args[2..]).spawn() {
        Err(e) => eprintln!("watchdog: could not start {program}: {e}"),
        Ok(mut child) => loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    code = status.code().unwrap_or(1) as u8;
                    break;
                }
                _ if Instant::now() >= end => {
                    println!("watchdog: time is up, stopping the test");
                    let _ = child.kill();
                    let _ = child.wait();
                    code = 124;
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        },
    }

    match Command::new(&rescue).arg("--stop-service").output() {
        Ok(out) if out.status.success() => {
            println!("watchdog: {}", String::from_utf8_lossy(&out.stdout).trim());
            ExitCode::from(code)
        }
        Ok(out) => {
            eprintln!("watchdog: rescue failed: {}", String::from_utf8_lossy(&out.stderr).trim());
            ExitCode::from(125)
        }
        Err(e) => {
            eprintln!("watchdog: could not start rescue: {e}");
            ExitCode::from(125)
        }
    }
}
