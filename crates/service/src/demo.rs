//! Made-up traffic, to try and photograph the app without administrator
//! rights. Only in builds with the feature `dev`, never in a release.
//!
//! Nothing here touches Windows' filters or the network: the rules are applied
//! to imagined connections only. Everything after that is the real service.

use crate::observe::Observer;
use sluice_core::plan::{FilterSpec, Plan, Why};
use sluice_core::*;
use sluice_firewall::Engine;
use sluice_ipc::LiveConnection;
use sluice_platform::traffic::{Event, Kind, Resolved, Started, Traffic};
use sluice_platform::wfp::Blocked;
use sluice_platform::{Result, paths, system};
use sluice_storage::{Database, Entry, HOUR_MS, MINUTE_MS, Program};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A program, how busy it is, how much of its traffic goes out in percent, and
/// where it connects to. All addresses are reserved for examples.
struct Sample {
    path: &'static str,
    busy: u64,
    out: u64,
    hosts: &'static [(&'static str, &'static str)],
    blocked: bool,
}

const fn sample(path: &'static str, busy: u64, out: u64, blocked: bool, hosts: &'static [(&'static str, &'static str)]) -> Sample {
    Sample { path, busy, out, hosts, blocked }
}

const SAMPLES: &[Sample] = &[
    sample(
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        90,
        6,
        false,
        &[("www.example.com", "192.0.2.10"), ("cdn.example.net", "198.51.100.24"), ("video.example.org", "2001:db8:20::8"), ("fonts.example.net", "198.51.100.31")],
    ),
    sample(r"C:\Windows\System32\svchost.exe", 45, 12, false, &[("update.example.com", "192.0.2.44"), ("time.example.org", "203.0.113.5")]),
    sample(r"C:\Windows\explorer.exe", 14, 30, false, &[("files.example.com", "192.0.2.61")]),
    sample(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", 20, 45, false, &[("packages.example.org", "203.0.113.70")]),
    sample(r"C:\Windows\System32\curl.exe", 16, 15, false, &[("api.example.com", "192.0.2.80"), ("", "203.0.113.99")]),
    sample(r"C:\Windows\System32\mstsc.exe", 24, 55, false, &[("office.example.net", "198.51.100.90")]),
    sample(r"C:\Windows\regedit.exe", 9, 50, true, &[("stats.example.org", "203.0.113.120")]),
    sample(r"C:\Windows\System32\cmd.exe", 12, 50, true, &[("", "203.0.113.140"), ("ads.example.net", "198.51.100.141")]),
];

/// Repeats itself, so pictures can be compared.
fn noise(n: u64) -> u64 {
    let mut x = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (x ^ (x >> 27)) >> 33
}

fn there(s: &&Sample) -> bool {
    std::path::Path::new(s.path).exists()
}

/// Fills an empty database with a month of history.
pub fn fill(db: &mut Database, now: Millis) -> sluice_storage::Result<()> {
    if !db.programs()?.is_empty() {
        return Ok(());
    }
    let (mut entries, mut usage, mut names, mut rules) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let hour = now - now % HOUR_MS;
    for (i, s) in SAMPLES.iter().filter(there).enumerate() {
        let i = i as u64;
        // Some programs are new.
        let days = [30, 30, 30, 21, 6, 30, 2, 0][i as usize % 8];
        let first_seen = now - days * 24 * HOUR_MS - 7 * MINUTE_MS;
        let program = Program {
            id: 0,
            path: s.path.into(),
            name: system::description(s.path).unwrap_or_else(|| names::file_name(s.path).into()),
            signature: Signature::Unknown,
            sha256: String::new(),
            size: 0,
            modified: 0,
            first_seen,
            last_seen: now,
            note: String::new(),
            group: String::new(),
        };
        let id = db.save_program(&program)?;
        if s.blocked {
            rules.push(Rule { created: now, ..Rule::for_program(s.path, None, Action::Block) });
        }
        names.extend(s.hosts.iter().filter(|h| !h.0.is_empty()).map(|h| (h.1.to_owned(), h.0.to_owned())));
        for back in 0..days * 24 + 1 {
            let at = hour - back * HOUR_MS;
            let of_day = (at - system::local_midnight(at)) / HOUR_MS;
            // Quiet at night, busiest in the evening.
            let wave = [4, 2, 1, 1, 1, 2, 6, 14, 28, 40, 46, 48, 38, 44, 50, 52, 48, 55, 70, 88, 96, 90, 60, 22][of_day.clamp(0, 23) as usize];
            let n = noise(i * 100_000 + back as u64);
            let load = s.busy * wave * (40 + n % 120) / 1000;
            if load == 0 {
                continue;
            }
            let (_, remote) = s.hosts[n as usize % s.hosts.len()];
            let minute = at + (n as i64 % 60) * MINUTE_MS;
            if minute > now || minute < first_seen {
                continue;
            }
            let entry = Entry {
                minute,
                program: id,
                direction: if n.is_multiple_of(9) { Direction::In } else { Direction::Out },
                remote: remote.into(),
                port: if n.is_multiple_of(5) { 80 } else { 443 },
                protocol: if n.is_multiple_of(7) { 17 } else { 6 },
                allowed: !s.blocked,
                why: s.blocked.then_some(Why::Rule(rules.len() as i64)),
            };
            entries.push((entry, (load / 6 + 1) as u32));
            if !s.blocked {
                let bytes = load * 1_900_000;
                usage.push((id, at, bytes * s.out / 100, bytes * (100 - s.out) / 100));
            }
        }
    }
    entries.sort_by_key(|(e, _)| e.minute);
    // Nobody is there to click on the Windows prompt.
    db.set_setting("settings", &serde_json::json!({ "admin_approval": false, "history_days": 30 }))?;
    db.set_setting("names", &true)?;
    // To look at the first setup, it can be left to do.
    db.set_setting("setup_done", &std::env::var_os("SLUICE_DEV_NEW").is_none())?;
    db.replace_rules(&mut rules, &mut [], None)?;
    db.record(entries, usage, [])?;
    db.save_names(names)
}

/// Keeps filters in a list instead of in Windows.
#[derive(Clone, Default)]
pub struct Pretend(Arc<Mutex<(u64, HashMap<u64, FilterSpec>)>>);

impl Engine for Pretend {
    fn change(&mut self, remove: &[u64], add: &[&FilterSpec]) -> Result<Vec<u64>> {
        let (next, filters) = &mut *self.0.lock().unwrap_or_else(|e| e.into_inner());
        remove.iter().for_each(|id| drop(filters.remove(id)));
        let mut ids = Vec::new();
        for f in add {
            *next += 1;
            filters.insert(*next, (*f).clone());
            ids.push(*next);
        }
        Ok(ids)
    }
    fn reopen(&mut self) -> Result<()> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).1.clear();
        Ok(())
    }
    fn count(&self) -> Result<usize> {
        Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()).1.len())
    }
}

