use std::time::Duration;

use crate::error::{Error, Result};
use crate::model::Model;
use crate::rtu;
use crate::serial::SerialTransport;
use crate::snapshot::{Snapshot, SNAPSHOT_REGISTERS};
use crate::transport::Transport;

pub const DEFAULT_BAUD: u32 = 115_200;
pub const DEFAULT_ADDRESS: u8 = 1;

/// Link parameters and timing policy.
#[derive(Debug, Clone)]
pub struct LinkConfig {
    pub baud: u32,
    pub address: u8,
    /// How long to wait for a response (observed answers take 70-130 ms).
    pub response_timeout: Duration,
    /// How long to wait for the port lock.
    pub lock_timeout: Duration,
    /// Attempts per request, including the first.
    pub attempts: u32,
}

impl Default for LinkConfig {
    fn default() -> Self {
        LinkConfig {
            baud: DEFAULT_BAUD,
            address: DEFAULT_ADDRESS,
            response_timeout: Duration::from_millis(500),
            lock_timeout: Duration::from_secs(2),
            attempts: 3,
        }
    }
}

/// Fixed identification of the connected device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub model: &'static Model,
    pub serial: u32,
    pub firmware_raw: u16,
}

impl DeviceInfo {
    pub fn firmware(&self) -> String {
        format!("{}.{:02}", self.firmware_raw / 100, self.firmware_raw % 100)
    }
}

/// A power supply reached through some [`Transport`].
pub struct Device<T: Transport> {
    transport: T,
    config: LinkConfig,
    model: Option<&'static Model>,
    lock_depth: u32,
    retries: u64,
}

impl Device<SerialTransport> {
    /// Opens the serial port at `path`.
    pub fn open(path: &str, config: LinkConfig) -> Result<Self> {
        let transport = SerialTransport::open(
            path,
            config.baud,
            config.response_timeout,
            config.lock_timeout,
        )?;
        Ok(Device::new(transport, config))
    }
}

impl<T: Transport> Device<T> {
    pub fn new(transport: T, config: LinkConfig) -> Self {
        Device {
            transport,
            config,
            model: None,
            lock_depth: 0,
            retries: 0,
        }
    }

    /// How many requests had to be repeated so far. Useful for judging the
    /// health of the link; each retry costs a response timeout.
    pub fn retries(&self) -> u64 {
        self.retries
    }

    pub fn config(&self) -> &LinkConfig {
        &self.config
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Runs `f` with the port lock held for its whole duration.
    ///
    /// Use this for sequences that read state in order to decide on a write,
    /// so that no other process can change the state in between. Requests made
    /// inside `f` do not lock again. Sessions may be nested.
    pub fn session<R>(&mut self, f: impl FnOnce(&mut Self) -> Result<R>) -> Result<R> {
        self.acquire()?;
        let result = f(self);
        let released = self.release();
        match result {
            Ok(value) => released.map(|()| value),
            Err(e) => Err(e),
        }
    }

    fn acquire(&mut self) -> Result<()> {
        if self.lock_depth == 0 {
            self.transport.lock(self.config.lock_timeout)?;
        }
        self.lock_depth += 1;
        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        self.lock_depth -= 1;
        if self.lock_depth == 0 {
            self.transport.unlock()
        } else {
            Ok(())
        }
    }

    /// One request with retries on transient failures.
    ///
    /// Retrying is safe for the two function codes used here: reads have no
    /// side effects and writing the same value twice equals writing it once.
    fn exchange<R>(
        &mut self,
        request: &[u8],
        response_len: usize,
        parse: impl Fn(&[u8]) -> Result<R>,
    ) -> Result<R> {
        self.session(|dev| {
            let mut last = Error::NoResponse;
            for _ in 0..dev.config.attempts.max(1) {
                let outcome = dev
                    .transport
                    .transact(request, response_len)
                    .and_then(|frame| parse(&frame));
                match outcome {
                    Ok(value) => return Ok(value),
                    Err(e) if e.is_transient() => {
                        dev.retries += 1;
                        last = e;
                    }
                    Err(e) => return Err(e),
                }
            }
            Err(last)
        })
    }

    /// Reads `count` holding registers starting at `start`.
    pub fn read_registers(&mut self, start: u16, count: u16) -> Result<Vec<u16>> {
        if count == 0 || count > rtu::MAX_READ_COUNT {
            return Err(Error::InvalidValue(format!(
                "register count must be 1..={}, got {count}",
                rtu::MAX_READ_COUNT
            )));
        }
        let address = self.config.address;
        let request = rtu::read_request(address, start, count);
        self.exchange(&request, rtu::read_response_len(count), |frame| {
            rtu::parse_read_response(address, count, frame)
        })
    }

    /// Writes one holding register, without any verification or limit check.
    pub fn write_register(&mut self, register: u16, value: u16) -> Result<()> {
        let request = rtu::write_request(self.config.address, register, value);
        self.exchange(&request, rtu::WRITE_RESPONSE_LEN, |frame| {
            rtu::parse_write_response(&request, frame)
        })
    }

    /// Writes one register and reads it back; a different value read back is
    /// [`Error::VerifyFailed`]. Both steps run under one lock.
    pub fn write_register_verified(&mut self, register: u16, value: u16) -> Result<()> {
        self.session(|dev| {
            dev.write_register(register, value)?;
            let read = dev.read_registers(register, 1)?[0];
            if read == value {
                Ok(())
            } else {
                Err(Error::VerifyFailed {
                    register,
                    wrote: value,
                    read,
                })
            }
        })
    }

    /// Reads register 0 and looks the model up. Cached after the first success.
    pub fn identify(&mut self) -> Result<&'static Model> {
        if let Some(model) = self.model {
            return Ok(model);
        }
        let id = self.read_registers(0, 1)?[0];
        let model = Model::lookup(id)?;
        self.model = Some(model);
        Ok(model)
    }

