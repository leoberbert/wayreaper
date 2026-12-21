//! The Hyprland backend against a fake IPC socket, plus the pure picking helpers.

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use wayreaper::backends::WindowBackend;
use wayreaper::backends::hyprland::{
    Clickable, HyprlandBackend, hit, parse_version, uses_lua_dispatchers, valid_address,
};
use wayreaper::error::Error;
use wayreaper::overlay::{Rect, paint};

const CLIENTS: &str = r#"[
 {"address":"0xaaa1","mapped":true,"hidden":false,"at":[12,52],"size":[600,700],"workspace":{"id":1,"name":"1"},"floating":false,"monitor":0,"class":"kitty","initialClass":"kitty","title":"~","pid":2255,"xwayland":false,"focusHistoryID":1},
 {"address":"0xbbb2","mapped":true,"hidden":false,"at":[300,100],"size":[400,300],"workspace":{"id":1,"name":"1"},"floating":true,"monitor":0,"class":"","initialClass":"xmsg","title":"hi","pid":3000,"xwayland":true,"focusHistoryID":0},
 {"address":"0xccc3","mapped":true,"hidden":false,"at":[0,0],"size":[500,500],"workspace":{"id":2,"name":"2"},"floating":false,"monitor":0,"class":"other","initialClass":"other","title":"off-screen workspace","pid":4000,"xwayland":false,"focusHistoryID":2},
 {"address":"0xddd4","mapped":false,"hidden":false,"at":[0,0],"size":[10,10],"workspace":{"id":1,"name":"1"},"floating":false,"monitor":0,"class":"ghost","pid":5000,"xwayland":false,"focusHistoryID":3}
]"#;
const MONITORS: &str = r#"[{"id":0,"name":"Virtual-1","x":0,"y":0,"width":1280,"height":800,"activeWorkspace":{"id":1,"name":"1"},"specialWorkspace":{"id":0,"name":""},"scale":1}]"#;

struct Fake {
    _dir: tempfile::TempDir,
    socket: PathBuf,
    requests: Arc<Mutex<Vec<String>>>,
}