impl Pretend {
    /// The filter that would block this connection.
    fn blocks(&self, conn: &Conn) -> Option<u64> {
        let filters = &self.0.lock().unwrap_or_else(|e| e.into_inner()).1;
        let all = Plan { filters: filters.values().cloned().collect() };
        if all.classify(conn).allowed {
            return None;
        }
        let alone = |f: &FilterSpec| !Plan { filters: vec![f.clone()] }.classify(conn).allowed;
        filters.iter().filter(|(_, f)| alone(f)).max_by_key(|(_, f)| f.weight).map(|(id, _)| *id)
    }

    /// Imagines connections until the process ends.
    pub fn run(self, observer: Arc<Mutex<Observer>>, blocked: Sender<Blocked>) {
        let samples: Vec<(&Sample, String)> = SAMPLES.iter().filter(there).filter_map(|s| Some((s, paths::app_id(s.path).ok()?))).collect();
        let tell = |e| observer.lock().unwrap_or_else(|e| e.into_inner()).on_event(e);
        let mut second = 0u64;
        loop {
            for (i, (s, app)) in samples.iter().enumerate() {
                let i = i as u64;
                let n = noise(second * 64 + i);
                let pid = 4_000_000 + i as u32 * 4;
                tell(Event::Started(Started { pid, parent: None, image: app.clone() }));
                let (host, remote) = s.hosts[(second / 5 + i) as usize % s.hosts.len()];
                let remote: IpAddr = remote.parse().expect("an address");
                let (local_port, remote_port) = (50_000 + (n % 9000) as u16, 443);
                let conn = Conn { direction: Direction::Out, app: app.clone(), remote, remote_port, local_port, protocol: 6, loopback: false };
                let opens = n % 100 < s.busy / 4 + 3;
                if let Some(filter) = self.blocks(&conn) {
                    if opens {
                        let _ = blocked.send(Blocked { filter, app: app.clone(), remote, remote_port, local_port, protocol: 6 });
                    }
                    continue;
                }
                if !host.is_empty() {
                    tell(Event::Resolved(Resolved { name: host.into(), addresses: vec![remote] }));
                }
                let traffic = |kind, direction| {
                    let local = if remote.is_ipv4() { "192.0.2.2" } else { "2001:db8::2" }.parse().expect("an address");
                    Event::Traffic(Traffic { pid, kind, direction, protocol: Protocol::Tcp, local, local_port, remote, remote_port })
                };
                if opens {
                    tell(traffic(Kind::Opened, Direction::Out));
                }
                // Slow waves with bursts, a little different for each program.
                let wave = 1.0 + ((second as f64 / (17.0 + i as f64 * 5.0)) + i as f64).sin();
                let burst = if noise(second / 9 * 64 + i) % 5 == 0 { 3.0 } else { 0.5 };
                let bytes = (s.busy as f64 * wave * burst * (6000.0 + (n % 5000) as f64)) as u64;
                tell(traffic(Kind::Data((bytes * s.out / 100) as u32), Direction::Out));
                tell(traffic(Kind::Data((bytes * (100 - s.out) / 100) as u32), Direction::In));
            }
            std::thread::sleep(Duration::from_secs(1));
            second += 1;
        }
    }
}

