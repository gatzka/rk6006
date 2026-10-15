# Tasks

## 1. Toolchain pin

- [x] 1.1 Add `rust-toolchain.toml` with `channel = "1.99.0"`, `components = ["clippy", "rustfmt"]`, `targets = ["x86_64-pc-windows-msvc"]` and `profile = "minimal"`. Verify that `rustc --version` in the repository prints 1.99.0 and `rustup target list --installed --toolchain 1.99.0` lists the Windows target.
- [x] 1.2 Fix whatever `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` report on 1.99.0, changing no behaviour. Verify that both are clean, `cargo test --workspace` passes with an unchanged test count, and the README "Install" section mentions that rustup fetches the pinned toolchain on its own.

## 2. Config file location (CLI)

- [x] 2.1 Give `config::default_path` the platform as an argument and `APPDATA` as a third input. `XDG_CONFIG_HOME` (not empty) wins everywhere; otherwise Unix uses `HOME/.config` and Windows uses `APPDATA`; unset or empty `APPDATA` means no default file. `load` passes the compiled-for platform. Verify with unit tests, running on Linux, for: XDG wins on both platforms, the Unix fallback is unchanged, the Windows fallback is `%APPDATA%\rk6006\config.toml`, and an empty `APPDATA` gives no default.
- [x] 2.2 Update the README "Config file" section with the Windows location and the rule that `XDG_CONFIG_HOME` comes first. Verify that `cargo test --workspace` passes on Linux.

## 3. `riden` builds on Windows

- [x] 3.1 Move `libc` to `[target.'cfg(unix)'.dependencies]` and add `windows-sys` (the version `serialport` already uses, with only the features the probe needs) under `cfg(windows)`. Verify that `Cargo.lock` gains no second `windows-sys` version.
- [x] 3.2 Put the `flock` `PortLock` and its tests under `#[cfg(unix)]`, and add a `#[cfg(windows)]` `PortLock` whose `acquire`/`release` succeed without doing anything. In `serial.rs`, pick `TTYPort`/`COMPort` per platform and keep `.exclusive(false)`, the shared-lock release and `is_lock_conflict` Unix-only. Verify that `cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` is clean (with `tests/pty.rs` gated as in 5.1, if it gets in the way first), and that `cargo test --workspace` on Linux still passes unchanged.

## 4. Port in use on Windows

- [x] 4.1 Add the pure mapping from a Win32 error code to "in use or not": `ERROR_ACCESS_DENIED` and `ERROR_SHARING_VIOLATION` are in use, everything else is not. Verify with a Windows-only unit test that pins the mapping for those two codes plus `ERROR_FILE_NOT_FOUND` and `ERROR_PATH_NOT_FOUND`.
- [x] 4.2 In the Windows open path, probe a failed open once with `CreateFileW` (share mode 0, closing a successful handle at once). On "in use", sleep and retry until `lock_timeout`, then return `Error::Busy`; otherwise return the original open error. Verify that the Windows clippy run from 3.2 is clean. The end-to-end check is 5.2.
- [x] 4.3 Give `Error::Busy` a Windows message saying that another program has the port open and how long the tool waited; keep the Unix message. Verify that the Linux error tests pass unchanged, and that a Windows-only unit test checks the message.
- [x] 4.4 Add a Windows section to the README covering COM port names (`--port COM3`), no port sharing between instances, the up to 2 s wait before exit 4 while another program (such as `watch`) holds the port, and that no group setup is needed. Make the "Choosing the port" sharing paragraph and the exit code 4 row say that sharing and the lock apply to Linux. Verify by reading the README against the delta specs.

## 5. Tests per platform

- [x] 5.1 Gate `tests/pty.rs` with `#![cfg(unix)]`, and gate `unreadable_port_mentions_permissions` and the `PermissionsExt` import in `tests/cli.rs` to Unix. Verify that `cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` is clean and the Linux test count is unchanged.
- [x] 5.2 Add a Windows-only `cli.rs` test. It holds a temp file open with `share_mode(0)` and runs `rk6006 --port <file> raw read 0`, expecting exit 4, a stderr message saying that another program has the port open, and an elapsed time of at least the 2 s lock timeout. Verify that it compiles in the Windows clippy run. It runs in CI with 6.2.

## 6. GitHub Actions

- [x] 6.1 Add `.github/workflows/ci.yml`: triggers `pull_request` and `push` to `main`, `permissions: contents: read`, a concurrency group that cancels superseded runs, and a matrix over `ubuntu-latest` and `windows-latest` with `fail-fast: false`. A `rustup toolchain install` step without arguments installs the pinned toolchain, followed by `Swatinem/rust-cache`. Steps are `cargo fmt --check` (Linux only), `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`. Verify that the file parses (`actionlint` if available, otherwise a YAML parse) and that the same three commands pass locally on Linux.
- [x] 6.2 Once the user has pushed the branch and opened the pull request, verify that both matrix jobs are green on the pull request, that the install step's log shows 1.99.0, and that the Windows-only tests from 4.1, 4.3 and 5.2 ran. If a `cli.rs` test with a `/dev/...` port fails on Windows, switch its port name to per-platform constants and re-run.

## 7. Manual check on Windows (user's call)

- [ ] 7.1 **Skipped by the user; not done.** Talking to a real supply from Windows has not been verified, and the README says so. Original task: only if the user wants it and has a Windows machine with the RK6006 attached. Read-only checks first: auto-detection finds the supply; `status` and `raw read 0` work with `--port COMx`; `status` started while `watch` runs exits 4 after about 2 s and `watch` keeps running; a loop of `status` in two terminals takes turns. A `set` only with the user's agreement and within the hardware test limits. Verify by recording the outcomes in the pull request.

## Workflow follow-up

- Review the change (for example with `/code-review`) before archiving.
- Archive with `/opsx:archive` once the work is reviewed and merged.
- The devcontainer (toolchain only, no supply access) is a separate change that reads the same `rust-toolchain.toml`.
