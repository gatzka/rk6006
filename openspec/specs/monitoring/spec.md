# monitoring Specification

## Purpose

Lets users and scripts see what the power supply is and what it is doing: identification, a one-time status snapshot, and a continuous stream of readings suitable for logging long runs.

## Requirements

### Requirement: Device information
`rk6006 info` SHALL report the model name, model ID, serial number, firmware version, the port and link parameters in use, and the effective limits.

#### Scenario: Info on the RK6006
- **WHEN** `rk6006 info` is run against an RK6006 with serial 15123 and firmware 1.09
- **THEN** the output shows model RK6006 (ID 60066), serial 15123, and firmware 1.09

### Requirement: Status snapshot
`rk6006 status` SHALL report the voltage and current setpoints, the output voltage, current and power, the input voltage, CV/CC mode, output on/off, protection state (none, OVP, OCP), keypad lock, internal temperature, and the accumulated Ah and Wh.

#### Scenario: Output off
- **WHEN** `rk6006 status` is run while the output is off with setpoints 13.98 V / 6.100 A
- **THEN** the output shows setpoints 13.98 V and 6.100 A, output off, and 0.00 V / 0.000 A / 0.00 W measured

### Requirement: Status is consistent
Every value in one `status` report SHALL come from a single read of the device, so that the values belong to the same moment.

#### Scenario: Measured values are coherent
- **WHEN** `rk6006 status` is run while the load changes quickly
- **THEN** the reported voltage, current, and power belong to the same device reading

### Requirement: External temperature probe
`status` SHALL report the external probe temperature only when a probe is connected. When no probe is connected, the value SHALL be reported as absent, not as a number.

#### Scenario: No probe connected
- **WHEN** no external probe is attached (the device reports about -73 C)
- **THEN** the human output shows the external temperature as not connected, and the JSON output has `null` for it

### Requirement: Continuous readings
`rk6006 watch` SHALL sample the output voltage, current, power, CV/CC mode, output state, protection state, Ah and Wh at a fixed interval (default 500 ms, set with `--interval`). Each sample SHALL be printed as soon as it is taken, with an RFC 3339 timestamp.

#### Scenario: Default interval
- **WHEN** `rk6006 watch` is run without `--interval`
- **THEN** a sample is printed about every 500 ms

#### Scenario: Interval shorter than the device's response time
- **WHEN** `rk6006 watch --interval 10ms` is run
- **THEN** samples are taken one after another as fast as the device answers, without error

### Requirement: Watch output formats
`watch` SHALL support `--format human` (default), `--format csv` (one header line, then one row per sample), and `--format json` (one JSON object per line). The global `--json` option SHALL select `--format json`.

#### Scenario: CSV to a file
- **WHEN** `rk6006 watch --format csv > log.csv` runs for a few samples
- **THEN** `log.csv` starts with exactly one header line, and each later line is one sample with the same columns

#### Scenario: JSON lines
- **WHEN** `rk6006 --json watch` is run
- **THEN** every line on stdout is one complete JSON object

### Requirement: Watch duration
`watch` SHALL run until interrupted, or until `--count <n>` samples have been printed. On Ctrl-C it SHALL finish the current line, flush its output, and exit with code 0.

#### Scenario: Fixed sample count
- **WHEN** `rk6006 watch --count 10` is run
- **THEN** exactly 10 samples are printed and the tool exits with code 0

#### Scenario: Interrupted
- **WHEN** Ctrl-C is pressed during `rk6006 watch --format csv`
- **THEN** the last line is a complete CSV row and the exit code is 0

### Requirement: Watch survives transient errors
A failed sample in `watch` SHALL be reported on stderr and skipped, and sampling SHALL continue. After 5 failures in a row, `watch` SHALL exit with the exit code of the last error.

#### Scenario: Single corrupted response
- **WHEN** one sample fails with a CRC error and the next one succeeds
- **THEN** stderr shows the error, stdout has no line for the failed sample, and watching continues

#### Scenario: Device switched off
- **WHEN** the supply is switched off during `watch` while the USB cable stays connected
- **THEN** after 5 failed samples in a row, `watch` exits with the "no response" exit code
