# rk6006

Command line tool and Rust library for the Riden RK6006 bench power supply,
which shows up as a USB serial port (CH340, `1a86:7523`) and speaks Modbus RTU.

```text
crates/riden    library: Modbus RTU, register map, typed device API
crates/rk6006   command line tool
```

## Install

```sh
cargo install --path crates/rk6006
```

The repository pins its Rust toolchain in `rust-toolchain.toml`. Inside the
repository, `rustup` downloads that version (with clippy, rustfmt and the
Windows target) on the first `cargo` call, whatever your default toolchain is.

## Permissions (Linux)

The tool needs read/write access to the serial device. On most distributions
the device node belongs to a group; add yourself to it and log in again:

```sh
ls -l /dev/ttyUSB0          # shows the group, e.g. uucp (Arch) or dialout (Debian/Ubuntu)
sudo usermod -aG uucp "$USER"
```

Without access, the tool exits with code 3 and says so.

## Choosing the port

First match wins:

1. `--port <path>`
2. `RK6006_PORT` environment variable
3. `port` in the config file
4. auto-detection: every CH340 (`1a86:7523`) port is asked for its model id,
   and the single one that answers as a supported Riden is used. Zero matches
   exit with code 3, several matches with code 2.

On Linux, several instances can use the port at the same time (for example a
`watch` that logs while a script changes the voltage). Each request takes a
lock for the duration of one request and response only. If the lock cannot be
obtained within 2 seconds the tool exits with code 4. Windows does not share
the port, see [Windows](#windows).

## Windows

The tool builds and runs on Windows with the same commands and options.

- Name the port as a COM port: `--port COM3` (or `RK6006_PORT=COM3`, or
  `port = "COM3"` in the config file). The COM number is shown in the Device
  Manager under "Ports (COM & LPT)". Auto-detection of the CH340 uses the same
  code as on Linux but has not been tried on Windows, so name the port if it
  does not find the supply.
- No group setup is needed, and the `uucp`/`dialout` hints do not apply.
- Windows opens a COM port exclusively, so **instances cannot share the
  port**. While a `watch` runs, any other `rk6006` command has to wait: it
  retries for 2 seconds, then exits with code 4 and says that another program
  has the port open. Short commands started from two scripts take turns. Stop
  the `watch` first if you want to change something while it logs.
- The default config file is `%APPDATA%\rk6006\config.toml`, see
  [Config file](#config-file). Check where the file is expected if a soft
  limit does not seem to apply.
- CI builds, lints and tests the Windows version, but without a device.
  Talking to a real supply from Windows has not been verified.

## Config file

The file given with `--config`, else `$XDG_CONFIG_HOME/rk6006/config.toml` when
`XDG_CONFIG_HOME` is set (on every platform), else:

| Platform | Default location |
|---|---|
| Linux, other Unix | `~/.config/rk6006/config.toml` |
| Windows | `%APPDATA%\rk6006\config.toml` |

All keys are optional; unknown keys are an error so that a typo never silently
removes a limit.

```toml
port = "/dev/serial/by-id/usb-1a86_USB_Serial-if00-port0"
baud = 115200        # default
address = 1          # default Modbus slave address
max_voltage = 12.0   # soft limit, volts
max_current = 1.5    # soft limit, amps
```

A missing default file is fine; a file named with `--config` must exist.

## Commands

Global options: `--port`, `--baud`, `--address`, `--config`, `--json`,
`--max-voltage`, `--max-current`, `--force`.

### `info`

Model, serial number, firmware, the port and link parameters in use, and the
effective soft limits with where each one came from.

```console
$ rk6006 info
Model          RK6006 (id 60066)
Serial         15133
Firmware       1.09
Port           /dev/ttyUSB0 (115200 baud, address 1)
Voltage limit  61.00 V (from model hard limit)
Current limit  6.100 A (from model hard limit)
```

### `status`

Setpoints, live readings and protection state, all from one request so the
values belong together.

```console
$ rk6006 status
Setpoint     15.00 V  6.100 A
Output       0.00 V  0.000 A  0.00 W  (off, CV)
Input        68.34 V
Protection   none
Keypad       locked
Temperature  internal 35 C, external not connected
Energy       0.000 Ah  0.000 Wh
```

With `--json` the external temperature is `null` when no probe is connected.

### `set [-v <volts>] [-i <amps>]`

Changes the voltage and/or current setpoint and prints the values read back
from the device. Values are rounded to the device's resolution (0.01 V,
0.001 A). Both values are checked against the safety limits before either is
written. When both change, the decrease is written first.

While the output is on, a `set` that raises the voltage (only with `--force`)
or the current can make the device's OVP or OCP trip. Such a `set` waits
500 ms and checks that the output is still on. If a protection tripped, it
exits with code 9 and names it; the new setpoints stay written, and the
message says so. A `set` that only lowers values, or any `set` while the
output is off, does not wait.

```console
$ rk6006 set -v 5 -i 0.5
voltage setpoint 5.00 V
current setpoint 0.500 A
```

### `on` / `off`

Turns the output on or off. Asking for the state it is already in is not an
error. `on` first checks the active setpoints against the soft limits (they
may have been changed on the front panel); `off` is never blocked.

The device's own OVP and OCP can switch the output off again as soon as the
voltage rises or current flows. So after turning the output on, `on` waits
500 ms and checks that it is still on. If a protection tripped, `on` names it
and exits with code 9; if the output went off for another reason, it exits
with code 8.

```console
$ rk6006 on            # with 6.00 V set and OVP at 5.00 V on the front panel
error: the output turned itself off: over-voltage protection (OVP) tripped (check the setpoints and the load against the OVP and OCP values on the front panel)
$ echo $?
9
```

### `preset list | save <slot> | recall <slot>`

Slots 1 to 9. `save` stores the active voltage and current and leaves the
slot's OVP and OCP alone. `recall` makes a slot the active setting and follows
the same safety rules as `set`. Like recall on the front panel, it also makes
the slot's OVP and OCP active, which can raise them; the safety rules only
check the voltage and current.

The device switches the output off whenever a preset is recalled, as it does
on its front panel. If the output was on, `recall` says so
(`the device turned the output off`, and `"output": false` in JSON) and exits
with 0. Turn the output on again with `rk6006 on`.

```console
$ rk6006 preset list
M1  5.00 V  6.100 A  OVP 62.00 V  OCP 6.200 A
...
```

### `watch [--interval <time>] [--count <n>] [--format human|csv|json]`

Prints a sample of the output voltage, current, power, mode, output state,
protection state and accumulated Ah/Wh every `--interval` (default `500ms`;
`2s`, `0.25s` and bare seconds also work) until interrupted, or until
`--count` samples were printed. Each sample is stamped with an RFC 3339 time.
`--json` is the same as `--format json` (one object per line).

```console
$ rk6006 watch --format csv --count 3
timestamp,voltage_out,current_out,power_out,mode,output,protection,ah,wh
2026-10-14T21:21:42.166+02:00,0.00,0.000,0.00,cv,off,none,0.000,0.000
2026-10-14T21:21:42.666+02:00,0.00,0.000,0.00,cv,off,none,0.000,0.000
2026-10-14T21:21:43.166+02:00,0.00,0.000,0.00,cv,off,none,0.000,0.000
```

Units in CSV and JSON are volts, amps, watts, amp-hours and watt-hours.
Samples are taken on a fixed grid, so timestamps do not drift over a long
log. A failed sample is reported on stderr and skipped; after 5 failures in a
row `watch` exits with that error's exit code. Ctrl-C ends it cleanly with
exit code 0, and so does a closed pipe (`| head`).

The device needs about 140 ms to answer, so an interval below that simply
samples as fast as the device allows. Now and then the device does not answer
the first request after the port is opened; the retry costs a 500 ms timeout,
and `watch` then skips its first sample time. Other commands can run alongside:

```sh
rk6006 watch --format csv > log.csv &
rk6006 set -v 5            # takes its turn on the port
```

### `raw read <register> [count]`

Reads 1 to 125 holding registers. Numbers may be decimal or `0x` hex. Works
without checking the model, which makes it useful for exploring.

```console
$ rk6006 raw read 0
reg   0 = 60066  (0xeaa2)
$ rk6006 --json raw read 8 2
{"registers":[{"register":8,"value":1500},{"register":9,"value":6100}]}
```

### `raw write <register> <value>`

Writes one register and reads it back. It bypasses every safety rule, so it
is refused (exit code 7) unless `--force` is given.

```console
$ rk6006 raw write 8 500
error: raw write bypasses all safety limits; use --force to write anyway
$ echo $?
7
```

## Safety limits

Writes change real electrical output, so the tool protects against typos and
runaway scripts.

| Rule | Overridable with `--force`? |
| --- | --- |
| A setpoint above the model's hard limit (RK6006: 61.00 V, 6.100 A) is refused. | no |
| A setpoint above the soft limit is refused. | yes |
| Raising the voltage setpoint while the output is on is refused. | yes |
| Turning the output on while a setpoint is above the soft limit (for example one set on the front panel) is refused. | yes |

Soft limits come from the first of: `--max-voltage` / `--max-current`,
`RK6006_MAX_VOLTAGE` / `RK6006_MAX_CURRENT`, the config file's `max_voltage` /
`max_current`, and finally the hard limit. A soft limit above the hard limit
is capped to it. Lowering the voltage, changing the current, and turning the
output off are never blocked by the live-output rule.

Refusals exit with code 7, name the limit and where it came from, and write
nothing.

```console
$ rk6006 set -v 20 --max-voltage 12
error: voltage 20.00 V exceeds the soft limit of 12.00 V (from command line flag); use --force to override
$ echo $?
7
$ rk6006 on --max-voltage 5      # with 15.00 V set on the device
error: the voltage setpoint 15.00 V exceeds the soft limit of 5.00 V (from command line flag); output not enabled; use --force to override
$ rk6006 set -v 70 --force
error: voltage 70.00 V exceeds the RK6006 hard limit of 61.00 V; --force cannot override this
```

Raising the voltage of a live output is refused the same way:

```console
$ rk6006 on
output on
$ rk6006 set -v 6                # while 5.00 V is set and the output is on
error: the output is on; raising the voltage from 5.00 V to 6.00 V is refused (lower it, turn the output off first, or use --force to override)
```

## Output and exit codes

Human readable text by default. With `--json` every command prints exactly
one JSON object to stdout (`watch` prints one per line). Errors always go to
stderr; with `--json` they are one object such as
`{"error":{"kind":"safety_refused","message":"..."}}` and stdout stays empty.

| Code | Meaning |
| --- | --- |
| 0 | success |
| 1 | internal error |
| 2 | usage or config error |
| 3 | device not found, or port cannot be opened (also permission denied) |
| 4 | port busy (Linux: lock not obtained; Windows: another program has the port open) |
| 5 | no response from the device |
| 6 | device or protocol error (bad CRC, Modbus exception, unsupported model) |
| 7 | refused by a safety limit |
| 8 | write verification failed (value read back differs) |
| 9 | the output protection (OVP or OCP) tripped right after `on` or a raising `set` on a live output |
