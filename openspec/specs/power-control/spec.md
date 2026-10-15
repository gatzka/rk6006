# power-control Specification

## Purpose

Defines how the tool changes the supply's electrical behaviour: the voltage and current setpoints, the output enable, and the stored preset slots. Every write is confirmed by reading it back.

## Requirements

### Requirement: Set voltage and current
`rk6006 set` SHALL accept `-v/--voltage <volts>`, `-i/--current <amps>`, or both, and write the matching setpoints. Giving neither SHALL be a usage error.

#### Scenario: Set both setpoints
- **WHEN** `rk6006 set -v 12.0 -i 1.5` is run and both values pass the safety limits
- **THEN** the voltage setpoint becomes 12.00 V and the current setpoint becomes 1.500 A

#### Scenario: Set voltage only
- **WHEN** `rk6006 set -v 5` is run
- **THEN** only the voltage setpoint changes, and the current setpoint stays as it was

#### Scenario: No value given
- **WHEN** `rk6006 set` is run without `-v` or `-i`
- **THEN** the tool fails with the usage error exit code and writes nothing

### Requirement: Setpoint resolution
The tool SHALL round each requested setpoint to the model's resolution (RK6006: 0.01 V, 0.001 A). It SHALL apply the safety checks to the rounded value and report the value actually set.

#### Scenario: Extra precision
- **WHEN** `rk6006 set -v 3.3049` is run
- **THEN** the voltage setpoint becomes 3.30 V and the tool reports 3.30 V

#### Scenario: Negative value
- **WHEN** `rk6006 set -v -1` is run
- **THEN** the tool fails with the usage error exit code and writes nothing

### Requirement: All-or-nothing setpoint changes
When both setpoints are requested, the tool SHALL check both against the safety limits before writing either one. If either check fails, neither setpoint SHALL be written.

#### Scenario: Current over limit
- **WHEN** `rk6006 set -v 5 -i 9` is run and 9 A exceeds the current limit
- **THEN** neither setpoint is changed and the tool fails with the "refused by safety limit" exit code

### Requirement: Write verification
After every write, the tool SHALL read the written registers back. If a value differs from what was written, it SHALL fail with the "write verification failed" exit code.

#### Scenario: Device clamps a value
- **WHEN** a written setpoint reads back with a different value
- **THEN** the tool reports the requested and the actual value and fails with the "write verification failed" exit code

### Requirement: Output enable
`rk6006 on` SHALL enable the output, and `rk6006 off` SHALL disable it. Asking for the state the output is already in SHALL succeed without error.

#### Scenario: Turn output off
- **WHEN** `rk6006 off` is run while the output is on
- **THEN** the output is disabled and the read-back confirms it

#### Scenario: Already on
- **WHEN** `rk6006 on` is run while the output is already on
- **THEN** the command succeeds and the output stays on

#### Scenario: Off is never guarded
- **WHEN** `rk6006 off` is run while the setpoints exceed the soft limits
- **THEN** the output is disabled without needing `--force`

### Requirement: Protection check after enabling
After turning the output on, `rk6006 on` SHALL wait 500 ms without holding the port lock, then read the protection and output state again. If the output has been turned off and the device reports OVP or OCP, the tool SHALL fail with the "protection tripped" exit code and name the protection. If the output has been turned off without a protection state, it SHALL fail with the "write verification failed" exit code. When the output was already on, the tool SHALL NOT wait.

#### Scenario: Protection trips right after enabling
- **WHEN** `rk6006 on` is run with the voltage setpoint above the device's OVP threshold, and the device turns the output off again within 500 ms
- **THEN** the tool reports that OVP tripped and that the output is off, and fails with the "protection tripped" exit code

#### Scenario: Output stays on
- **WHEN** `rk6006 on` is run and the output is still on 500 ms later
- **THEN** the command succeeds

### Requirement: Preset listing
`rk6006 preset list` SHALL show the stored voltage, current, OVP, and OCP values of preset slots 1 to 9.

#### Scenario: List presets
- **WHEN** `rk6006 preset list` is run
- **THEN** the output contains one entry per slot from 1 to 9 with all four values

### Requirement: Preset save
`rk6006 preset save <slot>` SHALL store the current voltage and current setpoints in the given slot (1 to 9). It SHALL leave that slot's OVP and OCP values unchanged.

#### Scenario: Save to slot 3
- **WHEN** the setpoints are 5.00 V / 0.500 A and `rk6006 preset save 3` is run
- **THEN** slot 3 holds 5.00 V / 0.500 A, and its OVP and OCP values are unchanged

#### Scenario: Invalid slot
- **WHEN** `rk6006 preset save 0` or `rk6006 preset save 10` is run
- **THEN** the tool fails with the usage error exit code and writes nothing

### Requirement: Preset recall
`rk6006 preset recall <slot>` SHALL make the given slot's values the active setpoints. Before activating the slot, the tool SHALL check its values against the same safety rules as `set`.

#### Scenario: Recall within limits
- **WHEN** slot 2 holds 3.30 V / 0.200 A and `rk6006 preset recall 2` is run
- **THEN** the active setpoints become 3.30 V / 0.200 A

#### Scenario: Recall over limit
- **WHEN** slot 4 holds 24.00 V, the voltage soft limit is 12 V, and `rk6006 preset recall 4` is run without `--force`
- **THEN** the active setpoints are unchanged and the tool fails with the "refused by safety limit" exit code
