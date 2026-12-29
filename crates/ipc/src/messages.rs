use serde::{Deserialize, Serialize};
use sluice_core::check::Finding;
use sluice_core::plan::Why;
use sluice_core::*;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub v: u32,
    pub id: u64,
    pub request: Request,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// 0 if the request could not be read.
    pub id: u64,
    pub result: Result<Reply, Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Failure {
    pub kind: FailureKind,
    /// A full sentence for the user.
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FailureKind {
    /// Allowed only with administrator approval.
    NeedsAdmin,
    /// The request makes no sense or names something that does not exist.
    Invalid,
    Version,
    /// The service cannot be reached.
    Unreachable,
    /// Something broke on our side.
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "cmd", content = "args", deny_unknown_fields)]
#[ts(export)]
pub enum Request {
    Status {},
    /// Answers when something changed since `seen`, or when the time is up.
    Wait { seen: Revisions, timeout_ms: u32 },

    SetMode { mode: Mode },
    /// Removes all filters for some minutes.
    Pause { minutes: u16 },
    Resume {},
    /// Mode "Off": removes all filters at once.
    AllowEverything {},

    Programs {},
    Program { id: i64 },
    /// None removes the rule, so the mode decides again.
    SetAccess { programs: Vec<i64>, direction: Option<Direction>, action: Option<Action>, lifetime: Lifetime },
    SetNote { program: i64, note: String },
    SetGroup { programs: Vec<i64>, group: String },
    ForgetPrograms { programs: Vec<i64> },

    Waiting {},
    Answer { program: i64, answer: Answer },

    Rules {},
    /// Adds the rule (id 0) or replaces the one with the same id.
    SaveRule { rule: Rule },
    /// Adds several rules in one step, or none.
    SaveRules { rules: Vec<Rule> },
    /// What this rule would do, without saving it.
    PreviewRule { rule: Rule },
    /// Ends the first setup. Without choices, everything stays as it is.
    FinishSetup { setup: Option<Setup> },
    DeleteRules { ids: Vec<i64> },
    Undo {},
    CheckRules {},
    Simulate { question: Question },

    Connections {},
    History {
        program: Option<i64>,
        allowed: Option<bool>,
        text: Option<String>,
        before: Option<i64>,
        /// Only minutes from this time on, and before that one.
        #[serde(default)]
        #[ts(optional)]
        since: Option<Millis>,
        #[serde(default)]
        #[ts(optional)]
        until: Option<Millis>,
        limit: u32,
    },
    Usage { days: u16 },
    /// Sums for charts, from a time until now, in steps of this many minutes.
    Summary { since: Millis, step_minutes: u32, program: Option<i64> },
    /// Bytes per second during the last minutes.
    Speed {},
    Alerts {},

    Profiles {},
    SaveProfile { profile: Profile },
    DeleteProfile { id: i64 },
    SwitchProfile { id: Option<i64> },

    Snapshots {},
    SaveSnapshot { name: String },
    RestoreSnapshot { id: i64 },
    DeleteSnapshot { id: i64 },

    Blocklists {},
    ImportBlocklist { name: String, text: String },
    EnableBlocklist { id: i64, enabled: bool },
    DeleteBlocklist { id: i64 },

    Export {},
    Import { config: Config },

