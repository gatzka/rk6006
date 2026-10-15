# Tasks

## 1. Workspace setup

- [x] 1.1 Create the Cargo workspace with `crates/riden` (lib) and `crates/rk6006` (bin), and add the dependencies from design.md; verify `cargo build --workspace` and `cargo clippy --workspace` succeed with no warnings

## 2. Modbus RTU and transport (`riden`)

- [x] 2.1 Implement CRC16 and the frame builders for 0x03/0x06; verify unit tests reproduce the frames captured during probing (`01 03 00 00 00 01 84 0a`, `01 03 00 00 00 14 45 c5`, `01 03 00 20 00 0a c4 07`)
- [x] 2.2 Implement response validation (CRC, address, function, length, exception responses); verify unit tests cover each rejection case and decode the captured responses correctly
- [x] 2.3 Define the `Transport` trait and a `MockTransport` with a simulated register file; verify mock-backed tests can read and write registers through the trait
- [x] 2.4 Implement `SerialTransport` (8N1, configurable baud, open without exclusive access, input flush after each lock); verify a manual read of register 0 on `/dev/ttyUSB0` returns 60066
- [x] 2.5 Implement the `flock` port lock with 10 ms polling and a timeout; verify a test where two threads, each with its own open file, are serialized, and the second one hits the timeout while the first holds the lock
- [x] 2.6 Implement the response timeout and the retry policy (3 attempts); verify mock tests for "succeeds on 2nd attempt" and "fails after 3 timeouts with NoResponse"
- [x] 2.7 Document the transport and locking behaviour in the `riden` crate docs; verify `cargo doc -p riden` builds with no warnings

## 3. Model identification and reads (`riden`)

- [x] 3.1 Implement the model table (RK6006) and identification from register 0, including the unsupported-model error; verify mock tests for 60066 and for an unknown ID
- [x] 3.2 Implement the snapshot decode from the 0-41 block read (setpoints, outputs, 32-bit power/Ah/Wh, temperatures, absent ext temp, mode, protection, lock); verify unit tests using the 0-19 and 32-41 dumps captured during exploration
- [x] 3.3 Implement `Device::info()` (model, serial, firmware); verify it returns RK6006 / 15123 / 1.09 on the real device

## 4. Hardware verification of the register map

Each write in this group is announced to the user and needs their agreement before it runs. The output stays off and no load is attached unless the user sets one up.

- [ ] 4.1 Check the maximum voltage and current setpoints on the front panel and fix the model table; verify the table matches what the panel allows
- [x] 4.2 With a load attached and the user's agreement, check the scale of power (regs 12-13), the CV/CC encoding (reg 17), and the Ah/Wh scales (regs 38-41); verify the decoded values match the front panel, and update the design.md register table
- [x] 4.3 Check the preset layout (regs 80+4n) and whether writing register 19 recalls a preset; verify the result is recorded in design.md, choosing between the main recall approach and the fallback
- [x] 4.4 If possible, trigger OVP safely (low threshold, no load) to check the protection encoding (reg 16); verify the encoding is recorded, or note it as unverified
- [ ] 4.5 Update `MockTransport` to match every finding above; verify the existing tests still pass

## 5. Writes and sessions (`riden`)

- [x] 5.1 Implement `Device::session()`, which holds the lock for the whole closure; verify a test where another user of the port cannot interleave between a read and a write inside a session
- [x] 5.2 Implement setpoint writes in integer device units, writing decreases first, with read-back verification; verify mock tests for write order and for the verification-mismatch error
- [x] 5.3 Implement output on/off with read-back, where asking for the current state is not an error; verify mock tests
- [x] 5.4 Implement preset list, save (V/I only, OVP/OCP kept), and recall (the approach chosen in 4.3); verify mock tests and one save/recall round trip on the hardware with the user's agreement
- [x] 5.5 Document the write API and the session semantics in the crate docs; verify `cargo doc -p riden` builds with no warnings

## 6. CLI foundation (`rk6006`)

