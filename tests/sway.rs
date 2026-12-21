//! The Sway backend against a fake i3-ipc server, plus tree and click-resolution helpers.

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use wayreaper::backends::WindowBackend;
use wayreaper::backends::sway::{SwayBackend, clickable, hit, windows_from_tree};
use wayreaper::core::window::ClientKind;
use wayreaper::error::Error;

fn rect(x: i32, y: i32, w: i32, h: i32) -> String {
    format!(r#"{{"x":{x},"y":{y},"width":{w},"height":{h}}}"#)
}

/// root > output Virtual-1 > workspace 1 > [container 10 > (tiled 5, tiled 8 xwayland)] + floating 6, 7;
/// plus a scratchpad workspace under the `__i3` pseudo output holding a hidden window 9.
fn tree() -> String {
    format!(
        r#"{{"id":1,"type":"root","name":"root","focused":false,"rect":{r},"nodes":[
  {{"id":2147483647,"type":"output","name":"__i3","focused":false,"rect":{r},"focus":[2147483646],"floating_nodes":[],"nodes":[
     {{"id":2147483646,"type":"workspace","name":"__i3_scratch","focused":false,"rect":{r},"focus":[9],"nodes":[],
       "floating_nodes":[{{"id":9,"type":"floating_con","name":"hidden","pid":9000,"app_id":"scratch","focused":false,"visible":false,"rect":{h}}}]}}]}},
  {{"id":3,"type":"output","name":"Virtual-1","focused":false,"rect":{r},"focus":[4],"floating_nodes":[],"nodes":[
     {{"id":4,"type":"workspace","name":"1","focused":false,"rect":{r},"focus":[7,10,6],
       "nodes":[{{"id":10,"type":"con","name":"","focused":false,"rect":{r},"focus":[8,5],"floating_nodes":[],"nodes":[
           {{"id":5,"type":"con","name":"~","pid":1449,"app_id":"footclient","focused":false,"visible":true,"rect":{left}}},
           {{"id":8,"type":"con","name":"xmsg","pid":3000,"app_id":null,"focused":false,"visible":true,"rect":{right},"window_properties":{{"class":"Xmessage"}}}}]}}],
       "floating_nodes":[
         {{"id":6,"type":"floating_con","name":"older","pid":1449,"app_id":"footclient","focused":false,"visible":true,"rect":{fl}}},
         {{"id":7,"type":"floating_con","name":"newer","pid":1449,"app_id":"footclient","focused":true,"visible":true,"rect":{fl}}}]}}]}}]}}"#,
        r = rect(0, 0, 1280, 800),
        h = rect(0, 0, 100, 100),
        left = rect(4, 30, 635, 766),
        right = rect(641, 30, 635, 766),
        fl = rect(288, 169, 703, 488),
    )
}

struct Fake {
    _dir: tempfile::TempDir,
    socket: PathBuf,
    commands: Arc<Mutex<Vec<String>>>,
}

fn frame(payload: &str) -> Vec<u8> {
    let mut m = b"i3-ipc".to_vec();
    m.extend((payload.len() as u32).to_ne_bytes());
    m.extend(0u32.to_ne_bytes());
    m.extend(payload.as_bytes());
    m
}

fn fake(command_reply: &'static str, garbage: bool) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("sway-ipc.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let commands = Arc::new(Mutex::new(Vec::new()));
    let log = commands.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut head = [0u8; 14];
            if stream.read_exact(&mut head).is_err() {
                continue;
            }
            let len = u32::from_ne_bytes(head[6..10].try_into().unwrap()) as usize;
            let ty = u32::from_ne_bytes(head[10..14].try_into().unwrap());
            let mut body = vec![0u8; len];
            stream.read_exact(&mut body).unwrap();
            if garbage {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n.....");
                continue;
            }
            let reply = match ty {
                0 => {
                    log.lock().unwrap().push(String::from_utf8(body).unwrap());
                    command_reply.to_string()
                }
                3 => format!(
                    r#"[{{"name":"Virtual-1","rect":{}}}]"#,
                    rect(0, 0, 1280, 800)
                ),
                4 => tree(),
                7 => r#"{"human_readable":"1.12","major":1,"minor":12}"#.to_string(),
                _ => "[]".to_string(),
            };
            let _ = stream.write_all(&frame(&reply));
        }
    });
    Fake {
        _dir: dir,
        socket,
        commands,
    }
}

