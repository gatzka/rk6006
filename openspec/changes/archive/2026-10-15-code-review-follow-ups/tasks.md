# Tasks

## 1. Test mock (`riden`)

- [x] 1.1 Move the `off_after_enable` countdown from `respond()` to the no-fault path of `transact()`, so a reply corrupted by `Fault::CorruptCrc` or lost to `Fault::Timeout` does not count as a read of register 18; verify a new test where the enable's read-back is corrupted once, `set_output(true)` succeeds after the retry, and `confirm_output_on` then reports the trip
- [x] 1.2 Clear `off_after_enable` when the simulated trip fires; verify a test where a second enable after a trip succeeds without resetting the field
- [x] 1.3 Compute read ranges in `u32` in the mock; verify a test that reads register 65535 (count 1) without a panic in a debug build

## 2. Trip type and protection names (`riden`, CLI)

- [x] 2.1 Add `Trip` (`Ovp`, `Ocp`, `Other(u16)`) with `Display`, and `Protection::trip(self) -> Option<Trip>`; change `Error::ProtectionTripped` to carry a `Trip` and use `Protection::trip` in `set_output` and `confirm_output_on`; update the CLI error mapping; verify the existing trip tests pass with the new type and `cargo doc -p riden` builds with no warnings
- [x] 2.2 Add `Protection::name(self) -> &'static str` (`none`, `ovp`, `ocp`, `unknown`), remove `view::protection_name`, and switch `status`, `watch` and the JSON output to `name()`; verify the existing status and watch tests pass unchanged and a unit test pins the four names

## 3. Protection check after live changes (CLI)

- [x] 3.1 Turn `after_enable_error` into a helper that takes what was done and adds it to every failure of the check (a trip, `OutputTurnedOff`, a failed read), and give the 500 ms constant a name that is not specific to `on`; verify the existing `on` tests pass unchanged
- [x] 3.2 In `set`, decide inside the session whether the change raises V or I while the output is on, and after the session call `confirm_output_on` with an injectable wait; verify mock tests for: a raise that keeps the output on (exit 0), a raise that trips OCP (exit 9, message names OCP and says the setpoints were written), an output found off without a protection (exit 8, message says the setpoints were written), a lowering `set` on a live output and a `set` while off (both return without the wait, checked with a 5 s wait and an elapsed time under 1 s)
- [x] 3.3 In `preset_recall`, drop the check after the recall: when the output was on in the snapshot, the result says that the device turned the output off (human text, `"output": false` in JSON) and the exit code stays 0, with no wait; verify mock tests for a recall on a live output (exit 0, message and JSON say the output is off, no wait with a 5 s settle and an elapsed time under 1 s) and for a recall while off (no mention of the output)
- [x] 3.4 Update the README: the `set` section describes the check and its 500 ms, the `preset` section says that a recall switches the output off, and the exit code 9 row no longer says "right after `on`"; verify `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean and `openspec validate code-review-follow-ups --strict` passes

## 4. Hardware verification

- [x] 4.1 With the user's agreement and the 50 ohm resistor: the user sets OCP to 0.050 A on the panel; `set -v 5 -i 0.03`, `on` (held at 0.030 A, no trip), `set -i 0.04` (still below OCP: exit 0 after the wait), then `set -i 0.25` (current rises to about 0.1 A); verify the last one exits 9 naming OCP and saying the setpoints were written, that `--json` gives `protection_tripped` on stderr with stdout empty, and that the output is off; afterwards OCP is restored to 6.200 A
- [x] 4.2 With the user's agreement: with M9 saved at 5.00 V / 0.250 A / OCP 0.050 A and the output off, run `preset recall 9` and then `on`; verify `preset recall` exits 0 and the following `on` exits 9 naming OCP (the slot's OCP is applied by a recall), and that a recall on a live output exits 0 and says the output is off; afterwards the user restores OCP to 6.200 A on the panel

## Workflow follow-up

- Review the change (for example with `/code-review`) before archiving.
- Archive with `/opsx:archive` once the work is reviewed and merged.
