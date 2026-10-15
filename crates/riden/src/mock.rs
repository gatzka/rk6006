//! A simulated device for tests of this crate and of crates built on it.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use crate::error::{Error, Result};
use crate::rtu;
use crate::transport::Transport;

/// A one-shot fault applied to the next request that reaches the device.
#[derive(Debug, Clone, Copy)]
pub enum Fault {
    /// The device does not answer.
    Timeout,
    /// The device answers with a wrong CRC.
    CorruptCrc,
    /// The device answers with a Modbus exception.
    Exception(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Lock,
    Unlock,
    Request(Vec<u8>),
}

/// Register file plus fault injection and an event log.
pub struct MockTransport {
    pub address: u8,
    regs: HashMap<u16, u16>,
    faults: VecDeque<Fault>,
    /// Writes to these registers are stored clamped to the given maximum,
    /// while the response still echoes the request (like a sloppy device).
    clamp: HashMap<u16, u16>,
    events: Vec<Event>,
    /// When set, `lock` fails with `Busy`.
    pub busy: bool,
    /// Writing slot `n` to register 19 copies preset `n` into registers 8
    /// and 9 and switches the output off, as the device does (registers 80-83
    /// stay as they are).
    pub emulate_recall: bool,
    /// Simulates the output switching itself off right after an enable:
    /// once `off_after_reads` reads of register 18 have seen it on (counted
    /// from an enable, or from a write to registers 8, 9 or 19 while the
    /// output is on), register
    /// 18 drops to 0 and register 16 takes this value (1 OVP, 2 OCP, or 0 as
    /// if the front panel's button had been pressed).
    ///
    /// One-shot: the field is cleared when the trip fires, so a later enable
    /// succeeds unless a test sets it again.
    pub off_after_enable: Option<u16>,
    /// Reads of register 18 that still see the output on: 1 (the default)
    /// lets the enable's own read-back pass, 0 trips before it.
    pub off_after_reads: u8,
    /// Reads covering register 18 left before `off_after_enable` applies.
    off_countdown: Option<u8>,
}

impl Default for MockTransport {
    fn default() -> Self {
        MockTransport {
            address: 1,
            regs: HashMap::new(),
            faults: VecDeque::new(),
            clamp: HashMap::new(),
            events: Vec::new(),
            busy: false,
            emulate_recall: true,
            off_after_enable: None,
            off_after_reads: 1,
            off_countdown: None,
        }
    }
}

impl MockTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// A mock holding the registers of the RK6006 captured during exploration
    /// (output off, 13.98 V / 6.100 A set).
    pub fn rk6006() -> Self {
        let mut m = Self::new();
        let block0: [u16; 20] = [
            60066, 0, 15123, 109, 0, 32, 0, 90, 1398, 6100, 0, 0, 0, 0, 6834, 0, 0, 0, 0, 0,
        ];
        let block32: [u16; 10] = [0, 0, 1, 73, 1, 100, 0, 0, 0, 0];
        m.load(0, &block0);
        m.load(32, &block32);
        m
    }

    pub fn load(&mut self, start: u16, values: &[u16]) {
        for (i, &v) in values.iter().enumerate() {
            self.regs.insert(start + i as u16, v);
        }
    }

    pub fn reg(&self, register: u16) -> u16 {
        self.regs.get(&register).copied().unwrap_or(0)
    }

    pub fn set_reg(&mut self, register: u16, value: u16) {
        self.regs.insert(register, value);
    }

    pub fn clamp_register(&mut self, register: u16, max: u16) {
        self.clamp.insert(register, max);
    }

