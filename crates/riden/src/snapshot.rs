use std::fmt;

use crate::error::{Error, Result};
use crate::model::Model;

/// Registers read for one snapshot: 0..=41.
pub const SNAPSHOT_REGISTERS: u16 = 42;

/// Readings at or below this are the "no probe" sentinel (-73 C observed).
const EXT_TEMP_ABSENT_AT_OR_BELOW: i16 = -50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    ConstantVoltage,
    ConstantCurrent,
    Other(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    None,
    Ovp,
    Ocp,
    Other(u16),
}

/// A protection that tripped: what `Protection` can be when something is
/// wrong. There is no "none", so a trip of nothing cannot be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trip {
    Ovp,
    Ocp,
    Other(u16),
}

impl fmt::Display for Trip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trip::Ovp => f.write_str("over-voltage protection (OVP)"),
            Trip::Ocp => f.write_str("over-current protection (OCP)"),
            Trip::Other(code) => write!(f, "protection code {code}"),
        }
    }
}

impl Protection {
    /// The stable short name used in `status`, `watch` and JSON output.
    pub fn name(self) -> &'static str {
        match self {
            Protection::None => "none",
            Protection::Ovp => "ovp",
            Protection::Ocp => "ocp",
            Protection::Other(_) => "unknown",
        }
    }

    /// `None` when nothing tripped.
    pub fn trip(self) -> Option<Trip> {
        match self {
            Protection::None => None,
            Protection::Ovp => Some(Trip::Ovp),
            Protection::Ocp => Some(Trip::Ocp),
            Protection::Other(code) => Some(Trip::Other(code)),
        }
    }

    /// Decodes register 16.
    pub fn from_register(value: u16) -> Self {
        match value {
            0 => Protection::None,
            1 => Protection::Ovp,
            2 => Protection::Ocp,
            other => Protection::Other(other),
        }
    }
}

/// Everything the device reports about itself, read in one request so the
/// values belong to the same moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub model: &'static Model,
    pub serial: u32,
    /// Firmware version times 100 (109 is 1.09).
    pub firmware_raw: u16,
    pub v_set_raw: u16,
    pub i_set_raw: u16,
    pub v_set: f64,
    pub i_set: f64,
    pub v_out: f64,
    pub i_out: f64,
    pub p_out: f64,
    pub v_in: f64,
    pub mode: Mode,
    pub protection: Protection,
    pub output_on: bool,
    pub keypad_locked: bool,
    pub int_temp_c: i16,
    /// `None` when no external probe is connected.
    pub ext_temp_c: Option<i16>,
    pub ah: f64,
    pub wh: f64,
}

fn pair(hi: u16, lo: u16) -> u32 {
    (u32::from(hi) << 16) | u32::from(lo)
}

/// Sign-and-magnitude register pair as used for the temperatures.
fn signed(sign: u16, value: u16) -> i16 {
    let v = value.min(i16::MAX as u16) as i16;
    if sign != 0 {
        -v
    } else {
        v
    }
}

impl Snapshot {
    /// Decodes registers 0..=41. The model is taken from register 0.
    pub fn decode(regs: &[u16]) -> Result<Snapshot> {
        if regs.len() < usize::from(SNAPSHOT_REGISTERS) {
            return Err(Error::Protocol(format!(
                "snapshot needs {SNAPSHOT_REGISTERS} registers, got {}",
                regs.len()
            )));
        }
        let model = Model::lookup(regs[0])?;
        let ext = signed(regs[34], regs[35]);
        Ok(Snapshot {
            model,
            serial: pair(regs[1], regs[2]),
            firmware_raw: regs[3],
            v_set_raw: regs[8],
            i_set_raw: regs[9],
            v_set: model.raw_to_volts(regs[8].into()),
            i_set: model.raw_to_amps(regs[9].into()),
            v_out: model.raw_to_volts(regs[10].into()),
            i_out: model.raw_to_amps(regs[11].into()),
            p_out: model.raw_to_watts(pair(regs[12], regs[13])),
            v_in: model.raw_to_volts(regs[14].into()),
            keypad_locked: regs[15] != 0,
            protection: Protection::from_register(regs[16]),
            mode: match regs[17] {
                0 => Mode::ConstantVoltage,
                1 => Mode::ConstantCurrent,
                other => Mode::Other(other),
            },
            output_on: regs[18] != 0,
            int_temp_c: signed(regs[4], regs[5]),
            ext_temp_c: (ext > EXT_TEMP_ABSENT_AT_OR_BELOW).then_some(ext),
            // Both /1000, checked on hardware against the logged current and
            // power summed over time (see design.md).
            ah: f64::from(pair(regs[38], regs[39])) / 1000.0,
            wh: f64::from(pair(regs[40], regs[41])) / 1000.0,
        })
    }

