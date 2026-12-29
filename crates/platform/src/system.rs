//! Small facts about the PC, and folders that only administrators can write.

use crate::error::{Context, Error, Result, check};
use crate::handle::{from_wide, wide};
use crate::pipe::Descriptor;
use std::ffi::c_void;
use std::path::Path;
use windows::Win32::Foundation::{FILETIME, HLOCAL, LocalFree, SYSTEMTIME};
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::*;
use windows::core::{PCWSTR, PWSTR};
use sluice_core::{LocalTime, Per};

/// Only load libraries from the Windows folder, never from the program's own
/// or the current folder. Call this first in every program.
pub fn restrict_library_search() {
    // SAFETY: only sets a flag for this process.
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

pub fn local_time() -> LocalTime {
    // SAFETY: no preconditions.
    let t = unsafe { GetLocalTime() };
    to_local_time(&t)
}

/// Milliseconds since 1970 as the clock on the wall shows them.
fn local_clock(ms: i64) -> Option<SYSTEMTIME> {
    let ticks = u64::try_from((ms + TO_1601).checked_mul(10_000)?).ok()?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: every pointer is to a local variable that outlives the call.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

const TO_1601: i64 = 11_644_473_600_000;

fn to_local_time(t: &SYSTEMTIME) -> LocalTime {
    // Windows counts from Sunday, we count from Monday.
    LocalTime { weekday: ((t.wDayOfWeek + 6) % 7) as u8, minute: t.wHour * 60 + t.wMinute }
}

/// Weekday and minute at some other time.
pub fn local_time_at(ms: i64) -> LocalTime {
    local_clock(ms).map_or(LocalTime { weekday: 0, minute: 0 }, |t| to_local_time(&t))
}

/// When the day, week or month that holds this time began.
pub fn period_start(ms: i64, per: Per) -> i64 {
    const HOUR: i64 = 3_600_000;
    let days = match (per, local_clock(ms)) {
        (Per::Day, _) | (_, None) => 0,
        (Per::Week, Some(t)) => i64::from(to_local_time(&t).weekday),
        (Per::Month, Some(t)) => i64::from(t.wDay) - 1,
    };
    // From noon, a day that is an hour shorter or longer does no harm.
    local_midnight(local_midnight(ms) + (12 - 24 * days) * HOUR)
}

/// Local midnight at the start of the day that holds this time. Days around a
/// change of the clock are an hour shorter or longer, and Windows knows which.
pub fn local_midnight(ms: i64) -> i64 {
    let day = || -> Option<i64> {
        let local = local_clock(ms)?;
        let (mut utc, mut back) = (SYSTEMTIME::default(), FILETIME::default());
        // SAFETY: every pointer is to a local variable that outlives the call.
        unsafe {
            let midnight = SYSTEMTIME { wHour: 0, wMinute: 0, wSecond: 0, wMilliseconds: 0, ..local };
            TzSpecificLocalTimeToSystemTime(None, &midnight, &mut utc).ok()?;
            SystemTimeToFileTime(&utc, &mut back).ok()?;
        }
        Some(((i64::from(back.dwHighDateTime) << 32) | i64::from(back.dwLowDateTime)) / 10_000 - TO_1601)
    };
    day().unwrap_or(ms - ms.rem_euclid(86_400_000))
}

/// The name a program gives itself, such as "Notepad" for notepad.exe.
pub fn description(path: &str) -> Option<String> {
    let name = wide(path);
    // SAFETY: the name ends with a zero.
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(name.as_ptr()), None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: the buffer has the size Windows asked for.
    unsafe { GetFileVersionInfoW(PCWSTR(name.as_ptr()), None, size, data.as_mut_ptr().cast()) }.ok()?;
    let query = |what: &str| -> Option<&[u16]> {
        let what = wide(what);
        let (mut p, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        // SAFETY: `data` holds a version resource; the result points into it.
        let found = unsafe { VerQueryValueW(data.as_ptr().cast(), PCWSTR(what.as_ptr()), &mut p, &mut len) };
        let start = p as usize;
        let end = start.checked_add(len as usize * 2)?;
        let range = data.as_ptr() as usize..=data.as_ptr() as usize + data.len();
        if !found.as_bool() || p.is_null() || start % 2 != 0 || !range.contains(&start) {
            return None;
        }
        // The length counts characters for texts and bytes for the table of
        // languages, so never trust it past the end of the data.
        let len = if range.contains(&end) { len as usize } else { (range.end() - start) / 2 };
        // SAFETY: checked to lie inside `data` and to be aligned.
        Some(unsafe { std::slice::from_raw_parts(p as *const u16, len) })
    };
    let (lang, page) = match query(r"\VarFileInfo\Translation") {
        Some([lang, page, ..]) => (*lang, *page),
        _ => (0x0409, 0x04B0),
    };
    let text = query(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription"))?;
    let text = from_wide(text).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Names of the networks this PC is connected to.
pub fn networks() -> Result<Vec<String>> {
    // SAFETY: standard COM use. The matching CoUninitialize runs only if this
    // call counted, and all interfaces are released before it.
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| {
            let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
            let list = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED)?;
            let mut names = Vec::new();
            loop {
                let mut item = [None];
                let mut n = 0;
                if list.Next(&mut item, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                if let Some(network) = item[0].take() {
                    names.push(String::from_utf16_lossy(&network.GetName()?));
                }
            }
            Ok(names)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result.context("Could not read the network names")
    }
}

const ADMINS_ONLY: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
const USERS_MAY_READ: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;IU)";

/// Creates a folder that only the system and administrators can open. Any user
/// can create folders in ProgramData, so a folder that belongs to somebody
/// else is moved aside first. With `readable`, users who are signed in may read
/// it.
pub fn secure_folder(path: &Path, readable: bool) -> Result<()> {
    let text = path.to_str().ok_or_else(|| Error::new("The folder name is not valid", 123))?;
    let access = Descriptor::parse(if readable { USERS_MAY_READ } else { ADMINS_ONLY })?;
    if std::fs::symlink_metadata(path).is_ok() {
        let link = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir());
        if link || !owned_by_admins(text)? {
            let aside = path.with_extension(format!("untrusted-{}", std::process::id()));
            std::fs::rename(path, aside)
                .map_err(|e| Error::new("Could not move an untrusted folder aside", e.raw_os_error().unwrap_or(0) as u32))?;
        }
    }
    let name = wide(text);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: access.0.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: the name ends with a zero; the attributes outlive the call.
    match unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&attributes)) }.context("Could not create the data folder") {
        Err(e) if e.code != 183 => Err(e),
        Err(_) => {
            // It exists and is ours: make sure the rules are still right.
            let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
            // SAFETY: as above.
            if unsafe { SetFileSecurityW(PCWSTR(name.as_ptr()), what, access.0) }.as_bool() {
                Ok(())
            } else {
                Err(Error::last("Could not protect the data folder"))
            }
        }
        Ok(()) => Ok(()),
    }
}

