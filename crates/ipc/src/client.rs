use crate::messages::*;
use crate::{PIPE_NAME, PROTOCOL, SERVICE_NAME, wire};
use sluice_platform::pipe::Pipe;
use std::time::{Duration, Instant};
use windows_service::service::{ServiceAccess, ServiceState};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

/// A connection to the service.
pub struct Client {
    pipe: Pipe,
    next_id: u64,
}

fn unreachable(message: impl ToString) -> Failure {
    Failure { kind: FailureKind::Unreachable, message: message.to_string() }
}

/// Process id of the installed service, from the service manager.
fn service_pid() -> Option<u32> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).ok()?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS).ok()?;
    service.query_status().ok()?.process_id
}

/// None if the service is not installed, otherwise whether it runs.
pub fn service_state(name: &str) -> Option<bool> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).ok()?;
    let status = manager.open_service(name, ServiceAccess::QUERY_STATUS).ok()?.query_status().ok()?;
    Some(status.current_state == ServiceState::Running)
}

/// Starts the installed service, without administrator rights if Windows lets
/// us, and waits until it runs. False if that did not work.
pub fn start_service(name: &str, wait: Duration) -> bool {
    let end = Instant::now() + wait;
    loop {
        let started = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
            .and_then(|m| m.open_service(name, ServiceAccess::START))
            .and_then(|s| s.start::<&str>(&[]));
        // Windows may have started it a moment before us.
        for _ in 0..20 {
            if service_state(name) == Some(true) {
                return true;
            }
            if started.is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let denied = matches!(&started, Err(windows_service::Error::Winapi(e)) if e.raw_os_error() == Some(5));
        if denied || Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Another pipe name for tests, only in builds with the `dev` feature.
fn dev_pipe() -> Option<String> {
    if cfg!(feature = "dev") { std::env::var("SLUICE_DEV_PIPE").ok() } else { None }
}

impl Client {
    /// Connects and makes sure that the other side is our service: Windows
    /// knows which process serves the pipe and which process the service is.
    pub fn connect() -> Result<Self, Failure> {
        let dev = dev_pipe();
        let pipe = Pipe::connect(dev.as_deref().unwrap_or(PIPE_NAME), Duration::from_secs(2)).map_err(|e| {
            if e.is_not_found() { unreachable("The Sluice service is not running.") } else { unreachable(e) }
        })?;
        if dev.is_none() && service_pid() != pipe.server_pid().ok() {
            return Err(unreachable("Another program answers in place of the Sluice service. Nothing was sent to it."));
        }
        Ok(Client { pipe, next_id: 1 })
    }

    pub fn call(&mut self, request: Request) -> Result<Reply, Failure> {
        // Waiting for changes takes as long as the caller asked for.
        let extra = match request {
            Request::Wait { timeout_ms, .. } => u64::from(timeout_ms),
            _ => 0,
        };
        let id = self.next_id;
        self.next_id += 1;
        let body = serde_json::to_vec(&Envelope { v: PROTOCOL, id, request }).map_err(unreachable)?;
        wire::write(&self.pipe, &body).map_err(unreachable)?;
        let answer = wire::read(&self.pipe, wire::MAX_RESPONSE, Some(Duration::from_millis(30_000 + extra)))
            .map_err(unreachable)?
            .ok_or_else(|| unreachable("The service closed the connection."))?;
        let response: Response = serde_json::from_slice(&answer).map_err(unreachable)?;
        if response.id != id && response.id != 0 {
            return Err(unreachable("The service gave an answer to another question."));
        }
        response.result
    }
}
