//! Exit code and output contract, checked on the real binary.
//! None of these tests need a device.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

fn rk6006(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rk6006"))
        // Keep the developer's own configuration out of the tests.
        .env_remove("RK6006_PORT")
        .env_remove("RK6006_MAX_VOLTAGE")
        .env_remove("RK6006_MAX_CURRENT")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .args(args)
        .output()
        .unwrap()
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rk6006-test-{}-{name}", std::process::id()))
}

#[test]
fn help_lists_the_global_options() {
    let out = rk6006(&["--help"]);
    assert_eq!(code(&out), 0);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    for opt in [
        "--port",
        "--baud",
        "--address",
        "--json",
        "--config",
        "--max-voltage",
        "--max-current",
        "--force",
    ] {
        assert!(text.contains(opt), "--help lacks {opt}");
    }
}

#[test]
fn raw_write_without_force_is_refused_with_code_7() {
    let out = rk6006(&["raw", "write", "8", "500"]);
    assert_eq!(code(&out), 7);
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("--force"));
}

#[test]
fn json_errors_go_to_stderr_as_one_object() {
    let out = rk6006(&["--json", "raw", "write", "8", "500"]);
    assert_eq!(code(&out), 7);
    assert!(out.stdout.is_empty(), "stdout must stay empty on errors");
    let v: serde_json::Value = serde_json::from_str(stderr(&out).trim()).unwrap();
    assert_eq!(v["error"]["kind"], "safety_refused");
    assert!(v["error"]["message"].is_string());
}

#[test]
fn count_out_of_range_is_a_usage_error_before_any_port_access() {
    for count in ["0", "126", "200"] {
        let out = rk6006(&["--port", "/nonexistent", "raw", "read", "0", count]);
        assert_eq!(code(&out), 2, "count {count}: {}", stderr(&out));
    }
}

#[test]
fn explicit_missing_config_is_a_usage_error() {
    let out = rk6006(&["--config", "/nonexistent/c.toml", "raw", "read", "0"]);
    assert_eq!(code(&out), 2);
}

#[test]
fn misspelled_config_key_is_a_usage_error_naming_the_key() {
    let path = temp("typo.toml");
    fs::write(&path, "max_voltge = 12\n").unwrap();
    let out = rk6006(&["--config", path.to_str().unwrap(), "raw", "read", "0"]);
    fs::remove_file(&path).unwrap();
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("max_voltge"), "{}", stderr(&out));
}

#[test]
fn missing_port_is_device_not_found() {
    let out = rk6006(&["--port", "/dev/rk6006-does-not-exist", "raw", "read", "0"]);
    assert_eq!(code(&out), 3);
}

#[test]
fn port_from_the_config_file_is_used() {
    let path = temp("port.toml");
    fs::write(&path, "port = \"/dev/rk6006-from-config\"\n").unwrap();
    let out = rk6006(&["--config", path.to_str().unwrap(), "raw", "read", "0"]);
    fs::remove_file(&path).unwrap();
    assert_eq!(code(&out), 3);
    assert!(
        stderr(&out).contains("/dev/rk6006-from-config"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn environment_port_beats_the_config_file() {
    let path = temp("env.toml");
    fs::write(&path, "port = \"/dev/rk6006-from-config\"\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rk6006"))
        .env("RK6006_PORT", "/dev/rk6006-from-env")
        .args(["--config", path.to_str().unwrap(), "raw", "read", "0"])
        .output()
        .unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(code(&out), 3);
    assert!(
        stderr(&out).contains("/dev/rk6006-from-env"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn flag_port_beats_environment() {
    let out = Command::new(env!("CARGO_BIN_EXE_rk6006"))
        .env("RK6006_PORT", "/dev/rk6006-from-env")
        .args(["--port", "/dev/rk6006-from-flag", "raw", "read", "0"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 3);
    assert!(
        stderr(&out).contains("/dev/rk6006-from-flag"),
        "{}",
        stderr(&out)
    );
}

#[cfg(unix)]
#[test]
fn unreadable_port_mentions_permissions() {
    let path = temp("noaccess");
    fs::write(&path, "").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let out = rk6006(&["--port", path.to_str().unwrap(), "raw", "read", "0"]);
    fs::remove_file(&path).unwrap();
    assert_eq!(code(&out), 3);
    assert!(
        stderr(&out).to_lowercase().contains("permission"),
        "{}",
        stderr(&out)
    );
}

/// A file held with no sharing at all behaves like a COM port that another
/// program has open: opening it fails with a sharing violation. Hosted CI
/// runners have no COM port, so this stands in for one.
#[cfg(windows)]
#[test]
fn port_held_by_another_program_is_busy_after_the_lock_timeout() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    let path = temp("held");
    let held = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(&path)
        .unwrap();

    let start = Instant::now();
    let out = rk6006(&["--port", path.to_str().unwrap(), "raw", "read", "0"]);
    let elapsed = start.elapsed();
    drop(held);
    fs::remove_file(&path).unwrap();

    assert_eq!(code(&out), 4, "{}", stderr(&out));
    assert!(
        stderr(&out).contains("another program has the port open"),
        "{}",
        stderr(&out)
    );
    assert!(
        elapsed >= Duration::from_secs(2),
        "gave up after {elapsed:?}, before the 2 s lock timeout"
    );
}
