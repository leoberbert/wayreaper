//! Destructive actions against disposable child processes only; never real user apps.

use std::cell::RefCell;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use wayreaper::backends::WindowBackend;
use wayreaper::core::action::{Action, ActionOptions, Outcome, execute};
use wayreaper::core::capabilities::{BackendCapabilities, Support};
use wayreaper::core::security::SecurityContext;
use wayreaper::core::window::{WindowId, WindowInfo};
use wayreaper::error::{Error, Result};

struct Mock {
    windows: RefCell<Vec<WindowInfo>>,
    closed: RefCell<Vec<String>>,
    disconnected: RefCell<Vec<String>>,
}

fn win(raw: u64, pid: Option<u32>) -> WindowInfo {
    WindowInfo {
        id: WindowId {
            backend: "mock",
            raw: raw.to_string(),
        },
        backend: "mock",
        app_id: Some("mock-app".into()),
        title: None,
        pid,
        workspace: None,
        monitor: None,
        size: None,
        position: None,
        focused: Some(false),
        floating: None,
        client: None,
    }
}

impl Mock {
    fn new(windows: Vec<WindowInfo>) -> Self {
        Self {
            windows: RefCell::new(windows),
            closed: RefCell::default(),
            disconnected: RefCell::default(),
        }
    }
}

impl WindowBackend for Mock {
    fn name(&self) -> &'static str {
        "mock"
    }
    fn capabilities(&self) -> BackendCapabilities {
        let s = Support::Supported;
        BackendCapabilities {
            list_windows: s,
            focused_window: s,
            interactive_select: s,
            process_id: s,
            geometry: s,
            graceful_close: s,
            disconnect_client: s,
            visual_highlight: s,
            custom_cursor: s,
            cancel: s,
            inspect: s,
        }
    }
    fn compositor_version(&self) -> Option<String> {
        None
    }
    fn compositor_pid(&self) -> Result<Option<u32>> {
        Ok(None)
    }
    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Ok(self.windows.borrow().clone())
    }
    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        Ok(None)
    }
    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        Ok(None)
    }
    fn disconnect_client(&self, window: &WindowInfo) -> Result<()> {
        self.disconnected.borrow_mut().push(window.id.raw.clone());
        Ok(())
    }
    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        self.closed.borrow_mut().push(window.id.raw.clone());
        Ok(())
    }
}

