//! asr24live entry point — GUI by default, `doctor` and `toggle` for
//! the command line.
//!
//! Bare `asr24live` still opens the GUI (the app's only interactive
//! surface; `--hidden` is what login autostart uses to boot with the
//! tray icon only). The Wayland plan (`docs/wayland-support-plan.md`)
//! added two subcommands:
//!
//! - `asr24live doctor` (Phase 0) — print the detected session and the
//!   backend plan, no GUI.
//! - `asr24live toggle` (Phase 2) — toggle recording from the outside:
//!   compositor keybindings, the gsettings tier and remote/CLI use all
//!   reach the daemon through it (D-Bus primary, control-socket
//!   fallback — §8 Q4).

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "asr24live",
    version,
    about = "Push-to-talk speech to text — opens the GUI, the app's only interface."
)]
struct Args {
    /// Start with only the tray icon (for login autostart)
    #[arg(long)]
    hidden: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Print session detection + backend plan diagnostics (no GUI)
    Doctor,
    /// Toggle recording (what compositor keybindings should run)
    Toggle,
}

fn main() -> ExitCode {
    let args = Args::parse();
    if let Err(e) = asr24live_gui::autostart::integrate_appimage() {
        eprintln!("asr24live: desktop integration: {e}");
    }
    match args.command {
        Some(Command::Doctor) => {
            print!("{}", asr24live_platform::doctor_report());
            ExitCode::SUCCESS
        }
        Some(Command::Toggle) => match asr24live_core::send(asr24live_core::Command::Toggle) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        // GUI runs in-process (daemon + HUD included) — unchanged.
        None => ExitCode::from(asr24live_gui::run(args.hidden) as u8),
    }
}
