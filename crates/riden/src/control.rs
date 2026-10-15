//! Operations that change the device: setpoints, output, presets.
//!
//! Setpoints are plain integers in register units (RK6006: 0.01 V and
//! 0.001 A). Converting from volts and amps, and deciding what is allowed,
//! is the caller's business; this module only refuses what the hardware
//! cannot do.

use std::thread;
use std::time::Duration;

use crate::device::Device;
use crate::error::{Error, Result};
use crate::snapshot::Protection;
use crate::transport::Transport;

pub const REG_V_SET: u16 = 8;
pub const REG_I_SET: u16 = 9;
/// Protection state; registers 17 and 18 (CV/CC, output) follow it.
pub const REG_PROTECTION: u16 = 16;
pub const REG_OUTPUT: u16 = 18;
/// Writing a slot number here recalls that preset.
pub const REG_PRESET_RECALL: u16 = 19;
/// Preset slot `n` occupies four registers from `PRESET_BASE + 4 * n`:
/// voltage, current, OVP, OCP.
pub const PRESET_BASE: u16 = 80;

/// Usable preset slots. Slot 0 holds the settings last made on the front
/// panel and is left alone.
pub const PRESET_SLOTS: std::ops::RangeInclusive<u8> = 1..=9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub v_raw: u16,
    pub i_raw: u16,
    pub ovp_raw: u16,
    pub ocp_raw: u16,
}

fn slot_register(slot: u8) -> Result<u16> {
    if PRESET_SLOTS.contains(&slot) {
        Ok(PRESET_BASE + 4 * u16::from(slot))
    } else {
        Err(Error::InvalidValue(format!(
            "preset slot must be {}-{}, got {slot}",
            PRESET_SLOTS.start(),
            PRESET_SLOTS.end()
        )))
    }
}

impl<T: Transport> Device<T> {
    /// Active voltage and current setpoints, in register units.
    pub fn setpoints(&mut self) -> Result<(u16, u16)> {
        let regs = self.read_registers(REG_V_SET, 2)?;
        Ok((regs[0], regs[1]))
    }

    /// Changes the setpoints, each verified by reading it back.
    ///
    /// When both change, decreases are written first so the output never
    /// passes through a state above both the old and the new setpoints.
    /// Values above the model's hard limits are refused without writing.
    pub fn set_setpoints(&mut self, voltage: Option<u16>, current: Option<u16>) -> Result<()> {
        self.session(|dev| {
            let model = dev.identify()?;
            if voltage.is_some_and(|v| v > model.v_max_raw)
                || current.is_some_and(|i| i > model.i_max_raw)
            {
                return Err(Error::InvalidValue(
                    "setpoint above the hard limit of the model".into(),
                ));
            }
            let (old_v, old_i) = dev.setpoints()?;
            let mut writes: Vec<(u16, u16, bool)> = Vec::new();
            if let Some(v) = voltage {
                writes.push((REG_V_SET, v, v < old_v));
            }
            if let Some(i) = current {
                writes.push((REG_I_SET, i, i < old_i));
            }
            // `false < true`, so sort decreases (true) first by reversing.
            writes.sort_by_key(|&(_, _, decrease)| !decrease);
            for (register, value, _) in writes {
                dev.write_register_verified(register, value)?;
            }
            Ok(())
        })
    }

    /// Turns the output on or off. Asking for the current state is fine.
    ///
    /// Turning the output on fails with [`Error::ProtectionTripped`] when OVP
    /// or OCP switched it off again before the read-back. A protection can
    /// also trip later; see [`Device::confirm_output_on`].
    pub fn set_output(&mut self, on: bool) -> Result<()> {
        match self.write_register_verified(REG_OUTPUT, u16::from(on)) {
            Err(e @ Error::VerifyFailed { read: 0, .. }) if on => {
                // Turning the output on clears the protection register, so a
                // protection reported now tripped after this write.
                match self.read_registers(REG_PROTECTION, 1) {
                    Ok(regs) => match Protection::from_register(regs[0]).trip() {
                        None => Err(e),
                        Some(trip) => Err(Error::ProtectionTripped(trip)),
                    },
                    Err(_) => Err(e),
                }
            }
            other => other,
        }
    }

