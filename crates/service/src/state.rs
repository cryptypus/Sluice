//! Everything the service knows, behind one lock.

use crate::inspect::{Inspection, stamp};
use crate::observe::{Batch, running_parent};
use crate::speed::{self, Speed};
use crate::{log, observe};
use sluice_core::check::{Finding, check, same_target};
use sluice_core::plan::{self, Input, Plan, Why};
use sluice_core::*;
use sluice_firewall::{Engine, Enforcer};
use sluice_ipc::*;
use sluice_platform::pipe::Admin;
use sluice_platform::wfp::Blocked;
use sluice_platform::{connections, paths, process, system};
use sluice_storage::{Alert, Blocklist, DAY_MS, Database, Entry, HistoryFilter, MINUTE_MS, Program};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_ATTEMPTS: usize = 20;
const MAX_RULES: usize = 20_000;
/// "Allow once" for a program that already ended waits this long for it to be
/// started again.
const ONCE_GRACE: Millis = 5 * MINUTE_MS;
const STRIP: usize = 60;
/// Looked up names and unnamed addresses that are kept in memory.
const MAX_NAMES: usize = 8192;
const MAX_STEPS: i64 = 1000;

pub type Outcome = Result<Reply, Failure>;

pub fn failure(kind: FailureKind, message: impl Into<String>) -> Failure {
    Failure { kind, message: message.into() }
}

fn invalid(message: impl Into<String>) -> Failure {
    failure(FailureKind::Invalid, message)
}

fn database(e: sluice_storage::Error) -> Failure {
    log::write(format!("Database error: {e}"));
    failure(FailureKind::Internal, format!("The database could not be changed, so nothing was done: {e}"))
}

pub fn now_ms() -> Millis {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as Millis)
}

/// The state, and a way to wait until it changes.
pub struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    pub fn new(state: State) -> Self {
        Shared { state: Mutex::new(state), changed: Condvar::new() }
    }

    pub fn lock(&self) -> Guard<'_> {
        // A panic while the lock was held was logged. The state is kept in
        // memory and in step with the database, so going on is safe.
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Guard { before: state.revisions, state, changed: &self.changed }
    }

    pub fn wait(&self, seen: Revisions, time: Duration) -> Revisions {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.changed
            .wait_timeout_while(state, time, |s| s.revisions == seen)
            .unwrap_or_else(|e| e.into_inner())
            .0
            .revisions
    }

    /// Reads the connection table without holding the lock.
    pub fn connections(&self) -> Outcome {
        #[cfg(feature = "dev")]
        {
            let s = self.lock();
            if s.demo {
                let program = |path: &str| s.by_key.get(&names::key(path)).map(|id| (*id, s.name(*id)));
                return Ok(Reply::Connections(crate::demo::connections(program, |remote| s.host(remote))));
            }
        }
        let open = connections::open().map_err(|e| failure(FailureKind::Internal, e.to_string()))?;
        let mut path_of = HashMap::new();
        for c in &open {
            path_of.entry(c.pid).or_insert_with(|| process::path_of(c.pid));
        }
        let state = self.lock();
        let rows = open
            .into_iter()
            .filter(|c| !c.local.is_loopback() && !c.remote.is_some_and(|(ip, _)| ip.is_loopback() || ip == c.local))
            .filter_map(|c| {
                let path = path_of.get(&c.pid).cloned().flatten();
                if state.scope.is_some() && !path.as_deref().is_some_and(|p| state.in_scope(p)) {
                    return None;
                }
                let program = path.as_deref().and_then(|p| state.by_key.get(&names::key(p))).copied();
                let name = match (program.and_then(|id| state.programs.get(&id)), &path) {
                    (Some(p), _) => p.name.clone(),
                    (None, Some(path)) => names::file_name(path).to_owned(),
                    (None, None) => format!("Process {}", c.pid),
                };
                Some(LiveConnection {
                    program,
                    name,
                    pid: c.pid,
                    protocol: c.protocol,
                    local: c.local.to_string(),
                    local_port: c.local_port,
                    remote: c.remote.map(|r| r.0.to_string()),
                    remote_port: c.remote.map(|r| r.1),
                    host: c.remote.and_then(|r| state.host(&r.0.to_string())),
                })
            })
            .collect();
        Ok(Reply::Connections(rows))
    }
}

/// Wakes waiting clients when it is dropped, if something changed.
pub struct Guard<'a> {
    before: Revisions,
    state: MutexGuard<'a, State>,
    changed: &'a Condvar,
}

impl std::ops::Deref for Guard<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}

impl std::ops::DerefMut for Guard<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if self.state.revisions != self.before {
            self.changed.notify_all();
        }
    }
}

/// The last 60 minutes of one program.
#[derive(Clone)]
struct Strip {
    /// Number of the newest minute.
    last: i64,
    allowed: [bool; STRIP],
    blocked: [u32; STRIP],
}

impl Strip {
    fn new(minute: i64) -> Self {
        Strip { last: minute, allowed: [false; STRIP], blocked: [0; STRIP] }
    }

    fn advance(&mut self, minute: i64) {
        let by = (minute - self.last).clamp(0, STRIP as i64) as usize;
        self.allowed.rotate_left(by % STRIP);
        self.blocked.rotate_left(by % STRIP);
        self.allowed[STRIP - by..].fill(false);
        self.blocked[STRIP - by..].fill(0);
        self.last = self.last.max(minute);
    }

    /// Returns true if the picture changed.
    fn add(&mut self, minute: i64, allowed: bool, count: u32) -> bool {
        self.advance(minute);
        let Some(at) = usize::try_from(self.last - minute).ok().and_then(|age| (STRIP - 1).checked_sub(age)) else {
            return false;
        };
        if allowed {
            !std::mem::replace(&mut self.allowed[at], true)
        } else {
            self.blocked[at] += count;
            true
        }
    }

    fn text(&self, now: i64) -> (String, u32) {
        let mut s = self.clone();
        s.advance(now);
        let blocked = s.blocked.iter().sum();
        if blocked == 0 && !s.allowed.contains(&true) {
            return (String::new(), 0);
        }
        let digit = |i: usize| char::from(b'0' + u8::from(s.allowed[i]) + 2 * u8::from(s.blocked[i] > 0));
        ((0..STRIP).map(digit).collect(), blocked)
    }
}

/// A program that waits for the user's answer.
struct Wait {
    since: Millis,
    attempts: Vec<Attempt>,
    total: u32,
}

/// How much the program of a data limit has moved since its period began.
struct Counter {
    since: Millis,
    bytes: u64,
}

/// Limits the service to the programs in one folder. For tests.
pub struct Scope {
    pub folder: PathBuf,
    key: String,
}

impl Scope {
    pub fn new(folder: &str) -> anyhow::Result<Self> {
        let folder = paths::canonical(folder)?;
        anyhow::ensure!(folder.len() > 3, "The test folder must not be a whole drive.");
        let key = format!("{}\\", names::key(folder.trim_end_matches('\\')));
        Ok(Scope { folder: folder.into(), key })
    }

    fn app_ids(&self) -> Vec<String> {
        let Ok(files) = std::fs::read_dir(&self.folder) else { return vec![] };
        files
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
            .filter_map(|p| paths::app_id(p.to_str()?).ok())
            .collect()
    }
}

/// Windows components that are never blocked: networking, sign-in, updates,
/// time.
const ESSENTIAL: &[&str] = &[
    "svchost.exe",
    "lsass.exe",
    "services.exe",
    "wininit.exe",
    "winlogon.exe",
    "logonui.exe",
    "lsaiso.exe",
    "mousocoreworker.exe",
    "usoclient.exe",
    "sihclient.exe",
    "wuauclt.exe",
    "dashost.exe",
];

fn essential_paths() -> Vec<String> {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    ESSENTIAL.iter().map(|f| format!(r"{system}\System32\{f}")).collect()
}

pub struct State {
    db: Database,
    enforcer: Option<Enforcer>,
    /// What was applied last. Compiling reads files, so it is kept.
    plan: Plan,
    pub scope: Option<Scope>,
    essential_keys: HashSet<String>,
    essential_apps: Vec<String>,

    mode: Mode,
    paused_until: Option<Millis>,
    settings: Settings,
    rules: Vec<Rule>,
    profiles: Vec<Profile>,
    profile: Option<i64>,
    networks: Vec<String>,
    blocklists: Vec<Blocklist>,

    programs: HashMap<i64, Program>,
    by_key: HashMap<String, i64>,
    by_app: HashMap<String, i64>,
    apps: HashMap<i64, String>,
    strips: HashMap<i64, Strip>,
    waiting: BTreeMap<i64, Wait>,
    /// Signer before a change, until the user has answered.
    changed_signer: HashMap<i64, Signature>,
    parents: HashMap<i64, String>,

    entries: HashMap<Entry, u32>,
    usage: HashMap<(i64, Millis), (u64, u64)>,
    seen: HashMap<i64, Millis>,
    udp_counted: (Millis, HashSet<Entry>),
    speed: Speed,
    /// By path key and period. Only for rules with a data limit.
    counters: HashMap<(String, Per), Counter>,
    /// Rules whose limit was reached when the plan was compiled.
    reached: Vec<i64>,

    /// Names of addresses that programs contacted, and those not yet saved.
    names: HashMap<String, String>,
    new_names: HashMap<String, String>,
    /// The latest answers of the name service, contacted or not. Not saved.
    resolved: HashMap<IpAddr, String>,
    /// Contacted before their name was known.
    unnamed: HashSet<IpAddr>,

    checked: HashMap<i64, Instant>,
    to_inspect: Vec<(i64, String)>,
    /// "Allow once" rules whose program was seen running.
    once_running: HashSet<i64>,
    /// The minute for which the plan was compiled, if schedules are used.
    planned_minute: Option<LocalTime>,