/// Stands in for the PC's own connections, which nobody should see in pictures.
pub fn connections(program: impl Fn(&str) -> Option<(i64, String)>, host: impl Fn(&str) -> Option<String>) -> Vec<LiveConnection> {
    let all = SAMPLES.iter().filter(|s| !s.blocked).flat_map(|s| s.hosts.iter().map(move |h| (s.path, h.1))).enumerate();
    all.filter_map(|(i, (path, remote))| {
        let (id, name) = program(path)?;
        Some(LiveConnection {
            program: Some(id),
            name,
            pid: 4000 + names::file_name(path).len() as u32 * 212,
            protocol: Protocol::Tcp,
            local: if remote.contains(':') { "2001:db8::2" } else { "192.0.2.2" }.into(),
            local_port: 50_100 + i as u16 * 7,
            remote: Some(remote.into()),
            remote_port: Some(443),
            host: host(remote),
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_is_made_once_and_all_names_are_examples() {
        let mut db = Database::in_memory().unwrap();
        let now = crate::state::now_ms();
        fill(&mut db, now).unwrap();
        let n = db.programs().unwrap().len();
        fill(&mut db, now).unwrap();
        assert!(n > 4 && db.programs().unwrap().len() == n);
        assert!(db.names().unwrap().iter().all(|(_, name)| name.contains("example.")));
    }

    #[test]
    fn a_block_in_the_list_blocks() {
        let mut p = Pretend::default();
        let mut state = crate::state::State::new(Database::in_memory().unwrap(), None, None).unwrap();
        state.attach(Box::new(p.clone()));
        let conn = |app: &str| Conn {
            direction: Direction::Out,
            app: app.into(),
            remote: "192.0.2.1".parse().unwrap(),
            remote_port: 443,
            local_port: 5,
            protocol: 6,
            loopback: false,
        };
        assert_eq!(p.blocks(&conn("x")), None);
        let plan = plan::compile(&plan::Input {
            mode: Mode::BlockAll,
            rules: &[],
            blocklists: &[],
            profile: None,
            now: system::local_time(),
            now_ms: 0,
            essential: &[],
            scope: None,
            app_id: &|_| None,
            used_up: &|_| false,
        });
        p.change(&[], &plan.filters.iter().collect::<Vec<_>>()).unwrap();
        assert!(p.blocks(&conn("x")).is_some());
    }
}
