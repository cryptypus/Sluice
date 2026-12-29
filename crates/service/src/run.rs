//! Puts the parts together and keeps them running.

use crate::inspect::inspect;
use crate::observe::Observer;
use crate::state::{Scope, Shared, State, now_ms};
use crate::{log, server};
use anyhow::Context;
use sluice_firewall::Wfp;
use sluice_platform::pipe::Signal;
use sluice_platform::traffic::Monitor;
use sluice_platform::wfp::Blocked;
use sluice_platform::{Result, system};
use sluice_storage::Database;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Options {
    pub data: PathBuf,
    /// Protect the data folder. Off for tests in a normal folder.
    pub secure: bool,
    pub pipe: String,
    /// Only look at programs in this folder, and never block others.
    pub scope: Option<String>,
    /// Made-up traffic and no filters. Only works in builds for tests.
    pub demo: bool,
}

/// Where the service keeps its data.
pub fn data_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into())).join("Sluice")
}

/// Users may read this file, to learn why the service stopped.
pub fn last_error_file(data: &Path) -> PathBuf {
    data.join("status").join("last-error.txt")
}

const TICK: Duration = Duration::from_secs(1);
/// How often a missing part is tried again.
const RETRY: Duration = Duration::from_secs(10);

/// Starts a thread. If it panics, the whole process ends: the filters vanish
/// with it and Windows starts the service again. That is better than a service
/// that looks alive but has stopped working.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().name(name.into()).spawn(move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
            std::process::exit(70);
        }
    });
    thread.expect("could not start a thread");
}

fn install_panic_hook(last_error: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        let text = format!("The service made an error: {info}");
        log::write(&text);
        let _ = std::fs::write(&last_error, text);
    }));
}

/// Runs until `stop` is set. `resumed` is set when the PC wakes up.
/// Returns true if it ended to be started again.
pub fn run(options: Options, stop: Signal, resumed: Arc<std::sync::atomic::AtomicBool>) -> anyhow::Result<bool> {
    let status = options.data.join("status");
    if options.secure {
        system::secure_folder(&options.data, false)?;
        system::secure_folder(&status, true)?;
    } else {
        std::fs::create_dir_all(&status)?;
    }
    log::open(&options.data);
    let last_error = last_error_file(&options.data);
    install_panic_hook(last_error.clone());
    log::write(format!("Sluice {} starts.", env!("CARGO_PKG_VERSION")));

    let result = run_parts(options, stop, resumed);
    match &result {
        Ok(_) => {
            let _ = std::fs::remove_file(&last_error);
            log::write("Stopped. All filters are removed.");
        }
        Err(e) => {
            log::write(format!("Stopped with an error: {e:#}"));
            let _ = std::fs::write(&last_error, format!("{e:#}"));
        }
    }
    result
}