    started: Millis,
    filter_problem: Option<String>,
    damaged: Option<String>,
    traffic_problem: Option<String>,
    setup_done: bool,
    /// Somebody asked for a restart.
    pub restart: bool,
    #[cfg(feature = "dev")]
    pub demo: bool,
    pub revisions: Revisions,
}

impl State {
    pub fn new(db: Database, damaged: Option<String>, scope: Option<Scope>) -> anyhow::Result<Self> {
        let mode = if damaged.is_some() {
            db.set_setting("mode", &Mode::Off)?;
            db.set_setting("damaged", &damaged)?;
            Mode::Off
        } else {
            db.setting("mode")?.unwrap_or(Mode::BlockChosen)
        };
        let essential = essential_paths();
        let now = now_ms();
        let mut essential_apps: Vec<String> = essential.iter().filter_map(|p| paths::app_id(p).ok()).collect();
        essential_apps.push("system".into());
        let mut state = State {
            enforcer: None,
            plan: Plan::default(),
            scope,
            essential_keys: essential.iter().map(|p| names::key(p)).chain(["system".to_owned()]).collect(),
            essential_apps,
            mode,
            paused_until: None,
            settings: Settings {
                names: db.setting("names")?.unwrap_or(false),
                trust_app: db.setting("trust_app")?.unwrap_or(true),
                ..db.setting("settings")?.unwrap_or_default()
            },
            rules: db.rules()?,
            profiles: db.profiles()?,
            profile: db.setting("profile")?.flatten(),
            networks: vec![],
            blocklists: db.blocklists()?,
            programs: HashMap::new(),
            by_key: HashMap::new(),
            by_app: HashMap::new(),
            apps: HashMap::new(),
            strips: HashMap::new(),
            waiting: BTreeMap::new(),
            changed_signer: HashMap::new(),
            parents: HashMap::new(),
            entries: HashMap::new(),
            usage: HashMap::new(),
            seen: HashMap::new(),
            udp_counted: Default::default(),
            speed: Speed::default(),
            counters: HashMap::new(),
            reached: vec![],
            names: db.names()?.into_iter().collect(),
            new_names: HashMap::new(),
            resolved: HashMap::new(),
            unnamed: HashSet::new(),
            checked: HashMap::new(),
            to_inspect: vec![],
            once_running: HashSet::new(),
            planned_minute: None,
            started: now,
            filter_problem: None,
            damaged: db.setting("damaged")?.flatten(),
            traffic_problem: None,
            setup_done: db.setting("setup_done")?.unwrap_or(false),
            restart: false,
            #[cfg(feature = "dev")]
            demo: false,
            revisions: Revisions { status: 1, programs: 1, rules: 1, activity: 1, waiting: 1 },
            db,
        };
        for p in state.db.programs()? {
            state.index(p);
        }
        let this_minute = now / MINUTE_MS;
        for (program, minute, allowed, count) in state.db.minutes_since((this_minute - STRIP as i64 + 1) * MINUTE_MS)? {
            state.strips.entry(program).or_insert_with(|| Strip::new(this_minute)).add(minute / MINUTE_MS, allowed, count);
        }
        // Processes from before a restart cannot be recognised any more.
        if state.rules.iter().any(|r| r.lifetime == Lifetime::Process) {
            state.rules.retain(|r| r.lifetime != Lifetime::Process);
            state.db.replace_rules(&mut state.rules, &mut state.profiles, None)?;
        }
        Ok(state)
    }

    fn index(&mut self, p: Program) {
        self.by_key.insert(names::key(&p.path), p.id);
        if let Ok(app) = app_id(&p.path) {
            self.apps.insert(p.id, app.clone());
            self.by_app.insert(app, p.id);
        }
        self.programs.insert(p.id, p);
    }

    // ---- filters -------------------------------------------------------

    /// Hands over the filter engine and applies the rules.
    pub fn attach(&mut self, engine: Box<dyn Engine>) {
        self.enforcer = Some(Enforcer::new(engine));
        self.apply_or_note();
    }

    pub fn has_engine(&self) -> bool {
        self.enforcer.is_some()
    }

    pub fn note_filter_problem(&mut self, text: Option<String>) {
        if self.filter_problem != text {
            if let Some(t) = &text {
                log::write(format!("Filters: {t}"));
            }
            self.filter_problem = text;
            self.revisions.status += 1;
        }
    }

    pub fn note_traffic_problem(&mut self, text: Option<String>) {
        if self.traffic_problem != text {
            if let Some(t) = &text {
                log::write(format!("Traffic: {t}"));
            }
            self.traffic_problem = text;
            self.revisions.status += 1;
        }
    }

    /// The mode that is in force right now.
    fn effective_mode(&self) -> Mode {
        if self.paused_until.is_some() { Mode::Off } else { self.mode }
    }

    /// Counts for every data limit, from the stored data use.
    fn count_limits(&mut self) {
        let now = now_ms();
        let wanted: HashSet<(String, Per)> = self.rules.iter().filter_map(limit_key).collect();
        self.counters.retain(|k, c| wanted.contains(k) && c.since == system::period_start(now, k.1));
        for key in wanted {
            if self.counters.contains_key(&key) {
                continue;
            }
            let since = system::period_start(now, key.1);
            let bytes = self.by_key.get(&key.0).copied().map_or(0, |id| self.used_since(id, since));
            self.counters.insert(key, Counter { since, bytes });
        }
    }

    fn used_since(&mut self, program: i64, since: Millis) -> u64 {
        self.flush();
        let rows = self.db.usage_since(since).unwrap_or_default();
        rows.into_iter().filter(|r| r.1 == program).map(|r| r.2 + r.3).sum()
    }

    fn used_up(&self, rule: &Rule) -> bool {
        let counter = limit_key(rule).and_then(|k| self.counters.get(&k));
        rule.limit.is_some_and(|l| counter.is_some_and(|c| c.bytes >= l.bytes))
    }

    /// The numbers of the rules whose data limit is reached.
    fn limits_reached(&self) -> Vec<i64> {
        self.rules.iter().filter(|r| self.used_up(r)).map(|r| r.id).collect()
    }

    fn input<'a>(&'a self, mode: Mode, rules: &'a [Rule], lists: &'a [(i64, Vec<IpRange>)], used_up: &'a dyn Fn(&Rule) -> bool) -> Input<'a> {
        Input {
            mode,
            rules,
            blocklists: lists,
            profile: self.profile,
            now: system::local_time(),
            now_ms: now_ms(),
            essential: &self.essential_apps,
            scope: None,
            app_id: &|p| app_id(p).ok(),
            used_up,
        }
    }

    fn compile(&self, mode: Mode) -> Plan {
        let lists: Vec<(i64, Vec<IpRange>)> =
            self.blocklists.iter().filter(|b| b.enabled).map(|b| (b.id, b.ranges.clone())).collect();
        let scope = self.scope.as_ref().map(Scope::app_ids);
        plan::compile(&Input { scope: scope.as_deref(), ..self.input(mode, &self.rules, &lists, &|r| self.used_up(r)) })
    }

    fn apply(&mut self) -> Result<(), Failure> {
        self.planned_minute = self.rules.iter().any(Rule::has_times).then(system::local_time);
        self.count_limits();
        self.plan = self.compile(self.effective_mode());
        self.revisions.status += 1;
        let Some(enforcer) = &mut self.enforcer else { return Ok(()) };
        match enforcer.apply(&self.plan) {
            Ok(()) => {
                self.note_filter_problem(None);
                Ok(())
            }
            Err(e) => {
                self.note_filter_problem(Some(e.to_string()));
                Err(failure(FailureKind::Internal, format!("The filters could not be changed: {e}")))
            }
        }
    }

    fn apply_or_note(&mut self) {
        let _ = self.apply();
    }

    /// Stores new rules and applies them. If one of the two fails, both stay
    /// as they were.
    fn commit(&mut self, mut rules: Vec<Rule>, mut profiles: Vec<Profile>, step: Option<&str>) -> Result<(), Failure> {
        if rules.len() > MAX_RULES {
            return Err(invalid(format!("There can be at most {MAX_RULES} rules.")));
        }
        self.db.replace_rules(&mut rules, &mut profiles, step.map(|s| (s, now_ms()))).map_err(database)?;
        let old_rules = std::mem::replace(&mut self.rules, rules);
        let old_profiles = std::mem::replace(&mut self.profiles, profiles);
        if let Err(e) = self.apply() {
            self.rules = old_rules;
            self.profiles = old_profiles;
            self.db.replace_rules(&mut self.rules, &mut self.profiles, None).map_err(database)?;
            if let (Some(_), Ok(Some((id, _)))) = (step, self.db.last_step()) {
                self.db.forget_step(id).map_err(database)?;
            }
            self.apply_or_note();
            return Err(e);
        }
        if let Some(step) = step {
            log::write(format!("Rules changed: {step}"));
        }
        self.revisions.rules += 1;
        self.revisions.programs += 1;
        Ok(())
    }

    /// Looks whether Windows still has our filters.
    pub fn check_filters(&mut self) {
        let Some(enforcer) = &mut self.enforcer else { return };
        match enforcer.is_intact() {
            Ok(true) => {}
            // Somebody ran the rescue tool. That person wants the internet
            // back, so do not add the filters again on our own.
            Ok(false) => {
                enforcer.forget();
                self.note_filter_problem(Some("Another program removed the filters, for example the rescue tool.".into()));
            }
            Err(e) => {
                log::write(format!("The filtering platform was restarted: {e}"));
                self.apply_or_note();
            }
        }
    }

    // ---- programs ------------------------------------------------------

    pub fn in_scope(&self, path: &str) -> bool {
        self.scope.as_ref().is_none_or(|s| names::key(path).starts_with(&s.key))
    }

