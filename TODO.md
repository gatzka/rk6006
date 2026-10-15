# Open points

Change `add-rk6006-cli` is implemented; 37/43 tasks done. What is left needs
the front panel, a load, or the user's agreement (see `openspec/changes/add-rk6006-cli/tasks.md`).

- [ ] **4.1** Read the maximum voltage and current setpoints on the front panel; fix the model table
      (`crates/riden/src/model.rs`, now 60.00 V / 6.100 A) if it differs.
- [ ] **4.2** With a load attached: verify power (regs 12-13, /100 assumed), CV/CC encoding (reg 17;
      saw `cc` during capacitor charge at no load), Ah/Wh scales (regs 38-41, /1000 assumed). Update the
      register table in `design.md`.
- [ ] **4.4** Trigger OVP safely (low threshold, no load) to check the protection encoding (reg 16),
      or record it as unverified. Needs the user's agreement to change the OVP.
- [ ] **4.5** Update `MockTransport` to match the findings of 4.1, 4.2, 4.4; re-run the tests.
- [ ] **8.2** Compare `rk6006 status` with the front panel (setpoint 15.00 V / 6.100 A, output off,
      input ~68.3 V, internal ~36 C, keypad locked).
- [ ] **8.6** Run each README example verbatim and fix any that do not work.
- [ ] Ask whether the keypad was locked on purpose (register 15 read 0 at first, now 1).
- [ ] Check whether recall also applies the slot's OVP/OCP (slot values equalled the current ones when tested).
- [ ] Decide whether to keep `crates/riden/examples/probe.rs` and `contend.rs` (read-only diagnostics).
- [ ] Review, then `/opsx:archive`.
