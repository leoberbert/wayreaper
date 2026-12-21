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
