//! Clients that misbehave, on the real pipe.

use sluice_core::Mode;
use sluice_ipc::*;
use sluice_platform::pipe::{Admin, Pipe, Signal};
use sluice_service::server::serve;
use sluice_service::state::{Shared, State};
use sluice_storage::Database;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);

struct Server {
    name: String,
    stop: Signal,
    shared: Arc<Shared>,
}

impl Server {
    fn start(name: &str) -> Self {
        let name = format!(r"\\.\pipe\sluice-test-{name}-{}", std::process::id());
        let shared = Arc::new(Shared::new(State::new(Database::in_memory().unwrap(), None, None).unwrap()));
        let stop = Signal::new().unwrap();
        let (n, s, st) = (name.clone(), shared.clone(), stop.clone());
        std::thread::spawn(move || serve(&n, s, st).unwrap());
        let server = Server { name, stop, shared };
        while Pipe::connect(&server.name, SECOND).is_err() {
            std::thread::sleep(Duration::from_millis(5));
        }
        server
    }

    fn connect(&self) -> Pipe {
        Pipe::connect(&self.name, SECOND).unwrap()
    }

    fn mode(&self) -> Mode {
        let Reply::Status(s) = self.shared.lock().handle(Admin::No, Request::Status {}).unwrap() else { panic!() };
        s.mode
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.set();
    }
}

fn send(p: &Pipe, body: &[u8]) -> Option<Response> {
    wire::write(p, body).ok()?;
    let answer = wire::read(p, wire::MAX_RESPONSE, Some(5 * SECOND)).ok()??;
    Some(serde_json::from_slice(&answer).unwrap())
}

const STATUS: &[u8] = br#"{"v":1,"id":9,"request":{"cmd":"status","args":{}}}"#;

fn works(p: &Pipe) -> bool {
    send(p, STATUS).is_some_and(|r| r.id == 9 && matches!(r.result, Ok(Reply::Status(_))))
}

#[test]
fn malformed_messages_change_nothing_and_do_not_stop_the_service() {
    let server = Server::start("malformed");
    let p = server.connect();
    for bad in [
        &b"{"[..],
        b"null",
        b"\xff\xfe\x00",
        br#"{"v":1,"id":1,"request":{"cmd":"set_mode","args":{"mode":"off","x":1}}}"#,
        br#"{"v":7,"id":1,"request":{"cmd":"set_mode","args":{"mode":"off"}}}"#,
        "[".repeat(100_000).as_bytes(),
    ] {
        let r = send(&p, bad).expect("an answer");
        assert!(r.result.is_err());
        assert!(works(&p), "the same connection goes on");
    }

    // Lengths that lie.
    for head in [0u32, u32::MAX, wire::MAX_REQUEST as u32 + 1] {
        let p = server.connect();
        p.write_all(&head.to_le_bytes(), SECOND).unwrap();
        let mut buf = [0u8; 4096];
        let started = Instant::now();
        while p.read(&mut buf, Some(3 * SECOND)).is_ok_and(|n| n > 0) {}
        assert!(started.elapsed() < 2 * SECOND, "refused at once");
    }

    // Random bytes, on many connections.
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    for _ in 0..200 {
        let p = server.connect();
        let junk: Vec<u8> = (0..64)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let _ = p.write_all(&junk, SECOND);
    }
    assert!(works(&server.connect()));
    assert_eq!(server.mode(), Mode::BlockChosen);
}

#[test]
fn an_unfinished_message_is_dropped_after_its_time() {
    let server = Server::start("unfinished");
    let p = server.connect();
    p.write_all(&[50, 0, 0, 0, b'{'], SECOND).unwrap();
    let started = Instant::now();
    while p.read(&mut [0; 512], Some(10 * SECOND)).is_ok_and(|n| n > 0) {}
    assert!(started.elapsed() < 8 * SECOND);
    assert!(works(&server.connect()));
}

#[test]
fn one_user_cannot_take_every_connection() {
    let server = Server::start("limit");
    let held: Vec<Pipe> = (0..24).map(|_| server.connect()).collect();
    assert!(held.iter().all(works));
    let refused = send(&server.connect(), STATUS).unwrap();
    assert!(refused.result.unwrap_err().message.contains("Too many"));
    drop(held);
    std::thread::sleep(Duration::from_millis(200));
    assert!(works(&server.connect()));
}

#[test]
fn a_mode_change_needs_approval_over_the_pipe_too() {
    let server = Server::start("rights");
    let r = send(&server.connect(), br#"{"v":1,"id":3,"request":{"cmd":"allow_everything","args":{}}}"#).unwrap();
    if sluice_platform::pipe::own_admin().unwrap() == Admin::Elevated {
        assert_eq!(server.mode(), Mode::Off);
    } else {
        assert_eq!(r.result.unwrap_err().kind, FailureKind::NeedsAdmin);
        assert_eq!(server.mode(), Mode::BlockChosen);
    }
}

#[test]
fn a_client_refuses_a_server_that_is_not_the_service() {
    // Take the real name, if the service is not running here.
    let Ok(mut listener) = sluice_platform::pipe::Listener::new(PIPE_NAME) else { return };
    let stop = Signal::new().unwrap();
    let s = stop.clone();
    let t = std::thread::spawn(move || {
        let p = listener.accept(&s).unwrap()?;
        Some(p.read(&mut [0; 16], Some(5 * SECOND)).unwrap_or(0))
    });
    let e = Client::connect().err().expect("must not trust it");
    assert_eq!(e.kind, FailureKind::Unreachable);
    assert!(e.message.contains("Another program"), "{}", e.message);
    stop.set();
    assert_eq!(t.join().unwrap().unwrap_or(0), 0, "nothing was sent to it");
}

#[test]
fn another_program_cannot_weaken_protection_without_approval() {
    if sluice_platform::pipe::own_admin().unwrap() == Admin::Elevated {
        return;
    }
    let server = Server::start("stranger");
    let before = server.mode();
    for request in ["allow_everything", "restart"] {
        let body = format!(r#"{{"v":1,"id":1,"request":{{"cmd":"{request}","args":{{}}}}}}"#);
        let r = send(&server.connect(), body.as_bytes()).unwrap();
        assert_eq!(r.result.unwrap_err().kind, FailureKind::NeedsAdmin);
    }
    assert_eq!(server.mode(), before);
}
