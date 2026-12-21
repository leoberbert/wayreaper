//! Pure checks: /proc parsing, the safety gate and environment inference.

use std::collections::BTreeMap;
use std::path::PathBuf;

use wayreaper::backends::BackendKind;
use wayreaper::core::process::{ProcessInfo, lineage, parse_stat};
use wayreaper::core::security::SecurityContext;
use wayreaper::detection::Environment;

fn info(pid: u32, uid: u32, parent: u32) -> ProcessInfo {
    ProcessInfo {
        pid,
        name: "x".into(),
        exe: None,
        uid,
        parent,
        start_time: 1,
    }
}

fn ctx() -> SecurityContext {
    let mut protected = BTreeMap::new();
    protected.insert(500, "it is the compositor".to_string());
    SecurityContext {
        self_pid: 900,
        euid: 1000,
        protected,
    }
}

#[test]
fn stat_parsing_survives_hostile_comm() {
    // comm containing spaces and parentheses must not shift the numeric fields.
    let stat = "42 (we ird) name)) S 7 42 42 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 98765 1000 100 \
                18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0";
    let parsed = parse_stat(stat).unwrap();
    assert_eq!(parsed.comm, "we ird) name)");
    assert_eq!(parsed.parent, 7);
    assert_eq!(parsed.start_time, 98765);
}

#[test]
fn stat_parsing_rejects_garbage() {
    assert!(parse_stat("").is_none());
    assert!(parse_stat("1 (a) S").is_none());
}

#[test]
fn gate_allows_an_ordinary_own_process() {
    assert!(ctx().check(&info(4000, 1000, 1)).is_ok());
}

#[test]
fn gate_blocks_dangerous_targets() {
    let c = ctx();
    for (target, why) in [
        (info(1, 1000, 0), "PID 1"),
        (info(900, 1000, 1), "self"),
        (info(500, 1000, 1), "compositor"),
        (info(4000, 0, 1), "other owner"),
        (info(4000, 1000, 2), "kernel thread child"),
        (info(2, 1000, 0), "kthreadd"),
    ] {
        assert!(c.check(&target).is_err(), "{why} must be blocked");
    }
}

#[test]
fn compositor_ancestry_is_protected() {
    // Our own parent chain stands in for "compositor and its launchers".
    let me = std::process::id();
    let c = SecurityContext::new(Some(me));
    let chain = lineage(me);
    assert!(chain.len() >= 2, "test process must have a parent chain");
    for pid in chain {
        assert!(c.protected.contains_key(&pid), "{pid} should be protected");
    }
}

#[test]
fn self_is_always_protected() {
    let c = SecurityContext::new(None);
    let me = ProcessInfo::read(std::process::id()).unwrap();
    assert!(c.check(&me).is_err());
}

fn env(pairs: &[(&str, &str)]) -> Environment {
    Environment::from_lookup(|k| {
        pairs
            .iter()
            .find(|(key, _)| *key == k)
            .map(|(_, v)| v.to_string())
    })
}

#[test]
fn compositor_ipc_variables_beat_desktop_names() {
    let e = env(&[
        ("NIRI_SOCKET", "/run/user/1000/niri.sock"),
        ("XDG_CURRENT_DESKTOP", "GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
    ]);
    assert_eq!(e.candidates(), vec![BackendKind::Niri, BackendKind::Gnome]);
    assert_eq!(
        e.niri_socket,
        Some(PathBuf::from("/run/user/1000/niri.sock"))
    );
}

#[test]
fn desktop_lists_are_split_and_deduplicated() {
    let e = env(&[
        ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
        ("XDG_SESSION_DESKTOP", "gnome"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("DISPLAY", ":0"),
    ]);
    // Wayland session with XWayland's DISPLAY: X11 is not a candidate.
    assert_eq!(e.candidates(), vec![BackendKind::Gnome]);
}

#[test]
fn x11_only_when_session_is_not_wayland() {
    let e = env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]);
    assert_eq!(e.candidates(), vec![BackendKind::X11]);
    assert!(env(&[]).candidates().is_empty());
}

#[test]
fn empty_variables_are_treated_as_unset() {
    let e = env(&[("NIRI_SOCKET", ""), ("XDG_CURRENT_DESKTOP", "")]);
    assert!(e.candidates().is_empty());
}
