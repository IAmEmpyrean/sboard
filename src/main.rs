#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[cfg(windows)]
mod ui;
#[cfg(windows)]
fn main() -> eframe::Result<()> {
    ui::run()
}
#[cfg(not(windows))]
fn main() {
    eprintln!(
        "S&Board's desktop engine requires Windows 11. Core playback and import tests run on other platforms."
    );
}
