//! Executes a destructive action against a window with identity checks.
//!
//! Order of operations for process-level actions:
//! 1. take the PID the compositor reported for the window,
//! 2. open a pidfd and confirm the process identity did not change,
//! 3. run the safety gate,
//! 4. re-query the compositor: the window must still exist with the same PID,
//! 5. signal through the pidfd.

use std::time::Duration;

use serde::Serialize;

use crate::backends::WindowBackend;
use crate::core::process::{ProcessHandle, ProcessInfo, Sig, sandbox_refusal};
use crate::core::security::SecurityContext;
use crate::core::window::WindowInfo;
use crate::error::{Error, Result};

/// Grace period used to confirm a SIGKILL took effect.
const KILL_CONFIRM: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Ask the compositor to close the window.
    Graceful,
    /// Disconnect the window's client through the compositor (xkill semantics).
    Disconnect,
    /// SIGTERM the owning process.
    Terminate,
    /// SIGKILL the owning process.
    Force,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ActionOptions {
    pub dry_run: bool,
    /// Wait this long for the process to exit after SIGTERM.
    pub timeout: Option<Duration>,
    /// With `timeout`: send SIGKILL if SIGTERM did not end the process in time.
    pub escalate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Nothing was sent.
    DryRun,
    /// The request/signal was delivered; the result was not observed.
    Requested,
    /// The process was observed to exit.
    Exited,
    /// The signal was delivered but the process was still running when the wait ended.
    StillRunning,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionReport {
    pub window: WindowInfo,
    pub action: Action,
    pub process: Option<ProcessInfo>,
    pub signals_sent: Vec<&'static str>,
    /// Other windows owned by the same process; a process-level action closes them too.
    pub shared_with: Vec<WindowInfo>,
    pub outcome: Outcome,
}

pub fn execute(
    backend: &dyn WindowBackend,
    window: &WindowInfo,
    action: Action,
    opts: ActionOptions,
    security: &SecurityContext,
) -> Result<ActionReport> {
    match action {
        Action::Graceful | Action::Disconnect => {
            via_compositor(backend, window, action, opts, security)
        }
        Action::Terminate | Action::Force => {
            process_action(backend, window, action, opts, security)
        }
    }
}

/// Actions the compositor performs itself; wayreaper sends no signal.
///
/// Disconnecting may still end the owning process (GNOME's `Meta.Window.kill()` SIGKILLs the
/// window's PID), so when the PID is known the safety gate runs first.
fn via_compositor(
    backend: &dyn WindowBackend,
    window: &WindowInfo,
    action: Action,
    opts: ActionOptions,
    security: &SecurityContext,
) -> Result<ActionReport> {
    let caps = backend.capabilities();
    let (usable, what) = match action {
        Action::Disconnect => (caps.disconnect_client, "disconnect a client"),
        _ => (caps.graceful_close, "request a graceful close"),
    };
    if !usable.is_usable() {
        return Err(Error::Unsupported(format!(
            "backend `{}` cannot {what}",
            backend.name()
        )));
    }
    let process = match (action, window.pid) {
        (Action::Disconnect, Some(pid)) => {
            // Disconnecting can end the process, so the safety gate must be able to run.
            if let Some(refusal) = sandbox_refusal() {
                return Err(refusal);
            }
            let info = ProcessInfo::read(pid)
                .map_err(|_| Error::Target(format!("process {pid} no longer exists")))?;
            security.check(&info)?;
            Some(info)
        }
        _ => None,
    };
    if backend.window(&window.id)?.is_none() {
        return Err(Error::Target(format!(
            "window {} no longer exists",
            window.id
        )));
    }
    if !opts.dry_run {
        match action {
            Action::Disconnect => backend.disconnect_client(window)?,
            _ => backend.close_window(window)?,
        }
    }
    Ok(ActionReport {
        window: window.clone(),
        action,
        process,
        signals_sent: Vec::new(),
        shared_with: Vec::new(),
        outcome: if opts.dry_run {
            Outcome::DryRun
        } else {
            Outcome::Requested
        },
    })
}

fn process_action(
    backend: &dyn WindowBackend,
    window: &WindowInfo,
    action: Action,
    opts: ActionOptions,
    security: &SecurityContext,
) -> Result<ActionReport> {
    let pid = window.pid.ok_or_else(|| {
        Error::Unsupported(format!(
            "the compositor reported no PID for window {}; use --graceful instead",
            window.id
        ))
    })?;

    let (handle, info) = ProcessHandle::open(pid)?;
    security.check(&info)?;

    // The window must still belong to the same PID now that the pidfd pins the process.
    let current = backend
        .window(&window.id)?
        .ok_or_else(|| Error::Target(format!("window {} no longer exists", window.id)))?;
    if current.pid != Some(pid) {
        return Err(Error::Target(format!(
            "window {} no longer belongs to PID {pid}",
            window.id
        )));
    }
    // Best effort: only backends that can list windows can warn about shared processes.
    let shared_with: Vec<WindowInfo> = if backend.capabilities().list_windows.is_usable() {
        backend
            .list_windows()?
            .into_iter()
            .filter(|w| w.pid == Some(pid) && w.id != window.id)
            .collect()
    } else {
        Vec::new()
    };

    let mut report = ActionReport {
        window: current,
        action,
        process: Some(info),
        signals_sent: Vec::new(),
        shared_with,
        outcome: Outcome::DryRun,
    };
    if opts.dry_run {
        return Ok(report);
    }

    report.outcome = match action {
        Action::Force => {
            handle.send(Sig::Kill)?;
            report.signals_sent.push(Sig::Kill.name());
            confirm(&handle, Some(KILL_CONFIRM))?
        }
        _ => {
            handle.send(Sig::Term)?;
            report.signals_sent.push(Sig::Term.name());
            let mut outcome = confirm(&handle, opts.timeout)?;
            if outcome == Outcome::StillRunning && opts.escalate {
                handle.send(Sig::Kill)?;
                report.signals_sent.push(Sig::Kill.name());
                outcome = confirm(&handle, Some(KILL_CONFIRM))?;
            }
            outcome
        }
    };
    Ok(report)
}

/// `None` means "do not wait": the signal was delivered, nothing more is known.
fn confirm(handle: &ProcessHandle, wait: Option<Duration>) -> Result<Outcome> {
    let Some(wait) = wait else {
        return Ok(Outcome::Requested);
    };
    Ok(if handle.wait_exit(wait)? {
        Outcome::Exited
    } else {
        Outcome::StillRunning
    })
}