    /// The program behind a path. Adds it if it is new.
    fn program(&mut self, path: &str) -> Option<i64> {
        if let Some(id) = self.by_key.get(&names::key(path)) {
            return Some(*id);
        }
        // Another spelling of a known path, such as a short name.
        let real = paths::canonical(path).unwrap_or_else(|_| path.to_owned());
        let key = names::key(&real);
        if !self.in_scope(&real) {
            return None;
        }
        if let Some(id) = self.by_key.get(&key).copied() {
            self.by_key.insert(names::key(path), id);
            return Some(id);
        }
        if let Some(id) = self.updated_store_app(&real) {
            return Some(id);
        }
        let now = now_ms();
        let mut p = Program {
            id: 0,
            name: names::file_name(&real).to_owned(),
            path: real,
            signature: Signature::Unknown,
            sha256: String::new(),
            size: 0,
            modified: 0,
            first_seen: now,
            last_seen: now,
            note: String::new(),
            group: String::new(),
        };
        p.id = self.db.save_program(&p).map_err(database).ok()?;
        let id = p.id;
        self.to_inspect.push((id, p.path.clone()));
        let path = p.path.clone();
        self.index(p);
        self.inherit_blocks(&path);
        self.revisions.programs += 1;
        Some(id)
    }

    /// A new version in a folder of its own is blocked like the one before.
    fn inherit_blocks(&mut self, path: &str) {
        let Some(identity) = names::versioned_identity(path) else { return };
        let key = names::key(path);
        let old = |r: &Rule| {
            r.action != Action::Allow
                && r.program.as_deref().is_some_and(|p| names::key(p) != key && names::versioned_identity(p).as_ref() == Some(&identity))
        };
        let mut rules = self.rules.clone();
        let (kept, gone): (Vec<usize>, Vec<usize>) = (0..rules.len())
            .filter(|i| old(&rules[*i]))
            .partition(|i| rules[*i].program.as_deref().is_some_and(|p| std::path::Path::new(p).exists()));
        let mut made: Vec<Rule> = Vec::new();
        let is_made = |made: &[Rule], r: &Rule| made.iter().any(|a| a.action == r.action && a.direction == r.direction && same_target(a, r));
        // Rules of versions that are gone move on. The others get a twin.
        for i in gone {
            rules[i].program = Some(path.to_owned());
            made.push(rules[i].clone());
        }
        for i in kept {
            let twin = Rule { id: 0, program: Some(path.to_owned()), ..rules[i].clone() };
            if !is_made(&made, &twin) {
                made.push(twin.clone());
                rules.push(twin);
            }
        }
        if rules != self.rules {
            log::write(format!("{path} is a new version of a blocked program and is blocked too."));
            let _ = self.commit(rules, self.profiles.clone(), None);
        }
    }

    /// A Store app gets a new folder with every update. Moves the program and
    /// its rules along.
    fn updated_store_app(&mut self, path: &str) -> Option<i64> {
        let identity = names::store_identity(path)?;
        let old = self.programs.values().find(|p| names::store_identity(&p.path).as_ref() == Some(&identity))?.clone();
        let mut p = Program { path: path.to_owned(), ..old.clone() };
        p.id = self.db.save_program(&p).map_err(database).ok()?;
        self.by_key.remove(&names::key(&old.path));
        self.to_inspect.push((p.id, p.path.clone()));
        self.index(p);
        let mut rules = self.rules.clone();
        for r in rules.iter_mut().filter(|r| r.program.as_deref().is_some_and(|q| names::key(q) == names::key(&old.path))) {
            r.program = Some(path.to_owned());
        }
        if rules != self.rules {
            let _ = self.commit(rules, self.profiles.clone(), None);
        }
        self.revisions.programs += 1;
        Some(old.id)
    }

    fn is_essential(&self, path: &str) -> bool {
        self.essential_keys.contains(&names::key(path))
    }

    /// Asks for a look at the file, unless that was done a moment ago.
    fn check_file(&mut self, id: i64, at_most_every: Duration) {
        let Some(p) = self.programs.get(&id) else { return };
        if self.checked.get(&id).is_some_and(|t| t.elapsed() < at_most_every) {
            return;
        }
        self.checked.insert(id, Instant::now());
        if stamp(&p.path).is_some_and(|s| s != (p.size, p.modified)) {
            self.to_inspect.push((id, p.path.clone()));
        }
    }

    pub fn take_inspections(&mut self) -> Vec<(i64, String)> {
        std::mem::take(&mut self.to_inspect)
    }

    /// Takes in what a program's file says now.
    pub fn inspected(&mut self, id: i64, found: Inspection) {
        let Some(old) = self.programs.get(&id).cloned() else { return };
        let new = Program {
            name: found.name,
            signature: found.signature,
            sha256: found.sha256,
            size: found.size,
            modified: found.modified,
            ..old.clone()
        };
        if self.db.save_program(&new).map_err(database).is_err() {
            return;
        }
        self.programs.insert(id, new.clone());
        self.revisions.programs += 1;
        // The first look is what later ones are compared with.
        if old.sha256.is_empty() || old.sha256 == new.sha256 {
            return;
        }
        let key = names::key(&new.path);
        let is_allow = |r: &Rule| r.action == Action::Allow && r.program.as_deref().is_some_and(|p| names::key(p) == key);
        if !self.rules.iter().any(is_allow) {
            return;
        }
        let other_signer = old.signature != new.signature;
        if other_signer {
            let mut rules = self.rules.clone();
            for r in rules.iter_mut().filter(|r| is_allow(r)) {
                r.action = Action::Ask;
                r.origin = Origin::SignerChanged;
            }
            log::write(format!("The signer of {} changed. Its allow rules now ask again.", new.name));
            let _ = self.commit(rules, self.profiles.clone(), Some(&format!("Ask again about {}", new.name)));
            self.changed_signer.entry(id).or_insert(old.signature.clone());
        }
        let alert =
            Alert { id: 0, at: now_ms(), program: id, before: old.signature, after: new.signature, asked_again: other_signer };
        let _ = self.db.add_alert(&alert).map_err(database);
        self.revisions.activity += 1;
    }

    // ---- traffic -------------------------------------------------------

    pub fn on_batch(&mut self, batch: Batch) {
        let now = now_ms();
        let minute = now / MINUTE_MS;
        for path in batch.started {
            if let Some(id) = self.by_key.get(&names::key(&path)).copied() {
                self.check_file(id, Duration::from_secs(2));
            }
        }
        self.on_names(batch.names);
        for (flow, count) in batch.flows {
            let Some(id) = self.program(&flow.path) else { continue };
            self.note_name(flow.remote);
            let verdict = self.plan.classify(&Conn {
                direction: flow.direction,
                app: self.apps.get(&id).cloned().unwrap_or_default(),
                remote: flow.remote,
                remote_port: if flow.direction == Direction::Out { flow.port } else { 0 },
                local_port: if flow.direction == Direction::In { flow.port } else { 0 },
                protocol: flow.protocol,
                loopback: false,
            });
            let entry = Entry {
                minute: minute * MINUTE_MS,
                program: id,
                direction: flow.direction,
                remote: flow.remote.to_string(),
                port: flow.port,
                protocol: flow.protocol,
                allowed: true,
                // It did get through, so a block that came later is not why.
                why: verdict.why.filter(|_| verdict.allowed),
            };
            if flow.protocol == Protocol::Udp.number() {
                if self.udp_counted.0 != minute {
                    self.udp_counted = (minute, HashSet::new());
                }
                if !self.udp_counted.1.insert(entry.clone()) {
                    continue;
                }
            }
            *self.entries.entry(entry).or_default() += count;
            self.note_minute(id, minute, true, count);
            self.check_file(id, Duration::from_secs(60));
            self.revisions.activity += 1;
        }
        for (path, (sent, received)) in batch.bytes {
            let Some(id) = self.program(&path) else { continue };
            self.speed.add(now, id, sent, received);
            let sum = self.usage.entry((id, now - now % HOUR_MS)).or_default();
            sum.0 += sent;
            sum.1 += received;
            if !self.counters.is_empty()
                && let Some(key) = self.programs.get(&id).map(|p| names::key(&p.path))
            {
                for per in [Per::Day, Per::Week, Per::Month] {
                    if let Some(c) = self.counters.get_mut(&(key.clone(), per)) {
                        c.bytes += sent + received;
                    }
                }
            }
            self.note_minute(id, minute, true, 0);
        }
        self.apply_limits();
    }

    /// Applies the rules again if a data limit was reached or begins anew.
    fn apply_limits(&mut self) {
        let now = now_ms();
        let over = self.counters.iter().any(|((_, per), c)| c.since != system::period_start(now, *per));
        if over || self.limits_reached() != self.reached {
            self.apply_or_note();
            for id in self.limits_reached().iter().filter(|id| !self.reached.contains(id)) {
                log::write(format!("The data limit of rule {id} is reached."));
            }
            self.reached = self.limits_reached();
            self.revisions.rules += 1;
            self.revisions.programs += 1;
        }
    }

    fn on_names(&mut self, names: HashMap<IpAddr, String>) {
        if !self.settings.names {
            return;
        }
        for (ip, name) in names {
            if self.resolved.len() >= MAX_NAMES {
                self.resolved.clear();
            }
            self.resolved.insert(ip, name);
            if self.unnamed.remove(&ip) {
                self.note_name(ip);
                self.revisions.activity += 1;
            }
        }
    }

    /// Keeps the name of an address that a program contacted.
    fn note_name(&mut self, ip: IpAddr) {
        if !self.settings.names {
            return;
        }
        let Some(name) = self.resolved.get(&ip) else {
            if self.unnamed.len() >= MAX_NAMES {
                self.unnamed.clear();
            }
            self.unnamed.insert(ip);
            return;
        };
        let remote = ip.to_string();
        if self.names.get(&remote) != Some(name) {
            self.new_names.insert(remote.clone(), name.clone());
            self.names.insert(remote, name.clone());
        }
    }

