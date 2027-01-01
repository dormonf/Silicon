//! Hosted Windows only. Measure a disposable worksheet independently of
//! Silicon's UIA, native child and visual pane candidates.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use std::{
    env, fs, io,
    io::Write,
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

// Generate a native .xlsx without starting Office, importing a legacy file
// or using any user data. The solid fill is the independent visual reference.
fn xlsx(file: &Path) -> zip::result::ZipResult<()> {
    let mut zip = zip::ZipWriter::new(fs::File::create_new(file)?);
    let files = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
        <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
        <Default Extension="xml" ContentType="application/xml"/>
        <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
        <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
        <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
        <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
        <sheets><sheet name="Silicon" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
        <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
        <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
        ),
        (
            "xl/styles.xml",
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
        <fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>
        <fill><patternFill patternType="solid"><fgColor rgb="FF1F76C9"/><bgColor indexed="64"/></patternFill></fill></fills>
        <borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
        <cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
        <cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
        <xf numFmtId="0" fontId="0" fillId="2" borderId="0" xfId="0" applyFill="1"/></cellXfs>
        <cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#,
        ),
    ];
    let opts = zip::write::SimpleFileOptions::default();
    for (name, xml) in files {
        zip.start_file(name, opts)?;
        zip.write_all(xml.as_bytes())?;
    }
    zip.start_file("xl/worksheets/sheet1.xml", opts)?;
    zip.write_all(br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#)?;
    for row in 1..=160 {
        write!(zip, r#"<row r="{row}">"#)?;
        for prefix in ["", "A", "B"] {
            for col in b'A'..=b'Z' {
                write!(zip, r#"<c r="{prefix}{}{row}" s="1"/>"#, col as char)?;
            }
        }
        zip.write_all(b"</row>")?;
    }
    zip.write_all(b"</sheetData></worksheet>")?;
    zip.finish()?;
    Ok(())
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
    let excel = window_class(root) == "XLMAIN";
    let mut toolbar = POINT {
        x: center.x,
        y: (cells.y - dip(72)).max(outer.y + dip(40)),
    };
    let mut probes = vec![("grid", center)];
    if excel {
        // Viewer notices can shift the worksheet. Locate the wide native
        // ribbon above the formula bar rather than probing the notice.
        let ribbon = (outer.y + dip(72)..cells.y - dip(32))
            .step_by(8)
            .find_map(|y| {
                let hwnd = unsafe { WindowFromPoint(POINT { x: center.x, y }) };
                let mut r = RECT::default();
                if window_class(hwnd) != "NetUIHWND"
                    || unsafe { GetAncestor(hwnd, GA_ROOT) } != root
                    || unsafe { GetWindowRect(hwnd, &mut r) } == 0
                {
                    return None;
                }
                let r = Rect::from_win(r).intersection(outer);
                (r.w >= outer.w / 2 && r.h >= dip(50) && r.bottom() <= cells.y).then_some(r)
            })
            .ok_or("Excel ribbon not visible")?;
        toolbar.y = ribbon.bottom() - dip(14);
        probes.push((
            "grid offset",
            POINT {
                x: cells.x + cells.w / 4,
                y: cells.y + 3 * cells.h / 4,
            },
        ));
    }
    probes.push(("toolbar", toolbar));
    for (case, point) in probes {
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
        if excel {
            let whole = hover.select(targets, frozen, view, true, false);
            if whole != (outer, "WINDOW") {
                return Err(format!(
                    "Shift on {case} selected {whole:?}, expected {outer:?}"
                ));
            }
            hover.cycle(false);
            let next = hover.select(targets, frozen, view, false, false);
            hover.cycle(true);
            let back = hover.select(targets, frozen, view, true, false);
            if next.0 == settled.0 || back.0 != settled.0 {
                return Err(format!(
                    "{case} cycle: {settled:?} Tab={next:?} Shift+Tab={back:?}"
                ));
            }
            println!("Excel {case} Shift={whole:?} Tab={next:?} Shift+Tab={back:?}");
        }
        println!(
            "{case} point=({}, {}) dpi={dpi} child={} first={first:?} settled={settled:?} scrollable={} UIA={:?}",
            point.x, point.y, window_class(child), hover.scroll_target(settled.0), hover.uia_hits()
        );
        for (stage, (area, role)) in [("initial", first), ("settled", settled)] {
            if !excel && stage == "initial" {
                continue;
            }
            // A worksheet can include headers, sheet tabs and scrollbars.
            let valid = if case == "toolbar" {
                !area.contains(center)
                    && (!excel || (area.bottom() <= cells.y && area.w >= dip(80)))
            } else {
                area.grow(dip(5)).covers(cells)
                    && !area.contains(toolbar)
                    && area.y >= cells.y - dip(42)
                    && area.x >= cells.x - dip(64)
                    && area.right() <= cells.right() + dip(40)
                    && area.bottom() <= cells.bottom() + dip(55)
                    && !matches!(role, "WINDOW" | "DISPLAY" | "TOOLBAR" | "TITLE")
            };
            if !valid || !area.contains(point) || !outer.covers(area) {
                return Err(format!(
                    "{case} {stage} mismatch: cells={cells:?}, selection={role} {area:?}"
                ));
            }
        }
    }
    if excel
        && (window_bounds(root, targets.screen) != Some(outer)
            || grid(&Surface::freeze(outer)?, outer) != Some(cells))
    {
        return Err("Excel layout changed during the probes".into());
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
    let name = if calc { "calc.xlsx" } else { "silicon.xlsx" };
    let sheet = dir.join(name);
    xlsx(&sheet).map_err(|e| e.to_string())?;
    let job = Job::launch(cmd.arg(sheet)).map_err(|e| format!("launch failed: {e}"))?;
    let start = Instant::now();
    let mut last = "no visible window in the spreadsheet job".to_owned();
    let timeout = if calc { 35 } else { 80 };
    let mut previous = String::new();
    while start.elapsed() < Duration::from_secs(timeout) {
        sleep(Duration::from_millis(350));
        let targets = Targets::collect(screen);
        if !calc {
            let windows = targets
                .windows
                .iter()
                .filter(|(h, _)| job.owns(*h))
                .map(|(h, r)| format!("{} {r:?}", window_class(*h)))
                .collect::<Vec<_>>()
                .join(" | ");
            if previous != windows {
                println!("Excel desktop +{}s {windows}", start.elapsed().as_secs());
                previous = windows;
            }
        }
        let Some((root, outer)) = targets
            .windows
            .iter()
            .copied()
            .filter(|&(hwnd, r)| {
                r.w >= 320
                    && r.h >= 240
                    && job.owns(hwnd)
                    && (calc || window_class(hwnd) == "XLMAIN")
            })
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
    Err(format!("timed out after {timeout}s: {last}"))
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
    let require_excel = env::var("SILICON_REQUIRE_EXCEL").as_deref() == Ok("1");
    for (label, key, calc) in [
        ("Microsoft Excel", "SILICON_EXCEL_EXE", false),
        ("LibreOffice Calc", "SILICON_CALC_EXE", true),
    ] {
        if require_excel && calc {
            continue;
        }
        let Some(exe) = env::var_os(key).filter(|v| !v.is_empty()) else {
            assert!(!require_excel, "Desktop Excel is required");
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
