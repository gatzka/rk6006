# cli-conventions Specification

## Purpose

Defines the contract the `rk6006` command offers to people and scripts: the config file, the human and JSON output formats, where errors go, and what each exit code means.

## Requirements

### Requirement: Config file location
The tool SHALL read an optional TOML config file from `$XDG_CONFIG_HOME/rk6006/config.toml` when `XDG_CONFIG_HOME` is set. Otherwise it SHALL read `~/.config/rk6006/config.toml` on Linux and other Unix systems, and `%APPDATA%\rk6006\config.toml` on Windows. `--config <path>` SHALL replace that location. A missing default file SHALL not be an error.

#### Scenario: No config file
- **WHEN** no config file exists and `rk6006 status` is run
- **THEN** the tool runs with built-in defaults

#### Scenario: Explicit config file missing
- **WHEN** `--config /nonexistent.toml` is given
- **THEN** the tool fails with the usage error exit code

#### Scenario: Soft limit from the Windows default location
- **WHEN** on Windows, `XDG_CONFIG_HOME` is not set and `%APPDATA%\rk6006\config.toml` contains `max_voltage = 12`
- **THEN** `rk6006 set -v 15` is refused with the "refused by safety limit" exit code

#### Scenario: XDG_CONFIG_HOME on Windows
- **WHEN** on Windows, `XDG_CONFIG_HOME` is set
- **THEN** the tool reads `$XDG_CONFIG_HOME/rk6006/config.toml` and not the file under `%APPDATA%`

### Requirement: Config file validation
The config file SHALL accept only the keys `port`, `baud`, `address`, `max_voltage`, and `max_current`. An unknown key or a value of the wrong type SHALL be an error, so that a misspelled limit is never silently ignored.

#### Scenario: Misspelled limit key
- **WHEN** the config file contains `max_voltge = 12`
- **THEN** the tool fails with the usage error exit code, names the unknown key, and writes nothing to the device

### Requirement: Human output by default
Without `--json`, results SHALL be printed to stdout as readable text with units (V, A, W, C, Ah, Wh).

#### Scenario: Human status
- **WHEN** `rk6006 status` is run
- **THEN** stdout shows labelled values with units, such as `13.98 V`

### Requirement: JSON output
With the global `--json` option, every command SHALL print exactly one JSON object to stdout (`watch` prints one per line). Physical values SHALL be JSON numbers in volts, amps, watts, degrees Celsius, amp-hours and watt-hours.

#### Scenario: JSON status
- **WHEN** `rk6006 --json status` is run while the voltage setpoint is 13.98 V
- **THEN** stdout is one JSON object with the voltage setpoint as the number `13.98`

#### Scenario: JSON after a write
- **WHEN** `rk6006 --json set -v 5` succeeds
- **THEN** stdout is one JSON object with the setpoints as read back from the device

### Requirement: Error reporting
Errors SHALL be written to stderr, never to stdout. With `--json`, a failing command SHALL print nothing to stdout and SHALL write one JSON object to stderr with the error kind and message.

#### Scenario: JSON error
- **WHEN** `rk6006 --json set -v 15` is refused by a soft limit
- **THEN** stdout is empty, and stderr has a JSON object whose error kind identifies a safety refusal

### Requirement: Exit codes
The tool SHALL exit with 0 on success, 1 on an internal error, 2 on a usage or config error, 3 if the device was not found or the port cannot be opened, 4 if the port is busy, 5 on no response, 6 on a device or protocol error, 7 if refused by a safety limit, 8 if write verification failed, and 9 if the output protection (OVP or OCP) tripped.

#### Scenario: Script checks a refusal
- **WHEN** a script runs `rk6006 set -v 15` with a 12 V soft limit
- **THEN** the exit code is 7

#### Scenario: Port permission denied
- **WHEN** on Linux or another Unix system, the user has no permission to open the configured port
- **THEN** the exit code is 3 and the message mentions the permission problem

#### Scenario: COM port in use
- **WHEN** on Windows, another program keeps the configured COM port open for longer than the lock timeout
- **THEN** the exit code is 4 and the message says that another program has the port open