    fn host(&self, remote: &str) -> Option<String> {
        self.names.get(remote).cloned()
    }

    fn note_minute(&mut self, id: i64, minute: i64, allowed: bool, count: u32) {
        let now = now_ms();
        self.seen.insert(id, now);
        if let Some(p) = self.programs.get_mut(&id) {
            p.last_seen = now;
        }
        if self.strips.entry(id).or_insert_with(|| Strip::new(minute)).add(minute, allowed, count) {
            self.revisions.programs += 1;
        }
    }

    pub fn on_blocked(&mut self, b: Blocked) {
        // Attempts blocked by somebody else, such as Windows Firewall, are not
        // ours to report.
        let Some(filter) = self.enforcer.as_ref().and_then(|e| e.filter(b.filter)) else { return };
        let (direction, why, ask) = (filter.direction, filter.why, filter.ask);
        let id = match self.by_app.get(&b.app) {
            Some(id) => *id,
            None => {
                let Some(path) = paths::from_nt(&b.app) else { return };
                let Some(id) = self.program(&path) else { return };
                id
            }
        };
        let minute = now_ms() / MINUTE_MS;
        let port = if direction == Direction::Out { b.remote_port } else { b.local_port };
        let entry = Entry {
            minute: minute * MINUTE_MS,
            program: id,
            direction,
            remote: b.remote.to_string(),
            port,
            protocol: b.protocol,
            allowed: false,
            why: Some(why),
        };
        self.note_name(b.remote);
        let attempt = Attempt { direction, remote: entry.remote.clone(), port, protocol: b.protocol, count: 1, host: None };
        *self.entries.entry(entry).or_default() += 1;
        self.note_minute(id, minute, false, 1);
        self.revisions.activity += 1;
        self.check_file(id, Duration::from_secs(5));
        if ask {
            self.ask(id, attempt);
        }
    }

    fn ask(&mut self, id: i64, attempt: Attempt) {
        let is_new = !self.waiting.contains_key(&id);
        let wait = self.waiting.entry(id).or_insert_with(|| Wait { since: now_ms(), attempts: vec![], total: 0 });
        wait.total += 1;
        let same = |a: &Attempt| Attempt { count: attempt.count, ..a.clone() } == attempt;
        match wait.attempts.iter().position(same) {
            Some(at) => {
                wait.attempts[at].count += 1;
                let a = wait.attempts.remove(at);
                wait.attempts.insert(0, a);
            }
            None => {
                wait.attempts.insert(0, attempt);
                wait.attempts.truncate(MAX_ATTEMPTS);
            }
        }
        self.revisions.waiting += 1;
        if is_new {
            self.revisions.status += 1;
            self.revisions.programs += 1;
        }
    }

    pub fn note_parents(&mut self, observer: &observe::Observer) {
        for id in self.waiting.keys() {
            if let (false, Some(p)) = (self.parents.contains_key(id), self.programs.get(id))
                && let Some(parent) = observer.parent_of(&p.path)
            {
                self.parents.insert(*id, parent);
                self.revisions.waiting += 1;
            }
        }
    }

    // ---- time ----------------------------------------------------------

    /// Ends what has run out: pauses, temporary rules, schedules.
    pub fn tick(&mut self) {
        let now = now_ms();
        if self.paused_until.is_some_and(|t| t <= now) {
            log::write("The pause is over.");
            self.paused_until = None;
            self.apply_or_note();
        }
        if self.planned_minute.is_some_and(|t| t != system::local_time()) {
            self.apply_or_note();
        }
        self.apply_limits();
        let ended = self.ended_rules(now);
        if !ended.is_empty() {
            let rules = self.rules.iter().filter(|r| !ended.contains(&r.id)).cloned().collect();
            let _ = self.commit(rules, self.profiles.clone(), None);
        }
    }

    fn ended_rules(&mut self, now: Millis) -> HashSet<i64> {
        let mut ended: HashSet<i64> =
            self.rules.iter().filter(|r| matches!(r.lifetime, Lifetime::Until(t) if t <= now)).map(|r| r.id).collect();
        let once: Vec<&Rule> = self.rules.iter().filter(|r| r.lifetime == Lifetime::Process).collect();
        if !once.is_empty() {
            let running: HashSet<String> = process::paths().values().map(|p| names::key(p)).collect();
            for r in once {
                if r.program.as_deref().is_some_and(|p| running.contains(&names::key(p))) {
                    self.once_running.insert(r.id);
                } else if self.once_running.remove(&r.id) || r.created + ONCE_GRACE <= now {
                    ended.insert(r.id);
                }
            }
        }
        ended
    }

    /// Called with the names of the connected networks when profiles use them.
    pub fn on_networks(&mut self, networks: Vec<String>) {
        if networks == self.networks {
            return;
        }
        self.networks = networks;
        self.revisions.status += 1;
        let wanted = self.profiles.iter().find(|p| p.networks.iter().any(|n| self.networks.contains(n))).map(|p| p.id);
        if let Some(id) = wanted.filter(|id| Some(*id) != self.profile) {
            let _ = self.switch_profile(Some(id));
        }
    }

    pub fn profiles_use_networks(&self) -> bool {
        self.profiles.iter().any(|p| !p.networks.is_empty())
    }

    /// Writes what was collected. Called every few seconds and at the end.
    pub fn flush(&mut self) {
        if self.entries.is_empty() && self.usage.is_empty() && self.seen.is_empty() && self.new_names.is_empty() {
            return;
        }
        let entries = std::mem::take(&mut self.entries);
        let usage = std::mem::take(&mut self.usage).into_iter().map(|((p, day), (s, r))| (p, day, s, r));
        let seen = std::mem::take(&mut self.seen);
        if let Err(e) = self.db.record(entries, usage, seen) {
            log::write(format!("The history could not be saved: {e}"));
        }
        if !self.new_names.is_empty()
            && let Err(e) = self.db.save_names(std::mem::take(&mut self.new_names))
        {
            log::write(format!("Names of addresses could not be saved: {e}"));
        }
    }

    pub fn delete_old_history(&mut self) {
        self.flush();
        let before = now_ms() - i64::from(self.settings.history_days) * DAY_MS;
        if let Err(e) = self.db.delete_history_before(before) {
            log::write(format!("Old history could not be deleted: {e}"));
        }
        let month = system::period_start(now_ms(), Per::Month);
        if let Err(e) = self.db.delete_usage_before(before.min(month)) {
            log::write(format!("Old data use could not be deleted: {e}"));
        }
        if let Ok(names) = self.db.names() {
            self.names = names.into_iter().collect();
        }
    }

    /// Removes all filters before the service ends.
    pub fn detach(&mut self) {
        self.enforcer = None;
        self.flush();
        if let Err(e) = self.db.checkpoint() {
            log::write(format!("The database could not be tidied up: {e}"));
        }
    }

    // ---- requests ------------------------------------------------------

