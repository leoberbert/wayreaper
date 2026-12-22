//! Backend detection and construction.

mod environment;

pub use environment::Environment;

use crate::backends::cosmic::CosmicBackend;
use crate::backends::gnome::GnomeBackend;
use crate::backends::hyprland::HyprlandBackend;
use crate::backends::kde::KdeBackend;
use crate::backends::niri::NiriBackend;
use crate::backends::sway::SwayBackend;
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
        BackendKind::Hyprland => {
            let (Some(dir), Some(signature)) = (&env.xdg_runtime_dir, &env.hyprland_instance)
            else {
                return Err(Error::BackendUnavailable(
                    "HYPRLAND_INSTANCE_SIGNATURE or XDG_RUNTIME_DIR is not set; is Hyprland running?"
                        .into(),
                ));
            };
            Ok(Box::new(HyprlandBackend::connect(
                HyprlandBackend::socket_path(dir, signature),
            )?))
        }
        BackendKind::Sway => {
            let socket = env.sway_socket.clone().ok_or_else(|| {
                Error::BackendUnavailable("SWAYSOCK is not set; is sway running?".into())
            })?;
            Ok(Box::new(SwayBackend::connect(socket)?))
        }
        BackendKind::Cosmic => Ok(Box::new(CosmicBackend::connect()?)),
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
