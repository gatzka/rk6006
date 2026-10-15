use std::time::Duration;

use crate::error::Result;

/// A byte pipe to the device that can exchange one Modbus RTU frame at a time
/// and serialize access between processes.
///
/// The trait is the seam that lets everything above it run against a
/// simulated device in tests.
pub trait Transport {
    /// Sends `request` and returns the complete response frame.
    ///
    /// `expected_len` is the length of a *normal* response. A transport must
    /// also recognise a Modbus exception frame (function code with the top bit
    /// set, 5 bytes) and return it early. Returns [`Error::NoResponse`] when
    /// nothing arrives in time.
    ///
    /// [`Error::NoResponse`]: crate::Error::NoResponse
    fn transact(&mut self, request: &[u8], expected_len: usize) -> Result<Vec<u8>>;

    /// Takes the exclusive port lock, waiting at most `timeout`.
    ///
    /// Fails with [`Error::Busy`](crate::Error::Busy) on timeout. Stale input
    /// left over from another process must be discarded once the lock is held.
    fn lock(&mut self, timeout: Duration) -> Result<()>;

    /// Releases the lock taken by [`Transport::lock`].
    fn unlock(&mut self) -> Result<()>;
}
