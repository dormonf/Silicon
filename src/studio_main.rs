#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
#![allow(dead_code)]
#[cfg(windows)]
mod capture;
#[cfg(any(target_os = "macos", all(test, not(windows))))]
#[path = "studio/editor/document.rs"]
mod document;
mod guide;
#[cfg(all(test, not(windows)))]
#[path = "studio/media/portable.rs"]
mod media_tests;
#[cfg(windows)]
mod output;
#[cfg(windows)]
mod prefs;
#[cfg(windows)]
mod profile;
#[cfg(any(target_os = "macos", all(test, not(windows))))]
#[path = "studio/editor/render.rs"]
mod render;
#[cfg(all(windows, feature = "distribution"))]
mod signin;
#[cfg(windows)]
mod snap;
#[cfg(windows)]
mod studio;

#[cfg(windows)]
fn main() {
    if let Err(e) = studio::run() {
        if let Ok(path) = profile::data_dir() {
            let _ = std::fs::write(path.join("Studio-error.txt"), &e);
        }
        if !std::env::args().any(|a| matches!(a.as_str(), "--init" | "--self-test")) {
            let _ = rfd::MessageDialog::new()
                .set_title("Silicon")
                .set_level(rfd::MessageLevel::Error)
                .set_description(&e)
                .show();
        }
        std::process::exit(1)
    }
}
#[cfg(target_os = "macos")]
#[path = "macos/studio.rs"]
mod mac;
#[cfg(target_os = "macos")]
fn main() {
    mac::run()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("Studio runs on Windows. Use cargo test for portable checks.");
}
