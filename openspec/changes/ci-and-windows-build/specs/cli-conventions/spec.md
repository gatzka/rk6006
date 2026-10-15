## MODIFIED Requirements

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
