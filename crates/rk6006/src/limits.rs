//! Soft limits and the guards that apply them.
//!
//! Everything here works on integer register units, never on floats, so a
//! setpoint of 3.30 V is exactly 330 when it is compared with a limit.

use riden::Model;

use crate::error::{AppError, Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Flag,
    Env,
    ConfigFile,
    Hard,
}

impl Source {
    pub fn describe(self) -> &'static str {
        match self {
            Source::Flag => "command line flag",
            Source::Env => "environment variable",
            Source::ConfigFile => "config file",
            Source::Hard => "model hard limit",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::Flag => "flag",
            Source::Env => "env",
            Source::ConfigFile => "config",
            Source::Hard => "hard",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub raw: u16,
    pub source: Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub voltage: Limit,
    pub current: Limit,
}

/// A setting from the command line or environment (`Flag`/`Env`) wins over
/// the config file.
pub fn first(cli: Option<(f64, Source)>, config: Option<f64>) -> Option<(f64, Source)> {
    cli.or(config.map(|v| (v, Source::ConfigFile)))
}

fn effective(configured: Option<(u16, Source)>, hard: u16) -> Limit {
    match configured {
        Some((raw, source)) if raw < hard => Limit { raw, source },
        // Not configured, or asking for more than the hardware can do.
        _ => Limit {
            raw: hard,
            source: Source::Hard,
        },
    }
}

/// Builds the effective limits from the (already prioritised) settings.
pub fn resolve(
    model: &Model,
    voltage: Option<(f64, Source)>,
    current: Option<(f64, Source)>,
) -> Result<Limits, AppError> {
    let volt = voltage
        .map(|(v, s)| Ok::<_, AppError>((model.voltage_to_raw(v).map_err(limit_err)?, s)))
        .transpose()?;
    let amp = current
        .map(|(a, s)| Ok::<_, AppError>((model.current_to_raw(a).map_err(limit_err)?, s)))
        .transpose()?;
    Ok(Limits {
        voltage: effective(volt, model.v_max_raw),
        current: effective(amp, model.i_max_raw),
    })
}

fn limit_err(e: riden::Error) -> AppError {
    AppError::usage(format!("invalid limit: {e}"))
}

/// What the device is doing right now.
#[derive(Debug, Clone, Copy)]
pub struct State {
    pub v_set_raw: u16,
    pub i_set_raw: u16,
    pub output_on: bool,
}

/// Setpoints a command wants to change; `None` leaves one alone.
#[derive(Debug, Clone, Copy, Default)]
pub struct Change {
    pub v_raw: Option<u16>,
    pub i_raw: Option<u16>,
}

fn refused(message: String) -> AppError {
    AppError::new(Kind::SafetyRefused, message)
}

fn volts(model: &Model, raw: u16) -> String {
    format!("{:.2} V", model.raw_to_volts(raw.into()))
}

fn amps(model: &Model, raw: u16) -> String {
    format!("{:.3} A", model.raw_to_amps(raw.into()))
}

const FORCE_HINT: &str = "use --force to override";

/// Checks a `set` or a preset recall. Both values are checked before the
/// caller writes either of them.
///
/// Order: hard limits (never overridable), then, unless `force`, the soft
/// limits and the rule against raising the voltage of a live output.
pub fn check_change(
    model: &Model,
    limits: &Limits,
    state: &State,
    change: &Change,
    force: bool,
) -> Result<(), AppError> {
    if let Some(v) = change.v_raw.filter(|&v| v > model.v_max_raw) {
        return Err(refused(format!(
            "voltage {} exceeds the {} hard limit of {}; --force cannot override this",
            volts(model, v),
            model.name,
            volts(model, model.v_max_raw)
        )));
    }
    if let Some(i) = change.i_raw.filter(|&i| i > model.i_max_raw) {
        return Err(refused(format!(
            "current {} exceeds the {} hard limit of {}; --force cannot override this",
            amps(model, i),
            model.name,
            amps(model, model.i_max_raw)
        )));
    }
    if force {
        return Ok(());
    }
    if let Some(v) = change.v_raw.filter(|&v| v > limits.voltage.raw) {
        return Err(refused(format!(
            "voltage {} exceeds the soft limit of {} (from {}); {FORCE_HINT}",
            volts(model, v),
            volts(model, limits.voltage.raw),
            limits.voltage.source.describe()
        )));
    }
    if let Some(i) = change.i_raw.filter(|&i| i > limits.current.raw) {
        return Err(refused(format!(
            "current {} exceeds the soft limit of {} (from {}); {FORCE_HINT}",
            amps(model, i),
            amps(model, limits.current.raw),
            limits.current.source.describe()
        )));
    }
    if let Some(v) = change
        .v_raw
        .filter(|&v| state.output_on && v > state.v_set_raw)
    {
        return Err(refused(format!(
            "the output is on; raising the voltage from {} to {} is refused \
             (lower it, turn the output off first, or {FORCE_HINT})",
            volts(model, state.v_set_raw),
            volts(model, v)
        )));
    }
    Ok(())
}

/// Checks `on`: the active setpoints may have been raised at the front panel
/// beyond what this tool would have allowed.
pub fn check_enable(
    model: &Model,
    limits: &Limits,
    state: &State,
    force: bool,
) -> Result<(), AppError> {
    if force {
        return Ok(());
    }
    // A refusal must not suggest the output is off when it is already on.
    let outcome = if state.output_on {
        "the output is already on and was left on".to_string()
    } else {
        format!("output not enabled; {FORCE_HINT}")
    };
    if state.v_set_raw > limits.voltage.raw {
        return Err(refused(format!(
            "the voltage setpoint {} exceeds the soft limit of {} (from {}); {outcome}",
            volts(model, state.v_set_raw),
            volts(model, limits.voltage.raw),
            limits.voltage.source.describe()
        )));
    }
    if state.i_set_raw > limits.current.raw {
        return Err(refused(format!(
            "the current setpoint {} exceeds the soft limit of {} (from {}); {outcome}",
            amps(model, state.i_set_raw),
            amps(model, limits.current.raw),
            limits.current.source.describe()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> &'static Model {
        Model::lookup(60066).unwrap()
    }

    fn limits(v: f64) -> Limits {
        resolve(model(), Some((v, Source::ConfigFile)), None).unwrap()
    }

    fn state(v: u16, on: bool) -> State {
        State {
            v_set_raw: v,
            i_set_raw: 1000,
            output_on: on,
        }
    }

    fn set_v(v: f64) -> Change {
        Change {
            v_raw: Some(model().voltage_to_raw(v).unwrap()),
            i_raw: None,
        }
    }

    fn set_i(i: f64) -> Change {
        Change {
            v_raw: None,
            i_raw: Some(model().current_to_raw(i).unwrap()),
        }
    }

    fn refusal(r: Result<(), AppError>) -> String {
        let e = r.unwrap_err();
        assert_eq!(e.kind, Kind::SafetyRefused);
        e.message
    }

    // --- resolution -----------------------------------------------------

    #[test]
    fn flag_overrides_config() {
        let v = first(Some((24.0, Source::Flag)), Some(12.0));
        let l = resolve(model(), v, None).unwrap();
        assert_eq!(
            l.voltage,
            Limit {
                raw: 2400,
                source: Source::Flag
            }
        );
    }

    #[test]
    fn env_source_is_kept_and_config_is_the_fallback() {
        assert_eq!(
            first(Some((5.0, Source::Env)), Some(12.0)),
            Some((5.0, Source::Env))
        );
        assert_eq!(first(None, Some(12.0)), Some((12.0, Source::ConfigFile)));
        assert_eq!(first(None, None), None);
    }

    #[test]
    fn nothing_configured_means_hard_limits() {
        let l = resolve(model(), None, None).unwrap();
        assert_eq!(
            l.voltage,
            Limit {
                raw: 6100,
                source: Source::Hard
            }
        );
        assert_eq!(
            l.current,
            Limit {
                raw: 6100,
                source: Source::Hard
            }
        );
    }

    #[test]
    fn soft_limit_above_hard_is_capped() {
        let l = resolve(
            model(),
            Some((100.0, Source::Flag)),
            Some((9.0, Source::Flag)),
        )
        .unwrap();
        assert_eq!(
            l.voltage,
            Limit {
                raw: 6100,
                source: Source::Hard
            }
        );
        assert_eq!(
            l.current,
            Limit {
                raw: 6100,
                source: Source::Hard
            }
        );
    }

    #[test]
    fn negative_limit_is_a_usage_error() {
        let e = resolve(model(), Some((-1.0, Source::Flag)), None).unwrap_err();
        assert_eq!(e.kind, Kind::Usage);
    }

    // --- guards ---------------------------------------------------------

    #[test]
    fn above_hard_limit_is_refused_even_with_force() {
        let m = refusal(check_change(
            model(),
            &limits(12.0),
            &state(500, false),
            &set_v(65.0),
            true,
        ));
        assert!(m.contains("hard limit"), "{m}");
        let m = refusal(check_change(
            model(),
            &limits(12.0),
            &state(500, false),
            &set_i(7.0),
            true,
        ));
        assert!(m.contains("hard limit"), "{m}");
    }

    #[test]
    fn above_soft_limit_is_refused_and_names_the_source() {
        let m = refusal(check_change(
            model(),
            &limits(12.0),
            &state(500, false),
            &set_v(15.0),
            false,
        ));
        assert!(
            m.contains("15.00 V") && m.contains("12.00 V") && m.contains("config file"),
            "{m}"
        );
    }

    #[test]
    fn force_overrides_the_soft_limit() {
        check_change(
            model(),
            &limits(12.0),
            &state(500, false),
            &set_v(15.0),
            true,
        )
        .unwrap();
    }

    #[test]
    fn current_over_soft_limit_is_refused() {
        let l = resolve(model(), None, Some((1.0, Source::Flag))).unwrap();
        let m = refusal(check_change(
            model(),
            &l,
            &state(500, false),
            &set_i(2.0),
            false,
        ));
        assert!(
            m.contains("current") && m.contains("command line flag"),
            "{m}"
        );
    }

    #[test]
    fn raising_voltage_on_a_live_output_is_refused() {
        let m = refusal(check_change(
            model(),
            &limits(60.0),
            &state(500, true),
            &set_v(6.0),
            false,
        ));
        assert!(m.contains("output is on"), "{m}");
        check_change(model(), &limits(60.0), &state(500, true), &set_v(6.0), true).unwrap();
    }

    #[test]
    fn lowering_voltage_or_changing_current_on_a_live_output_is_allowed() {
        let l = limits(60.0);
        check_change(model(), &l, &state(500, true), &set_v(3.3), false).unwrap();
        check_change(model(), &l, &state(500, true), &set_i(3.0), false).unwrap();
    }

    #[test]
    fn raising_voltage_with_output_off_is_allowed() {
        check_change(
            model(),
            &limits(60.0),
            &state(500, false),
            &set_v(6.0),
            false,
        )
        .unwrap();
    }

    #[test]
    fn both_values_are_checked_before_anything_is_accepted() {
        let both = Change {
            v_raw: Some(500),
            i_raw: Some(9000),
        };
        let m = refusal(check_change(
            model(),
            &limits(12.0),
            &state(500, false),
            &both,
            false,
        ));
        assert!(m.contains("hard limit"), "{m}");
    }

    #[test]
    fn recall_uses_the_same_rules() {
        // A preset holding 24 V, with a 12 V soft limit.
        let slot = Change {
            v_raw: Some(2400),
            i_raw: Some(200),
        };
        refusal(check_change(
            model(),
            &limits(12.0),
            &state(500, false),
            &slot,
            false,
        ));
        check_change(model(), &limits(12.0), &state(500, false), &slot, true).unwrap();
    }

    #[test]
    fn enable_checks_setpoints_set_on_the_front_panel() {
        let m = refusal(check_enable(
            model(),
            &limits(12.0),
            &state(3000, false),
            false,
        ));
        assert!(m.contains("30.00 V") && m.contains("not enabled"), "{m}");
        check_enable(model(), &limits(12.0), &state(3000, false), true).unwrap();
        check_enable(model(), &limits(12.0), &state(1200, false), false).unwrap();
    }

    #[test]
    fn enable_refusal_on_a_live_output_says_it_is_on() {
        let m = refusal(check_enable(
            model(),
            &limits(12.0),
            &state(3000, true),
            false,
        ));
        assert!(
            m.contains("already on") && !m.contains("not enabled"),
            "{m}"
        );
    }

    #[test]
    fn enable_checks_the_current_setpoint_too() {
        let l = resolve(model(), None, Some((1.0, Source::Env))).unwrap();
        let s = State {
            v_set_raw: 500,
            i_set_raw: 2000,
            output_on: false,
        };
        let m = refusal(check_enable(model(), &l, &s, false));
        assert!(
            m.contains("current") && m.contains("environment variable"),
            "{m}"
        );
    }
}
