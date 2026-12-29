use windows::Win32::Foundation::{CloseHandle, HANDLE};

/// A kernel handle that is closed when dropped.
#[derive(Debug)]
pub(crate) struct Owned(pub HANDLE);

// SAFETY: kernel handles may be used from any thread.
unsafe impl Send for Owned {}
// SAFETY: as above; every call we make with a shared handle is thread-safe.
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: we own the handle and nobody uses it after this.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// UTF-16 with a terminating zero.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Text up to the first zero.
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