    /// Waits `settle`, then checks that an output just turned on is still on.
    ///
    /// When OVP or OCP trips, the device turns the output off by itself, which
    /// can happen after the enable has already read back fine. Turning the
    /// output on clears the protection register, so a protection reported
    /// here tripped since then. Call this outside a session: the lock is not
    /// held while waiting.
    ///
    /// Fails with [`Error::ProtectionTripped`] if a protection turned the
    /// output off, or [`Error::OutputTurnedOff`] if something else did (for
    /// example the front panel's button, or another program).
    pub fn confirm_output_on(&mut self, settle: Duration) -> Result<()> {
        thread::sleep(settle);
        let regs = self.read_registers(REG_PROTECTION, 3)?;
        let (protection, output) = (regs[0], regs[2]);
        if output != 0 {
            return Ok(());
        }
        match Protection::from_register(protection).trip() {
            None => Err(Error::OutputTurnedOff),
            Some(trip) => Err(Error::ProtectionTripped(trip)),
        }
    }

    pub fn read_preset(&mut self, slot: u8) -> Result<Preset> {
        let base = slot_register(slot)?;
        let r = self.read_registers(base, 4)?;
        Ok(Preset {
            v_raw: r[0],
            i_raw: r[1],
            ovp_raw: r[2],
            ocp_raw: r[3],
        })
    }

    /// All usable slots, from one request.
    pub fn list_presets(&mut self) -> Result<Vec<(u8, Preset)>> {
        let first = slot_register(*PRESET_SLOTS.start())?;
        let count = 4 * PRESET_SLOTS.clone().count() as u16;
        let regs = self.read_registers(first, count)?;
        Ok(PRESET_SLOTS
            .zip(regs.as_chunks::<4>().0)
            .map(|(slot, r)| {
                (
                    slot,
                    Preset {
                        v_raw: r[0],
                        i_raw: r[1],
                        ovp_raw: r[2],
                        ocp_raw: r[3],
                    },
                )
            })
            .collect())
    }

    /// Stores the active voltage and current in `slot`, keeping the slot's
    /// OVP and OCP.
    pub fn save_preset(&mut self, slot: u8) -> Result<Preset> {
        let base = slot_register(slot)?;
        self.session(|dev| {
            let (v, i) = dev.setpoints()?;
            dev.write_register_verified(base, v)?;
            dev.write_register_verified(base + 1, i)?;
            dev.read_preset(slot)
        })
    }

