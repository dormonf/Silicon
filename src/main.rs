#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(windows)]
mod capture;
#[cfg(not(windows))]
mod capture {
    pub use crate::scroll::{Frame, Rect};
}
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod host;
mod output;
#[cfg(test)]
mod prefs;
mod profile;
mod scroll;
#[cfg(all(windows, feature = "distribution"))]
mod signin;
mod snap;
#[cfg(all(windows, feature = "distribution", target_arch = "x86_64"))]
mod update;
#[cfg(windows)]
fn main() {
    host::main()
}
#[cfg(target_os = "macos")]
#[path = "macos/host.rs"]
mod mac;
#[cfg(target_os = "macos")]
fn main() {
    mac::run()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("Silicon runs on Windows. Use cargo test for the cross-platform image checks.");
}
