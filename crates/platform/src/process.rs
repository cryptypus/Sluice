use crate::error::{Context, Result};
use crate::handle::{Owned, from_wide};
use std::collections::HashMap;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// File name only.
    pub name: String,
}

pub fn list() -> Result<Vec<Process>> {
    // SAFETY: a snapshot of all processes has no preconditions.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.context("Could not list the running programs")?;
    let snapshot = Owned(snapshot);
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: the snapshot is open and `dwSize` is set, as documented.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) }.is_ok();
    while more {
        found.push(Process {
            pid: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: from_wide(&entry.szExeFile),
        });
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) }.is_ok();
    }
    Ok(found)
}

fn open(pid: u32) -> Option<Owned> {
    // SAFETY: opening by id has no preconditions; the handle is closed by Owned.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Owned)
}

/// Full path of a running program. None if it ended or is out of reach.
pub fn path_of(pid: u32) -> Option<String> {
    if pid == 4 {
        return Some("System".into());
    }
    let process = open(pid)?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer is valid for `len` characters.
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Start time in 100 ns units, to tell a process from a later one that got the
/// same id.
pub fn start_time(pid: u32) -> Option<u64> {
    let process = open(pid)?;
    let (mut start, mut end, mut kernel, mut user) = Default::default();
    // SAFETY: four valid out pointers.
    unsafe { GetProcessTimes(process.0, &mut start, &mut end, &mut kernel, &mut user) }.ok()?;
    let FILETIME { dwLowDateTime, dwHighDateTime } = start;
    // An ended process stays visible while somebody holds a handle to it.
    (end.dwLowDateTime == 0 && end.dwHighDateTime == 0)
        .then_some((dwHighDateTime as u64) << 32 | dwLowDateTime as u64)
}

/// Whether this process runs exactly this file and was started before `ticks`.
/// The time tells it from a later process that was given the same id.
pub fn runs(pid: u32, file: &str, ticks: u64) -> bool {
    // The time first: if the id changes hands after that, the path is that of
    // a process that began too late, and the second look finds out.
    let begun = || start_time(pid).filter(|t| *t <= ticks);
    let first = begun();
    first.is_some() && path_of(pid).is_some_and(|p| p.eq_ignore_ascii_case(file)) && begun() == first
}

/// Now, in the units of [`start_time`].
pub fn ticks() -> u64 {
    const TO_1601: u64 = 11_644_473_600;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (now.as_secs() + TO_1601) * 10_000_000 + u64::from(now.subsec_nanos() / 100)
}

/// The path of every running program, by process id.
pub fn paths() -> HashMap<u32, String> {
    list()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| Some((p.pid, path_of(p.pid)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_this_process() {
        let me = std::process::id();
        let exe = std::env::current_exe().unwrap();
        assert!(list().unwrap().iter().any(|p| p.pid == me));
        assert!(path_of(me).unwrap().eq_ignore_ascii_case(exe.to_str().unwrap()));
        assert!(start_time(me).unwrap() > 0);
        assert_eq!(path_of(u32::MAX - 3), None);
    }

    #[test]
    fn a_process_is_known_by_its_file_and_its_age() {
        let me = std::process::id();
        let exe = path_of(me).unwrap();
        assert!(runs(me, &exe, ticks()));
        assert!(!runs(me, r"C:\Windows\explorer.exe", ticks()));
        assert!(!runs(me, &exe, start_time(me).unwrap() - 1), "a later process with the same id");
        assert!(!runs(u32::MAX - 3, &exe, ticks()));
    }
}
