//! Compiles rules into filters, and answers which filter decides.

use crate::address::{IpRange, PortRange};
use crate::types::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Why a filter exists. Shown to the user as the reason for a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
#[ts(export)]
pub enum Why {
    /// Traffic inside this PC.
    Loopback,
    /// DHCP, or a Windows component that must keep working.
    Windows,
    Rule(i64),
    Blocklist(i64),
    /// No rule matched, so the mode decided.
    Mode,
}

/// One filter at one ALE layer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FilterSpec {
    pub direction: Direction,
    pub v6: bool,
    pub app: Option<String>,
    /// Empty means any.
    pub protocols: Vec<u8>,
    /// Empty means any. Several ranges are alternatives.
    pub remotes: Vec<IpRange>,
    pub remote_port: Option<PortRange>,
    pub local_port: Option<PortRange>,
    pub loopback: bool,
    pub permit: bool,
    pub ask: bool,
    pub weight: u64,
    pub why: Why,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub filters: Vec<FilterSpec>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub allowed: bool,
    /// The user should be asked about this program.
    pub ask: bool,
    /// None: no filter of ours matched.
    pub why: Option<Why>,
}

pub struct Input<'a> {
    pub mode: Mode,
    pub rules: &'a [Rule],
    pub blocklists: &'a [(i64, Vec<IpRange>)],
    pub profile: Option<i64>,
    pub now: LocalTime,
    pub now_ms: Millis,
    /// App ids of Windows components that are never blocked.
    pub essential: &'a [String],
    /// If set, no filter that blocks may touch any other program. Used by tests.
    pub scope: Option<&'a [String]>,
    pub app_id: &'a dyn Fn(&str) -> Option<String>,
    /// Whether the program of a rule with a data limit has used it up.
    pub used_up: &'a dyn Fn(&Rule) -> bool,
}

// Higher weights are looked at first. Within one group a block comes before an
// allow, and an allow before a question.
const LOOPBACK: u64 = 9000;
const WINDOWS: u64 = 8000;
const SPECIFIC: u64 = 7000;
const BLOCKLIST: u64 = 6000;
const ADDRESS_ONLY: u64 = 5000;
const TEMPORARY: u64 = 4500;
const PROGRAM: u64 = 4000;
const DEFAULT: u64 = 1000;

/// Many conditions on one field are cheaper than many filters.
const RANGES_PER_FILTER: usize = 512;

const TCP_UDP: [u8; 2] = [6, 17];

/// True while the rule has an effect.
pub fn is_active(rule: &Rule, input: &Input) -> bool {
    rule.enabled
        && rule.profile.is_none_or(|p| Some(p) == input.profile)
        && rule.is_time(input.now)
        && (rule.limit.is_none() || (input.used_up)(rule))
        && !matches!(rule.lifetime, Lifetime::Until(t) if t <= input.now_ms)
}

fn rule_weight(rule: &Rule) -> u64 {
    let group = match (rule.program.is_some(), rule.is_specific()) {
        (true, true) => SPECIFIC,
        (false, _) => ADDRESS_ONLY,
        (true, false) if rule.lifetime != Lifetime::Always => TEMPORARY,
        (true, false) => PROGRAM,
    };
    group
        + match rule.action {
            Action::Block => 2,
            Action::Allow => 1,
            Action::Ask => 0,
        }
}

