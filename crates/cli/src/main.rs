//! `sluice`: everything the app can do, from the command line.

mod print;
mod service;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use sluice_core::*;
use sluice_ipc::*;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "sluice", version, about = "Allows and blocks network access per program.")]
struct Cli {
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the mode and whether protection is on.
    Status,
    /// Change the mode.
    Mode { mode: ModeArg },
    /// Remove all filters at once. Every program can connect.
    AllowEverything,
    /// Remove all filters for some minutes.
    Pause { minutes: u16 },
    /// End a pause, or put filters back that were removed.
    Resume,

    /// List the programs that used the network.
    Programs { search: Option<String> },
    /// Show one program.
    Program { program: String },
    /// Block a program.
    Block(Access),
    /// Allow a program.
    Allow(Access),
    /// Block a program and ask when it wants to connect.
    Ask(Access),
    /// Remove a program's rule, so the mode decides.
    Unset(Access),

    /// List programs that wait for an answer.
    Waiting,
    /// Answer for a waiting program.
    Answer { program: String, answer: AnswerArg },

    /// List, add, delete and check rules.
    #[command(subcommand)]
    Rules(Rules),
    /// Take back the last change to the rules.
    Undo,
    /// Tell what would happen to a connection, and why.
    Simulate {
        /// Full path of a program.
        program: String,
        /// IP address.
        address: std::net::IpAddr,
        port: u16,
        #[arg(long)]
        udp: bool,
        /// An incoming connection to this local port.
        #[arg(long)]
        incoming: bool,
    },

    /// List open connections.
    Connections,
    /// Show past connections, newest first.
    History {
        #[arg(long)]
        program: Option<String>,
        #[arg(long)]
        blocked: bool,
        /// Part of an address, or a port.
        #[arg(long)]
        search: Option<String>,
        #[arg(long, default_value_t = 100)]
        limit: u32,
        /// Print CSV.
        #[arg(long)]
        csv: bool,
    },
    /// Show data use per program and day.
    Usage {
        #[arg(long, default_value_t = 7)]
        days: u16,
    },
    /// Show how fast data moves right now, per program.
    Speed,
    /// Sum up connections, blocked attempts and data use.
    Summary {
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..=40))]
        days: u16,
        #[arg(long)]
        program: Option<String>,
    },
    /// List changed files of allowed programs.
    Alerts,

    /// List, create, delete and switch profiles.
    #[command(subcommand)]
    Profiles(Profiles),
    /// List, save, restore and delete snapshots of all rules.
    #[command(subcommand)]
    Snapshots(Snapshots),
    /// List, import, switch and delete blocklists.
    #[command(subcommand)]
    Blocklists(Blocklists),

    /// Write all rules, profiles and the mode to a file.
    Export { file: PathBuf },
    /// Replace all rules, profiles and the mode with those from a file.
    Import { file: PathBuf },

    /// Show or change the service's settings.
    Settings {
        /// Mode changes need administrator approval.
        #[arg(long)]
        admin_approval: Option<bool>,
        /// The Sluice app may make these changes without a prompt.
        #[arg(long)]
        trust_app: Option<bool>,
        /// How many days of history to keep.
        #[arg(long)]
        history_days: Option<u16>,
        /// Remember which name was looked up for an address.
        #[arg(long)]
        names: Option<bool>,
    },
    /// Show the service's log.
    Log {
        #[arg(default_value_t = 50)]
        lines: u16,
    },
    /// Install, start, stop and remove the Windows service.
    #[command(subcommand)]
    Service(ServiceCommand),

    /// Used by the app: sends one request with administrator rights.
    #[command(hide = true)]
    Approve { request: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    Off,
    BlockChosen,
    Ask,
    BlockAll,
}