    pub fn inject(&mut self, fault: Fault) {
        self.faults.push_back(fault);
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Only the requests, in order, as raw frames.
    pub fn requests(&self) -> Vec<Vec<u8>> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::Request(r) => Some(r.clone()),
                _ => None,
            })
            .collect()
    }

    fn with_crc(mut frame: Vec<u8>) -> Vec<u8> {
        let crc = rtu::crc16(&frame);
        frame.extend_from_slice(&crc.to_le_bytes());
        frame
    }

    /// Whether `request` is a read whose range covers `register`. Computed in
    /// `u32`, so a read ending at register 65535 cannot overflow.
    fn reads_register(request: &[u8], register: u16) -> bool {
        if request[1] != rtu::FN_READ_HOLDING {
            return false;
        }
        let start = u32::from(u16::from_be_bytes([request[2], request[3]]));
        let count = u32::from(u16::from_be_bytes([request[4], request[5]]));
        (start..start + count).contains(&u32::from(register))
    }

    fn advance_off_after_enable(&mut self) {
        match self.off_countdown {
            Some(0) => {
                // The trip fires once; a later enable succeeds unless a test
                // sets `off_after_enable` again.
                self.off_countdown = None;
                let protection = self.off_after_enable.take().unwrap_or(0);
                self.regs.insert(16, protection);
                self.regs.insert(18, 0);
            }
            Some(n) => self.off_countdown = Some(n - 1),
            None => {}
        }
    }

    fn respond(&mut self, request: &[u8]) -> Vec<u8> {
        let function = request[1];
        match function {
            rtu::FN_READ_HOLDING => {
                let start = u16::from_be_bytes([request[2], request[3]]);
                let count = u16::from_be_bytes([request[4], request[5]]);
                let mut frame = vec![self.address, function, (count * 2) as u8];
                for r in u32::from(start)..u32::from(start) + u32::from(count) {
                    frame.extend_from_slice(&self.reg(r as u16).to_be_bytes());
                }
                Self::with_crc(frame)
            }
            rtu::FN_WRITE_SINGLE => {
                let register = u16::from_be_bytes([request[2], request[3]]);
                let value = u16::from_be_bytes([request[4], request[5]]);
                let stored = self
                    .clamp
                    .get(&register)
                    .map_or(value, |&max| value.min(max));
                self.regs.insert(register, stored);
                if register == 18 && stored == 1 {
                    // Enabling the output clears the protection flag.
                    self.regs.insert(16, 0);
                    if self.off_after_enable.is_some() {
                        self.off_countdown = Some(self.off_after_reads);
                    }
                }
                if matches!(register, 8 | 9 | 19)
                    && self.reg(18) != 0
                    && self.off_after_enable.is_some()
                {
                    // A change on a live output can trip a protection too.
                    self.off_countdown = Some(self.off_after_reads);
                }
                if register == 19 && self.emulate_recall && (1..=9).contains(&value) {
                    let base = 80 + 4 * value;
                    let (v, i) = (self.reg(base), self.reg(base + 1));
                    self.regs.insert(8, v);
                    self.regs.insert(9, i);
                    // The device switches the output off on every recall.
                    self.regs.insert(18, 0);
                }
                request.to_vec()
            }
            other => Self::with_crc(vec![self.address, other | 0x80, 0x01]),
        }
    }
}

impl Transport for MockTransport {
    fn transact(&mut self, request: &[u8], _expected_len: usize) -> Result<Vec<u8>> {
        self.events.push(Event::Request(request.to_vec()));
        if request.len() < 8 || request[0] != self.address {
            return Err(Error::NoResponse);
        }
        match self.faults.pop_front() {
            Some(Fault::Timeout) => Err(Error::NoResponse),
            Some(Fault::CorruptCrc) => {
                let mut frame = self.respond(request);
                *frame.last_mut().unwrap() ^= 0xFF;
                Ok(frame)
            }
            Some(Fault::Exception(code)) => {
                Ok(Self::with_crc(vec![self.address, request[1] | 0x80, code]))
            }
            None => {
                // Only replies the caller receives count as reads.
                if Self::reads_register(request, 18) {
                    self.advance_off_after_enable();
                }
                Ok(self.respond(request))
            }
        }
    }

    fn lock(&mut self, timeout: Duration) -> Result<()> {
        if self.busy {
            return Err(Error::Busy(timeout));
        }
        self.events.push(Event::Lock);
        Ok(())
    }

    fn unlock(&mut self) -> Result<()> {
        self.events.push(Event::Unlock);
        Ok(())
    }
}