#[test]
fn finds_every_window_with_its_context() {
    let ws = windows_from_tree(&tree()).unwrap();
    let mut ids: Vec<_> = ws.iter().map(|w| w.info.id.raw.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["5", "6", "7", "8", "9"], "containers are not windows");
    let by = |id: &str| ws.iter().find(|w| w.info.id.raw == id).unwrap();
    assert_eq!(by("5").info.workspace.as_deref(), Some("1"));
    assert_eq!(by("5").info.monitor.as_deref(), Some("Virtual-1"));
    assert_eq!(
        by("9").info.monitor,
        None,
        "the __i3 pseudo output is not a monitor"
    );
    assert_eq!(by("9").info.workspace.as_deref(), Some("__i3_scratch"));
    assert_eq!(by("7").info.focused, Some(true));
    assert_eq!(by("6").info.floating, Some(true));
}

#[test]
fn xwayland_windows_are_flagged_and_use_the_x11_class() {
    let ws = windows_from_tree(&tree()).unwrap();
    let x = ws.iter().find(|w| w.info.id.raw == "8").unwrap();
    assert_eq!(x.info.client, Some(ClientKind::X11));
    assert_eq!(x.info.app_id.as_deref(), Some("Xmessage"));
    let w = ws.iter().find(|w| w.info.id.raw == "5").unwrap();
    assert_eq!(w.info.client, Some(ClientKind::Wayland));
}

#[test]
fn clicks_resolve_floating_first_then_by_focus_and_skip_hidden() {
    let ws = windows_from_tree(&tree()).unwrap();
    let c = clickable(&ws);
    let order: Vec<_> = c.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(
        order,
        ["7", "6", "8", "5"],
        "floating (most recent first), then tiled; hidden 9 excluded"
    );
    assert_eq!(
        hit(&c, 400, 300).unwrap().0,
        "7",
        "the newest floating window covers the tiled ones"
    );
    assert_eq!(hit(&c, 10, 40).unwrap().0, "5");
    assert_eq!(hit(&c, 1000, 700).unwrap().0, "8");
    assert!(hit(&c, 2000, 2000).is_none());
}

#[test]
fn backend_lists_focuses_and_reports_version() {
    let f = fake(r#"[{"success":true}]"#, false);
    let b = SwayBackend::connect(&f.socket).unwrap();
    assert_eq!(b.compositor_version().as_deref(), Some("1.12"));
    assert_eq!(b.list_windows().unwrap().len(), 5);
    assert_eq!(b.focused_window().unwrap().unwrap().id.raw, "7");
    assert_eq!(b.compositor_pid().unwrap(), Some(std::process::id()));
}

#[test]
fn close_targets_the_container_id_only() {
    let f = fake(r#"[{"success":true}]"#, false);
    let b = SwayBackend::connect(&f.socket).unwrap();
    let mut w = b
        .list_windows()
        .unwrap()
        .into_iter()
        .find(|w| w.id.raw == "6")
        .unwrap();
    b.close_window(&w).unwrap();
    assert_eq!(*f.commands.lock().unwrap(), ["[con_id=6] kill"]);
    for evil in ["6; exec rm -rf ~", "", "-1", "6 "] {
        w.id.raw = evil.to_string();
        assert!(b.close_window(&w).is_err(), "{evil:?}");
    }
    assert_eq!(
        f.commands.lock().unwrap().len(),
        1,
        "malformed ids never reach sway"
    );
}

#[test]
fn sway_refusal_is_reported() {
    let f = fake(r#"[{"success":false,"error":"No matching node."}]"#, false);
    let b = SwayBackend::connect(&f.socket).unwrap();
    let w = b.list_windows().unwrap().remove(0);
    match b.close_window(&w) {
        Err(Error::Target(m)) => assert!(m.contains("No matching node")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn rejects_a_socket_that_does_not_speak_i3_ipc() {
    let f = fake("[]", true);
    assert!(matches!(
        SwayBackend::connect(&f.socket),
        Err(Error::Communication { .. })
    ));
    assert!(SwayBackend::connect("/nonexistent/sway.sock").is_err());
}

#[test]
fn disconnect_is_not_offered() {
    let f = fake("[]", false);
    let b = SwayBackend::connect(&f.socket).unwrap();
    assert!(!b.capabilities().disconnect_client.is_usable());
    let w = b.list_windows().unwrap().remove(0);
    assert!(matches!(
        b.disconnect_client(&w),
        Err(Error::Unsupported(_))
    ));
}
