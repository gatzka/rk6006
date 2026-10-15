//! The device commands. Each returns what to print, so the logic can be
//! tested against a mock device without touching stdout.

use std::time::Duration;

use riden::{Device, Model, Snapshot, Transport};
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::limits::{self, Change, Limits, Source, State};
use crate::view::{mode_name, on_off};

#[derive(Debug)]
pub struct Output {
    pub human: String,
    pub json: Value,
}

/// Limit settings and the override flag, as collected from flags, the
/// environment and the config file.
pub struct Settings {
    pub max_voltage: Option<(f64, Source)>,
    pub max_current: Option<(f64, Source)>,
    pub force: bool,
}

impl Settings {
    fn limits(&self, model: &Model) -> AppResult<Limits> {
        limits::resolve(model, self.max_voltage, self.max_current)
    }
}

fn state(s: &Snapshot) -> State {
    State {
        v_set_raw: s.v_set_raw,
        i_set_raw: s.i_set_raw,
        output_on: s.output_on,
    }
}

fn volts(v: f64) -> String {
    format!("{v:.2} V")
}

fn amps(a: f64) -> String {
    format!("{a:.3} A")
}

// --- info -------------------------------------------------------------------

pub fn info<T: Transport>(
    dev: &mut Device<T>,
    port: &str,
    settings: &Settings,
) -> AppResult<Output> {
    let info = dev.info()?;
    let limits = settings.limits(info.model)?;
    let link = dev.config().clone();
    let (v_max, i_max) = (
        info.model.raw_to_volts(limits.voltage.raw.into()),
        info.model.raw_to_amps(limits.current.raw.into()),
    );
    let human = format!(
        "Model          {} (id {})\nSerial         {}\nFirmware       {}\n\
         Port           {} ({} baud, address {})\n\
         Voltage limit  {} (from {})\nCurrent limit  {} (from {})",
        info.model.name,
        info.model.id,
        info.serial,
        info.firmware(),
        port,
        link.baud,
        link.address,
        volts(v_max),
        limits.voltage.source.describe(),
        amps(i_max),
        limits.current.source.describe(),
    );
    let json = json!({
        "model": info.model.name,
        "model_id": info.model.id,
        "serial": info.serial,
        "firmware": info.firmware(),
        "port": port,
        "baud": link.baud,
        "address": link.address,
        "limits": {
            "voltage": { "value": v_max, "source": limits.voltage.source.name() },
            "current": { "value": i_max, "source": limits.current.source.name() },
        },
    });
    Ok(Output { human, json })
}

// --- status -----------------------------------------------------------------

pub fn status<T: Transport>(dev: &mut Device<T>) -> AppResult<Output> {
    let s = dev.snapshot()?;
    let ext = s
        .ext_temp_c
        .map_or("not connected".to_string(), |t| format!("{t} C"));
    let human = format!(
        "Setpoint     {}  {}\nOutput       {}  {}  {:.2} W  ({}, {})\nInput        {}\n\
         Protection   {}\nKeypad       {}\nTemperature  internal {} C, external {}\n\
         Energy       {:.3} Ah  {:.3} Wh",
        volts(s.v_set),
        amps(s.i_set),
        volts(s.v_out),
        amps(s.i_out),
        s.p_out,
        on_off(s.output_on),
        mode_name(s.mode).to_uppercase(),
        volts(s.v_in),
        s.protection.name(),
        if s.keypad_locked {
            "locked"
        } else {
            "unlocked"
        },
        s.int_temp_c,
        ext,
        s.ah,
        s.wh,
    );
    let json = json!({
        "voltage_set": s.v_set,
        "current_set": s.i_set,
        "voltage_out": s.v_out,
        "current_out": s.i_out,
        "power_out": s.p_out,
        "voltage_in": s.v_in,
        "mode": mode_name(s.mode),
        "output": s.output_on,
        "protection": s.protection.name(),
        "keypad_locked": s.keypad_locked,
        "temperature_internal_c": s.int_temp_c,
        "temperature_external_c": s.ext_temp_c,
        "ah": s.ah,
        "wh": s.wh,
    });
    Ok(Output { human, json })
}