impl From<ModeArg> for Mode {
    fn from(m: ModeArg) -> Mode {
        match m {
            ModeArg::Off => Mode::Off,
            ModeArg::BlockChosen => Mode::BlockChosen,
            ModeArg::Ask => Mode::Ask,
            ModeArg::BlockAll => Mode::BlockAll,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum AnswerArg {
    Once,
    Hour,
    Always,
    Block,
}

#[derive(Args)]
struct Access {
    /// Number from the list, or full path.
    program: String,
    /// Only outgoing connections.
    #[arg(long, conflicts_with = "incoming")]
    outgoing: bool,
    /// Only incoming connections.
    #[arg(long)]
    incoming: bool,
    /// End after this many minutes.
    #[arg(long)]
    minutes: Option<u32>,
}

#[derive(Subcommand)]
enum Rules {
    List,
    Add {
        action: ActionArg,
        /// Full path. Without it, the rule covers every program.
        #[arg(long)]
        program: Option<String>,
        /// Addresses, networks (10.0.0.0/8) and ranges (10.0.0.1-10.0.0.9),
        /// separated by commas, or the words "internet" and "local".
        #[arg(long)]
        address: Option<Places>,
        /// Ports and ranges (80,443,6000-7000).
        #[arg(long)]
        port: Option<Ports>,
        #[arg(long)]
        protocol: Option<ProtocolArg>,
        #[arg(long, conflicts_with = "incoming")]
        outgoing: bool,
        #[arg(long)]
        incoming: bool,
        /// Only at these times, such as "mon-fri 22:00-06:00" or "daily 22:00-06:00".
        #[arg(long)]
        /// Can be used several times.
        when: Vec<String>,
        /// Only after the program moved this much data, such as "5GB/day",
        /// "20GB/week" or "500MB/month".
        #[arg(long)]
        limit: Option<String>,
        /// What you call the rule.
        #[arg(long)]
        name: Option<String>,
        /// Number of a profile.
        #[arg(long)]
        profile: Option<i64>,
    },
    Delete { ids: Vec<i64> },
    /// Look for missing programs, duplicates and conflicts.
    Check,
}

#[derive(Clone, Copy, ValueEnum)]
enum ActionArg {
    Allow,
    Block,
    Ask,
}

#[derive(Clone, Copy, ValueEnum)]
enum ProtocolArg {
    Tcp,
    Udp,
}

#[derive(Subcommand)]
enum Profiles {
    List,
    Save {
        name: String,
        /// Change the profile with this number.
        #[arg(long)]
        id: Option<i64>,
        #[arg(long)]
        mode: Option<ModeArg>,
        /// Switch to it on this network. Can be given more than once.
        #[arg(long)]
        network: Vec<String>,
    },
    Delete { id: i64 },
    /// Activate a profile. Without a number, none is active.
    Switch { id: Option<i64> },
}

#[derive(Subcommand)]
enum Snapshots {
    List,
    Save { name: String },
    Restore { id: i64 },
    Delete { id: i64 },
}

#[derive(Subcommand)]
enum Blocklists {
    List,
    Import {
        file: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
    Enable { id: i64 },
    Disable { id: i64 },
    Delete { id: i64 },
}

#[derive(Subcommand)]
enum ServiceCommand {
    Install {
        /// Do not start it with Windows.
        #[arg(long)]
        manual: bool,
        /// For tests: only look at programs in this folder.
        #[arg(long, requires = "manual")]
        scope: Option<String>,
    },
    Uninstall {
        /// Keep rules and history.
        #[arg(long)]
        keep_data: bool,
    },
    Start,
    Stop,
    Restart,
    Status,
    #[command(hide = true)]
    BeforeUpdate,
    #[command(hide = true)]
    AfterUpdate,
}

fn main() -> ExitCode {
    sluice_platform::system::restrict_library_search();
    let cli = Cli::parse();
    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let failure = e.downcast_ref::<Refused>().map(|r| &r.0);
            if cli.json {
                let kind = failure.map_or(FailureKind::Internal, |f| f.kind);
                println!("{}", serde_json::json!({ "error": Failure { kind, message: format!("{e:#}") } }));
            } else {
                eprintln!("{e:#}");
                if failure.is_some_and(|f| f.kind == FailureKind::NeedsAdmin) {
                    eprintln!("Run this command in a terminal that was started as administrator.");
                }
            }
            ExitCode::from(match failure.map(|f| f.kind) {
                Some(FailureKind::NeedsAdmin) => 5,
                Some(FailureKind::Unreachable) => 4,
                _ => 1,
            })
        }
    }
}

/// A refusal from the service, kept so that the exit code can tell.
#[derive(Debug)]
struct Refused(Failure);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.message)
    }
}

