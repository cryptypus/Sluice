//! Live traffic per process, from the kernel's network event provider, and
//! the answers of Windows' DNS client, to give addresses a name.

use crate::error::{Error, Result, check};
use crate::handle::{from_wide, wide};
use sluice_core::{Direction, Protocol};
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::thread::JoinHandle;
use windows::Win32::System::Diagnostics::Etw::*;
use windows::core::{GUID, PCWSTR, PWSTR};

const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
const KERNEL_PROCESS: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);
const DNS_CLIENT: GUID = GUID::from_u128(0x1c95126e_7eea_49a9_a3fe_a378b03ddb4d);
const ERROR_ALREADY_EXISTS: u32 = 183;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A TCP connection was made (Out) or accepted (In).
    Opened,
    /// Payload was sent (Out) or received (In).
    Data(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Traffic(Traffic),
    /// A program was started. Short-lived programs are gone before their
    /// path could be looked up, so it is taken from here.
    Started(Started),
    /// A name was looked up.
    Resolved(Resolved),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub name: String,
    pub addresses: Vec<IpAddr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub pid: u32,
    pub parent: Option<u32>,
    /// NT path.
    pub image: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Traffic {
    pub pid: u32,
    pub kind: Kind,
    pub direction: Direction,
    pub protocol: Protocol,
    pub local: IpAddr,
    pub local_port: u16,
    pub remote: IpAddr,
    pub remote_port: u16,
}

type Callback = Box<dyn Fn(Event) + Send + Sync>;

/// Runs until dropped.
pub struct Monitor {
    name: Vec<u16>,
    consumer: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
    callback: *mut Callback,
}

// SAFETY: the callback is Send + Sync and only freed in Drop, after the
// thread that uses it has ended.
unsafe impl Send for Monitor {}

/// The structure is followed by room for the session's name.
#[repr(C)]
struct Properties {
    base: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

fn properties() -> Properties {
    let mut p = Properties { base: Default::default(), name: [0; 128] };
    p.base.Wnode.BufferSize = size_of::<Properties>() as u32;
    p.base.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.base.Wnode.ClientContext = 1;
    p.base.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    p.base.BufferSize = 64;
    p.base.MinimumBuffers = 4;
    p.base.MaximumBuffers = 16;
    p.base.FlushTimer = 1;
    p.base.LoggerNameOffset = std::mem::offset_of!(Properties, name) as u32;
    p
}

fn stop_session(name: &[u16]) {
    let mut p = properties();
    // SAFETY: the name ends with a zero, `p` has the size it claims.
    let _ = unsafe { ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), &mut p.base, EVENT_TRACE_CONTROL_STOP) };
}

