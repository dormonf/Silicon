//! Hosted Windows only. Measure a disposable worksheet independently of
//! Silicon's UIA, native child and visual pane candidates.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use std::{
    env, fs, io,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::null,
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        JobObjects::*,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

// Excel 2003 SpreadsheetML is a single XML document that both applications
// support. Format enough cells to fill the desktop without CSV import prompts.
fn workbook() -> String {
    let row = format!("<Row>{}</Row>", r#"<Cell ss:StyleID="Fill"/>"#.repeat(80));
    format!(
        r##"<?xml version="1.0"?>
<?mso-application progid="Excel.Sheet"?>
<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet"
 xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">
 <Styles><Style ss:ID="Fill"><Interior ss:Color="#1F76C9" ss:Pattern="Solid"/></Style></Styles>
 <Worksheet ss:Name="Silicon"><Table>{}</Table></Worksheet>
</Workbook>"##,
        row.repeat(160)
    )
}

// soffice.exe launches the actual UI in soffice.bin. Include only windows
// in this invocation's private job and close the whole job on every exit.
struct Job(HANDLE);

impl Drop for Job {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl Job {
    fn launch(cmd: &mut Command) -> io::Result<Self> {
        unsafe {
            let handle = CreateJobObjectW(null(), null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut child = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
            if AssignProcessToJobObject(handle, child.as_raw_handle()) == 0 {
                let error = io::Error::last_os_error();
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
            Ok(job)
        }
    }

    fn owns(&self, root: HWND) -> bool {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(root, &mut pid);
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return false;
            }
            let mut member = 0;
            let ok = IsProcessInJob(process, self.0, &mut member);
            CloseHandle(process);
            ok != 0 && member != 0
        }
    }
}

fn grid(surface: &Surface, outer: Rect) -> Option<Rect> {
    let filled = |x, y| {
        let [b, g, r, _] = surface.pixel(x, y);
        b.abs_diff(201) <= 6 && g.abs_diff(118) <= 6 && r.abs_diff(31) <= 6
    };
    // Count across several cells so grid lines and the selection border
    // cannot be mistaken for the edge of the viewport.
    let row = |&y: &i32| (1..20).filter(|i| filled(i * outer.w / 20, y)).count() >= 10;
    let top = (0..outer.h).find(row)?;
    let bottom = (0..outer.h).rfind(row)? + 1;
    let col = |&x: &i32| {
        (1..20)
            .filter(|i| filled(x, top + i * (bottom - top) / 20))
            .count()
            >= 10
    };
    let left = (0..outer.w).find(col)?;
    let right = (0..outer.w).rfind(col)? + 1;
    (top >= 60 && bottom - top > outer.h / 4 && right - left > outer.w / 2).then_some(Rect::new(
        outer.x + left,
        outer.y + top,
        right - left,
        bottom - top,
    ))
}

fn check(
    targets: &Targets,
    root: HWND,
    outer: Rect,
    frozen: &Surface,
    cells: Rect,
) -> Result<(), String> {
    let center = POINT {
        x: cells.x + cells.w / 2,
        y: cells.y + cells.h / 2,
    };
    let dpi = dpi_at(center);
    let dip = |n| n * dpi / 96;
    // Above column headings and the formula bar, below the caption.
    let toolbar = POINT {
        x: center.x,
        y: (cells.y - dip(72)).max(outer.y + dip(40)),
    };
    let mut selected = Vec::new();
    for (case, point) in [("grid", center), ("toolbar", toolbar)] {
        let child = unsafe { WindowFromPoint(point) };
        if targets.window_at(point) != Some((root, outer))
            || unsafe { GetAncestor(child, GA_ROOT) } != root
        {
            return Err(format!("{case} obscured in {outer:?}"));
        }
        let view = View {
            screen: outer,
            display: monitor_at(point),
            selected: Rect::default(),
            point,
            dpi,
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
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(550) {
            sleep(Duration::from_millis(25));
            hover.poll(view);
        }
        let settled = hover.select(targets, frozen, view, false, false);
        println!(
            "{case} point=({}, {}) dpi={dpi} child={} first={first:?} settled={settled:?} scrollable={} UIA={:?}",
            point.x, point.y, window_class(child), hover.scroll_target(settled.0), hover.uia_hits()
        );
        selected.push(settled);
    }
    let (area, role) = selected[0];
    let (bar, _) = selected[1];
    // Permit row and column headers, sheet tabs and scrollbars, but never
    // accept an individual cell, the ribbon, or the entire window as a grid.
    if !outer.covers(area)
        || !area.grow(dip(5)).covers(cells)
        || area.contains(toolbar)
        || area.y < cells.y - dip(42)
        || area.x < cells.x - dip(64)
        || area.right() > cells.right() + dip(40)
        || area.bottom() > cells.bottom() + dip(55)
        || matches!(role, "WINDOW" | "DISPLAY" | "TOOLBAR" | "TITLE")
    {
        return Err(format!(
            "grid mismatch: cells={cells:?}, selection={role} {area:?}"
        ));
    }
    if !bar.contains(toolbar) || !outer.covers(bar) || bar.contains(center) {
        return Err(format!(
            "toolbar mismatch: cells={cells:?}, selection={bar:?}"
        ));
    }
    Ok(())
}

fn exercise(exe: &Path, dir: &Path, calc: bool, screen: Rect) -> Result<(), String> {
    let mut cmd = Command::new(exe);
    if calc {
        let profile = dir.join("calc");
        let user = profile.join("user");
        fs::create_dir_all(&user).map_err(|e| e.to_string())?;
        fs::write(
            user.join("registrymodifications.xcu"),
            r#"<oor:items xmlns:oor="http://openoffice.org/2001/registry">
<item oor:path="/org.openoffice.Office.Common/Misc">
<prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop>
</item></oor:items>"#,
        )
        .map_err(|e| e.to_string())?;
        let path = profile
            .to_string_lossy()
            .replace('\\', "/")
            .replace(' ', "%20");
        cmd.arg(format!("-env:UserInstallation=file:///{path}"))
            .args(["--nologo", "--norestore", "--nofirststartwizard", "--calc"]);
    } else {
        cmd.arg("/x"); // require a separate Excel instance
    }
    let name = if calc { "calc.xml" } else { "excel.xml" };
    let sheet = dir.join(name);
    fs::write(&sheet, workbook()).map_err(|e| e.to_string())?;
    let job = Job::launch(cmd.arg(sheet)).map_err(|e| format!("launch failed: {e}"))?;
    let start = Instant::now();
    let mut last = "no visible window in the spreadsheet job".to_owned();
    while start.elapsed() < Duration::from_secs(35) {
        sleep(Duration::from_millis(350));
        let targets = Targets::collect(screen);
        let Some((root, outer)) = targets
            .windows
            .iter()
            .copied()
            .filter(|&(hwnd, r)| r.w >= 320 && r.h >= 240 && job.owns(hwnd))
            .max_by_key(|(_, r)| r.w * r.h)
        else {
            continue;
        };
        let class = window_class(root);
        let frozen = Surface::freeze(outer)?;
        let Some(cells) = grid(&frozen, outer) else {
            last = format!("worksheet fill not visible in {class} {outer:?}");
            continue;
        };
        println!("spreadsheet root={class} window={outer:?} cells={cells:?}");
        match check(&targets, root, outer, &frozen, cells) {
            Ok(()) => return Ok(()),
            Err(error) => last = error,
        }
    }
    Err(format!("timed out after 35s: {last}"))
}

#[test]
#[ignore = "requires an opted-in GitHub-hosted Windows desktop"]
fn spreadsheet_grid_and_toolbar() {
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
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join(format!("sheets-{nonce}"));
    fs::create_dir(&dir).unwrap();
    let mut failures = Vec::new();
    let mut passed = 0;
    for (label, key, calc) in [
        ("Microsoft Excel", "SILICON_EXCEL_EXE", false),
        ("LibreOffice Calc", "SILICON_CALC_EXE", true),
    ] {
        let Some(exe) = env::var_os(key).filter(|v| !v.is_empty()) else {
            println!("SKIP {label}: unavailable ({key} unset)");
            continue;
        };
        match exercise(Path::new(&exe), &dir, calc, screen) {
            Ok(()) => {
                println!("PASS {label} grid and toolbar");
                passed += 1;
            }
            Err(e) => {
                println!("FAIL {label}: {e}");
                failures.push(format!("{label}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "spreadsheet failures: {failures:?}");
    assert!(passed > 0, "no live spreadsheet was exercised");
}
