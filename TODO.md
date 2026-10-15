# Open points

Change `add-rk6006-cli` is implemented; 45/45 tasks done. What is left needs
the front panel or the user's agreement (see `openspec/changes/add-rk6006-cli/tasks.md`).
Checks so far ran on unit 15133 (`/dev/ttyUSB1`); fixtures come from unit 15123.

- [x] **4.1** Panel allows up to 61.00 V / 6.100 A; model table raised from 60.00 V to 61.00 V.
- [x] **4.4** OVP = 1 and OCP = 2 confirmed by tripping both; the flag stays latched (see design.md).
- [x] **8.7** Implement the protection check after `on` (wait 500 ms, exit 9 on OVP/OCP; see design.md).
- [x] **8.8** Verified on hardware: `on` exits 9 naming OVP; `--json` gives `protection_tripped` on stderr.
- [x] **4.5** Mock matches all findings (recall, enable clears reg 16, trip simulation).
- [x] **8.2** `rk6006 status` matches the front panel (5.00 V / 0.250 A set, off, OVP shown).
- [x] Keypad lock recorded as an open question in design.md (what register 15 = 1 blocks is unknown).
- [x] Recall applies the slot's OVP and OCP (panel: OVP 61.93 -> 62.00 V, OCP 0.050 -> 6.200 A).
- [ ] Review, then `/opsx:archive`.
