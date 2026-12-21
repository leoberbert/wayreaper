//! `--notify`: message content, and delivery to a notification service on a private bus.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use wayreaper::core::action::{Action, ActionReport, Outcome};
use wayreaper::core::process::ProcessInfo;
use wayreaper::core::window::{WindowId, WindowInfo};
use wayreaper::error::Error;
use wayreaper::output::notify::{Urgency, for_error, for_report, send_on};
use zbus::blocking::connection::Builder;
use zbus::zvariant::OwnedValue;

fn window(raw: &str) -> WindowInfo {
    WindowInfo {
        id: WindowId {
            backend: "mock",
            raw: raw.into(),
        },
        backend: "mock",
        app_id: Some("firefox".into()),
        title: Some("Mozilla Firefox".into()),
        pid: Some(1234),
        workspace: None,
        monitor: None,
        size: None,
        position: None,
        focused: None,
        floating: None,
        client: None,
    }
}

fn report(action: Action, outcome: Outcome, signals: &[&'static str]) -> ActionReport {
    ActionReport {
        window: window("1"),
        action,
        process: Some(ProcessInfo {
            pid: 1234,
            name: "firefox".into(),
            exe: None,
            uid: 1000,
            parent: 1,
            start_time: 1,
        }),
        signals_sent: signals.to_vec(),
        shared_with: vec![],
        outcome,
    }
}

#[test]
fn success_names_the_app_the_pid_and_what_really_happened() {
    let n = for_report(&report(Action::Terminate, Outcome::Exited, &["SIGTERM"]));
    assert_eq!(n.summary, "WayReaper");
    assert_eq!(n.body, "firefox (PID 1234): SIGTERM sent; process exited.");
    assert_eq!(n.urgency, Urgency::Normal);
}

#[test]
fn an_unconfirmed_signal_is_not_announced_as_an_exit() {
    let n = for_report(&report(Action::Terminate, Outcome::Requested, &["SIGTERM"]));
    assert!(n.body.contains("exit not confirmed"), "{}", n.body);
    assert!(!n.body.contains("process exited"));
}

#[test]
fn a_surviving_process_is_urgent() {
    let n = for_report(&report(Action::Force, Outcome::StillRunning, &["SIGKILL"]));
    assert_eq!(n.urgency, Urgency::Critical);
    assert!(n.summary.contains("still running"));
}

#[test]
fn dry_runs_say_so() {
    let n = for_report(&report(Action::Force, Outcome::DryRun, &[]));
    assert!(n.summary.contains("dry run") && n.body.contains("nothing was sent"));
}

#[test]
fn shared_processes_are_mentioned() {
    let mut r = report(Action::Terminate, Outcome::Exited, &["SIGTERM"]);
    r.shared_with = vec![window("2"), window("3")];
    assert!(for_report(&r).body.contains("also owns 2 other window(s)"));
}

#[test]
fn errors_notify_but_cancelling_does_not() {
    assert!(for_error(&Error::Cancelled).is_none());
    let blocked = for_error(&Error::Blocked("PID 1 is protected".into())).unwrap();
    assert_eq!(blocked.urgency, Urgency::Critical);
    assert!(blocked.summary.contains("blocked") && blocked.body.contains("PID 1 is protected"));
    assert!(
        for_error(&Error::Unsupported("x".into()))
            .unwrap()
            .summary
            .contains("not supported")
    );
}

/// Kills the private bus when dropped.
struct Bus {
    child: Child,
    address: String,
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn private_bus() -> Bus {
    let mut child = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon is required for this test");
    let mut address = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    Bus {
        child,
        address: address.trim().to_string(),
    }
}

type Received = (
    String,
    String,
    String,
    String,
    HashMap<String, OwnedValue>,
    i32,
);

struct FakeService {
    tx: Mutex<mpsc::Sender<Received>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl FakeService {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        _replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let _ = self.tx.lock().unwrap().send((
            app_name,
            app_icon,
            summary,
            body,
            hints,
            expire_timeout,
        ));
        42
    }
}

#[test]
fn delivers_the_notification_over_dbus() {
    let bus = private_bus();
    let (tx, rx) = mpsc::channel();
    let _service = Builder::address(bus.address.as_str())
        .unwrap()
        .name("org.freedesktop.Notifications")
        .unwrap()
        .serve_at(
            "/org/freedesktop/Notifications",
            FakeService { tx: Mutex::new(tx) },
        )
        .unwrap()
        .build()
        .unwrap();
    let client = Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();

    let n = for_report(&report(Action::Force, Outcome::StillRunning, &["SIGKILL"]));
    let id = send_on(&client, &n).unwrap();
    assert_eq!(id, 42);

    let (app, icon, summary, body, hints, timeout) =
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(app, "wayreaper");
    assert_eq!(icon, "dialog-warning");
    assert_eq!(summary, n.summary);
    assert_eq!(body, n.body);
    assert_eq!(
        u8::try_from(hints["urgency"].try_clone().unwrap()).unwrap(),
        2
    );
    assert_eq!(timeout, 10_000);
}

#[test]
fn a_missing_notification_service_is_an_error_not_a_hang() {
    let bus = private_bus();
    let client = Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let n = for_report(&report(Action::Terminate, Outcome::Exited, &["SIGTERM"]));
    assert!(matches!(
        send_on(&client, &n),
        Err(Error::Communication { .. })
    ));
}
