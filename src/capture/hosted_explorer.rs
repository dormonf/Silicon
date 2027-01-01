//! File Explorer can hand a launch to the existing shell process. Identify a
//! new folder window by the fixture's unique name, never by the launch PID.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use crate::snap::Kind;
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn matches_folder(hwnd: HWND, marker: &str) -> bool {
    if window_class(hwnd) != "CabinetWClass" {
        return false;
    }
    // Compare only with our random folder name. Never emit the caption.
    let mut caption = [0u16; 1024];
    let n = unsafe { GetWindowTextW(hwnd, caption.as_mut_ptr(), caption.len() as i32) };
    n > 0 && String::from_utf16_lossy(&caption[..n as usize]).contains(marker)
}

struct FolderWindow {
    hwnd: HWND,
    marker: String,
}

impl Drop for FolderWindow {
    fn drop(&mut self) {
        if matches_folder(self.hwnd, &self.marker) {
            unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) };
        }
    }
}

fn open_fixture(screen: Rect) -> FolderWindow {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let marker = format!("silicon-explorer-{nonce}");
    // RUNNER_TEMP, including the generated files, is cleaned at job end.
    let folder = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join(&marker);
    fs::create_dir(&folder).unwrap();
    for i in 0..180 {
        fs::write(folder.join(format!("item-{i:03}.txt")), b"fixture").unwrap();
    }
    let previous = Targets::collect(screen);
    let exe = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("explorer.exe");
    let _launcher = Command::new(exe)
        .arg(&folder)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("launch File Explorer");
    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline {
        sleep(Duration::from_millis(250));
        for (hwnd, _) in Targets::collect(screen).windows {
            if !previous.windows.iter().any(|&(old, _)| old == hwnd)
                && matches_folder(hwnd, &marker)
            {
                return FolderWindow { hwnd, marker };
            }
        }
    }
    panic!("no new visible File Explorer window matched the fixture after 25s");
}

// Measure the actual shell controls independently of the selector's hit
// ranking. Explorer hosts the file view in DirectUI or a classic list view.
fn panes(root: HWND, outer: Rect) -> Result<(Rect, Rect), String> {
    type Controls = Vec<(String, Rect)>;
    unsafe extern "system" fn visit(hwnd: HWND, state: LPARAM) -> i32 {
        let mut r = RECT::default();
        if IsWindowVisible(hwnd) == 0 || GetWindowRect(hwnd, &mut r) == 0 {
            return 1;
        }
        let class = window_class(hwnd);
        if matches!(
            class.as_str(),
            "SHELLDLL_DefView"
                | "DirectUIHWND"
                | "SysListView32"
                | "SysTreeView32"
                | "NamespaceTreeControl"
        ) {
            (*(state as *mut Controls)).push((class, Rect::from_win(r)));
        }
        1
    }
    let mut controls = Controls::new();
    unsafe { EnumChildWindows(root, Some(visit), &mut controls as *mut _ as LPARAM) };
    let largest = |class: &str, within: Rect| {
        controls
            .iter()
            .filter(|(name, r)| name == class && within.covers(*r) && r.w >= 80 && r.h >= 120)
            .map(|(_, r)| *r)
            .max_by_key(|r| i64::from(r.w) * i64::from(r.h))
    };
    let tree = largest("SysTreeView32", outer).or_else(|| largest("NamespaceTreeControl", outer));
    let files = largest("SHELLDLL_DefView", outer)
        .map(|host| {
            largest("DirectUIHWND", host)
                .or_else(|| largest("SysListView32", host))
                .unwrap_or(host)
        })
        .or_else(|| largest("SysListView32", outer));
    match (tree, files) {
        (Some(t), Some(f)) if t.right() <= f.x && t.y < f.bottom() && f.y < t.bottom() => {
            Ok((t, f))
        }
        _ => Err(format!(
            "no distinct tree and file view in {outer:?}, native controls={controls:?}"
        )),
    }
}

