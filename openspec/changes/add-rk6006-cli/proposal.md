# Proposal

## Why

A Riden RK6006 bench power supply sits on this machine's USB bus (CH340 bridge, 1a86:7523), but there is no way to drive it from the terminal. A command line tool lets it be set up by hand, logged during long runs, and driven from scripts and test rigs, without the front panel or the vendor's Windows software.

## What Changes

- New Rust command line tool `rk6006` that controls the supply over its USB serial port, using Modbus RTU.
- New Rust library crate `riden` that holds the protocol, the register map and a typed device API, so automation can use it without going through the CLI.
- Read commands: `info` (model, firmware, serial, temperatures), `status` (setpoints, live readings, CV/CC, output state, protection), and `watch` (continuous readings as CSV or JSON lines).
- Control commands: `set` (voltage and/or current setpoint), `on`/`off` (output enable), and `preset` (save and recall M0-M9).
- Diagnostic commands: `raw read` / `raw write` for direct register access.
- Configurable soft limits on voltage and current. Exceeding a limit, or raising the voltage while the output is on, is refused unless `--force` is passed.
- Several processes can share the port: each request takes a lock for the duration of one request/response, so `watch` and scripted `set` calls can run at the same time.
- Machine-readable output (`--json`) and distinct exit codes for scripting.

## Capabilities

### New Capabilities

- `device-communication`: finding the serial port, Modbus RTU framing and error detection, model identification and scaling, per-request port locking, and raw register access.
- `power-control`: changing the voltage and current setpoints, enabling and disabling the output, preset slots, and checking each write by reading it back.
- `safety-limits`: where soft limits come from and in what order, which actions are guarded, and the `--force` override.
- `monitoring`: device information, one-shot status, and continuous `watch` output.
- `cli-conventions`: global options, the config file, human and JSON output, and the exit code contract.

### Modified Capabilities

None. The project has no specs yet.

## Impact

- New Cargo workspace with the `riden` library and the `rk6006` binary.
- New dependencies: `serialport`, `clap`, `serde`/`serde_json`, `toml`, and a file locking crate.
- Needs read/write access to the serial device. On this machine that comes from membership in the `uucp` group.
- New user config file at `~/.config/rk6006/config.toml` (optional).
- Writes to the device change real electrical output. The safety behaviour is part of the specification, not an implementation detail.
