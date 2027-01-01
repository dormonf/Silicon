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

// Called on a background queue with an unused path owned by the caller. The system tool plays
// the capture sound, following the sound effects setting in macOS.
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
    run_capture(
        path,
        |staging| {
            command
                .args(["-t", "png"])
                .args(args)
                .arg(staging)
                .status()
                .map(|status| status.success())
        },
        mode != 2,
    )
}

fn run_capture(
    path: &Path,
    run: impl FnOnce(&Path) -> std::io::Result<bool>,
    interactive: bool,
) -> i32 {
    use std::{fs, os::unix::fs::DirBuilderExt};
    // macOS stages its own output by prefixing the filename with a dot.
    // A dot-prefixed destination collides with that temporary file.
    // Hide the directory instead so Studio sees only completed captures.
    let Some(file) = path.file_name() else {
        return -1;
    };
    let dir = path.with_file_name(format!(".{}.capture", file.to_string_lossy()));
    if fs::DirBuilder::new().mode(0o700).create(&dir).is_err() {
        return -2;
    }
    let staging = dir.join("capture.png");
    let code = match run(&staging) {
        Err(_) => -3,
        Ok(_) if interactive && !staging.exists() => 0,
        Ok(false) => -4,
        Ok(true) if image::image_dimensions(&staging).is_err() => -5,
        Ok(true) if path.exists() || fs::rename(&staging, path).is_err() => -2,
        Ok(true) => 1,
    };
    if code < 0 {
        let _ = fs::remove_file(&staging);
    }
    let _ = fs::remove_dir(&dir);
    code
}

#[test]
fn region_capture_publishes_complete_png_only() {
    let root = std::env::temp_dir().join(format!("silicon-region-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("Silicon test.png");
    assert_eq!(
        run_capture(
            &file,
            |stage| {
                assert!(!stage
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with('.'));
                assert!(!file.exists());
                image::RgbaImage::new(32, 24).save(stage).unwrap();
                Ok(true)
            },
            true
        ),
        1
    );
    assert_eq!(image::open(&file).unwrap().width(), 32);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(
        run_capture(
            &file,
            |stage| {
                std::fs::write(stage, b"truncated")?;
                Ok(true)
            },
            true
        ),
        -5
    );
    assert!(!file.exists());
    std::fs::remove_dir(root).unwrap();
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

// The OS adapter verifies ownership and moves eligible files to Trash.
#[no_mangle]
extern "C" fn silicon_expired(modified: u64, now: u64, days: i64) -> bool {
    (1..=36500).contains(&days) && now.saturating_sub(modified) >= days as u64 * 86400
}

#[test]
fn retention_requires_a_valid_explicit_age() {
    for days in [7, 14, 30, 90, 33, 36500] {
        let boundary = 100 + days as u64 * 86400;
        assert!(silicon_expired(100, boundary, days));
        assert!(!silicon_expired(100, boundary - 1, days));
        assert!(!silicon_expired(boundary, 100, days));
    }
    for days in [-1, 0, 36501] {
        assert!(!silicon_expired(0, u64::MAX, days));
    }
}
