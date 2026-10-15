use riden::{Device, Transport};
use serde_json::json;

use crate::error::{AppError, AppResult, Kind};

/// `raw read`: no model identification, so it works on unknown devices.
pub fn read<T: Transport>(
    dev: &mut Device<T>,
    register: u16,
    count: u16,
    json_out: bool,
) -> AppResult<()> {
    let values = dev.read_registers(register, count)?;
    if json_out {
        let regs: Vec<_> = values
            .iter()
            .enumerate()
            .map(|(i, v)| json!({ "register": register + i as u16, "value": v }))
            .collect();
        println!("{}", json!({ "registers": regs }));
    } else {
        for (i, v) in values.iter().enumerate() {
            println!("reg {:3} = {v:5}  (0x{v:04x})", register + i as u16);
        }
    }
    Ok(())
}

/// Checked before the port is opened, so mistakes are reported as usage
/// errors even when no device is connected.
pub fn check_read_args(count: u16) -> AppResult<()> {
    if (1..=riden::rtu::MAX_READ_COUNT).contains(&count) {
        Ok(())
    } else {
        Err(AppError::usage(format!(
            "count must be between 1 and {}, got {count}",
            riden::rtu::MAX_READ_COUNT
        )))
    }
}

pub fn check_write_allowed(force: bool) -> AppResult<()> {
    if force {
        Ok(())
    } else {
        Err(AppError::new(
            Kind::SafetyRefused,
            "raw write bypasses all safety limits; use --force to write anyway",
        ))
    }
}

/// `raw write`: one register, verified by reading it back.
pub fn write<T: Transport>(
    dev: &mut Device<T>,
    register: u16,
    value: u16,
    json_out: bool,
) -> AppResult<()> {
    dev.write_register_verified(register, value)?;
    if json_out {
        println!("{}", json!({ "register": register, "value": value }));
    } else {
        println!("reg {register:3} = {value:5}  (0x{value:04x})  written and verified");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use riden::mock::MockTransport;
    use riden::LinkConfig;

    #[test]
    fn count_bounds() {
        assert!(check_read_args(0).is_err());
        assert!(check_read_args(1).is_ok());
        assert!(check_read_args(125).is_ok());
        assert_eq!(check_read_args(126).unwrap_err().kind, Kind::Usage);
    }

    #[test]
    fn raw_write_needs_force() {
        let e = check_write_allowed(false).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert!(check_write_allowed(true).is_ok());
    }

    #[test]
    fn raw_write_is_verified() {
        let mut mock = MockTransport::rk6006();
        mock.clamp_register(8, 100);
        let mut dev = Device::new(mock, LinkConfig::default());
        write(&mut dev, 9, 500, true).unwrap();
        let e = write(&mut dev, 8, 500, true).unwrap_err();
        assert_eq!(e.kind, Kind::VerifyFailed);
    }
}
