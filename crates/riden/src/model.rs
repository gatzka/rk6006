use crate::error::{Error, Result};

/// Static properties of a supported device model.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    /// Value of register 0.
    pub id: u16,
    pub name: &'static str,
    /// Register units per volt / amp / watt.
    pub v_scale: u32,
    pub i_scale: u32,
    pub p_scale: u32,
    /// Hard limits of the setpoints, in register units.
    pub v_max_raw: u16,
    pub i_max_raw: u16,
}

/// Models this crate has been checked against.
pub const MODELS: &[Model] = &[Model {
    id: 60066,
    name: "RK6006",
    v_scale: 100,
    i_scale: 1000,
    p_scale: 100,
    v_max_raw: 6100,
    i_max_raw: 6100,
}];

impl Model {
    pub fn lookup(id: u16) -> Result<&'static Model> {
        MODELS
            .iter()
            .find(|m| m.id == id)
            .ok_or(Error::UnsupportedModel(id))
    }

    pub fn voltage_to_raw(&self, volts: f64) -> Result<u16> {
        to_raw("voltage", volts, self.v_scale)
    }

    pub fn current_to_raw(&self, amps: f64) -> Result<u16> {
        to_raw("current", amps, self.i_scale)
    }

    pub fn raw_to_volts(&self, raw: u32) -> f64 {
        f64::from(raw) / f64::from(self.v_scale)
    }

    pub fn raw_to_amps(&self, raw: u32) -> f64 {
        f64::from(raw) / f64::from(self.i_scale)
    }

    pub fn raw_to_watts(&self, raw: u32) -> f64 {
        f64::from(raw) / f64::from(self.p_scale)
    }
}

/// Rounds to the nearest register unit; the caller compares limits on the
/// integer afterwards, never on the float.
fn to_raw(what: &str, value: f64, scale: u32) -> Result<u16> {
    if !value.is_finite() || value < 0.0 {
        return Err(Error::InvalidValue(format!(
            "{what} {value} is not a non-negative number"
        )));
    }
    let raw = (value * f64::from(scale)).round();
    u16::try_from(raw as u64)
        .map_err(|_| Error::InvalidValue(format!("{what} {value} is out of range")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_known_and_unknown() {
        assert_eq!(Model::lookup(60066).unwrap().name, "RK6006");
        assert!(matches!(
            Model::lookup(60062),
            Err(Error::UnsupportedModel(60062))
        ));
    }

    #[test]
    fn conversion_rounds_to_device_resolution() {
        let m = Model::lookup(60066).unwrap();
        assert_eq!(m.voltage_to_raw(3.3049).unwrap(), 330);
        assert_eq!(m.voltage_to_raw(3.305).unwrap(), 331);
        assert_eq!(m.current_to_raw(1.5).unwrap(), 1500);
        assert_eq!(m.voltage_to_raw(13.98).unwrap(), 1398);
    }

    #[test]
    fn conversion_rejects_bad_input() {
        let m = Model::lookup(60066).unwrap();
        assert!(m.voltage_to_raw(-1.0).is_err());
        assert!(m.voltage_to_raw(f64::NAN).is_err());
        assert!(m.voltage_to_raw(1e9).is_err());
    }
}