- [x] 6.1 Set up `clap` with the global options (`--port`, `--baud`, `--address`, `--json`, `--config`, `--max-voltage`, `--max-current`); verify `rk6006 --help` lists them
- [x] 6.2 Implement the config file (XDG path, `--config`, `deny_unknown_fields`, a missing default is fine); verify tests for a missing file, an explicit missing file, and an unknown key (`max_voltge`)
- [x] 6.3 Implement port resolution (flag > env > config > auto-detect) and auto-detection (1a86:7523, probe register 0, error on 0 or on several matches); verify tests for the order of sources and a manual run with no port configured finding `/dev/ttyUSB0`
- [x] 6.4 Implement the mapping from error kinds to exit codes 0-8, and the error output on stderr (text or JSON); verify a test for each exit code, and that stdout stays empty on errors with `--json`
- [x] 6.5 Implement `raw read` (count 1-125, decimal and hex) and `raw write` (needs `--force`, read-back); verify `rk6006 raw read 0` shows 60066 / 0xeaa2, and that `raw write` without `--force` exits 7
- [x] 6.6 Write the README sections for installation, permissions (`uucp`/`dialout` group), the config file, and exit codes; verify every command in the README runs as written

## 7. Safety limits (`rk6006`)

- [x] 7.1 Implement soft-limit resolution (flag > env > config > hard limit, capped at the hard limit, with its source recorded); verify unit tests for each source and for the cap
- [x] 7.2 Implement the guard checks (over soft limit, over hard limit even with `--force`, raising V while the output is on, `on` with setpoints over the limit, preset recall); verify unit tests for every scenario in `specs/safety-limits/spec.md`
- [x] 7.3 Document the safety rules and `--force` in the README; verify the examples in that section produce the documented exit codes against the mock or the device

## 8. Commands (`rk6006`)

- [x] 8.1 Implement `info` (including the effective limits and their sources) with human and JSON output; verify against the device
- [ ] 8.2 Implement `status` with human and JSON output, showing ext temp as absent; verify the output matches the front panel
- [x] 8.3 Implement `set` (rounding, all-or-nothing, guards, read-back, JSON result) in one session; verify mock-backed tests for each scenario in `specs/power-control/spec.md`, then `set -v 5` on the device with the output off
- [x] 8.4 Implement `on`/`off` with the guards; verify mock tests, then an on/off cycle on the device without a load, with the user's agreement
- [x] 8.5 Implement `preset list/save/recall`; verify mock tests for invalid slots and refused recalls
- [x] 8.6 Add a usage section for each command to the README; verify the examples run as written
- [x] 8.7 Add the protection check after `on` (500 ms wait without the lock, then read registers 16-18; OVP/OCP -> exit code 9 naming it, output off without protection -> exit code 8, no wait if already on), add exit code 9 to the error mapping and the README, and make `MockTransport` clear register 16 when register 18 is set to 1; verify mock tests for a trip, a clean `on`, an output turned off without protection, and `on` while already on
- [x] 8.8 With the user's agreement, trip OVP on the hardware as in 4.4; verify `rk6006 on` exits 9 and names OVP, and that `--json` writes a `protection_tripped` error to stderr

## 9. Watch (`rk6006`)

- [x] 9.1 Implement fixed-rate scheduling (skipping missed times), `--interval`, and `--count`; verify a mock test where `--count 10` prints 10 samples, with timestamps that don't drift
- [x] 9.2 Implement the human, CSV (single header), and JSON-lines formats; verify tests for the CSV header and for each JSON line parsing on its own
- [x] 9.3 Implement Ctrl-C handling (finish the line, flush, exit 0) and the rule to exit after 5 failures in a row; verify mock tests for "skip one CRC error" and "exit 5 after 5 timeouts"
- [x] 9.4 Add a watch/logging section to the README; verify `rk6006 watch --format csv --count 5` matches the documented example

## 10. Integration on hardware

- [x] 10.1 Run `rk6006 watch` in one terminal and `rk6006 set -v`/`status` in another; verify both work without CRC errors or "port busy" failures
- [x] 10.2 Run a scripted sequence (`set`, `on`, `watch --count`, `off`) with the user's agreement; verify the exit codes are 0 and the logged values are plausible
- [x] 10.3 Run `openspec validate add-rk6006-cli --strict`; verify it passes

## Workflow follow-up

- Archive the change once the work is complete and has been reviewed.
