# Security model

## Goal

Let the user end an unresponsive application, without letting a mis-click, a stale window, a recycled PID or a compromised client turn that into killing something else.

## Trust

- The **compositor** is trusted to tell which window was clicked. On Niri the window PID is obtained by the compositor from the client socket credentials, not from the client's own claim. [INFERENCE: based on Niri's design; not verified in its source here.]
- **Clients** are not trusted. A window may be gone, or its process replaced, between click and signal.
- The user is trusted to choose a target; WayReaper guards against mistakes, not against intent.

## Protections

| Threat | Mitigation |
| --- | --- |
| PID reuse between click and signal | `pidfd_open`, identity (start time) read before and after, window re-queried with the same PID, signal sent through the pidfd |
| Killing the compositor / session | Compositor PID comes from `SO_PEERCRED` on the IPC socket; it and all its ancestors are protected |
| Killing another user's process | Owner uid must equal the effective uid |
| Killing PID 1, kernel threads, WayReaper | Explicit structural checks |
| Escalating silently | SIGKILL only with `--force` or `--escalate`; `--graceful` never signals a process |
| Shell injection | No shell, no external commands |
| Wayland isolation bypass | No `/dev/input`, ptrace or event injection |
| Wrong target on missing selection | No fallback to the focused window |
| Overstated results | "sent" and "exited" are separate outcomes; exit is confirmed only when waited for |

Protection is structural, not a list of process names.

## Limitations

- A process may own windows you did not click; a process-level action ends all of them. WayReaper warns about other windows it can see.
- Ancestor protection covers what `/proc` shows. A compositor launched through unusual process arrangements may have a different relevant ancestor.
- Sandboxed (Flatpak/Snap) applications may report the PID of a helper or namespace-local PID. Behaviour with sandboxed clients is not validated.
- Running as root removes the ownership check's protective effect.
- Process groups are never signalled.

## Reporting

Open a private security advisory on the GitHub repository.
