//! Conversion of the JSON sent by the GNOME Shell extension.

use wayreaper::backends::gnome::{parse_window, parse_windows};
use wayreaper::core::window::ClientKind;
use wayreaper::error::Error;

const WINDOW: &str = r#"{"id":1165914777,"pid":7275,"app_id":"org.gnome.Ptyxis","title":"sleep","x":314,"y":132,"width":652,"height":489,"focused":true,"workspace":0,"monitor":0,"client":"wayland"}"#;

#[test]
fn converts_a_window() {
    let w = parse_window(WINDOW).unwrap();
    assert_eq!(w.id.to_string(), "gnome:1165914777");
    assert_eq!(w.pid, Some(7275));
    assert_eq!(
        w.workspace.as_deref(),
        Some("1"),
        "workspaces are shown 1-based"
    );
    assert_eq!((w.position.unwrap().x, w.position.unwrap().y), (314, 132));
    assert_eq!(w.client, Some(ClientKind::Wayland));
    assert_eq!(w.focused, Some(true));
}

#[test]
fn x11_clients_are_flagged() {
    let json = WINDOW.replace("wayland", "x11");
    assert_eq!(parse_window(&json).unwrap().client, Some(ClientKind::X11));
}

#[test]
fn missing_pid_stays_missing() {
    let json = WINDOW.replace("\"pid\":7275", "\"pid\":null");
    assert_eq!(parse_window(&json).unwrap().pid, None);
    let json = WINDOW.replace("\"pid\":7275", "\"pid\":0");
    assert_eq!(parse_window(&json).unwrap().pid, None);
}

#[test]
fn lists_parse_and_garbage_is_a_communication_error() {
    assert_eq!(
        parse_windows(&format!("[{WINDOW},{WINDOW}]"))
            .unwrap()
            .len(),
        2
    );
    assert!(parse_windows("[]").unwrap().is_empty());
    assert!(matches!(
        parse_windows("not json"),
        Err(Error::Communication { .. })
    ));
}
