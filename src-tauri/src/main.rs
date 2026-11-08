#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser;

#[derive(Parser)]
#[command(name = "cite-track", about = "CiteTrack Native Desktop Companion & Analytics Studio")]
struct DesktopCli {
    /// Start minimized in the system tray / menu bar
    #[arg(long, default_value_t = false)]
    background: bool,

    /// Open Analytics Studio window immediately
    #[arg(long, default_value_t = false)]
    studio: bool,
}

fn main() {
    let args = DesktopCli::parse();
    cite_track_desktop_lib::run_desktop(args.background && !args.studio);
}
