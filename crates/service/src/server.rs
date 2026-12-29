//! Answers clients on the pipe. Every client is untrusted.

use crate::log;
use crate::state::{Shared, failure};
use sluice_ipc::{Envelope, FailureKind, Reply, Request, Response, wire};
use sluice_platform::{Result, process, system};
use sluice_platform::pipe::{Client, Listener, Pipe, Signal};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One user cannot take all connections away from the others.
const MAX_PER_USER: usize = 24;
const MAX_TOTAL: usize = 96;
/// A client that says nothing for this long is disconnected.
const IDLE: Duration = Duration::from_secs(120);

type Open = Arc<Mutex<HashMap<String, usize>>>;

/// Serves until `stop` is set.
pub fn serve(name: &str, shared: Arc<Shared>, stop: Signal) -> Result<()> {
    let mut listener = Listener::new(name)?;
    let open: Open = Default::default();
    loop {
        let pipe = match listener.accept(&stop) {
            Ok(None) => return Ok(()),
            Ok(Some(pipe)) => pipe,
            Err(e) => {
                log::write(format!("A client could not connect: {e}"));
                if stop.wait(Duration::from_millis(200)) {
                    return Ok(());
                }
                continue;
            }
        };
        let (shared, open, connected) = (shared.clone(), open.clone(), process::ticks());
        let spawned = std::thread::Builder::new().name("client".into()).stack_size(512 * 1024).spawn(move || {
            // Windows identifies a client only after it has sent something.
            let _ = client(&pipe, &shared, &open, connected);
        });
        if let Err(e) = spawned {
            log::write(format!("Could not start a thread for a client: {e}"));
        }
    }
}

struct Slot {
    open: Open,
    sid: String,
}

impl Slot {
    fn take(open: &Open, sid: &str) -> Option<Self> {
        let mut map = open.lock().unwrap_or_else(|e| e.into_inner());
        let total: usize = map.values().sum();
        let mine = map.entry(sid.to_owned()).or_default();
        if *mine >= MAX_PER_USER || total >= MAX_TOTAL {
            return None;
        }
        *mine += 1;
        Some(Slot { open: open.clone(), sid: sid.to_owned() })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut map = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = map.get_mut(&self.sid) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.sid);
            }
        }
    }
}

/// Our app, beside this service in a folder that only administrators can
/// change. So nobody else can put another program in its place.
fn our_app() -> Option<String> {
    let folder = std::env::current_exe().ok()?.parent()?.to_owned();
    // Tests run the app from an ordinary folder.
    (cfg!(feature = "dev") || system::is_protected(&folder)).then(|| folder.join("sluice-app.exe").to_str().map(str::to_owned))?
}

fn client(pipe: &Pipe, shared: &Shared, open: &Open, connected: u64) -> Result<()> {
    // The first message must come soon, so silent clients cannot pile up.
    let Some(mut body) = wire::read(pipe, wire::MAX_REQUEST, Some(Duration::from_secs(5)))? else { return Ok(()) };
    let who = pipe.client()?;
    let is_our_app = our_app().is_some_and(|app| process::runs(who.pid, &app, connected));
    let Some(_slot) = Slot::take(open, &who.sid) else {
        let result = Err(failure(FailureKind::Internal, "Too many programs are connected to the service. Close some and try again."));
        return send(pipe, &Response { id: 0, result });
    };
    loop {
        let response = answer(&body, &who, is_our_app, shared);
        send(pipe, &response)?;
        match wire::read(pipe, wire::MAX_REQUEST, Some(IDLE)) {
            Ok(Some(next)) => body = next,
            Ok(None) => return Ok(()),
            Err(e) => {
                if !e.is_timeout() {
                    let result = Err(failure(FailureKind::Invalid, e.to_string()));
                    let _ = send(pipe, &Response { id: 0, result });
                }
                return Err(e);
            }
        }
    }
}

fn send(pipe: &Pipe, response: &Response) -> Result<()> {
    wire::write(pipe, &serde_json::to_vec(response).expect("plain data"))
}

fn answer(body: &[u8], who: &Client, is_our_app: bool, shared: &Shared) -> Response {
    let Envelope { id, request, .. } = match wire::decode_request(body) {
        Ok(e) => e,
        Err((id, refusal)) => return Response { id, result: Err(refusal) },
    };
    let result = catch_unwind(AssertUnwindSafe(|| match request {
        Request::Wait { seen, timeout_ms } => {
            Ok(Reply::Changed(shared.wait(seen, Duration::from_millis(u64::from(timeout_ms.min(60_000))))))
        }
        Request::Connections {} => shared.connections(),
        other => {
            let mut state = shared.lock();
            let rights = state.rights(who.admin, is_our_app);
            state.handle(rights, other)
        }
    }))
    .unwrap_or_else(|_| Err(failure(FailureKind::Internal, "The service made an error with this request. Its log has details.")));
    Response { id, result }
}
