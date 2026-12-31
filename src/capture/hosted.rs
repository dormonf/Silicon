//! Opt-in, live desktop checks. Only the apps launched here receive probes.
//! No simulated input, clipboard operations, window titles or image files.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use crate::snap::Kind;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut id) };
    id
}

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        // Use only the process handle returned by spawn. Never close another
        // window by a common class name or kill an entire browser by name.
        if self.0.kill().is_ok() {
            let _ = self.0.wait();
        }
    }
}

// The HTML fixture fills the entire scrolling document with #1f76c9.
// Measure its visible extent independently of UIA and the render host HWND.
fn page(surface: &Surface, outer: Rect) -> Option<Rect> {
    let colored = |x, y| {
        let [b, g, r, _] = surface.pixel(x, y);
        b.abs_diff(201) <= 6 && g.abs_diff(118) <= 6 && r.abs_diff(31) <= 6
    };
    let (cx, cy) = (outer.w / 2, outer.h / 2);
    if !colored(cx, cy) {
        return None;
    }
    let left = (0..cx).rev().take_while(|&x| colored(x, cy)).count() as i32;
    let right = (cx..outer.w).take_while(|&x| colored(x, cy)).count() as i32;
    let top = (0..cy).rev().take_while(|&y| colored(cx, y)).count() as i32;
    let bottom = (cy..outer.h).take_while(|&y| colored(cx, y)).count() as i32;
    (left + right > outer.w / 2 && top + bottom > outer.h / 2).then_some(Rect::new(
        outer.x + cx - left,
        outer.y + cy - top,
        left + right,
        top + bottom,
    ))
}

fn editor(child: HWND, root: HWND, outer: Rect) -> Option<Rect> {
    let class = window_class(child).to_ascii_lowercase();
    if class != "edit" && !class.starts_with("richedit") {
        return None;
    }
    let mut bounds = RECT::default();
    let mut client = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        if GetWindowRect(child, &mut bounds) == 0
            || GetClientRect(root, &mut client) == 0
            || ClientToScreen(root, &mut origin) == 0
        {
            return None;
        }
    }
    let client = Rect::new(origin.x, origin.y, client.right, client.bottom);
    Some(
        Rect::from_win(bounds)
            .intersection(client)
            .intersection(outer),
    )
}

fn check(
    targets: &Targets,
    frozen: &Surface,
    outer: Rect,
    point: POINT,
    expected: Rect,
    browser: bool,
) -> Result<(), String> {
    // Freeze only this app's window. View.screen supplies the bitmap origin.
    let view = View {
        screen: outer,
        display: monitor_at(point),
        selected: Rect::default(),
        point,
        dpi: dpi_at(point),
        zoom: 9,
        cursor: false,
        color: false,
        rgb: false,
        help: true,
        dragging: false,
        scrollable: false,
        mode: "REGION",
        position: None,
    };
    let mut hover = Hover::default();
    let first = hover.select(targets, frozen, view, false, false);
    // Allow the production asynchronous probe its full 480 ms budget, even
    // when the first update only contains ancestors of the actual document.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(550) {
        sleep(Duration::from_millis(25));
        hover.poll(view);
    }
    let (area, kind) = hover.select(targets, frozen, view, false, false);
    let gutter = unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, view.dpi as u32) }.max(2);
    let matches_content = |r: Rect| {
        // This left-to-right page scrolls vertically only. Its paint ends
        // before the right scrollbar. No other edge should include a frame.
        let right_tolerance = if browser { gutter as u32 + 1 } else { 2 };
        r.contains(point)
            && r.x.abs_diff(expected.x) <= 2
            && r.y.abs_diff(expected.y) <= 2
            && r.right() >= expected.right() - 2
            && r.right().abs_diff(expected.right()) <= right_tolerance
            && r.bottom().abs_diff(expected.bottom()) <= 2
    };
    let hits = hover.uia_hits();
    let uia = hits.iter().find(|hit| {
        (hit.kind == Kind::Document || (!browser && hit.kind == Kind::Editor))
            && matches_content(hit.rect)
    });
    println!(
        "point=({}, {}) dpi={} expected={expected:?} initial={first:?} settled={kind} {area:?} scrollable={} UIA={uia:?}",
        point.x, point.y, view.dpi, hover.scroll_target(area)
    );
    if uia.is_none() {
        return Err(format!(
            "no matching UIA content role, probe returned {hits:?}"
        ));
    }
    if browser && !matches_content(first.0) {
        return Err("initial browser preview includes a frame or misses page content".into());
    }
    if !hover.scroll_target(area) {
        return Err("long document did not expose a scroll target".into());
    }
    // Classic Notepad may have a single Edit covering its entire client.
    let role_ok = if browser {
        kind == "PAGE"
    } else {
        matches!(kind, "EDITOR" | "DOCUMENT" | "CLIENT")
    };
    if !role_ok || !matches_content(area) || !outer.covers(area) || area.y <= outer.y {
        return Err("default hover did not select the measured content".into());
    }
    let mut chrome = view;
    chrome.point.y = if browser {
        expected.y - 12
    } else {
        outer.y + 12
    };
    if targets.window_at(chrome.point) != targets.window_at(point) {
        return Err("the title or browser toolbar was obscured".into());
    }
    let mut bar = Hover::default();
    bar.select(targets, frozen, chrome, false, false);
    sleep(Duration::from_millis(550));
    bar.poll(chrome);
    let (rect, role) = bar.select(targets, frozen, chrome, false, false);
    println!(
        "chrome point=({}, {}) selected={role} {rect:?}",
        point.x, chrome.point.y
    );
    if !rect.contains(chrome.point)
        || (browser && (role == "PAGE" || rect == area))
        || (!browser && (role != "WINDOW" || rect != outer))
    {
        return Err("title or toolbar was mistaken for content".into());
    }
    Ok(())
}

