//! Live VS Code fixture for the disposable GitHub-hosted Windows desktop.
//! Measure the two painted regions without depending on Silicon's layout scan.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use serde_json::json;
use std::{
    env, fs,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Code(Child);
impl Drop for Code {
    fn drop(&mut self) {
        if self.0.kill().is_ok() {
            let _ = self.0.wait();
        }
    }
}

const EXPLORER: [u8; 3] = [60, 118, 151];
const EDITOR: [u8; 3] = [234, 212, 151];

fn color([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn launch() -> Code {
    let exe = PathBuf::from(env::var_os("SILICON_CODE_EXE").expect("missing SILICON_CODE_EXE"));
    assert!(
        exe.is_absolute() && exe.is_file(),
        "missing VS Code executable"
    );
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join(format!("silicon-code-{nonce}"));
    let data = root.join("profile");
    let folder = root.join("workspace");
    let file = folder.join("sample.txt");
    fs::create_dir(&root).unwrap();
    fs::create_dir_all(data.join("User")).unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(&file, "Silicon\r\n".repeat(80)).unwrap();
    fs::write(folder.join("notes.txt"), "Explorer fixture").unwrap();
    let settings = json!({
        "telemetry.telemetryLevel": "off",
        "update.mode": "none",
        "workbench.startupEditor": "none",
        "workbench.welcomePage.walkthroughs.openOnInstall": false,
        "workbench.tips.enabled": false,
        "workbench.sideBar.location": "left",
        "workbench.secondarySideBar.defaultVisibility": "hidden",
        "workbench.editor.showTabs": "none",
        "window.openFilesInNewWindow": "off",
        "window.restoreWindows": "none",
        "window.newWindowDimensions": "maximized",
        "chat.disableAIFeatures": true,
        "editor.accessibilitySupport": "on",
        "editor.minimap.enabled": false,
        "editor.lineNumbers": "off",
        "editor.glyphMargin": false,
        "editor.renderLineHighlight": "none",
        "editor.stickyScroll.enabled": false,
        "breadcrumbs.enabled": false,
        "workbench.colorTheme": "Default Dark Modern",
        "workbench.colorCustomizations": {
            "sideBar.background": color(EXPLORER),
            "editor.background": color(EDITOR),
            "editorGutter.background": color(EDITOR),
            "editor.foreground": "#182030"
        }
    });
    fs::write(data.join("User/settings.json"), settings.to_string()).unwrap();
    Code(
        Command::new(exe)
            .args([
                "--new-window",
                "--skip-welcome",
                "--skip-release-notes",
                "--disable-extensions",
                "--disable-workspace-trust",
                "--force-renderer-accessibility",
                "--disable-gpu",
            ])
            .arg("--user-data-dir")
            .arg(data)
            .arg("--extensions-dir")
            .arg(root.join("extensions"))
            .arg(folder)
            .arg(file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("could not launch portable VS Code"),
    )
}

// Count matching paint by row and column. Text, separators and the caret
// may interrupt individual scan lines, so do not rely on a single pixel run.
fn measured(surface: &Surface, outer: Rect, rgb: [u8; 3]) -> Option<Rect> {
    let mut rows = vec![0; outer.h as usize];
    let mut cols = vec![0; outer.w as usize];
    for (y, row) in rows.iter_mut().enumerate() {
        for (x, col) in cols.iter_mut().enumerate() {
            let [b, g, r, _] = surface.pixel(x as i32, y as i32);
            if r.abs_diff(rgb[0]) <= 5 && g.abs_diff(rgb[1]) <= 5 && b.abs_diff(rgb[2]) <= 5 {
                *row += 1;
                *col += 1;
            }
        }
    }
    let span = |bins: &[i32], min| {
        let first = bins.iter().position(|&n| n >= min)? as i32;
        let last = bins.iter().rposition(|&n| n >= min)? as i32;
        Some((first, last - first + 1))
    };
    let (x, w) = span(&cols, outer.h / 3)?;
    // A floating extension/status notification can obscure the bottom
    // right of the editor. Sample the remaining painted strip as well.
    let (y, h) = span(&rows, (w / 12).max(24))?;
    (w >= 100 && h >= outer.h / 2).then_some(Rect::new(outer.x + x, outer.y + y, w, h))
}

fn coords(r: Rect) -> [i32; 4] {
    [r.x, r.y, r.w, r.h]
}

fn probe(
    root: HWND,
    outer: Rect,
    targets: &Targets,
    surface: &Surface,
    name: &str,
    expected: Rect,
    other: Rect,
) -> bool {
    let point = POINT {
        x: expected.x + expected.w / 2,
        y: expected.y + expected.h / 2,
    };
    if targets.window_at(point) != Some((root, outer))
        || unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } != root
    {
        println!("Code.exe {name} obscured at ({}, {})", point.x, point.y);
        return false;
    }
    let dpi = dpi_at(point);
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
    let first = hover.select(targets, surface, view, false, false);
    sleep(Duration::from_millis(550));
    hover.poll(view);
    let (area, role) = hover.select(targets, surface, view, false, false);
    // A tree may exclude the Explorer heading and collapsed Outline/Timeline
    // sections. The editor may exclude a narrow glyph or scrollbar gutter.
    let px = |n: i32| (n * dpi + 48) / 96;
    let hits = hover.uia_hits();
    // Two collapsed section headers can take 56 px. Accept the inset tree
    // only when Windows independently identifies these exact list bounds.
    let tree = name == "Explorer"
        && hits
            .iter()
            .any(|h| h.kind == crate::snap::Kind::Scroll && h.rect == area);
    let (top, bottom) = if tree { (64, 64) } else { (8, 8) };
    let initial_width = (first.0.x - expected.x).abs() <= px(18)
        && (first.0.right() - expected.right()).abs() <= px(18);
    let ok = initial_width
        && !hits.is_empty()
        && !matches!(role, "WINDOW" | "DISPLAY" | "CLIENT" | "PAGE")
        && area.contains(point)
        && outer.covers(area)
        && area.intersection(other).w <= px(3)
        && (area.x - expected.x).abs() <= px(18)
        && (area.right() - expected.right()).abs() <= px(18)
        && (area.y - expected.y).abs() <= px(top)
        && (area.bottom() - expected.bottom()).abs() <= px(bottom)
        && area.h * 4 >= expected.h * 3;
    println!(
        "{}",
        json!({
            "app": "Code.exe", "pane": name, "window": coords(outer),
            "point": [point.x, point.y], "dpi": dpi, "paint": coords(expected),
            "initial": [first.1, coords(first.0)], "default": [role, coords(area)],
            "uia_count": hits.len(), "pass": ok,
        })
    );
    if !ok {
        println!("Code.exe {name} UIA hits: {hits:?}");
        if !initial_width {
            // Only structural statistics from this synthetic editor.
            let y0 = expected.y - outer.y;
            let y1 = expected.bottom() - outer.y;
            let mut edges = Vec::new();
            for x in 1..outer.w {
                let n = (y0..y1)
                    .filter(|&y| {
                        let a = surface.pixel(x - 1, y);
                        let b = surface.pixel(x, y);
                        (0..3).any(|k| a[k].abs_diff(b[k]) >= 10)
                    })
                    .count() as i32;
                if n * 4 >= expected.h * 3 && edges.len() < 32 {
                    edges.push((outer.x + x, n));
                }
            }
            println!("Code.exe {name} sustained vertical edges (x, votes) {edges:?}");
        }
    }
    ok
}

#[test]
#[ignore = "requires opted-in GitHub-hosted Windows and portable VS Code"]
fn editor_and_explorer() {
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
    assert!(screen.valid(), "no hosted Windows desktop");
    let mut code = launch();
    let id = code.0.id();
    println!("Code.exe pid={id} desktop={screen:?}");
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut last = "no visible VS Code window for the launched process".to_string();
    let mut attempts = 0;
    let mut consecutive = 0;
    while Instant::now() < deadline {
        sleep(Duration::from_millis(600));
        if let Some(status) = code.0.try_wait().unwrap() {
            panic!("Code.exe pid={id} exited ({status}), {last}");
        }
        let targets = Targets::collect(screen);
        for &(root, outer) in &targets.windows {
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(root, &mut owner) };
            if owner != id || outer.w < 480 || outer.h < 280 {
                continue;
            }
            let surface = Surface::freeze(outer).expect("cannot freeze VS Code window");
            let side = measured(&surface, outer, EXPLORER);
            let edit = measured(&surface, outer, EDITOR);
            last = format!("window={outer:?} Explorer={side:?} editor={edit:?}");
            let (Some(side), Some(edit)) = (side, edit) else {
                continue;
            };
            if side.right() > edit.x + 3 {
                continue;
            }
            let a = probe(root, outer, &targets, &surface, "Explorer", side, edit);
            let b = probe(root, outer, &targets, &surface, "Editor", edit, side);
            consecutive = if a && b { consecutive + 1 } else { 0 };
            if consecutive >= 2 {
                return;
            }
            attempts += 1;
            assert!(attempts < 5, "Code.exe default hover mismatch: {last}");
        }
    }
    panic!("Code.exe pid={id} timed out after 45s: {last}");
}
