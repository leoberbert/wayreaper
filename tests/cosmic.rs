//! COSMIC window mapping: states, per-output geometry to global coordinates, click targets.

use wayreaper::backends::cosmic::{
    OutputSnapshot, ToplevelSnapshot, clickable, decode_states, hit, windows_from_snapshots,
};
use wayreaper::overlay::Rect;

fn outputs() -> Vec<OutputSnapshot> {
    vec![
        OutputSnapshot {
            id: 10,
            name: Some("eDP-1".into()),
            x: 0,
            y: 0,
        },
        OutputSnapshot {
            id: 11,
            name: Some("HDMI-A-1".into()),
            x: 1920,
            y: 0,
        },
    ]
}

fn toplevel(id: &str, states: &[u32], geometry: &[(u32, i32, i32, i32, i32)]) -> ToplevelSnapshot {
    ToplevelSnapshot {
        identifier: Some(id.into()),
        title: Some(format!("title {id}")),
        app_id: Some("com.example.app".into()),
        states: Some(states.to_vec()),
        geometry: geometry.to_vec(),
    }
}

#[test]
fn states_decode_as_native_endian_u32() {
    let raw: Vec<u8> = [2u32, 1u32].iter().flat_map(|s| s.to_ne_bytes()).collect();
    assert_eq!(decode_states(&raw), vec![2, 1]);
    // A trailing partial word is dropped, never read as a state.
    assert_eq!(decode_states(&[2, 0, 0, 0, 9, 9]), vec![2]);
    assert!(decode_states(&[]).is_empty());
}

#[test]
fn geometry_is_translated_by_the_output_origin() {
    let windows = windows_from_snapshots(
        &[toplevel("a", &[], &[(11, 100, 50, 800, 600)])],
        &outputs(),
    );
    let w = &windows[0];
    assert_eq!(
        w.rect,
        Some(Rect {
            x: 2020,
            y: 50,
            width: 800,
            height: 600
        })
    );
    assert_eq!(w.info.position.map(|p| (p.x, p.y)), Some((2020, 50)));
    assert_eq!(w.info.size.map(|s| (s.width, s.height)), Some((800, 600)));
    assert_eq!(w.info.monitor.as_deref(), Some("HDMI-A-1"));
}

#[test]
fn nothing_is_invented_for_what_cosmic_does_not_report() {
    let windows =
        windows_from_snapshots(&[toplevel("a", &[], &[(10, 0, 0, 100, 100)])], &outputs());
    let info = &windows[0].info;
    assert_eq!(info.pid, None);
    assert_eq!(info.workspace, None);
    assert_eq!(info.floating, None);
    assert_eq!(info.client, None);
    assert_eq!(info.id.to_string(), "cosmic:a");
}

#[test]
fn window_without_geometry_or_with_unknown_output_has_no_position() {
    let none = toplevel("a", &[], &[]);
    let unknown = toplevel("b", &[], &[(99, 0, 0, 100, 100)]);
    let empty = toplevel("c", &[], &[(10, 0, 0, 0, 0)]);
    let windows = windows_from_snapshots(&[none, unknown, empty], &outputs());
    assert_eq!(windows.len(), 3);
    for w in &windows {
        assert_eq!(w.rect, None);
        assert_eq!(w.info.size, None);
        assert_eq!(w.info.position, None);
    }
    assert!(clickable(&windows).is_empty());
}

#[test]
fn toplevel_without_identifier_cannot_be_addressed() {
    let mut nameless = toplevel("a", &[], &[(10, 0, 0, 100, 100)]);
    nameless.identifier = None;
    assert!(windows_from_snapshots(&[nameless], &outputs()).is_empty());
}

#[test]
fn focus_comes_from_the_activated_state() {
    let windows = windows_from_snapshots(
        &[
            toplevel("a", &[], &[(10, 0, 0, 100, 100)]),
            toplevel("b", &[2], &[(10, 0, 0, 100, 100)]),
        ],
        &outputs(),
    );
    assert_eq!(windows[0].info.focused, Some(false));
    assert_eq!(windows[1].info.focused, Some(true));
}

#[test]
fn empty_title_and_app_id_become_none() {
    let mut t = toplevel("a", &[], &[]);
    t.title = Some(String::new());
    t.app_id = Some(String::new());
    let info = &windows_from_snapshots(&[t], &outputs())[0].info;
    assert_eq!(info.title, None);
    assert_eq!(info.app_id, None);
}

#[test]
fn minimized_windows_are_not_click_targets_and_focus_wins_overlaps() {
    let windows = windows_from_snapshots(
        &[
            toplevel("back", &[], &[(10, 0, 0, 500, 500)]),
            toplevel("gone", &[1], &[(10, 0, 0, 500, 500)]),
            toplevel("front", &[2], &[(10, 100, 100, 200, 200)]),
        ],
        &outputs(),
    );
    let targets = clickable(&windows);
    let ids: Vec<&str> = targets.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["front", "back"]);
    // Inside both: the focused one is taken. Only inside the big one: the big one.
    assert_eq!(hit(&targets, 150, 150).map(|t| t.0.as_str()), Some("front"));
    assert_eq!(hit(&targets, 10, 10).map(|t| t.0.as_str()), Some("back"));
    assert!(hit(&targets, 600, 600).is_none());
}
