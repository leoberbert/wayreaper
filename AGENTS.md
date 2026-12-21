# AGENTS.md

WayReaper: `xkill` for Wayland. Rust, Linux, no daemon, no root.

## Validate before finishing

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo build --release
```

## Architecture rules

- `core/` knows nothing about compositors. Backends live in `src/backends/` and implement `WindowBackend` (`backends/backend.rs`).
- A backend implements only what its compositor offers and declares it in `BackendCapabilities`. Unsupported operations return explicit errors.
- NEVER substitute an action with a more destructive one, NEVER fall back from interactive selection to the focused window, NEVER SIGKILL without `--force` or `--escalate`.
- Process signals go through `core::process::ProcessHandle` (pidfd) after `SecurityContext::check`. Do not use `kill(2)` by PID.
- Protection is structural (identity, owner, ancestry). Do not add process-name lists as the safety mechanism.
- Do not use `/dev/input`, ptrace, event injection or anything that bypasses Wayland isolation.
- Absent data is `None`. Never invent PIDs, geometry or ids.
- Report "request sent" and "exit confirmed" as different outcomes.
- New dependencies need a justification; no async runtime.

## Tests

- Destructive tests act only on child processes spawned by the test. Never touch user applications.
- Compositor IPC is tested with fake sockets; real-compositor validation is tracked in `docs/COMPATIBILITY.md` and must be marked as such.

## Smoke test

`scripts/smoke.sh [binary]` runs against the live session with disposable windows (`SMOKE_INTERACTIVE=1` for click/Esc steps). Run it on each real compositor before updating `docs/COMPATIBILITY.md`. Over SSH, export `DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY` and `XDG_CURRENT_DESKTOP` first.

## Docs

User-visible behaviour changes update `README.md`, `CHANGELOG.md` and `docs/COMPATIBILITY.md`. English only.

## Exit codes

Defined in `src/error.rs` (`Exit`) and documented in the README. Keep them in sync.
