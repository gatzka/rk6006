# Design

## Context

The repository is empty apart from OpenSpec. The hardware has already been probed (read-only):

- The RK6006 shows up as a CH340 USB serial bridge (1a86:7523) at `/dev/ttyUSB0`. The bridge has no USB serial number, so its `/dev/serial/by-id` name is just `usb-1a86_USB_Serial-if00-port0`.
- It speaks Modbus RTU at 115200 8N1, slave address 1. Function 0x03 (read holding registers) works.
- Register 0 reads 60066. Registers 8 and 9 (1398 and 6100) matched the front panel's 13.98 V / 6.100 A, which confirms voltage is scaled by /100 and current by /1000.
- Each request takes 73-131 ms to answer, whether it reads 1 register or 20.
- On this machine the device node is `root:uucp 0660`, and the user is in `uucp`.
- Two RK6006 units have been used, both with firmware 1.09: serial 15123 (the first probe; the captured dumps and test fixtures come from it) and serial 15133 (the later checks, on `/dev/ttyUSB1` next to an FTDI adapter on `/dev/ttyUSB0`).

The register map comes from community documentation of the RD60xx family (RD6006 etc.) and matches the RK6006 everywhere it has been checked so far.

```
reg     meaning                   scale     verified
------  ------------------------  --------  --------
0       model id                  -         yes (60066)
1-2     serial (hi, lo)           -         yes (15123)
3       firmware                  /100      yes (1.09)
4-5     int temp C (sign, value)  1         yes (32)
6-7     int temp F (sign, value)  1         yes (90)
8       V set                     /100      yes
9       I set                     /1000     yes
10      V out                     /100      yes (10.01 V into 48.8 ohm)
11      I out                     /1000     yes (0.205 A)
12-13   P out (hi, lo)            /100      yes (205 = 2.05 W = V x I)
14      V in                      /100      plausible (68.34)
15      keypad lock               -         plausible
16      protection 0/1=OVP/2=OCP  -         yes (both tripped on hardware)
17      CV=0 / CC=1               -         yes (1 at 4.96 V out, 10 V set)
18      output enable             -         plausible
19      preset recall             -         yes (write slot n; V/I setpoints follow)
55-62   unknown (calibration?)    -         not used
34-35   ext temp C (sign, value)  1         yes (-73 = no probe)
38-39   Ah (hi, lo)               /1000     yes (3 min: 0.010 vs 0.0102 from I)
40-41   Wh (hi, lo)               /1000     yes (3 min: 0.102 vs 0.1022 from P)
80-83   M0: V, I, OVP, OCP        /100 etc  stored only (see below)
80+4n   preset n: V, I, OVP, OCP  /100 etc  yes (save and recall round trip, slot 9)
```

Registers 80-83 (group M0) are not a live view of the active settings. After `preset recall 1` and a `set` on unit 15133, registers 8-9 followed each time, but 80-83 kept 24.00 V / 5.000 A / OVP 61.93 V / OCP 6.200 A, and no other register in 0-119 changed. So the active OVP and OCP cannot be read over Modbus.

Registers 10-13, 17 and 38-41 were checked on unit 15133 with a 50 ohm resistor (48.8 ohm measured): at 10 V / 0.25 A set the output was CV at 10.01 V / 0.205 A / 2.05 W; lowering the current limit to 0.1 A gave CC at 4.96 V / 0.101 A. Over 3 minutes at 2.05 W, the change in Ah and Wh matched the logged current and power summed over time within 2%. Ah and Wh keep their values after the output is turned off.

OVP was tripped with OVP set to 5.00 V on the panel and 6 V set: register 16 read 1 and the device turned the output off itself (register 18 = 0) within 150-300 ms of `on` reading back success (the next read, from a separate process, already saw the trip). OCP was tripped the same way with OCP set to 0.050 A on the panel and about 0.1 A flowing (5 V into the resistor): register 16 read 2. The flag stays latched: neither `off`, a change of OVP/OCP on the panel, nor `preset recall` cleared it; only the next trip replaced it, or a successful `on`, which reset it to 0. During the voltage ramp, register 17 read 1 (CC) at 5.14 V / 0.105 A with a 0.25 A limit, as in the earlier no-load capacitor charge; the mode is only meaningful once the output has settled.