fn check(root: HWND, screen: Rect) -> Result<(), String> {
    let outer = window_bounds(root, screen).ok_or("fixture window is hidden")?;
    let (tree, files) = panes(root, outer)?;
    let targets = Targets::collect(screen);
    // Use the visible generated folder so visual fallback participates too.
    // The frozen pixels never leave this process.
    let surface = Surface::freeze(outer)?;
    let mut view = View {
        screen: outer,
        display: monitor_at(POINT {
            x: files.x,
            y: files.y,
        }),
        selected: Rect::default(),
        point: POINT::default(),
        dpi: unsafe { GetDpiForWindow(root) }.max(96) as i32,
        zoom: 9,
        cursor: false,
        color: false,
        rgb: false,
        help: false,
        dragging: false,
        scrollable: false,
        mode: "REGION",
        position: None,
    };
    let gutter = unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, view.dpi as u32) }.max(2) as u32;
    for (case, native, sibling, fraction) in [
        ("navigation", tree, files, 50),
        ("file metadata", files, tree, 50),
        ("file names", files, tree, 15),
        ("file details", files, tree, 79),
    ] {
        view.point = POINT {
            x: native.x + native.w * fraction / 100,
            y: native.y + native.h / 2,
        };
        if targets.window_at(view.point) != Some((root, outer))
            || unsafe { GetAncestor(WindowFromPoint(view.point), GA_ROOT) } != root
        {
            return Err(format!("{case} target obscured at {native:?}"));
        }
        let mut hover = Hover::default();
        let initial = hover.select(&targets, &surface, view, false, false);
        // Let the production provider publish all geometry within its 480ms budget.
        sleep(Duration::from_millis(550));
        hover.poll(view);
        let (selected, role) = hover.select(&targets, &surface, view, false, false);
        let scrollable = hover.scroll_target(selected);
        eprintln!(
            "Explorer {case}: window={outer:?} dpi={} native={native:?} initial={initial:?} settled={role} {selected:?} scrollable={scrollable}",
            view.dpi
        );
        // The list provider can exclude a column header and the scrollbar.
        // No tolerance should allow a row, sibling or whole window to pass.
        let in_pane = |r: Rect| {
            r.contains(view.point)
                && outer.covers(r)
                && !r.intersection(sibling).valid()
                && r.x.abs_diff(native.x) <= 3
                && r.y >= native.y - 3
                && r.y
                    <= native.y
                        + if native == files {
                            48 * view.dpi / 96
                        } else {
                            3
                        }
                && r.right().abs_diff(native.right()) <= gutter + 3
                && r.bottom().abs_diff(native.bottom()) <= gutter + 3
        };
        if !matches!(role, "SCROLL" | "PANEL") || !in_pane(selected) {
            return Err(format!(
                "{case} selection outside measured pane, UIA={:?}",
                hover.uia_hits()
            ));
        }
        if !hover
            .uia_hits()
            .iter()
            .any(|hit| hit.kind == Kind::Scroll && in_pane(hit.rect))
        {
            return Err(format!(
                "{case} lacks matching UIA collection, hits={:?}",
                hover.uia_hits()
            ));
        }
        if native == files && !scrollable {
            return Err(format!(
                "long file list lacks scroll indicator, UIA={:?}",
                hover.uia_hits()
            ));
        }
        if hover.scroll_target(sibling) || hover.scroll_target(outer) {
            return Err(format!("{case} scroll capability leaked outside the pane"));
        }
        hover.cycle(false);
        let next = hover.select(&targets, &surface, view, false, false);
        hover.cycle(true);
        let back = hover.select(&targets, &surface, view, true, false);
        if next.0 == selected || back.0 != selected {
            return Err(format!(
                "{case} Tab cycle failed: next={next:?} back={back:?}"
            ));
        }
    }

    let mut title = TITLEBARINFO {
        cbSize: size_of::<TITLEBARINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetTitleBarInfo(root, &mut title) } == 0 {
        return Err(gdi::win_error("File Explorer title geometry"));
    }
    let bar = Rect::from_win(title.rcTitleBar).intersection(outer);
    if !bar.valid() || bar.bottom() > files.y {
        return Err(format!("invalid title bar {bar:?} for window {outer:?}"));
    }
    view.point = POINT {
        x: bar.x + bar.w / 2,
        y: bar.y + bar.h / 2,
    };
    let mut hover = Hover::default();
    let caption = hover.select(&targets, &surface, view, false, false);
    eprintln!("Explorer caption={bar:?} selected={caption:?}");
    if caption != (outer, "WINDOW") {
        return Err("title bar did not select the File Explorer window".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires an opted-in GitHub-hosted Windows desktop"]
fn real_file_explorer_snapping() {
    for (name, expected) in [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_OS", "Windows"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("SILICON_HOSTED_UI", "1"),
    ] {
        assert_eq!(
            env::var(name).as_deref(),
            Ok(expected),
            "requires {name}={expected}"
        );
    }
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let screen = desktop();
    assert!(screen.valid(), "no hosted desktop");
    let fixture = open_fixture(screen);
    // The shell window can precede its controls and accessibility provider.
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        assert!(
            matches_folder(fixture.hwnd, &fixture.marker),
            "lost the generated folder window"
        );
        match check(fixture.hwnd, screen) {
            Ok(()) => break,
            Err(error) if Instant::now() >= deadline => panic!("File Explorer: {error}"),
            Err(_) => sleep(Duration::from_millis(300)),
        }
    }
}
