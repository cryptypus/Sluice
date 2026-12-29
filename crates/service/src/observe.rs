//! Collects traffic events between two ticks. Runs on the event thread, so it
//! never waits for the main lock.

use sluice_core::{Direction, names};
use sluice_platform::traffic::{Event, Kind, Started, Traffic};
use sluice_platform::{paths, process};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Flow {
    pub path: Arc<str>,
    pub direction: Direction,
    pub remote: IpAddr,
    /// The port of the service: remote for outgoing, local for incoming.
    pub port: u16,
    pub protocol: u8,
}

/// What happened since the last drain.
#[derive(Debug, Default)]
pub struct Batch {
    /// How many connections were opened.
    pub flows: HashMap<Flow, u32>,
    /// Bytes sent and received per program.
    pub bytes: HashMap<Arc<str>, (u64, u64)>,
    /// Programs that were started.
    pub started: HashSet<Arc<str>>,
    /// Names that were looked up, by address.
    pub names: HashMap<IpAddr, String>,
}

#[derive(Default)]
pub struct Observer {
    batch: Batch,
    path_of: HashMap<u32, Option<Arc<str>>>,
    /// Name of the program that started a program last, by path key.
    parents: HashMap<String, String>,
    /// UDP has no connections: remember who spoke first.
    udp: HashMap<(u32, u16, IpAddr, u16), Direction>,
}

const MAX_REMEMBERED: usize = 4096;

impl Observer {
    pub fn on_event(&mut self, event: Event) {
        match event {
            Event::Started(s) => self.on_start(s),
            Event::Traffic(t) => self.on_traffic(t),
            Event::Resolved(r) => {
                if self.batch.names.len() < MAX_REMEMBERED {
                    self.batch.names.extend(r.addresses.into_iter().map(|ip| (ip, r.name.clone())));
                }
            }
        }
    }

    fn on_start(&mut self, s: Started) {
        let Some(path) = paths::from_nt(&s.image).map(Arc::<str>::from) else { return };
        if self.path_of.len() > MAX_REMEMBERED {
            self.path_of.clear();
        }
        self.path_of.insert(s.pid, Some(path.clone()));
        if let Some(parent) = s.parent.and_then(|pid| self.path(pid)) {
            if self.parents.len() > MAX_REMEMBERED {
                self.parents.clear();
            }
            self.parents.insert(names::key(&path), names::file_name(&parent).to_owned());
        }
        self.batch.started.insert(path);
    }

    fn path(&mut self, pid: u32) -> Option<Arc<str>> {
        self.path_of.entry(pid).or_insert_with(|| process::path_of(pid).map(Arc::from)).clone()
    }

    fn on_traffic(&mut self, t: Traffic) {
        if t.remote.is_loopback() || t.remote == t.local || t.remote.is_unspecified() {
            return;
        }
        let Some(path) = self.path(t.pid) else { return };
        let is_udp = t.protocol == sluice_core::Protocol::Udp;
        if let Kind::Data(n) = t.kind {
            let bytes = self.batch.bytes.entry(path.clone()).or_default();
            match t.direction {
                Direction::Out => bytes.0 += u64::from(n),
                Direction::In => bytes.1 += u64::from(n),
            }
            if !is_udp {
                return;
            }
        }
        let direction = if is_udp {
            if self.udp.len() > MAX_REMEMBERED {
                self.udp.clear();
            }
            *self.udp.entry((t.pid, t.local_port, t.remote, t.remote_port)).or_insert(t.direction)
        } else {
            t.direction
        };
        let port = if direction == Direction::Out { t.remote_port } else { t.local_port };
        let flow = Flow { path, direction, remote: t.remote, port, protocol: t.protocol.number() };
        let count = self.batch.flows.entry(flow).or_default();
        // Packets are not connections: UDP counts once per tick.
        *count = if is_udp { 1 } else { *count + 1 };
    }

    pub fn is_empty(&self) -> bool {
        self.batch.flows.is_empty() && self.batch.bytes.is_empty() && self.batch.started.is_empty() && self.batch.names.is_empty()
    }

    pub fn drain(&mut self) -> Batch {
        std::mem::take(&mut self.batch)
    }

    /// Forgets processes that ended, so that a reused id is looked up again.
    pub fn forget_ended(&mut self) {
        let Ok(running) = process::list() else { return };
        let running: HashSet<u32> = running.into_iter().map(|p| p.pid).collect();
        self.path_of.retain(|pid, _| running.contains(pid));
        self.udp.retain(|(pid, ..), _| running.contains(pid));
    }

    pub fn parent_of(&self, path: &str) -> Option<String> {
        self.parents.get(&names::key(path)).cloned()
    }
}

/// Name of the program that started the newest running copy of `path`.
pub fn running_parent(path: &str) -> Option<String> {
    let all = process::list().ok()?;
    let name = names::file_name(path);
    let child = all
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(name))
        .filter(|p| process::path_of(p.pid).is_some_and(|q| q.eq_ignore_ascii_case(path)))
        .max_by_key(|p| process::start_time(p.pid))?;
    let parent = all.iter().find(|p| p.pid == child.parent)?;
    // A later process may have the id of a parent that already ended.
    (process::start_time(parent.pid)? <= process::start_time(child.pid)?).then(|| parent.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::Protocol;

    fn traffic(protocol: Protocol, direction: Direction, kind: Kind) -> Event {
        Event::Traffic(Traffic {
            pid: std::process::id(),
            kind,
            direction,
            protocol,
            local: "10.0.0.2".parse().unwrap(),
            local_port: 5000,
            remote: "1.1.1.1".parse().unwrap(),
            remote_port: 53,
        })
    }

    #[test]
    fn counts_connections_and_bytes() {
        let mut o = Observer::default();
        o.on_event(traffic(Protocol::Tcp, Direction::Out, Kind::Opened));
        o.on_event(traffic(Protocol::Tcp, Direction::Out, Kind::Opened));
        o.on_event(traffic(Protocol::Tcp, Direction::Out, Kind::Data(10)));
        o.on_event(traffic(Protocol::Tcp, Direction::In, Kind::Data(7)));
        let b = o.drain();
        assert_eq!(b.flows.values().collect::<Vec<_>>(), [&2]);
        assert_eq!(b.bytes.values().collect::<Vec<_>>(), [&(10, 7)]);
        assert!(o.is_empty());
    }

    #[test]
    fn an_answer_over_udp_is_not_an_incoming_connection() {
        let mut o = Observer::default();
        o.on_event(traffic(Protocol::Udp, Direction::Out, Kind::Data(1)));
        o.on_event(traffic(Protocol::Udp, Direction::In, Kind::Data(1)));
        let b = o.drain();
        assert_eq!(b.flows.len(), 1);
        let flow = b.flows.keys().next().unwrap();
        assert_eq!((flow.direction, flow.port), (Direction::Out, 53));
    }

    #[test]
    fn local_traffic_is_left_out() {
        let mut o = Observer::default();
        for remote in ["127.0.0.1", "::1", "10.0.0.2", "0.0.0.0"] {
            let Event::Traffic(t) = traffic(Protocol::Tcp, Direction::Out, Kind::Opened) else { unreachable!() };
            o.on_event(Event::Traffic(Traffic { remote: remote.parse().unwrap(), ..t }));
        }
        assert!(o.is_empty());
    }

    #[test]
    fn finds_the_parent_of_a_running_program() {
        let me = std::env::current_exe().unwrap();
        assert!(running_parent(me.to_str().unwrap()).is_some());
        assert_eq!(running_parent(r"C:\not running.exe"), None);
    }
}