Registers 80-83 (M0) are written when settings change on the front panel: after OVP was set to 5.00 V there, they held the whole active state (10.00 V / 0.250 A / 5.00 V / 6.200 A). Register 19 keeps the last recalled slot.

## Goals / Non-Goals

**Goals:**
- A `riden` library that Rust automation can use directly, with a typed API and no CLI concerns.
- A synchronous, dependency-light transport that is easy to debug against real hardware.
- Behaviour that is fully testable without hardware, through a mock transport.

**Non-Goals:**
- Async API, network access, or a daemon (decided against: port sharing is handled by locking, see below).
- Models other than the RK6006 in this change. The model table is built so that more can be added, but each needs its own hardware check.
- Changing device settings beyond setpoints, output, and presets (OVP/OCP thresholds, clock, backlight, baud rate, battery mode).
- Windows/macOS support. Nothing should be Linux-only without reason, but the locking and auto-detection are only tested on Linux.

## Decisions

### Cargo workspace with a library and a thin binary

```
Cargo.toml                (workspace)
crates/riden/             library: rtu, transport, registers, models, device, error
crates/rk6006/            binary: clap CLI, config, limits, output formatting, exit codes
```

The library knows about devices, registers, and model limits. Soft limits, config files, output formats, and exit codes belong to the binary, because they are about how a person or script uses the tool, not about the device. This keeps the library usable for automation that applies its own policy.

*Alternative:* one package with `lib.rs` + `main.rs`. It is simpler at first, but makes it easy to leak CLI concerns into the API, and harder to publish the library on its own later.

### Hand-rolled Modbus RTU on `serialport`

Only function 0x03 (read holding registers) and 0x06 (write single register) are needed. Building the frames, CRC16 (poly 0xA001), and response validation take about 150 lines and are fully unit-testable against the captured frames from the probe (for example `01 03 00 00 00 01 84 0a` -> `01 03 02 ea a2 76 9d`).

*Alternatives:* `tokio-modbus` pulls in an async runtime for a tool that sends one request at a time. `rmodbus` is a reasonable frame library, but adds little over the small part needed here. Either can replace the internal `rtu` module later without changing the API.

### Transport trait as the test seam

```
trait Transport {
    fn transact(&mut self, request: &[u8], response_len: usize) -> Result<Vec<u8>>;
    fn lock(&mut self, timeout: Duration) -> Result<LockGuard>;
}
```

`SerialTransport` wraps a `serialport` port that is opened with exclusive access turned **off**. `MockTransport` simulates a register file, including the device's ranges and quirks, so the unit tests can cover the safety rules, write verification, and port sharing.

### Port sharing with `flock` on the device node

```
process A (watch)             process B (set -v 5)
-----------------             --------------------
lock  ---+
tx/rx    | ~100 ms
unlock --+                    lock (waits) ---+
sleep                         read state      |
                              check limits    | held across the whole
lock (waits)                  write           | check-and-write sequence
...                           read back       |
                              unlock ---------+
```

- The lock is `flock(LOCK_EX)` on the open tty file descriptor itself. It applies to the device node's inode, so `/dev/ttyUSB0` and the by-id symlink share the same lock. No lock files are needed, and the kernel releases the lock if the process dies.
- `flock` has no timeout, so the tool polls `LOCK_EX | LOCK_NB` every 2 ms until the lock timeout (2 s), then fails with "port busy".
- **The `serialport` crate takes its own `flock` when it opens a port** (exclusive by default, shared with `exclusive(false)`, always non-blocking). That collides with this scheme: an open fails while another process is mid-exchange, and an idle process's shared lock would block everyone's exclusive lock. So the port is opened with `exclusive(false)`, the open is retried (every 2 ms, up to the lock timeout) while the lock is held, and the crate's shared lock is dropped right after the open. Found on hardware: with a `watch` running, a second process could not even open the port.
- **Fairness:** a poller whose interval is shorter than the device's answer time (about 140 ms) re-locks within microseconds of unlocking, so a waiter polling every 10 ms never saw the lock free (observed: auto-detect failing with "port busy" next to `watch --interval 100ms`). Hence the 2 ms polling above and a 3 ms pause after every unlock, which costs about 2% of a request.
- After getting the lock, the tool always flushes the serial input buffer, so stale bytes from a process that was interrupted mid-request are dropped.
- The library offers `Device::session(|s| ...)`, which holds the lock for the whole closure. CLI commands that check and then write (`set`, `on`, `preset recall`) run inside one session. Single reads lock only for the request.

