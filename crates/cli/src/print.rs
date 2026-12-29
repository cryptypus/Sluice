//! Answers as text or JSON.

use anyhow::Result;
use sluice_core::check::Finding;
use sluice_core::plan::Why;
use sluice_core::*;
use sluice_ipc::*;

pub fn reply(reply: &Reply, json: bool) -> Result<()> {
    if json {
        // Without the wrapper: `{"kind": …, "data": …}` gives only the data.
        let value = serde_json::to_value(reply)?;
        println!("{}", serde_json::to_string_pretty(&value["data"])?);
    } else {
        print!("{}", text(reply));
    }
    Ok(())
}

fn table(head: &[&str], rows: Vec<Vec<String>>) -> String {
    if rows.is_empty() {
        return "Nothing to show.\n".into();
    }
    let width: Vec<usize> = (0..head.len())
        .map(|i| rows.iter().map(|r| r[i].chars().count()).chain([head[i].chars().count()]).max().unwrap_or(0).min(60))
        .collect();
    let line = |cells: Vec<&str>| {
        let padded: Vec<String> = cells.iter().zip(&width).map(|(c, w)| format!("{c:<w$}")).collect();
        format!("{}\n", padded.join("  ").trim_end())
    };
    let mut out = line(head.to_vec());
    out.extend(rows.iter().map(|r| line(r.iter().map(String::as_str).collect())));
    out
}

pub fn mode(m: Mode) -> &'static str {
    match m {
        Mode::Off => "Off",
        Mode::BlockChosen => "Block chosen programs",
        Mode::Ask => "Ask for new programs",
        Mode::BlockAll => "Block everything except allowed",
    }
}

fn action(a: Option<Action>) -> &'static str {
    match a {
        None => "-",
        Some(Action::Allow) => "allow",
        Some(Action::Block) => "block",
        Some(Action::Ask) => "ask",
    }
}

fn direction(d: Direction) -> &'static str {
    match d {
        Direction::Out => "out",
        Direction::In => "in",
    }
}

fn signature(s: &Signature) -> String {
    match s {
        Signature::Valid(name) => name.clone(),
        Signature::Unsigned => "unsigned".into(),
        Signature::Invalid => "signature not valid".into(),
        Signature::Unknown => "not checked".into(),
    }
}

fn protocol(p: u8) -> String {
    match Protocol::from_number(p) {
        Some(Protocol::Tcp) => "tcp".into(),
        Some(Protocol::Udp) => "udp".into(),
        None => p.to_string(),
    }
}

/// `address:port`, with brackets around IPv6.
fn endpoint(address: &str, port: u16) -> String {
    if address.contains(':') { format!("[{address}]:{port}") } else { format!("{address}:{port}") }
}

fn why(w: Option<Why>) -> String {
    match w {
        None => "no filter applies".into(),
        Some(Why::Loopback) => "inside this PC".into(),
        Some(Why::Windows) => "Windows needs it".into(),
        Some(Why::Rule(id)) => format!("rule {id}"),
        Some(Why::Blocklist(id)) => format!("blocklist {id}"),
        Some(Why::Mode) => "the mode".into(),
    }
}

/// UTC time, `2026-01-31 08:15`.
fn time(ms: Millis) -> String {
    let (days, minutes) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000) / 60_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02}", minutes / 60, minutes % 60)
}

fn schedule(s: &Schedule) -> String {
    let days: Vec<&str> = (0..7).filter(|d| s.days & (1 << d) != 0).map(|d| crate::DAYS[d as usize]).collect();
    let days = if s.days == 127 { "daily".into() } else { days.join(",") };
    format!("{days} {:02}:{:02}-{:02}:{:02}", s.from / 60, s.from % 60, s.to / 60, s.to % 60)
}

fn rules(rules: &[Rule]) -> String {
    let rows = rules.iter().map(|r| {
        let mut when = match r.lifetime {
            Lifetime::Always => String::new(),
            Lifetime::Until(t) => format!("until {} UTC", time(t)),
            Lifetime::Process => "until it ends".into(),
        };
        if r.has_times() {
            when = r.schedule.iter().chain(&r.more_times).map(schedule).collect::<Vec<_>>().join("; ");
        }
        if let Some(l) = &r.limit {
            let per = match l.per {
                Per::Day => "day",
                Per::Week => "week",
                Per::Month => "month",
            };
            when = format!("{when} after {} MB per {per}", l.bytes / 1_000_000).trim().to_owned();
        }
        if !r.enabled {
            when = "switched off".into();
        }
        vec![
            r.id.to_string(),
            action(Some(r.action)).into(),
            r.direction.map_or("both", direction).into(),
            r.remote.as_ref().map_or("any".into(), |x| x.to_string()),
            r.port.as_ref().map_or("any".into(), |x| x.to_string()),
            r.protocol.map_or("any".into(), |p| protocol(p.number())),
            r.profile.map_or(String::new(), |p| p.to_string()),
            when,
            r.program.clone().unwrap_or("every program".into()),
            r.name.clone(),
        ]
    });
    table(&["ID", "Action", "Dir", "Address", "Port", "Protocol", "Profile", "When", "Program", "Name"], rows.collect())
}