// --- set --------------------------------------------------------------------

/// Argument checks that need no device, so they are reported as usage
/// errors even when nothing is connected.
pub fn check_set_args(voltage: Option<f64>, current: Option<f64>) -> AppResult<()> {
    if voltage.is_none() && current.is_none() {
        return Err(AppError::usage(
            "nothing to set: give --voltage and/or --current",
        ));
    }
    for (name, value) in [("voltage", voltage), ("current", current)] {
        if let Some(v) = value.filter(|v| !v.is_finite() || *v < 0.0) {
            return Err(AppError::usage(format!(
                "{name} {v} is not a non-negative number"
            )));
        }
    }
    Ok(())
}

fn setpoint_output<T: Transport>(dev: &mut Device<T>, model: &Model) -> AppResult<Output> {
    let (v, i) = dev.setpoints()?;
    Ok(setpoint_text(
        model.raw_to_volts(v.into()),
        model.raw_to_amps(i.into()),
    ))
}

fn setpoint_text(v: f64, i: f64) -> Output {
    Output {
        human: format!(
            "voltage setpoint {}\ncurrent setpoint {}",
            volts(v),
            amps(i)
        ),
        json: json!({ "voltage_set": v, "current_set": i }),
    }
}

pub fn set<T: Transport>(
    dev: &mut Device<T>,
    settings: &Settings,
    voltage: Option<f64>,
    current: Option<f64>,
    settle: Duration,
) -> AppResult<Output> {
    check_set_args(voltage, current)?;
    // Read state, check, write and read back under one lock.
    let (model, needs_check) = dev.session(|d| {
        let snap = d.snapshot()?;
        let model = snap.model;
        let guard = (|| -> AppResult<bool> {
            let change = Change {
                v_raw: voltage.map(|v| model.voltage_to_raw(v)).transpose()?,
                i_raw: current.map(|i| model.current_to_raw(i)).transpose()?,
            };
            let limits = settings.limits(model)?;
            limits::check_change(model, &limits, &state(&snap), &change, settings.force)?;
            change_to_write(d, &change)?;
            // Only raising V or I can make a protection trip; lowering cannot.
            Ok(snap.output_on
                && (change.v_raw.is_some_and(|v| v > snap.v_set_raw)
                    || change.i_raw.is_some_and(|i| i > snap.i_set_raw)))
        })();
        Ok(guard.map(|check| (model, check)))
    })??;
    finish_live_change(
        dev,
        model,
        needs_check,
        settle,
        "the setpoints were written",
    )
}

/// Reads the setpoints back and, when the change was made on a live output
/// and could trip a protection, checks that the output is still on.
fn finish_live_change<T: Transport>(
    dev: &mut Device<T>,
    model: &Model,
    needs_check: bool,
    settle: Duration,
    done: &str,
) -> AppResult<Output> {
    let out = setpoint_output(dev, model)?;
    if needs_check {
        let what = format!("{done} ({})", out.human.replace('\n', ", "));
        dev.confirm_output_on(settle)
            .map_err(|e| after_check_error(e, &what, true))?;
    }
    Ok(out)
}

fn change_to_write<T: Transport>(dev: &mut Device<T>, c: &Change) -> riden::Result<()> {
    dev.set_setpoints(c.v_raw, c.i_raw)
}

// --- on / off ---------------------------------------------------------------

/// How long `on`, a raising `set` and `preset recall` wait before checking
/// that OVP or OCP has not turned the output off again. On hardware, trips
/// came within 150-300 ms of the enable's read-back.
pub const CHECK_SETTLE: Duration = Duration::from_millis(500);

pub fn on<T: Transport>(
    dev: &mut Device<T>,
    settings: &Settings,
    settle: Duration,
) -> AppResult<Output> {
    let was_on = dev.session(|d| {
        let snap = d.snapshot()?;
        let guard = settings
            .limits(snap.model)
            .and_then(|l| limits::check_enable(snap.model, &l, &state(&snap), settings.force));
        match guard {
            Ok(()) if snap.output_on => Ok(Ok(true)),
            Ok(()) => d.set_output(true).map(|()| Ok(false)),
            Err(e) => Ok(Err(e)),
        }
    })??;
    if !was_on {
        dev.confirm_output_on(settle)
            .map_err(|e| after_check_error(e, "the output was turned on", false))?;
    }
    Ok(output_state(true))
}

