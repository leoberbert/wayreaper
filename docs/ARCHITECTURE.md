# Architecture

```mermaid
flowchart TD
    CLI[cli.rs / main.rs] --> RUN[lib::run]
    RUN --> DET[detection: Environment + connect]
    RUN --> SEL[selection]
    RUN --> ACT[core::action]
    RUN --> OUT[output: terminal / json]
    RUN --> DOC[diagnostics::doctor]
    DET --> BE[WindowBackend]
    SEL --> BE
    ACT --> BE
    ACT --> PROC[core::process: pidfd]
    ACT --> SEC[core::security]
    BE --> NIRI[backends::niri]
    BE -.-> OTHERS[other compositors: not implemented]
```

## Layers

- **`cli`**: clap definitions. Flag conflicts are declared there, so invalid combinations exit with code 2. `Cli::mode()` maps flags to `Mode`.
- **`detection`**: `Environment` snapshots session variables and infers *candidates*; a candidate only becomes a backend after `connect_kind` proves it answers (for Niri: a `Version` request over `$NIRI_SOCKET`). `--backend` bypasses inference.
- **`backends`**: `WindowBackend` trait + one module per compositor. `BackendKind` lists every known compositor and whether it is implemented.
- **`selection`**: resolves the target window (`Pick` or `Focused`). No fallback between the two.
- **`core::action`**: runs `Graceful`, `Terminate` (SIGTERM) or `Force` (SIGKILL).
- **`core::process` / `core::security`**: `/proc` identity, pidfd handle, safety gate.
- **`output`**: terminal rendering (functions return `String`) and JSON.
- **`diagnostics::doctor`**: runtime capability report.

## Process action sequence

1. Take the PID the compositor reported for the picked window.
2. Read process identity, `pidfd_open`, read identity again; the start times must match.
3. `SecurityContext::check` (PID 1, self, compositor and its ancestors, owner uid, kernel threads).
4. Re-list windows: the window must still exist with the same PID. Other windows with that PID are collected as a warning.
5. Send the signal through the pidfd; optionally wait for exit with `poll` on the pidfd (event driven, no polling loop).

## Click picker

Compositors with a native pick (Niri, KDE, GNOME's extension) use it. For the rest, `src/overlay.rs` shows a transparent `wlr-layer-shell` surface on each monitor, reports the position of the first left click, and the backend maps that point to a window with the geometry its IPC gives. It only draws while picking and needs no global input capture.

## Capabilities

`Support` distinguishes `Supported`, `Partial(reason)`, `NotSupportedByCompositor` and `NotImplemented` so `--doctor` never presents theory as fact.

## Adding a backend

1. Add `src/backends/<name>.rs` implementing `WindowBackend`; return honest `BackendCapabilities`.
2. Mark it implemented in `BackendKind::is_implemented` and wire it in `detection::connect_kind`.
3. Test its protocol with a fake server (see `tests/niri_ipc.rs`).
4. Update `docs/COMPATIBILITY.md`, separating *simulated* from *validated on a real compositor*.
