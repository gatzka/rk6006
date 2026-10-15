## MODIFIED Requirements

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

## ADDED Requirements

### Requirement: Waiting for a port in use on Windows
On Windows, when the port cannot be opened because another program has it open, the tool SHALL keep trying to open it for up to the lock timeout. If the port is still in use after that, it SHALL fail with the "port busy" exit code.

#### Scenario: Short overlap
- **WHEN** on Windows, a second instance is started while a first instance runs a command that finishes within the lock timeout
- **THEN** the second instance opens the port after the first one has closed it, and succeeds

#### Scenario: Port held for longer than the lock timeout
- **WHEN** on Windows, another program keeps the port open for longer than the lock timeout
- **THEN** the tool fails with the "port busy" exit code once the lock timeout has passed