    pub fn handle(&mut self, admin: Admin, request: Request) -> Outcome {
        self.authorize(admin, request.right())?;
        let done = |text: String| Ok(Reply::Done(text));
        match request {
            Request::Status {} => Ok(Reply::Status(self.status(admin))),
            Request::Wait { .. } | Request::Connections {} => unreachable!("answered without the lock"),

            Request::SetMode { mode } => {
                self.set_mode(mode)?;
                done(
                    match mode {
                        Mode::Off => "All programs can connect. Sluice does not block anything.",
                        Mode::BlockChosen => "Only the programs you blocked are blocked.",
                        Mode::Ask => "New programs are blocked until you answer.",
                        Mode::BlockAll => "Only programs you allowed can connect.",
                    }
                    .into(),
                )
            }
            Request::AllowEverything {} => {
                self.set_mode(Mode::Off)?;
                done("All programs can connect. Sluice does not block anything.".into())
            }
            Request::Pause { minutes } => {
                if !(1..=24 * 60).contains(&minutes) {
                    return Err(invalid("A pause can last from 1 minute to 24 hours."));
                }
                self.paused_until = Some(now_ms() + i64::from(minutes) * MINUTE_MS);
                log::write(format!("Paused for {minutes} minutes."));
                self.apply()?;
                done(format!("Paused for {minutes} minutes. All programs can connect until then."))
            }
            Request::Resume {} => {
                self.paused_until = None;
                self.apply()?;
                done("Protection is on again.".into())
            }

            Request::Programs {} => {
                let mut rules: HashMap<String, Vec<&Rule>> = HashMap::new();
                for r in &self.rules {
                    if let Some(path) = &r.program {
                        rules.entry(names::key(path)).or_default().push(r);
                    }
                }
                let of = |p: &Program| rules.get(&names::key(&p.path)).map_or(&[][..], Vec::as_slice);
                let mut rows: Vec<ProgramRow> = self.programs.values().map(|p| self.row(p, of(p))).collect();
                rows.sort_by(|a, b| b.last_seen.cmp(&a.last_seen).then(a.id.cmp(&b.id)));
                Ok(Reply::Programs(rows))
            }
            Request::Program { id } => {
                let p = self.known(id)?;
                let key = names::key(&p.path);
                let rules: Vec<&Rule> = self.rules_of(&key).collect();
                Ok(Reply::Program(Box::new(ProgramDetails {
                    row: self.row(p, &rules),
                    sha256: p.sha256.clone(),
                    size: p.size,
                    modified: p.modified,
                    first_seen: p.first_seen,
                    missing: p.path != "System" && stamp(&p.path).is_none(),
                    rules: rules.into_iter().cloned().collect(),
                })))
            }
            Request::SetAccess { programs, direction, action, lifetime } => {
                self.set_access(&programs, direction, action, lifetime, Origin::User)
            }
            Request::SetNote { program, note } => {
                if note.chars().count() > 2000 {
                    return Err(invalid("A note can have at most 2000 characters."));
                }
                let p = Program { note, ..self.known(program)?.clone() };
                self.db.save_program(&p).map_err(database)?;
                self.programs.insert(program, p);
                self.revisions.programs += 1;
                done("Note saved.".into())
            }
            Request::SetGroup { programs, group } => {
                let group = group.trim().to_owned();
                if group.chars().count() > 60 {
                    return Err(invalid("A group name can have at most 60 characters."));
                }
                for id in &programs {
                    self.known(*id)?;
                }
                for id in &programs {
                    let p = Program { group: group.clone(), ..self.programs[id].clone() };
                    self.db.save_program(&p).map_err(database)?;
                    self.programs.insert(*id, p);
                }
                self.revisions.programs += 1;
                let what = self.name_all(&programs);
                done(if group.is_empty() { format!("Removed {what} from its group.") } else { format!("Moved {what} to {group}.") })
            }
            Request::ForgetPrograms { programs } => self.forget(&programs),

            Request::Waiting {} => Ok(Reply::Waiting(self.waiting())),
            Request::Answer { program, answer } => self.answer(program, answer),

            Request::Rules {} => Ok(Reply::Rules(self.rules.clone())),
            Request::SaveRule { rule } => self.save_rule(rule),
            Request::SaveRules { rules } => {
                let n = rules.len();
                if n == 0 {
                    return Err(invalid("There is no rule to save."));
                }
                let all = self.with_rules(rules)?;
                self.commit(all, self.profiles.clone(), Some(if n == 1 { "Add a rule" } else { "Add rules" }))?;
                done(if n == 1 { "Rule added.".into() } else { format!("{n} rules added.") })
            }
            Request::PreviewRule { rule } => self.preview(rule),
            Request::FinishSetup { setup } => self.finish_setup(setup),
            Request::DeleteRules { ids } => {
                let rules: Vec<Rule> = self.rules.iter().filter(|r| !ids.contains(&r.id)).cloned().collect();
                let n = self.rules.len() - rules.len();
                if n == 0 {
                    return Err(invalid("This rule does not exist any more."));
                }
                let text = if n == 1 { "Delete a rule".into() } else { format!("Delete {n} rules") };
                self.commit(rules, self.profiles.clone(), Some(&text))?;
                done(if n == 1 { "Rule deleted.".into() } else { format!("{n} rules deleted.") })
            }
            Request::Undo {} => self.undo(admin),
            Request::CheckRules {} => {
                Ok(Reply::Findings(check(&self.rules, &|p| p == "System" || stamp(p).is_some())))
            }
            Request::Simulate { question: q } => {
                let program = paths::canonical(&q.program).unwrap_or(q.program);
                let app = app_id(&program).map_err(|_| invalid("Enter the full path of a program, such as C:\\Tools\\app.exe."))?;
                let out = q.direction == Direction::Out;
                let v = self.plan.classify(&Conn {
                    direction: q.direction,
                    app,
                    remote: q.remote.to_canonical(),
                    remote_port: if out { q.port } else { 0 },
                    local_port: if out { 0 } else { q.port },
                    protocol: q.protocol.number(),
                    loopback: q.remote.is_loopback(),
                });
                Ok(Reply::Decision(Decision { allowed: v.allowed, ask: v.ask, why: v.why }))
            }

            Request::History { program, allowed, text, before, since, until, limit } => {
                self.flush();
                let text = text.filter(|t| !t.is_empty());
                let filter = HistoryFilter { program, allowed, text, before, since, until };
                let rows = self.db.history(&filter, limit.min(5000)).map_err(database)?;
                Ok(Reply::History(
                    rows.into_iter()
                        .map(|(id, e, count)| HistoryRow {
                            id,
                            at: e.minute,
                            name: self.name(e.program),
                            program: e.program,
                            host: self.host(&e.remote),
                            direction: e.direction,
                            remote: e.remote,
                            port: e.port,
                            protocol: e.protocol,
                            allowed: e.allowed,
                            count,
                            why: e.why,
                        })
                        .collect(),
                ))
            }
            Request::Usage { days } => {
                self.flush();
                let since = system::local_midnight(now_ms() - i64::from(days.clamp(1, 366) - 1) * DAY_MS);
                let rows = self.db.usage_since(since).map_err(database)?;
                let mut day_of = HashMap::new();
                let mut sums: BTreeMap<(Millis, i64), (u64, u64)> = BTreeMap::new();
                for (hour, program, sent, received) in rows {
                    let day = *day_of.entry(hour).or_insert_with(|| system::local_midnight(hour));
                    let sum = sums.entry((day, program)).or_default();
                    sum.0 += sent;
                    sum.1 += received;
                }
                Ok(Reply::Usage(
                    sums.into_iter()
                        .map(|((day, program), (sent, received))| UsageRow { day, program, name: self.name(program), sent, received })
                        .collect(),
                ))
            }
            Request::Summary { since, step_minutes, program } => self.summary(since, step_minutes, program),
            Request::Speed {} => {
                let now = now_ms();
                let programs = self.speed.programs(now).into_iter().take(100).filter_map(|(id, (sent, received))| {
                    let p = self.programs.get(&id)?;
                    Some(ProgramSpeed { program: id, name: p.name.clone(), path: p.path.clone(), sent, received })
                });
                Ok(Reply::Speed(sluice_ipc::Speed {
                    step_ms: speed::STEP_MS as u32,
                    samples: self.speed.samples(now),
                    programs: programs.collect(),
                }))
            }
            Request::Alerts {} => {
                let rows = self.db.alerts(500).map_err(database)?;
                Ok(Reply::Alerts(
                    rows.into_iter()
                        .map(|a| AlertRow {
                            id: a.id,
                            at: a.at,
                            name: self.name(a.program),
                            program: a.program,
                            before: a.before,
                            after: a.after,
                            asked_again: a.asked_again,
                        })
                        .collect(),
                ))
            }

            Request::Profiles {} => {
                if let Ok(networks) = system::networks() {
                    self.on_networks(networks);
                }
                Ok(Reply::Profiles(self.profiles.clone()))
            }
            Request::SaveProfile { profile } => self.save_profile(profile),
            Request::DeleteProfile { id } => {
                let name = self.profile_name(id)?;
                let rules = self.rules.iter().filter(|r| r.profile != Some(id)).cloned().collect();
                let profiles = self.profiles.iter().filter(|p| p.id != id).cloned().collect();
                self.commit(rules, profiles, Some(&format!("Delete profile {name}")))?;
                if self.profile == Some(id) {
                    self.switch_profile(None)?;
                }
                done(format!("Deleted {name} and its rules."))
            }
            Request::SwitchProfile { id } => {
                let name = id.map(|id| self.profile_name(id)).transpose()?;
                self.switch_profile(id)?;
                done(name.map_or("No profile is active.".into(), |n| format!("{n} is active.")))
            }

            Request::Snapshots {} => {
                let rows = self.db.snapshots().map_err(database)?;
                Ok(Reply::Snapshots(rows.into_iter().map(|s| SnapshotRow { id: s.id, at: s.at, name: s.name }).collect()))
            }
            Request::SaveSnapshot { name } => {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 100 {
                    return Err(invalid("Give the snapshot a name of at most 100 characters."));
                }
                self.db.save_snapshot(name, now_ms()).map_err(database)?;
                self.revisions.rules += 1;
                done(format!("Saved {} rules as {name}.", self.rules.len()))
            }
            Request::RestoreSnapshot { id } => {
                let gone = || invalid("This snapshot does not exist any more.");
                let name = self.db.snapshots().map_err(database)?.into_iter().find(|s| s.id == id).ok_or_else(gone)?.name;
                let (rules, profiles) = self.db.snapshot(id).map_err(database)?.ok_or_else(gone)?;
                self.commit(rules, profiles, Some(&format!("Restore {name}")))?;
                done(format!("Restored {name}."))
            }
            Request::DeleteSnapshot { id } => {
                if !self.db.delete_snapshot(id).map_err(database)? {
                    return Err(invalid("This snapshot does not exist any more."));
                }
                self.revisions.rules += 1;
                done("Snapshot deleted.".into())
            }

            Request::Blocklists {} => Ok(Reply::Blocklists(
                self.blocklists
                    .iter()
                    .map(|b| BlocklistRow {
                        id: b.id,
                        name: b.name.clone(),
                        enabled: b.enabled,
                        added: b.added,
                        entries: b.ranges.len() as u32,
                    })
                    .collect(),
            )),
            Request::ImportBlocklist { name, text } => self.import_blocklist(name, &text),
            Request::EnableBlocklist { id, enabled } => {
                let mut b = self.blocklist(id)?.clone();
                b.enabled = enabled;
                self.db.save_blocklist(&b).map_err(database)?;
                let name = b.name.clone();
                self.blocklists.iter_mut().filter(|x| x.id == id).for_each(|x| x.enabled = enabled);
                self.revisions.rules += 1;
                self.apply()?;
                done(if enabled { format!("{name} is in use.") } else { format!("{name} is not used any more.") })
            }
            Request::DeleteBlocklist { id } => {
                let name = self.blocklist(id)?.name.clone();
                self.db.delete_blocklist(id).map_err(database)?;
                self.blocklists.retain(|b| b.id != id);
                self.revisions.rules += 1;
                self.apply()?;
                done(format!("Deleted {name}."))
            }

            Request::Export {} => Ok(Reply::Config(Config {
                sluice: 1,
                mode: self.mode,
                // Temporary rules mean nothing on another PC.
                rules: self.rules.iter().filter(|r| r.lifetime == Lifetime::Always).cloned().collect(),
                profiles: self.profiles.clone(),
            })),
            Request::Import { config } => self.import(config),

            Request::Settings {} => Ok(Reply::Settings(self.settings.clone())),
            Request::SetSettings { settings } => {
                self.set_settings(settings)?;
                done("Settings saved.".into())
            }
            Request::Restart {} => {
                log::write("A restart was asked for.");
                self.restart = true;
                done("The service starts again.".into())
            }
            Request::Log { lines } => Ok(Reply::Log(log::tail(usize::from(lines.min(500))))),
        }
    }

