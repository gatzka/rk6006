# device-communication Specification

## Purpose

Defines how the tool finds the power supply's serial port, exchanges Modbus RTU requests with it, identifies the model, shares the port safely between processes, and exposes raw register access for diagnostics.

## Requirements

### Requirement: Port selection order
The tool SHALL choose the serial port from the first source that provides one, in this order: the `--port` option, the `RK6006_PORT` environment variable, the `port` key of the config file, and finally auto-detection.

#### Scenario: Explicit port wins
- **WHEN** `--port /dev/ttyUSB1` is given and `RK6006_PORT=/dev/ttyUSB0` is set
- **THEN** the tool uses `/dev/ttyUSB1`

#### Scenario: Environment variable over config
- **WHEN** no `--port` is given, `RK6006_PORT=/dev/ttyUSB0` is set, and the config file sets `port = "/dev/ttyUSB2"`
- **THEN** the tool uses `/dev/ttyUSB0`

### Requirement: Port auto-detection
When no port is configured, the tool SHALL look at all serial ports whose USB vendor and product ID is 1a86:7523 and read the model ID from each. It SHALL use the single port that reports a supported model.

#### Scenario: One supply attached
- **WHEN** no port is configured and exactly one CH340 port answers with a supported model ID
- **THEN** the tool uses that port

#### Scenario: No supply found
- **WHEN** no port is configured and no candidate port answers with a supported model ID
- **THEN** the tool fails with the "device not found" exit code and a message that suggests `--port`

#### Scenario: Several supplies found
- **WHEN** no port is configured and more than one candidate port answers with a supported model ID
- **THEN** the tool fails with the usage error exit code, lists the matching ports, and asks for `--port`

### Requirement: Serial link parameters
The tool SHALL talk to the device with 8 data bits, no parity, and 1 stop bit. The baud rate defaults to 115200 and the Modbus slave address to 1. The `--baud` and `--address` options and the matching config keys override them.

#### Scenario: Default parameters
- **WHEN** neither baud rate nor address is configured
- **THEN** the tool talks at 115200 baud, 8N1, to slave address 1

#### Scenario: Custom baud rate
- **WHEN** `--baud 9600` is given
- **THEN** the tool talks at 9600 baud

### Requirement: Response validation
The tool SHALL reject any response whose CRC is wrong, whose slave address or function code does not match the request, or whose length is wrong. A Modbus exception response SHALL be reported together with its exception code.

#### Scenario: Corrupted response
- **WHEN** the device's response has an invalid CRC on every attempt
- **THEN** the tool fails with the device error exit code and does not use any value from that response

#### Scenario: Exception response
- **WHEN** the device answers with a Modbus exception
- **THEN** the tool fails with the device error exit code and the message names the exception code

### Requirement: Response timeout
If the device does not send a complete response within the response timeout, the tool SHALL treat the request as failed. It SHALL retry a few times before reporting the failure.

#### Scenario: Device silent
- **WHEN** the device never answers (for example, it is powered off or set to a different interface)
- **THEN** the tool fails with the "no response" exit code, and the message mentions checking the baud rate and the device's interface setting

### Requirement: Model identification
Before any non-raw operation, the tool SHALL read the model ID from register 0 and use it to choose the register scaling and hard limits. If the model is not supported, it SHALL refuse to continue.

#### Scenario: Supported model
- **WHEN** register 0 reads 60066
- **THEN** the tool treats the device as an RK6006 (voltage in 0.01 V steps, current in 0.001 A steps)

#### Scenario: Unsupported model
- **WHEN** register 0 reads an ID the tool does not know
- **THEN** the tool fails with the device error exit code, the message shows the reported ID, and nothing is written to the device

### Requirement: Shared port access between processes
On Linux and other Unix systems, the tool SHALL open the port without claiming it exclusively, and SHALL hold an exclusive advisory lock on the port only while a request and its response are in progress, so that other instances can use the port in between. On Windows, the tool SHALL open the port exclusively and keep it open until it exits; there is no separate lock, and no other instance can use the port in the meantime.

#### Scenario: Status while watching
- **WHEN** on Linux, `rk6006 watch` is running and `rk6006 status` is started in another terminal
- **THEN** `status` succeeds, and neither process receives the other's responses

#### Scenario: Lock not obtainable
- **WHEN** the lock cannot be obtained within the lock timeout
- **THEN** the tool fails with the "port busy" exit code

#### Scenario: Status while watching on Windows
- **WHEN** on Windows, `rk6006 watch` is running and `rk6006 status` is started in another terminal
- **THEN** `status` fails with the "port busy" exit code, and `watch` keeps running and keeps receiving its own responses

### Requirement: Atomic check-and-write sequences
When a command reads device state to decide whether or what to write, it SHALL hold the port lock from that read until its last write and read-back are finished.

#### Scenario: Two concurrent setters
- **WHEN** two instances run `set -v` at the same time while the output is on
- **THEN** each one's safety check and write are evaluated against a state the other cannot change in between

### Requirement: Raw register read
`rk6006 raw read <register> [count]` SHALL read `count` holding registers (default 1, at most 125) starting at `register`. It SHALL print each register number with its value in decimal and in hex. It SHALL work without model identification.

#### Scenario: Read the model register
- **WHEN** `rk6006 raw read 0` is run against an RK6006
- **THEN** the output shows register 0 with value 60066 (0xeaa2)

#### Scenario: Count too large
- **WHEN** `rk6006 raw read 0 200` is run
- **THEN** the tool fails with the usage error exit code and sends no request

### Requirement: Raw register write
`rk6006 raw write <register> <value>` SHALL write one holding register. It SHALL be refused unless `--force` is given, because it bypasses all safety limits.

#### Scenario: Raw write without force
- **WHEN** `rk6006 raw write 8 500` is run without `--force`
- **THEN** nothing is written and the tool fails with the "refused by safety limit" exit code

#### Scenario: Raw write with force
- **WHEN** `rk6006 raw write 8 500 --force` is run
- **THEN** register 8 is written with 500 and the value is read back and verified

### Requirement: Waiting for a port in use on Windows
On Windows, when the port cannot be opened because another program has it open, the tool SHALL keep trying to open it for up to the lock timeout. If the port is still in use after that, it SHALL fail with the "port busy" exit code.

#### Scenario: Short overlap
- **WHEN** on Windows, a second instance is started while a first instance runs a command that finishes within the lock timeout
- **THEN** the second instance opens the port after the first one has closed it, and succeeds

#### Scenario: Port held for longer than the lock timeout
- **WHEN** on Windows, another program keeps the port open for longer than the lock timeout
- **THEN** the tool fails with the "port busy" exit code once the lock timeout has passed
