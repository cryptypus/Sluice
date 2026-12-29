//! Filter tests on a real Windows. Needs administrator rights.
//!
//! `filter-tests run [names]` starts the watchdog for every test; the watchdog
//! starts the test. Blocking filters only ever name copies of `sluice-probe`.
//! After each test the internet is checked, and the run stops if it is gone.

use sluice_core::plan::{self, FilterSpec, Input, Plan, Why};
use sluice_core::*;
use sluice_firewall::{Enforcer, Wfp};
use sluice_platform::wfp::{self, Blocked};
use sluice_platform::{paths, process};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

type Case = fn(&Bed) -> Result<(), String>;

/// Name, time limit, expected exit code of the watchdog, test.
const CASES: &[(&str, u64, u8, Case)] = &[
    ("watchdog-stops-a-stuck-test", 4, 124, stuck),
    ("rescue-removes-filters-of-a-live-process", 60, 0, rescue_from_outside),
    ("blocks-one-program-on-both-families", 60, 0, blocks_one_program),
    ("blocks-the-internet-for-one-program", 60, 0, blocks_internet),
    ("killed-process-gives-access-back", 60, 0, kill_restores),
    ("blocks-incoming", 60, 0, blocks_incoming),
    ("reports-blocked-attempts", 60, 0, reports_events),
    ("cuts-open-connections", 60, 0, cuts_open_connections),
    ("ask-and-block-all-in-scope", 60, 0, modes_in_scope),
    ("address-port-and-blocklist-rules", 60, 0, address_rules),
    ("symlink-short-name-and-copy", 60, 0, other_names),
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["run", ref names @ ..] => run(names),
        ["case", name] => {
            let Some((.., case)) = CASES.iter().find(|c| c.0 == name) else { return ExitCode::from(2) };
            match Bed::new().and_then(|bed| case(&bed)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    println!("  {e}");
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            for c in CASES {
                println!("{}", c.0);
            }
            ExitCode::from(2)
        }
    }
}

fn run(names: &[&str]) -> ExitCode {
    match wfp::may_change_filters() {
        Ok(true) => {}
        Ok(false) => {
            println!("These tests need administrator rights.");
            return ExitCode::from(3);
        }
        Err(e) => {
            println!("{e}");
            return ExitCode::from(3);
        }
    }
    let me = std::env::current_exe().expect("own path");
    let watchdog = me.with_file_name("sluice-watchdog.exe");
    if let Err(e) = internet() {
        println!("The internet does not work before the tests: {e}");
        return ExitCode::from(3);
    }
    let mut failed = 0;
    for (name, limit, expected, _) in CASES.iter().filter(|c| names.is_empty() || names.contains(&c.0)) {
        let started = Instant::now();
        let status = Command::new(&watchdog).arg(limit.to_string()).arg(&me).args(["case", name]).status();
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        let ok = code == i32::from(*expected);
        failed += usize::from(!ok);
        println!("{} {name} ({:.1} s)", if ok { "ok    " } else { "FAILED" }, started.elapsed().as_secs_f32());

        let left = wfp::installed_filters().map(|f| f.len());
        if left != Ok(0) || internet().is_err() {
            println!("STOP: filters left: {left:?}, internet: {:?}", internet());
            println!("rescue: {:?}, internet now: {:?}", wfp::remove_everything(), internet());
            return ExitCode::from(4);
        }
    }
    println!("{failed} failed. No filters left, internet works.");
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn example(v6: bool) -> Result<SocketAddr, String> {
    "example.com:443"
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find(|a| a.is_ipv6() == v6)
        .ok_or_else(|| "example.com has no such address".into())
}

fn internet() -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..3 {
        match example(false).and_then(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).map_err(|e| e.to_string())) {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

// ---- test bed ----------------------------------------------------------

struct Bed {
    dir: PathBuf,
    /// The program that gets blocked, and one that must not be.
    a: String,
    b: String,
    v4: SocketAddr,
    v6: SocketAddr,
}

impl Bed {
    fn new() -> Result<Self, String> {
        let here = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = here.with_file_name("sluice filter test programs");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let copy = |name: &str| {
            let to = dir.join(name);
            std::fs::copy(here.with_file_name("sluice-probe.exe"), &to).map_err(|e| e.to_string())?;
            paths::canonical(to.to_str().ok_or("path")?).map_err(|e| e.to_string())
        };
        let (a, b) = (copy("probe-a.exe")?, copy("probe-b.exe")?);
        Ok(Bed { a, b, v4: echo("127.0.0.1:0")?, v6: echo("[::1]:0")?, dir })
    }

    fn a_id(&self) -> String {
        paths::app_id(&self.a).expect("probe exists")
    }
}

/// A local server that echoes.
fn echo(at: &str) -> Result<SocketAddr, String> {
    let listener = TcpListener::bind(at).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buf = [0; 64];
                while let Ok(n @ 1..) = stream.read(&mut buf) {
                    let _ = stream.write_all(&buf[..n]);
                }
            });
        }
    });
    Ok(address)
}

