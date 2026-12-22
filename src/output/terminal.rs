//! Human-readable rendering. Functions return strings so they can be tested.

use std::fmt::Write;
use std::io::IsTerminal;

use crate::core::action::{Action, ActionReport, Outcome};
use crate::core::capabilities::Support;
use crate::core::inspect::InspectReport;
use crate::core::window::{ClientKind, WindowInfo};
use crate::diagnostics::doctor::{CandidateStatus, DoctorReport};

#[derive(Debug, Clone, Copy)]
pub struct Style {
    color: bool,
}

impl Style {
    pub fn plain() -> Self {
        Self { color: false }
    }

    /// Color only on a terminal, honouring `NO_COLOR` and `TERM=dumb`.
    pub fn for_stream(stream: &impl IsTerminal) -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let dumb = std::env::var("TERM").is_ok_and(|t| t == "dumb");
        Self {
            color: stream.is_terminal() && !no_color && !dumb,
        }
    }

    fn paint(self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn red(self, t: &str) -> String {
        self.paint("31", t)
    }
    pub fn green(self, t: &str) -> String {
        self.paint("32", t)
    }
    pub fn yellow(self, t: &str) -> String {
        self.paint("33", t)
    }
    pub fn dim(self, t: &str) -> String {
        self.paint("2", t)
    }
    pub fn bold(self, t: &str) -> String {
        self.paint("1", t)
    }
}

fn kv(out: &mut String, key: &str, value: &str) {
    kv_width(out, 16, key, value);
}

fn kv_width(out: &mut String, width: usize, key: &str, value: &str) {
    let _ = writeln!(out, "{:<width$}{value}", format!("{key}:"));
}

fn opt(value: &Option<String>) -> String {
    value.clone().unwrap_or_else(|| "-".into())
}

pub fn render_windows(windows: &[WindowInfo], style: Style) -> String {
    if windows.is_empty() {
        return "No windows.\n".into();
    }
    let id_w = windows
        .iter()
        .map(|w| w.id.to_string().len())
        .max()
        .unwrap_or(2);
    let app_w = windows.iter().map(|w| w.label().len()).max().unwrap_or(3);
    let mut out = String::new();
    let header = format!("  {:<id_w$}  {:<7}  {:<app_w$}  TITLE", "ID", "PID", "APP");
    let _ = writeln!(out, "{}", style.dim(&header));
    for w in windows {
        let pid = w.pid.map_or("-".to_string(), |p| p.to_string());
        let mark = if w.focused == Some(true) { "*" } else { " " };
        let _ = writeln!(
            out,
            "{mark} {:<id_w$}  {pid:<7}  {:<app_w$}  {}",
            w.id.to_string(),
            w.label(),
            w.title.as_deref().unwrap_or("")
        );
    }
    out
}

pub fn render_inspect(report: &InspectReport, style: Style) -> String {
    let w = &report.window;
    let mut out = format!("{}\n\n", style.bold("WayReaper - Window Inspector"));
    kv(&mut out, "Application", w.label());
    kv(&mut out, "Title", &opt(&w.title));
    kv(&mut out, "App ID", &opt(&w.app_id));
    kv(&mut out, "Window ID", &w.id.to_string());
    kv(&mut out, "Backend", w.backend);
    kv(
        &mut out,
        "Client",
        w.client.map_or("-", |c| match c {
            ClientKind::Wayland => "wayland",
            ClientKind::X11 => "x11 (xwayland)",
        }),
    );
    kv(
        &mut out,
        "PID",
        &w.pid.map_or("-".into(), |p| p.to_string()),
    );
    if let Some(p) = &report.process {
        kv(&mut out, "Process", &p.name);
        kv(
            &mut out,
            "Executable",
            &p.exe
                .as_ref()
                .map_or("-".into(), |e| e.display().to_string()),
        );
        kv(&mut out, "Owner uid", &p.uid.to_string());
        kv(&mut out, "Parent PID", &p.parent.to_string());
    }
    kv(&mut out, "Workspace", &opt(&w.workspace));
    kv(&mut out, "Monitor", &opt(&w.monitor));
    kv(
        &mut out,
        "Size",
        &w.size
            .map_or("-".into(), |s| format!("{}x{}", s.width, s.height)),
    );
    kv(
        &mut out,
        "Position",
        &w.position
            .map_or("-".into(), |p| format!("{},{}", p.x, p.y)),
    );
    kv(
        &mut out,
        "Focused",
        w.focused.map_or("-", |f| if f { "yes" } else { "no" }),
    );
    kv(
        &mut out,
        "Floating",
        w.floating.map_or("-", |f| if f { "yes" } else { "no" }),
    );
    out
}