pub fn compile(input: &Input) -> Plan {
    let mut filters = Vec::new();
    if input.mode == Mode::Off {
        return Plan { filters };
    }

    let base = |direction, v6| FilterSpec {
        direction,
        v6,
        app: None,
        protocols: vec![],
        remotes: vec![],
        remote_port: None,
        local_port: None,
        loopback: false,
        permit: true,
        ask: false,
        weight: 0,
        why: Why::Mode,
    };
    let port = |n| Some(PortRange { from: n, to: n });

    for direction in [Direction::Out, Direction::In] {
        for v6 in [false, true] {
            filters.push(FilterSpec {
                loopback: true,
                weight: LOOPBACK,
                why: Why::Loopback,
                ..base(direction, v6)
            });

            let (client, server) = if v6 { (546, 547) } else { (68, 67) };
            filters.push(FilterSpec {
                protocols: vec![17],
                local_port: port(client),
                remote_port: port(server),
                weight: LOOPBACK,
                why: Why::Windows,
                ..base(direction, v6)
            });

            for app in input.essential {
                filters.push(FilterSpec {
                    app: Some(app.clone()),
                    weight: WINDOWS,
                    why: Why::Windows,
                    ..base(direction, v6)
                });
            }

            for rule in input.rules.iter().filter(|r| r.applies_to(direction) && is_active(r, input)) {
                let remotes: Vec<IpRange> =
                    rule.remote.iter().flat_map(|p| p.ranges()).filter(|r| r.is_v6() == v6).collect();
                if rule.remote.is_some() && remotes.is_empty() {
                    continue;
                }
                let app = match &rule.program {
                    None => None,
                    Some(path) => match (input.app_id)(path) {
                        Some(id) => Some(id),
                        None => continue,
                    },
                };
                // One filter per port range.
                let ports = match &rule.port {
                    None => vec![None],
                    Some(p) => p.ranges().iter().copied().map(Some).collect(),
                };
                for port in ports {
                    filters.push(FilterSpec {
                        app: app.clone(),
                        protocols: rule.protocol.map(|p| vec![p.number()]).unwrap_or_default(),
                        remotes: remotes.clone(),
                        remote_port: port.filter(|_| direction == Direction::Out),
                        local_port: port.filter(|_| direction == Direction::In),
                        permit: rule.action == Action::Allow,
                        ask: rule.action == Action::Ask,
                        weight: rule_weight(rule),
                        why: Why::Rule(rule.id),
                        ..base(direction, v6)
                    });
                }
            }

            for (id, ranges) in input.blocklists {
                let family: Vec<IpRange> = ranges.iter().copied().filter(|r| r.is_v6() == v6).collect();
                for chunk in family.chunks(RANGES_PER_FILTER) {
                    filters.push(FilterSpec {
                        remotes: chunk.to_vec(),
                        permit: false,
                        weight: BLOCKLIST,
                        why: Why::Blocklist(*id),
                        ..base(direction, v6)
                    });
                }
            }

            if matches!(input.mode, Mode::Ask | Mode::BlockAll) {
                // Other protocols (ICMP, IGMP) carry no program and keep the
                // network itself working.
                filters.push(FilterSpec {
                    protocols: TCP_UDP.to_vec(),
                    permit: false,
                    ask: input.mode == Mode::Ask,
                    weight: DEFAULT,
                    ..base(direction, v6)
                });
            }
        }
    }

    if let Some(scope) = input.scope {
        filters = filters.into_iter().flat_map(|f| limit_to(f, scope)).collect();
    }
    Plan { filters }
}

/// Splits a filter so that it only touches programs in the scope.
fn limit_to(filter: FilterSpec, scope: &[String]) -> Vec<FilterSpec> {
    match &filter.app {
        _ if filter.permit => vec![filter],
        Some(app) if scope.contains(app) => vec![filter],
        Some(_) => vec![],
        None => scope
            .iter()
            .map(|app| FilterSpec { app: Some(app.clone()), ..filter.clone() })
            .collect(),
    }
}

impl FilterSpec {
    pub fn matches(&self, c: &Conn) -> bool {
        self.direction == c.direction
            && self.v6 == c.remote.is_ipv6()
            && self.app.as_ref().is_none_or(|a| *a == c.app)
            && (self.protocols.is_empty() || self.protocols.contains(&c.protocol))
            && (self.remotes.is_empty() || self.remotes.iter().any(|r| r.contains(c.remote)))
            && self.remote_port.is_none_or(|p| p.contains(c.remote_port))
            && self.local_port.is_none_or(|p| p.contains(c.local_port))
            && (!self.loopback || c.loopback)
    }
}

impl Plan {
    /// What Windows will do with this connection as far as we are concerned.
    pub fn classify(&self, c: &Conn) -> Verdict {
        self.filters
            .iter()
            .filter(|f| f.matches(c))
            .max_by_key(|f| f.weight)
            .map_or(Verdict { allowed: true, ask: false, why: None }, |f| Verdict {
                allowed: f.permit,
                ask: f.ask,
                why: Some(f.why),
            })
    }