    /// Model, serial number and firmware version.
    pub fn info(&mut self) -> Result<DeviceInfo> {
        let regs = self.read_registers(0, 4)?;
        let model = Model::lookup(regs[0])?;
        self.model = Some(model);
        Ok(DeviceInfo {
            model,
            serial: (u32::from(regs[1]) << 16) | u32::from(regs[2]),
            firmware_raw: regs[3],
        })
    }

    /// All readings, from one request.
    pub fn snapshot(&mut self) -> Result<Snapshot> {
        let regs = self.read_registers(0, SNAPSHOT_REGISTERS)?;
        let snapshot = Snapshot::decode(&regs)?;
        self.model = Some(snapshot.model);
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::{Event, Fault, MockTransport};

    fn device(mock: MockTransport) -> Device<MockTransport> {
        Device::new(mock, LinkConfig::default())
    }

    #[test]
    fn mock_registers_can_be_read_and_written() {
        let mut dev = device(MockTransport::rk6006());
        assert_eq!(dev.read_registers(8, 2).unwrap(), vec![1398, 6100]);
        dev.write_register(8, 500).unwrap();
        assert_eq!(dev.read_registers(8, 1).unwrap(), vec![500]);
        assert_eq!(dev.transport().reg(8), 500);
    }

    #[test]
    fn retries_after_a_timeout() {
        let mut mock = MockTransport::rk6006();
        mock.inject(Fault::Timeout);
        let mut dev = device(mock);
        assert_eq!(dev.read_registers(0, 1).unwrap(), vec![60066]);
        assert_eq!(dev.transport().requests().len(), 2);
    }

    #[test]
    fn retries_after_a_corrupted_response() {
        let mut mock = MockTransport::rk6006();
        mock.inject(Fault::CorruptCrc);
        let mut dev = device(mock);
        assert_eq!(dev.read_registers(0, 1).unwrap(), vec![60066]);
    }

    #[test]
    fn gives_up_after_three_timeouts() {
        let mut mock = MockTransport::rk6006();
        for _ in 0..3 {
            mock.inject(Fault::Timeout);
        }
        let mut dev = device(mock);
        assert!(matches!(dev.read_registers(0, 1), Err(Error::NoResponse)));
        assert_eq!(dev.transport().requests().len(), 3);
    }

    #[test]
    fn exceptions_are_not_retried() {
        let mut mock = MockTransport::rk6006();
        mock.inject(Fault::Exception(2));
        let mut dev = device(mock);
        assert!(matches!(dev.read_registers(0, 1), Err(Error::Exception(2))));
        assert_eq!(dev.transport().requests().len(), 1);
    }

    #[test]
    fn rejects_bad_counts_without_sending() {
        let mut dev = device(MockTransport::rk6006());
        assert!(dev.read_registers(0, 0).is_err());
        assert!(dev.read_registers(0, 126).is_err());
        assert!(dev.transport().requests().is_empty());
    }

    #[test]
    fn identify_known_and_unknown_model() {
        let mut dev = device(MockTransport::rk6006());
        assert_eq!(dev.identify().unwrap().name, "RK6006");

        let mut mock = MockTransport::new();
        mock.set_reg(0, 12345);
        let mut dev = device(mock);
        assert!(matches!(
            dev.identify(),
            Err(Error::UnsupportedModel(12345))
        ));
    }

    #[test]
    fn info_matches_captured_device() {
        let info = device(MockTransport::rk6006()).info().unwrap();
        assert_eq!(info.model.name, "RK6006");
        assert_eq!(info.serial, 15123);
        assert_eq!(info.firmware(), "1.09");
    }

    #[test]
    fn snapshot_is_a_single_request() {
        let mut dev = device(MockTransport::rk6006());
        let s = dev.snapshot().unwrap();
        assert_eq!(s.v_set_raw, 1398);
        assert_eq!(dev.transport().requests().len(), 1);
    }

    #[test]
    fn single_requests_lock_and_sessions_lock_once() {
        let mut dev = device(MockTransport::rk6006());
        dev.read_registers(0, 1).unwrap();
        assert_eq!(
            dev.transport()
                .events()
                .iter()
                .filter(|e| **e == Event::Lock)
                .count(),
            1
        );

        let mut dev = device(MockTransport::rk6006());
        dev.session(|d| {
            d.read_registers(0, 1)?;
            d.write_register(8, 100)?;
            d.read_registers(8, 1)
        })
        .unwrap();
        let ev = dev.transport().events();
        assert_eq!(ev.first(), Some(&Event::Lock));
        assert_eq!(ev.last(), Some(&Event::Unlock));
        assert_eq!(ev.iter().filter(|e| **e == Event::Lock).count(), 1);
    }

    #[test]
    fn verified_write_detects_clamping() {
        let mut mock = MockTransport::rk6006();
        mock.clamp_register(8, 6000);
        let mut dev = device(mock);
        dev.write_register_verified(8, 500).unwrap();
        assert!(matches!(
            dev.write_register_verified(8, 7000),
            Err(Error::VerifyFailed {
                register: 8,
                wrote: 7000,
                read: 6000
            })
        ));
    }

    #[test]
    fn busy_port_is_reported() {
        let mut mock = MockTransport::rk6006();
        mock.busy = true;
        let mut dev = device(mock);
        assert!(matches!(dev.read_registers(0, 1), Err(Error::Busy(_))));
    }

    /// Two clients of one simulated device that really exclude each other.
    struct SharedClient {
        bus: std::sync::Arc<std::sync::Mutex<MockTransport>>,
        gate: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    }

    impl Transport for SharedClient {
        fn transact(&mut self, request: &[u8], len: usize) -> Result<Vec<u8>> {
            self.bus.lock().unwrap().transact(request, len)
        }

        fn lock(&mut self, timeout: Duration) -> Result<()> {
            let (held, cv) = &*self.gate;
            let (mut held, res) = cv
                .wait_timeout_while(held.lock().unwrap(), timeout, |h| *h)
                .unwrap();
            if res.timed_out() {
                return Err(Error::Busy(timeout));
            }
            *held = true;
            Ok(())
        }

        fn unlock(&mut self) -> Result<()> {
            let (held, cv) = &*self.gate;
            *held.lock().unwrap() = false;
            cv.notify_one();
            Ok(())
        }
    }

    #[test]
    fn nobody_can_interleave_inside_a_session() {
        use std::sync::{mpsc, Arc, Mutex};
        use std::thread;

        let bus = Arc::new(Mutex::new(MockTransport::rk6006()));
        let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let client = || {
            Device::new(
                SharedClient {
                    bus: bus.clone(),
                    gate: gate.clone(),
                },
                LinkConfig::default(),
            )
        };
        let (mut a, mut b) = (client(), client());
        let (inside_tx, inside_rx) = mpsc::channel();

        let ta = thread::spawn(move || {
            a.session(|d| {
                let old = d.read_registers(8, 1)?[0];
                inside_tx.send(()).unwrap();
                // Long enough for the other client to try and fail to get in.
                thread::sleep(Duration::from_millis(150));
                d.write_register(8, old + 1)
            })
            .unwrap();
        });
        let tb = thread::spawn(move || {
            inside_rx.recv().unwrap();
            b.write_register(8, 9999).unwrap();
        });
        ta.join().unwrap();
        tb.join().unwrap();

        // A: read, write(1399); only then B: write(9999).
        let log = bus.lock().unwrap().requests();
        let ops: Vec<_> = log
            .iter()
            .map(|r| (r[1], u16::from_be_bytes([r[4], r[5]])))
            .collect();
        assert_eq!(ops, vec![(0x03, 1), (0x06, 1399), (0x06, 9999)]);
    }

    #[test]
    fn lock_is_released_after_a_failure() {
        let mut dev = device(MockTransport::rk6006());
        let r: Result<()> = dev.session(|_| Err(Error::NoResponse));
        assert!(r.is_err());
        assert_eq!(dev.transport().events().last(), Some(&Event::Unlock));
    }
}