*Alternatives:* exclusive open (would block `set` while `watch` runs), a daemon (rejected in exploration), lock files in `/run/lock` (stale-lock problems, and the path depends on the distro).

### Timeouts and retries

Response timeout is 500 ms, which is about 3.5x the slowest observed answer (the device answers back to back in about 140 ms). Each request is tried up to 3 times when it times out or gets a corrupted response. Retrying 0x06 writes is safe because writing the same value twice has the same effect as writing it once. Auto-detection probes each candidate port with the same retry policy and a shorter 300 ms timeout: a probe that gives up on the first miss would report "no device" for a device that is merely busy.

Observed on unit 15133: in about 1 of 30 runs, the first request after opening the port goes unanswered and is retried, so that command takes about 580 ms instead of about 150 ms. In `watch`, this skips the first sample time. After that, 150 samples at 100 ms intervals needed no retry.

### Snapshot through a single block read

`status` and every `watch` sample read registers 0-41 in one request (42 registers, about 90 bytes, about 8 ms on the line). This guarantees that all values belong to the same moment, as the specs require, and costs one round trip instead of about 10. Registers 20-31 are not documented, so the tool reads them and ignores them.

### Model table

```
struct Model { id: u16, name: &str, v_scale: u16, i_scale: u16, p_scale: u16, v_max: f64, i_max: f64 }
MODELS = [ RK6006: id 60066, V /100, I /1000, P /100, 61.00 V, 6.100 A ]
```

The tool matches the exact ID. Supporting another model means adding a row after checking that model's hardware.

### Setpoint arithmetic in integer units

User input is converted once to device units with `round(value * scale)`. Every limit check and comparison after that uses those integers, never floats, so 3.30 V is always exactly 330. Floats are only used again when formatting output.

### Write order for `set -v -i`

When both setpoints change, decreases are written before increases. This way the output never passes through a state that is higher than both the old and the new setpoints. For example, going from 12 V / 0.1 A to 5 V / 2 A writes V first, so the output is never at 12 V / 2 A. The two separate 0x06 writes run inside one locked session.

### Preset recall through register 19

To recall a preset, the tool reads the slot (registers 80+4n), runs the safety checks on its V and I values, writes the slot number to register 19, and then reads back registers 8 and 9 to confirm they match the slot. Using the device's own recall also applies the slot's OVP and OCP values, just as the front panel does (confirmed on hardware, see Open Questions).

*Fallback:* if register 19 turns out not to behave this way, `recall` writes V and I directly from the slot and prints a note that OVP and OCP were not applied. The spec allows either approach.

### Protection check after `on`

