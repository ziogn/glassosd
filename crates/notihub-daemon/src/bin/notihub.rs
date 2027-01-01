// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! notiHub entry point: `--version`/`--help` are answered without touching
//! Wayland or D-Bus; the daemon and the iced interface share one process.

use notihub_core::VERSION;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V" || a == "-v") {
        println!("notiHub {VERSION}");
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("notiHub {VERSION} - notification daemon and desktop portal backend");
        println!();
        println!("Usage: notihub [OPTIONS]");
        println!();
        println!("Options:");
        println!("  -v, -V, --version   Print version and exit");
        println!("  -h, --help          Print this help and exit");
        println!("      --no-ui         Run the daemon without a graphical interface");
        println!("      --headless      Alias for --no-ui");
        return;
    }
    let ui_allowed = !args.iter().any(|a| a == "--no-ui" || a == "--headless");
    std::process::exit(notihub_daemon::adapter::run_notihub(ui_allowed));
}