    /// True if no blocking filter can touch a program outside `scope`.
    pub fn is_limited_to(&self, scope: &[String]) -> bool {
        self.filters
            .iter()
            .all(|f| f.permit || f.app.as_ref().is_some_and(|a| scope.contains(a)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const NOW: LocalTime = LocalTime { weekday: 0, minute: 600 };

    struct World {
        mode: Mode,
        rules: Vec<Rule>,
        lists: Vec<(i64, Vec<IpRange>)>,
        profile: Option<i64>,
        scope: Option<Vec<String>>,
    }

    impl World {
        fn new(mode: Mode, rules: Vec<Rule>) -> Self {
            World { mode, rules, lists: vec![], profile: None, scope: None }
        }
        fn plan(&self) -> Plan {
            compile(&Input {
                mode: self.mode,
                rules: &self.rules,
                blocklists: &self.lists,
                profile: self.profile,
                now: NOW,
                now_ms: 1000,
                essential: &["svchost".into()],
                scope: self.scope.as_deref(),
                app_id: &|p| Some(p.to_lowercase()),
                used_up: &|r| r.limit.is_some_and(|l| l.bytes <= 100),
            })
        }
    }

    fn rule(id: i64, program: &str, action: Action) -> Rule {
        Rule { id, ..Rule::for_program(program, None, action) }
    }

    fn conn(app: &str, remote: &str, port: u16) -> Conn {
        Conn {
            direction: Direction::Out,
            app: app.into(),
            remote: remote.parse().unwrap(),
            remote_port: port,
            local_port: 50000,
            protocol: 6,
            loopback: false,
        }
    }

    #[test]
    fn off_has_no_filters() {
        assert!(World::new(Mode::Off, vec![rule(1, "a", Action::Block)]).plan().filters.is_empty());
    }

    #[test]
    fn block_chosen_blocks_only_that_program_on_both_families() {
        let p = World::new(Mode::BlockChosen, vec![rule(1, "A", Action::Block)]).plan();
        for ip in ["1.1.1.1", "2606:4700::1111"] {
            assert_eq!(p.classify(&conn("a", ip, 443)), Verdict { allowed: false, ask: false, why: Some(Why::Rule(1)) });
            assert!(p.classify(&conn("b", ip, 443)).allowed);
        }
        let inbound = Conn { direction: Direction::In, ..conn("a", "1.1.1.1", 1) };
        assert!(!p.classify(&inbound).allowed);
    }

    #[test]
    fn directions_are_separate() {
        let r = Rule { direction: Some(Direction::In), ..rule(1, "a", Action::Block) };
        let p = World::new(Mode::BlockChosen, vec![r]).plan();
        assert!(p.classify(&conn("a", "1.1.1.1", 1)).allowed);
        assert!(!p.classify(&Conn { direction: Direction::In, ..conn("a", "1.1.1.1", 1) }).allowed);
    }

    #[test]
    fn ask_and_block_all_defaults() {
        let p = World::new(Mode::Ask, vec![rule(1, "ok", Action::Allow)]).plan();
        assert!(p.classify(&conn("ok", "1.1.1.1", 1)).allowed);
        assert_eq!(p.classify(&conn("new", "1.1.1.1", 1)), Verdict { allowed: false, ask: true, why: Some(Why::Mode) });
        let p = World::new(Mode::BlockAll, vec![]).plan();
        assert_eq!(p.classify(&conn("new", "::2", 1)), Verdict { allowed: false, ask: false, why: Some(Why::Mode) });
    }

    #[test]
    fn windows_dhcp_and_loopback_always_work() {
        let everything = Rule { program: None, remote: "0.0.0.0/0".parse().ok(), ..rule(1, "", Action::Block) };
        let p = World::new(Mode::BlockAll, vec![everything, rule(2, "svchost", Action::Block)]).plan();
        assert!(p.classify(&conn("svchost", "1.1.1.1", 53)).allowed);
        assert!(p.classify(&Conn { loopback: true, ..conn("x", "127.0.0.1", 80) }).allowed);
        let dhcp = Conn { protocol: 17, local_port: 68, ..conn("x", "255.255.255.255", 67) };
        assert!(p.classify(&dhcp).allowed);
        assert!(!p.classify(&Conn { local_port: 5000, ..dhcp }).allowed);
    }

    #[test]
    fn specific_beats_list_beats_address_beats_program() {
        let allow_one = Rule { remote: "9.9.9.9".parse().ok(), ..rule(1, "a", Action::Allow) };
        let address = Rule { program: None, remote: "8.0.0.0/8".parse().ok(), ..rule(2, "", Action::Allow) };
        let mut w = World::new(Mode::BlockChosen, vec![allow_one, address, rule(3, "a", Action::Block)]);
        w.lists.push((7, vec!["9.0.0.0/8".parse().unwrap()]));
        let p = w.plan();
        assert_eq!(p.classify(&conn("a", "9.9.9.9", 1)).why, Some(Why::Rule(1)));
        assert_eq!(p.classify(&conn("a", "9.9.9.8", 1)).why, Some(Why::Blocklist(7)));
        assert_eq!(p.classify(&conn("a", "8.8.8.8", 1)).why, Some(Why::Rule(2)));
        assert_eq!(p.classify(&conn("a", "7.7.7.7", 1)).why, Some(Why::Rule(3)));
    }

    #[test]
    fn temporary_allow_beats_the_lasting_rule_until_it_ends() {
        let hour = Rule { lifetime: Lifetime::Until(2000), ..rule(2, "a", Action::Allow) };
        let mut w = World::new(Mode::Ask, vec![rule(1, "a", Action::Block), hour]);
        assert!(w.plan().classify(&conn("a", "1.1.1.1", 1)).allowed);
        w.rules[1].lifetime = Lifetime::Until(1000);
        assert_eq!(w.plan().classify(&conn("a", "1.1.1.1", 1)).why, Some(Why::Rule(1)));
    }

    #[test]
    fn port_means_the_service_port() {
        let r = Rule { port: "443".parse().ok(), ..rule(1, "a", Action::Block) };
        let p = World::new(Mode::BlockChosen, vec![r]).plan();
        assert!(!p.classify(&conn("a", "1.1.1.1", 443)).allowed);
        assert!(p.classify(&conn("a", "1.1.1.1", 80)).allowed);
        let inbound = Conn { direction: Direction::In, local_port: 443, ..conn("a", "1.1.1.1", 9) };
        assert!(!p.classify(&inbound).allowed);
    }

    #[test]
    fn profile_schedule_and_disabled_rules() {
        let in_profile = Rule { profile: Some(5), ..rule(1, "a", Action::Block) };
        let mut w = World::new(Mode::BlockChosen, vec![in_profile]);
        assert!(w.plan().classify(&conn("a", "1.1.1.1", 1)).allowed);
        w.profile = Some(5);
        assert!(!w.plan().classify(&conn("a", "1.1.1.1", 1)).allowed);
        w.rules[0].schedule = Some(Schedule { days: 1, from: 0, to: 600 });
        assert!(w.plan().classify(&conn("a", "1.1.1.1", 1)).allowed);
        w.rules[0].schedule = Some(Schedule { days: 1, from: 0, to: 601 });
        assert!(!w.plan().classify(&conn("a", "1.1.1.1", 1)).allowed);
        w.rules[0].enabled = false;
        assert!(w.plan().classify(&conn("a", "1.1.1.1", 1)).allowed);
    }

    #[test]
    fn several_ports_and_places_in_one_rule() {
        let r = Rule { port: "80, 443, 6000-6010".parse().ok(), remote: "internet".parse().ok(), ..rule(1, "a", Action::Block) };
        let p = World::new(Mode::BlockChosen, vec![r]).plan();
        for (ip, port, allowed) in [("1.1.1.1", 443, false), ("1.1.1.1", 6005, false), ("1.1.1.1", 22, true), ("192.168.0.2", 443, true), ("2606:4700::1", 80, false), ("fe80::1", 80, true)] {
            assert_eq!(p.classify(&conn("a", ip, port)).allowed, allowed, "{ip} {port}");
        }
        // An address of one family says nothing about the other.
        let r = Rule { remote: "1.1.1.1".parse().ok(), ..rule(1, "a", Action::Block) };
        assert!(World::new(Mode::BlockChosen, vec![r]).plan().classify(&conn("a", "::5", 1)).allowed);
    }

    #[test]
    fn a_data_limit_works_once_it_is_used_up() {
        let with = |bytes| Rule { limit: Some(DataLimit { bytes, per: Per::Day }), ..rule(1, "a", Action::Block) };
        let w = |r| World::new(Mode::BlockChosen, vec![rule(2, "a", Action::Allow), r]).plan();
        assert!(w(with(1000)).classify(&conn("a", "1.1.1.1", 1)).allowed);
        assert_eq!(w(with(100)).classify(&conn("a", "1.1.1.1", 1)).why, Some(Why::Rule(1)), "and beats an allow rule");
    }

    #[test]
    fn large_blocklists_share_filters() {
        let mut w = World::new(Mode::BlockChosen, vec![]);
        let many = (0..2000u32).map(|n| format!("5.{}.{}.0", n / 256, n % 256).parse().unwrap()).collect();
        w.lists.push((1, many));
        assert!(w.plan().filters.iter().filter(|f| !f.permit).count() == 8);
        assert!(!w.plan().classify(&conn("a", "5.7.1.0", 1)).allowed);
    }

    fn any_rule() -> impl Strategy<Value = Rule> {
        let action = prop_oneof![Just(Action::Allow), Just(Action::Block), Just(Action::Ask)];
        let program = prop_oneof![Just(None), Just(Some("a")), Just(Some("b")), Just(Some("other"))];
        let dir = prop_oneof![Just(None), Just(Some(Direction::In)), Just(Some(Direction::Out))];
        let remote = prop_oneof![Just(None), Just(Some("0.0.0.0/0")), Just(Some("::/0")), Just(Some("1.0.0.0/8"))];
        (1i64..99, action, program, dir, remote, any::<bool>()).prop_map(|(id, action, program, direction, remote, port)| Rule {
            program: program.map(Into::into),
            direction,
            remote: remote.and_then(|r| r.parse().ok()),
            port: if port { "443".parse().ok() } else { None },
            ..rule(id, "", action)
        })
    }

    proptest! {
        /// The safety property behind every filter test on a real PC.
        #[test]
        fn scoped_plans_never_block_other_programs(rules in prop::collection::vec(any_rule(), 0..8), mode in 0..4usize, port: u16) {
            let mut w = World::new([Mode::Off, Mode::BlockChosen, Mode::Ask, Mode::BlockAll][mode], rules);
            w.lists.push((1, vec!["1.0.0.0/8".parse().unwrap()]));
            let scope = vec!["a".to_owned(), "b".to_owned()];
            w.scope = Some(scope.clone());
            let p = w.plan();
            prop_assert!(p.is_limited_to(&scope));
            for ip in ["1.1.1.1", "9.9.9.9", "2606:4700::1111"] {
                for direction in [Direction::In, Direction::Out] {
                    let verdict = p.classify(&Conn { direction, ..conn("other", ip, port) });
                    prop_assert!(verdict.allowed);
                }
            }
        }

        /// Within the scope the decision is the same as without one.
        #[test]
        fn scope_does_not_change_the_decision(rules in prop::collection::vec(any_rule(), 0..8), mode in 0..4usize) {
            let mut w = World::new([Mode::Off, Mode::BlockChosen, Mode::Ask, Mode::BlockAll][mode], rules);
            let free = w.plan();
            w.scope = Some(vec!["a".into(), "b".into()]);
            let scoped = w.plan();
            for ip in ["1.1.1.1", "9.9.9.9", "::2"] {
                for port in [80, 443] {
                    let c = conn("a", ip, port);
                    prop_assert_eq!(free.classify(&c).allowed, scoped.classify(&c).allowed);
                }
            }
        }
    }
}
