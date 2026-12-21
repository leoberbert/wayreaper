pub mod notify;
pub mod terminal;

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

static VERBOSE: AtomicBool = AtomicBool::new(false);

pub fn set_verbose(on: bool) {
    VERBOSE.store(on, Ordering::Relaxed);
}

pub fn verbose_enabled() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// Diagnostics go to stderr, only with `--verbose`.
#[macro_export]
macro_rules! verbose {
    ($($arg:tt)*) => {
        if $crate::output::verbose_enabled() {
            eprintln!("wayreaper: {}", format_args!($($arg)*));
        }
    };
}

/// Pretty JSON on stdout, no decoration.
pub fn print_json<T: Serialize>(value: &T) -> serde_json::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