impl Monitor {
    /// `name` identifies the trace session. A session of that name left over
    /// from a crash is replaced.
    pub fn start(name: &str, callback: impl Fn(Event) + Send + Sync + 'static) -> Result<Self> {
        let mut name = wide(name);
        assert!(name.len() <= 128);
        let mut session = CONTROLTRACE_HANDLE::default();
        let mut begin = || {
            let mut p = properties();
            // SAFETY: as in stop_session; `session` is a valid out pointer.
            unsafe { StartTraceW(&mut session, PCWSTR(name.as_ptr()), &mut p.base) }.0
        };
        let mut code = begin();
        if code == ERROR_ALREADY_EXISTS {
            stop_session(&name);
            code = begin();
        }
        check("Could not start watching traffic", code)?;

        // Keywords 0x10 and 0x20: IPv4 and IPv6 events.
        // SAFETY: the session was just started.
        let code = unsafe {
            EnableTraceEx2(session, &KERNEL_NETWORK, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0x30, 0, 0, None)
        };
        if let Err(e) = check("Could not watch traffic", code.0) {
            stop_session(&name);
            return Err(e);
        }

        // Keyword 0x10: process start and end.
        // SAFETY: as above.
        let code = unsafe {
            EnableTraceEx2(session, &KERNEL_PROCESS, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0x10, 0, 0, None)
        };
        if let Err(e) = check("Could not watch program starts", code.0) {
            stop_session(&name);
            return Err(e);
        }

        // Names are a convenience. Without them everything else still works.
        // SAFETY: as above.
        let _ = unsafe { EnableTraceEx2(session, &DNS_CLIENT, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, 0, 0, 0, None) };

        let callback: *mut Callback = Box::into_raw(Box::new(Box::new(callback)));
        let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(name.as_mut_ptr()), Context: callback as *mut c_void, ..Default::default() };
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(on_record);
        // SAFETY: `log` and the name live through the call.
        let consumer = unsafe { OpenTraceW(&mut log) };
        if consumer.Value == u64::MAX {
            let e = Error::last("Could not read the traffic events");
            stop_session(&name);
            // SAFETY: nobody else got the pointer.
            drop(unsafe { Box::from_raw(callback) });
            return Err(e);
        }
        let thread = std::thread::Builder::new()
            .name("traffic".into())
            .spawn(move || {
                // SAFETY: the handle is open until Drop, which ends this call.
                let _ = unsafe { ProcessTrace(&[consumer], None, None) };
            })
            .expect("could not start a thread");
        Ok(Monitor { name, consumer, thread: Some(thread), callback })
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        stop_session(&self.name);
        // SAFETY: opened in `start` and closed only here.
        let _ = unsafe { CloseTrace(self.consumer) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // SAFETY: the only thread that used it has ended.
        drop(unsafe { Box::from_raw(self.callback) });
    }
}

/// # Safety
/// Called by `ProcessTrace` with a valid record.
unsafe extern "system" fn on_record(record: *mut EVENT_RECORD) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: Windows passes a valid record for the duration of the call.
        let Some(r) = (unsafe { record.as_ref() }) else { return };
        if r.UserData.is_null() {
            return;
        }
        // SAFETY: the record says how long its data is.
        let data = unsafe { std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize) };
        let (id, version) = (r.EventHeader.EventDescriptor.Id, r.EventHeader.EventDescriptor.Version);
        let event = match r.EventHeader.ProviderId {
            KERNEL_NETWORK => parse(id, data).map(Event::Traffic),
            KERNEL_PROCESS if id == 1 => parse_start(version, data).map(Event::Started),
            DNS_CLIENT if id == 3008 => parse_answer(data).map(Event::Resolved),
            _ => None,
        };
        if let Some(event) = event {
            // SAFETY: the context is our boxed callback, freed only after the
            // thread that runs this function has ended.
            let callback = unsafe { &*(r.UserContext as *const Callback) };
            callback(event);
        }
    });
}

/// Layout of every event we use: process id, size, remote address, local
/// address, remote port, local port. Ports are in network byte order.
fn parse(id: u16, data: &[u8]) -> Option<Traffic> {
    use {Direction::*, Protocol::*};
    let (protocol, direction, opened, v6) = match id {
        10 | 26 => (Tcp, Out, false, id == 26),
        11 | 27 => (Tcp, In, false, id == 27),
        12 | 28 => (Tcp, Out, true, id == 28),
        15 | 31 => (Tcp, In, true, id == 31),
        42 | 58 => (Udp, Out, false, id == 58),
        43 | 59 => (Udp, In, false, id == 59),
        _ => return None,
    };
    let u32_at = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let port_at = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let width = if v6 { 16 } else { 4 };
    let ip_at = |at: usize| -> Option<IpAddr> {
        let bytes = data.get(at..at + width)?;
        Some(if v6 {
            IpAddr::from(Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?)).to_canonical()
        } else {
            Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?).into()
        })
    };
    let ports = 8 + 2 * width;
    Some(Traffic {
        pid: u32_at(0)?,
        kind: if opened { Kind::Opened } else { Kind::Data(u32_at(4)?) },
        direction,
        protocol,
        remote: ip_at(8)?,
        local: ip_at(8 + width)?,
        remote_port: port_at(ports)?,
        local_port: port_at(ports + 2)?,
    })
}

