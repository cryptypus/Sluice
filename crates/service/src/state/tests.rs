use super::*;
use sluice_core::plan::FilterSpec;
use sluice_platform::{Error, Result as WinResult};
use std::sync::Arc;

#[derive(Default)]
struct Windows {
    filters: HashMap<u64, FilterSpec>,
    next: u64,
    broken: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Windows>>);

impl Engine for Fake {
    fn change(&mut self, remove: &[u64], add: &[&FilterSpec]) -> WinResult<Vec<u64>> {
        let mut w = self.0.lock().unwrap();
        if w.broken {
            return Err(Error::new("test", 5));
        }
        remove.iter().for_each(|id| drop(w.filters.remove(id)));
        Ok(add
            .iter()
            .map(|f| {
                w.next += 1;
                let id = w.next;
                w.filters.insert(id, (*f).clone());
                id
            })
            .collect())
    }
    fn reopen(&mut self) -> WinResult<()> {
        self.0.lock().unwrap().filters.clear();
        Ok(())
    }
    fn count(&self) -> WinResult<usize> {
        Ok(self.0.lock().unwrap().filters.len())
    }
}

const NOTEPAD: &str = r"C:\Windows\System32\notepad.exe";
const CURL: &str = r"C:\Windows\System32\curl.exe";

struct Bed {
    s: State,
    windows: Fake,
}

impl Bed {
    fn new() -> Self {
        let windows = Fake::default();
        let mut s = State::new(Database::in_memory().unwrap(), None, None).unwrap();
        s.attach(Box::new(windows.clone()));
        Bed { s, windows }
    }

    fn ok(&mut self, r: Request) -> Reply {
        self.s.handle(Admin::Elevated, r).unwrap()
    }

    fn row(&mut self, id: i64) -> ProgramRow {
        let Reply::Program(p) = self.ok(Request::Program { id }) else { panic!() };
        p.row
    }

    fn set(&mut self, id: i64, direction: Option<Direction>, action: Option<Action>, lifetime: Lifetime) {
        self.ok(Request::SetAccess { programs: vec![id], direction, action, lifetime });
    }

    /// What Windows would do with an outgoing connection.
    fn connects(&self, path: &str) -> bool {
        let filters = self.windows.0.lock().unwrap().filters.values().cloned().collect();
        let conn = Conn {
            direction: Direction::Out,
            app: app_id(path).unwrap(),
            remote: "1.1.1.1".parse().unwrap(),
            remote_port: 443,
            local_port: 5000,
            protocol: 6,
            loopback: false,
        };
        Plan { filters }.classify(&conn).allowed
    }

    /// Reports the attempt like Windows does, if it is blocked.
    fn attempt(&mut self, path: &str) {
        let app = app_id(path).unwrap();
        let hit = {
            let w = self.windows.0.lock().unwrap();
            let matching = w.filters.iter().filter(|(_, f)| {
                f.direction == Direction::Out && !f.v6 && !f.loopback && f.app.as_ref().is_none_or(|a| *a == app)
                    && f.local_port.is_none()
            });
            matching.max_by_key(|(_, f)| f.weight).filter(|(_, f)| !f.permit).map(|(id, _)| *id)
        };
        if let Some(filter) = hit {
            let remote = "1.1.1.1".parse().unwrap();
            self.s.on_blocked(Blocked { filter, app, remote, remote_port: 443, local_port: 5000, protocol: 6 });
        }
    }

    fn waiting(&mut self) -> Vec<Waiting> {
        let Reply::Waiting(w) = self.ok(Request::Waiting {}) else { panic!() };
        w
    }

    fn rules(&mut self) -> Vec<Rule> {
        let Reply::Rules(r) = self.ok(Request::Rules {}) else { panic!() };
        r
    }
}

#[test]
fn blocks_one_program_and_undoes_it() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    b.set(id, None, Some(Action::Block), Lifetime::Always);
    assert!(!b.connects(NOTEPAD) && b.connects(CURL));
    assert_eq!(b.row(id).outgoing, Some(Action::Block));
    b.ok(Request::Undo {});
    assert!(b.connects(NOTEPAD));
    assert_eq!(b.row(id).outgoing, None);
    assert!(b.s.handle(Admin::Elevated, Request::Undo {}).is_err());
}