impl std::error::Error for Refused {}

fn ask(request: Request) -> Result<Reply> {
    let mut client = Client::connect().map_err(|f| {
        let why = service::last_error().filter(|_| f.kind == FailureKind::Unreachable);
        let message = why.map_or(f.message.clone(), |w| format!("{} It stopped with this error: {w}", f.message));
        Refused(Failure { message, ..f })
    })?;
    Ok(client.call(request).map_err(Refused)?)
}

/// Finds a program by number, path or name.
fn find(what: &str) -> Result<i64> {
    let Reply::Programs(all) = ask(Request::Programs {})? else { bail!("unexpected answer") };
    let real = sluice_platform::paths::canonical(what).unwrap_or_else(|_| what.to_owned());
    if let Some(p) = all.iter().find(|p| p.id.to_string() == what || p.path.eq_ignore_ascii_case(&real)) {
        return Ok(p.id);
    }
    let named: Vec<_> = all
        .iter()
        .filter(|p| names::file_name(&p.path).eq_ignore_ascii_case(what) || p.name.eq_ignore_ascii_case(what))
        .collect();
    match named[..] {
        [one] => Ok(one.id),
        [] => bail!("No program in the list matches \u{201c}{what}\u{201d}. For a program that has not connected yet, use: sluice rules add block --program <path>"),
        _ => bail!("Several programs are called \u{201c}{what}\u{201d}. Use the number or the full path."),
    }
}

fn direction(outgoing: bool, incoming: bool) -> Option<Direction> {
    match (outgoing, incoming) {
        (true, _) => Some(Direction::Out),
        (_, true) => Some(Direction::In),
        _ => None,
    }
}

fn now_ms() -> Millis {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as Millis)
}

fn set_access(a: &Access, action: Option<Action>) -> Result<Request> {
    Ok(Request::SetAccess {
        programs: vec![find(&a.program)?],
        direction: direction(a.outgoing, a.incoming),
        action,
        lifetime: a.minutes.map_or(Lifetime::Always, |m| Lifetime::Until(now_ms() + i64::from(m) * 60_000)),
    })
}

fn run(cli: &Cli) -> Result<()> {
    let request = match &cli.command {
        Command::Service(c) => return run_service(c, cli.json),
        Command::Export { file } => {
            let Reply::Config(config) = ask(Request::Export {})? else { bail!("unexpected answer") };
            std::fs::write(file, serde_json::to_string_pretty(&config)?).with_context(|| format!("{} cannot be written", file.display()))?;
            return print::reply(&Reply::Done(format!("Exported {} rules to {}.", config.rules.len(), file.display())), cli.json);
        }
        Command::History { csv: true, .. } => {
            let Reply::History(rows) = ask(to_request(&cli.command)?)? else { bail!("unexpected answer") };
            print!("{}", print::history_csv(&rows));
            return Ok(());
        }
        other => to_request(other)?,
    };
    print::reply(&ask(request)?, cli.json)
}

