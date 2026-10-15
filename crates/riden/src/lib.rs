//! Driver for Riden RK60xx bench power supplies.
//!
//! The device appears as a plain USB serial port (CH340 bridge) and speaks
//! Modbus RTU, so this crate never touches USB itself. It builds and checks
//! RTU frames, knows the register map and scaling of the supported models, and
//! offers a typed API on top.
//!
//! # Layers
//!
//! ```text
//! Device<T>      typed operations: info, snapshot, registers
//!   |            retries, port lock sessions
//! Transport      one request/response exchange + lock/unlock
//!   |
//! SerialTransport (serialport + flock)   or   MockTransport (tests)
//! ```
//!
//! # Sharing the port
//!
//! The port is opened *without* exclusive access. Instead every exchange runs
//! under an advisory `flock` on the device node, held only for the duration of
//! one request and its response. Several processes (a `watch` loop and a
//! script calling `set`) therefore interleave safely, each waiting its turn.
//!
//! Code that reads state in order to decide on a write must hold the lock for
//! the whole sequence, which is what [`Device::session`] is for: requests made
//! inside the closure do not lock again, so no other process can slip a write
//! in between the read and the write.
//!
//! The lock is advisory. It protects against other users of this crate, not
//! against unrelated programs that open the same port without locking.
//!
//! # Timing and retries
//!
//! The device answers in 70-130 ms, so the default response timeout is
//! 500 ms. A request that times out or comes back corrupted is repeated up
//! to three times; a Modbus exception is returned immediately. Repeating is
//! harmless because reads have no side effects and a single register write is
//! idempotent.

//!
//! # Changing the device
//!
//! Setpoints are passed as integers in register units (RK6006: 0.01 V and
//! 0.001 A); [`Model::voltage_to_raw`] and [`Model::current_to_raw`] do the
//! conversion and rounding. Every write is read back, and a value that did
//! not stick is [`Error::VerifyFailed`].
//!
//! * [`Device::set_setpoints`] writes decreases before increases, so the
//!   output never passes through a state above both old and new values. It
//!   refuses values above the model's hard limits.
//! * [`Device::set_output`] is idempotent. Turning the output on and reading
//!   it back is not the end of it: the device's OVP or OCP can switch the
//!   output off again within a few hundred milliseconds. Call
//!   [`Device::confirm_output_on`] afterwards (outside a session) to catch
//!   that as [`Error::ProtectionTripped`].
//! * [`Device::save_preset`] stores the active voltage and current in a slot
//!   (1-9) and leaves its OVP and OCP alone; [`Device::recall_preset`] uses
//!   the device's own recall, so a recalled slot takes effect at once, even
//!   on a live output.
//!
//! The library applies no *policy*: soft limits, and rules such as "don't
//! raise the voltage of a live output", belong to the caller. A caller that
//! first reads state and then writes must do both inside one
//! [`Device::session`], for example:
//!
//! ```no_run
//! # use riden::{Device, LinkConfig, Error};
//! # fn main() -> riden::Result<()> {
//! let mut dev = Device::open("/dev/ttyUSB0", LinkConfig::default())?;
//! dev.session(|d| {
//!     let (v, _i) = d.setpoints()?;
//!     if v > 1200 {
//!         return Err(Error::InvalidValue("already above 12 V".into()));
//!     }
//!     d.set_setpoints(Some(500), None)
//! })?;
//! # Ok(()) }
//! ```

mod control;
mod device;
mod error;
mod lock;
pub mod mock;
mod model;
mod serial;
mod snapshot;
mod transport;
#[cfg(windows)]
mod win;

pub mod rtu;

pub use control::{
    Preset, PRESET_BASE, PRESET_SLOTS, REG_I_SET, REG_OUTPUT, REG_PRESET_RECALL, REG_PROTECTION,
    REG_V_SET,
};
pub use device::{Device, DeviceInfo, LinkConfig, DEFAULT_ADDRESS, DEFAULT_BAUD};
pub use error::{Error, Result};
pub use lock::PortLock;
pub use model::{Model, MODELS};
pub use serial::SerialTransport;
pub use snapshot::{Mode, Protection, Snapshot, Trip, SNAPSHOT_REGISTERS};
pub use transport::Transport;
