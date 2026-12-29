use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// A Windows call that failed: what we tried, and the code Windows gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub what: String,
    pub code: u32,
}

impl Error {
    pub fn new(what: impl Into<String>, code: u32) -> Self {
        Error { what: what.into(), code }
    }

    /// From the calling thread's last error.
    pub fn last(what: impl Into<String>) -> Self {
        Self::from_win(what, windows::core::Error::from_thread())
    }

    pub fn from_win(what: impl Into<String>, e: windows::core::Error) -> Self {
        let hr = e.code().0 as u32;
        // HRESULT_FROM_WIN32: keep the plain Win32 code.
        let code = if hr & 0xFFFF_0000 == 0x8007_0000 { hr & 0xFFFF } else { hr };
        Error { what: what.into(), code }
    }

    pub fn is_access_denied(&self) -> bool {
        self.code == 5 || self.code == 0x8007_0005
    }

    pub fn is_not_found(&self) -> bool {
        matches!(self.code, 2 | 3)
    }

    pub fn is_timeout(&self) -> bool {
        matches!(self.code, 121 | 258 | 1460)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hr = if self.code <= 0xFFFF { 0x8007_0000 | self.code } else { self.code };
        let text = windows::core::HRESULT(hr as i32).message();
        let text = text.trim();
        if text.is_empty() {
            write!(f, "{}: error 0x{:08x}", self.what, self.code)
        } else {
            write!(f, "{}: {text} (0x{:x})", self.what, self.code)
        }
    }
}

impl std::error::Error for Error {}

pub(crate) trait Context<T> {
    fn context(self, what: impl Into<String>) -> Result<T>;
}

impl<T> Context<T> for windows::core::Result<T> {
    fn context(self, what: impl Into<String>) -> Result<T> {
        self.map_err(|e| Error::from_win(what, e))
    }
}

/// For functions that return a plain error code.
pub(crate) fn check(what: &str, code: u32) -> Result<()> {
    if code == 0 { Ok(()) } else { Err(Error::new(what, code)) }
}