fn to_request(command: &Command) -> Result<Request> {
    let read = |file: &PathBuf| std::fs::read_to_string(file).with_context(|| format!("{} cannot be read", file.display()));
    Ok(match command {
        Command::Status => Request::Status {},
        Command::Mode { mode } => Request::SetMode { mode: (*mode).into() },
        Command::AllowEverything => Request::AllowEverything {},
        Command::Pause { minutes } => Request::Pause { minutes: *minutes },
        Command::Resume => Request::Resume {},
        Command::Programs { search: None } => Request::Programs {},
        Command::Programs { search: Some(text) } => return search(text),
        Command::Program { program } => Request::Program { id: find(program)? },
        Command::Block(a) => set_access(a, Some(Action::Block))?,
        Command::Allow(a) => set_access(a, Some(Action::Allow))?,
        Command::Ask(a) => set_access(a, Some(Action::Ask))?,
        Command::Unset(a) => set_access(a, None)?,
        Command::Waiting => Request::Waiting {},
        Command::Answer { program, answer } => Request::Answer {
            program: find(program)?,
            answer: match answer {
                AnswerArg::Once => Answer::AllowOnce,
                AnswerArg::Hour => Answer::AllowHour,
                AnswerArg::Always => Answer::AllowAlways,
                AnswerArg::Block => Answer::KeepBlocking,
            },
        },
        Command::Rules(Rules::List) => Request::Rules {},
        Command::Rules(Rules::Delete { ids }) => Request::DeleteRules { ids: ids.clone() },
        Command::Rules(Rules::Check) => Request::CheckRules {},
        Command::Rules(Rules::Add { action, program, address, port, protocol, outgoing, incoming, when, profile, limit, name }) => {
            let action = match action {
                ActionArg::Allow => Action::Allow,
                ActionArg::Block => Action::Block,
                ActionArg::Ask => Action::Ask,
            };
            let mut times = when.iter().map(|w| parse_schedule(w)).collect::<Result<Vec<_>>>()?.into_iter();
            Request::SaveRule {
                rule: Rule {
                    program: program.clone(),
                    remote: address.clone(),
                    port: port.clone(),
                    protocol: protocol.map(|p| match p {
                        ProtocolArg::Tcp => Protocol::Tcp,
                        ProtocolArg::Udp => Protocol::Udp,
                    }),
                    schedule: times.next(),
                    more_times: times.collect(),
                    limit: limit.as_deref().map(parse_limit).transpose()?,
                    name: name.clone().unwrap_or_default(),
                    profile: *profile,
                    ..Rule::for_program("", direction(*outgoing, *incoming), action)
                },
            }
        }
        Command::Undo => Request::Undo {},
        Command::Simulate { program, address, port, udp, incoming } => Request::Simulate {
            question: Question {
                program: program.clone(),
                direction: if *incoming { Direction::In } else { Direction::Out },
                remote: *address,
                port: *port,
                protocol: if *udp { Protocol::Udp } else { Protocol::Tcp },
            },
        },
        Command::Connections => Request::Connections {},
        Command::History { program, blocked, search, limit, .. } => Request::History {
            program: program.as_deref().map(find).transpose()?,
            allowed: blocked.then_some(false),
            text: search.clone(),
            before: None,
            since: None,
            until: None,
            limit: *limit,
        },
        Command::Usage { days } => Request::Usage { days: *days },
        Command::Speed => Request::Speed {},
        Command::Summary { days, program } => Request::Summary {
            since: now_ms() - i64::from(*days) * 86_400_000,
            step_minutes: 60,
            program: program.as_deref().map(find).transpose()?,
        },
        Command::Alerts => Request::Alerts {},
        Command::Profiles(Profiles::List) => Request::Profiles {},
        Command::Profiles(Profiles::Save { name, id, mode, network }) => Request::SaveProfile {
            profile: Profile { id: id.unwrap_or(0), name: name.clone(), mode: mode.map(Into::into), networks: network.clone() },
        },
        Command::Profiles(Profiles::Delete { id }) => Request::DeleteProfile { id: *id },
        Command::Profiles(Profiles::Switch { id }) => Request::SwitchProfile { id: *id },
        Command::Snapshots(Snapshots::List) => Request::Snapshots {},
        Command::Snapshots(Snapshots::Save { name }) => Request::SaveSnapshot { name: name.clone() },
        Command::Snapshots(Snapshots::Restore { id }) => Request::RestoreSnapshot { id: *id },
        Command::Snapshots(Snapshots::Delete { id }) => Request::DeleteSnapshot { id: *id },
        Command::Blocklists(Blocklists::List) => Request::Blocklists {},
        Command::Blocklists(Blocklists::Import { file, name }) => {
            let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned());
            Request::ImportBlocklist { name: name.clone().or(stem).unwrap_or_default(), text: read(file)? }
        }
        Command::Blocklists(Blocklists::Enable { id }) => Request::EnableBlocklist { id: *id, enabled: true },
        Command::Blocklists(Blocklists::Disable { id }) => Request::EnableBlocklist { id: *id, enabled: false },
        Command::Blocklists(Blocklists::Delete { id }) => Request::DeleteBlocklist { id: *id },
        Command::Import { file } => Request::Import {
            config: serde_json::from_str(&read(file)?).context("This file is not an export of Sluice")?,
        },
        Command::Settings { admin_approval, trust_app, history_days, names } => {
            if admin_approval.is_none() && trust_app.is_none() && history_days.is_none() && names.is_none() {
                return Ok(Request::Settings {});
            }
            let Reply::Settings(mut settings) = ask(Request::Settings {})? else { bail!("unexpected answer") };
            settings.admin_approval = admin_approval.unwrap_or(settings.admin_approval);
            settings.trust_app = trust_app.unwrap_or(settings.trust_app);
            settings.history_days = history_days.unwrap_or(settings.history_days);
            settings.names = names.unwrap_or(settings.names);
            Request::SetSettings { settings }
        }
        Command::Log { lines } => Request::Log { lines: *lines },
        Command::Approve { request } => serde_json::from_slice(&from_hex(request).context("not a request")?)?,
        Command::Service(_) | Command::Export { .. } => unreachable!("handled before"),
    })
}

