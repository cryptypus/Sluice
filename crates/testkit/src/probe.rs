//! The program that filter tests block. Tells by its exit code whether it
//! could connect: 0 yes, 1 no.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::ExitCode;
use std::time::{Duration, Instant};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["connect", to] => connect(to).map(drop),
        ["udp", to] => udp(to),
        ["hold", to, seconds] => hold(to, seconds.parse().unwrap_or(5)),
        ["repeat", to, seconds] => repeat(to, seconds.parse().unwrap_or(5)),
        ["listen", at, seconds] => listen(at, seconds.parse().unwrap_or(5)),
        _ => {
            eprintln!("connect <addr:port> | udp <addr:port> | hold <addr:port> <s> | repeat <addr:port> <s> | listen <addr:port> <s>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => {
            println!("ok");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("failed: {e}");
            ExitCode::from(1)
        }
    }
}

fn connect(to: &str) -> std::io::Result<TcpStream> {
    let to = to.parse().map_err(std::io::Error::other)?;
    TcpStream::connect_timeout(&to, Duration::from_secs(4))
}

fn udp(to: &str) -> std::io::Result<()> {
    let to: std::net::SocketAddr = to.parse().map_err(std::io::Error::other)?;
    let socket = UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" })?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.send_to(b"ping", to)?;
    socket.recv_from(&mut [0; 16]).map(drop)
}

/// Keeps one connection open and talks over it until it breaks.
fn hold(to: &str, seconds: u64) -> std::io::Result<()> {
    let mut stream = connect(to)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    println!("connected");
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        stream.write_all(b"ping")?;
        if stream.read(&mut [0; 16])? == 0 {
            return Err(std::io::Error::other("closed"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Connects again and again, like a program that retries.
fn repeat(to: &str, seconds: u64) -> std::io::Result<()> {
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut last = Ok(());
    while Instant::now() < end {
        last = connect(to).map(drop);
        std::thread::sleep(Duration::from_millis(500));
    }
    last
}

/// Accepts connections and echoes what it reads.
fn listen(at: &str, seconds: u64) -> std::io::Result<()> {
    let listener = TcpListener::bind(at)?;
    println!("listening on {}", listener.local_addr()?);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut buf = [0; 64];
                while let Ok(n @ 1..) = stream.read(&mut buf) {
                    if stream.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    std::thread::sleep(Duration::from_secs(seconds));
    Ok(())
}
