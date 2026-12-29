//! Who signed a file.

use crate::handle::{Owned, wide};
use sluice_core::Signature;
use std::ffi::c_void;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::Cryptography::Catalog::*;
use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Storage::FileSystem::*;
use windows::core::{GUID, PCWSTR, w};

const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;
const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003_u32 as i32;
const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001_u32 as i32;

/// Checks the signature in the file, then the Windows catalogs, where most
/// parts of Windows are signed. Never goes online.
pub fn check(path: &str) -> Signature {
    let name = wide(path);
    // SAFETY: `name` ends with a zero and outlives the call.
    let file = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    let Ok(file) = file.map(Owned) else { return Signature::Unknown };

    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(name.as_ptr()),
        hFile: file.0,
        ..Default::default()
    };
    match verify(WTD_CHOICE_FILE, WINTRUST_DATA_0 { pFile: &mut info }) {
        Signature::Unsigned => by_catalog(&file, &name).unwrap_or(Signature::Unsigned),
        other => other,
    }
}

fn verify(choice: WINTRUST_DATA_UNION_CHOICE, what: WINTRUST_DATA_0) -> Signature {
    let mut action: GUID = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: choice,
        Anonymous: what,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let pointer = &mut data as *mut _ as *mut c_void;
    // SAFETY: `data` is complete and what it points to outlives this function.
    let code = unsafe { WinVerifyTrust(HWND::default(), &mut action, pointer) };
    let result = match code {
        0 => signer(data.hWVTStateData).map_or(Signature::Invalid, Signature::Valid),
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => Signature::Unsigned,
        _ => Signature::Invalid,
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: frees the state of the call above, as documented.
    unsafe { WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as *mut c_void) };
    result
}

/// The name on the first signer's certificate.
fn signer(state: HANDLE) -> Option<String> {
    // SAFETY: `state` comes from a successful verification that is still open.
    // Each pointer is checked before use and belongs to that state.
    unsafe {
        let data = WTHelperProvDataFromStateData(state);
        let signer = WTHelperGetProvSignerFromChain(data.as_mut()?, 0, false, 0);
        let cert = WTHelperGetProvCertFromChain(signer.as_mut()?, 0).as_ref()?;
        let mut buf = [0u16; 256];
        let n = CertGetNameStringW(cert.pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut buf));
        (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }
}

fn by_catalog(file: &Owned, name: &[u16]) -> Option<Signature> {
    let mut admin = 0isize;
    // SAFETY: valid out pointer; the algorithm is a constant text.
    unsafe { CryptCATAdminAcquireContext2(&mut admin, None, w!("SHA256"), None, None) }.ok()?;
    let result = (|| {
        let mut hash = [0u8; 32];
        let mut len = hash.len() as u32;
        // SAFETY: the file is open for reading and `len` is the buffer's size.
        unsafe { CryptCATAdminCalcHashFromFileHandle2(admin, file.0, &mut len, Some(hash.as_mut_ptr()), None) }.ok()?;
        let hash = &mut hash[..len as usize];
        // SAFETY: the context is open.
        let catalog = unsafe { CryptCATAdminEnumCatalogFromHash(admin, hash, None, None) };
        if catalog == 0 {
            return None;
        }
        let mut info = CATALOG_INFO { cbStruct: size_of::<CATALOG_INFO>() as u32, ..Default::default() };
        // SAFETY: `catalog` was just returned to us and `info` has its size set.
        let found = unsafe { CryptCATCatalogInfoFromContext(catalog, &mut info, 0) };
        let result = found.ok().map(|()| {
            let tag: String = hash.iter().map(|b| format!("{b:02X}")).collect();
            let tag = wide(&tag);
            let mut member = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()),
                pcwszMemberTag: PCWSTR(tag.as_ptr()),
                pcwszMemberFilePath: PCWSTR(name.as_ptr()),
                hMemberFile: file.0,
                pbCalculatedFileHash: hash.as_mut_ptr(),
                cbCalculatedFileHash: hash.len() as u32,
                hCatAdmin: admin,
                ..Default::default()
            };
            verify(WTD_CHOICE_CATALOG, WINTRUST_DATA_0 { pCatalog: &mut member })
        });
        // SAFETY: releases what the enumeration returned.
        let _ = unsafe { CryptCATAdminReleaseCatalogContext(admin, catalog, 0) };
        result
    })();
    // SAFETY: releases the context from above.
    let _ = unsafe { CryptCATAdminReleaseContext(admin, 0) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_files_are_signed_in_the_file_or_a_catalog() {
        for f in [r"C:\Windows\explorer.exe", r"C:\Windows\System32\notepad.exe", r"C:\Windows\System32\curl.exe"] {
            let s = check(f);
            assert!(s.signer().is_some_and(|n| n.contains("Microsoft")), "{f}: {s:?}");
        }
    }

    #[test]
    fn our_own_test_is_unsigned_and_a_changed_file_is_invalid() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(check(me.to_str().unwrap()), Signature::Unsigned);
        assert_eq!(check(r"C:\no such file.exe"), Signature::Unknown);

        let copy = std::env::temp_dir().join(format!("sluice-signature-{}.exe", std::process::id()));
        let mut bytes = std::fs::read(r"C:\Windows\explorer.exe").unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xFF;
        std::fs::write(&copy, bytes).unwrap();
        let result = check(copy.to_str().unwrap());
        std::fs::remove_file(&copy).unwrap();
        assert_eq!(result, Signature::Invalid);
    }
}
