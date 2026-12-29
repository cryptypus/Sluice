use crate::address::{Places, Ports};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Milliseconds since 1970 (UTC).
pub type Millis = i64;

pub const HOUR_MS: Millis = 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Mode {
    /// No filters at all.
    Off,
    /// Everything is allowed except programs the user blocked.
    BlockChosen,
    /// New programs are blocked until the user answers.
    Ask,
    /// Only allowed programs may connect. No questions.
    BlockAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Direction {
    Out,
    In,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Action {
    Allow,
    Block,
    Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Protocol {
    Tcp,
    Udp,
}

impl Protocol {
    pub fn number(self) -> u8 {
        match self {
            Protocol::Tcp => 6,
            Protocol::Udp => 17,
        }
    }

    pub fn from_number(n: u8) -> Option<Self> {
        match n {
            6 => Some(Protocol::Tcp),
            17 => Some(Protocol::Udp),
            _ => None,
        }
    }
}

/// How long a rule lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind", content = "at", deny_unknown_fields)]
#[ts(export)]
pub enum Lifetime {
    Always,
    /// Ends at this time.
    Until(Millis),
    /// Ends when no process of the program is left.
    Process,
}

/// Days are bits, Monday = 1. Minutes count from local midnight, up to 1440. A window that
/// ends before it starts runs past midnight and belongs to the day it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Schedule {
    pub days: u8,
    pub from: u16,
    pub to: u16,
}

/// The rule begins to work once its program has moved this much data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DataLimit {
    /// Sent and received together.
    pub bytes: u64,
    pub per: Per,
}

/// The counter starts again at local midnight, on Monday or on the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Per {
    Day,
    Week,
    Month,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    /// 0 = Monday.
    pub weekday: u8,
    pub minute: u16,
}

impl Schedule {
    pub fn is_valid(&self) -> bool {
        self.days > 0 && self.days < 128 && self.from < 1440 && self.to <= 1440 && self.from != self.to
    }