fn text(reply: &Reply) -> String {
    match reply {
        Reply::Done(text) => format!("{text}\n"),
        Reply::Status(s) => status(s),
        Reply::Changed(r) => format!("{r:?}\n"),
        Reply::Programs(all) => table(
            &["ID", "Out", "In", "Name", "Signer", "Path"],
            all.iter()
                .map(|p| {
                    vec![
                        p.id.to_string(),
                        action(p.outgoing).into(),
                        action(p.incoming).into(),
                        p.name.clone(),
                        signature(&p.signature),
                        p.path.clone(),
                    ]
                })
                .collect(),
        ),
        Reply::Program(p) => {
            let row = &p.row;
            format!(
                "{}\n{}\nSigner       {}\nSHA-256      {}\nOutgoing     {}\nIncoming     {}\nFirst seen   {} UTC\nLast seen    {} UTC\n{}{}\n{}",
                row.name,
                row.path,
                signature(&row.signature),
                p.sha256,
                action(row.outgoing),
                action(row.incoming),
                time(p.first_seen),
                time(row.last_seen),
                if row.essential { "Windows needs this program, so it is never blocked.\n" } else { "" },
                if p.missing { "The file is missing.\n" } else { "" },
                rules(&p.rules),
            )
        }
        Reply::Waiting(all) => table(
            &["ID", "Name", "Signer", "Started by", "Wants to reach", "Attempts"],
            all.iter()
                .map(|w| {
                    vec![
                        w.program.to_string(),
                        w.name.clone(),
                        signature(&w.signature),
                        w.parent.clone().unwrap_or("-".into()),
                        w.attempts.first().map_or("-".into(), |a| endpoint(&a.remote, a.port)),
                        w.total.to_string(),
                    ]
                })
                .collect(),
        ),
        Reply::Rules(all) => rules(all),
        Reply::Findings(all) if all.is_empty() => "No problems found.\n".into(),
        Reply::Findings(all) => all
            .iter()
            .map(|f| match f {
                Finding::Missing { rule } => format!("Rule {rule}: the program's file is missing.\n"),
                Finding::Duplicate { rule, of } => format!("Rule {rule} does the same as rule {of}.\n"),
                Finding::Conflict { rule, wins } => format!("Rule {rule} contradicts rule {wins}. Rule {wins} decides.\n"),
            })
            .collect(),
        Reply::Decision(d) => {
            let what = if d.allowed { "Allowed" } else { "Blocked" };
            format!("{what}{}. Decided by: {}.\n", if d.ask { ", and Sluice asks you" } else { "" }, why(d.why))
        }
        Reply::Connections(all) => table(
            &["PID", "Protocol", "Local", "Remote", "Program"],
            all.iter()
                .map(|c| {
                    let remote = match (&c.remote, c.remote_port) {
                        (Some(r), Some(p)) => endpoint(r, p),
                        _ => "-".into(),
                    };
                    vec![c.pid.to_string(), protocol(c.protocol.number()), endpoint(&c.local, c.local_port), remote, c.name.clone()]
                })
                .collect(),
        ),
        Reply::History(all) => table(
            &["Time (UTC)", "Result", "Dir", "Protocol", "Remote", "Name", "Count", "Decided by", "Program"],
            all.iter()
                .map(|h| {
                    vec![
                        time(h.at),
                        if h.allowed { "allowed" } else { "blocked" }.into(),
                        direction(h.direction).into(),
                        protocol(h.protocol),
                        endpoint(&h.remote, h.port),
                        h.host.clone().unwrap_or_else(|| "-".into()),
                        h.count.to_string(),
                        why(h.why),
                        h.name.clone(),
                    ]
                })
                .collect(),
        ),
        Reply::Usage(all) => table(
            &["Day", "Sent (bytes)", "Received (bytes)", "Program"],
            all.iter()
                // The day starts at local midnight; its middle names it in UTC.
                .map(|u| vec![time(u.day + 43_200_000)[..10].into(), u.sent.to_string(), u.received.to_string(), u.name.clone()])
                .collect(),
        ),
        Reply::Speed(s) => table(
            &["Sent (bytes/s)", "Received (bytes/s)", "Program"],
            s.programs.iter().map(|p| vec![p.sent.to_string(), p.received.to_string(), p.name.clone()]).collect(),
        ),
        Reply::Summary(s) => {
            table(
                &["Connected", "Blocked", "Sent (bytes)", "Received (bytes)", "Program"],
                s.programs
                    .iter()
                    .map(|p| vec![p.allowed.to_string(), p.blocked.to_string(), p.sent.to_string(), p.received.to_string(), p.name.clone()])
                    .collect(),
            ) + "\n"
                + &table(
                    &["Connected", "Blocked", "Name", "Address"],
                    s.addresses
                        .iter()
                        .map(|a| vec![a.allowed.to_string(), a.blocked.to_string(), a.host.clone().unwrap_or_else(|| "-".into()), a.remote.clone()])
                        .collect(),
                )
        }
        Reply::Preview(p) => format!("In {} days: {} of {} connections, {} programs\n", p.days, p.matched, p.of, p.programs),
        Reply::Alerts(all) => table(
            &["Time (UTC)", "Program", "Signer before", "Signer now", "Asks again"],
            all.iter()
                .map(|a| {
                    let asks = if a.asked_again { "yes" } else { "no" };
                    vec![time(a.at), a.name.clone(), signature(&a.before), signature(&a.after), asks.into()]
                })
                .collect(),
        ),
        Reply::Profiles(all) => table(
            &["ID", "Name", "Mode", "Networks"],
            all.iter()
                .map(|p| vec![p.id.to_string(), p.name.clone(), p.mode.map_or("unchanged", mode).into(), p.networks.join(", ")])
                .collect(),
        ),
        Reply::Snapshots(all) => {
            table(&["ID", "Time (UTC)", "Name"], all.iter().map(|s| vec![s.id.to_string(), time(s.at), s.name.clone()]).collect())
        }
        Reply::Blocklists(all) => table(
            &["ID", "In use", "Entries", "Name"],
            all.iter()
                .map(|b| vec![b.id.to_string(), if b.enabled { "yes" } else { "no" }.into(), b.entries.to_string(), b.name.clone()])
                .collect(),
        ),
        Reply::Config(c) => format!("{} rules, {} profiles\n", c.rules.len(), c.profiles.len()),
        Reply::Settings(s) => format!(
            "Administrator approval for mode changes: {}\nThe Sluice app needs it each time: {}\nHistory is kept for {} days\nNames of addresses are {}\n",
            if s.admin_approval { "on" } else { "off" },
            if s.admin_approval && !s.trust_app { "yes" } else { "no" },
            s.history_days,
            if s.names { "remembered" } else { "not remembered" }
        ),
        Reply::Log(lines) => lines.iter().map(|l| format!("{l}\n")).collect(),
    }
}

