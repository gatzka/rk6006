# Open points

Change `add-rk6006-cli` is implemented; 39/43 tasks done. What is left needs
the front panel or the user's agreement (see `openspec/changes/add-rk6006-cli/tasks.md`).
Checks so far ran on unit 15133 (`/dev/ttyUSB1`); fixtures come from unit 15123.

- [ ] **4.1** Read the maximum voltage and current setpoints on the front panel; fix the model table
      (`crates/riden/src/model.rs`, now 60.00 V / 6.100 A) if it differs.
- [x] **4.4** OVP = 1 and OCP = 2 confirmed by tripping both; the flag stays latched (see design.md).
- [ ] Decide whether `on` should re-read regs 16/18 after ~300 ms: today it reports success even when
      OVP/OCP trips ~150 ms later and the device turns the output off again. Would be a spec change.
- [ ] **4.5** Update `MockTransport` to match the findings of 4.1; re-run the tests (4.4 matched).
      (4.2 needed no change: the decoder's encodings were right; `decodes_rk6006_under_load` covers it.)
- [ ] **8.2** Compare `rk6006 status` with the front panel.
- [ ] Ask whether the keypad was locked on purpose (register 15 read 0 at first, now 1). Unlock it on
      the panel, then check whether a read or a write from the tool locks it again.
- [x] Recall applies the slot's OVP and OCP (panel: OVP 61.93 -> 62.00 V, OCP 0.050 -> 6.200 A).
- [ ] Review, then `/opsx:archive`.