    pub fn is_active(&self, now: LocalTime) -> bool {
        let on = |day: u8| self.days & (1 << (day % 7)) != 0;
        if self.from < self.to {
            on(now.weekday) && now.minute >= self.from && now.minute < self.to
        } else {
            (on(now.weekday) && now.minute >= self.from)
                || (on(now.weekday + 6) && now.minute < self.to)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Origin {
    /// Set in the app or the command line.
    User,
    /// Answer to a popup.
    Popup,
    Import,
    /// The file of an allowed program got a different signer.
    SignerChanged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Rule {
    pub id: i64,
    pub action: Action,
    /// Full path. None means every program.
    pub program: Option<String>,
    /// None means both.
    pub direction: Option<Direction>,
    #[ts(type = "string | null")]
    pub remote: Option<Places>,
    /// Remote port for outgoing, local port for incoming connections.
    #[ts(type = "string | null")]
    pub port: Option<Ports>,
    pub protocol: Option<Protocol>,
    pub lifetime: Lifetime,
    pub schedule: Option<Schedule>,
    /// Only applies while this profile is active.
    pub profile: Option<i64>,
    pub enabled: bool,
    pub created: Millis,
    pub origin: Origin,
    // Left out if not used, so that older versions can read all other rules.
    /// What the user calls it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[ts(optional, as = "Option<String>")]
    pub name: String,
    /// More times, besides `schedule`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Schedule>>")]
    pub more_times: Vec<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<DataLimit>,
}

impl Rule {
    pub fn for_program(program: &str, direction: Option<Direction>, action: Action) -> Self {
        Rule {
            id: 0,
            action,
            program: Some(program.to_owned()),
            direction,
            remote: None,
            port: None,
            protocol: None,
            lifetime: Lifetime::Always,
            schedule: None,
            profile: None,
            enabled: true,
            created: 0,
            origin: Origin::User,
            name: String::new(),
            more_times: vec![],
            limit: None,
        }
    }

    /// True if the rule names an address, a port or a protocol.
    pub fn is_specific(&self) -> bool {
        self.remote.is_some() || self.port.is_some() || self.protocol.is_some()
    }

    /// The plain "this program may / may not connect" rule shown in the list.
    pub fn is_plain(&self) -> bool {
        self.program.is_some()
            && !self.is_specific()
            && self.schedule.is_none()
            && self.more_times.is_empty()
            && self.limit.is_none()
            && self.profile.is_none()
    }

    /// Always, if no time is set.
    pub fn is_time(&self, now: LocalTime) -> bool {
        self.schedule.is_none() && self.more_times.is_empty()
            || self.schedule.iter().chain(&self.more_times).any(|s| s.is_active(now))
    }

    pub fn has_times(&self) -> bool {
        self.schedule.is_some() || !self.more_times.is_empty()
    }

    pub fn applies_to(&self, dir: Direction) -> bool {
        self.direction.is_none_or(|d| d == dir)
    }

    pub fn validate(&self) -> Result<(), String> {
        match &self.program {
            Some(p) if p.is_empty() || p.len() > 1024 || p.contains('\0') => {
                return Err("The program path is not valid.".into());
            }
            None if !self.is_specific() => {
                return Err("Choose a program, an address, a port or a protocol. A rule without any would cover everything; use a mode for that.".into());
            }
            None if self.lifetime == Lifetime::Process => {
                return Err("Only a rule for one program can end with its process.".into());
            }
            _ => {}
        }
        if self.schedule.iter().chain(&self.more_times).any(|s| !s.is_valid()) {
            return Err("Each time needs at least one day and two different times.".into());
        }
        if self.more_times.len() > 20 {
            return Err("A rule can have at most 21 times.".into());
        }
        if self.name.chars().count() > 80 || self.name.contains(char::is_control) {
            return Err("The name can have at most 80 characters.".into());
        }
        if let Some(limit) = &self.limit {
            if self.program.is_none() {
                return Err("A data limit counts what one program uses, so choose a program.".into());
            }
            if self.action == Action::Allow {
                return Err("A data limit can block or ask, but not allow.".into());
            }
            if limit.bytes == 0 {
                return Err("The data limit must be more than nothing.".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    /// Mode to use while the profile is active. None keeps the current one.
    pub mode: Option<Mode>,
    /// Names of Windows networks that switch to this profile.
    pub networks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind", content = "signer", deny_unknown_fields)]
#[ts(export)]
pub enum Signature {
    /// Valid signature from this publisher.
    Valid(String),
    Unsigned,
    /// Signed, but the signature does not check out.
    Invalid,
    /// The file could not be read or has not been checked yet.
    Unknown,
}

impl Signature {
    pub fn signer(&self) -> Option<&str> {
        match self {
            Signature::Valid(s) => Some(s),
            _ => None,
        }
    }
}

/// One connection, as seen or as asked about in the simulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conn {
    pub direction: Direction,
    /// App id: the lower-case NT path that Windows uses.
    pub app: String,
    pub remote: std::net::IpAddr,
    pub remote_port: u16,
    pub local_port: u16,
    pub protocol: u8,
    pub loopback: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(weekday: u8, minute: u16) -> LocalTime {
        LocalTime { weekday, minute }
    }

    #[test]
    fn schedule_within_a_day() {
        let s = Schedule { days: 0b1, from: 540, to: 1020 };
        assert!(s.is_active(at(0, 540)));
        assert!(!s.is_active(at(0, 1020)));
        assert!(!s.is_active(at(1, 600)));
    }

    #[test]
    fn schedule_past_midnight_belongs_to_the_day_it_began() {
        // Sunday 22:00 to 06:00
        let s = Schedule { days: 0b100_0000, from: 1320, to: 360 };
        assert!(s.is_active(at(6, 1400)));
        assert!(s.is_active(at(0, 100)));
        assert!(!s.is_active(at(6, 100)));
        assert!(!s.is_active(at(0, 360)));
    }

    #[test]
    fn a_rule_must_not_cover_everything() {
        let mut r = Rule::for_program("x", None, Action::Block);
        assert!(r.validate().is_ok());
        r.program = None;
        assert!(r.validate().is_err());
        r.port = "443".parse().ok();
        assert!(r.validate().is_ok());
    }

    #[test]
    fn several_times_and_whole_days() {
        let mut r = Rule::for_program("x", None, Action::Block);
        assert!(r.is_time(at(3, 700)) && r.is_plain());
        r.more_times = vec![Schedule { days: 0b110_0000, from: 0, to: 1440 }, Schedule { days: 0b1_1111, from: 1080, to: 1200 }];
        assert!(r.validate().is_ok() && !r.is_plain());
        assert!(r.is_time(at(5, 0)) && r.is_time(at(6, 1439)) && r.is_time(at(0, 1080)));
        assert!(!r.is_time(at(0, 1000)) && !r.is_time(at(4, 1200)));
        r.more_times.push(Schedule { days: 0, from: 0, to: 1 });
        assert!(r.validate().is_err());
    }

    #[test]
    fn data_limits_need_a_program_to_count() {
        let mut r = Rule { limit: Some(DataLimit { bytes: 5, per: Per::Day }), ..Rule::for_program("x", None, Action::Block) };
        assert!(r.validate().is_ok() && !r.is_plain());
        assert!(Rule { action: Action::Allow, ..r.clone() }.validate().is_err());
        assert!(Rule { program: None, port: "1".parse().ok(), ..r.clone() }.validate().is_err());
        r.limit = Some(DataLimit { bytes: 0, per: Per::Day });
        assert!(r.validate().is_err());
    }

    #[test]
    fn a_simple_rule_is_stored_as_older_versions_know_it() {
        let r = Rule { remote: "1.2.3.4".parse().ok(), ..Rule::for_program("x", None, Action::Block) };
        let v = serde_json::to_value(r).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 13);
        assert_eq!(v["remote"], "1.2.3.4");
    }

    #[test]
    fn unknown_rule_fields_are_rejected() {
        let mut v = serde_json::to_value(Rule::for_program("x", None, Action::Block)).unwrap();
        assert!(serde_json::from_value::<Rule>(v.clone()).is_ok());
        v["extra"] = 1.into();
        assert!(serde_json::from_value::<Rule>(v).is_err());
    }
}
