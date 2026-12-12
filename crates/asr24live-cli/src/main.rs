//! asr24live entry point — one binary, GUI-only since Phase 10.
//!
//! No subcommands: bare `asr24live` opens the GUI (the app's only
//! interactive surface — the Python `r`/`q` loop was dropped earlier,
//! and the `start`/`stop`/`status`/`daemon`/`hud`/`gui` plumbing went
//! away in Phase 10 when the service and HUD moved in-process). The
//! only flag left is `--hidden`, which login autostart uses to boot
//! with the tray icon only.

use std::process::ExitCode;

use clap::Parser;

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
}

fn main() -> ExitCode {
    let args = Args::parse();
    ExitCode::from(asr24live_gui::run(args.hidden) as u8)
}
