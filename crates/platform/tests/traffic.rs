//! Needs administrator rights or membership in "Performance Log Users".

use sluice_core::{Direction, Protocol};
use sluice_platform::traffic::{Event, Kind, Monitor, Started, Traffic};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

#[test]
fn sees_connections_and_bytes_of_this_process() {
    let (tx, rx) = channel::<Traffic>();
    let (started_tx, started_rx) = channel::<Started>();
    let me = std::process::id();
    let monitor = Monitor::start(&format!("SluiceTest{me}"), move |e| {
        match e {
            Event::Traffic(t) if t.pid == me => drop(tx.send(t)),
            Event::Started(s) if s.parent == Some(me) => drop(started_tx.send(s)),
            _ => {}
        }
    });
    let monitor = match monitor {
        Err(e) if e.is_access_denied() => {
            println!("skipped: {e}");
            return;
        }
        m => m.unwrap(),
    };
    std::thread::sleep(Duration::from_millis(300));

    for at in ["127.0.0.1:0", "[::1]:0"] {
        let server = TcpListener::bind(at).unwrap();
        let to = server.local_addr().unwrap();
        let mut client = TcpStream::connect(to).unwrap();
        let (mut peer, _) = server.accept().unwrap();
        client.write_all(&[7; 1000]).unwrap();
        peer.read_exact(&mut [0; 1000]).unwrap();
        let udp = UdpSocket::bind(at).unwrap();
        udp.send_to(&[1; 50], udp.local_addr().unwrap()).unwrap();
        let udp_port = udp.local_addr().unwrap().port();

        let (mut out, mut accepted, mut sent, mut udp_sent) = (false, false, 0, 0);
        let end = Instant::now() + Duration::from_secs(8);
        while !(out && accepted && sent >= 1000 && udp_sent >= 50) {
            let left = end.saturating_duration_since(Instant::now());
            let e = rx.recv_timeout(left).unwrap_or_else(|_| panic!("{at}: out {out} in {accepted} sent {sent} udp {udp_sent}"));
            match (e.kind, e.direction, e.protocol) {
                (Kind::Opened, Direction::Out, _) if e.remote_port == to.port() => out = e.remote == to.ip(),
                (Kind::Opened, Direction::In, _) if e.local_port == to.port() => accepted = true,
                (Kind::Data(n), Direction::Out, Protocol::Tcp) if e.remote_port == to.port() => sent += n,
                (Kind::Data(n), Direction::Out, Protocol::Udp) if e.remote_port == udp_port => udp_sent += n,
                _ => {}
            }
        }
    }
    // A program that is gone at once must still be known by its path.
    std::process::Command::new(r"C:\Windows\System32\where.exe").arg("/?").output().unwrap();
    let seen = started_rx.recv_timeout(Duration::from_secs(5)).expect("no start event");
    assert!(seen.image.to_lowercase().ends_with(r"\windows\system32\where.exe"), "{}", seen.image);

    let started = Instant::now();
    drop(monitor);
    assert!(started.elapsed() < Duration::from_secs(5));
}
