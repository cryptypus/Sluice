//! A local named pipe with access control, time limits and known peers.

use crate::error::{Context, Error, Result};
use crate::handle::{Owned, wide};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::core::{BOOL, PCWSTR, PWSTR};

/// Read, write and wait. Leaves out the right to create another server
/// instance of the pipe, which plain "write" access would include.
const CLIENT_ACCESS: u32 = 0x0012_019B;

/// System and administrators: everything. Users signed in to this PC: talk to
/// the pipe. Anyone from the network: nothing.
fn access_rules() -> String {
    format!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;0x{CLIENT_ACCESS:x};;;IU)")
}

/// A security descriptor made from text.
pub(crate) struct Descriptor(pub PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub fn parse(sddl: &str) -> Result<Self> {
        let text = wide(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the text ends with a zero; `sd` receives memory we free.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(text.as_ptr()), 1, &mut sd, None) }
            .context("Could not build the access rules")?;
        Ok(Descriptor(sd))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion above, freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// A flag that other threads can wait for.
#[derive(Clone)]
pub struct Signal(Arc<Owned>);

impl Signal {
    pub fn new() -> Result<Self> {
        // SAFETY: no pointers are passed.
        let event = unsafe { CreateEventW(None, true, false, None) }.context("Could not create an event")?;
        Ok(Signal(Arc::new(Owned(event))))
    }

    pub fn set(&self) {
        // SAFETY: the event is open.
        let _ = unsafe { SetEvent(self.0.0) };
    }

    /// Returns true if the signal was set within the time.
    pub fn wait(&self, time: Duration) -> bool {
        // SAFETY: the event is open.
        unsafe { WaitForSingleObject(self.0.0, time.as_millis().min(u32::MAX as u128 - 1) as u32) == WAIT_OBJECT_0 }
    }
}

pub struct Listener {
    name: Vec<u16>,
    access: Descriptor,
    next: Owned,
}

// SAFETY: the descriptor is only read after creation.
unsafe impl Send for Listener {}

impl Listener {
    /// Fails if another program already serves this pipe name.
    pub fn new(name: &str) -> Result<Self> {
        let name = wide(name);
        let access = Descriptor::parse(&access_rules())?;
        let next = instance(&name, &access, true)?;
        Ok(Listener { name, access, next })
    }

    /// Waits for a client. None if `stop` was set.
    pub fn accept(&mut self, stop: &Signal) -> Result<Option<Pipe>> {
        loop {
            match self.accept_one(stop) {
                // The client left before we got to it. Its end of the pipe is
                // dead, so go on with a new one.
                Err(e) if e.code == ERROR_NO_DATA.0 => self.next = instance(&self.name, &self.access, false)?,
                result => return result,
            }
        }
    }

    fn accept_one(&mut self, stop: &Signal) -> Result<Option<Pipe>> {
        let ready = new_event()?;
        let mut io = OVERLAPPED { hEvent: ready.0, ..Default::default() };
        // SAFETY: `io` stays in place until the operation has finished or was
        // cancelled and waited for, below.
        let started = unsafe { ConnectNamedPipe(self.next.0, Some(&mut io)) };
        if let Err(e) = started {
            let e = Error::from_win("Could not wait for a client", e);
            match WIN32_ERROR(e.code) {
                ERROR_PIPE_CONNECTED => {}
                ERROR_IO_PENDING => {
                    // SAFETY: both handles are open.
                    let woke = unsafe { WaitForMultipleObjects(&[stop.0.0, ready.0], false, INFINITE) };
                    let mut n = 0;
                    if woke == WAIT_OBJECT_0 {
                        // SAFETY: `io` belongs to this handle; after the wait
                        // Windows no longer uses it.
                        unsafe {
                            let _ = CancelIoEx(self.next.0, Some(&io));
                            let _ = GetOverlappedResult(self.next.0, &io, &mut n, true);
                        }
                        return Ok(None);
                    }
                    // SAFETY: as above. A client that already left is noticed
                    // at the first read.
                    let _ = unsafe { GetOverlappedResult(self.next.0, &io, &mut n, true) };
                }
                _ => return Err(e),
            }
        }
        // Create the next instance first, so the name never becomes free.
        let next = instance(&self.name, &self.access, false)?;
        Ok(Some(Pipe { handle: std::mem::replace(&mut self.next, next) }))
    }
}

fn instance(name: &[u16], access: &Descriptor, first: bool) -> Result<Owned> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: access.0.0,
        bInheritHandle: BOOL(0),
    };
    let mut mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: the name ends with a zero; the attributes outlive the call.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            Some(&attributes),
        )
    };
    if handle.is_invalid() { Err(Error::last("Could not create the pipe")) } else { Ok(Owned(handle)) }
}

fn new_event() -> Result<Owned> {
    // SAFETY: no pointers are passed.
    unsafe { CreateEventW(None, true, false, None) }.map(Owned).context("Could not create an event")
}

/// One connection, on either side.
pub struct Pipe {
    handle: Owned,
}

