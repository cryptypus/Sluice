//! Between `C:\…` paths, the file they really mean, and WFP app ids.

use crate::error::{Context, Error, Result, check};
use crate::handle::{Owned, from_wide, wide};
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FWP_BYTE_BLOB, FwpmFreeMemory0, FwpmGetAppIdFromFileName0,
};
use windows::Win32::Storage::FileSystem::*;
use windows::core::PCWSTR;

/// Resolves symlinks, junctions and short names to the real, full path.
pub fn canonical(path: &str) -> Result<String> {
    let name = wide(path);
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    // SAFETY: `name` ends with a zero and outlives the call. No access rights
    // are requested, so the open cannot change the file.
    let file = unsafe {
        CreateFileW(PCWSTR(name.as_ptr()), 0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None)
    }
    .context(format!("Could not open {path}"))?;
    let file = Owned(file);
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: the handle is open and the buffer length is passed along.
        let n = unsafe { GetFinalPathNameByHandleW(file.0, &mut buf, GETFINALPATHNAMEBYHANDLE_FLAGS(0)) } as usize;
        match n {
            0 => return Err(Error::last(format!("Could not resolve {path}"))),
            n if n > buf.len() => buf.resize(n + 1, 0),
            n => {
                let s = String::from_utf16_lossy(&buf[..n]);
                return Ok(match s.strip_prefix(r"\\?\UNC\") {
                    Some(rest) => format!(r"\\{rest}"),
                    None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned(),
                });
            }
        }
    }
}

/// The NT device behind a drive, such as `\Device\HarddiskVolume3` for `C:`.
fn device_of(drive: &str) -> Option<String> {
    let name = wide(drive);
    let mut buf = [0u16; 512];
    // SAFETY: `name` ends with a zero; the buffer length is passed along.
    let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) };
    (n > 0).then(|| from_wide(&buf))
}

fn drives() -> Vec<String> {
    let mut buf = [0u16; 512];
    // SAFETY: the buffer length is passed along.
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    buf[..n.min(buf.len())]
        .split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf16_lossy(s).trim_end_matches('\\').to_owned())
        .collect()
}

/// Turns `\device\harddiskvolume3\x.exe` into `C:\x.exe`.
pub fn from_nt(nt: &str) -> Option<String> {
    let lower = nt.to_lowercase();
    drives().into_iter().find_map(|drive| {
        let device = device_of(&drive)?.to_lowercase();
        let rest = lower.strip_prefix(&device)?;
        // Same length in both strings only if lower-casing did not resize it.
        let tail = nt.get(nt.len().checked_sub(rest.len())?..).unwrap_or(rest);
        rest.starts_with('\\').then(|| format!("{drive}{tail}"))
    })
}

/// The app id WFP gives a program: its NT path in lower case.
pub fn app_id(path: &str) -> Result<String> {
    let name = wide(path);
    let mut blob: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
    // SAFETY: `name` ends with a zero; `blob` receives memory we free below.
    let code = unsafe { FwpmGetAppIdFromFileName0(PCWSTR(name.as_ptr()), &mut blob) };
    if code == 0 && !blob.is_null() {
        // SAFETY: on success WFP returned a valid blob.
        let id = unsafe { blob_text(&*blob) };
        // SAFETY: the memory came from WFP and is not used afterwards.
        unsafe { FwpmFreeMemory0(&mut blob as *mut _ as *mut *mut _) };
        return Ok(id);
    }
    // The file may be gone for now. A rule for it must still hold when it
    // comes back, so build the same text ourselves.
    match app_id_without_file(path) {
        Some(id) => Ok(id),
        None => Err(check("Could not find the program", code).unwrap_err()),
    }
}

fn app_id_without_file(path: &str) -> Option<String> {
    let (drive, rest) = path.split_at_checked(2)?;
    (drive.ends_with(':') && rest.starts_with('\\')).then_some(())?;
    Some(format!("{}{rest}", device_of(drive)?).to_lowercase())
}

/// # Safety
/// `data` must be null or point to `size` readable bytes.
pub(crate) unsafe fn blob_text(blob: &FWP_BYTE_BLOB) -> String {
    if blob.data.is_null() {
        return String::new();
    }
    // SAFETY: promised by the caller. Read as bytes, so alignment is no issue.
    let bytes = unsafe { std::slice::from_raw_parts(blob.data, blob.size as usize) };
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    from_wide(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTEPAD: &str = r"C:\Windows\System32\notepad.exe";

    #[test]
    fn app_id_matches_with_and_without_the_file() {
        let id = app_id(NOTEPAD).unwrap();
        assert!(id.starts_with(r"\device\"), "{id}");
        assert_eq!(app_id_without_file(NOTEPAD).unwrap(), id);
        assert!(app_id(r"C:\no such folder\gone.exe").unwrap().ends_with(r"\no such folder\gone.exe"));
    }

    #[test]
    fn nt_path_round_trip() {
        let id = app_id(NOTEPAD).unwrap();
        assert!(from_nt(&id).unwrap().eq_ignore_ascii_case(NOTEPAD));
        assert_eq!(from_nt("System"), None);
    }

    #[test]
    fn short_names_and_case_resolve_to_the_real_path() {
        assert_eq!(canonical(r"c:\WINDOWS\system32\NOTEPAD.EXE").unwrap(), NOTEPAD);
        if let Ok(p) = canonical(r"C:\PROGRA~1") {
            assert_eq!(p, r"C:\Program Files");
        }
        assert!(canonical(r"C:\no such file").unwrap_err().is_not_found());
    }
}
