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
    fn a_port_that_does_not_exist_is_not_in_use() {
        assert!(!port_in_use("COM250"));
    }
}