impl Pipe {
    /// Connects as a client. The server can see who we are but cannot act as
    /// us.
    pub fn connect(name: &str, wait: Duration) -> Result<Self> {
        let name = wide(name);
        let end = Instant::now() + wait;
        loop {
            // SAFETY: the name ends with a zero.
            let opened = unsafe {
                CreateFileW(
                    PCWSTR(name.as_ptr()),
                    CLIENT_ACCESS,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    None,
                )
            };
            match opened.context("Could not reach the service") {
                Ok(handle) => return Ok(Pipe { handle: Owned(handle) }),
                Err(e) if e.code == ERROR_PIPE_BUSY.0 && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Process id of the program that serves the pipe.
    pub fn server_pid(&self) -> Result<u32> {
        let mut pid = 0;
        // SAFETY: open pipe, valid out pointer.
        unsafe { GetNamedPipeServerProcessId(self.handle.0, &mut pid) }.context("Could not identify the service")?;
        Ok(pid)
    }

    /// Reads at least one byte. `Ok(0)` means that the other side left.
    pub fn read(&self, buf: &mut [u8], limit: Option<Duration>) -> Result<usize> {
        // SAFETY: `run` keeps the buffer and `io` in place until the end.
        self.run("Could not read from the pipe", limit, |io| unsafe { ReadFile(self.handle.0, Some(buf), None, Some(io)) })
    }

    /// Fills the whole buffer within the time.
    pub fn read_exact(&self, buf: &mut [u8], limit: Duration) -> Result<()> {
        let end = Instant::now() + limit;
        let mut done = 0;
        while done < buf.len() {
            let left = end.saturating_duration_since(Instant::now());
            match self.read(&mut buf[done..], Some(left))? {
                0 => return Err(Error::new("The connection ended early", ERROR_BROKEN_PIPE.0)),
                n => done += n,
            }
        }
        Ok(())
    }

    pub fn write_all(&self, mut data: &[u8], limit: Duration) -> Result<()> {
        let end = Instant::now() + limit;
        while !data.is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            // SAFETY: as in `read`.
            let n = self.run("Could not write to the pipe", Some(left), |io| unsafe {
                WriteFile(self.handle.0, Some(data), None, Some(io))
            })?;
            if n == 0 {
                return Err(Error::new("The connection ended", ERROR_BROKEN_PIPE.0));
            }
            data = &data[n..];
        }
        Ok(())
    }

    fn run(
        &self,
        what: &str,
        limit: Option<Duration>,
        start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> Result<usize> {
        let ready = new_event()?;
        let mut io = OVERLAPPED { hEvent: ready.0, ..Default::default() };
        if let Err(e) = start(&mut io) {
            let e = Error::from_win(what, e);
            match WIN32_ERROR(e.code) {
                ERROR_IO_PENDING => {}
                ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA => return Ok(0),
                _ => return Err(e),
            }
        }
        let ms = limit.map_or(INFINITE, |d| d.as_millis().min(INFINITE as u128 - 1) as u32);
        let mut n = 0;
        // SAFETY: `io` belongs to this handle and stays in place: the function
        // returns only after the operation ended or was cancelled and waited
        // for.
        unsafe {
            if WaitForSingleObject(ready.0, ms) == WAIT_TIMEOUT {
                let _ = CancelIoEx(self.handle.0, Some(&io));
                return match GetOverlappedResult(self.handle.0, &io, &mut n, true) {
                    // It finished just before the cancel.
                    Ok(()) => Ok(n as usize),
                    Err(_) => Err(Error::new(what, WAIT_TIMEOUT.0)),
                };
            }
            match GetOverlappedResult(self.handle.0, &io, &mut n, true).context(what) {
                Ok(()) => Ok(n as usize),
                Err(e) if e.code == ERROR_BROKEN_PIPE.0 => Ok(0),
                Err(e) => Err(e),
            }
        }
    }

    /// Who is on the other side. Server side only.
    pub fn client(&self) -> Result<Client> {
        let mut pid = 0;
        // SAFETY: open pipe, valid out pointer.
        unsafe { GetNamedPipeClientProcessId(self.handle.0, &mut pid) }.context("Could not identify the client")?;
        // SAFETY: open pipe. Reverted below on every path.
        unsafe { ImpersonateNamedPipeClient(self.handle.0) }.context("Could not identify the client")?;
        let mut token = HANDLE::default();
        // SAFETY: valid out pointer. `true`: open it with our own rights.
        let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
        // SAFETY: ends the impersonation started above.
        if unsafe { RevertToSelf() }.is_err() {
            // Going on with somebody else's identity would be worse.
            std::process::abort();
        }
        opened.context("Could not identify the client")?;
        let token = Owned(token);
        Ok(Client { pid, sid: user_sid(&token)?, admin: admin(&token)? })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admin {
    No,
    /// In the Administrators group, but running without those rights.
    Member,
    /// Running with administrator rights.
    Elevated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub pid: u32,
    pub sid: String,
    pub admin: Admin,
}

fn token_info(token: &Owned, class: TOKEN_INFORMATION_CLASS) -> Result<Vec<u64>> {
    let mut size = 0;
    // SAFETY: asks for the size only.
    let _ = unsafe { GetTokenInformation(token.0, class, None, 0, &mut size) };
    let mut buf = vec![0u64; (size as usize).div_ceil(8).max(1)];
    // SAFETY: the buffer is at least `size` bytes and aligned for pointers.
    unsafe { GetTokenInformation(token.0, class, Some(buf.as_mut_ptr().cast()), size, &mut size) }
        .context("Could not read the user's rights")?;
    Ok(buf)
}

fn user_sid(token: &Owned) -> Result<String> {
    let buf = token_info(token, TokenUser)?;
    let mut text = PWSTR::null();
    // SAFETY: Windows filled the buffer with a TOKEN_USER; the text is freed.
    unsafe {
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        ConvertSidToStringSidW(user.User.Sid, &mut text).context("Could not read the user")?;
        let sid = text.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}

fn admin(token: &Owned) -> Result<Admin> {
    let buf = token_info(token, TokenGroups)?;
    // SAFETY: Windows filled the buffer with a TOKEN_GROUPS and that many
    // entries.
    let groups = unsafe {
        let groups = &*(buf.as_ptr() as *const TOKEN_GROUPS);
        std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize)
    };
    // SAFETY: every entry holds a valid SID inside the buffer.
    let entry = groups.iter().find(|g| unsafe { IsWellKnownSid(g.Sid, WinBuiltinAdministratorsSid) }.as_bool());
    const ENABLED: u32 = 4;
    const DENY_ONLY: u32 = 16;
    Ok(match entry {
        None => Admin::No,
        Some(g) if g.Attributes & ENABLED != 0 && g.Attributes & DENY_ONLY == 0 => Admin::Elevated,
        Some(_) => Admin::Member,
    })
}

/// The rights of this process.
pub fn own_admin() -> Result<Admin> {
    let mut token = HANDLE::default();
    // SAFETY: valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.context("Could not read our own rights")?;
    admin(&Owned(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(what: &str) -> String {
        format!(r"\\.\pipe\sluice-test-{what}-{}", std::process::id())
    }

    #[test]
    fn talks_and_knows_both_sides() {
        let name = name("talk");
        let stop = Signal::new().unwrap();
        let mut listener = Listener::new(&name).unwrap();
        assert!(Listener::new(&name).is_err(), "a second server must not get the name");
        let client = std::thread::spawn(move || {
            let p = Pipe::connect(&name, Duration::from_secs(2)).unwrap();
            assert_eq!(p.server_pid().unwrap(), std::process::id());
            p.write_all(b"hello", Duration::from_secs(1)).unwrap();
            let mut buf = [0; 2];
            p.read_exact(&mut buf, Duration::from_secs(1)).unwrap();
            buf
        });
        let p = listener.accept(&stop).unwrap().unwrap();
        let mut buf = [0; 5];
        p.read_exact(&mut buf, Duration::from_secs(1)).unwrap();
        assert_eq!(&buf, b"hello");
        let who = p.client().unwrap();
        assert_eq!(who.pid, std::process::id());
        assert!(who.sid.starts_with("S-1-5-"));
        assert_eq!(who.admin, own_admin().unwrap());
        p.write_all(b"ok", Duration::from_secs(1)).unwrap();
        assert_eq!(&client.join().unwrap(), b"ok");
        assert_eq!(p.read(&mut buf, Some(Duration::from_secs(1))).unwrap(), 0);
    }

    #[test]
    fn a_slow_client_runs_into_the_time_limit() {
        let name = name("slow");
        let stop = Signal::new().unwrap();
        let mut listener = Listener::new(&name).unwrap();
        let client = Pipe::connect(&name, Duration::from_secs(1)).unwrap();
        let p = listener.accept(&stop).unwrap().unwrap();
        client.write_all(b"ab", Duration::from_secs(1)).unwrap();
        let e = p.read_exact(&mut [0; 5], Duration::from_millis(50)).unwrap_err();
        assert!(e.is_timeout(), "{e}");
    }

    #[test]
    fn a_client_that_leaves_at_once_does_not_block_the_next() {
        let name = name("leave");
        let stop = Signal::new().unwrap();
        let mut listener = Listener::new(&name).unwrap();
        drop(Pipe::connect(&name, Duration::from_secs(1)).unwrap());
        let next = std::thread::spawn(move || {
            let p = Pipe::connect(&name, Duration::from_secs(3)).unwrap();
            p.write_all(b"x", Duration::from_secs(1)).unwrap();
        });
        let p = listener.accept(&stop).unwrap().unwrap();
        p.read_exact(&mut [0], Duration::from_secs(1)).unwrap();
        next.join().unwrap();
    }

    #[test]
    fn accept_can_be_stopped() {
        let stop = Signal::new().unwrap();
        let mut listener = Listener::new(&name("stop")).unwrap();
        let s = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            s.set();
        });
        assert!(listener.accept(&stop).unwrap().is_none());
    }
}