    pub fn firmware(&self) -> String {
        format!("{}.{:02}", self.firmware_raw / 100, self.firmware_raw % 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockTransport;
    use crate::transport::Transport;

    fn regs_from_mock(mock: &mut MockTransport) -> Vec<u16> {
        // Reuse the mock's register file through the normal read path.
        let req = crate::rtu::read_request(1, 0, SNAPSHOT_REGISTERS);
        let frame = mock.transact(&req, 0).unwrap();
        crate::rtu::parse_read_response(1, SNAPSHOT_REGISTERS, &frame).unwrap()
    }

    #[test]
    fn decodes_captured_rk6006_dump() {
        let s = Snapshot::decode(&regs_from_mock(&mut MockTransport::rk6006())).unwrap();
        assert_eq!(s.model.name, "RK6006");
        assert_eq!(s.serial, 15123);
        assert_eq!(s.firmware(), "1.09");
        assert_eq!((s.v_set_raw, s.i_set_raw), (1398, 6100));
        assert_eq!((s.v_set, s.i_set), (13.98, 6.1));
        assert_eq!((s.v_out, s.i_out, s.p_out), (0.0, 0.0, 0.0));
        assert_eq!(s.v_in, 68.34);
        assert_eq!(s.int_temp_c, 32);
        assert_eq!(s.ext_temp_c, None, "-73 C means no probe");
        assert!(!s.output_on && !s.keypad_locked);
        assert_eq!(s.mode, Mode::ConstantVoltage);
        assert_eq!(s.protection, Protection::None);
    }

    #[test]
    fn decodes_32_bit_values_and_probe() {
        let mut m = MockTransport::rk6006();
        m.load(12, &[0, 1234]); // 12.34 W
        m.load(34, &[0, 25]); // probe at +25 C
        m.load(16, &[2, 1, 1]); // OCP tripped, CC, output on
        m.load(38, &[0, 1500, 1, 0]); // 1.5 Ah, 65.536 Wh
        let s = Snapshot::decode(&regs_from_mock(&mut m)).unwrap();
        assert_eq!(s.p_out, 12.34);
        assert_eq!(s.ext_temp_c, Some(25));
        assert_eq!(s.protection, Protection::Ocp);
        assert_eq!(s.mode, Mode::ConstantCurrent);
        assert!(s.output_on);
        assert_eq!((s.ah, s.wh), (1.5, 65.536));
    }

    #[test]
    fn decodes_rk6006_under_load() {
        // Captured on unit 15133 with a 50 ohm resistor: 10 V / 0.25 A set
        // (CV), then the current limit lowered to 0.1 A (CC).
        let mut m = MockTransport::rk6006();
        m.load(8, &[1000, 250, 1001, 205, 0, 205, 6812, 1, 0, 0, 1]);
        m.load(38, &[0, 11, 0, 110]);
        let s = Snapshot::decode(&regs_from_mock(&mut m)).unwrap();
        assert_eq!((s.v_out, s.i_out, s.p_out), (10.01, 0.205, 2.05));
        assert_eq!(s.mode, Mode::ConstantVoltage);
        assert!(s.output_on && s.keypad_locked);
        assert_eq!((s.ah, s.wh), (0.011, 0.11));

        m.load(9, &[100, 496, 101, 0, 50]);
        m.load(17, &[1]);
        let s = Snapshot::decode(&regs_from_mock(&mut m)).unwrap();
        assert_eq!((s.v_out, s.i_out, s.p_out), (4.96, 0.101, 0.5));
        assert_eq!(s.mode, Mode::ConstantCurrent);
    }

    #[test]
    fn protection_names_and_trips() {
        let all = [
            (0, "none", None),
            (1, "ovp", Some(Trip::Ovp)),
            (2, "ocp", Some(Trip::Ocp)),
            (7, "unknown", Some(Trip::Other(7))),
        ];
        for (code, name, trip) in all {
            let p = Protection::from_register(code);
            assert_eq!((p.name(), p.trip()), (name, trip), "register value {code}");
        }
        assert_eq!(Trip::Ovp.to_string(), "over-voltage protection (OVP)");
        assert_eq!(Trip::Other(7).to_string(), "protection code 7");
    }

    #[test]
    fn short_block_is_an_error() {
        assert!(Snapshot::decode(&[60066; 10]).is_err());
    }
}
