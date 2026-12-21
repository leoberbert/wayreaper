//! Backend detection and construction.

mod environment;

pub use environment::Environment;

use crate::backends::gnome::GnomeBackend;
use crate::backends::kde::KdeBackend;
use crate::backends::niri::NiriBackend;
use crate::backends::{BackendKind, WindowBackend};
use crate::error::{Error, Result};

/// Build and verify the backend for `kind`.
pub fn connect_kind(kind: BackendKind, env: &Environment) -> Result<Box<dyn WindowBackend>> {
    match kind {
        BackendKind::Niri => {
            let socket = env.niri_socket.clone().ok_or_else(|| {
                Error::BackendUnavailable("NIRI_SOCKET is not set; is niri running?".into())
            })?;
            Ok(Box::new(NiriBackend::connect(socket)?))
        }
        BackendKind::Kde => Ok(Box::new(KdeBackend::connect()?)),
        BackendKind::Gnome => Ok(Box::new(GnomeBackend::connect()?)),
        other => Err(Error::BackendNotImplemented(other.as_str().into())),
    }
}

/// Use `forced` when given, otherwise the first implemented candidate that connects.
pub fn connect(env: &Environment, forced: Option<BackendKind>) -> Result<Box<dyn WindowBackend>> {
    if let Some(kind) = forced {
        return connect_kind(kind, env);
    }

    let candidates = env.candidates();
    let mut notes = Vec::new();
    for kind in &candidates {
        match connect_kind(*kind, env) {
            Ok(backend) => return Ok(backend),
            Err(e) => notes.push(format!("{}: {e}", kind.as_str())),
        }
    }
    if candidates.is_empty() {
        notes.push("no known compositor detected from the environment".into());
    }
    Err(Error::BackendUnavailable(notes.join("; ")))
}
