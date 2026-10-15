use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "rk6006",
    version,
    about = "Control a Riden RK6006 power supply over USB serial",
    after_help = "Exit codes: 0 ok, 1 internal error, 2 usage/config error, 3 device not found \
                  or port cannot be opened, 4 port busy, 5 no response, 6 device/protocol \
                  error, 7 refused by a safety limit, 8 write verification failed, 9 output \
                  protection (OVP/OCP) tripped."
)]
pub struct Cli {
    /// Serial port (default: auto-detect a CH340 that answers as a Riden)
    #[arg(long, global = true, env = "RK6006_PORT", value_name = "PATH")]
    pub port: Option<String>,

    /// Baud rate [default: 115200]
    #[arg(long, global = true, value_name = "BAUD")]
    pub baud: Option<u32>,

    /// Modbus slave address [default: 1]
    #[arg(long, global = true, value_name = "N")]
    pub address: Option<u8>,

    /// Print results as JSON (one object per command, one per line for watch)
    #[arg(long, global = true)]
    pub json: bool,

    /// Config file [default: ~/.config/rk6006/config.toml]
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Refuse voltage setpoints above this many volts
    #[arg(long, global = true, env = "RK6006_MAX_VOLTAGE", value_name = "VOLTS")]
    pub max_voltage: Option<f64>,

    /// Refuse current setpoints above this many amps
    #[arg(long, global = true, env = "RK6006_MAX_CURRENT", value_name = "AMPS")]
    pub max_current: Option<f64>,

    /// Override soft limits and the live-output rule (hard limits stay)
    #[arg(long, global = true)]
    pub force: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Model, serial number, firmware, port and effective limits
    Info,
    /// Setpoints, live readings and protection state
    Status,
    /// Change the voltage and/or current setpoint
    Set {
        /// Voltage setpoint in volts
        #[arg(short = 'v', long, value_name = "VOLTS", allow_negative_numbers = true)]
        voltage: Option<f64>,
        /// Current setpoint in amps
        #[arg(short = 'i', long, value_name = "AMPS", allow_negative_numbers = true)]
        current: Option<f64>,
    },
    /// Turn the output on and check that OVP/OCP did not turn it off again
    On,
    /// Turn the output off
    Off,
    /// Print readings continuously (until interrupted, or --count samples)
    Watch {
        /// Time between samples, e.g. 500ms, 2s, 0.25s (bare numbers are seconds)
        #[arg(long, value_parser = parse_interval, default_value = "500ms", value_name = "TIME")]
        interval: Duration,
        /// Stop after this many samples
        #[arg(long, value_name = "N")]
        count: Option<u64>,
        /// Output format (--json means --format json)
        #[arg(long, value_enum)]
        format: Option<WatchFormat>,
    },
    /// Stored voltage/current presets (slots 1-9)
    Preset {
        #[command(subcommand)]
        op: PresetOp,
    },
    /// Read or write holding registers directly
    Raw {
        #[command(subcommand)]
        op: RawOp,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WatchFormat {
    Human,
    Csv,
    Json,
}

#[derive(Debug, Subcommand)]
pub enum PresetOp {
    /// Show all slots
    List,
    /// Store the active voltage and current in SLOT (OVP/OCP are kept)
    Save {
        #[arg(value_parser = clap::value_parser!(u8).range(1..=9))]
        slot: u8,
    },
    /// Make SLOT the active setting (same safety rules as `set`)
    Recall {
        #[arg(value_parser = clap::value_parser!(u8).range(1..=9))]
        slot: u8,
    },
}

#[derive(Debug, Subcommand)]
pub enum RawOp {
    /// Read COUNT registers (1-125) starting at REGISTER
    Read {
        #[arg(value_parser = parse_u16)]
        register: u16,
        #[arg(value_parser = parse_u16, default_value = "1")]
        count: u16,
    },
    /// Write one register; bypasses all safety rules and needs --force
    Write {
        #[arg(value_parser = parse_u16)]
        register: u16,
        #[arg(value_parser = parse_u16)]
        value: u16,
    },
}

/// `500ms`, `2s`, `0.25s`; a bare number is seconds.
pub fn parse_interval(s: &str) -> Result<Duration, String> {
    let (number, scale) = if let Some(n) = s.strip_suffix("ms") {
        (n, 0.001)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, 1.0)
    } else {
        (s, 1.0)
    };
    let value: f64 = number
        .trim()
        .parse()
        .map_err(|_| format!("{s:?} is not a time such as 500ms or 2s"))?;
    let seconds = value * scale;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(format!("{s:?}: the interval must be greater than zero"));
    }
    Duration::try_from_secs_f64(seconds).map_err(|e| format!("{s:?}: {e}"))
}

/// Decimal or `0x` hexadecimal.
pub fn parse_u16(s: &str) -> Result<u16, String> {
    let parsed = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => s.parse(),
    };
    parsed.map_err(|e| format!("{s:?} is not a number between 0 and 65535: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn numbers_may_be_decimal_or_hex() {
        assert_eq!(parse_u16("80").unwrap(), 80);
        assert_eq!(parse_u16("0x50").unwrap(), 80);
        assert!(parse_u16("70000").is_err());
        assert!(parse_u16("x").is_err());
    }

    #[test]
    fn intervals() {
        assert_eq!(parse_interval("500ms").unwrap(), Duration::from_millis(500));
        assert_eq!(parse_interval("2s").unwrap(), Duration::from_secs(2));
        assert_eq!(parse_interval("0.25s").unwrap(), Duration::from_millis(250));
        assert_eq!(parse_interval("3").unwrap(), Duration::from_secs(3));
        assert!(parse_interval("0").is_err());
        assert!(parse_interval("-1s").is_err());
        assert!(parse_interval("fast").is_err());
    }

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn global_options_work_after_the_subcommand() {
        let m = Cli::command()
            .try_get_matches_from(["rk6006", "raw", "read", "0", "--max-voltage", "5", "--json"])
            .unwrap();
        assert_eq!(m.get_one::<f64>("max_voltage"), Some(&5.0));
        assert_eq!(
            m.value_source("max_voltage"),
            Some(clap::parser::ValueSource::CommandLine)
        );
        assert!(m.get_flag("json"));
    }
}
