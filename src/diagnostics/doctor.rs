//! `--doctor`: report what is actually available in this session, not what is theoretically possible.

use rustix::process::{PidfdFlags, geteuid, getpid, pidfd_open};
use serde::Serialize;

use crate::backends::{BackendKind, WindowBackend};
use crate::core::capabilities::BackendCapabilities;
use crate::core::process::pid_sandbox;
use crate::detection::{Environment, connect_kind};
use crate::error::Error;

#[derive(Debug, Serialize)]
pub struct DoctorReport {
    pub version: &'static str,
    pub system: System,
    pub environment: Environment,
    pub candidates: Vec<Candidate>,
    pub selected_backend: Option<&'static str>,
    pub compositor_version: Option<String>,
    pub capabilities: Option<BackendCapabilities>,
    pub security: Security,
    pub operational: bool,
}

#[derive(Debug, Serialize)]
pub struct System {
    pub os: &'static str,
    pub arch: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub backend: BackendKind,
    pub status: CandidateStatus,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateStatus {
    Ready,
    Unavailable,
    NotImplemented,
}

#[derive(Debug, Serialize)]
pub struct Security {
    pub running_as_root: bool,
    pub pidfd_available: bool,
    /// Set when PIDs cannot be trusted here, which disables process-level actions.
    pub sandbox: Option<&'static str>,
    pub compositor_pid: Option<u32>,
}

pub fn run(env: &Environment, forced: Option<BackendKind>) -> DoctorReport {
    let kinds = match forced {
        Some(kind) => vec![kind],
        None => env.candidates(),
    };

    let mut candidates = Vec::new();
    let mut selected: Option<Box<dyn WindowBackend>> = None;
    for kind in kinds {
        let (status, detail) = match connect_kind(kind, env) {
            Ok(backend) => {
                if selected.is_none() {
                    selected = Some(backend);
                }
                (CandidateStatus::Ready, None)
            }
            Err(Error::BackendNotImplemented(_)) => (
                CandidateStatus::NotImplemented,
                Some("wayreaper has no backend for this compositor yet".to_string()),
            ),
            Err(e) => (CandidateStatus::Unavailable, Some(e.to_string())),
        };
        candidates.push(Candidate {
            backend: kind,
            status,
            detail,
        });
    }

    let pidfd_available = pidfd_open(getpid(), PidfdFlags::empty()).is_ok();
    let compositor_pid = selected
        .as_ref()
        .and_then(|b| b.compositor_pid().ok().flatten());

    DoctorReport {
        version: env!("CARGO_PKG_VERSION"),
        system: System {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        },
        environment: env.clone(),
        candidates,
        selected_backend: selected.as_ref().map(|b| b.name()),
        compositor_version: selected.as_ref().and_then(|b| b.compositor_version()),
        capabilities: selected.as_ref().map(|b| b.capabilities()),
        security: Security {
            running_as_root: geteuid().is_root(),
            pidfd_available,
            sandbox: pid_sandbox(),
            compositor_pid,
        },
        operational: selected.is_some() && pidfd_available,
    }
}