    /// Everything the charts need, about the same time.
    fn summary(&mut self, since: Millis, step_minutes: u32, program: Option<i64>) -> Outcome {
        let now = now_ms();
        let step = i64::from(step_minutes) * MINUTE_MS;
        if since < 0 || since > now || step == 0 || (now - since) / step >= MAX_STEPS {
            return Err(invalid("This period cannot be summed up in these steps."));
        }
        self.flush();
        let mut steps: Vec<Step> = (0..=(now - since) / step).map(|i| Step { at: since + i * step, ..Default::default() }).collect();
        let mut programs: HashMap<i64, Step> = HashMap::new();
        for (at, id, allowed, count) in self.db.counts_since(since, step, program).map_err(database)? {
            let all = usize::try_from(at).ok().and_then(|at| steps.get_mut(at));
            for sum in [all, Some(programs.entry(id).or_default())].into_iter().flatten() {
                *if allowed { &mut sum.allowed } else { &mut sum.blocked } += count;
            }
        }
        for (hour, id, sent, received) in self.db.usage_since(since).map_err(database)? {
            if program.is_some_and(|p| p != id) {
                continue;
            }
            let all = usize::try_from((hour - since) / step).ok().and_then(|at| steps.get_mut(at));
            for sum in [all, Some(programs.entry(id).or_default())].into_iter().flatten() {
                sum.sent += sent;
                sum.received += received;
            }
        }
        let mut sums: Vec<ProgramSum> = programs
            .into_iter()
            .filter_map(|(id, s)| {
                let p = self.programs.get(&id)?;
                let (name, path) = (p.name.clone(), p.path.clone());
                Some(ProgramSum { program: id, name, path, allowed: s.allowed, blocked: s.blocked, sent: s.sent, received: s.received })
            })
            .collect();
        sums.sort_by_key(|s| (std::cmp::Reverse(s.sent + s.received), std::cmp::Reverse(s.allowed + s.blocked), s.program));
        let addresses = self.db.top_addresses(since, program, 12).map_err(database)?;
        let mut new_programs: Vec<NewProgram> = self
            .programs
            .values()
            .filter(|p| p.first_seen >= since && program.is_none_or(|id| id == p.id))
            .map(|p| NewProgram { program: p.id, name: p.name.clone(), path: p.path.clone(), first_seen: p.first_seen })
            .collect();
        new_programs.sort_by_key(|p| (std::cmp::Reverse(p.first_seen), p.program));
        new_programs.truncate(50);
        Ok(Reply::Summary(Summary {
            steps,
            programs: sums,
            addresses: addresses
                .into_iter()
                .map(|(remote, allowed, blocked)| AddressSum { host: self.host(&remote), remote, allowed, blocked })
                .collect(),
            new_programs,
        }))
    }

    /// The rights of a client. Our own app was approved when an administrator
    /// installed it. It gets no rights that its user could not approve.
    pub fn rights(&self, client: Admin, is_our_app: bool) -> Admin {
        if client == Admin::Member && is_our_app && self.settings.trust_app { Admin::Elevated } else { client }
    }

    fn authorize(&self, admin: Admin, right: Right) -> Result<(), Failure> {
        let ok = match right {
            Right::Read => true,
            Right::Approve if self.settings.admin_approval => admin == Admin::Elevated,
            Right::Edit | Right::Approve => admin != Admin::No,
        };
        ok.then_some(()).ok_or_else(|| failure(FailureKind::NeedsAdmin, "This change needs administrator approval."))
    }

    fn status(&self, admin: Admin) -> Status {
        // Whole programs that a rule blocks at this moment.
        let used_up = |r: &Rule| self.used_up(r);
        let input = self.input(self.mode, &[], &[], &used_up);
        let blocked: HashSet<String> = self
            .rules
            .iter()
            .filter(|r| r.action == Action::Block && !r.is_specific() && plan::is_active(r, &input))
            .filter_map(|r| r.program.as_deref().map(names::key))
            .collect();
        let off = self.effective_mode() == Mode::Off;
        let problems = [
            self.filter_problem.clone().map(Problem::Filters),
            self.damaged.clone().map(Problem::Database),
            self.traffic_problem.clone().map(Problem::Traffic),
        ];
        Status {
            version: env!("CARGO_PKG_VERSION").into(),
            mode: self.mode,
            protecting: !off && self.enforcer.is_some() && self.filter_problem.is_none(),
            paused_until: self.paused_until,
            problems: problems.into_iter().flatten().collect(),
            blocked_programs: blocked.len() as u32,
            waiting: self.waiting.len() as u32,
            filters: self.enforcer.as_ref().map_or(0, |e| e.len() as u32),
            profile: self.profile,
            networks: self.networks.clone(),
            started: self.started,
            may_edit: admin != Admin::No,
            undo: self.db.last_step().ok().flatten().map(|s| s.1),
            setup_done: self.setup_done,
            limited_to: self.scope.as_ref().map(|s| s.folder.display().to_string()),
        }
    }

    fn set_mode(&mut self, mode: Mode) -> Result<(), Failure> {
        self.db.set_setting("mode", &mode).map_err(database)?;
        self.mode = mode;
        self.paused_until = None;
        // Choosing a mode shows that the user knows about the damaged file.
        if self.damaged.take().is_some() {
            self.db.set_setting("damaged", &None::<String>).map_err(database)?;
        }
        if mode != Mode::Ask {
            self.stop_waiting(|s, id| !s.asks_about(id));
        }
        log::write(format!("Mode: {mode:?}"));
        self.revisions.programs += 1;
        self.apply()
    }

    /// True if a rule, not the mode, asks about this program.
    fn asks_about(&self, id: i64) -> bool {
        self.programs.get(&id).is_some_and(|p| self.rules_of(&names::key(&p.path)).any(|r| r.action == Action::Ask))
    }

    fn stop_waiting(&mut self, which: impl Fn(&Self, i64) -> bool) {
        let ids: Vec<i64> = self.waiting.keys().copied().filter(|id| which(self, *id)).collect();
        for id in ids {
            self.waiting.remove(&id);
            self.parents.remove(&id);
            self.changed_signer.remove(&id);
            self.revisions.waiting += 1;
            self.revisions.status += 1;
            self.revisions.programs += 1;
        }
    }

    fn known(&self, id: i64) -> Result<&Program, Failure> {
        self.programs.get(&id).ok_or_else(|| invalid("This program is not in the list any more."))
    }

    fn name(&self, id: i64) -> String {
        self.programs.get(&id).map_or_else(|| "Removed program".into(), |p| p.name.clone())
    }

    fn name_all(&self, ids: &[i64]) -> String {
        match ids {
            [one] => self.name(*one),
            many => format!("{} programs", many.len()),
        }
    }

    fn rules_of<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Rule> {
        self.rules.iter().filter(move |r| r.program.as_deref().is_some_and(|p| names::key(p) == key))
    }

    /// `rules` are all rules for this program.
    fn row(&self, p: &Program, rules: &[&Rule]) -> ProgramRow {
        let now = now_ms();
        let plain: Vec<&Rule> = rules
            .iter()
            .copied()
            .filter(|r| r.is_plain() && r.enabled && !matches!(r.lifetime, Lifetime::Until(t) if t <= now))
            .collect();
        // Same order as in the plan: temporary rules win.
        let decides = |d: Direction| {
            plain.iter().filter(|r| r.applies_to(d)).min_by_key(|r| (r.lifetime == Lifetime::Always, r.action != Action::Block))
        };
        let (outgoing, incoming) = (decides(Direction::Out), decides(Direction::In));
        let (strip, blocked) = self.strips.get(&p.id).map(|s| s.text(now / MINUTE_MS)).unwrap_or_default();
        ProgramRow {
            id: p.id,
            name: p.name.clone(),
            path: p.path.clone(),
            signature: p.signature.clone(),
            last_seen: p.last_seen,
            outgoing: outgoing.map(|r| r.action),
            incoming: incoming.map(|r| r.action),
            ends: [outgoing, incoming].into_iter().flatten().map(|r| r.lifetime).find(|l| *l != Lifetime::Always),
            more_rules: rules.iter().any(|r| !r.is_plain()),
            note: p.note.clone(),
            group: p.group.clone(),
            waiting: self.waiting.contains_key(&p.id),
            essential: self.is_essential(&p.path),
            strip,
            blocked,
        }
    }

    fn set_access(
        &mut self,
        programs: &[i64],
        direction: Option<Direction>,
        action: Option<Action>,
        lifetime: Lifetime,
        origin: Origin,
    ) -> Outcome {
        if programs.is_empty() {
            return Err(invalid("No program was chosen."));
        }
        if matches!(lifetime, Lifetime::Until(t) if t <= now_ms()) {
            return Err(invalid("This time is already over."));
        }
        let mut rules = self.rules.clone();
        for id in programs {
            let p = self.known(*id)?;
            if self.is_essential(&p.path) && matches!(action, Some(Action::Block | Action::Ask)) {
                return Err(invalid(format!(
                    "Windows needs {} for the network, sign-in, updates or time, so Sluice never blocks it.",
                    p.name
                )));
            }
            rules = with_access(rules, &p.path, direction, action, lifetime, origin);
        }
        let what = self.name_all(programs);
        let side = match direction {
            None => "",
            Some(Direction::Out) => " outgoing connections",
            Some(Direction::In) => " incoming connections",
        };
        let (step, text) = match action {
            Some(Action::Block) => (format!("Block {what}{side}"), format!("Blocked {what}{side}.")),
            Some(Action::Allow) => (format!("Allow {what}{side}"), format!("Allowed {what}{side}.")),
            Some(Action::Ask) => (format!("Ask about {what}{side}"), format!("Sluice will ask about {what}{side}.")),
            None => (format!("Remove the rule for {what}"), format!("Removed the rule for {what}. The mode decides now.")),
        };
        self.commit(rules, self.profiles.clone(), Some(&step))?;
        if action != Some(Action::Ask) {
            let ids: HashSet<i64> = programs.iter().copied().collect();
            self.stop_waiting(|_, id| ids.contains(&id));
        }
        Ok(Reply::Done(text))
    }