/// A failed check after a write. `what` says what was done. A trip or an
/// output turned off already implies it for `on`, but not for a `set` or
/// recall, so those (`say_when_off`) name it too. When the check itself could
/// not be made (busy port, no answer), a script must not take the error for
/// "nothing was written".
fn after_check_error(err: riden::Error, what: &str, say_when_off: bool) -> AppError {
    let unknown = !matches!(
        err,
        riden::Error::ProtectionTripped(_) | riden::Error::OutputTurnedOff
    );
    let mut app = AppError::from(err);
    if unknown {
        app.message.push_str(&format!(
            "; {what}, but whether the output is still on could not be read"
        ));
    } else if say_when_off {
        app.message.push_str(&format!("; {what}"));
    }
    app
}

pub fn off<T: Transport>(dev: &mut Device<T>) -> AppResult<Output> {
    dev.set_output(false)?;
    Ok(output_state(false))
}

fn output_state(on: bool) -> Output {
    Output {
        human: format!("output {}", on_off(on)),
        json: json!({ "output": on }),
    }
}

// --- presets ----------------------------------------------------------------

fn preset_json(model: &Model, slot: u8, p: &riden::Preset) -> Value {
    json!({
        "slot": slot,
        "voltage": model.raw_to_volts(p.v_raw.into()),
        "current": model.raw_to_amps(p.i_raw.into()),
        "ovp": model.raw_to_volts(p.ovp_raw.into()),
        "ocp": model.raw_to_amps(p.ocp_raw.into()),
    })
}

fn preset_line(model: &Model, slot: u8, p: &riden::Preset) -> String {
    format!(
        "M{slot}  {}  {}  OVP {}  OCP {}",
        volts(model.raw_to_volts(p.v_raw.into())),
        amps(model.raw_to_amps(p.i_raw.into())),
        volts(model.raw_to_volts(p.ovp_raw.into())),
        amps(model.raw_to_amps(p.ocp_raw.into())),
    )
}

pub fn preset_list<T: Transport>(dev: &mut Device<T>) -> AppResult<Output> {
    let model = dev.identify()?;
    let list = dev.list_presets()?;
    Ok(Output {
        human: list
            .iter()
            .map(|(slot, p)| preset_line(model, *slot, p))
            .collect::<Vec<_>>()
            .join("\n"),
        json: json!({
            "presets": list.iter().map(|(s, p)| preset_json(model, *s, p)).collect::<Vec<_>>()
        }),
    })
}

pub fn preset_save<T: Transport>(dev: &mut Device<T>, slot: u8) -> AppResult<Output> {
    let model = dev.identify()?;
    let p = dev.save_preset(slot)?;
    Ok(Output {
        human: format!("saved {}", preset_line(model, slot, &p)),
        json: preset_json(model, slot, &p),
    })
}

