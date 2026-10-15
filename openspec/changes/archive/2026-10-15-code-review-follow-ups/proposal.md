# Proposal

## Why

The code review of the `on` protection check (pull request #1) left five points open. The one users can hit: a `set` can also make OVP or OCP trip on a live output, by raising the voltage or current, and today it reports success while the device has already turned the output off. Checking `preset recall` the same way turned out to be pointless: the device switches the output off on every recall (seen on hardware with M1 and M9, no protection set), so a recall has a different, surprising effect that nothing reports. The other four points make the library's error type and the test mock easy to misuse, and keep the same names in two places.

## What Changes

- While the output is on, a `set` that raises the voltage or current setpoint waits 500 ms after the write and checks the output again, as `on` does. A tripped OVP or OCP fails with the "protection tripped" exit code (9) and names the protection; an output turned off for another reason fails with exit code 8. The setpoints stay written in both cases, and the message says so.
- A `set` that only lowers setpoints, and any change while the output is off, stays as it is: no wait, no extra read.
- `preset recall` on a live output is not checked for a trip. It succeeds with exit code 0, and its output says that the device turned the output off (human text, and `"output": false` in JSON). The README warns that a recall switches the output off.
- `riden`: `Error::ProtectionTripped` carries a trip type that can only be OVP, OCP or an unknown code, so a trip of "no protection" can no longer be built. **BREAKING** for code that matches on `ProtectionTripped(Protection::…)`; the crate is unpublished and only the CLI uses it. `riden::Error` stays exhaustive on purpose (no `#[non_exhaustive]`): the CLI's exhaustive match is what makes every new library error get an exit code.
- One place names the protection states: the short names used by `status`, `watch` and JSON (`none`, `ovp`, `ocp`, `unknown`) move into `riden` next to the readable text. Output does not change.
- `MockTransport`: a simulated trip lands on the intended read even when a response is corrupted and retried, fires once instead of re-arming on every later enable, and reads near register 65535 no longer overflow.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `power-control`: adds a requirement that a `set` raising a setpoint on a live output checks the output afterwards, like `on` already does, and a requirement that `preset recall` reports that the output was turned off.

## Impact

- `crates/rk6006/src/commands.rs` (`set`, `preset_recall`), `crates/rk6006/src/view.rs`, `crates/rk6006/src/error.rs`.
- `crates/riden/src/error.rs`, `snapshot.rs`, `control.rs`, `mock.rs`; public API change to `Error::ProtectionTripped`.
- README: the `set` and `preset` sections, and the exit code 9 row, which today says "right after `on`".
- Scripts: a raising `set` on a live output takes about 500 ms longer and can now exit 9 or 8 where it used to exit 0 with the output off. A `preset recall` on a live output now says that the output is off; its exit code does not change.
- Hardware checks with the user's agreement: trip OCP with the 50 ohm resistor by raising the current limit of a live output (done), and check that a recall applies the slot's OCP, with the output off.
