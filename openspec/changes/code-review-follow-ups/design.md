# Design

## Context

See proposal.md for why. The current state this design builds on:

- `on` already checks for a trip: after the enable it waits `ON_SETTLE` (500 ms) without the lock and calls `Device::confirm_output_on`, which reads registers 16-18 and returns `Error::ProtectionTripped(Protection)` or `Error::OutputTurnedOff`. `after_enable_error` in `commands.rs` adds "the output was turned on" when that read itself fails.
- `set` and `preset_recall` read a snapshot, run the guards and write inside one `Device::session`, then read the setpoints back for the output. They never look at the output state afterwards.
- The active OVP and OCP cannot be read over Modbus (registers 80-83 only reflect the last front-panel change; see the archived add-rk6006-cli design). So the tool cannot tell whether a recall lowers them.
- Protection names exist twice: `Display for Protection` in `riden` ("over-current protection (OCP)") and `view::protection_name` in the CLI ("ocp").
- `MockTransport` advances its simulated trip from `respond()`, which also runs for a reply that `Fault::CorruptCrc` then corrupts; `off_after_enable` stays set after it fires; read ranges use `start..start + count` in `u16`.

## Goals / Non-Goals

**Goals:**
- One check after every change that can trip a protection on a live output, shared by `on` and `set`; and a `preset recall` that reports what the device does to a live output.
- A library error type that cannot express a trip of "no protection".
- A mock whose simulated trip timing is independent of retries and does not re-arm by itself.

**Non-Goals:**
- `raw write`: it bypasses every rule by design and stays unchecked.
- Making the 500 ms configurable, or a flag to skip the check.
- `#[non_exhaustive]` on `riden::Error` (decided against, see proposal.md).
- Moving `Mode` names into the library: they exist only once today.

## Decisions

### The CLI decides when to check; the library does the check

`set` works out, inside its existing session, whether the change needs a check: the output is on in the snapshot, and a new raw setpoint is above the snapshot's (`v_new > v_old` or `i_new > i_old`, compared in register units like the guards). After the session ends, so the lock is free during the wait, they call `confirm_output_on(ON_SETTLE)`, the same call `on` uses. The constant may be renamed to a name that is not specific to `on`.

*Alternative:* doing the wait inside `Device::set_setpoints` / `recall_preset`. Rejected for the same reason as for `on`: library users would pay 500 ms they did not ask for, and the lock would be held during the wait inside a session.

### Recall switches the output off, and says so

On hardware, `preset recall` on a live output turned the output off every time, with no protection set (M1, whose OCP cannot trip at 5 V, and M9). So there is no trip to wait for. `preset_recall` reads the snapshot before the recall as it does now; when the output was on, the result it prints after the read-back says that the device turned the output off (human text, `"output": false` in the JSON), and the exit code stays 0. No wait, no `confirm_output_on`, no extra request.

*Alternatives:* refusing a recall on a live output (exit 7), which prevents the surprise but changes the safety spec; or reporting it as exit 8, which would show a script an error for normal device behaviour. Both rejected by the user.

### One error helper for "the write happened, then the check failed"

`after_enable_error` becomes a helper that takes what was done ("the output was turned on", "the setpoints 5.00 V / 0.250 A were written") and appends it to every failure of the check: to a trip and to `OutputTurnedOff` because the spec requires the message to say the setpoints were written, and to a failed read because the state is then unknown. For `on`, a trip message stays as it is today (the trip already implies the enable happened). The written values come from the session's read-back, so no extra request is needed.

### A trip type without "none"

`riden` gets a `Trip` enum (`Ovp`, `Ocp`, `Other(u16)`) next to `Protection`, with `Display` (the readable text used in messages) and `Protection::trip(self) -> Option<Trip>`. `Error::ProtectionTripped` carries a `Trip`. `confirm_output_on` and `set_output` map the register through `Protection::trip`, so the `None` case is handled at the one place it can occur.

*Alternative:* keep `Protection` and document that `None` never appears. Rejected: that is the misuse the review found.

### Protection names live in `riden`

`Protection::name(self) -> &'static str` returns `none`, `ovp`, `ocp` or `unknown`, the stable short names that `status`, `watch`, CSV and JSON already print. `view::protection_name` is removed and its callers use `name()`. `Display` keeps the readable text for messages. Output does not change; the existing status/watch tests guard that.

### Mock: count only replies the caller receives

The trip countdown moves from `respond()` to `transact()` and advances only on the no-fault path, so a reply corrupted by `Fault::CorruptCrc` (and then retried) or lost to `Fault::Timeout` does not count as a read of register 18. When the trip fires, `off_after_enable` is cleared, so the next enable succeeds unless a test sets it again. Read ranges are computed in `u32`, so a read that ends at register 65535 neither overflows nor panics.

## Risks / Trade-offs

- [A script that raises the current limit step by step on a live output (for example a charging profile) gets 500 ms slower per step] → Documented in the README. Lowering steps, and steps while the output is off, are not affected. A skip flag can be added later if it is needed.
- [A script that recalls a preset while its load is powered loses the output] → The device does this on its own, also from the front panel; the output now says so and the README warns about it. Whether to refuse such a recall is left to a later change.
- [A trip later than 500 ms after the change is still not caught] → Same as for `on`; `status` and `watch` show the protection state.
- [`Error::ProtectionTripped` changes its payload type] → Only the CLI in this workspace uses it; the crate is not published.
- [The new checks need the device to trip on purpose] → OCP with the 50 ohm resistor and a low OCP set on the front panel, at 5 V (0.1 A, 0.5 W), with the user's agreement. Whether a recall applies the slot's OCP is checked with the output off: after recalling a slot with OCP 0.050 A, turning the output on at 5 V / 0.250 A should trip OCP.

## Migration Plan

None beyond the README: the `set` and `preset` sections describe the check, and the exit code 9 row no longer says "right after `on`".