/// What happened, in one plain sentence. Shared by the terminal and desktop notifications.
pub fn result_phrase(report: &ActionReport) -> String {
    let signals = report.signals_sent.join(" + ");
    match (report.outcome, report.action) {
        (Outcome::DryRun, _) => "dry run, nothing was sent".to_string(),
        (Outcome::Requested, Action::Graceful) => {
            "close requested; the application may still prompt or refuse".to_string()
        }
        (Outcome::Requested, Action::Disconnect) => {
            "client disconnect requested (the compositor may kill the process); exit not confirmed"
                .to_string()
        }
        (Outcome::Requested, _) => format!("{signals} sent; exit not confirmed"),
        (Outcome::Exited, _) => format!("{signals} sent; process exited"),
        (Outcome::StillRunning, _) => format!("{signals} sent; process still running"),
    }
}

pub fn render_report(report: &ActionReport, style: Style) -> String {
    let w = &report.window;
    let mut out = String::new();
    kv(&mut out, "Application", w.label());
    if let Some(title) = &w.title {
        kv(&mut out, "Title", title);
    }
    if let Some(p) = &report.process {
        kv(&mut out, "PID", &format!("{} ({})", p.pid, p.name));
    }
    let action = match report.action {
        Action::Graceful => "close request",
        Action::Disconnect => "disconnect client",
        Action::Terminate => "terminate (SIGTERM)",
        Action::Force => "force kill (SIGKILL)",
    };
    kv(&mut out, "Action", action);

    let phrase = result_phrase(report);
    let result = match report.outcome {
        Outcome::DryRun => style.yellow(&phrase),
        Outcome::Exited => style.green(&phrase),
        Outcome::StillRunning => style.red(&phrase),
        Outcome::Requested => phrase,
    };
    kv(&mut out, "Result", &result);

    if !report.shared_with.is_empty() {
        let others: Vec<String> = report
            .shared_with
            .iter()
            .map(|o| format!("{} ({})", o.label(), o.id))
            .collect();
        let _ = writeln!(
            out,
            "{} the process also owns {} other window(s): {}. Unsaved data in them may be lost.",
            style.yellow("warning:"),
            others.len(),
            others.join(", ")
        );
    }
    out
}

fn support_cell(s: Support, style: Style) -> String {
    let label = s.label();
    match s {
        Support::Supported => style.green(&label),
        Support::Partial(_) => style.yellow(&label),
        Support::NotSupportedByCompositor | Support::NotImplemented => style.dim(&label),
    }
}