fn spawn(script: &str) -> Child {
    Command::new("sh")
        .args(["-c", script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Waits (briefly) for the shell to install its trap before the test signals it.
fn spawn_ignoring_term() -> Child {
    let mut child = spawn(r#"trap '' TERM; echo ready; while :; do sleep 0.05; done"#);
    std::thread::sleep(Duration::from_millis(200));
    assert!(child.try_wait().unwrap().is_none());
    child
}

fn security() -> SecurityContext {
    SecurityContext::new(None)
}

fn alive(child: &mut Child) -> bool {
    child.try_wait().unwrap().is_none()
}

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn terminate_confirms_exit_and_reports_the_signal() {
    let mut child = spawn("exec sleep 60");
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let opts = ActionOptions {
        timeout: Some(WAIT),
        ..Default::default()
    };
    let r = execute(&backend, &w, Action::Terminate, opts, &security()).unwrap();
    assert_eq!(r.outcome, Outcome::Exited);
    assert_eq!(r.signals_sent, ["SIGTERM"]);
    child.wait().unwrap();
}

#[test]
fn without_timeout_the_exit_is_not_claimed() {
    let mut child = spawn("exec sleep 60");
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let r = execute(
        &backend,
        &w,
        Action::Terminate,
        ActionOptions::default(),
        &security(),
    )
    .unwrap();
    assert_eq!(r.outcome, Outcome::Requested);
    child.wait().unwrap();
}

#[test]
fn dry_run_sends_nothing() {
    let mut child = spawn("exec sleep 60");
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let opts = ActionOptions {
        dry_run: true,
        ..Default::default()
    };
    for action in [Action::Terminate, Action::Force, Action::Graceful] {
        let r = execute(&backend, &w, action, opts, &security()).unwrap();
        assert_eq!(r.outcome, Outcome::DryRun);
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(alive(&mut child));
    assert!(backend.closed.borrow().is_empty());
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn sigterm_ignored_stays_running_and_is_not_escalated_silently() {
    let mut child = spawn_ignoring_term();
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let opts = ActionOptions {
        timeout: Some(Duration::from_millis(300)),
        ..Default::default()
    };
    let r = execute(&backend, &w, Action::Terminate, opts, &security()).unwrap();
    assert_eq!(r.outcome, Outcome::StillRunning);
    assert_eq!(r.signals_sent, ["SIGTERM"]);
    assert!(
        alive(&mut child),
        "no SIGKILL may be sent without --escalate"
    );
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn explicit_escalation_sends_sigkill_after_the_timeout() {
    let mut child = spawn_ignoring_term();
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let opts = ActionOptions {
        timeout: Some(Duration::from_millis(300)),
        escalate: true,
        ..Default::default()
    };
    let r = execute(&backend, &w, Action::Terminate, opts, &security()).unwrap();
    assert_eq!(r.signals_sent, ["SIGTERM", "SIGKILL"]);
    assert_eq!(r.outcome, Outcome::Exited);
    child.wait().unwrap();
}

#[test]
fn force_kills_a_term_ignoring_process() {
    let mut child = spawn_ignoring_term();
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let r = execute(
        &backend,
        &w,
        Action::Force,
        ActionOptions::default(),
        &security(),
    )
    .unwrap();
    assert_eq!(r.signals_sent, ["SIGKILL"]);
    assert_eq!(r.outcome, Outcome::Exited);
    child.wait().unwrap();
}

#[test]
fn graceful_only_asks_the_compositor() {
    let mut child = spawn("exec sleep 60");
    let w = win(7, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let r = execute(
        &backend,
        &w,
        Action::Graceful,
        ActionOptions::default(),
        &security(),
    )
    .unwrap();
    assert_eq!(r.outcome, Outcome::Requested);
    assert!(r.signals_sent.is_empty());
    assert_eq!(*backend.closed.borrow(), vec!["7".to_string()]);
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        alive(&mut child),
        "graceful close must never signal the process"
    );
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn disconnect_goes_through_the_compositor_and_never_signals() {
    let mut child = spawn("exec sleep 60");
    let w = win(9, Some(child.id()));
    let backend = Mock::new(vec![w.clone()]);
    let r = execute(
        &backend,
        &w,
        Action::Disconnect,
        ActionOptions::default(),
        &security(),
    )
    .unwrap();
    assert_eq!(r.outcome, Outcome::Requested);
    assert!(r.signals_sent.is_empty());
    assert_eq!(*backend.disconnected.borrow(), vec!["9".to_string()]);
    assert!(backend.closed.borrow().is_empty());
    std::thread::sleep(Duration::from_millis(100));
    assert!(alive(&mut child), "disconnect must not signal the process");
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn disconnect_runs_the_safety_gate_before_the_compositor_acts() {
    let w = win(1, Some(std::process::id()));
    let backend = Mock::new(vec![w.clone()]);
    let err = execute(
        &backend,
        &w,
        Action::Disconnect,
        ActionOptions::default(),
        &security(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Blocked(_)), "{err}");
    assert!(backend.disconnected.borrow().is_empty());
}

#[test]
fn disconnect_is_refused_when_the_backend_cannot_do_it() {
    struct NoDisconnect(Mock);
    impl WindowBackend for NoDisconnect {
        fn name(&self) -> &'static str {
            "nodisc"
        }
        fn capabilities(&self) -> BackendCapabilities {
            BackendCapabilities {
                disconnect_client: Support::NotSupportedByCompositor,
                ..self.0.capabilities()
            }
        }
        fn compositor_version(&self) -> Option<String> {
            None
        }
        fn compositor_pid(&self) -> Result<Option<u32>> {
            Ok(None)
        }
        fn list_windows(&self) -> Result<Vec<WindowInfo>> {
            self.0.list_windows()
        }
        fn focused_window(&self) -> Result<Option<WindowInfo>> {
            Ok(None)
        }
        fn pick_window(&self) -> Result<Option<WindowInfo>> {
            Ok(None)
        }
        fn close_window(&self, w: &WindowInfo) -> Result<()> {
            self.0.close_window(w)
        }
        fn disconnect_client(&self, w: &WindowInfo) -> Result<()> {
            self.0.disconnect_client(w)
        }
    }
    let w = win(1, None);
    let backend = NoDisconnect(Mock::new(vec![w.clone()]));
    let err = execute(
        &backend,
        &w,
        Action::Disconnect,
        ActionOptions::default(),
        &security(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Unsupported(_)));
    assert!(
        backend.0.disconnected.borrow().is_empty(),
        "no fallback to another action"
    );
    assert!(backend.0.closed.borrow().is_empty());
}

#[test]
fn window_that_changed_owner_is_refused() {
    let mut victim = spawn("exec sleep 60");
    let mut other = spawn("exec sleep 60");
    // The window was picked with `victim`'s PID, but the compositor now says it is `other`'s.
    let picked = win(1, Some(victim.id()));
    let backend = Mock::new(vec![win(1, Some(other.id()))]);
    let err = execute(
        &backend,
        &picked,
        Action::Force,
        ActionOptions::default(),
        &security(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Target(_)), "{err}");
    std::thread::sleep(Duration::from_millis(100));
    assert!(alive(&mut victim) && alive(&mut other));
    for c in [&mut victim, &mut other] {
        c.kill().unwrap();
        c.wait().unwrap();
    }
}

#[test]
fn vanished_window_is_refused() {
    let mut child = spawn("exec sleep 60");
    let w = win(1, Some(child.id()));
    let backend = Mock::new(vec![]);
    let err = execute(
        &backend,
        &w,
        Action::Force,
        ActionOptions::default(),
        &security(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Target(_)));
    assert!(alive(&mut child));
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn window_without_pid_cannot_be_process_killed() {
    let w = win(1, None);
    let backend = Mock::new(vec![w.clone()]);
    let err = execute(
        &backend,
        &w,
        Action::Force,
        ActionOptions::default(),
        &security(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Unsupported(_)));
}

#[test]
fn protected_process_is_blocked_before_any_signal() {
    let me = std::process::id();
    let w = win(1, Some(me));
    let backend = Mock::new(vec![w.clone()]);
    let err = execute(
        &backend,
        &w,
        Action::Force,
        ActionOptions::default(),
        &security(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Blocked(_)), "{err}");
}

#[test]
fn other_windows_of_the_same_process_are_reported() {
    let mut child = spawn("exec sleep 60");
    let a = win(1, Some(child.id()));
    let b = win(2, Some(child.id()));
    let backend = Mock::new(vec![a.clone(), b]);
    let opts = ActionOptions {
        dry_run: true,
        ..Default::default()
    };
    let r = execute(&backend, &a, Action::Terminate, opts, &security()).unwrap();
    assert_eq!(r.shared_with.len(), 1);
    assert_eq!(r.shared_with[0].id.raw, "2");
    child.kill().unwrap();
    child.wait().unwrap();
}
