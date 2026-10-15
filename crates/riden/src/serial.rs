use std::io::{ErrorKind, Read, Write};
#[cfg(unix)]
use std::os::fd::AsRawFd;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use serialport::COMPort;
#[cfg(unix)]
use serialport::TTYPort;
use serialport::{ClearBuffer, DataBits, Parity, SerialPort, SerialPortBuilder, StopBits};

use crate::error::{Error, Result};
use crate::lock::PortLock;
use crate::rtu::EXCEPTION_LEN;
use crate::transport::Transport;

/// How often a waiting open checks whether the lock holder has finished.
const LOCK_POLL: Duration = Duration::from_millis(2);

/// Pause after releasing the lock. A process that polls continuously would
/// otherwise take the lock again within microseconds, before a waiter that
/// checks every [`LOCK_POLL`] gets a chance (seen with `watch` at an interval
/// shorter than the device's answer time). Negligible next to a 140 ms answer.
const UNLOCK_YIELD: Duration = Duration::from_millis(3);

#[cfg(unix)]
type Port = TTYPort;
#[cfg(windows)]
type Port = COMPort;

/// Modbus RTU over a serial port. On Unix with a `flock` based port lock; on
/// Windows the port is opened exclusively and the lock does nothing.
pub struct SerialTransport {
    port: Port,
    lock: PortLock,
    response_timeout: Duration,
}

impl SerialTransport {
    /// Opens `path` as 8N1 at `baud`.
    ///
    /// On Unix the port is deliberately *not* opened exclusively, so that
    /// several processes can use it, taking turns through [`PortLock`]. The
    /// `serialport` crate guards its own opens with a non-blocking `flock`
    /// (shared, in non-exclusive mode), which would collide with our lock:
    /// it fails while another process is mid-exchange. So the open is
    /// retried for up to `lock_timeout`, and the crate's shared lock is
    /// dropped right away, leaving `flock` to [`PortLock`] alone.
    ///
    /// On Windows a COM port is always opened exclusively by the system.
    pub fn open(
        path: &str,
        baud: u32,
        response_timeout: Duration,
        lock_timeout: Duration,
    ) -> Result<Self> {
        let port = open_port(path, baud, response_timeout, lock_timeout)?;
        let lock = port_lock(&port)?;
        Ok(SerialTransport {
            port,
            lock,
            response_timeout,
        })
    }
}

fn builder(path: &str, baud: u32, response_timeout: Duration) -> SerialPortBuilder {
    serialport::new(path, baud)
        .data_bits(DataBits::Eight)
        .parity(Parity::None)
        .stop_bits(StopBits::One)
        .timeout(response_timeout)
}

#[cfg(unix)]
fn open_port(
    path: &str,
    baud: u32,
    response_timeout: Duration,
    lock_timeout: Duration,
) -> Result<Port> {
    let deadline = Instant::now() + lock_timeout;
    loop {
        match builder(path, baud, response_timeout)
            .exclusive(false)
            .open_native()
        {
            Ok(port) => return Ok(port),
            Err(e) if is_lock_conflict(&e) && Instant::now() < deadline => {
                thread::sleep(LOCK_POLL);
            }
            Err(e) if is_lock_conflict(&e) => return Err(Error::Busy(lock_timeout)),
            Err(e) => {
                return Err(Error::Open {
                    port: path.to_string(),
                    source: e.into(),
                });
            }
        }
    }
}

/// A COM port is opened exclusively by the system, so a port that another
/// program has open fails to open. The open is retried for up to
/// `lock_timeout`, like the Unix lock conflict, so that short commands from
/// two scripts take turns; after that the port counts as busy.
#[cfg(windows)]
fn open_port(
    path: &str,
    baud: u32,
    response_timeout: Duration,
    lock_timeout: Duration,
) -> Result<Port> {
    use crate::win::{after_failed_open, port_in_use, Next};

    let deadline = Instant::now() + lock_timeout;
    let mut retried_when_free = false;
    loop {
        let err = match builder(path, baud, response_timeout).open_native() {
            Ok(port) => return Ok(port),
            Err(e) => e,
        };
        let expired = Instant::now() >= deadline;
        match after_failed_open(port_in_use(path), retried_when_free, expired) {
            Next::Wait => {
                retried_when_free = false;
                thread::sleep(LOCK_POLL);
            }
            Next::RetryNow => retried_when_free = true,
            Next::Busy => return Err(Error::Busy(lock_timeout)),
            Next::Fail => {
                return Err(Error::Open {
                    port: path.to_string(),
                    source: err.into(),
                });
            }
        }
    }
}

#[cfg(unix)]
fn port_lock(port: &Port) -> Result<PortLock> {
    let lock = PortLock::new(port.as_raw_fd());
    // The crate's shared lock must not stand in the way of our exclusive
    // one (an idle process would block every lock taker).
    lock.release()?;
    Ok(lock)
}

#[cfg(windows)]
fn port_lock(_port: &Port) -> Result<PortLock> {
    Ok(PortLock::new())
}

/// The crate reports a busy `flock` as "NoDevice" with a message about the
/// lock; a missing device has a different message.
#[cfg(unix)]
fn is_lock_conflict(e: &serialport::Error) -> bool {
    e.kind() == serialport::ErrorKind::NoDevice && e.description.contains("lock on serial port")
}

impl Transport for SerialTransport {
    fn transact(&mut self, request: &[u8], expected_len: usize) -> Result<Vec<u8>> {
        self.port.write_all(request)?;
        self.port.flush()?;

        let deadline = Instant::now() + self.response_timeout;
        let mut expected = expected_len;
        let mut frame = Vec::with_capacity(expected);
        let mut chunk = [0u8; 256];
        while frame.len() < expected {
            if Instant::now() >= deadline {
                break;
            }
            match self.port.read(&mut chunk) {
                Ok(0) => {}
                Ok(n) => frame.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::TimedOut => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
            // An exception frame is shorter than a normal response.
            if frame.len() >= 2 && frame[1] & 0x80 != 0 {
                expected = EXCEPTION_LEN;
            }
        }

        if frame.is_empty() {
            Err(Error::NoResponse)
        } else if frame.len() < expected {
            Err(Error::Protocol(format!(
                "truncated response: {} of {expected} bytes",
                frame.len()
            )))
        } else {
            Ok(frame)
        }
    }

    fn lock(&mut self, timeout: Duration) -> Result<()> {
        self.lock.acquire(timeout)?;
        // Anything still in the input buffer belongs to someone else's
        // interrupted exchange.
        self.port
            .clear(ClearBuffer::Input)
            .map_err(|e| Error::Io(e.into()))
    }

    fn unlock(&mut self) -> Result<()> {
        self.lock.release()?;
        thread::sleep(UNLOCK_YIELD);
        Ok(())
    }
}