/// The list is short enough to filter it here.
fn search(text: &str) -> Result<Request> {
    let Reply::Programs(all) = ask(Request::Programs {})? else { bail!("unexpected answer") };
    let text = text.to_lowercase();
    let hits: Vec<ProgramRow> =
        all.into_iter().filter(|p| p.name.to_lowercase().contains(&text) || p.path.to_lowercase().contains(&text)).collect();
    let json = std::env::args().any(|a| a == "--json");
    print::reply(&Reply::Programs(hits), json)?;
    std::process::exit(0)
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    (digits.len() % 2 == 0).then_some(())?;
    digits.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// Reads "mon-fri 22:00-06:00", "sat,sun 10:00-12:00" or "daily 22:00-06:00".
fn parse_limit(text: &str) -> Result<DataLimit> {
    let parse = || -> Option<DataLimit> {
        let lower = text.to_lowercase().replace(' ', "");
        let (amount, per) = lower.split_once('/')?;
        let units = [("kb", 1e3), ("mb", 1e6), ("gb", 1e9), ("tb", 1e12)];
        let (number, unit) = units.iter().find_map(|(u, f)| Some((amount.strip_suffix(u)?, f)))?;
        let bytes = number.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)? * unit;
        let per = match per {
            "day" => Per::Day,
            "week" => Per::Week,
            "month" => Per::Month,
            _ => return None,
        };
        Some(DataLimit { bytes: bytes as u64, per }).filter(|l| l.bytes > 0)
    };
    parse().context("A limit looks like \"5GB/day\", \"20GB/week\" or \"500MB/month\".")
}

fn parse_schedule(text: &str) -> Result<Schedule> {
    let help = "A schedule looks like \"mon-fri 22:00-06:00\", \"sat,sun 10:00-12:00\" or \"daily 22:00-06:00\".";
    let parse = || -> Option<Schedule> {
        let lower = text.to_lowercase();
        let (days, times) = lower.trim().split_once(' ')?;
        let day = |d: &str| DAYS.iter().position(|x| *x == d);
        let mut mask = 0u8;
        for part in days.split(',') {
            match part.split_once('-') {
                _ if part == "daily" => mask = 127,
                Some((a, b)) => {
                    let (mut i, end) = (day(a)?, day(b)?);
                    loop {
                        mask |= 1 << i;
                        if i == end {
                            break;
                        }
                        i = (i + 1) % 7;
                    }
                }
                None => mask |= 1 << day(part)?,
            }
        }
        let time = |t: &str| {
            let (h, m) = t.trim().split_once(':')?;
            let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
            (h < 24 && m < 60 || h == 24 && m == 0).then_some(h * 60 + m)
        };
        let (from, to) = times.split_once('-')?;
        Some(Schedule { days: mask, from: time(from)?, to: time(to)? }).filter(Schedule::is_valid)
    };
    parse().context(help)
}

