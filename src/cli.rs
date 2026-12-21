//! Command-line interface. Conflicts between flags are declared here so that clap rejects
//! invalid combinations with exit code 2.

use std::time::Duration;

use clap::Parser;

use crate::backends::BackendKind;
use crate::core::action::Action;

const AFTER_HELP: &str = "\
Default action (no --graceful/--force): SIGTERM to the process owning the clicked window.\n\
Exit codes: 0 ok, 1 error, 2 usage, 3 backend unavailable, 4 unsupported,\n\
            5 blocked by safety check, 6 cancelled, 7 process still running";

/// Point. Click. Reap. The missing xkill for Wayland.
#[derive(Debug, Parser)]
#[command(name = "wayreaper", version, after_help = AFTER_HELP)]
pub struct Cli {
    /// Act on the focused window instead of picking one with the mouse
    #[arg(long, conflicts_with_all = ["list", "doctor"])]
    pub focused: bool,

    /// Ask the compositor to close the window (the application may prompt to save)
    #[arg(long, conflicts_with_all = ["force", "inspect", "list", "doctor", "timeout"])]
    pub graceful: bool,

    /// SIGKILL the process owning the window
    #[arg(long, conflicts_with_all = ["inspect", "list", "doctor", "escalate"])]
    pub force: bool,

    /// Disconnect the window's client through the compositor, like xkill (GNOME)
    #[arg(
        long,
        conflicts_with_all = ["graceful", "force", "inspect", "list", "doctor", "timeout", "escalate"]
    )]
    pub disconnect: bool,

    /// Show information about a window without touching it
    #[arg(long, conflicts_with_all = ["list", "doctor", "timeout", "dry_run"])]
    pub inspect: bool,

    /// List windows
    #[arg(long, conflicts_with_all = ["doctor", "timeout", "dry_run"])]
    pub list: bool,

    /// Diagnose the environment and the selected backend
    #[arg(long, conflicts_with_all = ["timeout", "dry_run"])]
    pub doctor: bool,

    /// Machine-readable output on stdout
    #[arg(long)]
    pub json: bool,

    /// Use this backend instead of auto-detection
    #[arg(long, value_name = "NAME")]
    pub backend: Option<BackendKind>,

    /// Select and validate the target, but send nothing
    #[arg(long)]
    pub dry_run: bool,

    /// Also show the result (or error) as a desktop notification; for keyboard shortcuts
    #[arg(long, conflicts_with_all = ["list", "doctor", "inspect"])]
    pub notify: bool,

    /// Diagnostics on stderr
    #[arg(short, long)]
    pub verbose: bool,

    /// Seconds to wait for the process to exit after SIGTERM
    #[arg(long, value_name = "SECONDS", value_parser = parse_seconds)]
    pub timeout: Option<Duration>,

    /// With --timeout: send SIGKILL if the process is still running when it elapses
    #[arg(long, requires = "timeout")]
    pub escalate: bool,
}

fn parse_seconds(raw: &str) -> Result<Duration, String> {
    let secs: f64 = raw
        .parse()
        .map_err(|_| format!("`{raw}` is not a number"))?;
    if secs <= 0.0 {
        return Err("must be greater than zero".into());
    }
    Duration::try_from_secs_f64(secs).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Doctor,
    List,
    Inspect { focused: bool },
    Reap { focused: bool, action: Action },
}

impl Cli {
    pub fn mode(&self) -> Mode {
        if self.doctor {
            Mode::Doctor
        } else if self.list {
            Mode::List
        } else if self.inspect {
            Mode::Inspect {
                focused: self.focused,
            }
        } else {
            let action = if self.graceful {
                Action::Graceful
            } else if self.disconnect {
                Action::Disconnect
            } else if self.force {
                Action::Force
            } else {
                Action::Terminate
            };
            Mode::Reap {
                focused: self.focused,
                action,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("wayreaper").chain(args.iter().copied()))
    }

    #[test]
    fn definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn default_is_pick_and_terminate() {
        assert_eq!(
            parse(&[]).unwrap().mode(),
            Mode::Reap {
                focused: false,
                action: Action::Terminate
            }
        );
    }

    #[test]
    fn rejects_contradictory_flags() {
        for args in [
            &["--graceful", "--force"][..],
            &["--disconnect", "--force"],
            &["--disconnect", "--timeout", "2"],
            &["--inspect", "--force"],
            &["--list", "--focused"],
            &["--doctor", "--dry-run"],
            &["--graceful", "--timeout", "3"],
            &["--escalate"],
            &["--force", "--escalate", "--timeout", "2"],
            &["--timeout", "0"],
            &["--notify", "--list"],
            &["--notify", "--inspect"],
        ] {
            assert!(parse(args).is_err(), "{args:?} should be rejected");
        }
    }

    #[test]
    fn notify_is_allowed_with_actions_and_dry_run() {
        for args in [
            &["--notify"][..],
            &["--notify", "--force"],
            &["--notify", "--graceful", "--focused"],
            &["--notify", "--dry-run"],
        ] {
            assert!(parse(args).unwrap().notify, "{args:?}");
        }
    }

    #[test]
    fn accepts_escalation_with_timeout() {
        let cli = parse(&["--timeout", "2.5", "--escalate"]).unwrap();
        assert_eq!(cli.timeout, Some(Duration::from_millis(2500)));
        assert!(cli.escalate);
    }
}