    fn waiting(&mut self) -> Vec<Waiting> {
        let ids: Vec<i64> = self.waiting.keys().copied().collect();
        for id in &ids {
            if !self.parents.contains_key(id)
                && let Some(parent) = self.programs.get(id).and_then(|p| running_parent(&p.path))
            {
                self.parents.insert(*id, parent);
            }
        }
        self.waiting
            .iter()
            .filter_map(|(id, w)| {
                let p = self.programs.get(id)?;
                Some(Waiting {
                    program: *id,
                    name: p.name.clone(),
                    path: p.path.clone(),
                    signature: p.signature.clone(),
                    signer_before: self.changed_signer.get(id).cloned(),
                    parent: self.parents.get(id).cloned(),
                    since: w.since,
                    attempts: w.attempts.iter().map(|a| Attempt { host: self.host(&a.remote), ..a.clone() }).collect(),
                    total: w.total,
                })
            })
            .collect()
    }

    /// The answer covers the directions the program has tried, no more.
    fn answer(&mut self, id: i64, answer: Answer) -> Outcome {
        let wait = self.waiting.get(&id).ok_or_else(|| invalid("This question was already answered."))?;
        let tried = |d: Direction| wait.attempts.iter().any(|a| a.direction == d);
        let direction = match (tried(Direction::Out), tried(Direction::In)) {
            (true, false) => Some(Direction::Out),
            (false, true) => Some(Direction::In),
            _ => None,
        };
        let (action, lifetime) = match answer {
            Answer::AllowOnce => (Action::Allow, Lifetime::Process),
            Answer::AllowHour => (Action::Allow, Lifetime::Until(now_ms() + HOUR_MS)),
            Answer::AllowAlways => (Action::Allow, Lifetime::Always),
            Answer::KeepBlocking => (Action::Block, Lifetime::Always),
        };
        self.set_access(&[id], direction, Some(action), lifetime, Origin::Popup)?;
        let name = self.name(id);
        Ok(Reply::Done(match answer {
            Answer::AllowOnce => format!("{name} can connect until it ends. It may have to try again."),
            Answer::AllowHour => format!("{name} can connect for 1 hour. It may have to try again."),
            Answer::AllowAlways => format!("{name} can always connect. It may have to try again."),
            Answer::KeepBlocking => format!("{name} stays blocked."),
        }))
    }

    fn forget(&mut self, ids: &[i64]) -> Outcome {
        for id in ids {
            let p = self.known(*id)?;
            if self.rules_of(&names::key(&p.path)).next().is_some() {
                return Err(invalid(format!("{} still has rules. Delete them first, so that no block is lost by accident.", p.name)));
            }
        }
        let what = self.name_all(ids);
        self.flush();
        self.db.delete_programs(ids).map_err(database)?;
        let ids: HashSet<i64> = ids.iter().copied().collect();
        self.stop_waiting(|_, id| ids.contains(&id));
        self.programs.retain(|id, _| !ids.contains(id));
        self.by_key.retain(|_, id| !ids.contains(id));
        self.by_app.retain(|_, id| !ids.contains(id));
        self.apps.retain(|id, _| !ids.contains(id));
        self.strips.retain(|id, _| !ids.contains(id));
        ids.iter().for_each(|id| self.speed.forget(*id));
        self.names = self.db.names().map_err(database)?.into_iter().collect();
        self.revisions.programs += 1;
        self.revisions.activity += 1;
        Ok(Reply::Done(format!("Removed {what} and its history from the list.")))
    }

    /// Checks a rule and completes it.
    fn prepare(&self, mut rule: Rule) -> Result<Rule, Failure> {
        rule.validate().map_err(invalid)?;
        if let Some(path) = &rule.program {
            let path = paths::canonical(path).unwrap_or_else(|_| path.clone());
            if app_id(&path).is_err() {
                return Err(invalid("Enter the full path of a program, such as C:\\Tools\\app.exe."));
            }
            if self.is_essential(&path) && rule.action != Action::Allow {
                return Err(invalid("Windows needs this program, so Sluice never blocks it."));
            }
            rule.program = Some(path);
        }
        if let Some(id) = rule.profile {
            self.profile_name(id)?;
        }
        rule.name = rule.name.trim().to_owned();
        Ok(rule)
    }

    /// The rules with new ones added. A new rule takes the place of one for
    /// the same connections, so that two do not contradict each other.
    fn with_rules(&self, new: Vec<Rule>) -> Result<Vec<Rule>, Failure> {
        let mut rules = self.rules.clone();
        for r in new {
            let r = Rule { id: 0, created: now_ms(), ..self.prepare(r)? };
            if let (true, true, Some(path)) = (r.is_plain(), r.enabled, &r.program) {
                rules = with_access(rules, path, r.direction, Some(r.action), r.lifetime, r.origin);
                let key = names::key(path);
                let made = |o: &&mut Rule| {
                    o.is_plain() && o.action == r.action && o.lifetime == r.lifetime && o.program.as_deref().is_some_and(|p| names::key(p) == key)
                };
                if let (false, Some(o)) = (r.name.is_empty(), rules.iter_mut().find(made)) {
                    o.name = r.name;
                }
                continue;
            }
            rules.retain(|o| !(o.direction == r.direction && o.lifetime == r.lifetime && o.enabled && r.enabled && same_target(o, &r)));
            rules.push(r);
        }
        Ok(rules)
    }

    fn save_rule(&mut self, rule: Rule) -> Outcome {
        let mut rule = self.prepare(rule)?;
        let mut rules = self.rules.clone();
        let (step, text) = if rule.id == 0 {
            rule.created = now_ms();
            rules.push(rule);
            ("Add a rule", "Rule added.")
        } else {
            let old = rules.iter_mut().find(|r| r.id == rule.id).ok_or_else(|| invalid("This rule does not exist any more."))?;
            rule.created = old.created;
            *old = rule;
            ("Change a rule", "Rule saved.")
        };
        self.commit(rules, self.profiles.clone(), Some(step))?;
        Ok(Reply::Done(text.into()))
    }

    fn set_settings(&mut self, settings: Settings) -> Result<(), Failure> {
        if !(1..=3650).contains(&settings.history_days) {
            return Err(invalid("History can be kept from 1 to 3650 days."));
        }
        // Kept apart, because older versions refuse a setting they do not
        // know, and going back after a failed update must work.
        let old = serde_json::json!({ "admin_approval": settings.admin_approval, "history_days": settings.history_days });
        self.db.set_setting("settings", &old).map_err(database)?;
        self.db.set_setting("names", &settings.names).map_err(database)?;
        self.db.set_setting("trust_app", &settings.trust_app).map_err(database)?;
        if !settings.names {
            self.db.delete_names().map_err(database)?;
            self.names.clear();
            self.new_names.clear();
            self.resolved.clear();
            self.unnamed.clear();
        }
        self.settings = settings;
        self.delete_old_history();
        self.revisions.status += 1;
        log::write("Settings changed.");
        Ok(())
    }

    fn finish_setup(&mut self, setup: Option<Setup>) -> Outcome {
        let text = match setup {
            None => "The setup was skipped. Nothing was changed.",
            Some(s) => {
                let rules = self.with_rules(s.rules)?;
                if rules != self.rules {
                    self.commit(rules, self.profiles.clone(), Some("Set up Sluice"))?;
                }
                self.set_settings(s.settings)?;
                self.set_mode(s.mode)?;
                "Sluice is set up."
            }
        };
        self.db.set_setting("setup_done", &true).map_err(database)?;
        self.setup_done = true;
        self.revisions.status += 1;
        Ok(Reply::Done(text.into()))
    }