fn run_service(command: &ServiceCommand, json: bool) -> Result<()> {
    let text = match command {
        ServiceCommand::Install { manual, scope } => {
            service::install(*manual, scope.as_deref())?;
            "The service is installed.".to_owned()
        }
        ServiceCommand::Uninstall { keep_data } => {
            service::uninstall(*keep_data)?;
            if *keep_data { "The service is removed. Rules and history were kept." } else { "The service, its filters and its data are removed." }.to_owned()
        }
        ServiceCommand::Start => {
            service::start()?;
            "The service is running.".to_owned()
        }
        ServiceCommand::Stop => {
            service::stop()?;
            "The service is stopped. Protection is off and all programs can connect.".to_owned()
        }
        ServiceCommand::Restart => {
            service::stop()?;
            service::start()?;
            "The service was restarted.".to_owned()
        }
        ServiceCommand::Status => {
            let s = service::state()?;
            let mut text = format!("{:?}", s.current_state);
            if let (Some(e), true) = (service::last_error(), s.process_id.is_none()) {
                text = format!("{text}. Last error: {e}");
            }
            text
        }
        ServiceCommand::BeforeUpdate => {
            service::before_update()?;
            "Ready for the update.".to_owned()
        }
        ServiceCommand::AfterUpdate => {
            service::after_update()?;
            "The update is done.".to_owned()
        }
    };
    print::reply(&Reply::Done(text), json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    #[test]
    fn schedules() {
        assert_eq!(parse_schedule("daily 22:00-06:00").unwrap(), Schedule { days: 127, from: 1320, to: 360 });
        assert_eq!(parse_schedule("Fri-Mon 8:00-9:30").unwrap(), Schedule { days: 0b111_0001, from: 480, to: 570 });
        assert_eq!(parse_schedule("tue,thu 0:00-1:00").unwrap().days, 0b1010);
        for bad in ["", "daily", "daily 25:00-01:00", "xyz 1:00-2:00", "daily 1:00-1:00", "daily 1-2"] {
            assert!(parse_schedule(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn limits_and_lists() {
        assert_eq!(parse_limit("5GB/day").unwrap(), DataLimit { bytes: 5_000_000_000, per: Per::Day });
        assert_eq!(parse_limit("1.5 mb / Month").unwrap(), DataLimit { bytes: 1_500_000, per: Per::Month });
        for bad in ["", "5GB", "5/day", "-1GB/day", "0GB/day", "nanGB/day", "5GB/year"] {
            assert!(parse_limit(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_schedule("sat,sun 0:00-24:00").unwrap().to, 1440);
        let add = ["sluice", "rules", "add", "block", "--address", "local, 1.2.3.4", "--port", "80,443", "--when", "daily 1:00-2:00", "--when", "sat 5:00-6:00", "--program", "x"];
        let Request::SaveRule { rule } = to_request(&Cli::parse_from(add).command).unwrap() else { panic!() };
        assert_eq!((rule.remote.unwrap().to_string().as_str(), rule.port.unwrap().to_string().as_str(), rule.more_times.len()), ("local, 1.2.3.4", "80, 443", 1));
    }

    #[test]
    fn hex() {
        assert_eq!(from_hex("7b7D"), Some(b"{}".to_vec()));
        assert_eq!(from_hex("7"), None);
        assert_eq!(from_hex("zz"), None);
    }
}