fn exercise(exe: &Path, dir: &Path, browser: bool, screen: Rect) -> Result<(), String> {
    let mut command = Command::new(exe);
    if browser {
        let profile = dir.join(exe.file_stem().unwrap());
        command
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-sync",
                "--disable-features=msEdgeFirstRunExperience",
                "--force-renderer-accessibility",
                "--new-window",
                "--window-position=12,12",
                "--window-size=760,480",
            ])
            .arg(dir.join("page.html"));
    } else {
        command.arg(dir.join("sample.txt"));
    }
    let mut app = App(command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("launch failed: {e}"))?);
    let id = app.0.id();
    println!(
        "launched {} pid={id}",
        exe.file_name().unwrap().to_string_lossy()
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut last = "no visible window belonging to the launched process".to_owned();
    while Instant::now() < deadline {
        sleep(Duration::from_millis(250));
        if let Ok(Some(status)) = app.0.try_wait() {
            return Err(format!("launched process exited ({status}), {last}"));
        }
        let targets = Targets::collect(screen);
        let Some((root, outer)) = targets
            .windows
            .iter()
            .copied()
            .find(|&(hwnd, r)| r.w >= 320 && r.h >= 240 && pid(hwnd) == id)
        else {
            continue;
        };
        let point = POINT {
            x: outer.x + outer.w / 2,
            y: outer.y + outer.h / 2,
        };
        let child = unsafe { WindowFromPoint(point) };
        if targets.window_at(point) != Some((root, outer))
            || unsafe { GetAncestor(child, GA_ROOT) } != root
        {
            last = format!("window {outer:?} obscured or desktop unavailable");
            continue;
        }
        let frozen = Surface::freeze(outer)?;
        let expected = if browser {
            page(&frozen, outer)
        } else {
            editor(child, root, outer)
        };
        let Some(content) = expected else {
            last = format!(
                "fixture not visible in {outer:?}, root={} child={} (expected {})",
                window_class(root),
                window_class(child),
                if browser {
                    "local page pixels"
                } else {
                    "native Edit control"
                }
            );
            continue;
        };
        println!(
            "pid={id} window={outer:?} root={} child={}",
            window_class(root),
            window_class(child)
        );
        match check(&targets, &frozen, outer, point, content, browser) {
            Ok(()) => return Ok(()),
            Err(error) => {
                // Chromium can paint before its accessibility tree is ready.
                if last != error {
                    println!("retrying pid={id}: {error}");
                }
                last = error;
            }
        }
    }
    Err(format!("pid={id} timed out after 20s: {last}"))
}

#[test]
#[ignore = "requires an opted-in GitHub-hosted Windows desktop"]
fn real_app_snapping() {
    for (key, value) in [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_OS", "Windows"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("SILICON_HOSTED_UI", "1"),
    ] {
        assert_eq!(
            env::var(key).as_deref(),
            Ok(value),
            "requires {key}={value}"
        );
    }
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let screen = desktop();
    assert!(screen.valid(), "no Windows desktop available");
    println!("hosted Windows desktop {screen:?}");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // The hosted runner purges RUNNER_TEMP at job end, including browser profiles.
    let dir = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join(format!("silicon-{nonce}"));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("sample.txt"),
        "Silicon sample line\r\n".repeat(200),
    )
    .unwrap();
    fs::write(
        dir.join("page.html"),
        "<!doctype html><title>Silicon</title><style>html{background:#1f76c9}body{height:300vh}</style>Local fixture",
    ).unwrap();

    let mut passed = 0;
    let mut failures = Vec::new();
    for (relative, browser) in [
        ("System32/notepad.exe", false),
        ("Google/Chrome/Application/chrome.exe", true),
        ("Microsoft/Edge/Application/msedge.exe", true),
    ] {
        let roots: &[&str] = if browser {
            &["ProgramFiles", "ProgramFiles(x86)"]
        } else {
            &["SystemRoot"]
        };
        let exe = roots
            .iter()
            .filter_map(env::var_os)
            .map(|p| PathBuf::from(p).join(relative))
            .find(|p| p.is_file());
        let Some(exe) = exe else {
            println!("SKIP {relative} is not installed");
            continue;
        };
        match exercise(&exe, &dir, browser, screen) {
            Ok(()) => {
                println!("PASS {relative}");
                passed += 1;
            }
            Err(e) => {
                println!("FAIL {relative}: {e}");
                failures.push(format!("{relative}: {e}"));
            }
        }
    }
    assert!(passed >= 2, "need at least two live apps: {failures:?}");
    assert!(failures.is_empty(), "failed real apps: {failures:?}");
}