fn status(s: &Status) -> String {
    let mut out = format!("Mode         {}\n", mode(s.mode));
    out += &format!("Protection   {}\n", if s.protecting { "on" } else { "off" });
    if let Some(t) = s.paused_until {
        out += &format!("Paused until {} UTC\n", time(t));
    }
    out += &format!("Blocked      {} programs\n", s.blocked_programs);
    if s.waiting > 0 {
        out += &format!("Waiting      {} programs need an answer\n", s.waiting);
    }
    if let Some(folder) = &s.limited_to {
        out += &format!("Test mode    only programs in {folder}\n");
    }
    for p in &s.problems {
        out += &match p {
            Problem::Filters(e) => format!("Problem      The filters are not in place: {e}\n"),
            Problem::Database(f) => format!("Problem      The database was damaged. The old file is {f}\n"),
            Problem::Traffic(e) => format!("Problem      The list of programs is not complete: {e}\n"),
        };
    }
    out + &format!("Version      {}\n", s.version)
}

/// Quotes a field if it needs it. A leading `=`, `+`, `-` or `@` gets an
/// apostrophe, because spreadsheets would run it as a formula.
fn csv_field(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_owned() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

pub fn history_csv(rows: &[HistoryRow]) -> String {
    let mut out = String::from("time_utc,result,direction,protocol,remote,port,count,program\r\n");
    for h in rows {
        let result = if h.allowed { "allowed" } else { "blocked" };
        let cells = [&time(h.at), result, direction(h.direction), &protocol(h.protocol), &h.remote, &h.port.to_string(), &h.count.to_string(), &h.name]
            .map(csv_field);
        out += &cells.join(",");
        out += "\r\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_is_quoted_and_cannot_hold_formulas() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("=1+1"), "'=1+1");
    }

    #[test]
    fn times_and_tables() {
        assert_eq!(time(1_767_225_600_000), "2026-01-01 00:00");
        assert_eq!(table(&["A", "B"], vec![vec!["xx".into(), "y".into()]]), "A   B\nxx  y\n");
        assert_eq!(endpoint("::1", 80), "[::1]:80");
    }
}
