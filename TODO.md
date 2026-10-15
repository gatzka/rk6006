# Open points

Change `add-rk6006-cli` is implemented; 39/43 tasks done. What is left needs
the front panel or the user's agreement (see `openspec/changes/add-rk6006-cli/tasks.md`).
Checks so far ran on unit 15133 (`/dev/ttyUSB1`); fixtures come from unit 15123.

- [ ] **4.1** Read the maximum voltage and current setpoints on the front panel; fix the model table
      (`crates/riden/src/model.rs`, now 60.00 V / 6.100 A) if it differs.
- [ ] **4.4** Trigger OVP and OCP with the 50 ohm resistor to check the protection encoding (reg 16):
      the user sets OVP (e.g. 5 V) or OCP (e.g. 0.05 A) low on the panel, the tool turns the output on
      above it, and the user restores the old values (OVP 61.93 V, OCP 6.200 A). Also note whether
      the panel change shows up in reg 82/83.
- [ ] **4.5** Update `MockTransport` to match the findings of 4.1 and 4.4; re-run the tests.
      (4.2 needed no change: the decoder's encodings were right; `decodes_rk6006_under_load` covers it.)
- [ ] **8.2** Compare `rk6006 status` with the front panel.
- [ ] Ask whether the keypad was locked on purpose (register 15 read 0 at first, now 1). Unlock it on
      the panel, then check whether a read or a write from the tool locks it again.
- [ ] Check on the panel whether `preset recall 1` applied M1's OVP: 62.00 V means yes, 61.93 V means
      no. It cannot be read over Modbus (regs 80-83 do not follow, see design.md).
- [ ] Review, then `/opsx:archive`.
