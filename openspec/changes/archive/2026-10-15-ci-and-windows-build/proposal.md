# Proposal

## Why

Nothing checks a pull request today: fmt, clippy and the tests run only when someone remembers to run them locally. The tool should also run on Windows, but it does not even compile there, because the port lock (`flock`) and the pty test are Unix-only. Building on Windows without further changes would also go wrong in two quieter ways: a COM port held by a running `watch` would be reported as "device not found" (the `serialport` crate reports a port in use and a missing port the same way), and the config file, and with it any soft limit, would never be found because `HOME` is usually not set.

## What Changes

- A `rust-toolchain.toml` pins Rust 1.99.0 with `clippy`, `rustfmt` and the `x86_64-pc-windows-msvc` target. Local builds, CI and a later devcontainer use the same compiler and the same lints. The code is brought up to 1.99's clippy (it is clean on 1.95 today). The pin is not a minimum supported version.
- A GitHub Actions workflow runs on every pull request and on pushes to `main`. It runs `cargo fmt --check` on Linux, and `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` on both `ubuntu-latest` and `windows-latest`, all with the pinned toolchain.
- `riden` builds on Windows. The `flock` port lock and the workaround for the `serialport` crate's own lock stay Unix-only; on Windows the port is opened exclusively and the lock does nothing. `libc` becomes a Unix-only dependency.
- On Windows, several instances cannot share the port. A second instance that finds the COM port in use keeps trying to open it for up to the lock timeout (2 s), so short commands from two scripts take turns. If the port is still in use after that, it fails with the "port busy" exit code (4) and a message that another program has the port open, instead of "device not found" (3).
- On Windows, the default config file is `%APPDATA%\rk6006\config.toml`. `XDG_CONFIG_HOME` still comes first when it is set, on every platform. Linux does not change.
- Unix-only tests (pty port sharing, `flock` lock tests, the unreadable port test) are compiled only on Unix. The CLI tests that use a nonexistent port keep expecting exit 3 on Windows.
- The README gets a Windows section: COM port names, no port sharing, config location.

## Capabilities

### New Capabilities

None. The CI workflow is project tooling, not behaviour of the tool, so it gets no spec.

### Modified Capabilities

- `cli-conventions`: the config file location gains the Windows default; the "port permission denied" scenario becomes Unix-only, and a new scenario says that a COM port in use exits with the "port busy" code.
- `device-communication`: shared port access between processes becomes a Unix guarantee; on Windows the port is opened exclusively, and a port held by another process is reported as busy.

## Impact

- New `rust-toolchain.toml` and `.github/workflows/ci.yml`.
- Developers: the first `cargo` call in the repository makes rustup download 1.99.0 with the pinned components and target, whatever their default toolchain is. `cargo install --path crates/rk6006` run inside the repository uses the pin too.
- `crates/riden`: `Cargo.toml` (`libc` under `cfg(unix)`; `windows-sys` under `cfg(windows)`, already in the dependency tree through `serialport`), `src/lock.rs`, `src/serial.rs` (`TTYPort`/`AsRawFd` vs. the Windows port type, busy detection), `src/error.rs` (the `Busy` message on Windows), `tests/pty.rs`.
- `crates/rk6006`: `src/config.rs` (`default_path`), `tests/cli.rs`.
- README: install and permissions sections, a new Windows section, the config file location.
- No change for Linux users: same config path, same sharing, same exit codes.
- Windows behaviour against a real supply cannot be checked in CI (hosted runners have no COM ports). A manual check on a Windows machine with the RK6006 attached is up to the user.
