//! How readings are named and formatted, shared by `status` and `watch`.

use riden::{Mode, Protection, Snapshot};
use serde_json::{json, Value};

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::ConstantVoltage => "cv",
        Mode::ConstantCurrent => "cc",
        Mode::Other(_) => "unknown",
    }
}

pub fn protection_name(p: Protection) -> &'static str {
    match p {
        Protection::None => "none",
        Protection::Ovp => "ovp",
        Protection::Ocp => "ocp",
        Protection::Other(_) => "unknown",
    }
}

pub fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// The readings that change while the supply runs, as JSON.
pub fn readings_json(s: &Snapshot) -> Value {
    json!({
        "voltage_out": s.v_out,
        "current_out": s.i_out,
        "power_out": s.p_out,
        "mode": mode_name(s.mode),
        "output": s.output_on,
        "protection": protection_name(s.protection),
        "ah": s.ah,
        "wh": s.wh,
    })
}
