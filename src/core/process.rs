//! Process identity from `/proc` and race-free signalling through pidfds.

use std::fs;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::sockopt::socket_peercred;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use serde::Serialize;

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessInfo {
    pub pid: u32,
    /// `comm` from `/proc/<pid>/stat`.
    pub name: String,
    pub exe: Option<PathBuf>,
    pub uid: u32,
    pub parent: u32,
    /// Start time in clock ticks since boot; with the PID it identifies a process uniquely.
    pub start_time: u64,
}

/// Fields of `/proc/<pid>/stat` wayreaper needs.
#[derive(Debug, PartialEq, Eq)]
pub struct Stat {
    pub comm: String,
    pub parent: u32,
    pub start_time: u64,
}

/// Parse `/proc/<pid>/stat`. `comm` may contain spaces and parentheses, so the split
/// happens on the *last* `)`.
pub fn parse_stat(stat: &str) -> Option<Stat> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    if close < open {
        return None;
    }
    let comm = stat[open + 1..close].to_string();
    // Fields after comm start at field 3 (state); ppid is field 4, starttime field 22.
    let rest: Vec<&str> = stat[close + 1..].split_whitespace().collect();
    let parent = rest.get(1)?.parse().ok()?;
    let start_time = rest.get(19)?.parse().ok()?;
    Some(Stat {
        comm,
        parent,
        start_time,
    })
}

/// Exists inside every Flatpak sandbox.
const FLATPAK_MARKER: &str = "/.flatpak-info";

/// The sandbox wayreaper runs in when it hides the host's PIDs, `None` otherwise.
///
/// A Flatpak sandbox has its own PID namespace: the PIDs a compositor reports belong to the
/// host, so `/proc/<pid>` in here is some other process or none. Checking or signalling it
/// would act on the wrong process, so every PID-based operation is refused.
pub fn pid_sandbox() -> Option<&'static str> {
    Path::new(FLATPAK_MARKER).exists().then_some("Flatpak")
}

/// The refusal for PID-based operations inside a sandbox, `None` when they can proceed.
pub fn sandbox_refusal() -> Option<Error> {
    pid_sandbox().map(|name| {
        Error::Unsupported(format!(
            "inside a {name} sandbox the PIDs reported by the compositor belong to the host and cannot be checked; use --graceful"
        ))
    })
}

/// Message for a compositor socket that cannot be opened. Inside a Flatpak sandbox the usual
/// cause is that the socket file is not visible, so say how to expose it.
pub fn socket_error(path: &Path, err: &io::Error) -> String {
    let base = format!("cannot connect to {}: {err}", path.display());
    let unreachable = matches!(
        err.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
    );
    match (pid_sandbox(), std::env::var("FLATPAK_ID")) {
        (Some(_), Ok(app)) if unreachable => format!(
            "{base}. The Flatpak sandbox cannot see this socket; grant it with: flatpak override --user --filesystem={} {app} (see docs/FLATPAK.md)",
            path.display()
        ),
        _ => base,
    }
}

/// PID of the process at the other end of a connected socket (`SO_PEERCRED`).
///
/// `None` inside a PID-isolating sandbox, where the kernel cannot name a peer that lives in
/// another PID namespace. Process-level actions are refused there anyway.
pub fn peer_pid(socket: impl AsFd) -> rustix::io::Result<Option<u32>> {
    match socket_peercred(socket) {
        Ok(cred) => Ok(Some(cred.pid.as_raw_nonzero().get() as u32)),
        Err(_) if pid_sandbox().is_some() => Ok(None),
        Err(e) => Err(e),
    }
}

impl ProcessInfo {
    pub fn read(pid: u32) -> io::Result<Self> {
        if pid_sandbox().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "host PIDs are not visible inside a sandbox",
            ));
        }
        let stat_raw = fs::read_to_string(format!("/proc/{pid}/stat"))?;
        let stat = parse_stat(&stat_raw)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unparsable /proc stat"))?;
        let uid = fs::metadata(format!("/proc/{pid}"))?.uid();
        let exe = fs::read_link(format!("/proc/{pid}/exe")).ok();
        Ok(Self {
            pid,
            name: stat.comm,
            exe,
            uid,
            parent: stat.parent,
            start_time: stat.start_time,
        })
    }
}

/// `pid` followed by its ancestors up to (and including) PID 1.
pub fn lineage(pid: u32) -> Vec<u32> {
    let mut chain = vec![pid];
    let mut current = pid;
    while current > 1 {
        let Some(parent) = fs::read_to_string(format!("/proc/{current}/stat"))
            .ok()
            .and_then(|s| parse_stat(&s))
            .map(|s| s.parent)
        else {
            break;
        };
        if parent == 0 || chain.contains(&parent) {
            break;
        }
        chain.push(parent);
        current = parent;
    }
    chain
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sig {
    Term,
    Kill,
}

impl Sig {
    pub fn name(self) -> &'static str {
        match self {
            Sig::Term => "SIGTERM",
            Sig::Kill => "SIGKILL",
        }
    }

    fn raw(self) -> Signal {
        match self {
            Sig::Term => Signal::TERM,
            Sig::Kill => Signal::KILL,
        }
    }
}

/// A pidfd bound to one specific process. Signals sent through it can never reach a
/// different process that later reuses the PID.
#[derive(Debug)]
pub struct ProcessHandle {
    fd: OwnedFd,
}

impl ProcessHandle {
    /// Open a pidfd for `pid` and confirm it refers to the process that was inspected:
    /// identity is read before and after `pidfd_open` and the start times must match.
    pub fn open(pid: u32) -> Result<(Self, ProcessInfo)> {
        if let Some(refusal) = sandbox_refusal() {
            return Err(refusal);
        }
        let gone = || Error::Target(format!("process {pid} no longer exists"));
        let before = ProcessInfo::read(pid).map_err(|_| gone())?;
        let raw = i32::try_from(pid)
            .ok()
            .and_then(Pid::from_raw)
            .ok_or_else(gone)?;
        let fd = pidfd_open(raw, PidfdFlags::empty()).map_err(|e| match e {
            rustix::io::Errno::SRCH => gone(),
            other => Error::Target(format!("pidfd_open({pid}) failed: {other}")),
        })?;
        let after = ProcessInfo::read(pid).map_err(|_| gone())?;
        if before.start_time != after.start_time {
            return Err(Error::Target(format!(
                "PID {pid} was reused while it was being inspected; refusing to continue"
            )));
        }
        Ok((Self { fd }, after))
    }

    pub fn send(&self, sig: Sig) -> Result<()> {
        pidfd_send_signal(&self.fd, sig.raw())
            .map_err(|e| Error::Target(format!("sending {} failed: {e}", sig.name())))
    }

    /// Block until the process exits or `timeout` elapses. Event-driven: a pidfd becomes
    /// readable when the process terminates. Returns `true` if it exited.
    pub fn wait_exit(&self, timeout: Duration) -> Result<bool> {
        let ts = Timespec {
            tv_sec: timeout.as_secs().try_into().unwrap_or(i64::MAX),
            tv_nsec: timeout.subsec_nanos().into(),
        };
        let mut fds = [PollFd::new(&self.fd, PollFlags::IN)];
        loop {
            match poll(&mut fds, Some(&ts)) {
                Ok(n) => return Ok(n > 0),
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(Error::Target(format!("waiting for process failed: {e}"))),
            }
        }
    }
}
