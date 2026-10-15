# safety-limits Specification

## Purpose

Prevents a typo, a wrong config, or a runaway script from applying a dangerous voltage or current. The tool enforces the model's hard limits, configurable soft limits, and a rule against raising the voltage while the output is live. `--force` is the explicit override.

## Requirements

### Requirement: Hard limits
The tool SHALL refuse any setpoint above the model's hard limits (RK6006: 61.00 V, 6.100 A), even when `--force` is given.

#### Scenario: Above hard limit with force
- **WHEN** `rk6006 set -v 65 --force` is run on an RK6006
- **THEN** nothing is written and the tool fails with the "refused by safety limit" exit code

### Requirement: Soft limit sources
The tool SHALL take each soft limit (voltage and current separately) from the first source that sets it, in this order: `--max-voltage`/`--max-current`, `RK6006_MAX_VOLTAGE`/`RK6006_MAX_CURRENT`, the config keys `max_voltage`/`max_current`. With no source, the soft limit equals the hard limit.

#### Scenario: Flag overrides config
- **WHEN** the config file sets `max_voltage = 12` and `--max-voltage 24` is given
- **THEN** the voltage soft limit is 24 V

#### Scenario: Nothing configured
- **WHEN** no soft limit is configured anywhere
- **THEN** the soft limits equal the hard limits

#### Scenario: Soft limit above hard limit
- **WHEN** `--max-voltage 100` is given on an RK6006
- **THEN** the effective voltage limit is 61 V

### Requirement: Setpoints above soft limit refused
A `set` or `preset recall` that would make a setpoint exceed its soft limit SHALL be refused unless `--force` is given.

#### Scenario: Voltage over soft limit
- **WHEN** the voltage soft limit is 12 V and `rk6006 set -v 15` is run
- **THEN** nothing is written, the tool fails with the "refused by safety limit" exit code, and the message names the limit and where it came from

#### Scenario: Forced over soft limit
- **WHEN** the voltage soft limit is 12 V and `rk6006 set -v 15 --force` is run
- **THEN** the voltage setpoint becomes 15.00 V

### Requirement: No voltage increase on a live output
While the output is on, a `set` or `preset recall` that would raise the voltage setpoint SHALL be refused unless `--force` is given. Lowering the voltage, and any change to the current setpoint, SHALL be allowed.

#### Scenario: Raise while on
- **WHEN** the output is on at 5.00 V and `rk6006 set -v 6` is run
- **THEN** nothing is written and the tool fails with the "refused by safety limit" exit code

#### Scenario: Lower while on
- **WHEN** the output is on at 5.00 V and `rk6006 set -v 3.3` is run
- **THEN** the voltage setpoint becomes 3.30 V

#### Scenario: Raise while off
- **WHEN** the output is off at 5.00 V and `rk6006 set -v 6` is run within the soft limit
- **THEN** the voltage setpoint becomes 6.00 V

### Requirement: Enabling output checks current setpoints
Before enabling the output, `rk6006 on` SHALL read the active setpoints and refuse, unless `--force` is given, if either one exceeds its soft limit. This catches setpoints changed on the front panel.

#### Scenario: Setpoint raised on front panel
- **WHEN** the voltage soft limit is 12 V, the setpoint was set to 30 V on the front panel, and `rk6006 on` is run
- **THEN** the output stays off and the tool fails with the "refused by safety limit" exit code

### Requirement: Effective limits are visible
`rk6006 info` SHALL report the effective voltage and current limits and the source of each (flag, environment, config file, or hard limit).

#### Scenario: Show limits
- **WHEN** `max_voltage = 12` is set in the config file and `rk6006 info` is run
- **THEN** the output shows a voltage limit of 12 V from the config file and a current limit of 6.1 A from the hard limit