/// The path follows a field of varying length, so it is found by its start.
/// Older versions of the event have the parent elsewhere; it is left out then.
fn parse_start(version: u8, data: &[u8]) -> Option<Started> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let marker: Vec<u8> = "\\Device\\".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = data.windows(marker.len()).position(|w| w.eq_ignore_ascii_case(&marker))?;
    let units: Vec<u16> = data[at..].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    Some(Started { pid: u32_at(0)?, parent: if version == 4 { u32_at(20) } else { None }, image: from_wide(&units) })
}

/// Layout: name, type (4 bytes), options (8), status (4), results. Texts are
/// UTF-16 and end with a zero. The results look like
/// `type:  5 other.name;::ffff:1.2.3.4;2001:db8::1;`.
fn parse_answer(data: &[u8]) -> Option<Resolved> {
    let units = |data: &[u8]| -> Vec<u16> { data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect() };
    let name = units(data);
    let rest = data.get((name.len() + 1) * 2..)?;
    if u32::from_le_bytes(rest.get(12..16)?.try_into().ok()?) != 0 {
        return None;
    }
    let results = String::from_utf16_lossy(&units(rest.get(16..)?));
    let addresses: Vec<IpAddr> =
        results.split(';').filter_map(|r| r.trim().parse::<IpAddr>().ok()).map(|ip| ip.to_canonical()).take(64).collect();
    let name = String::from_utf16(&name).ok()?.trim_end_matches('.').to_lowercase();
    // Any program can ask for any name, so only take what looks like one.
    let good = (1..=253).contains(&name.len()) && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'));
    (good && !addresses.is_empty()).then_some(Resolved { name, addresses })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ipv4_connect_and_refuses_short_data() {
        let mut d = vec![];
        d.extend(7u32.to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend([1, 2, 3, 4, 10, 0, 0, 1]);
        d.extend(443u16.to_be_bytes());
        d.extend(50000u16.to_be_bytes());
        let e = parse(12, &d).unwrap();
        assert_eq!((e.pid, e.kind, e.direction), (7, Kind::Opened, Direction::Out));
        assert_eq!((e.remote.to_string().as_str(), e.remote_port, e.local_port), ("1.2.3.4", 443, 50000));
        for n in 0..d.len() {
            assert_eq!(parse(12, &d[..n]), None);
        }
        assert_eq!(parse(999, &d), None);
    }

    #[test]
    fn parses_answers_to_names() {
        let text = |s: &str| -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() };
        let event = |name: &str, status: u32, results: &str| {
            [text(name), 1u32.to_le_bytes().into(), 0u64.to_le_bytes().into(), status.to_le_bytes().into(), text(results)].concat()
        };
        let good = event("Example.com.", 0, "type:  5 other.example;::ffff:1.2.3.4;2001:db8::1;");
        let r = parse_answer(&good).unwrap();
        assert_eq!(r.name, "example.com");
        assert_eq!(r.addresses, ["1.2.3.4".parse::<IpAddr>().unwrap(), "2001:db8::1".parse().unwrap()]);
        assert_eq!(parse_answer(&event("example.com", 9003, "::ffff:1.2.3.4;")), None);
        assert_eq!(parse_answer(&event("example.com", 0, "")), None);
        assert_eq!(parse_answer(&event("<b>x</b>", 0, "1.2.3.4;")), None);
        assert_eq!(parse_answer(&event(&"a".repeat(300), 0, "1.2.3.4;")), None);
        for n in 0..good.len() {
            let _ = parse_answer(&good[..n]);
        }
    }

    #[test]
    fn parses_a_program_start() {
        let mut d = vec![0u8; 57];
        d[0..4].copy_from_slice(&9u32.to_le_bytes());
        d[20..24].copy_from_slice(&5u32.to_le_bytes());
        d.extend("\\Device\\X\\a.exe\0rest".encode_utf16().flat_map(u16::to_le_bytes));
        let s = parse_start(4, &d).unwrap();
        assert_eq!(s, Started { pid: 9, parent: Some(5), image: "\\Device\\X\\a.exe".into() });
        assert_eq!(parse_start(0, &d).unwrap().parent, None);
        assert_eq!(parse_start(4, &d[..60]), None);
    }
}