/// True if the owner is the system or the Administrators group.
pub fn owned_by_admins(path: &str) -> Result<bool> {
    let name = wide(path);
    let (mut owner, mut sd) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the name ends with a zero; `sd` receives memory freed below and
    // `owner` points into it.
    unsafe {
        let code = GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            &mut sd,
        );
        check("Could not read the owner of the folder", code.0)?;
        let ok = IsWellKnownSid(owner, WinLocalSystemSid).as_bool() || IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool();
        LocalFree(Some(HLOCAL(sd.0)));
        Ok(ok)
    }
}

/// Folders that ordinary programs cannot write to.
pub fn is_protected(folder: &Path) -> bool {
    ["ProgramFiles", "ProgramW6432"].iter().filter_map(std::env::var_os).any(|p| folder.starts_with(p))
}

/// Removes settings from the environment that would let whoever starts us
/// replace or remote-control our web view. Call this before anything else.
pub fn ignore_web_view_settings() {
    let ours = |name: &str| name.to_ascii_uppercase().starts_with("WEBVIEW2_");
    for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_str().is_some_and(ours)) {
        // SAFETY: called at the start of `main`, while there is one thread.
        unsafe { std::env::remove_var(name) };
    }
}

/// Takes away every privilege the service does not need, and lets only
/// administrators start, stop or change it.
pub fn harden_service(name: &str) -> Result<()> {
    let name = wide(name);
    let access = Descriptor::parse(
        // SY and BA get full control. Users who are signed in may ask for the
        // state and start the service (RP), which only adds protection. They
        // cannot stop (WP) or change it.
        "D:P(A;;CCLCSWRPWPDTLOCRSDRCWDWO;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWRPLOCRRC;;;IU)",
    )?;
    let mut privileges: Vec<u16> = ["SeChangeNotifyPrivilege", "SeImpersonatePrivilege"].iter().flat_map(|p| wide(p)).chain(Some(0)).collect();
    // SAFETY: names and lists are zero-terminated and outlive the calls; both
    // handles are closed on every path.
    unsafe {
        let manager = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).context("Could not open the service manager")?;
        let service = OpenServiceW(manager, PCWSTR(name.as_ptr()), SERVICE_CHANGE_CONFIG | WRITE_DAC.0);
        let result = service.context("Could not open the service").and_then(|service| {
            let list = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(privileges.as_mut_ptr()) };
            let result = ChangeServiceConfig2W(service, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, Some(&list as *const _ as *const c_void))
                .context("Could not limit the service's privileges")
                .and_then(|()| {
                    SetServiceObjectSecurity(service, DACL_SECURITY_INFORMATION, access.0).context("Could not protect the service")
                });
            let _ = CloseServiceHandle(service);
            result
        });
        let _ = CloseServiceHandle(manager);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_descriptions() {
        assert_eq!(description(r"C:\Windows\explorer.exe").as_deref(), Some("Windows Explorer"));
        assert!(description(r"C:\Windows\System32\curl.exe").is_some());
        assert_eq!(description(r"C:\Windows\win.ini"), None);
    }

    #[test]
    fn time_and_networks_are_sane() {
        let t = local_time();
        assert!(t.weekday < 7 && t.minute < 1440);
        networks().unwrap();
    }

    #[test]
    fn midnight_is_today_and_stays_put() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        let midnight = local_midnight(now);
        assert!((0..25 * 3_600_000).contains(&(now - midnight)));
        assert_eq!(local_midnight(midnight), midnight);
        assert!(local_midnight(midnight - 1) < midnight);
        // In January and in July the PC may be in different offsets.
        for ms in [1_768_500_000_000, 1_784_100_000_000] {
            let m = local_midnight(ms);
            assert!(m <= ms && ms - m < 25 * 3_600_000 && local_midnight(m) == m);
        }
    }

    #[test]
    fn weeks_begin_on_monday_and_months_on_the_first() {
        for ms in [1_768_500_000_000, 1_774_800_000_000, 1_784_100_000_000, 1_793_000_000_000] {
            let (day, week, month) = (period_start(ms, Per::Day), period_start(ms, Per::Week), period_start(ms, Per::Month));
            assert!(day <= ms && week <= day && month <= day);
            for start in [day, week, month] {
                assert_eq!(local_time_at(start).minute, 0);
                assert_eq!(local_midnight(start), start);
            }
            assert_eq!(local_time_at(week).weekday, 0);
            assert_eq!(local_clock(month).unwrap().wDay, 1);
            assert!(day - week < 7 * 25 * 3_600_000 && day - month < 31 * 25 * 3_600_000);
        }
    }

    #[test]
    fn knows_who_owns_a_folder() {
        assert!(!owned_by_admins(std::env::temp_dir().to_str().unwrap()).unwrap() || crate::pipe::own_admin().unwrap() == crate::pipe::Admin::Elevated);
    }
}
