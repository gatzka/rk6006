# Design

## Context

See proposal.md for why. The current state this design builds on:

- `riden::lock::PortLock` wraps `libc::flock` on a `RawFd`. `SerialTransport` holds a `serialport::TTYPort` (from `open_native`), opens with `.exclusive(false)`, retries the open for `lock_timeout` while the crate's own shared `flock` collides (`is_lock_conflict`), and then releases that shared lock.
- `Device` opens one `SerialTransport` and keeps it until it is dropped, so `watch` holds the port for as long as it runs.
- `serialport` 4.10.1: `open_native` returns `TTYPort` on Unix and `COMPort` on Windows; `exclusive()` exists only on Unix; on Windows the port is always opened with share mode 0. Its Windows error mapping turns `ERROR_ACCESS_DENIED`, `ERROR_FILE_NOT_FOUND` and `ERROR_PATH_NOT_FOUND` into the same `ErrorKind::NoDevice`, with only the localized system message to tell them apart. Converted to `io::Error`, all three become `NotFound`.
- `config::default_path(xdg, home)` is a pure function with unit tests; `load` feeds it `XDG_CONFIG_HOME` and `HOME`.
- Locally `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` are clean on Linux with Rust 1.95.0, and no test needs a device. The latest stable is 1.99.0 (2026-09-28). The repository has no `rust-toolchain.toml` and no `rust-version`.
- A devcontainer for development is planned as a separate change. It covers the toolchain only (no access to the supply from inside the container) and is meant to use the same toolchain as CI.

## Goals / Non-Goals

**Goals:**
- Every pull request shows a pass or fail for fmt, clippy and tests on Linux and Windows.
- Linux behaviour and code paths stay exactly as they are; the Windows parts sit behind `cfg` next to them.
- On Windows, "port in use" is told apart from "port missing" by the OS error code, not by message text.
- As much of the Windows behaviour as possible is checked in CI without a COM port.

**Non-Goals:**
- Port sharing between processes on Windows (a named mutex instead of `flock`). That is a later change if it turns out to be needed.
- macOS in CI, release binaries, `cargo audit`/`cargo deny`.
- An MSRV: the toolchain pin says which compiler the project is developed and checked with, not the oldest one it supports. `rust-version` stays unset.
- Automatic toolchain bumps (Renovate or similar).
- A way to show the resolved config path (`--help` or a `config path` subcommand). Worth a follow-up, since the Windows path is new.
- Running against real hardware in CI.

## Decisions

### One toolchain pin for local work, CI and the devcontainer

`rust-toolchain.toml` at the repository root:

```toml
[toolchain]
channel = "1.99.0"
components = ["clippy", "rustfmt"]
targets = ["x86_64-pc-windows-msvc"]
profile = "minimal"
```

The exact version (not `stable`) makes a pull request's result depend only on its own diff: a new clippy lint in a new release cannot turn CI red overnight. The Windows target is listed because rustup treats `1.99.0` as a toolchain of its own. A target added to `stable` is not available under the pin, and the local `cargo clippy --target x86_64-pc-windows-msvc` check would break without it. On the Windows runner it is the host target and costs nothing; on Linux runners it is one extra download of the Windows standard library.

Bumping is manual: one pull request per bump, which changes the channel and fixes whatever the new clippy reports in the same pull request. The move from 1.95 to 1.99 is the first such bump and is part of this change.

*Alternatives:* `channel = "stable"` keeps up automatically, but local, CI and devcontainer builds can each get a different compiler, and lint failures arrive unasked. No pin, with a version only in the workflow, would leave local and devcontainer builds on whatever compiler is installed.

### Platform code sits behind `cfg` in the two `riden` files that need it

`lock.rs` keeps the `flock` implementation under `#[cfg(unix)]` and gets a `#[cfg(windows)]` `PortLock` whose `acquire` and `release` succeed without doing anything: the exclusive open already keeps every other process out. The `Transport::lock`/`unlock` callers do not change, so sessions, retries and the input buffer clearing after `lock` behave the same on both systems. `serial.rs` picks the port type per platform (`TTYPort` / `COMPort`, both from `open_native`) and keeps `.exclusive(false)`, the shared-lock release and `is_lock_conflict` Unix-only. `libc` moves to `[target.'cfg(unix)'.dependencies]`.

*Alternatives:* a `platform` module that hides both systems behind one trait; more structure than two short `cfg` blocks need. `Box<dyn SerialPort>` from `open()`; it would drop the `AsRawFd` the Unix lock needs and buys nothing on Windows.

### "In use" on Windows comes from a probe with the raw error code

When `serialport`'s open fails on Windows, `serial.rs` opens the same path once more itself with `CreateFileW` (share mode 0, through `windows-sys`, the version `serialport` already pulls in) and reads `GetLastError()`. `ERROR_ACCESS_DENIED` (what a COM port in use gives) and `ERROR_SHARING_VIOLATION` (what a file held exclusively gives) count as "in use": the open loop sleeps and retries until `lock_timeout`, then returns `Error::Busy`, exactly like the Unix lock conflict path. A successful probe (whose handle is closed at once) means the port came free between the failed open and the probe: the open is then tried again at once, once. If that retry fails and the probe again finds the port free, or the probe fails with any other code, the original open error is reported as today. The mapping from a Win32 code to "in use or not", and the choice of what to do next (wait, busy, retry now, fail), are small pure functions with their own unit tests.

