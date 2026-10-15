use std::io;
use std::time::Duration;

use crate::snapshot::Trip;

/// Everything that can go wrong while talking to the device.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The serial port could not be opened.
    #[error("cannot open {port}: {source}")]
    Open { port: String, source: io::Error },

    /// The port lock could not be obtained within the lock timeout. On
    /// Windows there is no lock: another program has the port open.
    #[cfg_attr(unix, error("port busy: could not get the port lock within {0:?}"))]
    #[cfg_attr(
        windows,
        error("port busy: another program has the port open (waited {0:?})")
    )]
    Busy(Duration),

    /// The device did not answer at all.
    #[error("no response from the device")]
    NoResponse,

    /// The response was corrupted, truncated or did not match the request.
    #[error("bad response: {0}")]
    Protocol(String),

    /// The device answered with a Modbus exception.
    #[error("device returned Modbus exception code {0:#04x}")]
    Exception(u8),

    /// Register 0 holds a model id this crate does not know.
    #[error("unsupported model id {0}")]
    UnsupportedModel(u16),

    /// A written value did not read back as written.
    #[error("write verification failed for register {register}: wrote {wrote}, read back {read}")]
    VerifyFailed {
        register: u16,
        wrote: u16,
        read: u16,
    },

    /// The device turned the output off again right after it was enabled.
    #[error("the output turned itself off: {0} tripped")]
    ProtectionTripped(Trip),

    /// The output was enabled and read back as on, but was off again a moment
    /// later without a protection reported.
    #[error(
        "the output was turned off again right after it was enabled, not by OVP or OCP \
         (by the front panel's button or another program?)"
    )]
    OutputTurnedOff,

    /// A caller-supplied value is outside what the device or protocol allows.
    #[error("invalid value: {0}")]
    InvalidValue(String),

    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl Error {
    /// Errors that are worth retrying: the device may answer correctly next time.
    pub fn is_transient(&self) -> bool {
        matches!(self, Error::NoResponse | Error::Protocol(_))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn busy_says_that_another_program_has_the_port() {
        let msg = Error::Busy(Duration::from_secs(2)).to_string();
        assert!(msg.contains("another program has the port open"), "{msg}");
        assert!(msg.contains("2s"), "{msg}");
        assert!(!msg.contains("lock"), "{msg}");
    }
}
