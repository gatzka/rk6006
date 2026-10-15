//! Telling "the port is in use" from "the port is not there" on Windows.
//!
//! The `serialport` crate reports a COM port that another program has open,
//! a missing port and "access denied" all as the same error kind; only the
//! localized system message differs. The raw Win32 error code does not, so a
//! failed open is probed once more here to read it.

use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, GENERIC_READ,
    GENERIC_WRITE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING};

/// Whether a Win32 error from opening a port means that someone else has it.
///
/// A COM port that is open elsewhere gives `ERROR_ACCESS_DENIED`; an ordinary
/// file held exclusively gives `ERROR_SHARING_VIOLATION`.
pub fn code_means_in_use(code: u32) -> bool {
    matches!(code, ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
}

/// What to do after an open failed and the probe has looked at the port.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Another program still has the port: sleep, then try again.
    Wait,
    /// Still in use when the lock timeout ran out: report the port as busy.
    Busy,
    /// The port was in use a moment ago but is free now: try again at once.
    RetryNow,
    /// Not in use, and a retry after the port came free failed too: this is
    /// a real open error, report it.
    Fail,
}

/// `retried_when_free` is whether the previous failure was already answered
/// with [`Next::RetryNow`]. Without that retry, a port that the other program
/// frees between the failed open and the probe would be reported as an open
/// error, although the next open would work. Allowing it only once keeps a
/// real open error (a file that is not a serial port) from looking busy.
pub fn after_failed_open(in_use: bool, retried_when_free: bool, expired: bool) -> Next {
    match (in_use, expired, retried_when_free) {
        (true, true, _) => Next::Busy,
        (true, false, _) => Next::Wait,
        (false, _, false) => Next::RetryNow,
        (false, _, true) => Next::Fail,
    }
}

/// Opens `path` the way `serialport` does (read and write, no sharing) and
/// reports whether that fails because the port is in use. A successful open
/// is closed again at once and counts as "not in use".
pub fn port_in_use(path: &str) -> bool {
    let mut name: Vec<u16> = Vec::with_capacity(4 + path.len() + 1);
    if !path.starts_with('\\') {
        name.extend(r"\\.\".encode_utf16());
    }
    name.extend(path.encode_utf16());
    name.push(0);

    // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call,
    // the security attributes and template handle are null and 0, and a
    // handle that comes back is closed below.
    unsafe {
        let handle = CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            0,
        );
        if handle == INVALID_HANDLE_VALUE {
            code_means_in_use(GetLastError())
        } else {
            CloseHandle(handle);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};

    #[test]
    fn access_denied_and_sharing_violation_mean_in_use() {
        assert!(code_means_in_use(ERROR_ACCESS_DENIED));
        assert!(code_means_in_use(ERROR_SHARING_VIOLATION));
    }

    #[test]
    fn a_missing_port_is_not_in_use() {
        assert!(!code_means_in_use(ERROR_FILE_NOT_FOUND));
        assert!(!code_means_in_use(ERROR_PATH_NOT_FOUND));
        assert!(!code_means_in_use(0));
    }

    #[test]
    fn in_use_waits_until_the_timeout_then_is_busy() {
        assert_eq!(after_failed_open(true, false, false), Next::Wait);
        assert_eq!(after_failed_open(true, true, false), Next::Wait);
        assert_eq!(after_failed_open(true, false, true), Next::Busy);
    }

    #[test]
    fn a_port_that_came_free_is_retried_once() {
        assert_eq!(after_failed_open(false, false, false), Next::RetryNow);
        assert_eq!(after_failed_open(false, false, true), Next::RetryNow);
        assert_eq!(after_failed_open(false, true, false), Next::Fail);
        assert_eq!(after_failed_open(false, true, true), Next::Fail);
    }

    #[test]
    fn a_port_that_does_not_exist_is_not_in_use() {
        assert!(!port_in_use("COM250"));
    }
}