    /// Makes `slot` active through the device's own recall, so the slot's
    /// OVP and OCP apply as they do from the front panel. The new setpoints
    /// are read back and must match the slot.
    ///
    /// This takes effect immediately, even on a live output; callers decide
    /// beforehand whether that is acceptable (see [`Device::read_preset`]).
    pub fn recall_preset(&mut self, slot: u8) -> Result<()> {
        slot_register(slot)?;
        self.session(|dev| {
            let preset = dev.read_preset(slot)?;
            dev.write_register(REG_PRESET_RECALL, u16::from(slot))?;
            let (v, i) = dev.setpoints()?;
            if v != preset.v_raw {
                return Err(Error::VerifyFailed {
                    register: REG_V_SET,
                    wrote: preset.v_raw,
                    read: v,
                });
            }
            if i != preset.i_raw {
                return Err(Error::VerifyFailed {
                    register: REG_I_SET,
                    wrote: preset.i_raw,
                    read: i,
                });
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::LinkConfig;
    use crate::mock::{Event, MockTransport};
    use crate::snapshot::Trip;

    fn device() -> Device<MockTransport> {
        Device::new(MockTransport::rk6006(), LinkConfig::default())
    }

    /// Register numbers of all 0x06 writes, in order.
    fn written(dev: &Device<MockTransport>) -> Vec<(u16, u16)> {
        dev.transport()
            .requests()
            .iter()
            .filter(|r| r[1] == 0x06)
            .map(|r| {
                (
                    u16::from_be_bytes([r[2], r[3]]),
                    u16::from_be_bytes([r[4], r[5]]),
                )
            })
            .collect()
    }

    #[test]
    fn sets_both_setpoints() {
        let mut dev = device();
        dev.set_setpoints(Some(1200), Some(1500)).unwrap();
        assert_eq!(dev.setpoints().unwrap(), (1200, 1500));
    }

    #[test]
    fn leaves_the_other_setpoint_alone() {
        let mut dev = device();
        dev.set_setpoints(Some(500), None).unwrap();
        assert_eq!(dev.setpoints().unwrap(), (500, 6100));
        assert_eq!(written(&dev), vec![(REG_V_SET, 500)]);
    }

    #[test]
    fn decreases_are_written_before_increases() {
        // 13.98 V / 6.100 A -> 20 V / 1 A: current goes down, voltage up.
        let mut dev = device();
        dev.set_setpoints(Some(2000), Some(1000)).unwrap();
        assert_eq!(written(&dev), vec![(REG_I_SET, 1000), (REG_V_SET, 2000)]);

        // 13.98 V / 6.100 A -> 5 V / 6.1 A... voltage down, current equal.
        let mut dev = device();
        dev.set_setpoints(Some(500), Some(6100)).unwrap();
        assert_eq!(written(&dev)[0], (REG_V_SET, 500));
    }

    #[test]
    fn writes_happen_under_one_lock() {
        let mut dev = device();
        dev.set_setpoints(Some(2000), Some(1000)).unwrap();
        let events = dev.transport().events();
        assert_eq!(events.iter().filter(|e| **e == Event::Lock).count(), 1);
        assert_eq!(events.last(), Some(&Event::Unlock));
    }

    #[test]
    fn hard_limits_are_enforced_by_the_library_too() {
        let mut dev = device();
        assert!(matches!(
            dev.set_setpoints(Some(6101), None),
            Err(Error::InvalidValue(_))
        ));
        assert!(matches!(
            dev.set_setpoints(None, Some(6101)),
            Err(Error::InvalidValue(_))
        ));
        assert!(written(&dev).is_empty());
        // The limits themselves (61.00 V, 6.100 A) are allowed.
        dev.set_setpoints(Some(6100), Some(6100)).unwrap();
        assert_eq!(dev.setpoints().unwrap(), (6100, 6100));
    }

    #[test]
    fn mismatch_after_write_is_reported() {
        let mut mock = MockTransport::rk6006();
        mock.clamp_register(REG_V_SET, 1000);
        let mut dev = Device::new(mock, LinkConfig::default());
        let err = dev.set_setpoints(Some(1500), None).unwrap_err();
        assert!(matches!(
            err,
            Error::VerifyFailed {
                register: REG_V_SET,
                wrote: 1500,
                read: 1000
            }
        ));
    }

    #[test]
    fn output_switches_and_is_idempotent() {
        let mut dev = device();
        dev.set_output(true).unwrap();
        assert_eq!(dev.transport().reg(REG_OUTPUT), 1);
        dev.set_output(true).unwrap();
        dev.set_output(false).unwrap();
        assert_eq!(dev.transport().reg(REG_OUTPUT), 0);
    }

    #[test]
    fn output_on_clears_a_latched_protection() {
        let mut mock = MockTransport::rk6006();
        mock.set_reg(REG_PROTECTION, 2);
        let mut dev = Device::new(mock, LinkConfig::default());
        dev.set_output(true).unwrap();
        dev.confirm_output_on(Duration::ZERO).unwrap();
        assert_eq!(dev.transport().reg(REG_PROTECTION), 0);
    }

    #[test]
    fn confirm_reports_a_trip_after_the_read_back() {
        for (code, expected) in [(1, Trip::Ovp), (2, Trip::Ocp)] {
            let mut mock = MockTransport::rk6006();
            mock.off_after_enable = Some(code);
            let mut dev = Device::new(mock, LinkConfig::default());
            dev.set_output(true).unwrap();
            let err = dev.confirm_output_on(Duration::ZERO).unwrap_err();
            assert!(
                matches!(err, Error::ProtectionTripped(p) if p == expected),
                "{err}"
            );
            assert_eq!(dev.transport().reg(REG_OUTPUT), 0);
        }
    }

    #[test]
    fn confirm_reports_an_output_turned_off_otherwise() {
        let mut mock = MockTransport::rk6006();
        mock.off_after_enable = Some(0);
        let mut dev = Device::new(mock, LinkConfig::default());
        dev.set_output(true).unwrap();
        let err = dev.confirm_output_on(Duration::ZERO).unwrap_err();
        assert!(matches!(err, Error::OutputTurnedOff), "{err}");
    }

    #[test]
    fn a_corrupted_read_back_does_not_move_the_simulated_trip() {
        let mut mock = MockTransport::rk6006();
        mock.off_after_enable = Some(1);
        let mut dev = Device::new(mock, LinkConfig::default());
        // The write's echo is fine; corrupt the read-back once. The retry is
        // the read that counts, so the enable still verifies.
        dev.write_register(REG_OUTPUT, 1).unwrap();
        dev.transport_mut().inject(crate::mock::Fault::CorruptCrc);
        assert_eq!(dev.read_registers(REG_OUTPUT, 1).unwrap(), vec![1]);
        let err = dev.confirm_output_on(Duration::ZERO).unwrap_err();
        assert!(matches!(err, Error::ProtectionTripped(Trip::Ovp)), "{err}");
    }

    #[test]
    fn the_simulated_trip_fires_once() {
        let mut mock = MockTransport::rk6006();
        mock.off_after_enable = Some(1);
        let mut dev = Device::new(mock, LinkConfig::default());
        dev.set_output(true).unwrap();
        assert!(dev.confirm_output_on(Duration::ZERO).is_err());
        dev.set_output(true).unwrap();
        dev.confirm_output_on(Duration::ZERO).unwrap();
        assert_eq!(dev.transport().reg(REG_OUTPUT), 1);
    }

    #[test]
    fn reading_the_last_register_does_not_overflow() {
        let mut dev = device();
        assert_eq!(dev.read_registers(u16::MAX, 1).unwrap(), vec![0]);
    }

    #[test]
    fn enable_reports_a_trip_before_the_read_back() {
        let mut mock = MockTransport::rk6006();
        mock.off_after_enable = Some(2);
        mock.off_after_reads = 0;
        let mut dev = Device::new(mock, LinkConfig::default());
        let err = dev.set_output(true).unwrap_err();
        assert!(matches!(err, Error::ProtectionTripped(Trip::Ocp)), "{err}");
    }

    #[test]
    fn enable_not_sticking_without_a_trip_is_a_verify_failure() {
        let mut mock = MockTransport::rk6006();
        mock.off_after_enable = Some(0);
        mock.off_after_reads = 0;
        let mut dev = Device::new(mock, LinkConfig::default());
        let err = dev.set_output(true).unwrap_err();
        assert!(matches!(
            err,
            Error::VerifyFailed {
                register: REG_OUTPUT,
                wrote: 1,
                read: 0
            }
        ));
    }

    #[test]
    fn preset_save_keeps_ovp_and_ocp() {
        let mut mock = MockTransport::rk6006();
        mock.load(PRESET_BASE + 12, &[100, 200, 7000, 7100]); // slot 3
        let mut dev = Device::new(mock, LinkConfig::default());
        let p = dev.save_preset(3).unwrap();
        assert_eq!(
            p,
            Preset {
                v_raw: 1398,
                i_raw: 6100,
                ovp_raw: 7000,
                ocp_raw: 7100
            }
        );
    }

    #[test]
    fn preset_listing_covers_slots_1_to_9_in_one_request() {
        let mut mock = MockTransport::rk6006();
        mock.load(PRESET_BASE + 4, &[330, 200, 0, 0]);
        mock.load(PRESET_BASE + 36, &[1200, 500, 0, 0]);
        let mut dev = Device::new(mock, LinkConfig::default());
        let list = dev.list_presets().unwrap();
        assert_eq!(list.len(), 9);
        assert_eq!(list[0].0, 1);
        assert_eq!(list[0].1.v_raw, 330);
        assert_eq!(list[8].0, 9);
        assert_eq!(list[8].1.v_raw, 1200);
        assert_eq!(dev.transport().requests().len(), 1);
    }

    #[test]
    fn preset_recall_applies_the_slot() {
        let mut mock = MockTransport::rk6006();
        mock.load(PRESET_BASE + 8, &[330, 200, 0, 0]); // slot 2
        let mut dev = Device::new(mock, LinkConfig::default());
        dev.recall_preset(2).unwrap();
        assert_eq!(dev.setpoints().unwrap(), (330, 200));
    }

    #[test]
    fn preset_recall_that_did_not_apply_is_an_error() {
        let mut mock = MockTransport::rk6006();
        mock.load(PRESET_BASE + 8, &[330, 200, 0, 0]);
        mock.emulate_recall = false;
        let mut dev = Device::new(mock, LinkConfig::default());
        assert!(matches!(
            dev.recall_preset(2),
            Err(Error::VerifyFailed { .. })
        ));
    }

    #[test]
    fn invalid_slots_send_nothing() {
        let mut dev = device();
        for slot in [0u8, 10] {
            assert!(matches!(dev.read_preset(slot), Err(Error::InvalidValue(_))));
            assert!(matches!(dev.save_preset(slot), Err(Error::InvalidValue(_))));
            assert!(matches!(
                dev.recall_preset(slot),
                Err(Error::InvalidValue(_))
            ));
        }
        assert!(dev.transport().requests().is_empty());
    }
}