fn connects(program: &str, to: SocketAddr) -> bool {
    Command::new(program).args(["connect", &to.to_string()]).stdout(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn expect(what: &str, got: bool, wanted: bool) -> Result<(), String> {
    if got == wanted { Ok(()) } else { Err(format!("{what}: expected {wanted}, got {got}")) }
}

fn spec(app: &str, direction: Direction, v6: bool) -> FilterSpec {
    FilterSpec {
        direction,
        v6,
        app: Some(app.to_owned()),
        protocols: vec![],
        remotes: vec![],
        remote_port: None,
        local_port: None,
        loopback: false,
        permit: false,
        ask: false,
        weight: 100,
        why: Why::Mode,
    }
}

fn enforcer() -> Result<(Enforcer, Receiver<Blocked>), String> {
    let (tx, rx) = channel();
    let wfp = Wfp::open(move |b| drop(tx.send(b))).map_err(|e| e.to_string())?;
    Ok((Enforcer::new(Box::new(wfp)), rx))
}

/// Refuses any plan that could block something else than the test programs.
fn apply(bed: &Bed, e: &mut Enforcer, plan: &Plan) -> Result<(), String> {
    let mut scope = vec![bed.a_id()];
    scope.extend(plan.filters.iter().filter_map(|f| f.app.clone()).filter(|a| a.contains(r"\sluice filter test programs\")));
    if !plan.is_limited_to(&scope) {
        return Err("refused: this plan could block a real program".into());
    }
    e.apply(plan).map_err(|e| e.to_string())
}

/// Blocks probe-a on local connections too, which a normal plan never does.
fn block_a(bed: &Bed, directions: &[Direction]) -> Plan {
    let filters = directions.iter().flat_map(|d| [false, true].map(|v6| spec(&bed.a_id(), *d, v6))).collect();
    Plan { filters }
}

fn compile(bed: &Bed, mode: Mode, rules: &[Rule], blocklists: &[(i64, Vec<IpRange>)]) -> Plan {
    let scope = [bed.a_id()];
    plan::compile(&Input {
        mode,
        rules,
        blocklists,
        profile: None,
        now: LocalTime { weekday: 0, minute: 0 },
        now_ms: 0,
        essential: &[],
        scope: Some(&scope),
        app_id: &|p| paths::app_id(p).ok(),
        used_up: &|_| false,
    })
}

// ---- tests -------------------------------------------------------------

/// Adds a filter and then hangs. The watchdog has to end it.
fn stuck(bed: &Bed) -> Result<(), String> {
    let (mut e, _rx) = enforcer()?;
    apply(bed, &mut e, &block_a(bed, &[Direction::Out]))?;
    expect("blocked before the hang", connects(&bed.a, bed.v4), false)?;
    println!("  probe-a is blocked, hanging now");
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

fn rescue_from_outside(bed: &Bed) -> Result<(), String> {
    let (mut e, _rx) = enforcer()?;
    apply(bed, &mut e, &block_a(bed, &[Direction::Out]))?;
    expect("blocked", connects(&bed.a, bed.v4), false)?;
    let tool = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("sluice-rescue.exe");
    let out = Command::new(tool).output().map_err(|e| e.to_string())?;
    println!("  {}", String::from_utf8_lossy(&out.stdout).trim());
    expect("rescue succeeded", out.status.success(), true)?;
    expect("no filters left while we still run", wfp::installed_filters().is_ok_and(|f| f.is_empty()), true)?;
    expect("connects after rescue", connects(&bed.a, bed.v4), true)?;
    // The service must cope with this: the next change builds everything anew.
    let mut again = block_a(bed, &[Direction::Out]);
    again.filters.iter_mut().for_each(|f| f.weight = 101);
    apply(bed, &mut e, &again)?;
    expect("blocked again", connects(&bed.a, bed.v4), false)
}

fn blocks_one_program(bed: &Bed) -> Result<(), String> {
    for to in [bed.v4, bed.v6] {
        expect("before", connects(&bed.a, to), true)?;
    }
    let (mut e, _rx) = enforcer()?;
    apply(bed, &mut e, &block_a(bed, &[Direction::Out]))?;
    for to in [bed.v4, bed.v6] {
        expect("blocked program", connects(&bed.a, to), false)?;
        expect("other program", connects(&bed.b, to), true)?;
    }
    drop(e);
    for to in [bed.v4, bed.v6] {
        expect("after the session ended", connects(&bed.a, to), true)?;
    }
    Ok(())
}

fn blocks_internet(bed: &Bed) -> Result<(), String> {
    let rules = [Rule { id: 1, ..Rule::for_program(&bed.a, None, Action::Block) }];
    let (mut e, _rx) = enforcer()?;
    for v6 in [false, true] {
        let to = match example(v6) {
            Ok(to) if connects(&bed.b, to) => to,
            _ if v6 => {
                println!("  no IPv6 internet here, tested with a local server only");
                continue;
            }
            _ => return Err("example.com is not reachable".into()),
        };
        apply(bed, &mut e, &Plan::default())?;
        expect("before", connects(&bed.a, to), true)?;
        apply(bed, &mut e, &compile(bed, Mode::BlockChosen, &rules, &[]))?;
        expect("blocked program", connects(&bed.a, to), false)?;
        expect("other program", connects(&bed.b, to), true)?;
        println!("  {to}: blocked for one program only");
    }
    expect("loopback stays open", connects(&bed.a, bed.v4) && connects(&bed.a, bed.v6), true)
}

fn kill_restores(bed: &Bed) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // The stuck test adds a filter and never ends by itself.
    let mut child = Command::new(me).args(["case", "watchdog-stops-a-stuck-test"]).stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let end = Instant::now() + Duration::from_secs(10);
    let mut blocked = false;
    while !blocked && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
        blocked = !connects(&bed.a, bed.v4);
    }
    let _ = child.kill();
    let _ = child.wait();
    expect("blocked while it ran", blocked, true)?;
    expect("connects after the kill", connects(&bed.a, bed.v4), true)?;
    expect("no filters left", wfp::installed_filters().is_ok_and(|f| f.is_empty()), true)
}

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn blocks_incoming(bed: &Bed) -> Result<(), String> {
    for at in ["127.0.0.1:47811", "[::1]:47811"] {
        let to: SocketAddr = at.parse().expect("constant");
        let _server = KillOnDrop(
            Command::new(&bed.a).args(["listen", at, "30"]).stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?,
        );
        std::thread::sleep(Duration::from_millis(300));
        let reach = || TcpStream::connect_timeout(&to, Duration::from_millis(1500)).is_ok();
        expect("before", reach(), true)?;
        let (mut e, _rx) = enforcer()?;
        apply(bed, &mut e, &block_a(bed, &[Direction::In]))?;
        expect("incoming while blocked", reach(), false)?;
        expect("outgoing is separate", connects(&bed.a, bed.v4), true)?;
        apply(bed, &mut e, &Plan::default())?;
        expect("incoming afterwards", reach(), true)?;
    }
    Ok(())
}

fn reports_events(bed: &Bed) -> Result<(), String> {
    for v6 in [false, true] {
        let Ok(to) = example(v6) else { continue };
        if !connects(&bed.b, to) {
            continue;
        }
        let rules = [Rule { id: 1, ..Rule::for_program(&bed.a, None, Action::Block) }];
        let (mut e, rx) = enforcer()?;
        apply(bed, &mut e, &compile(bed, Mode::BlockChosen, &rules, &[]))?;
        connects(&bed.a, to);
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let event = rx.recv_timeout(left).map_err(|_| "no event for the blocked attempt")?;
            if event.app != bed.a_id() {
                continue;
            }
            println!("  {} port {} protocol {}", event.remote, event.remote_port, event.protocol);
            expect("address", event.remote == to.ip(), true)?;
            expect("port", event.remote_port == 443, true)?;
            expect("protocol", event.protocol == 6, true)?;
            expect("rule found by filter id", e.filter(event.filter).map(|f| f.why) == Some(Why::Rule(1)), true)?;
            break;
        }
    }
    Ok(())
}

fn cuts_open_connections(bed: &Bed) -> Result<(), String> {
    let mut child = Command::new(&bed.a)
        .args(["hold", &bed.v4.to_string(), "15"])
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(700));
    expect("connection is open", child.try_wait().is_ok_and(|s| s.is_none()), true)?;
    let (mut e, _rx) = enforcer()?;
    apply(bed, &mut e, &block_a(bed, &[Direction::Out]))?;
    let started = Instant::now();
    let status = child.wait().map_err(|e| e.to_string())?;
    println!("  open connection ended after {:.1} s", started.elapsed().as_secs_f32());
    expect("the open connection survived", status.success(), false)
}

fn modes_in_scope(bed: &Bed) -> Result<(), String> {
    let to = example(false)?;
    let (mut e, _rx) = enforcer()?;
    for mode in [Mode::Ask, Mode::BlockAll] {
        apply(bed, &mut e, &compile(bed, mode, &[], &[]))?;
        expect("new program", connects(&bed.a, to), false)?;
        expect("program outside the scope", connects(&bed.b, to), true)?;
        let allow = [Rule { id: 1, ..Rule::for_program(&bed.a, None, Action::Allow) }];
        apply(bed, &mut e, &compile(bed, mode, &allow, &[]))?;
        expect("allowed program", connects(&bed.a, to), true)?;
    }
    Ok(())
}

fn address_rules(bed: &Bed) -> Result<(), String> {
    let (v4, v6) = (example(false)?, example(true)?);
    let has_v6 = connects(&bed.b, v6);
    let port_80 = SocketAddr::new(v4.ip(), 80);
    let (mut e, _rx) = enforcer()?;

    let rule = |remote: Option<&str>, port: Option<&str>| {
        let r = Rule::for_program(&bed.a, None, Action::Block);
        [Rule { id: 1, remote: remote.and_then(|r| r.parse().ok()), port: port.and_then(|p| p.parse().ok()), ..r }]
    };
    apply(bed, &mut e, &compile(bed, Mode::BlockChosen, &rule(None, Some("440-450")), &[]))?;
    expect("port 443 is in 440-450", connects(&bed.a, v4), false)?;
    expect("port 80 is not", connects(&bed.a, port_80), true)?;

    let v4_net = format!("{}/24", v4.ip());
    apply(bed, &mut e, &compile(bed, Mode::BlockChosen, &rule(Some(&v4_net), None), &[]))?;
    expect("address in the network", connects(&bed.a, v4), false)?;
    if has_v6 {
        expect("IPv6 is not in an IPv4 network", connects(&bed.a, v6), true)?;
        let v6_net = format!("{}/64", v6.ip());
        apply(bed, &mut e, &compile(bed, Mode::BlockChosen, &rule(Some(&v6_net), None), &[]))?;
        expect("IPv6 address in the network", connects(&bed.a, v6), false)?;
        expect("IPv4 is free again", connects(&bed.a, v4), true)?;
    }

    // Many ranges in one filter, with the wanted one at the end.
    let mut list: Vec<IpRange> = (0..1500u32).filter_map(|n| format!("198.18.{}.{}", n / 250, n % 250).parse().ok()).collect();
    list.push(IpRange::new(v4.ip(), v4.ip())?);
    list.push(IpRange::new(v6.ip(), v6.ip())?);
    let started = Instant::now();
    apply(bed, &mut e, &compile(bed, Mode::BlockChosen, &[], &[(1, list)]))?;
    println!("  1502 blocklist entries applied in {} ms", started.elapsed().as_millis());
    expect("address on the blocklist", connects(&bed.a, v4), false)?;
    if has_v6 {
        expect("IPv6 address on the blocklist", connects(&bed.a, v6), false)?;
    }
    expect("other program", connects(&bed.b, v4), true)
}

/// What happens when a blocked program is started by another name.
fn other_names(bed: &Bed) -> Result<(), String> {
    let (mut e, _rx) = enforcer()?;
    apply(bed, &mut e, &block_a(bed, &[Direction::Out]))?;

    let link = bed.dir.join("link.exe");
    let _ = std::fs::remove_file(&link);
    match std::os::windows::fs::symlink_file(&bed.a, &link) {
        Ok(()) => expect("started through a symlink", connects(link.to_str().unwrap_or_default(), bed.v4), false)?,
        Err(e) => println!("  could not make a symlink: {e}"),
    }

    let short = bed.a.replace("sluice filter test programs", "SLUICE~1");
    match paths::canonical(&short) {
        Ok(p) => {
            expect("the short name is the same file", p.eq_ignore_ascii_case(&bed.a), true)?;
            expect("started by its short name", connects(&short, bed.v4), false)?;
        }
        Err(_) => println!("  this drive has no short names"),
    }

    let copy = bed.dir.join("renamed.exe");
    std::fs::copy(&bed.a, &copy).map_err(|e| e.to_string())?;
    println!("  a renamed copy can connect: {} (known limit)", connects(copy.to_str().unwrap_or_default(), bed.v4));

    // process::path_of is what the service sees; it must lead to the same id.
    let child = KillOnDrop(Command::new(&link).args(["listen", "127.0.0.1:0", "5"]).stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?);
    std::thread::sleep(Duration::from_millis(200));
    let seen = process::path_of(child.0.id()).ok_or("process path")?;
    println!("  a process started through the link is seen as {}", names::file_name(&seen));
    let real = paths::canonical(&seen).map_err(|e| e.to_string())?;
    expect("path of the process leads to the same app id", paths::app_id(&real).ok() == Some(bed.a_id()), true)
}
