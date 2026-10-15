use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{AppError, AppResult};

/// The optional TOML config file. Unknown keys are rejected so that a
/// misspelled limit is never silently ignored.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub port: Option<String>,
    pub baud: Option<u32>,
    pub address: Option<u8>,
    pub max_voltage: Option<f64>,
    pub max_current: Option<f64>,
}

/// Where the default config file lives when `XDG_CONFIG_HOME` is not set.
/// A parameter rather than a `cfg` so that both rules are tested everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Unix,
    Windows,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Unix
        }
    }
}

/// `$XDG_CONFIG_HOME/rk6006/config.toml` when that is set, on every platform.
/// Otherwise `~/.config/rk6006/config.toml` on Unix and
/// `%APPDATA%\rk6006\config.toml` on Windows.
pub fn default_path(
    platform: Platform,
    xdg: Option<OsString>,
    home: Option<OsString>,
    appdata: Option<OsString>,
) -> Option<PathBuf> {
    let non_empty = |v: Option<OsString>| v.filter(|v| !v.is_empty());
    let base = match non_empty(xdg) {
        Some(dir) => PathBuf::from(dir),
        None => match platform {
            Platform::Unix => PathBuf::from(non_empty(home)?).join(".config"),
            Platform::Windows => PathBuf::from(non_empty(appdata)?),
        },
    };
    Some(base.join("rk6006").join("config.toml"))
}

pub fn parse(text: &str, origin: &Path) -> AppResult<Config> {
    toml::from_str(text)
        .map_err(|e| AppError::usage(format!("{}: {}", origin.display(), e.message())))
}

/// Loads the config. An explicitly requested file must exist; a missing
/// default file just means "no config".
pub fn load(explicit: Option<&Path>) -> AppResult<Config> {
    let (path, required) = match explicit {
        Some(path) => (path.to_path_buf(), true),
        None => {
            let default = default_path(
                Platform::current(),
                std::env::var_os("XDG_CONFIG_HOME"),
                std::env::var_os("HOME"),
                std::env::var_os("APPDATA"),
            );
            match default {
                Some(path) => (path, false),
                None => return Ok(Config::default()),
            }
        }
    };
    match fs::read_to_string(&path) {
        Ok(text) => parse(&text, &path),
        Err(e) if e.kind() == ErrorKind::NotFound && !required => Ok(Config::default()),
        Err(e) => Err(AppError::usage(format!(
            "cannot read {}: {e}",
            path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Kind;

    fn os(s: &str) -> Option<OsString> {
        Some(s.into())
    }

    fn tail(base: &str) -> PathBuf {
        PathBuf::from(base).join("rk6006").join("config.toml")
    }

    #[test]
    fn default_path_prefers_xdg_on_every_platform() {
        for platform in [Platform::Unix, Platform::Windows] {
            let p = default_path(platform, os("/x"), os("/home/u"), os("/appdata")).unwrap();
            assert_eq!(p, tail("/x"), "{platform:?}");
        }
    }

    #[test]
    fn unix_falls_back_to_home_dot_config() {
        let p = default_path(Platform::Unix, None, os("/home/u"), os("/appdata")).unwrap();
        assert_eq!(p, PathBuf::from("/home/u/.config/rk6006/config.toml"));
        assert!(default_path(Platform::Unix, None, None, os("/appdata")).is_none());
    }

    #[test]
    fn windows_falls_back_to_appdata() {
        let appdata = r"C:\Users\u\AppData\Roaming";
        let p = default_path(Platform::Windows, None, os("/home/u"), os(appdata)).unwrap();
        assert_eq!(p, tail(appdata));
    }

    #[test]
    fn missing_or_empty_variables_give_no_default() {
        assert!(default_path(Platform::Windows, None, os("/home/u"), None).is_none());
        assert!(default_path(Platform::Windows, os(""), None, os("")).is_none());
        assert!(default_path(Platform::Unix, os(""), os(""), os("/appdata")).is_none());
    }

    #[test]
    fn parses_all_keys() {
        let cfg = parse(
            "port = \"/dev/ttyUSB1\"\nbaud = 9600\naddress = 2\nmax_voltage = 12\nmax_current = 1.5\n",
            Path::new("c.toml"),
        )
        .unwrap();
        assert_eq!(cfg.port.as_deref(), Some("/dev/ttyUSB1"));
        assert_eq!(cfg.baud, Some(9600));
        assert_eq!(cfg.address, Some(2));
        assert_eq!(cfg.max_voltage, Some(12.0));
        assert_eq!(cfg.max_current, Some(1.5));
    }

    #[test]
    fn unknown_key_is_a_usage_error_naming_the_key() {
        let err = parse("max_voltge = 12\n", Path::new("c.toml")).unwrap_err();
        assert_eq!(err.kind, Kind::Usage);
        assert!(err.message.contains("max_voltge"), "{}", err.message);
    }

    #[test]
    fn wrong_type_is_a_usage_error() {
        let err = parse("baud = \"fast\"\n", Path::new("c.toml")).unwrap_err();
        assert_eq!(err.kind, Kind::Usage);
    }

    #[test]
    fn explicit_missing_file_is_an_error() {
        let err = load(Some(Path::new("/nonexistent/rk6006.toml"))).unwrap_err();
        assert_eq!(err.kind, Kind::Usage);
    }
}
