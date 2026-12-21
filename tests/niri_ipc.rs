//! The Niri backend against a fake compositor speaking the documented IPC protocol.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use wayreaper::backends::WindowBackend;
use wayreaper::backends::niri::NiriBackend;
use wayreaper::error::Error;

const WINDOW: &str = r#"{"id":19,"title":"Terminal","app_id":"term","pid":4242,"workspace_id":3,"is_focused":true,"is_floating":false,"layout":{"window_size":[986,1009],"tile_size":[986.0,1009.0]},"future_field":1}"#;

struct Fake {
    _dir: tempfile::TempDir,
    socket: PathBuf,
    requests: Arc<Mutex<Vec<String>>>,
}

/// Serves one request per connection; `reply` maps request line -> reply line.
fn fake(reply: impl Fn(&str) -> String + Send + 'static) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("niri.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let line = line.trim().to_string();
            let answer = reply(&line);
            log.lock().unwrap().push(line);
            let _ = writeln!(stream, "{answer}");
        }
    });
    Fake {
        _dir: dir,
        socket,
        requests,
    }
}

fn standard(request: &str) -> String {
    match request {
        r#""Version""# => r#"{"Ok":{"Version":"26.04 (test)"}}"#.into(),
        r#""Windows""# => format!(r#"{{"Ok":{{"Windows":[{WINDOW}]}}}}"#),
        r#""Workspaces""# => {
            r#"{"Ok":{"Workspaces":[{"id":3,"idx":2,"name":null,"output":"DP-1","is_active":true}]}}"#
                .into()
        }
        r#""FocusedWindow""# => format!(r#"{{"Ok":{{"FocusedWindow":{WINDOW}}}}}"#),
        r#""PickWindow""# => format!(r#"{{"Ok":{{"PickedWindow":{WINDOW}}}}}"#),
        r#"{"Action":{"CloseWindow":{"id":19}}}"# => r#"{"Ok":"Handled"}"#.into(),
        other => format!(r#"{{"Err":"unexpected request {other}"}}"#),
    }
}

#[test]
fn lists_windows_with_workspace_and_monitor() {
    let f = fake(standard);
    let backend = NiriBackend::connect(&f.socket).unwrap();
    let windows = backend.list_windows().unwrap();
    assert_eq!(windows.len(), 1);
    let w = &windows[0];
    assert_eq!(w.id.to_string(), "niri:19");
    assert_eq!(w.pid, Some(4242));
    assert_eq!(w.workspace.as_deref(), Some("2"));
    assert_eq!(w.monitor.as_deref(), Some("DP-1"));
    assert_eq!((w.size.unwrap().width, w.size.unwrap().height), (986, 1009));
    assert_eq!(w.focused, Some(true));
}

#[test]
fn pick_cancel_is_none_not_an_error() {
    let f = fake(|r| match r {
        r#""PickWindow""# => r#"{"Ok":{"PickedWindow":null}}"#.into(),
        other => standard(other),
    });
    let backend = NiriBackend::connect(&f.socket).unwrap();
    assert!(backend.pick_window().unwrap().is_none());
}

#[test]
fn pick_returns_the_clicked_window() {
    let f = fake(standard);
    let backend = NiriBackend::connect(&f.socket).unwrap();
    let w = backend.pick_window().unwrap().unwrap();
    assert_eq!(w.pid, Some(4242));
}

#[test]
fn close_targets_the_window_id_not_the_focused_one() {
    let f = fake(standard);
    let backend = NiriBackend::connect(&f.socket).unwrap();
    let w = backend.pick_window().unwrap().unwrap();
    backend.close_window(&w).unwrap();
    let sent = f.requests.lock().unwrap().clone();
    assert!(
        sent.contains(&r#"{"Action":{"CloseWindow":{"id":19}}}"#.to_string()),
        "requests: {sent:?}"
    );
}

#[test]
fn compositor_errors_surface_as_communication_errors() {
    let f = fake(|r| match r {
        r#""Windows""# => r#"{"Err":"boom"}"#.into(),
        other => standard(other),
    });
    let backend = NiriBackend::connect(&f.socket).unwrap();
    match backend.list_windows() {
        Err(Error::Communication { message, .. }) => assert!(message.contains("boom")),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn rejects_a_socket_that_is_not_niri() {
    let f = fake(|_| "garbage".into());
    assert!(matches!(
        NiriBackend::connect(&f.socket),
        Err(Error::Communication { .. })
    ));
    assert!(NiriBackend::connect("/nonexistent/niri.sock").is_err());
}

#[test]
fn compositor_pid_comes_from_socket_credentials() {
    // The fake server lives in this process, so SO_PEERCRED must report our PID.
    let f = fake(standard);
    let backend = NiriBackend::connect(&f.socket).unwrap();
    assert_eq!(backend.compositor_pid().unwrap(), Some(std::process::id()));
}

#[test]
fn windows_without_pid_stay_without_pid() {
    let f = fake(|r| {
        match r {
        r#""Windows""# => r#"{"Ok":{"Windows":[{"id":5,"title":null,"app_id":null,"pid":null,"workspace_id":null}]}}"#.into(),
        other => standard(other),
    }
    });
    let backend = NiriBackend::connect(&f.socket).unwrap();
    let w = &backend.list_windows().unwrap()[0];
    assert_eq!((w.pid, w.workspace.clone(), w.size), (None, None, None));
}