pub fn preset_recall<T: Transport>(
    dev: &mut Device<T>,
    settings: &Settings,
    slot: u8,
) -> AppResult<Output> {
    dev.session(|d| {
        let snap = d.snapshot()?;
        let preset = d.read_preset(slot)?;
        let change = Change {
            v_raw: Some(preset.v_raw),
            i_raw: Some(preset.i_raw),
        };
        let guard = settings.limits(snap.model).and_then(|l| {
            limits::check_change(snap.model, &l, &state(&snap), &change, settings.force)
        });
        if let Err(e) = guard {
            return Ok(Err(e));
        }
        d.recall_preset(slot)?;
        // One read for the setpoints and the output state, so they belong to
        // the same moment. The recall is done; a failure here must say so.
        let after = match d.snapshot() {
            Ok(after) => after,
            Err(e) => {
                let what = format!("preset M{slot} was recalled");
                return Ok(Err(after_check_error(e, &what, false)));
            }
        };
        let mut out = setpoint_text(after.v_set, after.i_set);
        if snap.output_on {
            // The device switches the output off on every recall (seen on
            // hardware); there is no trip to wait for. Say what it did, as read.
            if !after.output_on {
                out.human.push_str("\nthe device turned the output off");
            }
            out.json["output"] = json!(after.output_on);
        }
        Ok(Ok(out))
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Kind;
    use riden::mock::MockTransport;
    use riden::{LinkConfig, PRESET_BASE, REG_I_SET, REG_OUTPUT, REG_PROTECTION, REG_V_SET};

    fn dev() -> Device<MockTransport> {
        Device::new(MockTransport::rk6006(), LinkConfig::default())
    }

    fn settings() -> Settings {
        Settings {
            max_voltage: None,
            max_current: None,
            force: false,
        }
    }

    fn limited(max_v: f64) -> Settings {
        Settings {
            max_voltage: Some((max_v, Source::ConfigFile)),
            max_current: None,
            force: false,
        }
    }

    fn writes(d: &Device<MockTransport>) -> usize {
        d.transport()
            .requests()
            .iter()
            .filter(|r| r[1] == 0x06)
            .count()
    }

    // --- info / status ------------------------------------------------------

    #[test]
    fn info_reports_identity_and_limits() {
        let out = info(&mut dev(), "/dev/ttyUSB0", &limited(12.0)).unwrap();
        assert_eq!(out.json["model"], "RK6006");
        assert_eq!(out.json["model_id"], 60066);
        assert_eq!(out.json["serial"], 15123);
        assert_eq!(out.json["firmware"], "1.09");
        assert_eq!(out.json["limits"]["voltage"]["value"], 12.0);
        assert_eq!(out.json["limits"]["voltage"]["source"], "config");
        assert_eq!(out.json["limits"]["current"]["value"], 6.1);
        assert_eq!(out.json["limits"]["current"]["source"], "hard");
        assert!(out.human.contains("RK6006") && out.human.contains("config file"));
    }

    #[test]
    fn status_output_off() {
        let out = status(&mut dev()).unwrap();
        assert_eq!(out.json["voltage_set"], 13.98);
        assert_eq!(out.json["current_set"], 6.1);
        assert_eq!(out.json["output"], false);
        assert_eq!(out.json["voltage_out"], 0.0);
        assert_eq!(out.json["current_out"], 0.0);
        assert_eq!(out.json["power_out"], 0.0);
        assert!(out.human.contains("13.98 V") && out.human.contains("6.100 A"));
    }

    #[test]
    fn status_shows_absent_probe_as_null() {
        let out = status(&mut dev()).unwrap();
        assert!(out.json["temperature_external_c"].is_null());
        assert!(out.human.contains("not connected"));
    }

    // --- set ------------------------------------------------------------------

    #[test]
    fn set_accepts_the_hard_limit_itself() {
        let mut d = dev();
        set(&mut d, &settings(), Some(61.0), Some(6.1), Duration::ZERO).unwrap();
        assert_eq!(d.transport().reg(REG_V_SET), 6100);
        assert_eq!(d.transport().reg(REG_I_SET), 6100);
        let forced = Settings {
            force: true,
            ..settings()
        };
        let e = set(&mut d, &forced, Some(61.01), None, Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert!(e.message.contains("61.00 V"), "{}", e.message);
    }

    #[test]
    fn set_both() {
        let mut d = dev();
        let out = set(&mut d, &settings(), Some(12.0), Some(1.5), Duration::ZERO).unwrap();
        assert_eq!(out.json["voltage_set"], 12.0);
        assert_eq!(out.json["current_set"], 1.5);
        assert_eq!(d.transport().reg(REG_V_SET), 1200);
        assert_eq!(d.transport().reg(REG_I_SET), 1500);
    }

    #[test]
    fn set_voltage_only_keeps_current() {
        let mut d = dev();
        let out = set(&mut d, &settings(), Some(5.0), None, Duration::ZERO).unwrap();
        assert_eq!(out.json["voltage_set"], 5.0);
        assert_eq!(out.json["current_set"], 6.1);
    }

    #[test]
    fn set_rounds_to_device_resolution() {
        let out = set(&mut dev(), &settings(), Some(3.3049), None, Duration::ZERO).unwrap();
        assert_eq!(out.json["voltage_set"], 3.3);
    }

    #[test]
    fn set_with_nothing_or_negative_is_a_usage_error() {
        let mut d = dev();
        assert_eq!(
            set(&mut d, &settings(), None, None, Duration::ZERO)
                .unwrap_err()
                .kind,
            Kind::Usage
        );
        assert_eq!(
            set(&mut d, &settings(), Some(-1.0), None, Duration::ZERO)
                .unwrap_err()
                .kind,
            Kind::Usage
        );
        assert_eq!(writes(&d), 0);
    }

    #[test]
    fn set_over_soft_limit_is_refused_without_writing() {
        let mut d = dev();
        let e = set(&mut d, &limited(12.0), Some(15.0), None, Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert_eq!(writes(&d), 0);
        assert_eq!(d.transport().reg(REG_V_SET), 1398);
    }

    #[test]
    fn set_over_soft_limit_with_force() {
        let mut s = limited(12.0);
        s.force = true;
        let out = set(&mut dev(), &s, Some(15.0), None, Duration::ZERO).unwrap();
        assert_eq!(out.json["voltage_set"], 15.0);
    }

    #[test]
    fn set_is_all_or_nothing() {
        let mut d = dev();
        let e = set(&mut d, &settings(), Some(5.0), Some(9.0), Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert_eq!(writes(&d), 0);
        assert_eq!(d.transport().reg(REG_V_SET), 1398);
    }

    #[test]
    fn set_refuses_raising_a_live_output() {
        let mut mock = MockTransport::rk6006();
        mock.set_reg(REG_OUTPUT, 1);
        mock.set_reg(REG_V_SET, 500);
        let mut d = Device::new(mock, LinkConfig::default());
        let e = set(&mut d, &settings(), Some(6.0), None, Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        // Lowering and current changes are fine.
        set(&mut d, &settings(), Some(3.3), Some(2.0), Duration::ZERO).unwrap();
        assert_eq!(d.transport().reg(REG_V_SET), 330);
    }

    #[test]
    fn set_reports_the_value_read_back() {
        let mut mock = MockTransport::rk6006();
        mock.clamp_register(REG_V_SET, 1000);
        let mut d = Device::new(mock, LinkConfig::default());
        let e = set(&mut d, &settings(), Some(15.0), None, Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::VerifyFailed);
    }

    #[test]
    fn set_checks_and_writes_under_one_lock() {
        let mut d = dev();
        set(&mut d, &settings(), Some(5.0), Some(1.0), Duration::ZERO).unwrap();
        let locks = d
            .transport()
            .events()
            .iter()
            .filter(|e| **e == riden::mock::Event::Lock)
            .count();
        // One for the guarded sequence; the final read-back for the output
        // is its own request.
        assert_eq!(locks, 2);
    }

    // --- on / off -------------------------------------------------------------

    #[test]
    fn on_and_off() {
        let mut d = dev();
        let out = on(&mut d, &settings(), Duration::ZERO).unwrap();
        assert_eq!(out.json["output"], true);
        assert_eq!(d.transport().reg(REG_OUTPUT), 1);
        assert_eq!(off(&mut d).unwrap().json["output"], false);
        assert_eq!(d.transport().reg(REG_OUTPUT), 0);
    }

    #[test]
    fn on_clears_a_protection_left_from_an_earlier_trip() {
        let mut mock = MockTransport::rk6006();
        mock.set_reg(REG_PROTECTION, 1);
        let mut d = Device::new(mock, LinkConfig::default());
        on(&mut d, &settings(), Duration::ZERO).unwrap();
        assert_eq!(d.transport().reg(REG_PROTECTION), 0);
    }

    #[test]
    fn on_reports_a_protection_trip() {
        // Tripping after the enable's read-back, and before it.
        for reads in [1, 0] {
            for (code, name) in [(1, "OVP"), (2, "OCP")] {
                let mut mock = MockTransport::rk6006();
                mock.off_after_enable = Some(code);
                mock.off_after_reads = reads;
                let mut d = Device::new(mock, LinkConfig::default());
                let e = on(&mut d, &settings(), Duration::ZERO).unwrap_err();
                assert_eq!(e.kind, Kind::ProtectionTripped);
                assert_eq!(e.kind.exit_code(), 9);
                assert!(e.message.contains(name), "{}", e.message);
                assert!(e.message.contains("output turned itself off"));
            }
        }
    }

    #[test]
    fn on_reports_an_output_turned_off_without_protection() {
        let mut mock = MockTransport::rk6006();
        mock.off_after_enable = Some(0);
        let mut d = Device::new(mock, LinkConfig::default());
        let e = on(&mut d, &settings(), Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::VerifyFailed);
        assert!(e.message.contains("turned off again"), "{}", e.message);
    }

    #[test]
    fn a_failed_check_after_the_enable_says_the_output_was_turned_on() {
        let e = after_check_error(riden::Error::NoResponse, "the output was turned on", false);
        assert_eq!(e.kind, Kind::NoResponse);
        assert!(e.message.contains("output was turned on"), "{}", e.message);
        let e = after_check_error(
            riden::Error::ProtectionTripped(riden::Trip::Ovp),
            "the output was turned on",
            false,
        );
        assert!(!e.message.contains("output was turned on"), "{}", e.message);
    }

    // --- checks after changes on a live output ---------------------------------

    /// A live output at 5.00 V / 0.100 A.
    fn live() -> MockTransport {
        let mut mock = MockTransport::rk6006();
        mock.set_reg(REG_V_SET, 500);
        mock.set_reg(REG_I_SET, 100);
        mock.set_reg(REG_OUTPUT, 1);
        mock
    }

    fn tripping(code: u16) -> MockTransport {
        let mut mock = live();
        mock.off_after_enable = Some(code);
        mock.off_after_reads = 0;
        mock
    }

    #[test]
    fn a_raise_that_keeps_the_output_on_succeeds() {
        let mut d = Device::new(live(), LinkConfig::default());
        let out = set(&mut d, &settings(), None, Some(0.2), Duration::ZERO).unwrap();
        assert_eq!(out.json["current_set"], 0.2);
    }

    #[test]
    fn a_raise_that_trips_ocp_is_reported_with_the_written_setpoints() {
        let mut d = Device::new(tripping(2), LinkConfig::default());
        let e = set(&mut d, &settings(), None, Some(0.25), Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::ProtectionTripped);
        assert!(e.message.contains("OCP"), "{}", e.message);
        assert!(
            e.message.contains("setpoints were written") && e.message.contains("0.250 A"),
            "{}",
            e.message
        );
        assert_eq!(d.transport().reg(REG_I_SET), 250);
        assert_eq!(d.transport().reg(REG_OUTPUT), 0);
    }

    #[test]
    fn a_raise_that_finds_the_output_off_without_protection_exits_8() {
        let mut d = Device::new(tripping(0), LinkConfig::default());
        let e = set(&mut d, &settings(), None, Some(0.2), Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::VerifyFailed);
        assert!(
            e.message.contains("setpoints were written"),
            "{}",
            e.message
        );
    }

    #[test]
    fn lowering_and_changes_while_off_do_not_wait() {
        // A trip is armed and the wait is 5 s: neither a lowering on a live
        // output nor a raise while off may wait or notice it.
        let start = std::time::Instant::now();
        let mut d = Device::new(tripping(2), LinkConfig::default());
        set(&mut d, &settings(), Some(3.3), None, Duration::from_secs(5)).unwrap();
        let mut mock = tripping(2);
        mock.set_reg(REG_OUTPUT, 0);
        let mut d = Device::new(mock, LinkConfig::default());
        set(
            &mut d,
            &settings(),
            Some(12.0),
            None,
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_recall_on_a_live_output_says_the_device_turned_it_off() {
        let mut mock = live();
        mock.load(PRESET_BASE + 12, &[300, 100, 6200, 50]); // slot 3: 3.00 V
        let mut d = Device::new(mock, LinkConfig::default());
        let out = preset_recall(&mut d, &settings(), 3).unwrap();
        assert_eq!(out.json["voltage_set"], 3.0);
        assert_eq!(out.json["output"], false);
        assert!(out.human.contains("turned the output off"), "{}", out.human);
        assert_eq!(d.transport().reg(REG_OUTPUT), 0);
    }

    #[test]
    fn a_recall_while_off_does_not_mention_the_output() {
        let mut mock = live();
        mock.set_reg(REG_OUTPUT, 0);
        mock.load(PRESET_BASE + 12, &[300, 100, 6200, 50]);
        let mut d = Device::new(mock, LinkConfig::default());
        let out = preset_recall(&mut d, &settings(), 3).unwrap();
        assert!(out.json.get("output").is_none());
        assert!(!out.human.contains("output"), "{}", out.human);
    }

    #[test]
    fn a_failed_read_after_a_recall_says_the_preset_was_recalled() {
        let e = after_check_error(riden::Error::NoResponse, "preset M3 was recalled", false);
        assert_eq!(e.kind, Kind::NoResponse);
        assert!(
            e.message.contains("preset M3 was recalled"),
            "{}",
            e.message
        );
    }

    #[test]
    fn on_refused_on_a_live_output_says_it_is_on() {
        let mut mock = MockTransport::rk6006(); // 13.98 V set
        mock.set_reg(REG_OUTPUT, 1);
        let mut d = Device::new(mock, LinkConfig::default());
        let e = on(&mut d, &limited(12.0), Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert!(e.message.contains("already on"), "{}", e.message);
        assert_eq!(writes(&d), 0);
    }

    #[test]
    fn on_while_already_on_neither_writes_nor_waits() {
        let mut mock = MockTransport::rk6006();
        mock.set_reg(REG_OUTPUT, 1);
        mock.off_after_enable = Some(1);
        let mut d = Device::new(mock, LinkConfig::default());
        let start = std::time::Instant::now();
        on(&mut d, &settings(), Duration::from_secs(5)).unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(writes(&d), 0);
        assert_eq!(d.transport().reg(REG_OUTPUT), 1);
    }

    #[test]
    fn on_refuses_a_setpoint_above_the_limit() {
        let mut d = dev(); // 13.98 V set
        let e = on(&mut d, &limited(12.0), Duration::ZERO).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert_eq!(d.transport().reg(REG_OUTPUT), 0);
        assert_eq!(writes(&d), 0);
    }

    #[test]
    fn off_is_never_guarded() {
        let mut mock = MockTransport::rk6006();
        mock.set_reg(REG_OUTPUT, 1);
        let mut d = Device::new(mock, LinkConfig::default());
        off(&mut d).unwrap();
        assert_eq!(d.transport().reg(REG_OUTPUT), 0);
    }

    // --- presets --------------------------------------------------------------

    #[test]
    fn preset_list_shows_nine_slots() {
        let out = preset_list(&mut dev()).unwrap();
        assert_eq!(out.json["presets"].as_array().unwrap().len(), 9);
        assert_eq!(out.json["presets"][0]["slot"], 1);
        assert_eq!(out.human.lines().count(), 9);
    }

    #[test]
    fn preset_save_and_recall_round_trip() {
        let mut d = dev();
        set(&mut d, &settings(), Some(5.0), Some(0.5), Duration::ZERO).unwrap();
        preset_save(&mut d, 3).unwrap();
        set(&mut d, &settings(), Some(9.0), Some(2.0), Duration::ZERO).unwrap();
        let out = preset_recall(&mut d, &settings(), 3).unwrap();
        assert_eq!(out.json["voltage_set"], 5.0);
        assert_eq!(out.json["current_set"], 0.5);
    }

    #[test]
    fn preset_recall_over_limit_is_refused() {
        let mut mock = MockTransport::rk6006();
        mock.load(PRESET_BASE + 16, &[2400, 200, 0, 0]); // slot 4: 24 V
        let mut d = Device::new(mock, LinkConfig::default());
        let e = preset_recall(&mut d, &limited(12.0), 4).unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        assert_eq!(d.transport().reg(REG_V_SET), 1398, "setpoints unchanged");
        assert_eq!(writes(&d), 0);
    }
}
