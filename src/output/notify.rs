//! Desktop notifications (`--notify`), for runs started from a keyboard shortcut where nobody
//! sees the terminal output. Uses the freedesktop `org.freedesktop.Notifications` service.
//! Notification failures never change the exit code of the operation.

use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::Value;

use crate::core::action::{ActionReport, Outcome};
use crate::error::{Error, Result};
use crate::output::terminal::result_phrase;

const APP_NAME: &str = "wayreaper";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Normal,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub summary: String,
    pub body: String,
    pub urgency: Urgency,
    /// Icon name from the freedesktop icon naming specification.
    pub icon: &'static str,
}

/// The notification for a finished action.
pub fn for_report(report: &ActionReport) -> Notification {
    let w = &report.window;
    let who = match &report.process {
        Some(p) => format!("{} (PID {})", w.label(), p.pid),
        None => w.label().to_string(),
    };
    let mut body = format!("{who}: {}.", result_phrase(report));
    if !report.shared_with.is_empty() {
        body.push_str(&format!(
            " The process also owns {} other window(s).",
            report.shared_with.len()
        ));
    }
    let (summary, urgency, icon) = match report.outcome {
        Outcome::StillRunning => (
            "WayReaper: still running",
            Urgency::Critical,
            "dialog-warning",
        ),
        Outcome::DryRun => ("WayReaper: dry run", Urgency::Normal, "dialog-information"),
        Outcome::Exited | Outcome::Requested => {
            ("WayReaper", Urgency::Normal, "dialog-information")
        }
    };
    Notification {
        summary: summary.to_string(),
        body,
        urgency,
        icon,
    }
}

/// The notification for a failure. A user cancelling is not a failure: no notification.
pub fn for_error(error: &Error) -> Option<Notification> {
    let summary = match error {
        Error::Cancelled => return None,
        Error::Blocked(_) => "WayReaper: blocked for safety",
        Error::Unsupported(_) | Error::BackendNotImplemented(_) => "WayReaper: not supported here",
        Error::BackendUnavailable(_) => "WayReaper: no usable backend",
        Error::Communication { .. } | Error::Target(_) => "WayReaper: failed",
    };
    Some(Notification {
        summary: summary.to_string(),
        body: error.to_string(),
        urgency: Urgency::Critical,
        icon: "dialog-error",
    })
}

/// Show `notification` through an existing bus connection. Returns the notification id.
pub fn send_on(conn: &Connection, notification: &Notification) -> Result<u32> {
    let proxy = Proxy::new(
        conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .map_err(unavailable)?;
    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
    let urgency: u8 = match notification.urgency {
        Urgency::Normal => 1,
        Urgency::Critical => 2,
    };
    hints.insert("urgency", Value::U8(urgency));
    let timeout_ms: i32 = match notification.urgency {
        Urgency::Normal => 5_000,
        Urgency::Critical => 10_000,
    };
    proxy
        .call(
            "Notify",
            &(
                APP_NAME,
                0u32,
                notification.icon,
                notification.summary.as_str(),
                notification.body.as_str(),
                Vec::<&str>::new(),
                hints,
                timeout_ms,
            ),
        )
        .map_err(unavailable)
}

/// Show `notification` on the session bus.
pub fn send(notification: &Notification) -> Result<()> {
    let conn = Connection::session().map_err(unavailable)?;
    send_on(&conn, notification).map(|_| ())
}

fn unavailable(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: "notifications",
        message: e.to_string(),
    }
}