pub fn render_doctor(r: &DoctorReport, style: Style) -> String {
    let mut out = format!("{}\n\n", style.bold("WayReaper - Environment diagnostics"));
    let env = &r.environment;

    let _ = writeln!(out, "SYSTEM");
    kv_width(&mut out, 24, "  wayreaper", r.version);
    kv_width(
        &mut out,
        24,
        "  OS / arch",
        &format!("{} / {}", r.system.os, r.system.arch),
    );
    kv_width(&mut out, 24, "  Session", &opt(&env.session_type));
    kv_width(&mut out, 24, "  Desktop", &opt(&env.current_desktop));
    kv_width(
        &mut out,
        24,
        "  WAYLAND_DISPLAY",
        &opt(&env.wayland_display),
    );
    kv_width(&mut out, 24, "  DISPLAY", &opt(&env.display));

    let _ = writeln!(out, "\nBACKENDS");
    if r.candidates.is_empty() {
        let _ = writeln!(out, "  no compositor detected from the environment");
    }
    for c in &r.candidates {
        let status = match c.status {
            CandidateStatus::Ready => style.green("ready"),
            CandidateStatus::Unavailable => style.red("unavailable"),
            CandidateStatus::NotImplemented => style.dim("not implemented"),
        };
        let detail = c
            .detail
            .as_deref()
            .map(|d| format!(" - {d}"))
            .unwrap_or_default();
        kv_width(
            &mut out,
            24,
            &format!("  {}", c.backend.as_str()),
            &format!("{status}{detail}"),
        );
    }
    if let Some(name) = r.selected_backend {
        kv_width(&mut out, 24, "  Selected", name);
    }
    if let Some(v) = &r.compositor_version {
        kv_width(&mut out, 24, "  Compositor", v);
    }

    if let Some(caps) = &r.capabilities {
        let _ = writeln!(out, "\nCAPABILITIES");
        for (label, support) in caps.rows() {
            kv_width(
                &mut out,
                24,
                &format!("  {label}"),
                &support_cell(support, style),
            );
        }
    }

    let _ = writeln!(out, "\nSECURITY");
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    kv_width(
        &mut out,
        24,
        "  Running as root",
        yes_no(r.security.running_as_root),
    );
    kv_width(
        &mut out,
        24,
        "  pidfd available",
        yes_no(r.security.pidfd_available),
    );
    if let Some(sandbox) = r.security.sandbox {
        kv_width(
            &mut out,
            24,
            "  Sandbox",
            &format!("{sandbox} (process actions disabled, --graceful only)"),
        );
    }
    kv_width(
        &mut out,
        24,
        "  Compositor PID",
        &r.security
            .compositor_pid
            .map_or("-".into(), |p| p.to_string()),
    );

    let verdict = if r.operational {
        style.green("backend operational")
    } else {
        style.red("no operational backend")
    };
    let _ = write!(out, "\nRESULT\n  {verdict}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::window::{WindowId, WindowInfo};

    fn window() -> WindowInfo {
        WindowInfo {
            id: WindowId {
                backend: "niri",
                raw: "7".into(),
            },
            backend: "niri",
            app_id: Some("firefox".into()),
            title: Some("Mozilla Firefox".into()),
            pid: Some(4242),
            workspace: None,
            monitor: None,
            size: None,
            position: None,
            focused: Some(true),
            floating: None,
            client: None,
        }
    }

    #[test]
    fn dry_run_is_never_reported_as_done() {
        let report = ActionReport {
            window: window(),
            action: Action::Force,
            process: None,
            signals_sent: vec![],
            shared_with: vec![],
            outcome: Outcome::DryRun,
        };
        let text = render_report(&report, Style::plain());
        assert!(text.contains("dry run, nothing was sent"));
        assert!(!text.contains("exited"));
    }

    #[test]
    fn unconfirmed_signal_is_not_reported_as_exit() {
        let report = ActionReport {
            window: window(),
            action: Action::Terminate,
            process: None,
            signals_sent: vec!["SIGTERM"],
            shared_with: vec![window()],
            outcome: Outcome::Requested,
        };
        let text = render_report(&report, Style::plain());
        assert!(text.contains("SIGTERM sent; exit not confirmed"));
        assert!(text.contains("warning:"));
    }

    #[test]
    fn list_marks_focused_window() {
        let text = render_windows(&[window()], Style::plain());
        assert!(text.lines().nth(1).unwrap().starts_with('*'));
    }
}
