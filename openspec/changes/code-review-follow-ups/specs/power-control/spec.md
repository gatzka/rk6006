# Spec Delta

## ADDED Requirements

### Requirement: Protection check after changes on a live output
While the output is on, `rk6006 set` that raises the voltage or the current setpoint SHALL wait 500 ms after writing, without holding the port lock, and then read the protection and output state again. A `set` that only lowers setpoints, and any `set` while the output is off, SHALL NOT wait.

#### Scenario: Raise that keeps the output on
- **WHEN** the output is on at 5.00 V / 0.100 A, `rk6006 set -i 0.2` is run, and the output is still on 500 ms later
- **THEN** the command succeeds and reports the setpoints read back from the device

#### Scenario: Lowering on a live output
- **WHEN** the output is on at 5.00 V and `rk6006 set -v 3.3` is run
- **THEN** the command succeeds without the 500 ms wait

#### Scenario: Change while the output is off
- **WHEN** the output is off and `rk6006 set -v 12` is run within the limits
- **THEN** the command succeeds without the 500 ms wait

### Requirement: Reporting a trip after a live change
If the check after a live `set` finds that OVP or OCP turned the output off, the tool SHALL fail with the "protection tripped" exit code and name the protection. If it finds the output off without a protection state, the tool SHALL fail with the "write verification failed" exit code. In both cases the message SHALL say that the new setpoints were written.

#### Scenario: Raising the current limit trips OCP
- **WHEN** the output is on and held at 0.030 A by its current limit, OCP is 0.050 A, and `rk6006 set -i 0.25` lets the current rise above OCP
- **THEN** the tool reports that OCP tripped, that the output is off, and that the current setpoint 0.250 A was written, and fails with the "protection tripped" exit code

#### Scenario: Output turned off without a protection
- **WHEN** the output is found off after a raising `set` on a live output, and no protection is reported
- **THEN** the tool fails with the "write verification failed" exit code and says the setpoints were written

### Requirement: Recall turns the output off
The device switches the output off whenever a preset is recalled. When the output was on before a recall, `rk6006 preset recall` SHALL succeed and SHALL say that the device turned the output off. It SHALL NOT wait for or report a protection trip.

#### Scenario: Recall on a live output
- **WHEN** the output is on and `rk6006 preset recall 3` is run within the limits
- **THEN** the active setpoints become the slot's, the command exits with 0, and its output says that the output is now off, with `"output": false` in the JSON result

#### Scenario: Recall while the output is off
- **WHEN** the output is off and `rk6006 preset recall 3` is run
- **THEN** the command exits with 0 and does not mention the output