fn run_parts(options: Options, stop: Signal, resumed: Arc<std::sync::atomic::AtomicBool>) -> anyhow::Result<bool> {
    #[cfg_attr(not(feature = "dev"), allow(unused_mut))]
    let mut opened = Database::open(&options.data.join("sluice.db"), now_ms()).context("The database could not be opened")?;
    let damaged = opened.damaged.map(|p| p.display().to_string());
    if let Some(path) = &damaged {
        log::write(format!("The database was damaged. It was kept as {path}. Sluice starts in mode Off."));
    }
    let scope = options.scope.as_deref().map(Scope::new).transpose().context("The test folder is not valid")?;
    if let Some(s) = &scope {
        log::write(format!("Limited to programs in {}.", s.folder.display()));
    }
    #[cfg(feature = "dev")]
    if options.demo {
        crate::demo::fill(&mut opened.database, now_ms())?;
    }
    let shared = Arc::new(Shared::new(State::new(opened.database, damaged, scope)?));

    // Blocked attempts come on a Windows thread that must not wait for us.
    let (blocked_tx, blocked_rx) = channel::<Blocked>();
    let state = shared.clone();
    spawn("blocked", move || {
        for blocked in blocked_rx {
            state.lock().on_blocked(blocked);
        }
    });
    let observer = Arc::new(Mutex::new(Observer::default()));
    let mut monitor = None;
    if !options.demo {
        open_filters(&shared, &blocked_tx);
        monitor = open_monitor(&shared, &observer);
    }
    #[cfg(feature = "dev")]
    if options.demo {
        let pretend = crate::demo::Pretend::default();
        shared.lock().attach(Box::new(pretend.clone()));
        shared.lock().demo = true;
        let (observer, blocked) = (observer.clone(), blocked_tx.clone());
        spawn("demo", move || pretend.run(observer, blocked));
    }

    let (inspect_tx, inspect_rx) = channel::<(i64, String)>();
    let state = shared.clone();
    spawn("inspect", move || {
        for (id, path) in inspect_rx {
            if let Some(found) = inspect(&path) {
                state.lock().inspected(id, found);
            }
        }
    });

    let (state, server_stop, pipe) = (shared.clone(), stop.clone(), options.pipe.clone());
    // Fail at once if another program holds the name.
    let served = std::thread::Builder::new().name("server".into()).spawn(move || server::serve(&pipe, state, server_stop))?;

    let mut every = Every::default();
    let mut restart = false;
    while !stop.wait(TICK) {
        if served.is_finished() {
            break;
        }
        let batch = {
            let mut o = observer.lock().unwrap_or_else(|e| e.into_inner());
            if every.minute() {
                o.forget_ended();
            }
            (!o.is_empty()).then(|| o.drain())
        };
        let networks = (every.networks() && shared.lock().profiles_use_networks()).then(system::networks);
        let mut state = shared.lock();
        if let Some(batch) = batch {
            state.on_batch(batch);
        }
        if resumed.swap(false, std::sync::atomic::Ordering::Relaxed) {
            log::write("The PC woke up.");
            state.check_filters();
        }
        if let Some(Ok(names)) = networks {
            state.on_networks(names);
        }
        state.tick();
        state.note_parents(&observer.lock().unwrap_or_else(|e| e.into_inner()));
        if every.save() {
            state.flush();
        }
        if every.check() {
            state.check_filters();
        }
        if every.hour() {
            state.delete_old_history();
        }
        for job in state.take_inspections() {
            let _ = inspect_tx.send(job);
        }
        restart = state.restart;
        if restart {
            break;
        }
        let has_engine = state.has_engine();
        drop(state);
        if every.retry() && !options.demo {
            if !has_engine {
                open_filters(&shared, &blocked_tx);
            }
            if monitor.is_none() {
                monitor = open_monitor(&shared, &observer);
            }
        }
    }

    // Open the internet first, then tidy up.
    shared.lock().detach();
    drop(monitor);
    if served.is_finished() && !restart {
        served.join().map_err(|_| anyhow::anyhow!("The pipe server failed"))?.context("The pipe could not be opened")?;
    }
    // Frees the name of the pipe for the next start.
    stop.set();
    Ok(restart)
}

fn open_filters(shared: &Arc<Shared>, blocked: &Sender<Blocked>) {
    let blocked = blocked.clone();
    match Wfp::open(move |b| drop(blocked.send(b))) {
        Ok(wfp) => shared.lock().attach(Box::new(wfp)),
        Err(e) => shared.lock().note_filter_problem(Some(e.to_string())),
    }
}

fn open_monitor(shared: &Arc<Shared>, observer: &Arc<Mutex<Observer>>) -> Option<Monitor> {
    let o = observer.clone();
    let started: Result<Monitor> =
        Monitor::start("Sluice traffic", move |e| o.lock().unwrap_or_else(|e| e.into_inner()).on_event(e));
    match started {
        Ok(m) => {
            shared.lock().note_traffic_problem(None);
            Some(m)
        }
        Err(e) => {
            shared.lock().note_traffic_problem(Some(e.to_string()));
            None
        }
    }
}

/// Which of the slower jobs are due.
struct Every {
    last: [Instant; 6],
}

impl Default for Every {
    fn default() -> Self {
        Every { last: [Instant::now(); 6] }
    }
}

impl Every {
    fn due(&mut self, job: usize, period: Duration) -> bool {
        let due = self.last[job].elapsed() >= period;
        if due {
            self.last[job] = Instant::now();
        }
        due
    }
    fn save(&mut self) -> bool {
        self.due(0, Duration::from_secs(5))
    }
    fn networks(&mut self) -> bool {
        self.due(1, Duration::from_secs(15))
    }
    fn check(&mut self) -> bool {
        self.due(2, Duration::from_secs(30))
    }
    fn minute(&mut self) -> bool {
        self.due(3, Duration::from_secs(60))
    }
    fn hour(&mut self) -> bool {
        self.due(4, Duration::from_secs(3600))
    }
    fn retry(&mut self) -> bool {
        self.due(5, RETRY)
    }
}
