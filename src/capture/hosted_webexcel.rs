//! Hosted Excel for the web, viewing Microsoft's public Learn workbook.
//! Require independently visible, periodic sheet rows. A viewer error page,
//! sign-in screen or empty Excel shell must not be counted as a workbook.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use crate::snap::Kind;
use std::{
    env,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

struct Browser(Child);
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// Count equally spaced horizontal boundaries across most of the worksheet.
// This measurement uses only the disposable browser window, not UIA.
fn row_lines(s: &Surface, r: Rect) -> (usize, i32, i32) {
    let mut edges = vec![false; r.h as usize];
    for y in r.h / 3..r.h - 5 {
        let n = (1..64)
            .filter(|i| {
                let x = i * r.w / 64;
                let a = s.pixel(x, y);
                let b = s.pixel(x, y - 1);
                (0..3).any(|k| a[k].abs_diff(b[k]) >= 8)
            })
            .count();
        edges[y as usize] = n >= 33;
    }
    let mut best = (0, 0, 0);
    for first in r.h / 3..r.h * 2 / 3 {
        if !edges[first as usize] {
            continue;
        }
        for step in 12..=37 {
            let n = (first..r.h - 2)
                .step_by(step)
                .take(14)
                .filter(|&y| edges[y as usize - 1..=y as usize + 1].contains(&true))
                .count();
            if n > best.0 {
                best = (n, first, step as i32);
            }
        }
    }
    best
}

#[test]
#[ignore = "requires opted-in GitHub-hosted Windows and public Excel viewer"]
fn excel_web_workbook() {
    for (key, expected) in [
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("RUNNER_OS", "Windows"),
        ("GITHUB_ACTIONS", "true"),
        ("SILICON_HOSTED_UI", "1"),
    ] {
        assert_eq!(env::var(key).as_deref(), Ok(expected), "requires {key}");
    }
    let url = env::var("SILICON_OFFICE_VIEWER").expect("Missing public sample URL");
    assert!(url.starts_with("https://view.officeapps.live.com/op/view.aspx?src=https%3A%2F%2F"));
    let exe = ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|p| PathBuf::from(p).join("Microsoft/Edge/Application/msedge.exe"))
        .find(|p| p.is_file())
        .expect("Edge required");
    let profile = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join("Silicon-Excel-Edge");
    let mut app = Browser(
        Command::new(exe)
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--new-window",
                "--start-maximized",
                "--disable-sync",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-features=msEdgeFirstRunExperience",
                "--force-renderer-accessibility",
            ])
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let screen = desktop();
    let mut last = String::new();
    let until = Instant::now() + Duration::from_secs(50);
    while Instant::now() < until {
        sleep(Duration::from_millis(900));
        assert!(app.0.try_wait().unwrap().is_none(), "Excel browser closed");
        let targets = Targets::collect(screen);
        let Some((root, outer)) = targets.windows.iter().copied().find(|&(h, r)| {
            let mut id = 0;
            unsafe { GetWindowThreadProcessId(h, &mut id) };
            id == app.0.id() && r.w > 500 && r.h > 400
        }) else {
            continue;
        };
        let mut title = [0u16; 512];
        let n = unsafe { GetWindowTextW(root, title.as_mut_ptr(), title.len() as i32) };
        let text = String::from_utf16_lossy(&title[..n.max(0) as usize]).to_lowercase();
        let workbook = text.contains("financial") || text.contains(".xlsx");
        let point = POINT {
            x: outer.x + outer.w / 2,
            y: outer.y + outer.h * 2 / 3,
        };
        if targets.window_at(point) != Some((root, outer)) {
            continue;
        }
        let frozen = Surface::freeze(outer).unwrap();
        let lines = row_lines(&frozen, outer);
        let evidence = format!(
            "window={outer:?} workbook_title={workbook} excel_title={} rows={lines:?}",
            text.contains("excel")
        );
        if evidence != last {
            println!("Excel web {evidence}");
            last = evidence;
        }
        if !workbook || lines.0 < 8 {
            continue;
        }
        let view = View {
            screen: outer,
            display: monitor_at(point),
            point,
            dpi: dpi_at(point),
            selected: Rect::default(),
            cursor: false,
            color: false,
            rgb: false,
            help: false,
            dragging: false,
            scrollable: false,
            zoom: 9,
            mode: "REGION",
            position: None,
        };
        let mut hover = Hover::default();
        let first = hover.select(&targets, &frozen, view, false, false);
        sleep(Duration::from_millis(550));
        hover.poll(view);
        let (area, role) = hover.select(&targets, &frozen, view, false, false);
        let doc = hover
            .uia_hits()
            .iter()
            .filter(|h| h.kind == Kind::Document && h.rect.contains(point))
            .map(|h| h.rect)
            .max_by_key(|r| r.w * r.h);
        println!(
            "Excel web point=({}, {}) first={first:?} settled={role} {area:?} document={doc:?}",
            point.x, point.y
        );
        let Some(doc) = doc else {
            continue;
        };
        assert_eq!(role, "PAGE");
        assert!(area.contains(point) && outer.covers(area) && area.y > outer.y + 28);
        assert!(
            area.y.abs_diff(doc.y) <= 2
                && area.x.abs_diff(doc.x) <= 2
                && area.right().abs_diff(doc.right()) <= 20
                && area.bottom().abs_diff(doc.bottom()) <= 2
        );
        assert!(area.y <= outer.y + lines.1 && area.bottom() >= point.y + lines.2);
        let mut chrome = view;
        chrome.point.y = area.y - 12;
        let other = hover.select(&targets, &frozen, chrome, false, false);
        assert_ne!(
            other.1, "PAGE",
            "Excel page escaped into the browser toolbar"
        );
        assert!(other.0.contains(chrome.point));
        println!("PASS Excel web public workbook, browser toolbar excluded");
        return;
    }
    panic!("Excel for web lacked verified sheet rows or document: {last}");
}