*Alternatives:*
- Matching the error message: rejected, it is localized ("Zugriff verweigert").
- Checking whether the port name appears in `available_ports()`: no `unsafe`, but it depends on enumeration listing every port that `CreateFileW` can open (not true for every virtual port) and is slower.
- Opening the port with `CreateFileW` ourselves and handing the handle to `COMPort::from_raw_handle`: one open instead of two, but it skips the DCB setup that `serialport` does in `open`, and we would have to copy it.
- `io::Error::last_os_error()` right after the failed open: `serialport` calls `FormatMessageW` in between, so the code may already be gone.

### The `Busy` error keeps its variant, with a Windows message

`Error::Busy(Duration)` stays the one "port busy" error, so the CLI keeps mapping it to exit code 4 without change. On Windows its message says that another program has the port open (and for how long the tool waited) instead of mentioning the port lock. The CLI's permission hint for `uucp`/`dialout` stays as it is: on Windows `serialport` never produces `PermissionDenied`, so the hint cannot appear there.

### Config path: `XDG_CONFIG_HOME` first, then a per-platform default

`default_path` takes the platform as an argument and gets `APPDATA` as a third input: with `XDG_CONFIG_HOME` set (and not empty) it wins everywhere; otherwise Unix uses `HOME/.config`, Windows uses `APPDATA`. An unset or empty `APPDATA` means no default file, the same as an unset `HOME` today. `load` passes the platform it was compiled for. Because the platform is a parameter, the unit tests check the Windows rules on Linux too, and the other way round.

Keeping `XDG_CONFIG_HOME` first on Windows also keeps the `cli.rs` trick that points it at `/nonexistent`, so a developer's own config stays out of the tests on both systems.

*Alternative:* the `dirs` crate. It returns the same `%APPDATA%` (Roaming) path, but adds a dependency and would not let `XDG_CONFIG_HOME` win on Windows.

### Tests per platform

- `tests/pty.rs` gets `#![cfg(unix)]`. The `flock` tests in `lock.rs` and `unreadable_port_mentions_permissions` in `cli.rs` are Unix-only. `cli.rs` imports `PermissionsExt` only on Unix.
- The other `cli.rs` tests run on both systems. A `/dev/...` path on Windows fails to open, and `error.rs` maps every open failure to exit 3, so the expectations hold. If the first Windows run shows otherwise, the port names become per-platform constants.
- Windows-only tests: a `cli.rs` test holds a temp file open with `share_mode(0)` and runs `rk6006 --port <file> raw read 0`. It checks exit 4, the "another program" message, and that the run took at least the lock timeout. The unit test pins the Win32 code mapping. Together these cover the probe and retry loop in CI without a COM port.

### One workflow, two jobs

`.github/workflows/ci.yml` runs on `pull_request` and on `push` to `main`, with `permissions: contents: read` and a concurrency group that cancels a superseded run of the same branch. A matrix over `ubuntu-latest` and `windows-latest` with `fail-fast: false` runs `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. `cargo fmt --check` runs on Linux only, because formatting does not depend on the platform. Clippy runs on both because each platform compiles code the other does not. The toolchain comes from `rust-toolchain.toml`. An explicit `rustup toolchain install` step without arguments, using the `rustup` already on the runners, installs exactly what the file names before anything else runs. That way the job doesn't depend on whether the runner's rustup installs a missing toolchain on its own, and the download shows up as its own step. `Swatinem/rust-cache` runs after that step, so its cache key includes the pinned compiler, and a bump starts a fresh cache. Actions are referenced by major version tag.

*Alternatives:* `dtolnay/rust-toolchain` instead of plain `rustup`. It works well, but it is one more third-party action for what two `rustup` commands do. Pinning actions by commit SHA is safer against a moved tag, but means more update work than this personal repository needs, and `rust-cache` is the only third-party action.

### Interaction with the lock wording in other specs

On Windows the exclusive open is held for the whole run. The "atomic check-and-write" requirement is therefore met more strongly than on Unix, because no other process can touch the port at all. The 500 ms waits in `on` and `set` ("without holding the port lock") keep the port open on Windows. Those waits release the lock so that other instances can use the port, and Windows cannot offer that in any case. The code does not change: the no-op unlock makes the wait identical.

## Risks / Trade-offs

- [The pin falls behind, and compiler fixes or new lints arrive late] → Bumps are deliberate, one pull request each. A bump is a one-line change plus lint fixes.
- [Clippy 1.99 reports lints that 1.95 did not] → They are fixed as the first task, before any Windows work, so later tasks are checked on the pinned compiler.
- [`ERROR_ACCESS_DENIED` on a COM port can, rarely, mean something other than "in use", for example a driver that refuses access] → The message says another program has the port open, which is the usual cause. The user still gets exit 4 instead of a misleading "not found".
- [The port is freed between the failed open and the probe, or the probe itself makes the other program's open fail for a moment] → A free port is retried once at once, so the freed case no longer fails. A real open error still fails after that one extra attempt instead of looking busy. The probe's brief exclusive hold remains possible; the other program, if it is this tool, retries its own open.
- [`status` while `watch` runs takes 2 s on Windows before it exits 4] → This is the cost of option (1), which lets short commands take turns. It is documented in the README.
- [No CI run touches a real COM port] → The probe, retry and exit 4 path is covered with an exclusively held file. Auto-detection and real exchanges on Windows need a manual check on a Windows machine with the supply attached. That check is the user's call.
- [`thread::sleep` of 2 ms between retries is coarser on Windows] → It doesn't matter here: the holder releases the port only when it exits.

## Migration Plan

None. Linux keeps the same config path, sharing and exit codes. The tool never ran on Windows, so there is no Windows behaviour to migrate. Reverting the change removes the workflow and the Windows code paths together.