    Settings {},
    SetSettings { settings: Settings },
    Log { lines: u16 },
    /// Stops the service. Windows starts it again within seconds.
    Restart {},
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind", content = "data")]
#[ts(export)]
pub enum Reply {
    /// Done. The text says what happened, for a short message in the app.
    Done(String),
    Status(Status),
    Changed(Revisions),
    Programs(Vec<ProgramRow>),
    Program(Box<ProgramDetails>),
    Waiting(Vec<Waiting>),
    Rules(Vec<Rule>),
    Findings(Vec<Finding>),
    Decision(Decision),
    Preview(Preview),
    Connections(Vec<LiveConnection>),
    History(Vec<HistoryRow>),
    Usage(Vec<UsageRow>),
    Summary(Summary),
    Speed(Speed),
    Alerts(Vec<AlertRow>),
    Profiles(Vec<Profile>),
    Snapshots(Vec<SnapshotRow>),
    Blocklists(Vec<BlocklistRow>),
    Config(Config),
    Settings(Settings),
    Log(Vec<String>),
}

/// Counters that go up when a part of the state changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Revisions {
    pub status: u32,
    pub programs: u32,
    pub rules: u32,
    pub activity: u32,
    pub waiting: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Status {
    pub version: String,
    pub mode: Mode,
    /// Filters are in place as the mode demands.
    pub protecting: bool,
    pub paused_until: Option<Millis>,
    /// What is wrong, as full sentences for the user.
    pub problems: Vec<Problem>,
    /// Programs with a lasting block.
    pub blocked_programs: u32,
    /// Programs waiting for an answer.
    pub waiting: u32,
    pub filters: u32,
    pub profile: Option<i64>,
    pub networks: Vec<String>,
    pub started: Millis,
    /// The rights of the client that asked.
    pub may_edit: bool,
    pub undo: Option<String>,
    /// Somebody has been through the first setup, or has skipped it.
    pub setup_done: bool,
    /// Set while the service only looks at programs in one folder, for tests.
    pub limited_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
#[ts(export)]
pub enum Problem {
    /// Filters could not be applied. Protection is off.
    Filters(String),
    /// The database was damaged and replaced. The old file is at this path.
    Database(String),
    /// Traffic events are missing, so the list of programs is incomplete.
    Traffic(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProgramRow {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub signature: Signature,
    pub last_seen: Millis,
    /// The user's rule per direction. None: the mode decides.
    pub outgoing: Option<Action>,
    pub incoming: Option<Action>,
    /// Set if the rule above ends by itself.
    pub ends: Option<Lifetime>,
    /// There are more rules for this program, for addresses, ports or times.
    pub more_rules: bool,
    pub note: String,
    pub group: String,
    pub waiting: bool,
    /// Windows needs it, so it is never blocked.
    pub essential: bool,
    /// One digit per minute, oldest first: 1 allowed, 2 blocked, 3 both.
    /// Empty if nothing happened in the last hour.
    pub strip: String,
    pub blocked: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProgramDetails {
    pub row: ProgramRow,
    pub sha256: String,
    pub size: u64,
    pub modified: Millis,
    pub first_seen: Millis,
    pub missing: bool,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Answer {
    AllowOnce,
    AllowHour,
    AllowAlways,
    KeepBlocking,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Waiting {
    pub program: i64,
    pub name: String,
    pub path: String,
    pub signature: Signature,
    /// The signer before the file changed, if that is why we ask.
    pub signer_before: Option<Signature>,
    /// Name of the program that started it, if known.
    pub parent: Option<String>,
    pub since: Millis,
    /// Newest first, limited to a few.
    pub attempts: Vec<Attempt>,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Attempt {
    pub direction: Direction,
    pub remote: String,
    pub port: u16,
    pub protocol: u8,
    pub count: u32,
    /// The name that was looked up for this address last. A hint, not proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LiveConnection {
    pub program: Option<i64>,
    pub name: String,
    pub pid: u32,
    pub protocol: Protocol,
    pub local: String,
    pub local_port: u16,
    pub remote: Option<String>,
    pub remote_port: Option<u16>,
    /// The name that was looked up for this address last. A hint, not proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HistoryRow {
    pub id: i64,
    /// Start of the minute.
    pub at: Millis,
    pub program: i64,
    pub name: String,
    pub direction: Direction,
    pub remote: String,
    pub port: u16,
    pub protocol: u8,
    pub allowed: bool,
    pub count: u32,
    pub why: Option<Why>,
    /// The name that was looked up for this address last. A hint, not proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UsageRow {
    /// Midnight, local time, at the start of the day.
    pub day: Millis,
    pub program: i64,
    pub name: String,
    pub sent: u64,
    pub received: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Summary {
    /// Every step since the start, oldest first, also those without traffic.
    pub steps: Vec<Step>,
    /// Programs that did something, the busiest first.
    pub programs: Vec<ProgramSum>,
    /// The addresses with the most connections and attempts.
    pub addresses: Vec<AddressSum>,
    /// Programs seen for the first time, newest first.
    pub new_programs: Vec<NewProgram>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Step {
    pub at: Millis,
    /// Connections, and attempts that were blocked.
    pub allowed: u32,
    pub blocked: u32,
    pub sent: u64,
    pub received: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProgramSum {
    pub program: i64,
    pub name: String,
    pub path: String,
    pub allowed: u32,
    pub blocked: u32,
    pub sent: u64,
    pub received: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AddressSum {
    pub remote: String,
    pub allowed: u32,
    pub blocked: u32,
    /// The name that was looked up for this address last. A hint, not proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NewProgram {
    pub program: i64,
    pub name: String,
    pub path: String,
    pub first_seen: Millis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Speed {
    /// Milliseconds between two samples.
    pub step_ms: u32,
    /// Bytes per second, sent and received, oldest first.
    pub samples: Vec<(u64, u64)>,
    /// The programs that are busy now, fastest first.
    pub programs: Vec<ProgramSpeed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProgramSpeed {
    pub program: i64,
    pub name: String,
    pub path: String,
    pub sent: u64,
    pub received: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AlertRow {
    pub id: i64,
    pub at: Millis,
    pub program: i64,
    pub name: String,
    pub before: Signature,
    pub after: Signature,
    pub asked_again: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SnapshotRow {
    pub id: i64,
    pub at: Millis,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BlocklistRow {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub added: Millis,
    /// Addresses, networks and ranges after merging.
    pub entries: u32,
}

/// What is chosen in the first setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Setup {
    pub mode: Mode,
    pub rules: Vec<Rule>,
    pub settings: Settings,
}

/// What a rule would have met in the last days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Preview {
    pub days: u32,
    /// Connections in the history that the rule covers.
    pub matched: u32,
    /// All connections of the same programs, for comparison.
    pub of: u32,
    /// How many programs the rule touches.
    pub programs: u32,
    /// The addresses that it covers most often.
    pub addresses: Vec<AddressSum>,
    /// Bytes that count towards the data limit already.
    pub used: Option<u64>,
    /// The rule would have an effect right now.
    pub active: bool,
    /// Rules that do the same or decide otherwise. The new rule has the
    /// number 0 here, unless it was saved before.
    pub findings: Vec<Finding>,
}

/// A connection to try out against the rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Question {
    pub program: String,
    pub direction: Direction,
    #[ts(type = "string")]
    pub remote: std::net::IpAddr,
    /// Remote port for outgoing, local port for incoming connections.
    pub port: u16,
    pub protocol: Protocol,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Decision {
    pub allowed: bool,
    pub ask: bool,
    pub why: Option<Why>,
}

/// Everything that can be carried to another PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Config {
    pub sluice: u32,
    pub mode: Mode,
    pub rules: Vec<Rule>,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Settings {
    /// Changing the mode, pausing and the like need administrator approval.
    pub admin_approval: bool,
    /// Installing Sluice was the approval for its own app. Off: it is asked
    /// each time, like any other program.
    #[serde(default = "yes")]
    pub trust_app: bool,
    pub history_days: u16,
    /// Remember which name was looked up for an address. Off unless chosen,
    /// because it tells which web sites were visited.
    #[serde(default)]
    pub names: bool,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings { admin_approval: true, trust_app: true, history_days: 30, names: false }
    }
}

/// What a client must be to send a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Right {
    /// Any user who is signed in.
    Read,
    /// A member of the Administrators group, elevated or not.
    Edit,
    /// Elevated, unless the user turned the approval off.
    Approve,
}

fn opens_everything(rule: &Rule) -> bool {
    rule.program.is_none() && rule.action == Action::Allow
}

impl Request {
    pub fn right(&self) -> Right {
        use Request::*;
        match self {
            Status {} | Wait { .. } | Programs {} | Program { .. } | Waiting {} | Rules {} | CheckRules {} | PreviewRule { .. }
            | Simulate { .. } | Connections {} | History { .. } | Usage { .. } | Summary { .. } | Speed {} | Alerts {} | Profiles {}
            | Snapshots {} | Blocklists {} | Export {} | Settings {} | Log { .. } => Right::Read,

            // An allow rule without a program can open everything, like a mode.
            SaveRule { rule } if opens_everything(rule) => Right::Approve,
            SaveRules { rules } if rules.iter().any(opens_everything) => Right::Approve,
            FinishSetup { setup: Some(_) } => Right::Approve,

            Resume {} | SetAccess { .. } | SetNote { .. } | SetGroup { .. } | ForgetPrograms { .. } | Answer { .. }
            | SaveRule { .. } | SaveRules { .. } | FinishSetup { setup: None } | DeleteRules { .. } | Undo {} | SaveSnapshot { .. } | DeleteSnapshot { .. }
            | ImportBlocklist { .. } | EnableBlocklist { .. } | DeleteBlocklist { .. } => Right::Edit,

            SetMode { .. } | Pause { .. } | AllowEverything {} | SaveProfile { .. } | DeleteProfile { .. }
            | SwitchProfile { .. } | RestoreSnapshot { .. } | Import { .. } | SetSettings { .. } | Restart {} => Right::Approve,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::decode_request;
    use proptest::prelude::*;

    fn decode(text: &str) -> Result<Request, FailureKind> {
        decode_request(text.as_bytes()).map(|e| e.request).map_err(|e| e.1.kind)
    }

    #[test]
    fn reads_good_requests() {
        assert_eq!(decode(r#"{"v":1,"id":1,"request":{"cmd":"status","args":{}}}"#), Ok(Request::Status {}));
        assert_eq!(
            decode(r#"{"v":1,"id":1,"request":{"cmd":"set_mode","args":{"mode":"ask"}}}"#),
            Ok(Request::SetMode { mode: Mode::Ask })
        );
    }

    #[test]
    fn refuses_anything_unknown() {
        for bad in [
            r#"{"v":1,"id":1,"request":{"cmd":"status","args":{"x":1}}}"#,
            r#"{"v":1,"id":1,"extra":0,"request":{"cmd":"status","args":{}}}"#,
            r#"{"v":1,"id":1,"request":{"cmd":"status","args":{},"more":1}}"#,
            r#"{"v":1,"id":1,"request":{"cmd":"set_mode","args":{"mode":"ask","force":true}}}"#,
            r#"{"v":1,"id":1,"request":{"cmd":"set_mode","args":{"mode":"destroy"}}}"#,
            r#"{"v":1,"id":1,"request":{"cmd":"format_disk","args":{}}}"#,
            r#"{"v":1,"id":-1,"request":{"cmd":"status","args":{}}}"#,
            r#"[]"#,
            "",
            "\u{0}",
        ] {
            assert_eq!(decode(bad), Err(FailureKind::Invalid), "{bad}");
        }
    }

    #[test]
    fn another_version_is_named_as_the_reason() {
        assert_eq!(decode(r#"{"v":2,"id":1,"request":{"cmd":"new","args":{}},"new":1}"#), Err(FailureKind::Version));
    }

    #[test]
    fn opening_everything_needs_approval() {
        let mut rule = Rule::for_program("a", None, Action::Allow);
        assert_eq!(Request::SaveRule { rule: rule.clone() }.right(), Right::Edit);
        rule.program = None;
        rule.remote = "0.0.0.0/0".parse().ok();
        assert_eq!(Request::SaveRules { rules: vec![rule.clone()] }.right(), Right::Approve);
        assert_eq!(Request::SaveRule { rule }.right(), Right::Approve);
        assert_eq!(Request::FinishSetup { setup: None }.right(), Right::Edit);
        assert_eq!(Request::AllowEverything {}.right(), Right::Approve);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn random_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            prop_assert!(decode_request(&bytes).is_err());
        }

        /// Cuts, flips and doubles parts of a real message.
        #[test]
        fn damaged_messages_never_panic(at in 0usize..400, byte: u8, cut in 0usize..400, dup in 0usize..400) {
            let rule = Rule { remote: "10.0.0.0/8".parse().ok(), port: "1-9".parse().ok(),
                schedule: Some(Schedule { days: 1, from: 1, to: 2 }), limit: Some(DataLimit { bytes: 1, per: Per::Day }), ..Rule::for_program(r"C:\a.exe", None, Action::Block) };
            let mut m = serde_json::to_vec(&Envelope { v: 1, id: 1, request: Request::SaveRule { rule } }).unwrap();
            if at < m.len() { m[at] = byte; }
            if dup < m.len() { let tail = m[dup..].to_vec(); m.extend(tail); }
            m.truncate(cut.max(1));
            let _ = decode_request(&m);
        }
    }
}