fn fake(version: &'static str, extra: impl Fn(&str) -> Option<String> + Send + 'static) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join(".socket.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = String::new();
            stream.read_to_string(&mut request).unwrap();
            log.lock().unwrap().push(request.clone());
            let reply = extra(&request).unwrap_or_else(|| match request.as_str() {
                "j/version" => format!(r#"{{"version":"{version}"}}"#),
                "j/clients" => CLIENTS.to_string(),
                "j/monitors" => MONITORS.to_string(),
                "j/activewindow" => r#"{"address":"0xbbb2"}"#.to_string(),
                r if r.starts_with("dispatch ") => "ok".to_string(),
                _ => "unknown request".to_string(),
            });
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    Fake {
        _dir: dir,
        socket,
        requests,
    }
}

#[test]
fn lists_only_mapped_windows_with_client_kind_and_focus() {
    let f = fake("0.56.2", |_| None);
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    let ws = b.list_windows().unwrap();
    let ids: Vec<_> = ws.iter().map(|w| w.id.raw.as_str()).collect();
    assert_eq!(
        ids,
        ["0xaaa1", "0xbbb2", "0xccc3"],
        "unmapped windows are not listed"
    );
    let x = ws.iter().find(|w| w.id.raw == "0xbbb2").unwrap();
    assert_eq!(x.client, Some(wayreaper::core::window::ClientKind::X11));
    assert_eq!(
        x.app_id.as_deref(),
        Some("xmsg"),
        "falls back to the initial class"
    );
    assert_eq!(x.focused, Some(true));
    assert_eq!(ws[0].focused, Some(false));
    assert_eq!(ws[0].monitor.as_deref(), Some("Virtual-1"));
    assert_eq!(b.focused_window().unwrap().unwrap().id.raw, "0xbbb2");
}

#[test]
fn no_focused_window_is_none() {
    let f = fake("0.56.2", |r| {
        (r == "j/activewindow").then(|| "{}".to_string())
    });
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    assert!(b.focused_window().unwrap().is_none());
}

#[test]
fn close_uses_lua_dispatchers_from_0_55() {
    let f = fake("0.56.2", |_| None);
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    let w = b.list_windows().unwrap().remove(0);
    b.close_window(&w).unwrap();
    b.disconnect_client(&w).unwrap();
    let sent = f.requests.lock().unwrap().clone();
    assert!(
        sent.contains(
            &r#"dispatch hl.dsp.window.close({ window = "address:0xaaa1" })"#.to_string()
        ),
        "{sent:?}"
    );
    assert!(
        sent.contains(&r#"dispatch hl.dsp.window.kill({ window = "address:0xaaa1" })"#.to_string()),
        "{sent:?}"
    );
}

#[test]
fn older_versions_use_string_dispatchers_and_have_no_disconnect() {
    let f = fake("0.54.1", |_| None);
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    let w = b.list_windows().unwrap().remove(0);
    b.close_window(&w).unwrap();
    assert!(
        f.requests
            .lock()
            .unwrap()
            .contains(&"dispatch closewindow address:0xaaa1".to_string())
    );
    assert!(!b.capabilities().disconnect_client.is_usable());
    assert!(matches!(
        b.disconnect_client(&w),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn addresses_that_are_not_hex_never_reach_a_dispatcher() {
    let f = fake("0.56.2", |_| None);
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    let mut w = b.list_windows().unwrap().remove(0);
    for evil in ["", "0x", "0xzz", "\" }) os.execute(\"x\") --", "0xaaa1\n"] {
        w.id.raw = evil.to_string();
        assert!(b.close_window(&w).is_err(), "{evil:?}");
    }
    assert!(
        !f.requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.starts_with("dispatch"))
    );
}

#[test]
fn compositor_rejection_is_an_error() {
    let f = fake("0.56.2", |r| {
        r.starts_with("dispatch").then(|| "error: nope".to_string())
    });
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    let w = b.list_windows().unwrap().remove(0);
    assert!(matches!(
        b.close_window(&w),
        Err(Error::Communication { .. })
    ));
}

#[test]
fn rejects_a_socket_that_is_not_hyprland() {
    let f = fake("0.56.2", |_| Some("garbage".into()));
    assert!(matches!(
        HyprlandBackend::connect(&f.socket),
        Err(Error::Communication { .. })
    ));
}

#[test]
fn compositor_pid_comes_from_socket_credentials() {
    let f = fake("0.56.2", |_| None);
    let b = HyprlandBackend::connect(&f.socket).unwrap();
    assert_eq!(b.compositor_pid().unwrap(), Some(std::process::id()));
}

#[test]
fn version_parsing_and_dispatcher_style() {
    assert_eq!(parse_version("0.56.2"), Some((0, 56)));
    assert_eq!(parse_version("v0.54.0"), Some((0, 54)));
    assert_eq!(parse_version("nightly"), None);
    assert!(uses_lua_dispatchers((0, 55)) && uses_lua_dispatchers((1, 0)));
    assert!(!uses_lua_dispatchers((0, 54)));
    assert!(valid_address("0x55dfa16b8b80") && !valid_address("55dfa") && !valid_address("0x"));
}

#[test]
fn clicks_resolve_to_the_topmost_visible_window() {
    let windows: Vec<wayreaper::backends::hyprland::HyprWindow> =
        serde_json::from_str(CLIENTS).unwrap();
    let monitors: Vec<wayreaper::backends::hyprland::HyprMonitor> =
        serde_json::from_str(MONITORS).unwrap();
    let c = wayreaper::backends::hyprland::clickable(&windows, &monitors);
    let order: Vec<_> = c.iter().map(|w| w.address.as_str()).collect();
    assert_eq!(
        order,
        ["0xbbb2", "0xaaa1"],
        "floating first; other workspaces and unmapped windows excluded"
    );
    assert_eq!(
        hit(&c, 350, 150).unwrap().address,
        "0xbbb2",
        "the floating window covers the tiled one"
    );
    assert_eq!(hit(&c, 20, 60).unwrap().address, "0xaaa1");
    assert!(hit(&c, 1200, 700).is_none());
}

#[test]
fn hit_testing_uses_half_open_rectangles() {
    let c = vec![Clickable {
        address: "0x1".into(),
        rect: Rect {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        },
    }];
    assert!(hit(&c, 10, 10).is_some() && hit(&c, 29, 29).is_some());
    assert!(hit(&c, 30, 15).is_none() && hit(&c, 9, 15).is_none());
}

#[test]
fn overlay_paints_an_outlined_translucent_highlight() {
    let (w, h) = (20u32, 20u32);
    let px = paint(
        w,
        h,
        Some(Rect {
            x: 4,
            y: 4,
            width: 10,
            height: 10,
        }),
    );
    let at = |x: usize, y: usize| &px[(y * w as usize + x) * 4..][..4];
    assert_eq!(at(0, 0), [0, 0, 0, 0], "outside is fully transparent");
    assert_eq!(
        at(4, 4),
        [0x4e, 0x45, 0xff, 0xff],
        "border is solid Reaper Red (BGRA)"
    );
    assert_eq!(at(8, 8)[3], 0x30, "body is translucent");
    assert_eq!(paint(w, h, None), vec![0u8; (w * h * 4) as usize]);
    // A rectangle partly off-surface must not panic or write out of bounds.
    let _ = paint(
        w,
        h,
        Some(Rect {
            x: -5,
            y: -5,
            width: 100,
            height: 100,
        }),
    );
}