    /// Asks the same plan that Windows gets, for this one rule and what is in
    /// the history. Times and limits are left out, as they say when, not what.
    fn preview(&mut self, rule: Rule) -> Outcome {
        const DAYS: i64 = 7;
        const MOST: u32 = 50_000;
        let rule = self.prepare(rule)?;
        self.flush();
        let key = rule.program.as_deref().map(names::key);
        let program = key.as_ref().and_then(|k| self.by_key.get(k)).copied();
        let now = now_ms();
        let rows = if key.is_some() && program.is_none() {
            vec![]
        } else {
            let filter = HistoryFilter { program, since: Some(now - DAYS * DAY_MS), ..Default::default() };
            self.db.history(&filter, MOST).map_err(database)?
        };
        let alone = [Rule {
            id: i64::MAX,
            lifetime: Lifetime::Always,
            schedule: None,
            more_times: vec![],
            limit: None,
            profile: None,
            enabled: true,
            ..rule.clone()
        }];
        let plan = plan::compile(&self.input(Mode::BlockChosen, &alone, &[], &|_| true));
        let (mut matched, mut of) = (0u32, 0u32);
        let mut programs = HashSet::new();
        let mut places: HashMap<String, (u32, u32)> = HashMap::new();
        let mut decided: HashMap<(i64, Direction, String, u16, u8), bool> = HashMap::new();
        for (_, e, count) in rows {
            of += count;
            let hit = *decided.entry((e.program, e.direction, e.remote.clone(), e.port, e.protocol)).or_insert_with(|| {
                let Ok(remote) = e.remote.parse() else { return false };
                let out = e.direction == Direction::Out;
                let conn = Conn {
                    direction: e.direction,
                    app: self.apps.get(&e.program).cloned().unwrap_or_default(),
                    remote,
                    remote_port: if out { e.port } else { 0 },
                    local_port: if out { 0 } else { e.port },
                    protocol: e.protocol,
                    loopback: false,
                };
                plan.classify(&conn).why == Some(Why::Rule(i64::MAX))
            });
            if hit {
                matched += count;
                programs.insert(e.program);
                let sum = places.entry(e.remote).or_default();
                *if e.allowed { &mut sum.0 } else { &mut sum.1 } += count;
            }
        }
        let mut addresses: Vec<AddressSum> = places
            .into_iter()
            .map(|(remote, (allowed, blocked))| AddressSum { host: self.host(&remote), remote, allowed, blocked })
            .collect();
        addresses.sort_by(|a, b| (b.allowed + b.blocked).cmp(&(a.allowed + a.blocked)).then_with(|| a.remote.cmp(&b.remote)));
        addresses.truncate(5);
        let used = match (rule.limit, program) {
            (Some(l), Some(id)) => Some(self.used_since(id, system::period_start(now, l.per))),
            (Some(_), None) => Some(0),
            (None, _) => None,
        };
        let reached = rule.limit.is_none_or(|l| used.is_some_and(|u| u >= l.bytes));
        let active = self.effective_mode() != Mode::Off && plan::is_active(&rule, &self.input(self.mode, &[], &[], &|_| reached));
        let mut others: Vec<Rule> = self.rules.iter().filter(|r| r.id != rule.id).cloned().collect();
        let id = rule.id;
        others.push(rule);
        let findings = check(&others, &|_| true)
            .into_iter()
            .filter(|f| match f {
                Finding::Missing { .. } => false,
                Finding::Duplicate { rule, of } => *rule == id || *of == id,
                Finding::Conflict { rule, wins } => *rule == id || *wins == id,
            })
            .collect();
        let programs = programs.len() as u32;
        Ok(Reply::Preview(Preview { days: DAYS as u32, matched, of, programs, addresses, used, active, findings }))
    }

    fn undo(&mut self, admin: Admin) -> Outcome {
        let (id, name) = self.db.last_step().map_err(database)?.ok_or_else(|| invalid("There is nothing to undo."))?;
        let (rules, profiles) = self.db.snapshot(id).map_err(database)?.ok_or_else(|| invalid("There is nothing to undo."))?;
        // Bringing something back must not need fewer rights than making it.
        let opens = |r: &Rule| r.program.is_none() && r.action == Action::Allow && !self.rules.contains(r);
        if rules.iter().any(opens) || profiles != self.profiles {
            self.authorize(admin, Right::Approve)?;
        }
        self.commit(rules, profiles, None)?;
        self.db.forget_step(id).map_err(database)?;
        self.revisions.status += 1;
        Ok(Reply::Done(format!("Undone: {name}.")))
    }

    fn profile_name(&self, id: i64) -> Result<String, Failure> {
        let found = self.profiles.iter().find(|p| p.id == id).map(|p| p.name.clone());
        found.ok_or_else(|| invalid("This profile does not exist any more."))
    }

    fn save_profile(&mut self, mut profile: Profile) -> Outcome {
        profile.name = profile.name.trim().to_owned();
        let name = profile.name.clone();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(invalid("Give the profile a name of at most 60 characters."));
        }
        if self.profiles.iter().any(|p| p.id != profile.id && p.name.eq_ignore_ascii_case(&name)) {
            return Err(invalid(format!("There is already a profile named {name}.")));
        }
        let mut profiles = self.profiles.clone();
        match profile.id {
            0 => profiles.push(profile),
            id => *profiles.iter_mut().find(|p| p.id == id).ok_or_else(|| invalid("This profile does not exist any more."))? = profile,
        }
        self.commit(self.rules.clone(), profiles, Some(&format!("Save profile {name}")))?;
        Ok(Reply::Done(format!("Saved {name}.")))
    }

    fn switch_profile(&mut self, id: Option<i64>) -> Result<(), Failure> {
        self.db.set_setting("profile", &id).map_err(database)?;
        self.profile = id;
        log::write(format!("Profile: {}", id.and_then(|id| self.profile_name(id).ok()).unwrap_or("none".into())));
        self.revisions.rules += 1;
        match self.profiles.iter().find(|p| Some(p.id) == id).and_then(|p| p.mode) {
            Some(mode) => self.set_mode(mode),
            None => self.apply(),
        }
    }

    fn blocklist(&self, id: i64) -> Result<&Blocklist, Failure> {
        self.blocklists.iter().find(|b| b.id == id).ok_or_else(|| invalid("This blocklist does not exist any more."))
    }

    fn import_blocklist(&mut self, name: String, text: &str) -> Outcome {
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(invalid("Give the blocklist a name of at most 100 characters."));
        }
        let (ranges, bad) = address::parse_blocklist(text);
        if ranges.is_empty() {
            return Err(invalid("No addresses were found. The file needs one address, network or range per line."));
        }
        let mut list = Blocklist { id: 0, name: name.clone(), enabled: true, added: now_ms(), ranges };
        let entries = list.ranges.len();
        list.id = self.db.save_blocklist(&list).map_err(database)?;
        let id = list.id;
        self.blocklists.push(list);
        if let Err(e) = self.apply() {
            self.blocklists.pop();
            self.db.delete_blocklist(id).map_err(database)?;
            self.apply_or_note();
            return Err(e);
        }
        self.revisions.rules += 1;
        let skipped = match bad.len() {
            0 => String::new(),
            1 => format!(" Line {} is not an address and was left out.", bad[0]),
            n => format!(" {n} lines are not addresses and were left out, the first is line {}.", bad[0]),
        };
        Ok(Reply::Done(format!("Imported {name} with {entries} entries.{skipped}")))
    }

    fn import(&mut self, config: Config) -> Outcome {
        if config.sluice != 1 {
            return Err(invalid("This file was made by a newer version of Sluice."));
        }
        let ids: HashSet<i64> = config.profiles.iter().map(|p| p.id).collect();
        if ids.len() != config.profiles.len() || ids.contains(&0) {
            return Err(invalid("The profiles in this file are not valid."));
        }
        for (i, r) in config.rules.iter().enumerate() {
            let bad = |why: &str| invalid(format!("Rule {} in this file is not valid. {why}", i + 1));
            r.validate().map_err(|e| bad(&e))?;
            if r.profile.is_some_and(|p| !ids.contains(&p)) {
                return Err(bad("It names a profile that is not in the file."));
            }
            if r.action != Action::Allow && r.program.as_deref().is_some_and(|p| self.is_essential(p)) {
                return Err(bad("It would block a program that Windows needs."));
            }
        }
        let rules: Vec<Rule> =
            config.rules.into_iter().map(|r| Rule { id: 0, origin: Origin::Import, created: now_ms(), ..r }).collect();
        let n = rules.len();
        self.commit(rules, config.profiles, Some("Import rules"))?;
        if self.profile.is_some_and(|p| !ids.contains(&p)) {
            self.switch_profile(None)?;
        }
        self.set_mode(config.mode)?;
        Ok(Reply::Done(format!("Imported {n} rules. The rules from before can be brought back with undo.")))
    }
}

/// Whose data a rule counts, and for how long.
fn limit_key(rule: &Rule) -> Option<(String, Per)> {
    Some((names::key(rule.program.as_deref()?), rule.limit?.per))
}

fn app_id(path: &str) -> sluice_platform::Result<String> {
    if path == "System" { Ok("system".into()) } else { paths::app_id(path) }
}

/// The rules after a program got a new plain rule.
fn with_access(
    rules: Vec<Rule>,
    path: &str,
    direction: Option<Direction>,
    action: Option<Action>,
    lifetime: Lifetime,
    origin: Origin,
) -> Vec<Rule> {
    let key = names::key(path);
    let temporary = lifetime != Lifetime::Always;
    let mut out = Vec::with_capacity(rules.len() + 1);
    for r in rules {
        let mine = r.is_plain() && r.program.as_deref().is_some_and(|p| names::key(p) == key);
        // A temporary rule sits on top of the lasting one, which comes back
        // when it ends.
        let replaced = mine && (!temporary || r.lifetime != Lifetime::Always);
        match (replaced, r.direction, direction) {
            (false, ..) => out.push(r),
            (true, None, Some(d)) => {
                let other = if d == Direction::Out { Direction::In } else { Direction::Out };
                out.push(Rule { direction: Some(other), ..r });
            }
            (true, Some(a), Some(b)) if a != b => out.push(r),
            _ => {}
        }
    }
    if let Some(action) = action {
        let same = |r: &&mut Rule| {
            r.is_plain()
                && r.enabled
                && r.action == action
                && r.lifetime == lifetime
                && r.direction.is_some()
                && r.program.as_deref().is_some_and(|p| names::key(p) == key)
        };
        // Outgoing and incoming with the same answer are one rule.
        match out.iter_mut().find(same) {
            Some(r) if direction.is_some() => r.direction = None,
            _ => out.push(Rule { lifetime, origin, created: now_ms(), ..Rule::for_program(path, direction, action) }),
        }
    }
    out
}

/// Why something was decided, for the log and the command line.
pub fn explain(why: Option<Why>) -> &'static str {
    match why {
        None => "No rule applies.",
        Some(Why::Loopback) => "Connections inside this PC are never blocked.",
        Some(Why::Windows) => "Windows needs it.",
        Some(Why::Rule(_)) => "A rule decides.",
        Some(Why::Blocklist(_)) => "The address is on a blocklist.",
        Some(Why::Mode) => "No rule applies, so the mode decides.",
    }
}

#[cfg(test)]
mod tests;