#[test]
fn directions_split_and_join() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    b.set(id, None, Some(Action::Block), Lifetime::Always);
    b.set(id, Some(Direction::Out), Some(Action::Allow), Lifetime::Always);
    let row = b.row(id);
    assert_eq!((row.outgoing, row.incoming), (Some(Action::Allow), Some(Action::Block)));
    b.set(id, Some(Direction::In), Some(Action::Allow), Lifetime::Always);
    assert_eq!(b.rules().len(), 1);
    b.set(id, Some(Direction::In), None, Lifetime::Always);
    let row = b.row(id);
    assert_eq!((row.outgoing, row.incoming), (Some(Action::Allow), None));
}

#[test]
fn asking_blocks_first_and_each_answer_does_what_it_says() {
    for (answer, connects, lasting) in [
        (Answer::AllowOnce, true, false),
        (Answer::AllowHour, true, false),
        (Answer::AllowAlways, true, true),
        (Answer::KeepBlocking, false, true),
    ] {
        let mut b = Bed::new();
        b.ok(Request::SetMode { mode: Mode::Ask });
        assert!(!b.connects(NOTEPAD));
        for _ in 0..5 {
            b.attempt(NOTEPAD);
        }
        let w = b.waiting();
        assert_eq!((w.len(), w[0].total, w[0].attempts.len(), w[0].attempts[0].count), (1, 5, 1, 5));
        let id = w[0].program;
        assert!(b.row(id).waiting);
        b.ok(Request::Answer { program: id, answer });
        assert_eq!(b.connects(NOTEPAD), connects, "{answer:?}");
        assert!(b.waiting().is_empty());
        let row = b.row(id);
        assert_eq!(row.ends.is_none(), lasting);
        assert_eq!(row.incoming, None, "nobody asked about incoming connections");
        assert!(b.s.handle(Admin::Elevated, Request::Answer { program: id, answer }).is_err());
    }
}

#[test]
fn an_hour_ends_and_the_rule_from_before_comes_back() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    b.set(id, None, Some(Action::Block), Lifetime::Always);
    b.set(id, None, Some(Action::Allow), Lifetime::Until(now_ms() + 30));
    assert!(b.connects(NOTEPAD));
    std::thread::sleep(Duration::from_millis(50));
    b.s.tick();
    assert!(!b.connects(NOTEPAD));
    assert_eq!(b.rules().len(), 1);
}

