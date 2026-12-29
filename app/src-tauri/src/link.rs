//! The connection to the service, and changes that need an administrator.

use crate::{Answer, problem};
use sluice_ipc::{Client, Failure, FailureKind, Reply, Request, SERVICE_NAME};
use sluice_platform::elevate;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The service hangs up on silent clients. Do so earlier ourselves, so that a
/// request never gets lost on a connection that is about to close.
const IDLE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Link {
    client: Mutex<Option<(Client, Instant)>>,
}

impl Link {
    pub fn call(&self, request: Request) -> Answer<Reply> {
        let mut slot = self.client.lock().unwrap_or_else(|e| e.into_inner());
        let mut client = match slot.take() {
            Some((client, used)) if used.elapsed() < IDLE => client,
            _ => Client::connect()?,
        };
        let result = client.call(request);
        if !matches!(&result, Err(f) if f.kind == FailureKind::Unreachable) {
            *slot = Some((client, Instant::now()));
        }
        result
    }

    /// Starts the service, or starts it again. Asks for an administrator only
    /// if the service or Windows insists.
    pub fn restart_service(&self) -> Answer<()> {
        let state = || sluice_ipc::client::service_state(SERVICE_NAME);
        if state() == Some(true) {
            if self.call(Request::Restart {}).is_err() {
                return elevated(&["service", "restart"]);
            }
            let end = Instant::now() + Duration::from_secs(15);
            while state() == Some(true) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        // If this app ends right now, Windows starts the service by itself.
        if sluice_ipc::client::start_service(SERVICE_NAME, Duration::from_secs(10)) { Ok(()) } else { elevated(&["service", "start"]) }
    }
}

pub fn approve(request: &Request) -> Answer<()> {
    let json = serde_json::to_vec(request).map_err(problem)?;
    let hex: String = json.iter().map(|b| format!("{b:02x}")).collect();
    if hex.len() > 30_000 {
        return Err(problem("This change is too large to be approved here. Use the command line as administrator."));
    }
    elevated(&["approve", &hex])
}

/// Runs our command line tool after the Windows prompt.
pub fn elevated(arguments: &[&str]) -> Answer<()> {
    let me = std::env::current_exe().map_err(problem)?;
    let tool = me.with_file_name("sluice.exe");
    let tool = tool.to_str().filter(|_| tool.exists()).ok_or_else(|| problem("sluice.exe is missing. Install Sluice again."))?;
    match elevate::run(tool, arguments).map_err(problem)? {
        Some(0) => Ok(()),
        None => Err(Failure { kind: FailureKind::NeedsAdmin, message: "Nothing was changed, because the approval was cancelled.".into() }),
        Some(4) => Err(Failure { kind: FailureKind::Unreachable, message: "Nothing was changed, because the service is not running.".into() }),
        Some(_) => Err(problem("Nothing was changed. The service refused it; its log in Settings has the reason.")),
    }
}

#[derive(serde::Serialize)]
pub struct ServiceState {
    pub installed: bool,
    pub running: bool,
    pub last_error: Option<String>,
}

pub fn service_state() -> Answer<ServiceState> {
    let state = sluice_ipc::client::service_state(SERVICE_NAME);
    let folder = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    Ok(ServiceState {
        installed: state.is_some(),
        running: state == Some(true),
        last_error: std::fs::read_to_string(format!(r"{folder}\Sluice\status\last-error.txt")).ok(),
    })
}
