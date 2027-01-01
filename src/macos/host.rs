use std::{
    ffi::{c_char, CStr},
    path::Path,
    process::Command,
};

extern "C" {
    fn silicon_menu();
}
pub fn run() {
    unsafe { silicon_menu() }
}

fn flags(mode: i32) -> Option<&'static [&'static str]> {
    match mode {
        0 => Some(&["-i", "-s"]),
        1 => Some(&["-i", "-W"]),
        2 => Some(&["-m"]),
        _ => None,
    }
}

// Called on a background queue with a fresh UUID path owned by the caller.
#[no_mangle]
unsafe extern "C" fn silicon_capture(mode: i32, destination: *const c_char) -> i32 {
    let Ok(name) = CStr::from_ptr(destination).to_str() else {
        return -1;
    };
    capture(
        mode,
        Path::new(name),
        Command::new("/usr/sbin/screencapture"),
    )
}
fn capture(mode: i32, path: &Path, mut command: Command) -> i32 {
    let Some(args) = flags(mode) else { return -1 };
    if !path.is_absolute() || path.exists() {
        return -1;
    }
    // Publish only complete images to the watched folder.
    let Some(file) = path.file_name() else {
        return -1;
    };
    let staging = path.with_file_name(format!(".{}", file.to_string_lossy()));
    if staging.try_exists().unwrap_or(true) {
        return -1;
    }
    let result = command
        .args(["-x", "-t", "png"])
        .args(args)
        .arg(&staging)
        .status();
    let code = match result {
        Ok(status)
            if status.success()
                && image::image_dimensions(&staging).is_ok()
                && !path.exists()
                && std::fs::rename(&staging, path).is_ok() =>
        {
            1
        }
        Ok(_) if mode != 2 && !staging.exists() => 0, // Escape or Control-copy
        _ => -1,
    };
    if code < 0 {
        let _ = std::fs::remove_file(staging);
    }
    code
}

#[test]
fn never_overwrite_existing_capture() {
    let file = std::env::temp_dir().join(format!("silicon-existing-{}.png", std::process::id()));
    let handle = std::fs::File::create_new(&file).unwrap();
    drop(handle);
    assert_eq!(capture(0, &file, Command::new("/usr/bin/true")), -1);
    assert!(file.exists());
    std::fs::remove_file(&file).unwrap();
    assert_eq!(capture(0, &file, Command::new("/usr/bin/true")), 0);
    assert!(!file.exists());
}
#[test]
fn explicit_modes_only() {
    assert_eq!(flags(0).unwrap(), ["-i", "-s"]);
    assert_eq!(flags(1).unwrap(), ["-i", "-W"]);
    assert_eq!(flags(2).unwrap(), ["-m"]);
    assert!(flags(3).is_none());
}