#[test]
fn allow_once_ends_with_the_process() {
    let mut b = Bed::new();
    b.ok(Request::SetMode { mode: Mode::Ask });
    let dir = std::env::temp_dir().join(format!("sluice-once-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("once.exe");
    std::fs::copy(r"C:\Windows\System32\ping.exe", &exe).unwrap();
    let path = paths::canonical(exe.to_str().unwrap()).unwrap();
    let id = b.s.program(&path).unwrap();
    let mut child = std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    b.set(id, Some(Direction::Out), Some(Action::Allow), Lifetime::Process);
    b.s.tick();
    assert!(b.connects(&path));
    child.kill().unwrap();
    child.wait().unwrap();
    b.s.tick();
    assert!(!b.connects(&path));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn allow_everything_removes_all_filters_at_once() {
    let mut b = Bed::new();
    b.ok(Request::SetMode { mode: Mode::BlockAll });
    assert!(!b.connects(NOTEPAD));
    b.ok(Request::AllowEverything {});
    assert!(b.windows.0.lock().unwrap().filters.is_empty());
    let Reply::Status(s) = b.ok(Request::Status {}) else { panic!() };
    assert_eq!((s.mode, s.protecting, s.filters), (Mode::Off, false, 0));
}

#[test]
fn a_pause_opens_everything_and_ends() {
    let mut b = Bed::new();
    b.ok(Request::SetMode { mode: Mode::BlockAll });
    b.ok(Request::Pause { minutes: 15 });
    assert!(b.connects(NOTEPAD));
    b.s.paused_until = Some(now_ms() - 1);
    b.s.tick();
    assert!(!b.connects(NOTEPAD));
    assert!(b.s.handle(Admin::Elevated, Request::Pause { minutes: 0 }).is_err());
}

#[test]
fn rights_are_enforced() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    let block = Request::SetAccess { programs: vec![id], direction: None, action: Some(Action::Block), lifetime: Lifetime::Always };
    let denied = |r: Outcome| r.unwrap_err().kind == FailureKind::NeedsAdmin;
    assert!(b.s.handle(Admin::No, Request::Programs {}).is_ok());
    assert!(denied(b.s.handle(Admin::No, block.clone())));
    assert!(b.s.handle(Admin::Member, block).is_ok());
    assert!(denied(b.s.handle(Admin::Member, Request::AllowEverything {})));
    let settings = Settings { admin_approval: false, trust_app: true, history_days: 30, names: true };
    assert!(denied(b.s.handle(Admin::Member, Request::SetSettings { settings: settings.clone() })));
    b.ok(Request::SetSettings { settings });
    assert!(b.s.handle(Admin::Member, Request::AllowEverything {}).is_ok());
    assert!(denied(b.s.handle(Admin::No, Request::AllowEverything {})));
}

#[test]
fn undo_cannot_bring_back_what_needed_approval() {
    let mut b = Bed::new();
    let rule = Rule { program: None, remote: "0.0.0.0/0".parse().ok(), ..Rule::for_program("", None, Action::Allow) };
    b.ok(Request::SaveRule { rule });
    let id = b.rules()[0].id;
    assert!(b.s.handle(Admin::Member, Request::DeleteRules { ids: vec![id] }).is_ok());
    assert_eq!(b.s.handle(Admin::Member, Request::Undo {}).unwrap_err().kind, FailureKind::NeedsAdmin);
    b.ok(Request::Undo {});
    assert_eq!(b.rules().len(), 1);
}

#[test]
fn windows_components_are_never_blocked() {
    let mut b = Bed::new();
    let id = b.s.program(r"C:\Windows\System32\svchost.exe").unwrap();
    let r = Request::SetAccess { programs: vec![id], direction: None, action: Some(Action::Block), lifetime: Lifetime::Always };
    assert!(b.s.handle(Admin::Elevated, r).is_err());
    let rule = Rule::for_program(r"c:\windows\SYSTEM32\svchost.exe", None, Action::Block);
    assert!(b.s.handle(Admin::Elevated, Request::SaveRule { rule }).is_err());
    b.ok(Request::SetMode { mode: Mode::BlockAll });
    assert!(b.connects(r"C:\Windows\System32\svchost.exe"));
}

#[test]
fn a_failed_change_keeps_rules_and_filters_as_they_were() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    b.set(id, None, Some(Action::Block), Lifetime::Always);
    let before = b.rules();
    b.windows.0.lock().unwrap().broken = true;
    let other = b.s.program(CURL).unwrap();
    let r = Request::SetAccess { programs: vec![other], direction: None, action: Some(Action::Block), lifetime: Lifetime::Always };
    assert!(b.s.handle(Admin::Elevated, r).is_err());
    assert_eq!(b.rules(), before);
    let Reply::Status(s) = b.ok(Request::Status {}) else { panic!() };
    assert!(!s.protecting && matches!(s.problems[..], [Problem::Filters(_)]));
    assert_eq!(s.undo.as_deref(), Some("Block notepad.exe"), "the failed step must not be offered for undo");

    b.windows.0.lock().unwrap().broken = false;
    b.ok(Request::Resume {});
    assert!(!b.connects(NOTEPAD) && b.connects(CURL));
}

#[test]
fn filters_removed_by_the_rescue_tool_stay_away_until_asked() {
    let mut b = Bed::new();
    b.ok(Request::SetMode { mode: Mode::BlockAll });
    b.windows.0.lock().unwrap().filters.clear();
    b.s.check_filters();
    b.s.tick();
    assert!(b.connects(NOTEPAD));
    let Reply::Status(s) = b.ok(Request::Status {}) else { panic!() };
    assert!(!s.protecting && !s.problems.is_empty());
    b.ok(Request::Resume {});
    assert!(!b.connects(NOTEPAD));
}

fn inspection(signer: &str, hash: &str) -> Inspection {
    Inspection { name: "Test".into(), signature: Signature::Valid(signer.into()), sha256: hash.into(), size: 1, modified: 1 }
}

#[test]
fn another_signer_asks_again_but_a_block_stays() {
    let mut b = Bed::new();
    let (allowed, blocked) = (b.s.program(NOTEPAD).unwrap(), b.s.program(CURL).unwrap());
    b.set(allowed, None, Some(Action::Allow), Lifetime::Always);
    b.set(blocked, None, Some(Action::Block), Lifetime::Always);
    for id in [allowed, blocked] {
        b.s.inspected(id, inspection("Good", "1"));
        b.s.inspected(id, inspection("Good", "2"));
    }
    assert_eq!(b.row(allowed).outgoing, Some(Action::Allow), "an update by the same signer is fine");
    for id in [allowed, blocked] {
        b.s.inspected(id, inspection("Other", "3"));
    }
    assert_eq!(b.row(allowed).outgoing, Some(Action::Ask));
    assert_eq!(b.row(blocked).outgoing, Some(Action::Block));
    assert!(!b.connects(NOTEPAD) && !b.connects(CURL));
    b.attempt(NOTEPAD);
    assert_eq!(b.waiting()[0].signer_before, Some(Signature::Valid("Good".into())));
    let Reply::Alerts(alerts) = b.ok(Request::Alerts {}) else { panic!() };
    assert_eq!(alerts.iter().map(|a| a.asked_again).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn a_damaged_database_starts_in_off() {
    let mut s = State::new(Database::in_memory().unwrap(), Some("old.db".into()), None).unwrap();
    s.attach(Box::new(Fake::default()));
    let Reply::Status(status) = s.handle(Admin::No, Request::Status {}).unwrap() else { panic!() };
    assert_eq!(status.mode, Mode::Off);
    assert_eq!(status.problems, [Problem::Database("old.db".into())]);
    s.handle(Admin::Elevated, Request::SetMode { mode: Mode::Ask }).unwrap();
    let Reply::Status(status) = s.handle(Admin::No, Request::Status {}).unwrap() else { panic!() };
    assert!(status.problems.is_empty());
}

#[test]
fn profiles_switch_rules_and_mode_by_network() {
    let mut b = Bed::new();
    let profile = Profile { id: 0, name: "Public".into(), mode: Some(Mode::BlockAll), networks: vec!["Cafe".into()] };
    b.ok(Request::SaveProfile { profile });
    b.s.on_networks(vec!["Home".into()]);
    assert!(b.connects(NOTEPAD));
    b.s.on_networks(vec!["Cafe".into()]);
    assert!(!b.connects(NOTEPAD));
    let id = b.s.profile.unwrap();
    b.ok(Request::DeleteProfile { id });
    assert_eq!(b.s.profile, None);
}

#[test]
fn blocklists_apply_and_can_be_switched_off() {
    let mut b = Bed::new();
    b.ok(Request::ImportBlocklist { name: "Test".into(), text: "1.1.1.0/24\nnonsense\n".into() });
    assert!(!b.connects(CURL));
    let id = b.s.blocklists[0].id;
    b.ok(Request::EnableBlocklist { id, enabled: false });
    assert!(b.connects(CURL));
    b.ok(Request::EnableBlocklist { id, enabled: true });
    b.ok(Request::DeleteBlocklist { id });
    assert!(b.connects(CURL));
    assert!(b.s.handle(Admin::Elevated, Request::ImportBlocklist { name: "x".into(), text: "#".into() }).is_err());
}

#[test]
fn snapshots_export_and_import() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    b.set(id, None, Some(Action::Block), Lifetime::Always);
    b.ok(Request::SaveSnapshot { name: "Before".into() });
    let Reply::Config(config) = b.ok(Request::Export {}) else { panic!() };
    b.set(id, None, None, Lifetime::Always);
    assert!(b.connects(NOTEPAD));
    let Reply::Snapshots(list) = b.ok(Request::Snapshots {}) else { panic!() };
    b.ok(Request::RestoreSnapshot { id: list[0].id });
    assert!(!b.connects(NOTEPAD));

    let mut fresh = Bed::new();
    fresh.ok(Request::Import { config: config.clone() });
    assert!(!fresh.connects(NOTEPAD));
    assert_eq!(fresh.rules()[0].origin, Origin::Import);
    let mut bad = config;
    bad.rules[0].profile = Some(99);
    assert!(fresh.s.handle(Admin::Elevated, Request::Import { config: bad }).is_err());
    assert!(!fresh.connects(NOTEPAD));
}

#[test]
fn the_simulator_agrees_with_the_filters() {
    let mut b = Bed::new();
    let id = b.s.program(NOTEPAD).unwrap();
    b.set(id, Some(Direction::Out), Some(Action::Block), Lifetime::Always);
    let ask = |b: &mut Bed, program: &str, remote: &str| {
        let q = Question {
            program: program.into(),
            direction: Direction::Out,
            remote: remote.parse().unwrap(),
            port: 443,
            protocol: Protocol::Tcp,
        };
        let Reply::Decision(d) = b.ok(Request::Simulate { question: q }) else { panic!() };
        d
    };
    let d = ask(&mut b, r"c:\windows\system32\NOTEPAD.exe", "1.1.1.1");
    assert!(!d.allowed && matches!(d.why, Some(Why::Rule(_))));
    assert!(ask(&mut b, CURL, "1.1.1.1").allowed);
    assert_eq!(ask(&mut b, NOTEPAD, "127.0.0.1").why, Some(Why::Loopback));
}

#[test]
fn a_scope_hides_and_never_blocks_other_programs() {
    let dir = std::env::temp_dir().join(format!("sluice-scope-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let inside = dir.join("inside.exe");
    std::fs::write(&inside, b"x").unwrap();
    let scope = Scope::new(dir.to_str().unwrap()).unwrap();
    let windows = Fake::default();
    let mut s = State::new(Database::in_memory().unwrap(), None, Some(scope)).unwrap();
    s.attach(Box::new(windows.clone()));
    let mut b = Bed { s, windows };
    b.ok(Request::SetMode { mode: Mode::BlockAll });
    assert!(b.connects(CURL));
    let inside = paths::canonical(inside.to_str().unwrap()).unwrap();
    assert!(!b.connects(&inside));
    assert_eq!(b.s.program(CURL), None);
    assert!(b.s.program(&inside).is_some());
    assert!(Scope::new(r"C:\").is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn strips_show_the_last_hour() {
    let mut s = Strip::new(100);
    assert!(s.add(100, true, 1));
    assert!(!s.add(100, true, 1));
    s.add(100, false, 3);
    s.add(102, false, 1);
    s.add(90, true, 1);
    let (text, blocked) = s.text(102);
    assert_eq!((text.len(), blocked), (60, 4));
    assert!(text.ends_with("302") && text.as_bytes()[60 - 13] == b'1', "{text}");
    assert_eq!(s.text(200), (String::new(), 0));
    s.advance(5000);
    assert_eq!(s.text(5000), (String::new(), 0));
}

#[test]
fn waiting_clients_wake_up_on_changes() {
    let shared = Arc::new(Shared::new(State::new(Database::in_memory().unwrap(), None, None).unwrap()));
    let seen = shared.lock().revisions;
    assert_eq!(shared.wait(seen, Duration::from_millis(20)), seen);
    let other = shared.clone();
    let t = std::thread::spawn(move || other.wait(seen, Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(30));
    shared.lock().handle(Admin::Elevated, Request::SetMode { mode: Mode::Ask }).unwrap();
    assert_ne!(t.join().unwrap(), seen);
}

fn flow(path: &str, remote: &str) -> crate::observe::Flow {
    crate::observe::Flow { path: path.into(), direction: Direction::Out, remote: remote.parse().unwrap(), port: 443, protocol: 6 }
}

#[test]
fn charts_get_the_same_sums_as_the_lists() {
    let mut b = Bed::new();
    let since = now_ms() - 3 * HOUR_MS;
    b.s.on_batch(Batch {
        flows: [(flow(NOTEPAD, "1.2.3.4"), 3), (flow(CURL, "1.2.3.4"), 1)].into(),
        bytes: [(NOTEPAD.into(), (10, 500)), (CURL.into(), (5, 5))].into(),
        ..Default::default()
    });
    let curl = b.s.by_key[&names::key(CURL)];
    b.set(curl, None, Some(Action::Block), Lifetime::Always);
    b.attempt(CURL);

    let Reply::Summary(all) = b.ok(Request::Summary { since, step_minutes: 60, program: None }) else { panic!() };
    assert_eq!(all.steps.len(), 4);
    let sum = |f: fn(&Step) -> u64| all.steps.iter().map(f).sum::<u64>();
    assert_eq!((sum(|s| s.allowed.into()), sum(|s| s.blocked.into()), sum(|s| s.sent), sum(|s| s.received)), (4, 1, 15, 505));
    assert_eq!((all.programs.len(), all.programs[0].received), (2, 500));
    assert_eq!((all.addresses[0].remote.as_str(), all.addresses[0].allowed), ("1.2.3.4", 4));
    assert_eq!(all.new_programs.len(), 2);

    let Reply::Summary(one) = b.ok(Request::Summary { since, step_minutes: 60, program: Some(curl) }) else { panic!() };
    assert_eq!((one.programs.len(), one.programs[0].blocked, one.programs[0].sent, one.new_programs.len()), (1, 1, 5, 1));

    let Reply::Usage(days) = b.ok(Request::Usage { days: 1 }) else { panic!() };
    assert_eq!((days.len(), days[0].day), (2, system::local_midnight(now_ms())));

    for (since, step_minutes) in [(-1, 60), (since, 0), (0, 1), (now_ms() + HOUR_MS, 60)] {
        assert!(b.s.handle(Admin::Elevated, Request::Summary { since, step_minutes, program: None }).is_err());
    }
}

#[test]
fn names_are_shown_only_for_contacted_addresses_and_can_be_switched_off() {
    let mut b = Bed::new();
    let names = |ip: &str, name: &str| Batch { names: [(ip.parse().unwrap(), name.into())].into(), ..Default::default() };
    let hosts = |b: &mut Bed| {
        let Reply::History(rows) = b.ok(Request::History { program: None, allowed: None, text: None, before: None, since: None, until: None, limit: 9 }) else { panic!() };
        rows.into_iter().map(|r| r.host).collect::<Vec<_>>()
    };
    // Off at first: names tell which web sites somebody visits.
    b.s.on_batch(Batch { flows: [(flow(NOTEPAD, "1.2.3.4"), 1)].into(), ..names("1.2.3.4", "www.example.com") });
    assert_eq!(hosts(&mut b), [None]);
    assert!(b.s.db.names().unwrap().is_empty());
    b.ok(Request::SetSettings { settings: Settings { names: true, ..Default::default() } });

    b.s.on_batch(names("5.5.5.5", "never.example"));
    // The connection is seen before the answer that led to it.
    b.s.on_batch(Batch { flows: [(flow(NOTEPAD, "1.2.3.4"), 1)].into(), ..Default::default() });
    assert_eq!(hosts(&mut b), [None]);
    b.s.on_batch(names("1.2.3.4", "www.example.com"));
    assert_eq!(hosts(&mut b), [Some("www.example.com".into())]);
    assert_eq!(b.s.db.names().unwrap().len(), 1);

    b.ok(Request::SetSettings { settings: Settings { names: false, ..Default::default() } });
    assert_eq!(hosts(&mut b), [None]);
    b.s.on_batch(names("1.2.3.4", "www.example.com"));
    assert_eq!(hosts(&mut b), [None]);
    assert!(b.s.db.names().unwrap().is_empty());
}

#[test]
fn settings_stay_readable_for_an_older_version() {
    let mut b = Bed::new();
    b.ok(Request::SetSettings { settings: Settings { names: true, ..Default::default() } });
    let stored: serde_json::Value = b.s.db.setting("settings").unwrap().unwrap();
    assert_eq!(stored.as_object().unwrap().len(), 2);
    assert_eq!(b.s.db.setting::<bool>("names").unwrap(), Some(true));
}

#[test]
fn installing_was_the_approval_for_our_own_app() {
    let mut b = Bed::new();
    // Another program of the same user still needs the prompt.
    assert_eq!(b.s.rights(Admin::Member, false), Admin::Member);
    let app = b.s.rights(Admin::Member, true);
    assert!(b.s.handle(app, Request::AllowEverything {}).is_ok());
    // A user who is no administrator gets nothing from using our app.
    let user = b.s.rights(Admin::No, true);
    assert_eq!(b.s.handle(user, Request::AllowEverything {}).unwrap_err().kind, FailureKind::NeedsAdmin);

    b.ok(Request::SetSettings { settings: Settings { trust_app: false, ..Default::default() } });
    assert_eq!(b.s.rights(Admin::Member, true), Admin::Member);
    assert_eq!(b.s.db.setting::<bool>("trust_app").unwrap(), Some(false));
}

#[test]
fn a_restart_needs_approval() {
    let mut b = Bed::new();
    assert!(b.s.handle(Admin::Member, Request::Restart {}).is_err() && !b.s.restart);
    b.ok(Request::Restart {});
    assert!(b.s.restart);
}

fn moved(path: &str, bytes: u64) -> Batch {
    Batch { bytes: [(path.into(), (0, bytes))].into(), ..Default::default() }
}

#[test]
fn a_data_limit_blocks_when_it_is_reached_and_not_before() {
    let mut b = Bed::new();
    b.s.on_batch(moved(CURL, 400));
    let limit = Some(DataLimit { bytes: 1000, per: Per::Day });
    b.ok(Request::SaveRules { rules: vec![Rule { limit, ..Rule::for_program(CURL, None, Action::Block) }] });
    assert!(b.connects(CURL), "400 of 1000, counted from before the rule");
    b.s.on_batch(moved(NOTEPAD, 5000));
    b.s.on_batch(moved(CURL, 599));
    assert!(b.connects(CURL), "what other programs use does not count");
    b.s.on_batch(moved(CURL, 1));
    assert!(!b.connects(CURL));
    let Reply::Status(s) = b.ok(Request::Status {}) else { panic!() };
    assert_eq!(s.blocked_programs, 1);

    // The next day begins at nothing again.
    let day = b.s.counters.values_mut().next().unwrap();
    (day.since, day.bytes) = (day.since - DAY_MS, 1000);
    b.s.usage.clear();
    b.s.db.delete_usage_before(i64::MAX).unwrap();
    b.s.tick();
    assert!(b.connects(CURL));
}

#[test]
fn a_limit_is_remembered_over_a_restart() {
    let mut b = Bed::new();
    b.s.on_batch(moved(CURL, 700));
    b.s.flush();
    let id = b.s.by_key[&names::key(CURL)];
    let since = system::period_start(now_ms(), Per::Month);
    assert_eq!(b.s.used_since(id, since), 700);
}

#[test]
fn several_rules_are_one_step_and_replace_what_they_contradict() {
    let mut b = Bed::new();
    b.s.on_batch(moved(CURL, 1));
    let id = b.s.by_key[&names::key(CURL)];
    b.set(id, None, Some(Action::Allow), Lifetime::Always);
    let web = Rule { port: "80, 443".parse().ok(), ..Rule::for_program(NOTEPAD, None, Action::Block) };
    let curl = Rule { name: " No curl ".into(), ..Rule::for_program(CURL, None, Action::Block) };
    b.ok(Request::SaveRules { rules: vec![curl, web.clone()] });
    let rules = b.rules();
    assert_eq!((rules.len(), rules[0].action, rules[0].name.as_str()), (2, Action::Block, "No curl"));
    assert!(!b.connects(CURL) && !b.connects(NOTEPAD));
    // The same connections again: the new rule takes the place of the old one.
    b.ok(Request::SaveRules { rules: vec![Rule { action: Action::Allow, ..web }] });
    assert_eq!(b.rules().len(), 2);
    assert!(b.connects(NOTEPAD));
    b.ok(Request::Undo {});
    b.ok(Request::Undo {});
    assert_eq!(b.rules().len(), 1);

    // One bad rule, and none is saved.
    let bad = Rule::for_program(r"C:\Windows\System32\svchost.exe", None, Action::Block);
    assert!(b.s.handle(Admin::Elevated, Request::SaveRules { rules: vec![Rule::for_program(NOTEPAD, None, Action::Block), bad] }).is_err());
    assert!(b.s.handle(Admin::Elevated, Request::SaveRules { rules: vec![] }).is_err());
    assert_eq!(b.rules().len(), 1);
}

#[test]
fn a_preview_counts_what_the_rule_covers_and_changes_nothing() {
    let mut b = Bed::new();
    b.s.on_batch(Batch {
        flows: [(flow(CURL, "1.2.3.4"), 3), (flow(CURL, "192.168.1.9"), 2), (flow(NOTEPAD, "1.2.3.4"), 1)].into(),
        bytes: [(CURL.into(), (1, 99))].into(),
        ..Default::default()
    });
    let mut look = |rule: Rule| {
        let Reply::Preview(p) = b.ok(Request::PreviewRule { rule }) else { panic!() };
        p
    };
    let there = Rule { remote: "internet".parse().ok(), ..Rule::for_program(CURL, None, Action::Block) };
    let p = look(there.clone());
    assert_eq!((p.matched, p.of, p.programs, p.active), (3, 5, 1, true));
    assert_eq!(p.addresses[0].remote, "1.2.3.4");
    let p = look(Rule { program: None, ..there.clone() });
    assert_eq!((p.matched, p.of, p.programs), (4, 6, 2));
    let p = look(Rule { direction: Some(Direction::In), ..there.clone() });
    assert_eq!(p.matched, 0);
    let limit = Some(DataLimit { bytes: 1000, per: Per::Week });
    let p = look(Rule { limit, ..Rule::for_program(CURL, None, Action::Block) });
    assert_eq!((p.used, p.active, p.matched), (Some(100), false, 5));
    let p = look(Rule::for_program(r"C:\Windows\System32\ftp.exe", None, Action::Block));
    assert_eq!((p.matched, p.of), (0, 0));
    assert!(b.rules().is_empty() && b.connects(CURL));

    let id = b.s.by_key[&names::key(CURL)];
    b.set(id, None, Some(Action::Block), Lifetime::Always);
    let Reply::Preview(p) = b.ok(Request::PreviewRule { rule: Rule::for_program(CURL, None, Action::Allow) }) else { panic!() };
    assert!(matches!(p.findings[..], [Finding::Conflict { rule: 0, .. }]));
}

#[test]
fn the_first_setup_is_done_once_and_can_be_undone() {
    let mut b = Bed::new();
    let done = |b: &mut Bed| {
        let Reply::Status(s) = b.ok(Request::Status {}) else { panic!() };
        (s.setup_done, s.mode)
    };
    assert_eq!(done(&mut b), (false, Mode::BlockChosen), "nothing is blocked before somebody chooses");
    let setup = |program: &str| Setup {
        mode: Mode::Ask,
        rules: vec![Rule::for_program(program, None, Action::Block)],
        settings: Settings { names: true, ..Default::default() },
    };
    assert!(b.s.handle(Admin::Member, Request::FinishSetup { setup: Some(setup(CURL)) }).is_err());
    assert!(b.s.handle(Admin::Elevated, Request::FinishSetup { setup: Some(setup("nonsense")) }).is_err());
    assert_eq!(done(&mut b), (false, Mode::BlockChosen));
    b.ok(Request::FinishSetup { setup: Some(setup(CURL)) });
    assert_eq!(done(&mut b), (true, Mode::Ask));
    assert!(b.s.settings.names && !b.connects(CURL));
    b.ok(Request::Undo {});
    assert!(b.rules().is_empty());

    let mut b = Bed::new();
    b.s.handle(Admin::Member, Request::FinishSetup { setup: None }).unwrap();
    assert_eq!(done(&mut b), (true, Mode::BlockChosen));
    assert!(b.rules().is_empty());
}

#[test]
fn a_new_version_of_a_blocked_program_is_blocked_but_never_allowed() {
    let dir = std::env::temp_dir().join(format!("sluice-versions-{}", std::process::id()));
    let file = |v: &str, name: &str| {
        std::fs::create_dir_all(dir.join(v)).unwrap();
        let path = dir.join(v).join(name);
        std::fs::write(&path, v).unwrap();
        paths::canonical(path.to_str().unwrap()).unwrap()
    };
    let mut b = Bed::new();
    let (chat, talk) = (file("app-1.0.0", "Chat.exe"), file("app-1.0.0", "Talk.exe"));
    b.ok(Request::SaveRules { rules: vec![Rule::for_program(&chat, None, Action::Block), Rule::for_program(&talk, None, Action::Allow)] });
    let (chat2, talk2) = (file("app-1.1.0", "Chat.exe"), file("app-1.1.0", "Talk.exe"));
    b.s.on_batch(moved(&chat2, 1));
    b.s.on_batch(moved(&talk2, 1));
    assert!(!b.connects(&chat2) && !b.connects(&chat));
    let mut allowed = b.rules().into_iter().filter(|r| r.action == Action::Allow);
    assert_eq!(allowed.next().unwrap().program.as_deref(), Some(talk.as_str()));
    assert!(allowed.next().is_none());
    // Once the old version is gone, its rule moves on instead of piling up.
    std::fs::remove_file(&chat).unwrap();
    let before = b.rules().len();
    let chat3 = file("app-1.2.0", "Chat.exe");
    b.s.on_batch(moved(&chat3, 1));
    assert!(!b.connects(&chat3) && b.rules().len() == before);
    std::fs::remove_dir_all(dir).unwrap();
}
