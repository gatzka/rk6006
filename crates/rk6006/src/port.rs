use std::time::Duration;

use riden::{Device, LinkConfig};
use serialport::SerialPortType;

use crate::error::{AppError, AppResult, Kind};

/// USB id of the CH340 bridge in the RK6006.
const VID: u16 = 0x1a86;
const PID: u16 = 0x7523;

/// First source that has a value wins: flag, environment (both arrive here
/// already merged by clap), then the config file.
pub fn pick(cli: Option<String>, config: Option<String>) -> Option<String> {
    cli.or(config)
}

/// Chooses the one port in `candidates` that `probe` accepts.
pub fn choose(candidates: Vec<String>, probe: impl Fn(&str) -> bool) -> AppResult<String> {
    let mut found: Vec<String> = candidates.into_iter().filter(|p| probe(p)).collect();
    match found.len() {
        0 => Err(AppError::new(
            Kind::DeviceNotFound,
            "no RK6006 found; connect it or name the port with --port",
        )),
        1 => Ok(found.remove(0)),
        _ => Err(AppError::usage(format!(
            "several devices found ({}); choose one with --port",
            found.join(", ")
        ))),
    }
}

fn candidate_ports() -> Vec<String> {
    serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            matches!(&p.port_type,
                SerialPortType::UsbPort(u) if u.vid == VID && u.pid == PID)
        })
        .map(|p| p.port_name)
        .collect()
}

/// Reads register 0 with the usual retries: the supply sometimes ignores a
/// request that follows another process's exchange too closely (seen with a
/// `watch` running), and a probe that gives up on the first miss would
/// report "no device". The shorter timeout keeps scanning a non-Riden
/// adapter bearable.
fn answers_with_supported_model(path: &str, link: &LinkConfig) -> bool {
    let probe_link = LinkConfig {
        response_timeout: Duration::from_millis(300),
        ..link.clone()
    };
    Device::open(path, probe_link)
        .and_then(|mut dev| dev.identify().map(|_| ()))
        .is_ok()
}

/// The port to use: an explicit one as is, otherwise auto-detected.
pub fn resolve(explicit: Option<String>, link: &LinkConfig) -> AppResult<String> {
    match explicit {
        Some(port) => Ok(port),
        None => choose(candidate_ports(), |p| answers_with_supported_model(p, link)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn source_order() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(pick(s("cli"), s("cfg")), s("cli"));
        assert_eq!(pick(None, s("cfg")), s("cfg"));
        assert_eq!(pick(None, None), None);
    }

    #[test]
    fn exactly_one_match_is_chosen() {
        let port = choose(ports(&["/dev/ttyUSB0", "/dev/ttyUSB1"]), |p| {
            p == "/dev/ttyUSB1"
        });
        assert_eq!(port.unwrap(), "/dev/ttyUSB1");
    }

    #[test]
    fn no_match_is_device_not_found() {
        let err = choose(ports(&["/dev/ttyUSB0"]), |_| false).unwrap_err();
        assert_eq!(err.kind, Kind::DeviceNotFound);
        assert!(err.message.contains("--port"));
    }

    #[test]
    fn several_matches_are_a_usage_error_listing_them() {
        let err = choose(ports(&["/dev/ttyUSB0", "/dev/ttyUSB1"]), |_| true).unwrap_err();
        assert_eq!(err.kind, Kind::Usage);
        assert!(err.message.contains("/dev/ttyUSB0") && err.message.contains("/dev/ttyUSB1"));
    }
}