The device turns the output off by itself when OVP or OCP trips, and on hardware this happened within 150-300 ms of `on` reading back a successful enable. So `on` waits 500 ms after the read-back and then reads registers 16-18 once more. The lock is released during the wait, so a running `watch` keeps sampling. Enabling the output clears register 16, and a trip sets it and clears register 18, so a non-zero register 16 after the wait belongs to this `on` and not to an earlier trip. Register 18 at 0 with register 16 at 0 means something else turned the output off (for example the panel's ON/OFF button, or another program), which is reported with exit code 8 and a message that says so (`OutputTurnedOff`). When the output was already on, `on` writes nothing and does not wait.

A trip can also land before the enable's own read-back (for example OCP into a short). When that read-back finds the output off, `set_output(true)` reads register 16 as well and reports the trip, not a failed verification. If the read after the wait fails (port busy, no answer), the error adds that the output was turned on, so a script does not take it for "output not enabled".

The library offers the check after the wait as a separate call that takes the wait time, not inside `set_output`, so automation that does not want the wait is not slowed down and tests can pass zero. A trip is a library error (`ProtectionTripped(Protection)`), which the binary maps to exit code 9.

When the output is already on and a setpoint exceeds its soft limit, `on` still refuses with exit code 7, but the message says the output is already on and was left on, rather than "output not enabled".

500 ms leaves a margin over the 150-300 ms observed. A trip that happens later, for example when a load is connected afterwards, is not caught; `watch` and `status` show the protection state for that. Only `on` checks: a `set` or `preset recall` on a live output can also trip (raising the voltage with `--force`, or recalling a slot with a lower OVP or OCP), but that is out of scope here.

### Remaining crate choices

`clap` (derive) for arguments; `serde` + `serde_json` for JSON; `toml` with `#[serde(deny_unknown_fields)]` for the config file; `thiserror` in the library, with the binary mapping error kinds to exit codes; `jiff` for RFC 3339 timestamps with the local offset; `ctrlc` to set an atomic flag that the `watch` loop checks. CSV is written by hand, since every field is a number or a fixed word, so nothing needs quoting.

### Watch timing

Samples are scheduled at fixed times counted from the start (`t0 + k * interval`), not as "sleep `interval` after each sample". That way timestamps don't drift over a long log. If a sample overruns its time, the missed times are skipped, not taken in a burst.

## Risks / Trade-offs

- [Register map is not verified for the RK6006 beyond the registers checked so far] -> The values marked "no" above are checked on the hardware during implementation, with the output off and no load attached, and with the user's agreement before each write. The mock is updated to match what is found.
- [Floats rounding in setpoint input] -> Values are converted to integer device units once, and limits are compared in those units.
- [Stale bytes on the line after an interrupted process] -> Input is flushed after every lock.
- [Advisory lock only protects instances of this tool] -> Other software (for example a Python script) writing to the same port can still interleave with it. This is documented. The CRC check plus retries limit the damage to reads.
- [Auto-detect probes every CH340 port, which could disturb an unrelated device] -> Only 1a86:7523 ports are probed, with a single read of register 0. The tool tells you to set `--port` or a config value to skip probing.
- [Raw write can bypass every rule] -> It requires `--force`. It is still verified by read-back.
- [Ext-temp "no probe" detection relies on the -73 C sentinel] -> Treated as "absent" when the reading is at or below -50 C. Check with a real probe if one is available.

## Migration Plan

None. This is a new tool. Install with `cargo install --path crates/rk6006`.

## Open Questions

- ~~Maximum voltage setpoint: is it 60.00 V or slightly more?~~ The front panel of unit 15133 allows up to 61.00 V and 6.100 A; the model table uses these.
- ~~Encoding of register 16 (protection).~~ Confirmed: 1 = OVP, 2 = OCP, both tripped on hardware. The CV/CC encoding and the power, Ah, and Wh scales are confirmed as well (see the register table).
- ~~Does writing register 19 recall a preset?~~ Yes, verified on hardware: after `preset save 9` and a different `set`, `preset recall 9` brought the setpoints back, so the main approach is used and the fallback is not needed. The slot's OVP is applied too: before `preset recall 1` on unit 15133 the stored active OVP was 61.93 V (register 82), and afterwards the front panel showed M1's 62.00 V. This cannot be seen over Modbus (registers 80-83 do not follow, see the register table). OCP is applied as well: with OCP set to 0.050 A on the panel, `preset recall 1` brought the panel back to M1's 6.200 A.
- Observed during a no-load `on`: the mode register read `cc` while the output capacitor charged (0.009 A at 1-4 V) and `cv` once settled. With the encoding now confirmed under load, this reads as a short current-limited start.
- Keypad lock (register 15): it reads 1 on unit 15133 and `status` shows "locked", yet OVP, OCP and the setpoints could still be changed on the front panel. What register 15 = 1 actually blocks, and whether the tool's writes set it (it read 0 at the first probe), is not known.
