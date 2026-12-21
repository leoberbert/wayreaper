//! WayReaper: select, inspect and terminate windows on Wayland.
//!
//! Layering: `cli` -> `lib::run` -> `selection`/`core::action` -> `backends` (one per
//! compositor). Backends only expose what the compositor really offers.

pub mod backends;
pub mod cli;
pub mod core;
pub mod detection;
pub mod diagnostics;
pub mod error;
pub mod output;
pub mod overlay;
pub mod selection;

use std::io::IsTerminal;

use crate::cli::{Cli, Mode};
use crate::core::action::{ActionOptions, Outcome, execute};
use crate::core::inspect::InspectReport;
use crate::core::security::SecurityContext;
use crate::detection::Environment;
use crate::error::{Error, Exit, Result};
use crate::output::terminal::{self, Style};
use crate::selection::{Target, select};

/// Run the command described by `cli` and return the process exit code.
///
/// With `--notify`, the outcome (or the error) is also shown as a desktop notification.
pub fn run(cli: &Cli) -> Result<Exit> {
    let result = run_inner(cli);
    if cli.notify
        && let Err(error) = &result
        && let Some(notification) = output::notify::for_error(error)
    {
        show(&notification);
    }
    result
}

/// A notification that cannot be shown must not change the result of the operation.
fn show(notification: &output::notify::Notification) {
    if let Err(e) = output::notify::send(notification) {
        eprintln!("wayreaper: could not show the notification: {e}");
    }
}

fn run_inner(cli: &Cli) -> Result<Exit> {
    output::set_verbose(cli.verbose);
    let env = Environment::from_process_env();
    let mode = cli.mode();
    verbose!("mode: {mode:?}, environment: {env:?}");
    let out_style = Style::for_stream(&std::io::stdout());

    if mode == Mode::Doctor {
        let report = diagnostics::doctor::run(&env, cli.backend);
        if cli.json {
            print_json(&report)?;
        } else {
            print!("{}", terminal::render_doctor(&report, out_style));
        }
        return Ok(if report.operational {
            Exit::Success
        } else {
            Exit::BackendUnavailable
        });
    }

    let backend = detection::connect(&env, cli.backend)?;
    verbose!("backend: {}", backend.name());
    let caps = backend.capabilities();

    match mode {
        Mode::Doctor => unreachable!("handled above"),
        Mode::List => {
            if !caps.list_windows.is_usable() {
                return Err(unsupported(backend.name(), "listing windows"));
            }
            let windows = backend.list_windows()?;
            if cli.json {
                print_json(&windows)?;
            } else {
                print!("{}", terminal::render_windows(&windows, out_style));
            }
            Ok(Exit::Success)
        }
        Mode::Inspect { focused } => {
            if !caps.inspect.is_usable() {
                return Err(unsupported(backend.name(), "inspection"));
            }
            let window = select(backend.as_ref(), target(focused, "inspect"))?;
            let report = InspectReport::new(window);
            if cli.json {
                print_json(&report)?;
            } else {
                print!("{}", terminal::render_inspect(&report, out_style));
            }
            Ok(Exit::Success)
        }
        Mode::Reap { focused, action } => {
            let window = select(backend.as_ref(), target(focused, "act on"))?;
            verbose!("selected window: {window:?}");
            let security = SecurityContext::new(backend.compositor_pid()?);
            let opts = ActionOptions {
                dry_run: cli.dry_run,
                timeout: cli.timeout,
                escalate: cli.escalate,
            };
            let report = execute(backend.as_ref(), &window, action, opts, &security)?;
            if cli.notify {
                show(&output::notify::for_report(&report));
            }
            if cli.json {
                print_json(&report)?;
            } else {
                print!("{}", terminal::render_report(&report, out_style));
            }
            Ok(if report.outcome == Outcome::StillRunning {
                Exit::StillRunning
            } else {
                Exit::Success
            })
        }
    }
}

/// Prompt (stderr, terminal only) and choose the selection mode.
fn target(focused: bool, verb: &str) -> Target {
    if focused {
        Target::Focused
    } else {
        if std::io::stderr().is_terminal() {
            eprintln!("Click a window to {verb}. Esc cancels.");
        }
        Target::Pick
    }
}

fn unsupported(backend: &str, what: &str) -> Error {
    Error::Unsupported(format!("backend `{backend}` does not support {what}"))
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    output::print_json(value).map_err(|e| Error::Target(format!("cannot write JSON: {e}")))
}
