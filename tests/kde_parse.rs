//! Conversion of KWin's `queryWindowInfo` property map.

use wayreaper::backends::kde::{InfoMap, window_from_info};
use zbus::zvariant::{OwnedValue, Value};

fn v<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
    OwnedValue::try_from(value.into()).unwrap()
}

fn konsole() -> InfoMap {
    let mut m = InfoMap::new();
    m.insert("uuid".into(), v("{685b32bd-b122-4656-913c-15085cc3605d}"));
    m.insert("caption".into(), v("~ : sleep - Konsole"));
    m.insert("resourceClass".into(), v("org.kde.konsole"));
    m.insert("desktopFile".into(), v("org.kde.konsole"));
    m.insert("pid".into(), v(32478_i32));
    m.insert("x".into(), v(19_i32));
    m.insert("y".into(), v(59_i32));
    m.insert("width".into(), v(1242_i32));
    m.insert("height".into(), v(641_i32));
    m
}

#[test]
fn converts_a_full_window() {
    let w = window_from_info(&konsole()).unwrap();
    assert_eq!(
        w.id.to_string(),
        "kde:{685b32bd-b122-4656-913c-15085cc3605d}"
    );
    assert_eq!(w.pid, Some(32478));
    assert_eq!(w.app_id.as_deref(), Some("org.kde.konsole"));
    assert_eq!((w.size.unwrap().width, w.size.unwrap().height), (1242, 641));
    assert_eq!((w.position.unwrap().x, w.position.unwrap().y), (19, 59));
    assert_eq!(
        w.focused, None,
        "KWin does not report focus here; must not be invented"
    );
}

#[test]
fn numeric_fields_accept_other_dbus_number_types() {
    let mut m = konsole();
    m.insert("width".into(), v(800.0_f64));
    m.insert("height".into(), v(600_u32));
    m.insert("pid".into(), v(7_i64));
    let w = window_from_info(&m).unwrap();
    assert_eq!((w.size.unwrap().width, w.size.unwrap().height), (800, 600));
    assert_eq!(w.pid, Some(7));
}

#[test]
fn unknown_window_is_none() {
    // getWindowInfo on a vanished window yields an empty map, or one without a UUID.
    assert!(window_from_info(&InfoMap::new()).is_none());
    let mut m = konsole();
    m.insert("uuid".into(), v(""));
    assert!(window_from_info(&m).is_none());
}

#[test]
fn invalid_pid_and_negative_size_are_dropped() {
    let mut m = konsole();
    m.insert("pid".into(), v(0_i32));
    m.insert("width".into(), v(-1_i32));
    let w = window_from_info(&m).unwrap();
    assert_eq!(w.pid, None);
    assert_eq!(w.size, None);
}

#[test]
fn app_id_falls_back_to_desktop_file() {
    let mut m = konsole();
    m.insert("resourceClass".into(), v(""));
    m.insert("desktopFile".into(), v("org.example.App"));
    assert_eq!(
        window_from_info(&m).unwrap().app_id.as_deref(),
        Some("org.example.App")
    );
}

mod scripts {
    use wayreaper::backends::kde::{close_script_body, parse_script_ok, parse_script_windows};
    use wayreaper::error::Error;

    const REPORT: &str = r#"{"windows":[{"id":"{4263fc3d-5792-4436-a52b-217edf0a9f96}","pid":9857,"app_id":"org.kde.konsole","desktop_file":"org.kde.konsole","title":"bash - Konsole","x":19,"y":59,"width":1242,"height":641,"focused":true,"workspace":1,"monitor":"Virtual-1"}]}"#;

    #[test]
    fn converts_a_scripted_window() {
        let w = &parse_script_windows(REPORT).unwrap()[0];
        assert_eq!(
            w.id.to_string(),
            "kde:{4263fc3d-5792-4436-a52b-217edf0a9f96}"
        );
        assert_eq!(w.pid, Some(9857));
        assert_eq!(w.workspace.as_deref(), Some("1"));
        assert_eq!(w.monitor.as_deref(), Some("Virtual-1"));
        assert_eq!(w.focused, Some(true));
        assert_eq!((w.size.unwrap().width, w.size.unwrap().height), (1242, 641));
    }

    #[test]
    fn qml_undefined_strings_are_dropped() {
        let json = REPORT.replace(
            "\"org.kde.konsole\",\"desktop_file\"",
            "\"undefined\",\"desktop_file\"",
        );
        let w = &parse_script_windows(&json).unwrap()[0];
        assert_eq!(
            w.app_id.as_deref(),
            Some("org.kde.konsole"),
            "falls back to the desktop file"
        );
    }

    #[test]
    fn empty_focus_is_an_empty_list_not_an_error() {
        assert!(
            parse_script_windows(r#"{"windows":[]}"#)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn script_failures_and_garbage_are_communication_errors() {
        for bad in [r#"{"error":"ReferenceError: x"}"#, "nope", r#"{"ok":true}"#] {
            assert!(
                matches!(parse_script_windows(bad), Err(Error::Communication { .. })),
                "{bad}"
            );
        }
    }

    #[test]
    fn close_reports_whether_the_window_was_found() {
        assert!(parse_script_ok(r#"{"ok":true}"#).unwrap());
        assert!(!parse_script_ok(r#"{"ok":false}"#).unwrap());
    }

    #[test]
    fn only_uuids_can_reach_the_script() {
        assert!(close_script_body("{4263fc3d-5792-4436-a52b-217edf0a9f96}").is_ok());
        for evil in ["", "\"; os.exit(); \"", "{a}\n", "x y", "a\\b"] {
            assert!(
                close_script_body(evil).is_err(),
                "{evil:?} must be rejected"
            );
        }
    }
}
