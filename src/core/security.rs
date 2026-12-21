//! Safety gate applied before any process-level action.
//!
//! Protection is structural (identity, ownership, ancestry), not a list of process names.

use std::collections::BTreeMap;

use rustix::process::{geteuid, getpid};

use crate::core::process::{ProcessInfo, lineage};
use crate::error::Error;

#[derive(Debug, Clone)]
pub struct SecurityContext {
    pub self_pid: u32,
    pub euid: u32,
    /// PID -> why it must not be signalled.
    pub protected: BTreeMap<u32, String>,
}

impl SecurityContext {
    /// Protects the compositor and every ancestor of it (session launcher, service manager).
    pub fn new(compositor_pid: Option<u32>) -> Self {
        let mut protected = BTreeMap::new();
        if let Some(pid) = compositor_pid {
            for (depth, ancestor) in lineage(pid).into_iter().enumerate() {
                let reason = if depth == 0 {
                    "it is the compositor".to_string()
                } else {
                    format!("it is an ancestor of the compositor (PID {pid})")
                };
                protected.insert(ancestor, reason);
            }
        }
        Self {
            self_pid: getpid().as_raw_nonzero().get() as u32,
            euid: geteuid().as_raw(),
            protected,
        }
    }

    /// Whether `info` may be signalled. Pure: all inputs come from `info` and `self`.
    pub fn check(&self, info: &ProcessInfo) -> Result<(), Blocked> {
        if info.pid <= 1 {
            return Err(Blocked("PID 1 / invalid PIDs are never signalled".into()));
        }
        if info.pid == self.self_pid {
            return Err(Blocked("it is wayreaper itself".into()));
        }
        if let Some(reason) = self.protected.get(&info.pid) {
            return Err(Blocked(format!("PID {} is protected: {reason}", info.pid)));
        }
        if info.uid != self.euid {
            return Err(Blocked(format!(
                "PID {} is owned by uid {}, not by you (uid {})",
                info.pid, info.uid, self.euid
            )));
        }
        if info.pid == 2 || info.parent == 2 {
            return Err(Blocked(format!("PID {} is a kernel thread", info.pid)));
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Blocked(pub String);

impl From<Blocked> for Error {
    fn from(b: Blocked) -> Self {
        Error::Blocked(b.0)
    }
}
